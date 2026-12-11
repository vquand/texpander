//! Snippet store: one JSON file, `$XDG_CONFIG_HOME/texpander/snippets.json`.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::{fs, io};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snippet {
    /// Typed trigger (phase 3) and the first thing the picker matches.
    pub keyword: String,
    pub name: String,
    pub content: String,
    /// Name of a group in `Store::groups`; empty means no group. A group that is not listed
    /// counts as enabled.
    pub group: String,
    pub enabled: bool,
    /// Input source to switch to after this snippet is inserted (TEX-16); `None` keeps the
    /// current one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub switch_to: Option<Lang>,
    /// When a typed keyword expands (TEX-19); `None` uses `Store::defaults`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matching: Option<Matching>,
    /// Whether a typed keyword must match case (TEX-19); `None` uses `Store::defaults`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub case_sensitive: Option<bool>,
    /// The content is HTML (TEX-24): it is inserted as rich text, with a plain text copy for apps
    /// that only take plain text.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub html: bool,
    /// Ranks the picker: most used first.
    pub uses: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<Timestamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified: Option<Timestamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_used: Option<Timestamp>,
}

impl Default for Snippet {
    fn default() -> Self {
        // A snippet written by hand without "enabled" should work.
        Self {
            keyword: String::new(),
            name: String::new(),
            content: String::new(),
            group: String::new(),
            enabled: true,
            switch_to: None,
            matching: None,
            case_sensitive: None,
            html: false,
            uses: 0,
            created: None,
            modified: None,
            last_used: None,
        }
    }
}

/// An input source by language: English (an English keyboard layout) or Vietnamese
/// (ibus-bamboo, or another Vietnamese input method or layout).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    En,
    Vi,
}

impl Lang {
    pub fn as_str(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Vi => "vi",
        }
    }

    pub fn parse(s: &str) -> Option<Lang> {
        match s {
            "en" => Some(Lang::En),
            "vi" => Some(Lang::Vi),
            _ => None,
        }
    }
}

/// When a typed keyword expands (TEX-19).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Matching {
    /// As a whole word, once a space or punctuation mark follows it; the mark is kept.
    #[default]
    Strict,
    /// As soon as its last character is typed, even inside a word.
    Loose,
}

impl Matching {
    pub fn as_str(self) -> &'static str {
        match self {
            Matching::Strict => "strict",
            Matching::Loose => "loose",
        }
    }

    pub fn parse(s: &str) -> Option<Matching> {
        match s {
            "strict" => Some(Matching::Strict),
            "loose" => Some(Matching::Loose),
            _ => None,
        }
    }
}

/// What a snippet with no `matching` or `case_sensitive` of its own uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Defaults {
    pub matching: Matching,
    pub case_sensitive: bool,
}

impl Default for Defaults {
    fn default() -> Self {
        Self { matching: Matching::Strict, case_sensitive: true }
    }
}

impl Defaults {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    pub name: String,
    pub description: String,
    pub enabled: bool,
}

impl Default for Group {
    fn default() -> Self {
        Self { name: String::new(), description: String::new(), enabled: true }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    #[serde(skip_serializing_if = "Defaults::is_default")]
    pub defaults: Defaults,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Group>,
    pub snippets: Vec<Snippet>,
}

pub fn path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .expect("neither XDG_CONFIG_HOME nor HOME is set");
    base.join("texpander").join("snippets.json")
}

impl Store {
    pub fn load() -> io::Result<Self> {
        Self::load_from(&path())
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to(&path())
    }

    /// A missing file is an empty store; a broken one is an error, so it is never overwritten.
    pub fn load_from(path: &Path) -> io::Result<Self> {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    /// Write to a temp file then rename, so a crash never leaves a half-written store. The file as
    /// it was is backed up first when a backup is due (TEX-26).
    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        crate::backup::before_save(path);
        crate::backup::write_store(self, path)
    }

    pub fn find(&self, keyword: &str) -> Option<usize> {
        self.snippets.iter().position(|s| s.keyword == keyword)
    }

