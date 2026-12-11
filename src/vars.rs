//! Snippet variables (TEX-11, TEX-23), in Beeftext's `#{name}` / `#{name:arg}` syntax so imported
//! Beeftext snippets keep working:
//!
//! - `#{clipboard}`: the clipboard text at insert time.
//! - `#{date}`, `#{time}`, `#{dateTime}`: now, as `yyyy-MM-dd`, `HH:mm:ss` and both.
//! - `#{dateTime:fmt}`: now, in a Qt date format such as `dd/MM/yyyy HH:mm` (Beeftext's).
//! - `#{cursor}`: where the cursor is left after inserting. Only the first one counts.
//! - `#{input:prompt}`: asks for a value when the snippet is picked. One answer per prompt text.
//! - `#{combo:kw}`: the content of the snippet with keyword `kw`, its own variables expanded.
//! - `#{envVar:NAME}`: the environment variable NAME, empty when it is not set.
//! - `#{shell:cmd}`: what `sh -c cmd` prints, without trailing line breaks. Off until the user
//!   switches it on (`Settings::shell`); while off, the variable is left as it is.
//! - `#{key:name}`, `#{key:name:n}`: press a key (Enter, Tab, Left, F5, …) once or n times.
//! - `#{shortcut:Ctrl+Shift+k}`: press a key with modifiers.
//! - `#{delay:ms}`: wait before going on, at most 10 seconds each.
//! - `#{upper:var}`, `#{lower:var}`, `#{trim:var}`: another variable's text in upper or lower
//!   case, or without the spaces around it: `#{upper:clipboard}`, `#{trim:input:Name}`.
//!
//! Unknown variables are left as they are. A variable ends at the first `}`.
//!
//! Keys and delays split a snippet into steps: the shell side pastes each run of text, presses
//! the keys and waits, in order (`Step`). A snippet marked HTML (TEX-24) gives each run of text as
//! HTML and as plain text; the values of variables are escaped in its HTML.

use crate::store::Store;
use jiff::ZonedDateTime as Zoned;
use std::collections::HashMap;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;
use unicode_segmentation::UnicodeSegmentation;

/// How deep `#{combo:…}` may nest; also stops a combo that includes itself.
const MAX_DEPTH: usize = 8;
/// At most this many steps in one snippet, so a runaway snippet can't hold the keyboard.
pub const MAX_STEPS: usize = 200;
/// Longest `#{delay:…}`.
pub const MAX_DELAY_MS: u32 = 10_000;
/// Most presses of one `#{key:name:n}`.
pub const MAX_TIMES: u32 = 100;
/// How long `#{shell:…}` may run before it is stopped.
const SHELL_TIMEOUT: Duration = Duration::from_secs(5);
/// Most bytes of `#{shell:…}` output kept.
const MAX_SHELL_OUTPUT: u64 = 1024 * 1024;
/// Marks `#{cursor}` while text is built; a private-use character no keyboard types.
const CURSOR: char = '\u{E000}';

pub struct Context<'a> {
    pub store: &'a Store,
    pub now: Zoned,
    pub clipboard: String,
    /// Answers to `#{input:…}` prompts, by prompt text. A missing answer inserts nothing.
    pub answers: &'a HashMap<String, String>,
    /// Whether `#{shell:…}` may run its command (`Settings::shell`).
    pub shell: bool,
}

/// One thing the shell side does, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Paste this text; `html` is the same text as HTML for a rich text snippet.
    Text { text: String, html: Option<String> },
    /// Press these keys together (pressed in order, released in reverse), `times` times. Names
    /// are X keysym names, such as `Return`, `Control_L` or `a`.
    Keys { keys: Vec<String>, times: u32 },
    /// Wait this many milliseconds.
    Delay { ms: u32 },
}

