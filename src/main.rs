//! texpander: text expander for GNOME.
//!
//! - `texpander` / `texpander pick [--json]`: open the snippet picker. The chosen snippet, with
//!   its variables expanded, goes to stdout and the exit code is 0; Esc or focus loss exits 1
//!   with no output. `--json` prints `{"text", "cursor_back"}` for the shell side instead.
//!   Inserting it into the focused app is the caller's job (the shell extension, TEX-7),
//!   because a Wayland client loses its clipboard offer when it exits.
//! - `texpander manage`: open the snippet manager window.
//! - `texpander list`: print the store as JSON.
//! - `texpander add [options] <keyword> <content> [name] [group]`: add a snippet. Options:
//!   `--switch en|vi` switches the input source after it is inserted; `--match strict|loose` and
//!   `--case sensitive|insensitive` set how its typed keyword expands; `--html` makes the content
//!   HTML, inserted as rich text (TEX-24).
//! - `texpander rm <keyword>`: remove a snippet.
//! - `texpander defaults [--match strict|loose] [--case sensitive|insensitive]`: show or set how
//!   typed keywords expand for snippets that don't say.
//! - `texpander import beeftext <file>`: add Beeftext combos and groups.
//! - `texpander import espanso <file|folder>`: add espanso matches (TEX-28).
//! - `texpander settings [shell on|off] [backup-hours <n>] [backup-keep <n>]`: show or change
//!   texpander's settings (TEX-23, TEX-26).
//! - `texpander backup`, `backups`, `restore <file>`, `export <file|->`: backups (TEX-26).
//! - `texpander stats [--sort uses|last|keyword]`: how often and when each snippet was used
//!   (TEX-27).
//! - `texpander watch [--device <path>]...`: the typed-keyword watcher the extension runs.
//! - `texpander expand [--json] <keyword>`: expand one snippet, the clipboard on stdin; opens
//!   the picker only to ask its `#{input:…}` prompts.
//! - `texpander clip-serve`: hold a rich text snippet on the clipboard for the extension (TEX-24).

mod backup;
mod bamboo;
mod beeftext;
mod clip;
mod emoji;
mod espanso;
mod evdev;
mod gsettings;
mod input_source;
mod manager;
mod picker;
mod search;
mod settings;
mod store;
mod typed;
mod vars;
mod watch;

use settings::Settings;
use std::collections::HashMap;
use std::io::{IsTerminal, Read};
use std::path::Path;
use std::process::ExitCode;
use store::{Lang, Matching, Snippet, Store};

