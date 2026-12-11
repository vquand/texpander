//! texpander: text expander for GNOME.
//!
//! - `texpander` / `texpander pick [--json]`: open the snippet picker. The chosen snippet,
//!   variables expanded, goes to stdout (`--json`: `{"text", "cursor_back"}`) and the exit code is 0; Esc or focus loss exits 1 with no output.
//!   Inserting it into the focused app is the caller's job (the shell-side module, TEX-7),
//!   because a Wayland client loses its clipboard offer when it exits.
//! - `texpander list`: print the store as JSON.
//! - `texpander add <keyword> <content> [name]`: add a snippet.

mod picker;
mod search;
mod store;
mod vars;

use std::process::ExitCode;
use store::{Snippet, Store};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        [] | ["pick"] => return picker::run(picker::Output::Text),
        ["pick", "--json"] | ["--json"] => return picker::run(picker::Output::Json),
        ["list"] => Store::load().map(|s| println!("{}", serde_json::to_string_pretty(&s).unwrap())),
        ["add", keyword, content, name @ ..] => add(keyword, content, name.first().copied().unwrap_or("")),
        _ => {
            eprintln!("usage: texpander [pick] | list | add <keyword> <content> [name]");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("texpander: {}: {e}", store::path().display());
            ExitCode::FAILURE
        }
    }
}

fn add(keyword: &str, content: &str, name: &str) -> std::io::Result<()> {
    let mut store = Store::load()?;
    store.add(Snippet { keyword: keyword.into(), name: name.into(), content: content.into(), ..Default::default() })?;
    store.save()
}
