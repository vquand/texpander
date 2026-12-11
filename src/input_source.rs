//! The active input source, as the GNOME Shell extension reports it (TEX-14). The extension
//! writes a short label to `$XDG_RUNTIME_DIR/texpander/input-source` whenever the source changes:
//! "en", "vi", or the source's own short name for any other. It removes the file when it is
//! disabled, so no file means nothing to show.

use std::path::PathBuf;

/// Longest label shown; anything longer is cut.
const MAX_LABEL: usize = 8;

pub fn path() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(|d| PathBuf::from(d).join("texpander").join("input-source"))
}

/// The current label, if the extension has written one.
pub fn read() -> Option<String> {
    label(&std::fs::read_to_string(path()?).ok()?)
}

/// The first line, trimmed and cut to `MAX_LABEL` characters; `None` if that leaves nothing.
fn label(file: &str) -> Option<String> {
    let l: String = file.lines().next()?.trim().chars().take(MAX_LABEL).collect();
    (!l.is_empty()).then_some(l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_is_first_line_trimmed_and_short() {
        assert_eq!(label("vi\n").as_deref(), Some("vi"));
        assert_eq!(label("  en  \nextra").as_deref(), Some("en"));
        assert_eq!(label("ABCDEFGHIJ").as_deref(), Some("ABCDEFGH"));
        assert_eq!(label(""), None);
        assert_eq!(label("  \n"), None);
    }
}
