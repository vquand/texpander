//! Typed keywords (TEX-19): which snippet a run of typed characters triggers, and when.
//!
//! - Strict (the default): the keyword is a whole word, and it expands when a space or a
//!   punctuation mark is typed after it. That mark is erased with the keyword and put back after
//!   the snippet, so `;sig,` gives `Best regards,,`.
//! - Loose: it expands as soon as its last character is typed, even inside a word.
//!
//! Case-sensitive keywords must be typed exactly; others match in any case. Only characters a
//! US keyboard types reach this, so a keyword with other characters never expands.

use crate::emoji;
use crate::evdev::Typed;
use crate::store::{Matching, Store};

/// Typed characters kept; a longer keyword can't expand.
pub const MAX_TYPED: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub keyword: String,
    chars: Vec<char>,
    matching: Matching,
    case_sensitive: bool,
}

/// What the shell side is asked to do: erase `erase` characters (the keyword, and the mark
/// after it for a strict one), then insert the snippet with `suffix` after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub keyword: String,
    pub erase: usize,
    pub suffix: String,
}

/// The rules for the store's active snippets.
pub fn rules(store: &Store) -> Vec<Rule> {
    store
        .snippets
        .iter()
        .filter(|s| store.is_active(s) && !s.keyword.trim().is_empty())
        .map(|s| Rule {
            keyword: s.keyword.clone(),
            chars: s.keyword.chars().collect(),
            matching: store.matching_of(s),
            case_sensitive: store.case_sensitive_of(s),
        })
        .collect()
}

fn is_delimiter(c: char) -> bool {
    c.is_whitespace() || c.is_ascii_punctuation()
}

fn same(a: char, b: char, case_sensitive: bool) -> bool {
    if case_sensitive { a == b } else { a.eq_ignore_ascii_case(&b) }
}

fn matches(rule: &Rule, typed: &[char]) -> bool {
    rule.chars.len() == typed.len() && rule.chars.iter().zip(typed).all(|(&a, &b)| same(a, b, rule.case_sensitive))
}

/// The characters typed since the last reset, in memory only.
#[derive(Default)]
pub struct Matcher {
    typed: Vec<char>,
    /// The oldest characters were dropped, so the start of `typed` is not the start of a word.
    cut: bool,
}

impl Matcher {
    pub fn reset(&mut self) {
        self.typed.clear();
        self.cut = false;
    }

    /// Feed one typed key; a `Hit` when it completes a keyword. A hit clears what was typed.
    pub fn feed(&mut self, t: Typed, rules: &[Rule]) -> Option<Hit> {
        match t {
            Typed::Reset => self.reset(),
            Typed::Backspace => {
                self.typed.pop();
            }
            Typed::Modifier => {}
            Typed::Char(c) => {
                if self.typed.len() == MAX_TYPED {
                    self.typed.remove(0);
                    self.cut = true;
                }
                self.typed.push(c);
                let hit = self.loose(rules).or_else(|| self.strict(c, rules));
                if hit.is_some() {
                    self.reset();
                }
                return hit;
            }
        }
        None
    }

    /// The longest loose keyword the typed text ends with.
    fn loose(&self, rules: &[Rule]) -> Option<Hit> {
        rules
            .iter()
            .filter(|r| r.matching == Matching::Loose && r.chars.len() <= self.typed.len())
            .filter(|r| matches(r, &self.typed[self.typed.len() - r.chars.len()..]))
            .max_by_key(|r| r.chars.len())
            .map(|r| Hit { keyword: r.keyword.clone(), erase: r.chars.len(), suffix: String::new() })
    }

