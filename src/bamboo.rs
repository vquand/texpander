//! Typed keywords under Bamboo (TEX-22): which typed characters Bamboo turned into Vietnamese.
//!
//! Keywords are matched on the keys pressed, before Bamboo changes them (so under Bamboo they are
//! typed with their Telex spelling). What is on screen can differ: `omw` shows as `ơm`. So the
//! extension needs to know which of the keyword's characters Bamboo composed, to find them in the
//! text Bamboo committed, and which went straight to the app.
//!
//! Bamboo (Telex, preedit mode) composes letters into a word. The next key that is not a letter
//! ends the word: a space or punctuation mark is committed with it, and a modifier (Shift, Ctrl …)
//! commits the word alone. A non-letter typed with no word open goes straight to the app.
//!
//! What was typed stays in memory, at most `typed::MAX_TYPED` keys, and is never logged or saved.

use crate::evdev::Typed;
use crate::typed::MAX_TYPED;

#[derive(Clone, Copy)]
struct Key {
    c: char,
    /// Bamboo got it (a letter, or the mark that ended a word); otherwise it went to the app.
    ime: bool,
    word: u32,
}

/// The keys typed since the last reset, as Bamboo saw them.
#[derive(Default)]
pub struct Words {
    keys: Vec<Key>,
    open: bool,
    word: u32,
}

/// A keyword's characters split by where they went: `direct` ones straight to the app, the
/// `ime` ones (in order) through Bamboo.
#[derive(Debug, PartialEq, Eq)]
pub struct Split {
    pub direct: usize,
    pub ime: String,
}

impl Words {
    pub fn reset(&mut self) {
        self.keys.clear();
        self.open = false;
    }

    pub fn feed(&mut self, t: Typed) {
        match t {
            Typed::Reset => self.reset(),
            Typed::Modifier => self.open = false,
            Typed::Backspace => {
                // Bamboo takes back the last letter of an open word; it closes when none is left.
                let was_open = self.open;
                let gone = self.keys.pop();
                self.open = was_open
                    && gone
                        .zip(self.keys.last())
                        .is_some_and(|(g, k)| k.ime && k.c.is_ascii_alphabetic() && k.word == g.word);
            }
            Typed::Char(c) => {
                if self.keys.len() == MAX_TYPED {
                    self.keys.remove(0);
                }
                let ime = if c.is_ascii_alphabetic() {
                    if !self.open {
                        self.word = self.word.wrapping_add(1);
                        self.open = true;
                    }
                    true
                } else {
                    std::mem::replace(&mut self.open, false)
                };
                self.keys.push(Key { c, ime, word: self.word });
            }
        }
    }

    /// Where the last `erase` characters went; None when the first of them is a letter inside a
    /// word Bamboo is still composing from earlier letters, which can't be erased alone.
    pub fn split(&self, erase: usize) -> Option<Split> {
        let at = self.keys.len().checked_sub(erase)?;
        let span = &self.keys[at..];
        let is_letter = |k: &Key| k.ime && k.c.is_ascii_alphabetic();
        let first = span.first().copied();
        let before = at.checked_sub(1).map(|i| self.keys[i]);
        if let (Some(f), Some(b)) = (first, before)
            && is_letter(&f)
            && is_letter(&b)
            && f.word == b.word
        {
            return None;
        }
        Some(Split {
            direct: span.iter().filter(|k| !k.ime).count(),
            ime: span.iter().filter(|k| k.ime).map(|k| k.c).collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typing(text: &str) -> Words {
        let mut w = Words::default();
        for c in text.chars() {
            w.feed(match c {
                '\u{8}' => Typed::Backspace,
                '^' => Typed::Modifier,
                '\u{0}' => Typed::Reset,
                c => Typed::Char(c),
            });
        }
        w
    }

    fn split(direct: usize, ime: &str) -> Option<Split> {
        Some(Split { direct, ime: ime.into() })
    }

    #[test]
    fn letters_and_the_mark_that_ends_a_word_go_through_bamboo() {
        assert_eq!(typing("hi ;sig ").split(5), split(1, "sig "), "; with no word open goes to the app");
        assert_eq!(typing("x;sig ").split(6), split(0, "x;sig "), "; ends the word x");
        assert_eq!(typing("omw").split(3), split(0, "omw"));
        assert_eq!(typing(";;").split(2), split(2, ""));
        assert_eq!(typing("a. .b").split(5), split(2, "a.b"));
    }

    #[test]
    fn a_keyword_inside_a_word_is_left_alone() {
        assert_eq!(typing("tomw").split(3), None);
        assert_eq!(typing("t^omw").split(3), split(0, "omw"), "Shift ended the word t");
        assert_eq!(typing("t\u{0}omw").split(3), split(0, "omw"));
        assert_eq!(typing("t,omw").split(3), split(0, "omw"));
        assert_eq!(typing("omw").split(4), None, "more than was typed");
    }

    #[test]
    fn backspace() {
        assert_eq!(typing("tx\u{8}\u{8}omw").split(3), split(0, "omw"), "the word t is gone");
        assert_eq!(typing("tox\u{8}mw").split(3), None, "still inside the word tom");
        assert_eq!(typing("ab,\u{8}c").split(1), split(0, "c"), "the comma ended the word; erasing it opens none");
        assert_eq!(typing("a, \u{8}b").split(1), split(0, "b"));
    }
}
