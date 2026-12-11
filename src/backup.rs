//! Backups of the snippet store (TEX-26): `backups/snippets-<UTC time>.json` beside the store.
//!
//! - Automatic: just before the store is written, the file as it was is copied when the newest
//!   backup is older than `Settings::backup_every_hours` (24 by default; 0 turns it off). Only the
//!   newest `Settings::backup_keep` (10) are kept.
//! - `texpander backup` makes one now, `texpander backups` lists them, `texpander restore <file>`
//!   puts a backup or an exported file back (backing up the store first), and
//!   `texpander export <file>` writes the store to a file of your choice.

use crate::settings::Settings;
use crate::store::Store;
use jiff::{SignedDuration, Timestamp};
use std::path::{Path, PathBuf};
use std::{fs, io};

const PREFIX: &str = "snippets-";
const SUFFIX: &str = ".json";

/// The backup folder for the store file `store`.
pub fn dir_for(store: &Path) -> PathBuf {
    store.with_file_name("backups")
}

/// A backup's name for time `t`; names sort in time order.
fn name_at(t: Timestamp) -> String {
    format!("{PREFIX}{}{:03}Z{SUFFIX}", t.strftime("%Y%m%dT%H%M%S"), t.subsec_millisecond())
}

/// The backups of `store`, oldest first.
pub fn list(store: &Path) -> io::Result<Vec<PathBuf>> {
    let mut out: Vec<PathBuf> = match fs::read_dir(dir_for(store)) {
        Ok(entries) => entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                    n.starts_with(PREFIX) && n.ends_with(SUFFIX) && n.len() > PREFIX.len() + SUFFIX.len()
                })
            })
            .collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => vec![],
        Err(e) => return Err(e),
    };
    out.sort();
    Ok(out)
}

/// Copy the store file as it is now into a new backup, then keep only the newest `keep`.
/// Returns the new backup, or `None` when there is no store file yet.
pub fn backup_now(store: &Path, keep: u32) -> io::Result<Option<PathBuf>> {
    backup_at(store, keep, Timestamp::now())
}

fn backup_at(store: &Path, keep: u32, now: Timestamp) -> io::Result<Option<PathBuf>> {
    let bytes = match fs::read(store) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let dir = dir_for(store);
    fs::create_dir_all(&dir)?;
    let path = dir.join(name_at(now));
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, &path)?;
    prune(store, keep.max(1))?;
    Ok(Some(path))
}

fn prune(store: &Path, keep: u32) -> io::Result<()> {
    let all = list(store)?;
    let extra = all.len().saturating_sub(keep as usize);
    for old in &all[..extra] {
        fs::remove_file(old)?;
    }
    Ok(())
}

/// The automatic backup, run just before `store` is written: only when it is due.
pub fn before_save(store: &Path) {
    let s = Settings::for_store(store);
    if let Err(e) = due_backup(store, &s, Timestamp::now()) {
        // The store is still saved: a backup that fails must not lose the user's change.
        eprintln!("texpander: could not back up {}: {e}", store.display());
    }
}

fn due_backup(store: &Path, s: &Settings, now: Timestamp) -> io::Result<Option<PathBuf>> {
    if s.backup_every_hours == 0 {
        return Ok(None);
    }
    // Hours so many that the time falls before the calendar starts: never due again.
    let Ok(due) = now.checked_sub(SignedDuration::from_hours(s.backup_every_hours.into())) else {
        return Ok(None);
    };
    let newest = list(store)?.pop();
    let fresh =
        newest.is_some_and(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n > name_at(due).as_str()));
    if fresh {
        return Ok(None);
    }
    backup_at(store, s.backup_keep, now)
}

