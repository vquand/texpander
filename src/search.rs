//! Picker ranking. Every query word must appear somewhere (keyword, name or content);
//! keyword hits beat name hits beat content hits, then most used wins.
//! shortcut: plain case-insensitive substring match, no fuzzy or diacritic folding; upgrade in TEX-15.

use crate::store::Snippet;

/// Indices into `snippets`, best first. An empty query lists every enabled snippet by use.
pub fn rank(query: &str, snippets: &[Snippet]) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut hits: Vec<(u32, u32, usize)> = snippets
        .iter()
        .enumerate()
        .filter(|(_, s)| s.enabled)
        .filter_map(|(i, s)| {
            let (k, n, c) = (s.keyword.to_lowercase(), s.name.to_lowercase(), s.content.to_lowercase());
            let mut score = 0;
            for w in &words {
                score += if k.starts_with(w.as_str()) {
                    4
                } else if k.contains(w.as_str()) {
                    3
                } else if n.contains(w.as_str()) {
                    2
                } else if c.contains(w.as_str()) {
                    1
                } else {
                    return None;
                };
            }
            Some((score, s.uses, i))
        })
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
    hits.into_iter().map(|h| h.2).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(keyword: &str, name: &str, content: &str, uses: u32) -> Snippet {
        Snippet { keyword: keyword.into(), name: name.into(), content: content.into(), uses, ..Default::default() }
    }

    #[test]
    fn ranks_keyword_then_name_then_use() {
        let all = [
            s(";sig", "Signature", "Best, Will", 0),
            s(";addr", "Home address", "1 Le Loi", 5),
            s(";mail", "Email sign-off", "Regards", 9),
            Snippet { enabled: false, ..s(";si", "off", "", 99) },
        ];
        assert_eq!(rank("si", &all), vec![0, 2]); // keyword prefix beats name hit; disabled hidden
        assert_eq!(rank("", &all), vec![2, 1, 0]); // empty query: most used first
        assert_eq!(rank("home loi", &all), vec![1]); // all words must hit
        assert!(rank("nope", &all).is_empty());
    }
}
