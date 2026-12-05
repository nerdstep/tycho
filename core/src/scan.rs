//! Finding the music, and what changed since the last time.

use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use anyhow::{Result, ensure};

use crate::{
    db::{Db, Found},
    fingerprint::fingerprint,
    tags,
};

const EXTENSIONS: [&str; 4] = ["mp3", "m4a", "flac", "ogg"];

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Scan {
    /// New, or changed since the last scan.
    pub read: usize,
    pub unchanged: usize,
    /// Found before, but not this time.
    pub missing: usize,
    /// What couldn't be read, and why.
    pub failed: Vec<(PathBuf, String)>,
    /// Whether a folder couldn't be read. What's missing can't be told then.
    pub incomplete: bool,
}

/// Brings the library up to date with one folder. Never changes the files.
///
/// `progress` hears how many files have been looked at, and how many there are.
pub fn scan(db: &mut Db, folder: &Path, mut progress: impl FnMut(usize, usize)) -> Result<Scan> {
    ensure!(folder.is_dir(), "{} isn't a folder that can be read", folder.display());
    let mut result = Scan::default();
    let mut files = Vec::new();
    list(folder, &mut files, &mut result);

    let known = db.known_files(folder)?;
    // An empty folder is more likely a drive that isn't there than a deleted collection.
    if files.is_empty() && !known.is_empty() {
        result.incomplete = true;
    }

    // All reading comes before the first write, so a play can still be saved meanwhile.
    let mut found = Vec::new();
    for (done, (path, metadata)) in files.iter().enumerate() {
        progress(done, files.len());
        let size = metadata.len();
        let modified_at = modified_at(metadata);
        if known.get(path) == Some(&(size, modified_at)) {
            result.unchanged += 1;
            continue;
        }
        let fingerprint = match fingerprint(path) {
            Ok(fingerprint) => fingerprint,
            Err(e) => {
                result.failed.push((path.clone(), format!("{e:#}")));
                continue;
            }
        };
        // It may well play without tags, so it's kept.
        let tags = tags::read(path).unwrap_or_else(|e| {
            result.failed.push((path.clone(), format!("reading its tags failed: {e:#}")));
            Default::default()
        });
        found.push(Found { path: path.clone(), size, modified_at, fingerprint, tags });
        result.read += 1;
    }
    progress(files.len(), files.len());

    let seen: HashSet<PathBuf> = files.into_iter().map(|(path, _)| path).collect();
    let missing: Vec<PathBuf> = match result.incomplete {
        true => Vec::new(),
        false => known.into_keys().filter(|path| !seen.contains(path)).collect(),
    };
    result.missing = missing.len();
    db.save_scan(folder, &found, &missing)?;
    Ok(result)
}

fn list(folder: &Path, files: &mut Vec<(PathBuf, fs::Metadata)>, result: &mut Scan) {
    let mut add = |entry: io::Result<fs::DirEntry>| -> io::Result<Option<PathBuf>> {
        let entry = entry?;
        let path = entry.path();
        // Links aren't followed, so there are no circles.
        if entry.file_type()?.is_dir() {
            return Ok(Some(path));
        }
        let is_music = path
            .extension()
            .is_some_and(|e| EXTENSIONS.iter().any(|known| e.eq_ignore_ascii_case(known)));
        // Windows allows names that aren't valid text. The database doesn't.
        if is_music && path.to_str().is_some() {
            files.push((path, entry.metadata()?));
        }
        Ok(None)
    };
    let mut inside = Vec::new();
    let listed = fs::read_dir(folder).and_then(|entries| {
        for entry in entries {
            inside.extend(add(entry)?);
        }
        Ok(())
    });
    if let Err(e) = listed {
        result.incomplete = true;
        result.failed.push((folder.to_owned(), e.to_string()));
    }
    for folder in inside {
        list(&folder, files, result);
    }
}

/// In milliseconds since 1970, or 0 if it's unknown or older.
fn modified_at(metadata: &fs::Metadata) -> i64 {
    let since = metadata.modified().ok().and_then(|at| at.duration_since(UNIX_EPOCH).ok());
    since.map_or(0, |since| since.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Not really playable, but that's not what's scanned for.
    fn write(folder: &Path, name: &str, seed: u8) -> PathBuf {
        let path = folder.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, vec![seed; 5000]).unwrap();
        path
    }

    fn rescan(db: &mut Db, folder: &Path) -> (usize, usize, usize) {
        let scan = scan(db, folder, |_, _| {}).unwrap();
        (scan.read, scan.unchanged, scan.missing)
    }

    #[test]
    fn only_changes_are_read_again() {
        let folder = tempfile::tempdir().unwrap();
        let mut db = Db::in_memory().unwrap();
        write(folder.path(), "a.mp3", 1);
        let b = write(folder.path(), "deep/er/b.MP3", 2);
        write(folder.path(), "cover.jpg", 3);

        assert_eq!(rescan(&mut db, folder.path()), (2, 0, 0));
        assert_eq!(rescan(&mut db, folder.path()), (0, 2, 0));
        fs::write(&b, vec![4; 6000]).unwrap();
        assert_eq!(rescan(&mut db, folder.path()), (1, 1, 0));
    }

    #[test]
    fn a_moved_file_is_the_same_track() {
        let folder = tempfile::tempdir().unwrap();
        let mut db = Db::in_memory().unwrap();
        let old = write(folder.path(), "a.mp3", 1);
        write(folder.path(), "b.mp3", 2);
        rescan(&mut db, folder.path());
        let before = db.songs().unwrap().iter().find(|s| s.path == old).unwrap().track;

        let new = folder.path().join("renamed.mp3");
        fs::rename(&old, &new).unwrap();
        assert_eq!(rescan(&mut db, folder.path()), (1, 1, 1));
        let songs = db.songs().unwrap();
        assert_eq!(songs.len(), 2);
        assert_eq!(songs.iter().find(|s| s.path == new).unwrap().track, before);
    }

    #[test]
    fn a_missing_file_can_come_back() {
        let folder = tempfile::tempdir().unwrap();
        let mut db = Db::in_memory().unwrap();
        let a = write(folder.path(), "a.mp3", 1);
        write(folder.path(), "b.mp3", 2);
        rescan(&mut db, folder.path());

        let away = folder.path().join("a.away");
        fs::rename(&a, &away).unwrap();
        assert_eq!(rescan(&mut db, folder.path()), (0, 1, 1));
        assert_eq!(db.songs().unwrap().len(), 1);
        // It's only counted once.
        assert_eq!(rescan(&mut db, folder.path()), (0, 1, 0));

        fs::rename(&away, &a).unwrap();
        assert_eq!(rescan(&mut db, folder.path()), (1, 1, 0));
        assert_eq!(db.songs().unwrap().len(), 2);
    }

    #[test]
    fn an_empty_folder_is_not_believed() {
        let folder = tempfile::tempdir().unwrap();
        let mut db = Db::in_memory().unwrap();
        let a = write(folder.path(), "a.mp3", 1);
        rescan(&mut db, folder.path());
        fs::remove_file(a).unwrap();

        let scan = scan(&mut db, folder.path(), |_, _| {}).unwrap();
        assert!(scan.incomplete);
        assert_eq!(scan.missing, 0);
        assert_eq!(db.songs().unwrap().len(), 1);
    }
}
