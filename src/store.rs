//! Snippet store: one JSON file, `$XDG_CONFIG_HOME/texpander/snippets.json`.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::{fs, io};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snippet {
    /// Typed trigger (phase 3) and the first thing the picker matches.
    pub keyword: String,
    pub name: String,
    pub content: String,
    pub group: String,
    pub enabled: bool,
    /// Ranks the picker: most used first.
    pub uses: u32,
}

impl Default for Snippet {
    fn default() -> Self {
        // A snippet written by hand without "enabled" should work.
        Self { keyword: String::new(), name: String::new(), content: String::new(), group: String::new(), enabled: true, uses: 0 }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    pub snippets: Vec<Snippet>,
}

pub fn path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .expect("neither XDG_CONFIG_HOME nor HOME is set");
    base.join("texpander").join("snippets.json")
}

impl Store {
    /// A missing file is an empty store; a broken one is an error, so it is never overwritten.
    pub fn load() -> io::Result<Self> {
        match fs::read(path()) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    /// Write to a temp file then rename, so a crash never leaves a half-written store.
    pub fn save(&self) -> io::Result<()> {
        let path = path();
        fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self).map_err(io::Error::other)?)?;
        fs::rename(tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_take_defaults() {
        let s: Store = serde_json::from_str(r#"{"snippets":[{"keyword":";a","content":"x"}]}"#).unwrap();
        assert_eq!(s.snippets[0].keyword, ";a");
        assert_eq!(s.snippets[0].uses, 0);
        assert!(s.snippets[0].enabled);
    }
}