    pub fn group(&self, name: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.name == name)
    }

    /// Whether a snippet can be picked or expanded: it and its group are both enabled.
    pub fn is_active(&self, s: &Snippet) -> bool {
        s.enabled && self.group(&s.group).is_none_or(|g| g.enabled)
    }

    /// How snippet `s` expands when typed: its own setting, else the store default.
    pub fn matching_of(&self, s: &Snippet) -> Matching {
        s.matching.unwrap_or(self.defaults.matching)
    }

    /// Whether snippet `s`'s keyword must be typed in the same case.
    pub fn case_sensitive_of(&self, s: &Snippet) -> bool {
        s.case_sensitive.unwrap_or(self.defaults.case_sensitive)
    }

    /// Add a new snippet, stamping its times. Keywords are unique; an empty one is refused.
    pub fn add(&mut self, mut snippet: Snippet) -> io::Result<usize> {
        check_keyword(&snippet.keyword)?;
        if self.find(&snippet.keyword).is_some() {
            return Err(io::Error::other(format!("keyword {:?} already exists", snippet.keyword)));
        }
        let now = Timestamp::now();
        snippet.created.get_or_insert(now);
        snippet.modified.get_or_insert(now);
        self.ensure_group(&snippet.group);
        self.snippets.push(snippet);
        Ok(self.snippets.len() - 1)
    }

    /// Replace snippet `i`, keeping its creation time and usage, and stamping `modified`.
    pub fn update(&mut self, i: usize, mut snippet: Snippet) -> io::Result<()> {
        check_keyword(&snippet.keyword)?;
        if self.find(&snippet.keyword).is_some_and(|j| j != i) {
            return Err(io::Error::other(format!("keyword {:?} already exists", snippet.keyword)));
        }
        let old = &self.snippets[i];
        snippet.created = old.created;
        snippet.uses = old.uses;
        snippet.last_used = old.last_used;
        snippet.modified = Some(Timestamp::now());
        self.ensure_group(&snippet.group);
        self.snippets[i] = snippet;
        Ok(())
    }

    pub fn remove(&mut self, keyword: &str) -> Option<Snippet> {
        self.find(keyword).map(|i| self.snippets.remove(i))
    }

    /// Count one use of `keyword` in the store file at `path`. It re-reads the file first, so a
    /// snippet added or edited elsewhere while the picker was open is kept.
    pub fn record_use_in(path: &Path, keyword: &str) -> io::Result<()> {
        let mut st = Self::load_from(path)?;
        match st.find(keyword) {
            Some(i) => {
                st.record_use(i);
                st.save_to(path)
            }
            None => Ok(()), // removed meanwhile: nothing to count
        }
    }

    /// Count one use of snippet `i`.
    pub fn record_use(&mut self, i: usize) {
        let s = &mut self.snippets[i];
        s.uses = s.uses.saturating_add(1);
        s.last_used = Some(Timestamp::now());
    }

    /// List a group the first time a snippet names it, so it can be switched off later.
    pub fn ensure_group(&mut self, name: &str) {
        if !name.is_empty() && self.group(name).is_none() {
            self.groups.push(Group { name: name.into(), ..Default::default() });
        }
    }

    pub fn set_group_enabled(&mut self, name: &str, enabled: bool) {
        self.ensure_group(name);
        if let Some(g) = self.groups.iter_mut().find(|g| g.name == name) {
            g.enabled = enabled;
        }
    }
}

