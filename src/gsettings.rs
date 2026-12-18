//! The GNOME extension's settings, read and written with the `gsettings` tool, so the snippet
//! manager can show them without linking GLib.

use std::path::PathBuf;
use std::process::Command;

const SCHEMA: &str = "org.gnome.shell.extensions.texpander";

/// The schema folder of an extension installed for this user; `None` means use the system's.
fn schema_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?
        .join("gnome-shell/extensions/texpander@vquand.github.io/schemas");
    dir.join("gschemas.compiled").exists().then_some(dir)
}

fn run(args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("gsettings");
    if let Some(dir) = schema_dir() {
        cmd.arg("--schemadir").arg(dir);
    }
    let out = cmd.args(args).output().map_err(|e| format!("gsettings: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(format!("gsettings: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// A key's value in GVariant text form, as `gsettings get` prints it.
pub fn get(key: &str) -> Result<String, String> {
    run(&["get", SCHEMA, key])
}

/// Set a key from GVariant text, such as `true`, `60` or what [`strv`] makes.
pub fn set(key: &str, value: &str) -> Result<(), String> {
    run(&["set", SCHEMA, key, value]).map(|_| ())
}

pub fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// A string list as GVariant text.
pub fn strv(items: &[String]) -> String {
    format!("[{}]", items.iter().map(|s| quote(s)).collect::<Vec<_>>().join(", "))
}

/// The strings in GVariant text: a quoted string or a list of them (`@as []` for an empty one).
pub fn parse_strings(text: &str) -> Vec<String> {
    let mut out = vec![];
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\'' && c != '"' {
            continue;
        }
        let mut s = String::new();
        while let Some(d) = chars.next() {
            match d {
                '\\' => s.extend(chars.next()),
                d if d == c => break,
                d => s.push(d),
            }
        }
        out.push(s);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_lists_round_trip() {
        let items = vec!["kitty".to_string(), "it's".to_string(), r"a\b".to_string()];
        assert_eq!(parse_strings(&strv(&items)), items);
        assert_eq!(parse_strings(r#"['Slack', "it's"]"#), vec!["Slack", "it's"]);
        assert_eq!(parse_strings("@as []"), Vec::<String>::new());
        assert_eq!(parse_strings("'texpander'"), vec!["texpander"]);
    }
}
