//! Picker ranking. Every query word must hit the snippet somewhere. Per word, best hit counts:
//! keyword prefix > keyword substring > name substring > content substring > fuzzy hit (the
//! word's letters in order) on keyword or name. Ties go to the most used, then the most recent.
//!
//! Matching ignores case and folds diacritics (TEX-15): a letter typed without a mark matches
//! the letter with any marks, so "dia chi" finds "địa chỉ". Marks that are typed must be there:
//! "dĩa" does not find "địa", but "chơ" (typed halfway to "chở") still finds "chở".

use crate::store::{Snippet, Store};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::{decompose_canonical, is_combining_mark};

/// Indices into `store.snippets`, best first. An empty query lists every active snippet by use.
pub fn rank(query: &str, store: &Store) -> Vec<usize> {
    let words: Vec<Vec<char>> = query.split_whitespace().map(prepare).collect();
    let mut hits: Vec<(u32, &Snippet, usize)> = store
        .snippets
        .iter()
        .enumerate()
        .filter(|(_, s)| store.is_active(s))
        .filter_map(|(i, s)| score(&words, s).map(|score| (score, s, i)))
        .collect();
    hits.sort_by(|a, b| {
        b.0.cmp(&a.0).then(b.1.uses.cmp(&a.1.uses)).then(b.1.last_used.cmp(&a.1.last_used)).then(a.2.cmp(&b.2))
    });
    hits.into_iter().map(|h| h.2).collect()
}

fn score(words: &[Vec<char>], s: &Snippet) -> Option<u32> {
    if words.is_empty() {
        return Some(0);
    }
    let (k, n) = (prepare(&s.keyword), prepare(&s.name));
    let mut c = None; // the content can be long: prepare it only if a word gets that far
    let mut total = 0;
    for w in words {
        total += if starts_with(&k, w) {
            5
        } else if contains(&k, w) {
            4
        } else if contains(&n, w) {
            3
        } else if contains(c.get_or_insert_with(|| prepare(&s.content)), w) {
            2
        } else if subsequence(w, &k) || subsequence(w, &n) {
            1
        } else {
            return None;
        };
    }
    Some(total)
}

/// Text ready to match: lower case, composed (NFC), one `char` per letter with its marks.
pub fn prepare(text: &str) -> Vec<char> {
    text.to_lowercase().nfc().collect()
}

/// Whether `needle` occurs in `hay`, both from [`prepare`]. An empty needle is always found.
pub fn contains(hay: &[char], needle: &[char]) -> bool {
    needle.is_empty() || hay.windows(needle.len()).any(|w| starts_with(w, needle))
}

fn starts_with(hay: &[char], needle: &[char]) -> bool {
    hay.len() >= needle.len() && hay.iter().zip(needle).all(|(&h, &q)| same(q, h))
}

/// Whether the letters of `needle` appear in `hay` in order, gaps allowed.
fn subsequence(needle: &[char], hay: &[char]) -> bool {
    let mut hay = hay.iter();
    needle.iter().all(|&q| hay.any(|&h| same(q, h)))
}

/// Whether typed letter `q` matches letter `h`: the same base letter, and every mark on `q` is
/// also on `h`.
fn same(q: char, h: char) -> bool {
    if q == h {
        return true;
    }
    if q.is_ascii() && h.is_ascii() {
        return false;
    }
    let (qb, qm) = split(q);
    let (hb, hm) = split(h);
    qb == hb && qm.as_slice().iter().all(|m| hm.as_slice().contains(m))
}

/// Up to four combining marks; a letter with more is not folded.
#[derive(Default)]
struct Marks {
    len: usize,
    marks: [char; 4],
}

impl Marks {
    fn as_slice(&self) -> &[char] {
        &self.marks[..self.len]
    }
}