const USAGE: &str = "usage:
  texpander [pick] [--json]                      open the picker, print the chosen snippet
  texpander manage                               open the snippet manager
  texpander list                                 print all snippets as JSON
  texpander add [options] <keyword> <content> [name] [group]
      --switch en|vi                             input source to use after inserting
      --match strict|loose                       typed keyword expands after a space or
                                                 punctuation (strict) or at once (loose)
      --case sensitive|insensitive               typed keyword must match case, or not
      --html                                     content is HTML, inserted as rich text
  texpander update [options] <keyword> <content> [name] [group]
                                                 replace a snippet (add's options), keeping
                                                 its creation time and use count
  texpander rm <keyword>
  texpander defaults [--match strict|loose] [--case sensitive|insensitive]
                                                 show or set what snippets use by default
  texpander import beeftext <file>               add combos from a Beeftext JSON file
  texpander import espanso <file|folder>         add matches from espanso YAML files
  texpander stats [--sort uses|last|keyword]     how often and when snippets were used
  texpander settings [shell on|off] [backup-hours <n>] [backup-keep <n>]
                                                 show or change settings; shell runs the
                                                 commands of #{shell:...} (off by default)
  texpander backup                               back up the snippets now
  texpander backups                              list the backups
  texpander restore <file>                       put a backup or export back
  texpander export <file|->                      write all snippets to a file or stdout
  texpander watch [--device <path>]...           watch typed keywords (the extension runs it)
  texpander expand [--json] <keyword>            expand a snippet, clipboard text on stdin";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        [] | ["pick"] => return picker::run(picker::Output::Text, None),
        ["pick", "--json"] | ["--json"] => return picker::run(picker::Output::Json, None),
        ["manage"] => return manager::run(),
        ["list"] => Store::load().map_err(with_path).map(|s| println!("{}", serde_json::to_string_pretty(&s).unwrap())),
        ["add", rest @ ..] => match parse_add(rest) {
            Ok((snippet, rest)) if (2..=4).contains(&rest.len()) => add(snippet),
            Ok(_) => return usage(),
            Err(e) => return bad_option(&e),
        },
        ["update", rest @ ..] => match parse_add(rest) {
            Ok((snippet, rest)) if (2..=4).contains(&rest.len()) => update(snippet),
            Ok(_) => return usage(),
            Err(e) => return bad_option(&e),
        },
        ["defaults", rest @ ..] => match parse_options(rest) {
            Ok((o, [])) if o.switch_to.is_none() && !o.html => defaults(o),
            Ok(_) => return usage(),
            Err(e) => return bad_option(&e),
        },
        ["watch", rest @ ..] if rest.chunks(2).all(|c| matches!(c, ["--device", _])) => {
            return watch::run(rest.chunks(2).map(|c| c[1].into()).collect());
        }
        ["expand", keyword] => return expand(keyword, picker::Output::Text),
        ["expand", "--json", keyword] => return expand(keyword, picker::Output::Json),
        ["rm", keyword] => remove(keyword),
        ["import", "beeftext", file] => import_beeftext(file),
        ["import", "espanso", path] => import_espanso(path),
        ["stats"] => stats("uses"),
        ["stats", "--sort", by @ ("uses" | "last" | "keyword")] => stats(by),
        ["settings", rest @ ..] => {
            // Read strictly: a broken file is reported, never overwritten with defaults.
            let path = settings::path_for(&store::path());
            match Settings::load_from(&path) {
                Err(e) => Err(std::io::Error::new(e.kind(), format!("{}: {e}", path.display()))),
                Ok(s) => match parse_settings(rest, s) {
                    Ok(s) => settings(s, !rest.is_empty()),
                    Err(e) => return bad_option(&e),
                },
            }
        }
        ["backup"] => backup_now(),
        ["backups"] => list_backups(),
        ["restore", file] => restore(file),
        ["export", file] => export(file),
        ["clip-serve"] => clip::run().map_err(std::io::Error::other),
        ["-h" | "--help" | "help"] => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        _ => return usage(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("texpander: {e}");
            ExitCode::FAILURE
        }
    }
}

fn with_path(e: std::io::Error) -> std::io::Error {
    std::io::Error::new(e.kind(), format!("{}: {e}", store::path().display()))
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

fn bad_option(e: &str) -> ExitCode {
    eprintln!("texpander: {e}");
    ExitCode::from(2)
}

/// Options before the arguments of `add` and `defaults`.
#[derive(Debug, Default, PartialEq)]
struct Options {
    switch_to: Option<Lang>,
    matching: Option<Matching>,
    case_sensitive: Option<bool>,
    html: bool,
}

/// Read leading `--switch`, `--match`, `--case` and `--html` options; the rest are the arguments.
fn parse_options<'a, 'b>(mut args: &'a [&'b str]) -> Result<(Options, &'a [&'b str]), String> {
    let mut o = Options::default();
    loop {
        if let ["--html", rest @ ..] = args {
            o.html = true;
            args = rest;
            continue;
        }
        let [flag @ ("--switch" | "--match" | "--case"), rest @ ..] = args else { break };
        let Some((value, rest)) = rest.split_first() else { return Err(format!("{flag} needs a value")) };
        match *flag {
            "--switch" => {
                o.switch_to = Some(Lang::parse(value).ok_or(format!("--switch takes en or vi, not {value:?}"))?)
            }
            "--match" => {
                o.matching =
                    Some(Matching::parse(value).ok_or(format!("--match takes strict or loose, not {value:?}"))?)
            }
            _ => {
                o.case_sensitive = Some(match *value {
                    "sensitive" => true,
                    "insensitive" => false,
                    _ => return Err(format!("--case takes sensitive or insensitive, not {value:?}")),
                })
            }
        }
        args = rest;
    }
    // `add --switch vi ;k` with the content left out must not save a snippet called "--switch".
    if let Some(a) = args.first().filter(|a| a.starts_with("--")) {
        return Err(format!("unknown option {a}"));
    }
    Ok((o, args))
}

