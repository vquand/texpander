//! Import from Beeftext's JSON combo list (TEX-13): the file Beeftext keeps its combos in
//! (`comboList.json`) or one exported from its Combos menu.
//!
//! The reader is lenient because Beeftext's format changed over versions: combos may be the top
//! level array or under `"combos"`; keyword is `keyword` or the older `comboText`; content is
//! `snippet` or the older `substitutionText`; a combo's `group` is a group uuid. Dates may be
//! RFC 3339 or a local `yyyy-MM-ddTHH:mm:ss[.zzz]`; unreadable dates are left empty.
//! A combo's matching mode and case sensitivity (TEX-19) are kept when they are set: Beeftext
//! numbers them 0 default, 1 strict or case-sensitive, 2 loose or case-insensitive (`matchingMode`,
//! `caseSensitivity`); older files have `useLooseMatching`. "Default" keeps texpander's default.

use crate::store::{Group, Matching, Snippet, Store};
use jiff::{Timestamp, civil::DateTime, tz::TimeZone};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub added: usize,
    /// Keywords already in the store, which are left as they are.
    pub skipped: Vec<String>,
    /// Combos with no keyword or no content.
    pub invalid: usize,
    pub groups_added: usize,
}

pub fn import(json: &str, store: &mut Store) -> Result<Report, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| format!("not JSON: {e}"))?;
    let (combos, groups) = match &root {
        Value::Array(combos) => (combos.as_slice(), &[][..]),
        Value::Object(o) => (
            o.get("combos").and_then(Value::as_array).map(Vec::as_slice).ok_or("no \"combos\" list")?,
            o.get("groups").and_then(Value::as_array).map_or(&[][..], Vec::as_slice),
        ),
        _ => return Err("expected a JSON object or array".into()),
    };

    let mut report = Report::default();
    let mut group_names = HashMap::new();
    for g in groups {
        let name = str_of(g, &["name"]).unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        if let Some(uuid) = str_of(g, &["uuid"]) {
            group_names.insert(uuid, name.clone());
        }
        if store.group(&name).is_none() {
            store.groups.push(Group {
                name,
                description: str_of(g, &["description"]).unwrap_or_default(),
                enabled: g.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            });
            report.groups_added += 1;
        }
    }

    for c in combos {
        let keyword = str_of(c, &["keyword", "comboText"]).unwrap_or_default();
        let content = str_of(c, &["snippet", "substitutionText"]).unwrap_or_default();
        if keyword.trim().is_empty() || content.is_empty() {
            report.invalid += 1;
            continue;
        }
        if store.find(&keyword).is_some() {
            report.skipped.push(keyword);
            continue;
        }
        let group = str_of(c, &["group"]).and_then(|u| group_names.get(&u).cloned()).unwrap_or_default();
        let snippet = Snippet {
            keyword,
            name: str_of(c, &["name"]).unwrap_or_default(),
            content,
            group,
            enabled: c.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            switch_to: None, // Beeftext has no input sources
            matching: matching_of(c),
            case_sensitive: case_of(c),
            html: false, // Beeftext snippets are plain text
            uses: 0,
            created: date_of(c, &["creationDateTime", "created"]),
            modified: date_of(c, &["modificationDateTime", "lastModified", "modified"]),
            last_used: date_of(c, &["lastUseDateTime", "lastUse"]),
        };
        store.add(snippet).map_err(|e| e.to_string())?;
        report.added += 1;
    }
    Ok(report)
}

fn matching_of(c: &Value) -> Option<Matching> {
    match c.get("matchingMode") {
        Some(Value::Number(n)) => match n.as_u64() {
            Some(1) => Some(Matching::Strict),
            Some(2) => Some(Matching::Loose),
            _ => None,
        },
        Some(Value::String(s)) => Matching::parse(&s.to_lowercase()),
        _ => c
            .get("useLooseMatching")
            .and_then(Value::as_bool)
            .map(|loose| if loose { Matching::Loose } else { Matching::Strict }),
    }
}

fn case_of(c: &Value) -> Option<bool> {
    match c.get("caseSensitivity") {
        Some(Value::Number(n)) => match n.as_u64() {
            Some(1) => Some(true),
            Some(2) => Some(false),
            _ => None,
        },
        _ => c.get("caseSensitive").and_then(Value::as_bool),
    }
}

fn str_of(v: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| v.get(*k)?.as_str().map(str::to_string))
}

fn date_of(v: &Value, keys: &[&str]) -> Option<Timestamp> {
    let s = str_of(v, keys)?;
    s.parse::<Timestamp>().ok().or_else(|| {
        let local: DateTime = s.parse().ok()?;
        Some(local.to_zoned_datetime(TimeZone::system()).ok()?.timestamp())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPORT: &str = r#"{
      "fileVersion": 7,
      "groups": [
        {"uuid": "{g1}", "name": "Work", "description": "Office", "enabled": false},
        {"uuid": "{g2}", "name": "Default", "enabled": true}
      ],
      "combos": [
        {"uuid": "{c1}", "name": "Signature", "keyword": ";sig", "snippet": "Best,\nDo", "group": "{g1}",
         "creationDateTime": "2024-05-01T09:30:00.000", "lastUseDateTime": "2025-01-02T03:04:05Z",
         "matchingMode": 1, "caseSensitivity": 2, "enabled": true},
        {"comboText": ";old", "substitutionText": "legacy", "group": "{g2}", "enabled": false,
         "useLooseMatching": true},
        {"keyword": ";dup", "snippet": "theirs"},
        {"keyword": "", "snippet": "no keyword"},
        {"keyword": ";bad", "snippet": "x", "creationDateTime": "yesterday"}
      ]
    }"#;

    #[test]
    fn imports_combos_groups_and_dates() {
        let mut store = Store::default();
        store.add(Snippet { keyword: ";dup".into(), content: "mine".into(), ..Default::default() }).unwrap();
        let r = import(EXPORT, &mut store).unwrap();
        assert_eq!(r, Report { added: 3, skipped: vec![";dup".into()], invalid: 1, groups_added: 2 });

        let sig = &store.snippets[store.find(";sig").unwrap()];
        assert_eq!((sig.name.as_str(), sig.content.as_str(), sig.group.as_str()), ("Signature", "Best,\nDo", "Work"));
        assert!(sig.created.is_some());
        assert_eq!(sig.last_used, Some("2025-01-02T03:04:05Z".parse().unwrap()));
        assert!(!store.is_active(sig)); // group Work is disabled in Beeftext
        assert_eq!((sig.matching, sig.case_sensitive), (Some(Matching::Strict), Some(false)));

        let old = &store.snippets[store.find(";old").unwrap()];
        assert_eq!((old.content.as_str(), old.group.as_str(), old.enabled), ("legacy", "Default", false));
        assert_eq!((old.matching, old.case_sensitive), (Some(Matching::Loose), None));
        assert_eq!(store.snippets[store.find(";dup").unwrap()].content, "mine");
        let bad = &store.snippets[store.find(";bad").unwrap()];
        assert!(bad.created.is_some()); // unreadable date: the store stamps the import time
        assert_eq!((bad.matching, bad.case_sensitive), (None, None)); // Beeftext's "default"
    }

    #[test]
    fn accepts_a_bare_array_and_rejects_junk() {
        let mut store = Store::default();
        let r = import(r#"[{"keyword": ";a", "snippet": "A"}]"#, &mut store).unwrap();
        assert_eq!(r.added, 1);
        assert!(import("42", &mut store).is_err());
        assert!(import("{}", &mut store).is_err());
        assert!(import("nope", &mut store).is_err());
    }
}
