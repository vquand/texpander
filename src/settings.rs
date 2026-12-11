//! Texpander's own settings, in `settings.json` beside the snippet store. They are kept apart
//! from `snippets.json`, so importing, restoring or sharing a snippet file never changes them:
//! above all, it can never switch on `#{shell:…}` (TEX-23).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::{fs, io};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Whether `#{shell:cmd}` runs its command. Off until the user switches it on.
    pub shell: bool,
    /// Back the store up when it is saved and the newest backup is older than this (TEX-26).
    /// 0 turns automatic backups off.
    pub backup_every_hours: u32,
    /// How many backups are kept; older ones are deleted.
    pub backup_keep: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { shell: false, backup_every_hours: 24, backup_keep: 10 }
    }
}

/// `settings.json` in the same folder as the store file `store`.
pub fn path_for(store: &Path) -> PathBuf {
    store.with_file_name("settings.json")
}

impl Settings {
    /// A missing file gives the defaults. A broken one is an error, so it is never overwritten.
    pub fn load_from(path: &Path) -> io::Result<Self> {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    /// The settings for the store file `store`; the defaults (shell off) when they can't be read.
    pub fn for_store(store: &Path) -> Self {
        let path = path_for(store);
        Self::load_from(&path).unwrap_or_else(|e| {
            eprintln!("texpander: {}: {e}; using the default settings", path.display());
            Self::default()
        })
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self).map_err(io::Error::other)?)?;
        fs::rename(tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_keep_shell_off_and_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("snippets.json");
        let p = path_for(&store);
        assert_eq!(p, dir.path().join("settings.json"));
        let s = Settings::for_store(&store);
        assert!(!s.shell);
        assert_eq!((s.backup_every_hours, s.backup_keep), (24, 10));
        Settings { shell: true, ..s }.save_to(&p).unwrap();
        assert!(Settings::for_store(&store).shell);
        fs::write(&p, "{broken").unwrap();
        assert!(Settings::load_from(&p).is_err());
        assert!(!Settings::for_store(&store).shell, "a broken file never switches shell on");
        let partial: Settings = serde_json::from_str(r#"{"backup_keep": 3}"#).unwrap();
        assert_eq!(partial, Settings { backup_keep: 3, ..Default::default() });
    }
}