/// The snippet `add` describes and its positional arguments.
fn parse_add<'a, 'b>(args: &'a [&'b str]) -> Result<(Snippet, &'a [&'b str]), String> {
    let (o, rest) = parse_options(args)?;
    let snippet = Snippet {
        keyword: rest.first().copied().unwrap_or_default().into(),
        content: rest.get(1).copied().unwrap_or_default().into(),
        name: rest.get(2).copied().unwrap_or_default().into(),
        group: rest.get(3).copied().unwrap_or_default().into(),
        switch_to: o.switch_to,
        matching: o.matching,
        case_sensitive: o.case_sensitive,
        html: o.html,
        ..Default::default()
    };
    Ok((snippet, rest))
}

fn add(snippet: Snippet) -> std::io::Result<()> {
    let mut store = Store::load().map_err(with_path)?;
    store.add(snippet)?;
    store.save().map_err(with_path)
}

fn update(mut snippet: Snippet) -> std::io::Result<()> {
    let mut store = Store::load().map_err(with_path)?;
    let i = store
        .find(&snippet.keyword)
        .ok_or_else(|| std::io::Error::other(format!("no snippet {:?}", snippet.keyword)))?;
    snippet.enabled = store.snippets[i].enabled; // the CLI has no switch for it, so keep it
    store.update(i, snippet)?;
    store.save().map_err(with_path)
}

fn defaults(o: Options) -> std::io::Result<()> {
    let mut store = Store::load().map_err(with_path)?;
    if o.matching.is_some() || o.case_sensitive.is_some() {
        store.defaults.matching = o.matching.unwrap_or(store.defaults.matching);
        store.defaults.case_sensitive = o.case_sensitive.unwrap_or(store.defaults.case_sensitive);
        store.save().map_err(with_path)?;
    }
    let d = store.defaults;
    println!("--match {} --case {}", d.matching.as_str(), if d.case_sensitive { "sensitive" } else { "insensitive" });
    Ok(())
}

/// Expand the active snippet `keyword`, for a typed keyword. The clipboard text comes on stdin.
/// Exit 1 with no output when there is no such snippet or its prompts are cancelled.
fn expand(keyword: &str, output: picker::Output) -> ExitCode {
    let store = match Store::load() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("texpander: {}: {e}", store::path().display());
            return ExitCode::FAILURE;
        }
    };
    let Some(i) = store.find(keyword).filter(|&i| store.is_active(&store.snippets[i])) else {
        return ExitCode::FAILURE; // removed or switched off since it was typed
    };
    let mut clipboard = String::new();
    if !std::io::stdin().is_terminal() && std::io::stdin().read_to_string(&mut clipboard).is_err() {
        clipboard.clear(); // not UTF-8: #{clipboard} inserts nothing
    }
    if !vars::prompts(&store.snippets[i].content, &store).is_empty() {
        return picker::run(output, Some(picker::Prompt { snippet: i, clipboard }));
    }
    picker::deliver(&store, i, &HashMap::new(), clipboard, output);
    ExitCode::SUCCESS
}

fn remove(keyword: &str) -> std::io::Result<()> {
    let mut store = Store::load().map_err(with_path)?;
    if store.remove(keyword).is_none() {
        return Err(std::io::Error::other(format!("no snippet with keyword {keyword:?}")));
    }
    store.save().map_err(with_path)
}