impl Step {
    pub fn to_json(&self) -> serde_json::Value {
        match self {
            Step::Text { text, html: None } => serde_json::json!({ "text": text }),
            Step::Text { text, html: Some(h) } => serde_json::json!({ "text": text, "html": h }),
            Step::Keys { keys, times } => serde_json::json!({ "keys": keys, "times": times }),
            Step::Delay { ms } => serde_json::json!({ "delay": ms }),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Expansion {
    /// All the text, as plain text.
    pub text: String,
    /// Grapheme clusters after the `#{cursor}` mark: how many times to press Left once every step
    /// is done. 0 when there is no mark, or when a key press comes after it (the keys may have
    /// moved the cursor).
    pub cursor_back: usize,
    pub steps: Vec<Step>,
}

impl Expansion {
    /// Whether there is more to do than paste one run of text.
    pub fn has_actions(&self) -> bool {
        self.steps.iter().any(|s| !matches!(s, Step::Text { .. }))
    }

    /// The HTML of a rich text snippet that is one run of text.
    pub fn html(&self) -> Option<&str> {
        match self.steps.as_slice() {
            [Step::Text { html: Some(h), .. }] => Some(h),
            _ => None,
        }
    }
}

enum Token<'a> {
    Text(&'a str),
    Var { name: &'a str, arg: Option<&'a str>, raw: &'a str },
}

fn split_var(body: &str) -> (&str, Option<&str>) {
    match body.split_once(':') {
        Some((n, a)) => (n, Some(a)),
        None => (body, None),
    }
}

fn tokens(mut s: &str) -> impl Iterator<Item = Token<'_>> {
    std::iter::from_fn(move || {
        if s.is_empty() {
            return None;
        }
        let Some(start) = s.find("#{") else {
            return Some(Token::Text(std::mem::take(&mut s)));
        };
        if start > 0 {
            let (text, rest) = s.split_at(start);
            s = rest;
            return Some(Token::Text(text));
        }
        let Some(end) = s.find('}') else {
            return Some(Token::Text(std::mem::take(&mut s)));
        };
        let (raw, rest) = s.split_at(end + 1);
        s = rest;
        let (name, arg) = split_var(&raw[2..raw.len() - 1]);
        Some(Token::Var { name, arg, raw })
    })
}

/// Distinct `#{input:…}` prompts in the order the user meets them, nested combos included.
pub fn prompts(content: &str, store: &Store) -> Vec<String> {
    let mut out = Vec::new();
    collect_prompts(content, store, 0, &mut out);
    out
}

fn collect_prompts(content: &str, store: &Store, depth: usize, out: &mut Vec<String>) {
    for t in tokens(content) {
        if let Token::Var { name, arg, .. } = t {
            collect_var(name, arg, store, depth, out);
        }
    }
}

fn collect_var(name: &str, arg: Option<&str>, store: &Store, depth: usize, out: &mut Vec<String>) {
    match (name, arg) {
        ("input", Some(p)) => {
            if !out.iter().any(|q| q == p) {
                out.push(p.to_string());
            }
        }
        ("combo", Some(kw)) if depth < MAX_DEPTH => {
            if let Some(i) = store.find(kw) {
                collect_prompts(&store.snippets[i].content, store, depth + 1, out);
            }
        }
        ("upper" | "lower" | "trim", Some(inner)) if depth < MAX_DEPTH => {
            let (n, a) = split_var(inner);
            collect_var(n, a, store, depth + 1, out);
        }
        _ => {}
    }
}

/// The text being built: finished steps and the run of text after them.
struct Out {
    /// The run is HTML (a rich text snippet).
    rich: bool,
    steps: Vec<Step>,
    run: String,
    cursor: bool,
}

impl Out {
    fn new(rich: bool) -> Self {
        Self { rich, steps: vec![], run: String::new(), cursor: false }
    }

    /// Snippet text as written: HTML in a rich snippet, plain text otherwise.
    fn literal(&mut self, s: &str) {
        self.run.extend(s.chars().filter(|&c| c != CURSOR));
    }

    /// A variable's value, which is plain text: escaped in a rich snippet.
    fn value(&mut self, s: &str) {
        let s: String = s.chars().filter(|&c| c != CURSOR).collect();
        if self.rich {
            self.run.push_str(&escape_html(&s).replace('\n', "<br>"));
        } else {
            self.run.push_str(&s);
        }
    }

    fn cursor(&mut self) {
        if !self.cursor {
            self.cursor = true;
            self.run.push(CURSOR);
        }
    }

    fn action(&mut self, step: Step) {
        self.flush();
        if self.steps.len() < MAX_STEPS {
            self.steps.push(step);
        }
    }

    fn flush(&mut self) {
        if self.run.is_empty() {
            return;
        }
        let run = std::mem::take(&mut self.run);
        if self.steps.len() >= MAX_STEPS {
            return;
        }
        self.steps.push(if self.rich {
            Step::Text { text: html_to_text(&run), html: Some(run) }
        } else {
            Step::Text { text: run, html: None }
        });
    }

    /// All the text as plain text, with no cursor mark: for a value made of variables.
    fn plain(mut self) -> String {
        self.flush();
        self.steps
            .into_iter()
            .filter_map(|s| match s {
                Step::Text { text, .. } => Some(text.replace(CURSOR, "")),
                _ => None,
            })
            .collect()
    }

    fn finish(mut self) -> Expansion {
        self.flush();
        let mut cursor_back = 0;
        // Counting the text after the mark; stops for good at a key press after it.
        let mut counting = false;
        let mut seen = false;
        for step in &mut self.steps {
            match step {
                Step::Text { text, html } => {
                    if counting {
                        cursor_back += text.graphemes(true).count();
                    } else if !seen && let Some(at) = text.find(CURSOR) {
                        (seen, counting) = (true, true);
                        cursor_back = text[at + CURSOR.len_utf8()..].graphemes(true).count();
                    }
                    text.retain(|c| c != CURSOR);
                    if let Some(h) = html {
                        h.retain(|c| c != CURSOR);
                    }
                }
                // The keys may move the cursor: the mark can't be reached by counting.
                Step::Keys { .. } if counting => (counting, cursor_back) = (false, 0),
                _ => {}
            }
        }
        let text = self
            .steps
            .iter()
            .filter_map(|s| match s {
                Step::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        Expansion { text, cursor_back, steps: self.steps }
    }
}

/// Expand `content`; `rich` says it is HTML (TEX-24).
pub fn expand(content: &str, rich: bool, cx: &Context) -> Expansion {
    let mut out = Out::new(rich);
    expand_into(content, cx, 0, &mut out);
    out.finish()
}

fn expand_into(content: &str, cx: &Context, depth: usize, out: &mut Out) {
    for t in tokens(content) {
        match t {
            Token::Text(s) => out.literal(s),
            Token::Var { name, arg, raw } => expand_var(name, arg, raw, cx, depth, out),
        }
    }
}

fn expand_var(name: &str, arg: Option<&str>, raw: &str, cx: &Context, depth: usize, out: &mut Out) {
    match (name, arg) {
        ("clipboard", None) => out.value(&cx.clipboard),
        ("date", None) => out.value(&qt_format(&cx.now, "yyyy-MM-dd")),
        ("time", None) => out.value(&qt_format(&cx.now, "HH:mm:ss")),
        ("dateTime", None) => out.value(&qt_format(&cx.now, "yyyy-MM-dd HH:mm:ss")),
        ("dateTime", Some(fmt)) => out.value(&qt_format(&cx.now, fmt)),
        ("cursor", None) => out.cursor(),
        ("input", Some(p)) => out.value(cx.answers.get(p).map_or("", String::as_str)),
        ("combo", Some(kw)) => {
            let Some(i) = cx.store.find(kw).filter(|_| depth < MAX_DEPTH) else { return };
            let s = &cx.store.snippets[i];
            if s.html == out.rich {
                expand_into(&s.content, cx, depth + 1, out);
            } else {
                // Plain text into HTML is escaped; HTML into plain text keeps only its text.
                let mut sub = Out::new(s.html);
                expand_into(&s.content, cx, depth + 1, &mut sub);
                out.value(&sub.plain());
            }
        }
        ("envVar", Some(var)) => out.value(&std::env::var(var).unwrap_or_default()),
        ("shell", Some(cmd)) if cx.shell => out.value(&run_shell(cmd)),
        ("shell", Some(_)) => {
            eprintln!("texpander: #{{shell:…}} is off, so it was left as it is; see `texpander settings`");
            out.literal(raw);
        }
        ("key", Some(spec)) => match parse_key(spec) {
            Some(step) => out.action(step),
            None => out.literal(raw),
        },
        ("shortcut", Some(spec)) => match parse_shortcut(spec) {
            Some(step) => out.action(step),
            None => out.literal(raw),
        },
        ("delay", Some(ms)) => match ms.trim().parse::<u32>() {
            Ok(ms) => out.action(Step::Delay { ms: ms.min(MAX_DELAY_MS) }),
            Err(_) => out.literal(raw),
        },
        ("upper" | "lower" | "trim", Some(inner)) => {
            let (n, a) = split_var(inner);
            // A #{shell:…} that is off is left as written, whatever is wrapped around it.
            if depth >= MAX_DEPTH || !has_value(n, a) || (!cx.shell && chain_end(n, a) == "shell") {
                return out.literal(raw);
            }
            let mut sub = Out::new(false);
            expand_var(n, a, raw, cx, depth + 1, &mut sub);
            let v = sub.plain();
            out.value(&match name {
                "upper" => v.to_uppercase(),
                "lower" => v.to_lowercase(),
                _ => v.trim().to_string(),
            });
        }
        _ => out.literal(raw),
    }
}

/// The variable that `upper`, `lower` and `trim` wrap in the end: `shell` for `trim:upper:shell:x`.
fn chain_end<'a>(mut name: &'a str, mut arg: Option<&'a str>) -> &'a str {
    while let ("upper" | "lower" | "trim", Some(inner)) = (name, arg) {
        (name, arg) = split_var(inner);
    }
    name
}

/// Whether `#{name:arg}` is a variable that gives text, which upper, lower and trim can change.
fn has_value(name: &str, arg: Option<&str>) -> bool {
    matches!(
        (name, arg),
        ("clipboard" | "date" | "time" | "dateTime", None)
            | ("dateTime" | "input" | "combo" | "envVar" | "shell" | "upper" | "lower" | "trim", Some(_))
    )
}

/// A key by a friendly name, as an X keysym name: Enter, Tab, Esc, Space, Backspace, Delete,
/// Insert, Home, End, PageUp, PageDown, Up, Down, Left, Right, F1 to F24, a letter or a digit.
fn key_name(s: &str) -> Option<String> {
    let l = s.trim().to_ascii_lowercase();
    let named = match l.as_str() {
        "enter" | "return" => "Return",
        "tab" => "Tab",
        "esc" | "escape" => "Escape",
        "space" => "space",
        "backspace" => "BackSpace",
        "delete" | "del" => "Delete",
        "insert" | "ins" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" | "pgup" => "Page_Up",
        "pagedown" | "pgdown" | "pgdn" => "Page_Down",
        "up" => "Up",
        "down" => "Down",
        "left" => "Left",
        "right" => "Right",
        _ => "",
    };
    if !named.is_empty() {
        return Some(named.into());
    }
    if let Some(n) = l.strip_prefix('f').and_then(|n| n.parse::<u8>().ok())
        && (1..=24).contains(&n)
    {
        return Some(format!("F{n}"));
    }
    let mut chars = l.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphanumeric() => Some(c.to_string()),
        _ => None,
    }
}

fn modifier(s: &str) -> Option<&'static str> {
    match s.trim().to_ascii_lowercase().as_str() {
        "ctrl" | "control" => Some("Control_L"),
        "shift" => Some("Shift_L"),
        "alt" => Some("Alt_L"),
        "super" | "win" | "meta" | "cmd" => Some("Super_L"),
        _ => None,
    }
}

/// `name` or `name:n`.
fn parse_key(spec: &str) -> Option<Step> {
    let (name, times) = match spec.split_once(':') {
        Some((n, t)) => (n, t.trim().parse::<u32>().ok()?),
        None => (spec, 1),
    };
    Some(Step::Keys { keys: vec![key_name(name)?], times: times.clamp(1, MAX_TIMES) })
}

/// `Ctrl+Shift+k`: modifiers, then one key.
fn parse_shortcut(spec: &str) -> Option<Step> {
    let parts: Vec<&str> = spec.split('+').collect();
    let (key, mods) = parts.split_last()?;
    let mut keys = Vec::new();
    for m in mods {
        let m = modifier(m)?.to_string();
        if !keys.contains(&m) {
            keys.push(m);
        }
    }
    keys.push(key_name(key)?);
    Some(Step::Keys { keys, times: 1 })
}

/// Run `sh -c cmd` and return what it prints, without trailing line breaks. It gets no input,
/// and it and anything it starts are stopped after `SHELL_TIMEOUT`.
fn run_shell(cmd: &str) -> String {
    use std::os::unix::process::CommandExt;
    let mut c = Command::new("sh");
    c.arg("-c").arg(cmd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).process_group(0);
    if let Some(home) = std::env::var_os("HOME") {
        c.current_dir(home);
    }
    let mut child = match c.spawn() {
        Ok(child) => child,
        Err(e) => {
            eprintln!("texpander: #{{shell:…}} could not start sh: {e}");
            return String::new();
        }
    };
    let Some(mut stdout) = child.stdout.take() else { return String::new() };
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = (&mut stdout).take(MAX_SHELL_OUTPUT).read_to_end(&mut buf);
        let _ = tx.send(buf);
    });
    let got = rx.recv_timeout(SHELL_TIMEOUT);
    // Stop it and its children: it may still run after closing its output, or be stuck.
    // SAFETY: kill(2) on our own child's process group; the child is not reaped yet, so its id
    // still names that group.
    unsafe {
        libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL);
    }
    let _ = child.wait();
    match got {
        Ok(buf) => String::from_utf8_lossy(&buf).trim_end_matches(['\n', '\r']).to_string(),
        Err(_) => {
            eprintln!("texpander: #{{shell:…}} took more than {} seconds and was stopped", SHELL_TIMEOUT.as_secs());
            String::new()
        }
    }
}

pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// The plain text of an HTML fragment, for apps that only take plain text: tags dropped, `<br>`
/// and block ends made line breaks, white space collapsed, entities decoded.
pub fn html_to_text(html: &str) -> String {
    const BLOCKS: &[&str] =
        &["p", "div", "li", "ul", "ol", "tr", "table", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "pre", "hr"];
    let mut out = String::new();
    let trim_spaces = |out: &mut String| {
        while out.ends_with(' ') {
            out.pop();
        }
    };
    let mut rest = html;
    while let Some(c) = rest.chars().next() {
        if c == '<' {
            if let Some(after) = rest.strip_prefix("<!--") {
                rest = after.find("-->").map_or("", |p| &after[p + 3..]);
                continue;
            }
            let Some(end) = rest.find('>') else {
                out.push_str(rest); // not a tag after all
                break;
            };
            let tag = &rest[1..end];
            rest = &rest[end + 1..];
            let closing = tag.starts_with('/');
            let name: String = tag
                .trim_start_matches('/')
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect::<String>()
                .to_ascii_lowercase();
            if name == "br" {
                trim_spaces(&mut out);
                out.push('\n');
            } else if BLOCKS.contains(&name.as_str()) {
                trim_spaces(&mut out);
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
            } else if !closing && (name == "script" || name == "style") {
                let close = format!("</{name}");
                rest = rest.to_ascii_lowercase().find(&close).map_or("", |p| &rest[p..]);
            }
            continue;
        }
        if c == '&'
            && let Some(semi) = rest[1..].find(';').filter(|&p| p <= 10)
            && let Some(decoded) = entity(&rest[1..semi + 1])
        {
            out.push(decoded);
            rest = &rest[semi + 2..];
            continue;
        }
        if c.is_whitespace() {
            if !out.is_empty() && !out.ends_with([' ', '\n']) {
                out.push(' ');
            }
        } else {
            out.push(c);
        }
        rest = &rest[c.len_utf8()..];
    }
    out.trim_end_matches([' ', '\n']).to_string()
}

