//! texpander: text expander for GNOME.
//!
//! - `texpander` / `texpander pick [--json]`: open the snippet picker. The chosen snippet, with
//!   its variables expanded, goes to stdout and the exit code is 0; Esc or focus loss exits 1
//!   with no output. `--json` prints `{"text", "cursor_back"}` for the shell side instead.
//!   Inserting it into the focused app is the caller's job (the shell extension, TEX-7),
//!   because a Wayland client loses its clipboard offer when it exits.
//! - `texpander manage`: open the snippet manager window.
//! - `texpander list`: print the store as JSON.
//! - `texpander add [--switch en|vi] <keyword> <content> [name] [group]`: add a snippet;
//!   `--switch` switches the input source to English or Vietnamese after it is inserted.
//! - `texpander rm <keyword>`: remove a snippet.
//! - `texpander import beeftext <file>`: add Beeftext combos and groups.

mod beeftext;
mod input_source;
mod manager;
mod picker;
mod search;
mod store;
mod vars;

use std::process::ExitCode;
use store::{Lang, Snippet, Store};

const USAGE: &str = "usage:
  texpander [pick] [--json]                      open the picker, print the chosen snippet
  texpander manage                               open the snippet manager
  texpander list                                 print all snippets as JSON
  texpander add [--switch en|vi] <keyword> <content> [name] [group]
                                                 --switch: input source to use after inserting
  texpander rm <keyword>
  texpander import beeftext <file>               add combos from a Beeftext JSON file";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        [] | ["pick"] => return picker::run(picker::Output::Text),
        ["pick", "--json"] | ["--json"] => return picker::run(picker::Output::Json),
        ["manage"] => return manager::run(),
        ["list"] => Store::load().map_err(with_path).map(|s| println!("{}", serde_json::to_string_pretty(&s).unwrap())),
        ["add", "--switch", lang, keyword, content, rest @ ..] if rest.len() <= 2 => match Lang::parse(lang) {
            Some(lang) => add(keyword, content, rest, Some(lang)),
            None => {
                eprintln!("texpander: --switch takes en or vi, not {lang:?}");
                return ExitCode::from(2);
            }
        },
        // `add --switch vi ;k` with the content left out must not save a snippet called "--switch".
        ["add", keyword, content, rest @ ..] if rest.len() <= 2 && *keyword != "--switch" => {
            add(keyword, content, rest, None)
        }
        ["rm", keyword] => remove(keyword),
        ["import", "beeftext", file] => import_beeftext(file),
        ["-h" | "--help" | "help"] => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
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

fn add(keyword: &str, content: &str, rest: &[&str], switch_to: Option<Lang>) -> std::io::Result<()> {
    let mut store = Store::load().map_err(with_path)?;
    store.add(Snippet {
        keyword: keyword.into(),
        content: content.into(),
        name: rest.first().copied().unwrap_or_default().into(),
        group: rest.get(1).copied().unwrap_or_default().into(),
        switch_to,
        ..Default::default()
    })?;
    store.save().map_err(with_path)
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