/// Put `from` (a backup or an exported store) in place of the store file `store`. The store as
/// it was is backed up first, so a restore can itself be undone. `from` must be a readable store.
pub fn restore(store: &Path, from: &Path) -> io::Result<(Store, Option<PathBuf>)> {
    // A missing file would load as an empty store, which must not replace the user's snippets.
    if !from.is_file() {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("{}: no such file", from.display())));
    }
    let st = Store::load_from(from).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", from.display())))?;
    let keep = Settings::for_store(store).backup_keep;
    let saved = backup_now(store, keep)?;
    // Written directly: an automatic backup now would only copy what was just backed up.
    write_store(&st, store)?;
    Ok((st, saved))
}

/// Write `st` to `path` as a store file, without an automatic backup.
pub fn write_store(st: &Store, path: &Path) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(st).map_err(io::Error::other)?)?;
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Snippet;

    fn t(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    fn store_with(keyword: &str) -> Store {
        Store {
            snippets: vec![Snippet { keyword: keyword.into(), content: "x".into(), ..Default::default() }],
            ..Default::default()
        }
    }

    #[test]
    fn names_sort_in_time_order() {
        assert_eq!(name_at(t("2026-12-11T12:05:01.042Z")), "snippets-20261211T120501042Z.json");
        assert!(name_at(t("2026-12-11T12:05:01.042Z")) < name_at(t("2026-12-11T12:05:01.043Z")));
        assert!(name_at(t("2026-12-11T23:59:59Z")) < name_at(t("2026-12-12T00:00:00Z")));
    }

    #[test]
    fn due_backups_follow_the_interval_and_keep_the_newest() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("snippets.json");
        let s = Settings { backup_keep: 2, ..Default::default() };
        assert_eq!(due_backup(&store, &s, t("2026-12-11T00:00:00Z")).unwrap(), None, "no store yet");
        write_store(&store_with(";a"), &store).unwrap();
        assert!(due_backup(&store, &s, t("2026-12-11T00:00:00Z")).unwrap().is_some());
        assert_eq!(due_backup(&store, &s, t("2026-12-11T23:00:00Z")).unwrap(), None, "not due yet");
        assert!(due_backup(&store, &s, t("2026-12-12T00:00:01Z")).unwrap().is_some());
        assert!(due_backup(&store, &s, t("2026-12-13T01:00:00Z")).unwrap().is_some());
        let all = list(&store).unwrap();
        assert_eq!(all.len(), 2, "only the newest two are kept: {all:?}");
        assert!(all[1].ends_with("snippets-20261213T010000000Z.json"));
        let off = Settings { backup_every_hours: 0, ..Default::default() };
        assert_eq!(due_backup(&store, &off, t("2027-01-01T00:00:00Z")).unwrap(), None);
        let huge = Settings { backup_every_hours: u32::MAX, ..Default::default() };
        assert_eq!(due_backup(&store, &huge, t("2027-01-01T00:00:00Z")).unwrap(), None, "no panic");
        // Other files in the folder are never listed or deleted.
        fs::write(dir_for(&store).join("notes.txt"), "mine").unwrap();
        backup_at(&store, 1, t("2027-01-02T00:00:00Z")).unwrap();
        assert_eq!(list(&store).unwrap().len(), 1);
        assert!(dir_for(&store).join("notes.txt").exists());
    }

    #[test]
    fn restore_backs_up_first_and_refuses_junk() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("snippets.json");
        write_store(&store_with(";old"), &store).unwrap();
        let other = dir.path().join("export.json");
        write_store(&store_with(";new"), &other).unwrap();
        let (st, saved) = restore(&store, &other).unwrap();
        assert!(st.find(";new").is_some());
        assert!(Store::load_from(&store).unwrap().find(";new").is_some());
        let saved = saved.unwrap();
        assert!(Store::load_from(&saved).unwrap().find(";old").is_some(), "the old store was backed up");
        fs::write(&other, "{nope").unwrap();
        assert!(restore(&store, &other).is_err());
        assert!(restore(&store, &dir.path().join("missing.json")).is_err());
        assert!(Store::load_from(&store).unwrap().find(";new").is_some(), "a failed restore changes nothing");
    }
}
