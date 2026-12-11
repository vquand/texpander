//! `texpander watch`: the typed-keyword watcher (TEX-17 to TEX-19). The GNOME Shell extension
//! starts it when auto-expand is switched on and stops it when it is switched off.
//!
//! It reads key events from the keyboards and pointers in /dev/input (which needs the `input`
//! group or a udev rule; see the README) without grabbing them, so every key still reaches the
//! desktop as usual. What was typed stays in memory, at most `typed::MAX_TYPED` characters, and is
//! never logged or saved.
//!
//! Talk with the extension, one line each way:
//! - stdin: `on` (the focused window may expand: not excluded, English input, TEX-20/21), `vi`
//!   (it may expand and Bamboo is typing, TEX-22), `off`, or `reset` (focus moved). It starts
//!   off. `emoji` and `noemoji` switch emoji shortcodes on and off (TEX-25; off at the start).
//!   When stdin closes, it exits.
//! - stdout: `{"keyword": ";sig", "erase": 5, "suffix": " "}` when a keyword is typed: the
//!   extension erases that many characters and pastes the snippet followed by `suffix`. Under
//!   `vi` it adds `"bamboo": {"direct": 1, "ime": "sig "}`: of those characters, how many went
//!   straight to the app and which went through Bamboo (see `bamboo.rs`). A keyword Bamboo is
//!   composing together with letters typed before it is not reported. Then the first key pressed
//!   after a keyword gives `{"typed": true}` (no more than that), so the extension can leave a
//!   keyword alone when a key came in before it erased it. An emoji shortcode such as `:smile:`,
//!   typed under `on` with emoji switched on, is reported the same way with `"emoji": "😄"` added:
//!   the extension pastes that emoji in its place.
//!
//! Exit code 2: no input device could be read, with the reason on stderr.

use crate::bamboo::Words;
use crate::evdev::{self, Event, Keys, Typed};
use crate::store::{self, Store};
use crate::typed::{self, Matcher, Rule};
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, SystemTime};

/// How often new keyboards (plugged in, woken from sleep) are looked for.
const RESCAN: Duration = Duration::from_secs(2);

enum Msg {
    Event(Event),
    Gone(PathBuf),
    Control(String),
    StdinClosed,
}

/// The rules from the store file, re-read when the file changes.
struct Rules {
    path: PathBuf,
    modified: Option<SystemTime>,
    rules: Vec<Rule>,
    broken: bool,
}

impl Rules {
    fn get(&mut self) -> &[Rule] {
        let modified = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        // A missing file has no time, so it is looked for again on every key until it appears.
        if modified != self.modified || modified.is_none() {
            self.modified = modified;
            match Store::load_from(&self.path) {
                Ok(st) => {
                    self.rules = typed::rules(&st);
                    self.broken = false;
                }
                Err(e) if !self.broken => {
                    eprintln!("texpander: {}: {e}; keeping the keywords read before", self.path.display());
                    self.broken = true;
                }
                Err(_) => {}
            }
        }
        &self.rules
    }
}