fn import_beeftext(file: &str) -> std::io::Result<()> {
    let json = std::fs::read_to_string(file).map_err(|e| std::io::Error::new(e.kind(), format!("{file}: {e}")))?;
    let mut store = Store::load().map_err(with_path)?;
    let r = beeftext::import(&json, &mut store).map_err(|e| std::io::Error::other(format!("{file}: {e}")))?;
    store.save().map_err(with_path)?;
    println!("added {} snippets and {} groups", r.added, r.groups_added);
    if !r.skipped.is_empty() {
        println!("skipped {} keywords that already exist: {}", r.skipped.len(), r.skipped.join(" "));
    }
    if r.invalid > 0 {
        println!("skipped {} combos with no keyword or no text", r.invalid);
    }
    Ok(())
}

fn import_espanso(path: &str) -> std::io::Result<()> {
    let files = espanso::files(Path::new(path)).map_err(|e| std::io::Error::new(e.kind(), format!("{path}: {e}")))?;
    if files.is_empty() {
        return Err(std::io::Error::other(format!("{path}: no .yml or .yaml files")));
    }
    let mut store = Store::load().map_err(with_path)?;
    let mut r = espanso::Report::default();
    for f in &files {
        let text =
            std::fs::read_to_string(f).map_err(|e| std::io::Error::new(e.kind(), format!("{}: {e}", f.display())))?;
        let group = f.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        espanso::import(&text, group, &mut store, &mut r)
            .map_err(|e| std::io::Error::other(format!("{}: {e}", f.display())))?;
    }
    store.save().map_err(with_path)?;
    println!("read {} files: added {} snippets and {} groups", r.files, r.added, r.groups_added);
    if !r.skipped.is_empty() {
        println!("skipped {} keywords that already exist: {}", r.skipped.len(), r.skipped.join(" "));
    }
    if r.unsupported_matches > 0 {
        println!("skipped {} matches with a regex trigger, an image or no text", r.unsupported_matches);
    }
    if !r.unsupported_vars.is_empty() {
        println!("left these variables as written: {}", r.unsupported_vars.join(" "));
    }
    if Settings::for_store(&store::path()).shell {
        println!("note: #{{shell:...}} is on, so shell commands in imported snippets will run; check them");
    }
    Ok(())
}

/// Print each snippet's use count, last use and keyword, sorted `by` uses, last use or keyword.
fn stats(by: &str) -> std::io::Result<()> {
    let store = Store::load().map_err(with_path)?;
    let mut rows: Vec<&Snippet> = store.snippets.iter().collect();
    match by {
        "uses" => rows.sort_by(|a, b| b.uses.cmp(&a.uses).then(b.last_used.cmp(&a.last_used))),
        "last" => rows.sort_by(|a, b| b.last_used.cmp(&a.last_used).then(b.uses.cmp(&a.uses))),
        _ => rows.sort_by(|a, b| a.keyword.cmp(&b.keyword)),
    }
    let tz = jiff::tz::TimeZone::system();
    println!("{:>6}  {:<16}  keyword", "uses", "last used");
    for s in rows {
        let last = s.last_used.map(|t| t.to_zoned_datetime(tz.clone()).strftime("%Y-%m-%d %H:%M").to_string());
        let name = if s.name.is_empty() { String::new() } else { format!("  ({})", s.name) };
        println!("{:>6}  {:<16}  {}{name}", s.uses, last.as_deref().unwrap_or("never"), s.keyword);
    }
    Ok(())
}

/// `settings` arguments: pairs of a name and a value, applied to `s`.
fn parse_settings(mut args: &[&str], mut s: Settings) -> Result<Settings, String> {
    while !args.is_empty() {
        let [name, value, rest @ ..] = args else { return Err(format!("{} needs a value", args[0])) };
        let number = || value.parse::<u32>().map_err(|_| format!("{name} takes a whole number, not {value:?}"));
        match *name {
            "shell" => {
                s.shell = match *value {
                    "on" => true,
                    "off" => false,
                    _ => return Err(format!("shell takes on or off, not {value:?}")),
                }
            }
            "backup-hours" => s.backup_every_hours = number()?,
            "backup-keep" => s.backup_keep = number()?.max(1),
            _ => return Err(format!("unknown setting {name}")),
        }
        args = rest;
    }
    Ok(s)
}