/// A letter's base and its marks: "ở" is "o" with a horn and a hook. "đ" counts as "d" with a
/// stroke, though Unicode does not decompose it. A letter that does not decompose into a base
/// and combining marks (Hangul, for one) is its own base.
fn split(c: char) -> (char, Marks) {
    const STROKE: char = '\u{0335}';
    match c {
        'đ' => return ('d', Marks { len: 1, marks: [STROKE; 4] }),
        c if c.is_ascii() => return (c, Marks::default()),
        _ => {}
    }
    let (mut base, mut marks, mut atomic) = (None, Marks::default(), false);
    decompose_canonical(c, |d| match base {
        None => base = Some(d),
        Some(_) if is_combining_mark(d) && marks.len < marks.marks.len() => {
            marks.marks[marks.len] = d;
            marks.len += 1;
        }
        Some(_) => atomic = true,
    });
    match base {
        Some(b) if !atomic => (b, marks),
        _ => (c, Marks::default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::Timestamp;

    fn s(keyword: &str, name: &str, content: &str, uses: u32) -> Snippet {
        Snippet { keyword: keyword.into(), name: name.into(), content: content.into(), uses, ..Default::default() }
    }

    fn store(snippets: Vec<Snippet>) -> Store {
        Store { snippets, ..Default::default() }
    }

    #[test]
    fn ranks_keyword_then_name_then_use() {
        let all = store(vec![
            s(";sig", "Signature", "Best, Will", 0),
            s(";addr", "Home address", "1 Le Loi", 5),
            s(";mail", "Email sign-off", "Regards", 9),
            Snippet { enabled: false, ..s(";si", "off", "", 99) },
        ]);
        assert_eq!(rank("si", &all), vec![0, 2]); // keyword prefix beats name hit; disabled hidden
        assert_eq!(rank("", &all), vec![2, 1, 0]); // empty query: most used first
        assert_eq!(rank("home loi", &all), vec![1]); // all words must hit
        assert!(rank("nope", &all).is_empty());
    }

    #[test]
    fn fuzzy_hits_keyword_and_name_only() {
        let all = store(vec![s(";address", "Home", "", 0), s(";x", "", "a long text with d r s in it", 0)]);
        assert_eq!(rank("adrs", &all), vec![0]); // a-d-r-s in order in ";address"; content is not fuzzy-matched
        assert!(rank("sda", &all).is_empty()); // order matters
    }

    #[test]
    fn disabled_group_hidden_and_recent_breaks_ties() {
        let mut all =
            store(vec![s(";a", "", "", 1), s(";b", "", "", 1), Snippet { group: "Off".into(), ..s(";c", "", "", 9) }]);
        all.set_group_enabled("Off", false);
        all.snippets[1].last_used = Some(Timestamp::now());
        assert_eq!(rank("", &all), vec![1, 0]);
    }

    #[test]
    fn diacritics_fold_one_way() {
        let all = store(vec![
            s(";dc", "Địa chỉ nhà", "", 0),
            s(";dia", "Cái dĩa", "", 0),
            s(";cho", "", "Chở hàng", 0),
            s(";nfd", "", "Tie\u{0302}\u{0301}ng Vie\u{0323}\u{0302}t", 0), // decomposed (NFD) text
        ]);
        assert_eq!(rank("dia chi", &all), vec![0]); // bare letters match any marks
        assert_eq!(rank("ĐỊA", &all), vec![0]); // upper case, marks typed: must be there
        assert_eq!(rank("dĩa", &all), vec![1]); // a typed tilde does not match a dot below
        assert_eq!(rank("đia", &all), vec![0]); // đ typed, tone not yet
        assert_eq!(rank("dia", &all), vec![1, 0]); // keyword hit first
        assert_eq!(rank("chơ", &all), vec![2]); // horn typed, hook not yet
        assert_eq!(rank("chỏ", &all), vec![2]); // hook typed, horn left out: still a subset
        assert!(rank("chó", &all).is_empty()); // an acute is not on "ở"
        assert_eq!(rank("tieng viet", &all), vec![3]);
        assert_eq!(rank("tiếng việt", &all), vec![3]); // composed query, decomposed content
        assert_eq!(rank("dcn", &all), vec![0]); // fuzzy hit folds too: d-c-n in "địa chỉ nhà"
    }

    #[test]
    fn letters_that_do_not_split_stay_whole() {
        assert!(same('d', 'đ') && !same('đ', 'd'));
        assert!(same('o', 'ở') && same('ơ', 'ở') && !same('ở', 'ơ'));
        assert!(!same('가', '각')); // Hangul decomposes into letters, not marks
        assert!(!same('a', 'b') && !same('e', 'ạ'));
        assert!(contains(&prepare("xyz"), &[]));
    }
}