pub fn run(explicit: Vec<PathBuf>) -> ExitCode {
    let (tx, rx) = mpsc::channel();
    let mut open = HashSet::new();
    let failed = open_devices(&explicit, &mut open, &tx);
    if open.is_empty() {
        if failed.is_empty() {
            eprintln!("texpander: no keyboard found in /dev/input");
        }
        for (path, e) in failed {
            eprintln!("texpander: can't read {}: {e}", path.display());
        }
        eprintln!(
            "texpander: auto-expand needs read access to /dev/input: add yourself to the input group \
             or add a udev rule (see the README), then log out and back in"
        );
        return ExitCode::from(2);
    }

    let stdin_tx = tx.clone();
    thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if stdin_tx.send(Msg::Control(line.trim().to_string())).is_err() {
                return;
            }
        }
        let _ = stdin_tx.send(Msg::StdinClosed);
    });

    let mut keys = Keys::new(caps_lock_on());
    let mut matcher = Matcher::default();
    let mut words = Words::default();
    let mut active = false;
    let mut bamboo = false;
    let mut emoji = false;
    let mut after_hit = false;
    let mut rules = Rules { path: store::path(), modified: None, rules: vec![], broken: false };
    let mut out = io::stdout().lock();
    loop {
        match rx.recv_timeout(RESCAN) {
            Err(RecvTimeoutError::Timeout) => {
                open_devices(&explicit, &mut open, &tx);
            }
            Err(RecvTimeoutError::Disconnected) | Ok(Msg::StdinClosed) => return ExitCode::SUCCESS,
            Ok(Msg::Gone(path)) => {
                open.remove(&path);
                matcher.reset();
                words.reset();
            }
            Ok(Msg::Control(c)) => {
                match c.as_str() {
                    "on" => (active, bamboo) = (true, false),
                    "vi" => (active, bamboo) = (true, true),
                    "off" => active = false,
                    "emoji" => emoji = true,
                    "noemoji" => emoji = false,
                    _ => {} // "reset", or a word from a newer extension
                }
                matcher.reset();
                words.reset();
            }
            Ok(Msg::Event(e)) => {
                let Some(t) = keys.event(e) else { continue };
                if !active {
                    continue;
                }
                let mut hit = match t {
                    Typed::Char(_) => matcher.feed(t, rules.get()),
                    _ => matcher.feed(t, &[]),
                };
                // Emoji shortcodes are for English input only: Bamboo would change their letters.
                let mut emoji_hit = None;
                if hit.is_none() && emoji && !bamboo && t == Typed::Char(':') {
                    emoji_hit = matcher.emoji().map(|(h, e)| {
                        hit = Some(h);
                        e
                    });
                }
                words.feed(t);
                if std::mem::take(&mut after_hit)
                    && writeln!(out, "{}", serde_json::json!({ "typed": true })).and_then(|_| out.flush()).is_err()
                {
                    return ExitCode::SUCCESS;
                }
                if let Some(h) = hit {
                    let mut line = serde_json::json!({ "keyword": h.keyword, "erase": h.erase, "suffix": h.suffix });
                    if let Some(e) = emoji_hit {
                        line["emoji"] = e.into();
                    }
                    let split = words.split(h.erase);
                    words.reset();
                    if bamboo {
                        let Some(s) = split else { continue };
                        line["bamboo"] = serde_json::json!({ "direct": s.direct, "ime": s.ime });
                    }
                    if writeln!(out, "{line}").and_then(|_| out.flush()).is_err() {
                        return ExitCode::SUCCESS; // the extension is gone
                    }
                    after_hit = true;
                }
            }
        }
    }
}

/// Open the devices not open yet: the ones given, or the keyboards and pointers the kernel lists.
/// Each gets a thread that sends its events. Returns the ones that could not be opened.
fn open_devices(explicit: &[PathBuf], open: &mut HashSet<PathBuf>, tx: &Sender<Msg>) -> Vec<(PathBuf, io::Error)> {
    let paths: Vec<PathBuf> = if explicit.is_empty() {
        let list = std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default();
        evdev::devices(&list).into_iter().map(|d| d.path).collect()
    } else {
        explicit.to_vec()
    };
    let mut failed = vec![];
    for path in paths {
        if open.contains(&path) {
            continue;
        }
        match File::open(&path) {
            Ok(file) => {
                open.insert(path.clone());
                let tx = tx.clone();
                thread::spawn(move || read_events(path, file, tx));
            }
            Err(e) => failed.push((path, e)),
        }
    }
    failed
}

fn read_events(path: PathBuf, mut file: File, tx: Sender<Msg>) {
    let mut buf = [0u8; evdev::EVENT_SIZE];
    while file.read_exact(&mut buf).is_ok() {
        if tx.send(Msg::Event(evdev::decode(&buf))).is_err() {
            return;
        }
    }
    let _ = tx.send(Msg::Gone(path)); // unplugged: looked for again at the next rescan
}

/// Whether Caps Lock is on now, from its LED; off when that can't be read.
fn caps_lock_on() -> bool {
    let Ok(leds) = std::fs::read_dir("/sys/class/leds") else { return false };
    leds.flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with("::capslock"))
        .any(|e| led_on(&e.path().join("brightness")))
}

fn led_on(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|b| b.trim().parse::<u32>().is_ok_and(|v| v > 0))
}