fn check_keyword(keyword: &str) -> io::Result<()> {
    if keyword.trim().is_empty() {
        return Err(io::Error::other("keyword is empty"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(keyword: &str) -> Snippet {
        Snippet { keyword: keyword.into(), content: "x".into(), ..Default::default() }
    }

    #[test]
    fn missing_fields_take_defaults() {
        let s: Store = serde_json::from_str(r#"{"snippets":[{"keyword":";a","content":"x"}]}"#).unwrap();
        assert_eq!(s.snippets[0].keyword, ";a");
        assert_eq!(s.snippets[0].uses, 0);
        assert!(s.snippets[0].enabled);
        assert!(s.snippets[0].created.is_none());
        assert!(s.snippets[0].switch_to.is_none());
        assert!(s.groups.is_empty());
    }

    #[test]
    fn switch_to_round_trips_and_is_left_out_when_unset() {
        let st: Store =
            serde_json::from_str(r#"{"snippets":[{"keyword":";a","switch_to":"vi"},{"keyword":";b"}]}"#).unwrap();
        assert_eq!(st.snippets[0].switch_to, Some(Lang::Vi));
        let json = serde_json::to_string(&st).unwrap();
        assert_eq!(json.matches("switch_to").count(), 1, "{json}");
        assert!(serde_json::from_str::<Store>(r#"{"snippets":[{"keyword":";a","switch_to":"fr"}]}"#).is_err());
        assert_eq!(Lang::parse("en").map(Lang::as_str), Some("en"));
        assert_eq!(Lang::parse("EN"), None);
    }

    #[test]
    fn matching_and_case_fall_back_to_the_defaults() {
        let mut st: Store = serde_json::from_str(
            r#"{"snippets":[{"keyword":";a"},{"keyword":";b","matching":"loose","case_sensitive":false}]}"#,
        )
        .unwrap();
        let (a, b) = (st.snippets[0].clone(), st.snippets[1].clone());
        assert_eq!((st.matching_of(&a), st.case_sensitive_of(&a)), (Matching::Strict, true));
        assert_eq!((st.matching_of(&b), st.case_sensitive_of(&b)), (Matching::Loose, false));
        let json = serde_json::to_string(&st).unwrap();
        assert!(!json.contains("defaults"), "default defaults are left out: {json}");
        assert_eq!(json.matches("matching").count(), 1, "{json}");

        st.defaults = Defaults { matching: Matching::Loose, case_sensitive: false };
        assert_eq!((st.matching_of(&a), st.case_sensitive_of(&a)), (Matching::Loose, false));
        let back: Store = serde_json::from_str(&serde_json::to_string(&st).unwrap()).unwrap();
        assert_eq!(back.defaults, st.defaults);
        assert!(serde_json::from_str::<Store>(r#"{"snippets":[{"keyword":";a","matching":"fuzzy"}]}"#).is_err());
        assert_eq!(Matching::parse("loose").map(Matching::as_str), Some("loose"));
    }

    #[test]
    fn add_stamps_and_refuses_duplicates() {
        let mut st = Store::default();
        let i = st.add(Snippet { group: "Work".into(), ..s(";a") }).unwrap();
        assert!(st.snippets[i].created.is_some() && st.snippets[i].modified.is_some());
        assert_eq!(st.groups.len(), 1);
        assert!(st.add(s(";a")).is_err());
        assert!(st.add(s("  ")).is_err());
    }

    #[test]
    fn update_keeps_usage_and_creation() {
        let mut st = Store::default();
        let i = st.add(s(";a")).unwrap();
        st.record_use(i);
        let created = st.snippets[i].created;
        st.update(i, Snippet { content: "new".into(), ..s(";b") }).unwrap();
        assert_eq!(st.snippets[i].uses, 1);
        assert_eq!(st.snippets[i].created, created);
        assert!(st.snippets[i].last_used.is_some());
        assert_eq!(st.snippets[i].keyword, ";b");
        st.add(s(";c")).unwrap();
        assert!(st.update(i, s(";c")).is_err());
    }

    #[test]
    fn disabled_group_hides_its_snippets() {
        let mut st = Store::default();
        let i = st.add(Snippet { group: "Work".into(), ..s(";a") }).unwrap();
        assert!(st.is_active(&st.snippets[i]));
        st.set_group_enabled("Work", false);
        assert!(!st.is_active(&st.snippets[i]));
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub").join("snippets.json");
        assert_eq!(Store::load_from(&p).unwrap(), Store::default());
        let mut st = Store::default();
        st.add(Snippet { group: "G".into(), ..s(";a") }).unwrap();
        st.save_to(&p).unwrap();
        assert_eq!(Store::load_from(&p).unwrap(), st);
        fs::write(&p, "{broken").unwrap();
        assert!(Store::load_from(&p).is_err());
    }

    #[test]
    fn record_use_rereads_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("snippets.json");
        let mut picker_copy = Store::default();
        picker_copy.add(s(";a")).unwrap();
        picker_copy.save_to(&p).unwrap();
        // While the picker is open, the manager adds ;b.
        let mut other = Store::load_from(&p).unwrap();
        other.add(s(";b")).unwrap();
        other.save_to(&p).unwrap();
        Store::record_use_in(&p, ";a").unwrap();
        Store::record_use_in(&p, ";gone").unwrap();
        let st = Store::load_from(&p).unwrap();
        assert!(st.find(";b").is_some(), "snippet added meanwhile was lost");
        assert_eq!(st.snippets[st.find(";a").unwrap()].uses, 1);
    }
}
