//! Emoji shortcodes (TEX-25): `:smile:` typed in English becomes 😄. The names are GitHub's
//! (gemoji), in `data/emoji.tsv`.

use std::collections::HashMap;
use std::sync::OnceLock;

static TABLE: &str = include_str!("../data/emoji.tsv");

/// The emoji named `name` (without colons), if there is one.
pub fn lookup(name: &str) -> Option<&'static str> {
    static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| TABLE.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('\t')).collect())
        .get(name)
        .copied()
}

/// Whether `c` can be part of a shortcode name.
pub fn is_name_char(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '+' | '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_has_the_common_names_and_only_name_chars() {
        assert_eq!(lookup("smile"), Some("\u{1F604}"));
        assert_eq!(lookup("+1"), Some("\u{1F44D}"));
        assert_eq!(lookup("tada"), Some("\u{1F389}"));
        assert_eq!(lookup("nope_not_an_emoji"), None);
        assert_eq!(lookup(""), None);
        let mut n = 0;
        for l in TABLE.lines().filter(|l| !l.starts_with('#')) {
            let (name, emoji) = l.split_once('\t').expect("name<TAB>emoji");
            assert!(name.chars().all(is_name_char), "{name:?}");
            assert!(!emoji.is_empty() && !emoji.contains('\t'));
            n += 1;
        }
        assert!(n > 1500, "{n}");
    }
}