    /// An emoji shortcode such as `:smile:` that the typed text ends with (TEX-25), and its
    /// emoji. The opening colon must start a word: it follows a space, an opening bracket or a
    /// quote, or nothing. A hit clears what was typed.
    pub fn emoji(&mut self) -> Option<(Hit, &'static str)> {
        let t = &self.typed;
        let (&last, body) = t.split_last()?;
        if last != ':' {
            return None;
        }
        let open = body.iter().rposition(|&c| c == ':')?;
        let name = &body[open + 1..];
        if name.is_empty() || !name.iter().all(|&c| emoji::is_name_char(c)) {
            return None;
        }
        match open.checked_sub(1).map(|i| t[i]) {
            None if self.cut => return None,
            None => {}
            Some(c) if c.is_whitespace() || "([{\"'".contains(c) => {}
            Some(_) => return None,
        }
        let name: String = name.iter().collect();
        let e = emoji::lookup(&name)?;
        let hit = Hit { keyword: format!(":{name}:"), erase: name.len() + 2, suffix: String::new() };
        self.reset();
        Some((hit, e))
    }

    /// A strict keyword that is the whole word before `c`, when `c` is a delimiter.
    fn strict(&self, c: char, rules: &[Rule]) -> Option<Hit> {
        if !is_delimiter(c) {
            return None;
        }
        let before = &self.typed[..self.typed.len() - 1];
        let start = match before.iter().rposition(|c| c.is_whitespace()) {
            Some(i) => i + 1,
            None if self.cut => return None, // the word began before what we kept
            None => 0,
        };
        let word = &before[start..];
        rules.iter().find(|r| r.matching == Matching::Strict && matches(r, word)).map(|r| Hit {
            keyword: r.keyword.clone(),
            erase: word.len() + 1,
            suffix: c.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Defaults, Snippet};

    fn store() -> Store {
        let s = |k: &str| Snippet { keyword: k.into(), content: "x".into(), ..Default::default() };
        Store {
            snippets: vec![
                s(";sig"),
                Snippet { case_sensitive: Some(false), ..s(";Addr") },
                Snippet { matching: Some(Matching::Loose), ..s("omw") },
                Snippet { matching: Some(Matching::Loose), ..s("womw") },
                Snippet { enabled: false, ..s(";off") },
                s("sig"),
            ],
            ..Default::default()
        }
    }

    /// Type `text` and return every hit, as (keyword, erase, suffix).
    fn typing(m: &mut Matcher, rules: &[Rule], text: &str) -> Vec<(String, usize, String)> {
        text.chars()
            .filter_map(|c| {
                let t = match c {
                    '\u{8}' => Typed::Backspace,
                    '\u{1b}' => Typed::Reset,
                    c => Typed::Char(c),
                };
                m.feed(t, rules)
            })
            .map(|h| (h.keyword, h.erase, h.suffix))
            .collect()
    }

    fn hit(k: &str, erase: usize, suffix: &str) -> (String, usize, String) {
        (k.into(), erase, suffix.into())
    }

    #[test]
    fn strict_expands_a_whole_word_after_a_delimiter() {
        let rules = rules(&store());
        let mut m = Matcher::default();
        assert_eq!(typing(&mut m, &rules, ";sig"), vec![]);
        assert_eq!(typing(&mut m, &rules, " "), vec![hit(";sig", 5, " ")]);
        assert_eq!(typing(&mut m, &rules, "hi ;sig,"), vec![hit(";sig", 5, ",")]);
        assert_eq!(typing(&mut m, &rules, "x;sig "), vec![], "not a whole word");
        assert_eq!(typing(&mut m, &rules, "sig."), vec![hit("sig", 4, ".")]);
        assert_eq!(typing(&mut m, &rules, ";sigx "), vec![]);
        assert_eq!(typing(&mut m, &rules, ";off "), vec![], "disabled snippet");
    }

    #[test]
    fn case_sensitivity_per_snippet() {
        let rules = rules(&store());
        let mut m = Matcher::default();
        assert_eq!(typing(&mut m, &rules, ";SIG "), vec![]);
        assert_eq!(typing(&mut m, &rules, ";addr "), vec![hit(";Addr", 6, " ")]);
        assert_eq!(typing(&mut m, &rules, ";ADDR."), vec![hit(";Addr", 6, ".")]);
        let mut st = store();
        st.defaults = Defaults { case_sensitive: false, ..Default::default() };
        assert_eq!(typing(&mut m, &super::rules(&st), ";SIG "), vec![hit(";sig", 5, " ")]);
    }

    #[test]
    fn loose_expands_at_once_even_inside_a_word_longest_first() {
        let rules = rules(&store());
        let mut m = Matcher::default();
        assert_eq!(typing(&mut m, &rules, "om"), vec![]);
        assert_eq!(typing(&mut m, &rules, "w"), vec![hit("omw", 3, "")]);
        assert_eq!(typing(&mut m, &rules, "xxomw"), vec![hit("omw", 3, "")]);
        assert_eq!(typing(&mut m, &rules, "womw"), vec![hit("womw", 4, "")]);
        assert_eq!(typing(&mut m, &rules, "OMW"), vec![], "loose keywords keep their case setting");
        let mut st = store();
        st.defaults.matching = Matching::Loose;
        assert_eq!(typing(&mut m, &super::rules(&st), ";si"), vec![]);
        assert_eq!(typing(&mut m, &super::rules(&st), "g"), vec![hit(";sig", 4, "")]);
    }

    #[test]
    fn backspace_and_resets() {
        let rules = rules(&store());
        let mut m = Matcher::default();
        assert_eq!(typing(&mut m, &rules, ";sx\u{8}ig "), vec![hit(";sig", 5, " ")], "backspace fixes a typo");
        assert_eq!(typing(&mut m, &rules, ";si\u{1b}g "), vec![], "reset in the middle");
        assert_eq!(typing(&mut m, &rules, "\u{1b};sig "), vec![hit(";sig", 5, " ")], "a reset starts a word");
        assert_eq!(typing(&mut m, &rules, "\u{8}\u{8}"), vec![], "backspace with nothing typed");
    }

    #[test]
    fn emoji_shortcodes() {
        let rules = rules(&store());
        let mut m = Matcher::default();
        let emoji = |m: &mut Matcher, text: &str| {
            let mut out = vec![];
            for c in text.chars() {
                assert_eq!(m.feed(Typed::Char(c), &rules), None);
                if let Some((h, e)) = m.emoji() {
                    out.push((h.keyword, h.erase, e));
                }
            }
            out
        };
        assert_eq!(emoji(&mut m, ":smile:"), vec![(":smile:".into(), 7, "\u{1F604}")]);
        assert_eq!(
            emoji(&mut m, "ok :+1: (:tada:"),
            vec![(":+1:".into(), 4, "\u{1F44D}"), (":tada:".into(), 6, "\u{1F389}")]
        );
        assert_eq!(emoji(&mut m, " x:smile: 10:100: :Smile: :nope: :: "), vec![], "inside a word, capitals, unknown");
        // A hit starts a new word, as the snippet put in its place does.
        assert_eq!(emoji(&mut m, ":smile::smile:").len(), 2);
    }

    #[test]
    fn only_the_last_characters_are_kept() {
        let rules = rules(&store());
        let mut m = Matcher::default();
        let long = "a".repeat(MAX_TYPED * 3);
        assert_eq!(typing(&mut m, &rules, &long), vec![]);
        assert_eq!(m.typed.len(), MAX_TYPED);
        assert_eq!(typing(&mut m, &rules, "omw"), vec![hit("omw", 3, "")]);
        // A word longer than what is kept is never taken for a whole word.
        let mut st = store();
        st.snippets.push(Snippet { keyword: "b".repeat(MAX_TYPED - 2), content: "x".into(), ..Default::default() });
        let rules = super::rules(&st);
        assert_eq!(typing(&mut m, &rules, &format!("{} ", "b".repeat(MAX_TYPED + 5))), vec![]);
        assert_eq!(typing(&mut m, &rules, &format!(" {} ", "b".repeat(MAX_TYPED - 2))).len(), 1);
    }
}