fn entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        _ => {
            let n = name.strip_prefix('#')?;
            let code = match n.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => n.parse().ok()?,
            };
            char::from_u32(code)?
        }
    })
}

const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Format `t` with a Qt date-time format string (what Beeftext uses): d dd ddd dddd, M MM MMM
/// MMMM, yy yyyy, h hh H HH, m mm, s ss, z zzz, AP ap A a, t, and 'quoted text'.
/// Day and month names are English.
/// Whether `fmt` has an AP/ap/A/a field outside quoted text, which switches h to 12-hour.
fn has_am_pm(chars: &[char]) -> bool {
    let mut quoted = false;
    for &c in chars {
        match c {
            // '' toggles twice, so it leaves the state as it was, as the formatter does.
            '\'' => quoted = !quoted,
            'A' | 'a' if !quoted => return true,
            _ => {}
        }
    }
    false
}

pub fn qt_format(t: &Zoned, fmt: &str) -> String {
    let chars: Vec<char> = fmt.chars().collect();
    let twelve = has_am_pm(&chars);
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            // 'text' is literal; '' is a quote, outside or inside quoted text.
            if chars.get(i + 1) == Some(&'\'') {
                out.push('\'');
                i += 2;
                continue;
            }
            i += 1;
            while i < chars.len() {
                if chars[i] == '\'' {
                    if chars.get(i + 1) == Some(&'\'') {
                        out.push('\'');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                out.push(chars[i]);
                i += 1;
            }
            continue;
        }
        let run = chars[i..].iter().take_while(|&&x| x == c).count();
        let (n, s) = match c {
            'd' => {
                let n = run.min(4);
                let day = t.day();
                let wd = DAYS[t.weekday().to_monday_zero_offset() as usize];
                (
                    n,
                    match n {
                        1 => day.to_string(),
                        2 => format!("{day:02}"),
                        3 => wd[..3].to_string(),
                        _ => wd.to_string(),
                    },
                )
            }
            'M' => {
                let n = run.min(4);
                let m = t.month();
                let name = MONTHS[m as usize - 1];
                (
                    n,
                    match n {
                        1 => m.to_string(),
                        2 => format!("{m:02}"),
                        3 => name[..3].to_string(),
                        _ => name.to_string(),
                    },
                )
            }
            'y' if run >= 4 => (4, format!("{:04}", t.year())),
            'y' if run >= 2 => (2, format!("{:02}", t.year().rem_euclid(100))),
            'h' | 'H' => {
                let n = run.min(2);
                let h = t.hour();
                let h = if c == 'h' && twelve { (h + 11) % 12 + 1 } else { h };
                (n, if n == 1 { h.to_string() } else { format!("{h:02}") })
            }
            'm' | 's' => {
                let n = run.min(2);
                let v = if c == 'm' { t.minute() } else { t.second() };
                (n, if n == 1 { v.to_string() } else { format!("{v:02}") })
            }
            'z' if run >= 3 => (3, format!("{:03}", t.millisecond())),
            'z' => (1, t.millisecond().to_string()),
            'A' | 'a' => {
                let pm = t.hour() >= 12;
                let n = if chars.get(i + 1) == Some(&if c == 'A' { 'P' } else { 'p' }) { 2 } else { 1 };
                let s = if pm { "PM" } else { "AM" };
                (n, if c == 'A' { s.to_string() } else { s.to_lowercase() })
            }
            't' => (1, t.strftime("%Z").to_string()),
            _ => (1, c.to_string()),
        };
        out.push_str(&s);
        i += n;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Snippet;

    fn at(s: &str) -> Zoned {
        s.parse().unwrap()
    }

    fn store() -> Store {
        let s = |k: &str, c: &str| Snippet { keyword: k.into(), content: c.into(), ..Default::default() };
        Store {
            snippets: vec![
                s(";sig", "Best,\n#{input:Your name}"),
                s(";loop", "x#{combo:;loop}"),
                s(";hi", "Hi #{input:To}, #{combo:;sig}"),
            ],
            ..Default::default()
        }
    }

    fn run(content: &str, answers: &[(&str, &str)]) -> Expansion {
        let store = store();
        let answers = answers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let cx = Context {
            store: &store,
            now: at("2026-03-07T14:05:09.042+07:00[Asia/Ho_Chi_Minh]"),
            clipboard: "CLIP".into(),
            answers: &answers,
            shell: false,
        };
        expand(content, false, &cx)
    }

    #[test]
    fn qt_formats() {
        let t = at("2026-03-07T14:05:09.042+07:00[Asia/Ho_Chi_Minh]");
        assert_eq!(qt_format(&t, "dd/MM/yyyy HH:mm:ss.zzz"), "07/03/2026 14:05:09.042");
        assert_eq!(qt_format(&t, "d M yy h:m:s"), "7 3 26 14:5:9");
        assert_eq!(qt_format(&t, "dddd, d MMMM yyyy"), "Saturday, 7 March 2026");
        assert_eq!(qt_format(&t, "ddd MMM h:mm AP"), "Sat Mar 2:05 PM");
        assert_eq!(qt_format(&t, "h:mm ap"), "2:05 pm");
        assert_eq!(qt_format(&t, "'Today is' dd 'o''clock' ''"), "Today is 07 o'clock '");
        assert_eq!(qt_format(&t, "t"), "+07");
        // An "a" in quoted text is a letter, not the AM/PM field, so h stays 24-hour.
        assert_eq!(qt_format(&t, "'at' h:mm"), "at 14:05");
        assert_eq!(qt_format(&t, "'it''s at' h:mm"), "it's at 14:05");
        assert_eq!(qt_format(&t, "'at' h:mm a"), "at 2:05 pm");
    }

    #[test]
    fn expands_builtins() {
        assert_eq!(run("#{date} #{time}", &[]).text, "2026-03-07 14:05:09");
        assert_eq!(run("#{dateTime}", &[]).text, "2026-03-07 14:05:09");
        assert_eq!(run("[#{clipboard}]", &[]).text, "[CLIP]");
        assert_eq!(run("#{dateTime:yyyy}", &[]).text, "2026");
    }

    #[test]
    fn unknown_and_broken_variables_stay() {
        assert_eq!(run("#{nope} #{upper:x} #{combo:;missing}| #{open", &[]).text, "#{nope} #{upper:x} | #{open");
    }

    #[test]
    fn cursor_counts_graphemes_after_it() {
        let e = run("<b>#{cursor}địa chỉ</b>", &[]);
        assert_eq!(e.text, "<b>địa chỉ</b>");
        assert_eq!(e.cursor_back, 11);
        let e = run("a#{cursor}b#{cursor}c", &[]);
        assert_eq!((e.text.as_str(), e.cursor_back), ("abc", 2));
        assert_eq!(run("plain", &[]).cursor_back, 0);
    }

    #[test]
    fn combos_nest_and_stop_on_loops() {
        assert_eq!(run("#{combo:;hi}", &[("To", "An"), ("Your name", "Do")]).text, "Hi An, Best,\nDo");
        assert_eq!(run("#{combo:;loop}", &[]).text, "x".repeat(MAX_DEPTH));
    }

    #[test]
    fn prompts_are_distinct_and_include_combos() {
        assert_eq!(prompts("#{input:To} #{combo:;hi} #{input:To}", &store()), vec!["To", "Your name"]);
        assert!(prompts("#{combo:;loop}", &store()).is_empty());
        assert_eq!(run("#{input:Missing}!", &[]).text, "!");
    }

    fn run_with(content: &str, rich: bool, shell: bool, answers: &[(&str, &str)]) -> Expansion {
        let mut store = store();
        let s =
            |k: &str, c: &str, html: bool| Snippet { keyword: k.into(), content: c.into(), html, ..Default::default() };
        store.snippets.push(s(";rich", "<b>#{clipboard}</b>", true));
        store.snippets.push(s(";plain", "a<b", false));
        let answers = answers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let cx = Context {
            store: &store,
            now: at("2026-03-07T14:05:09.042+07:00[Asia/Ho_Chi_Minh]"),
            clipboard: " Clip <x> ".into(),
            answers: &answers,
            shell,
        };
        expand(content, rich, &cx)
    }

    fn keys(k: &[&str], times: u32) -> Step {
        Step::Keys { keys: k.iter().map(|k| k.to_string()).collect(), times }
    }

    #[test]
    fn env_and_case_variables() {
        let path = std::env::var("PATH").unwrap_or_default();
        assert_eq!(run_with("#{envVar:PATH}", false, false, &[]).text, path);
        assert_eq!(run_with("[#{envVar:TEXPANDER_SURELY_NOT_SET}]", false, false, &[]).text, "[]");
        assert_eq!(
            run_with("#{upper:clipboard}|#{lower:clipboard}|#{trim:clipboard}", false, false, &[]).text,
            " CLIP <X> | clip <x> |Clip <x>"
        );
        assert_eq!(run_with("#{trim:upper:clipboard}", false, false, &[]).text, "CLIP <X>");
        assert_eq!(run_with("#{upper:input:Who}!", false, false, &[("Who", "an")]).text, "AN!");
        assert_eq!(run_with("#{upper:dateTime:MMM}", false, false, &[]).text, "MAR");
        assert_eq!(prompts("#{trim:upper:input:Who}", &store()), vec!["Who"]);
        // upper of something that is not a variable stays as written
        assert_eq!(run_with("#{upper:x} #{lower:cursor}", false, false, &[]).text, "#{upper:x} #{lower:cursor}");
    }

    #[test]
    fn keys_shortcuts_and_delays_make_steps() {
        let e = run_with("Hi#{key:Tab}there#{key:enter:2}#{delay:250}#{shortcut:Ctrl+Shift+k}", false, false, &[]);
        assert_eq!(e.text, "Hithere");
        assert!(e.has_actions());
        assert_eq!(
            e.steps,
            vec![
                Step::Text { text: "Hi".into(), html: None },
                keys(&["Tab"], 1),
                Step::Text { text: "there".into(), html: None },
                keys(&["Return"], 2),
                Step::Delay { ms: 250 },
                keys(&["Control_L", "Shift_L", "k"], 1),
            ]
        );
        assert_eq!(run_with("#{delay:999999}", false, false, &[]).steps, vec![Step::Delay { ms: MAX_DELAY_MS }]);
        assert_eq!(run_with("#{key:F5:1000}", false, false, &[]).steps, vec![keys(&["F5"], MAX_TIMES)]);
        assert_eq!(run_with("#{shortcut:alt+F4}", false, false, &[]).steps, vec![keys(&["Alt_L", "F4"], 1)]);
        let bad = "#{key:Nope}#{key:Tab:x}#{shortcut:Ctrl}#{shortcut:Hyper+a}#{delay:soon}";
        let e = run_with(bad, false, false, &[]);
        assert_eq!((e.text.as_str(), e.has_actions()), (bad, false), "bad keys are left as written");
        let many = "#{key:Tab}".repeat(MAX_STEPS + 10);
        assert_eq!(run_with(&many, false, false, &[]).steps.len(), MAX_STEPS);
    }

    #[test]
    fn cursor_with_steps() {
        let e = run_with("a#{cursor}b#{delay:10}cd", false, false, &[]);
        assert_eq!((e.text.as_str(), e.cursor_back), ("abcd", 3), "text after a delay still counts");
        let e = run_with("a#{cursor}b#{key:Tab}c", false, false, &[]);
        assert_eq!(e.cursor_back, 0, "a key after the mark may move the cursor");
        let e = run_with("a#{key:Tab}b#{cursor}cd", false, false, &[]);
        assert_eq!(e.cursor_back, 2, "a key before the mark is fine");
    }

    #[test]
    fn shell_runs_only_when_switched_on() {
        let off = run_with("[#{shell:echo hi}]", false, false, &[]);
        assert_eq!(off.text, "[#{shell:echo hi}]");
        let off = run_with("#{upper:trim:shell:echo hi}", false, false, &[]);
        assert_eq!(off.text, "#{upper:trim:shell:echo hi}", "left as written, case and all");
        let on = run_with("[#{shell:printf 'a:b\\n\\n'}]", false, true, &[]);
        assert_eq!(on.text, "[a:b]", "output kept, trailing line breaks dropped");
        assert_eq!(run_with("#{upper:shell:echo hi}", false, true, &[]).text, "HI");
        assert_eq!(run_with("[#{shell:exit 3}]", false, true, &[]).text, "[]");
        let rich = run_with("<i>#{shell:echo '<b>'}</i>", true, true, &[]);
        assert_eq!(rich.html(), Some("<i>&lt;b&gt;</i>"), "shell output is escaped in HTML");
    }

    #[test]
    fn rich_text_escapes_values_and_gives_plain_text() {
        let e = run_with(
            "<p>Hi <b>#{input:Who}</b>,</p><p>#{clipboard}#{cursor}!</p>",
            true,
            false,
            &[("Who", "A & B\nC")],
        );
        assert_eq!(e.html(), Some("<p>Hi <b>A &amp; B<br>C</b>,</p><p> Clip &lt;x&gt; !</p>"));
        assert_eq!(e.text, "Hi A & B\nC,\nClip <x> !");
        assert_eq!(e.cursor_back, 1);
        // A plain snippet inside a rich one is escaped; a rich one inside a plain one is its text.
        assert_eq!(run_with("<i>#{combo:;plain}</i>", true, false, &[]).html(), Some("<i>a&lt;b</i>"));
        assert_eq!(run_with("[#{combo:;rich}]", false, false, &[]).text, "[Clip <x>]");
        let e = run_with("<b>x</b>#{key:Tab}<i>y</i>", true, false, &[]);
        assert_eq!(e.html(), None, "steps carry their own HTML");
        assert_eq!(e.steps[0], Step::Text { text: "x".into(), html: Some("<b>x</b>".into()) });
    }

    #[test]
    fn html_to_plain_text() {
        assert_eq!(html_to_text("<b>Bold</b> &amp; <i>co</i>"), "Bold & co");
        assert_eq!(html_to_text("<p>One</p>\n  <p>Two  words</p>"), "One\nTwo words");
        assert_eq!(html_to_text("a<br>b<br/><br>c"), "a\nb\n\nc");
        assert_eq!(html_to_text("<ul><li>x</li><li>y</li></ul>"), "x\ny");
        assert_eq!(html_to_text("&lt;tag&gt; &#65;&#x1F600; &unknown; &"), "<tag> A\u{1F600} &unknown; &");
        assert_eq!(html_to_text("<style>p{}</style><script>x<y</script>ok<!-- no -->"), "ok");
        assert_eq!(html_to_text("1 < 2"), "1 < 2");
        assert_eq!(escape_html("<a href=\"x\">&'"), "&lt;a href=&quot;x&quot;&gt;&amp;&#39;");
    }
}
