//! Picker ranking. Every query word must hit the snippet somewhere. Per word, best hit counts:
//! keyword prefix > keyword substring > name substring > content substring > fuzzy hit (the
//! word's letters in order) on keyword or name. Ties go to the most used, then the most recent.
//! shortcut: case-insensitive only, no diacritic folding; that is TEX-15 (phase 2).

use crate::store::{Snippet, Store};

/// Indices into `store.snippets`, best first. An empty query lists every active snippet by use.
pub fn rank(query: &str, store: &Store) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut hits: Vec<(u32, &Snippet, usize)> = store
        .snippets
        .iter()
        .enumerate()
        .filter(|(_, s)| store.is_active(s))
        .filter_map(|(i, s)| score(&words, s).map(|score| (score, s, i)))
        .collect();
    hits.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(b.1.uses.cmp(&a.1.uses))
            .then(b.1.last_used.cmp(&a.1.last_used))
            .then(a.2.cmp(&b.2))
    });
    hits.into_iter().map(|h| h.2).collect()
}

fn score(words: &[String], s: &Snippet) -> Option<u32> {
    let (k, n, c) = (s.keyword.to_lowercase(), s.name.to_lowercase(), s.content.to_lowercase());
    let mut total = 0;
    for w in words {
        total += if k.starts_with(w.as_str()) {
            5
        } else if k.contains(w.as_str()) {
            4
        } else if n.contains(w.as_str()) {
            3
        } else if c.contains(w.as_str()) {
            2
        } else if subsequence(w, &k) || subsequence(w, &n) {
            1
        } else {
            return None;
        };
    }
    Some(total)
}

/// Whether the characters of `needle` appear in `hay` in order, gaps allowed.
fn subsequence(needle: &str, hay: &str) -> bool {
    let mut hay = hay.chars();
    needle.chars().all(|c| hay.any(|h| h == c))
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
        let mut all = store(vec![s(";a", "", "", 1), s(";b", "", "", 1), Snippet { group: "Off".into(), ..s(";c", "", "", 9) }]);
        all.set_group_enabled("Off", false);
        all.snippets[1].last_used = Some(Timestamp::now());
        assert_eq!(rank("", &all), vec![1, 0]);
    }
}