fn settings(s: Settings, changed: bool) -> std::io::Result<()> {
    let path = settings::path_for(&store::path());
    if changed {
        s.save_to(&path).map_err(|e| std::io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
    }
    println!(
        "shell {} backup-hours {} backup-keep {}",
        if s.shell { "on" } else { "off" },
        s.backup_every_hours,
        s.backup_keep
    );
    Ok(())
}

fn backup_now() -> std::io::Result<()> {
    let path = store::path();
    match backup::backup_now(&path, Settings::for_store(&path).backup_keep).map_err(with_path)? {
        Some(b) => println!("{}", b.display()),
        None => println!("no snippets to back up yet"),
    }
    Ok(())
}

fn list_backups() -> std::io::Result<()> {
    for b in backup::list(&store::path())? {
        println!("{}", b.display());
    }
    Ok(())
}

fn restore(file: &str) -> std::io::Result<()> {
    let (st, saved) = backup::restore(&store::path(), Path::new(file)).map_err(with_path)?;
    println!("restored {} snippets from {file}", st.snippets.len());
    if let Some(b) = saved {
        println!("the snippets as they were are in {}", b.display());
    }
    Ok(())
}

fn export(file: &str) -> std::io::Result<()> {
    let store = Store::load().map_err(with_path)?;
    if file == "-" {
        println!("{}", serde_json::to_string_pretty(&store).map_err(std::io::Error::other)?);
        return Ok(());
    }
    backup::write_store(&store, Path::new(file)).map_err(|e| std::io::Error::new(e.kind(), format!("{file}: {e}")))?;
    println!("exported {} snippets to {file}", store.snippets.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_options_come_first_in_any_order() {
        let (s, rest) =
            parse_add(&["--case", "insensitive", "--switch", "vi", "--match", "loose", ";a", "A", "n"]).unwrap();
        assert_eq!(rest, &[";a", "A", "n"]);
        assert_eq!((s.keyword.as_str(), s.content.as_str(), s.name.as_str()), (";a", "A", "n"));
        assert_eq!((s.switch_to, s.matching, s.case_sensitive), (Some(Lang::Vi), Some(Matching::Loose), Some(false)));
        let (s, rest) = parse_add(&[";a", "--match"]).unwrap();
        assert_eq!((rest.len(), s.content.as_str()), (2, "--match"), "options only come first");
        assert!(parse_add(&["--switch", "fr", ";a", "A"]).is_err());
        assert!(parse_add(&["--match", "fuzzy", ";a", "A"]).is_err());
        assert!(parse_add(&["--case"]).is_err());
        assert!(parse_add(&["--switch", "vi", "--bogus", ";a"]).is_err());
        assert!(parse_add(&["--switch", "vi", "--", "x"]).is_err());
        let (o, rest) = parse_options(&["--match", "strict"]).unwrap();
        assert_eq!((o.matching, rest.len()), (Some(Matching::Strict), 0));
        let (s, rest) = parse_add(&["--html", "--case", "sensitive", "--html", ";b", "<b>B</b>"]).unwrap();
        assert_eq!((s.html, s.case_sensitive, rest.len()), (true, Some(true), 2));
    }

    #[test]
    fn settings_arguments() {
        let d = Settings::default();
        assert_eq!(parse_settings(&[], d), Ok(d));
        let s = parse_settings(&["shell", "on", "backup-hours", "0", "backup-keep", "0"], d).unwrap();
        assert_eq!(s, Settings { shell: true, backup_every_hours: 0, backup_keep: 1 });
        assert!(parse_settings(&["shell"], d).is_err());
        assert!(parse_settings(&["shell", "yes"], d).is_err());
        assert!(parse_settings(&["backup-hours", "-1"], d).is_err());
        assert!(parse_settings(&["colour", "red"], d).is_err());
    }
}
