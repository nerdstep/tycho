//! Everything Tycho keeps. The files on disk say what's in the library, so that part can be
//! scanned again. The history exists only here.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use anyhow::{Context, Result};
use rusqlite::{Connection, Row, TransactionBehavior, params};

use crate::{
    names::{self, Words},
    signal::{Answer, Offer, Today},
    tags::Tags,
    tidy::{Change, Field},
};

/// A change to a file's tags, decided in Tycho.
#[derive(Debug, Clone)]
pub struct Fix {
    pub id: i64,
    pub path: PathBuf,
    pub field: Field,
    pub value: Option<String>,
    /// What the file said.
    pub before: Option<String>,
    pub source: String,
    pub about: String,
    pub decided_at: i64,
    pub applied_at: Option<i64>,
}

/// A file left out of the library in Tidy up.
#[derive(Debug, Clone)]
pub struct LeftOut {
    pub path: PathBuf,
    pub about: String,
    pub decided_at: i64,
}

const BACKUP_EVERY: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const BACKUPS: usize = 4;

pub struct Db(Connection);

/// A file that's there, with what's known about its track.
#[derive(Debug, Clone)]
pub struct Song {
    /// Stays the same while the app runs, even if the file is read again.
    pub id: i64,
    /// The track. Copies of a file share it.
    pub track: i64,
    pub path: PathBuf,
    pub tags: Tags,
    /// How often the track was heard, and when it last was, in milliseconds since 1970.
    pub heard: u32,
    pub last_heard: Option<i64>,
    /// Until when the track rests, in milliseconds since 1970, if it was rested and not brought
    /// back since. It can be over already.
    pub resting_until: Option<i64>,
    pub retired: bool,
}

impl Song {
    /// Whether shuffle, the daily signal and the time dial leave it out now.
    pub fn is_passed_over(&self, now: i64) -> bool {
        self.retired || self.resting_until.is_some_and(|until| now < until)
    }

    /// The file name, if it has no title.
    pub fn title(&self) -> String {
        let stem = || self.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        self.tags.title.clone().unwrap_or_else(stem)
    }

    /// The folder's name, if it has no artist.
    pub fn artist(&self) -> String {
        let folder = || {
            let name = self.path.parent().and_then(Path::file_name).unwrap_or_default();
            name.to_string_lossy().into_owned()
        };
        self.tags.artist.clone().unwrap_or_else(folder)
    }

    /// Whether every word of `query` is in its title, artist, album or file name.
    pub fn matches(&self, query: &str) -> bool {
        let album = self.tags.album.as_deref().unwrap_or_default();
        let file = self.path.file_stem().unwrap_or_default().to_string_lossy();
        let words = Words::new(&[&self.title(), &self.artist(), album, &file]);
        names::words(query).iter().all(|word| words.has(word))
    }
}

/// Where a play came from, to see later whether suggestions work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    Picked,
    Shuffle,
    /// Picked from today's signal.
    Signal,
}

impl From {
    fn name(self) -> &'static str {
        match self {
            Self::Picked => "picked",
            Self::Shuffle => "shuffle",
            Self::Signal => "signal",
        }
    }
}

/// An explicit choice about a track. A skip or a play is never one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Not now. It runs out by itself after `REST_MS`.
    Rest,
    /// Until it's brought back.
    Retire,
    /// Clears a rest or a retirement.
    Back,
}

/// How long a rest lasts: 90 days.
pub const REST_MS: i64 = 90 * 24 * 60 * 60 * 1000;

impl Verdict {
    fn name(self) -> &'static str {
        match self {
            Self::Rest => "rest",
            Self::Retire => "retire",
            Self::Back => "back",
        }
    }
}

/// How a play ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    Finished,
    Skipped,
    Stopped,
    Failed,
}

impl Ended {
    fn name(self) -> &'static str {
        match self {
            Self::Finished => "finished",
            Self::Skipped => "skipped",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PastPlay {
    /// When it started, by the clock on the wall then.
    pub at: String,
    pub listened_ms: u64,
    pub heard: bool,
    /// Missing while it's playing, or if Tycho crashed.
    pub ended_by: Option<String>,
    pub title: String,
    pub artist: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub files: u32,
    pub tracks: u32,
    pub duration_ms: u64,
    /// Tracks heard at least once.
    pub charted: u32,
    pub plays: u32,
    pub listened_ms: u64,
}

/// What a scan found in a new or changed file.
pub(crate) struct Found {
    pub path: PathBuf,
    pub size: u64,
    pub modified_at: i64,
    pub fingerprint: Vec<u8>,
    pub tags: Tags,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let conn =
            Connection::open(path).with_context(|| format!("opening {} failed", path.display()))?;
        Self::set_up(conn)
    }

    #[cfg(test)]
    pub(crate) fn in_memory() -> Result<Self> {
        Self::set_up(Connection::open_in_memory()?)
    }

    fn set_up(conn: Connection) -> Result<Self> {
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")?;
        // Schema changes, in order. `user_version` counts how many have been applied.
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version < 1 {
            conn.execute_batch(
                "BEGIN IMMEDIATE;
                 CREATE TABLE folders (
                     path TEXT PRIMARY KEY
                 );
                 -- Never deleted from, since the history refers to it.
                 CREATE TABLE tracks (
                     id                INTEGER PRIMARY KEY,
                     fingerprint       BLOB    NOT NULL UNIQUE,
                     -- The earliest date any of its files ever had. Retagging can change the
                     -- one on the file.
                     first_modified_at INTEGER NOT NULL
                 );
                 CREATE TABLE files (
                     path          TEXT PRIMARY KEY,
                     track_id      INTEGER NOT NULL REFERENCES tracks (id),
                     size          INTEGER NOT NULL,
                     modified_at   INTEGER NOT NULL,
                     missing_since INTEGER,
                     title         TEXT,
                     artist        TEXT,
                     album         TEXT,
                     album_artist  TEXT,
                     genre         TEXT,
                     year          INTEGER,
                     disc          INTEGER,
                     number        INTEGER,
                     duration_ms   INTEGER NOT NULL
                 );
                 CREATE INDEX files_by_track ON files (track_id);
                 CREATE TABLE plays (
                     id             INTEGER PRIMARY KEY,
                     track_id       INTEGER NOT NULL REFERENCES tracks (id),
                     started_at     INTEGER NOT NULL,
                     utc_offset_min INTEGER NOT NULL,
                     listened_ms    INTEGER NOT NULL DEFAULT 0,
                     heard          INTEGER NOT NULL DEFAULT 0,
                     ended_by       TEXT,
                     source         TEXT    NOT NULL
                 );
                 CREATE INDEX plays_by_track ON plays (track_id);
                 PRAGMA user_version = 1;
                 COMMIT;",
            )?;
        }
        if version < 2 {
            conn.execute_batch(
                "BEGIN IMMEDIATE;
                 -- Every album that was offered as the daily signal. Several a day, if others
                 -- were asked for.
                 CREATE TABLE signals (
                     id         INTEGER PRIMARY KEY,
                     day        TEXT    NOT NULL,
                     -- The first one of the album.
                     track_id   INTEGER NOT NULL REFERENCES tracks (id),
                     reason     TEXT    NOT NULL,
                     offered_at INTEGER NOT NULL,
                     answer   TEXT
                 );
                 PRAGMA user_version = 2;
                 COMMIT;",
            )?;
        }
        if version < 3 {
            conn.execute_batch(
                "BEGIN IMMEDIATE;
                 -- Changes to what a file's tags say, decided in Tycho. Only applying them
                 -- writes them into the file. Never deleted from.
                 CREATE TABLE fixes (
                     id         INTEGER PRIMARY KEY,
                     path       TEXT    NOT NULL,
                     field      TEXT    NOT NULL,
                     -- Empty to take the tag away.
                     value      TEXT,
                     -- What the file said, to undo it.
                     before     TEXT,
                     -- Where the suggestion came from.
                     source     TEXT    NOT NULL,
                     -- What it was about, for people. The fixes of one decision share it.
                     about      TEXT    NOT NULL,
                     decided_at INTEGER NOT NULL,
                     applied_at INTEGER,
                     undone_at  INTEGER
                 );
                 CREATE INDEX fixes_by_path ON fixes (path);
                 -- Gaps that were left as they are, by what they were about.
                 CREATE TABLE skips (
                     gap        TEXT    PRIMARY KEY,
                     decided_at INTEGER NOT NULL
                 );
                 PRAGMA user_version = 3;
                 COMMIT;",
            )?;
        }
        if version < 4 {
            conn.execute_batch(
                "BEGIN IMMEDIATE;
                 -- What a fix is about reads what of which, the same way for every kind.
                 UPDATE fixes SET about = 'Year of ' || substr(about, 1, length(about) - 10)
                     WHERE about LIKE '%: the year';
                 UPDATE fixes SET about = 'Artist of ' || substr(about, 1, length(about) - 12)
                     WHERE about LIKE '%: the artist';
                 UPDATE fixes SET about = 'Genre of ' || substr(about, 1, length(about) - 11)
                     WHERE about LIKE '%: the genre';
                 UPDATE fixes SET about = 'Titles of ' || substr(about, 1, length(about) - 8)
                     WHERE about LIKE '%: titles';
                 UPDATE fixes SET about = 'Track numbers of ' || substr(about, 1, length(about) - 15)
                     WHERE about LIKE '%: track numbers';
                 UPDATE fixes SET about = 'Spelling of ' || substr(about, 9)
                     WHERE about LIKE 'Spelled %';
                 PRAGMA user_version = 4;
                 COMMIT;",
            )?;
        }
        if version < 5 {
            conn.execute_batch(
                "BEGIN IMMEDIATE;
                 -- Explicit choices about tracks. A track's latest one counts. Never deleted
                 -- from.
                 CREATE TABLE verdicts (
                     id       INTEGER PRIMARY KEY,
                     track_id INTEGER NOT NULL REFERENCES tracks (id),
                     at       INTEGER NOT NULL,
                     -- rest, retire or back.
                     verdict  TEXT    NOT NULL
                 );
                 CREATE INDEX verdicts_by_track ON verdicts (track_id);
                 PRAGMA user_version = 5;
                 COMMIT;",
            )?;
        }
        if version < 6 {
            conn.execute_batch(
                "BEGIN IMMEDIATE;
                 -- Files left out of the library, as someone said in Tidy up that each holds a
                 -- whole album its songs are in already. The files stay as they are. Never
                 -- deleted from.
                 CREATE TABLE left_out (
                     id         INTEGER PRIMARY KEY,
                     path       TEXT    NOT NULL,
                     -- What it was about, for people.
                     about      TEXT    NOT NULL,
                     decided_at INTEGER NOT NULL,
                     undone_at  INTEGER
                 );
                 PRAGMA user_version = 6;
                 COMMIT;",
            )?;
        }
        Ok(Self(conn))
    }

    /// The folders that have been scanned.
    pub fn folders(&self) -> Result<Vec<PathBuf>> {
        let mut query = self.0.prepare("SELECT path FROM folders ORDER BY path")?;
        let folders = query.query_map([], |r| Ok(PathBuf::from(r.get::<_, String>(0)?)))?;
        Ok(folders.collect::<rusqlite::Result<_>>()?)
    }

    /// The size and date of every file in a folder, apart from missing ones.
    pub(crate) fn known_files(&self, folder: &Path) -> Result<HashMap<PathBuf, (u64, i64)>> {
        let mut query = self
            .0
            .prepare("SELECT path, size, modified_at FROM files WHERE missing_since IS NULL")?;
        let files = query.query_map([], |r| {
            Ok((PathBuf::from(r.get::<_, String>(0)?), (r.get(1)?, r.get(2)?)))
        })?;
        let files: rusqlite::Result<HashMap<_, _>> = files.collect();
        Ok(files?.into_iter().filter(|(path, _)| path.starts_with(folder)).collect())
    }

    pub(crate) fn save_scan(
        &mut self,
        folder: &Path,
        found: &[Found],
        missing: &[PathBuf],
    ) -> Result<()> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("INSERT OR IGNORE INTO folders VALUES (?1)", [text(folder)?])?;
        for file in found {
            let track: i64 = tx.query_row(
                "INSERT INTO tracks (fingerprint, first_modified_at) VALUES (?1, ?2)
                 ON CONFLICT DO UPDATE SET
                     first_modified_at = min(first_modified_at, excluded.first_modified_at)
                 RETURNING id",
                params![file.fingerprint, file.modified_at],
                |r| r.get(0),
            )?;
            let tags = &file.tags;
            tx.execute(
                // Not "or replace", which would give the song another ID.
                "INSERT INTO files
                     (path, track_id, size, modified_at, title, artist, album, album_artist,
                      genre, year, disc, number, duration_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                 ON CONFLICT DO UPDATE SET
                     track_id = excluded.track_id, size = excluded.size,
                     modified_at = excluded.modified_at, missing_since = NULL,
                     title = excluded.title, artist = excluded.artist, album = excluded.album,
                     album_artist = excluded.album_artist, genre = excluded.genre,
                     year = excluded.year, disc = excluded.disc, number = excluded.number,
                     duration_ms = excluded.duration_ms",
                params![
                    text(&file.path)?,
                    track,
                    file.size,
                    file.modified_at,
                    tags.title,
                    tags.artist,
                    tags.album,
                    tags.album_artist,
                    tags.genre,
                    tags.year,
                    tags.disc,
                    tags.number,
                    tags.duration_ms,
                ],
            )?;
        }
        for path in missing {
            tx.execute(
                "UPDATE files SET missing_since = ?2 WHERE path = ?1",
                params![text(path)?, now()],
            )?;
        }
        Ok(tx.commit()?)
    }

    /// Its songs come with the next scan.
    pub fn add_folder(&self, folder: &Path) -> Result<()> {
        self.0.execute("INSERT OR IGNORE INTO folders VALUES (?1)", [text(folder)?])?;
        Ok(())
    }

    /// Forgets a folder. Its songs are gone from the library, but not from the history.
    pub fn forget_folder(&mut self, folder: &Path) -> Result<()> {
        let mut files = self.known_files(folder)?;
        for other in self.folders()?.iter().filter(|other| *other != folder) {
            files.retain(|path, _| !path.starts_with(other));
        }
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM folders WHERE path = ?1", [text(folder)?])?;
        for path in files.keys() {
            tx.execute(
                "UPDATE files SET missing_since = ?2 WHERE path = ?1",
                params![text(path)?, now()],
            )?;
        }
        Ok(tx.commit()?)
    }

    /// Every file that's there, by folder, album, disc and number.
    pub fn songs(&self) -> Result<Vec<Song>> {
        let mut query = self.0.prepare(
            "SELECT files.rowid AS id, track_id, path, title, artist, album, album_artist, genre, year,
                    disc, number, duration_ms, coalesce(times, 0) AS times, last, verdict,
                    judged_at
             FROM files
             LEFT JOIN (
                 SELECT track_id, count(*) AS times, max(started_at) AS last
                 FROM plays WHERE heard GROUP BY track_id
             ) USING (track_id)
             -- SQLite takes the other columns from the row with the highest ID, the latest.
             LEFT JOIN (
                 SELECT track_id, max(id), verdict, at AS judged_at FROM verdicts GROUP BY track_id
             ) USING (track_id)
             WHERE missing_since IS NULL
               AND path NOT IN (SELECT path FROM left_out WHERE undone_at IS NULL)",
        )?;
        let songs = query.query_map([], |r| {
            let verdict: Option<String> = r.get("verdict")?;
            let judged_at: Option<i64> = r.get("judged_at")?;
            let is = |name: Verdict| verdict.as_deref() == Some(name.name());
            Ok(Song {
                id: r.get("id")?,
                track: r.get("track_id")?,
                path: PathBuf::from(r.get::<_, String>("path")?),
                tags: tags(r)?,
                heard: r.get("times")?,
                last_heard: r.get("last")?,
                resting_until: judged_at.filter(|_| is(Verdict::Rest)).map(|at| at + REST_MS),
                retired: is(Verdict::Retire),
            })
        })?;
        let mut songs: Vec<Song> = songs.collect::<rusqlite::Result<_>>()?;
        // What the tags say, as fixed in Tycho.
        let fixes = self.fixes()?;
        if !fixes.is_empty() {
            let mut by_path = HashMap::<&Path, Vec<&Fix>>::new();
            for fix in &fixes {
                by_path.entry(&fix.path).or_default().push(fix);
            }
            for song in &mut songs {
                for fix in by_path.get(song.path.as_path()).into_iter().flatten() {
                    fix.field.set(&mut song.tags, fix.value.as_deref());
                }
            }
        }
        songs.sort_by_cached_key(|song| {
            let Tags { disc, number, .. } = song.tags;
            let folder = song.path.parent().map(Path::to_owned);
            let album = song.tags.album.as_deref().map(names::key);
            (folder, album, disc, number, song.path.clone())
        });
        Ok(songs)
    }

    /// The fixes that weren't undone, the oldest first.
    pub fn fixes(&self) -> Result<Vec<Fix>> {
        let mut query = self.0.prepare(
            "SELECT id, path, field, value, before, source, about, decided_at, applied_at
             FROM fixes WHERE undone_at IS NULL ORDER BY decided_at, id",
        )?;
        let fixes = query.query_map([], |r| {
            Ok((
                Fix {
                    id: r.get("id")?,
                    path: PathBuf::from(r.get::<_, String>("path")?),
                    field: Field::Title,
                    value: r.get("value")?,
                    before: r.get("before")?,
                    source: r.get("source")?,
                    about: r.get("about")?,
                    decided_at: r.get("decided_at")?,
                    applied_at: r.get("applied_at")?,
                },
                r.get::<_, String>("field")?,
            ))
        })?;
        let mut found = Vec::new();
        for fix in fixes {
            let (fix, field) = fix?;
            // One from a later version of Tycho is left alone.
            if let Some(field) = Field::from_name(&field) {
                found.push(Fix { field, ..fix });
            }
        }
        Ok(found)
    }

    /// Saves the fixes of one decision, and returns when it was made. A file's earlier fix to the
    /// same tag is replaced.
    pub fn fix(&mut self, changes: &[Change], source: &str, about: &str) -> Result<i64> {
        let at = now();
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for change in changes {
            let path = text(&change.path)?;
            let column = change.field.name();
            // What the file itself says, whatever was fixed before. A cover isn't kept here, so
            // what it was is kept as it's applied.
            let before: Option<String> = if change.field == Field::Cover {
                None
            } else {
                tx.query_row(
                    &format!("SELECT CAST({column} AS TEXT) FROM files WHERE path = ?1"),
                    [path],
                    |r| r.get(0),
                )
                .unwrap_or(None)
            };
            tx.execute(
                "UPDATE fixes SET undone_at = ?3
                 WHERE path = ?1 AND field = ?2 AND undone_at IS NULL",
                params![path, column, at],
            )?;
            tx.execute(
                "INSERT INTO fixes (path, field, value, before, source, about, decided_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![path, column, change.after, before, source, about, at],
            )?;
        }
        tx.commit()?;
        Ok(at)
    }

    /// Undoes the fixes of one decision, or every one there is.
    pub fn undo_fixes(&self, decided_at: Option<i64>) -> Result<()> {
        self.0.execute(
            "UPDATE fixes SET undone_at = ?1
             WHERE undone_at IS NULL AND (?2 IS NULL OR decided_at = ?2)",
            params![now(), decided_at],
        )?;
        Ok(())
    }

    /// Undoes these fixes.
    pub fn undo(&mut self, ids: &[i64]) -> Result<()> {
        self.each(ids, "UPDATE fixes SET undone_at = ?2 WHERE id = ?1")
    }

    /// What a fix's file said before it, kept as it's applied: where the cover it replaces is
    /// kept, or none if it had none.
    pub fn set_before(&self, id: i64, before: Option<&str>) -> Result<()> {
        self.0.execute("UPDATE fixes SET before = ?2 WHERE id = ?1", params![id, before])?;
        Ok(())
    }

    /// Says these fixes were written into their files.
    pub fn applied(&mut self, ids: &[i64]) -> Result<()> {
        self.each(ids, "UPDATE fixes SET applied_at = ?2 WHERE id = ?1")
    }

    fn each(&mut self, ids: &[i64], sql: &str) -> Result<()> {
        let at = now();
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for id in ids {
            tx.execute(sql, params![id, at])?;
        }
        Ok(tx.commit()?)
    }

    /// Leaves files out of the library, all with one decision, and returns when it was made.
    pub fn leave_out(&mut self, paths: &[PathBuf], about: &str) -> Result<i64> {
        let at = now();
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for path in paths {
            tx.execute(
                "INSERT INTO left_out (path, about, decided_at) VALUES (?1, ?2, ?3)",
                params![text(path)?, about, at],
            )?;
        }
        tx.commit()?;
        Ok(at)
    }

    /// The files left out of the library and not brought back, the oldest first.
    pub fn left_out(&self) -> Result<Vec<LeftOut>> {
        let mut query = self.0.prepare(
            "SELECT path, about, decided_at FROM left_out WHERE undone_at IS NULL
             ORDER BY decided_at, id",
        )?;
        let left = query.query_map([], |r| {
            Ok(LeftOut {
                path: PathBuf::from(r.get::<_, String>("path")?),
                about: r.get("about")?,
                decided_at: r.get("decided_at")?,
            })
        })?;
        Ok(left.collect::<rusqlite::Result<_>>()?)
    }

    /// Brings back the files left out by one decision, or all of them.
    pub fn bring_back(&self, decided_at: Option<i64>) -> Result<()> {
        self.0.execute(
            "UPDATE left_out SET undone_at = ?1
             WHERE undone_at IS NULL AND (?2 IS NULL OR decided_at = ?2)",
            params![now(), decided_at],
        )?;
        Ok(())
    }

    /// Leaves a gap as it is.
    pub fn skip(&self, gap: &str) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO skips (gap, decided_at) VALUES (?1, ?2)",
            params![gap, now()],
        )?;
        Ok(())
    }

    /// The gaps that were left as they are.
    pub fn skips(&self) -> Result<std::collections::HashSet<String>> {
        let mut query = self.0.prepare("SELECT gap FROM skips")?;
        let skips = query.query_map([], |r| r.get(0))?;
        Ok(skips.collect::<rusqlite::Result<_>>()?)
    }

    /// Saved right away, so a crash doesn't lose it. Returns its ID.
    pub fn start_play(&self, track: i64, from: From) -> Result<i64> {
        Ok(self.0.query_row(
            "INSERT INTO plays (track_id, started_at, utc_offset_min, source)
             VALUES (?1, ?2, (strftime('%s', 'now', 'localtime') - strftime('%s', 'now')) / 60, ?3)
             RETURNING id",
            params![track, now(), from.name()],
            |r| r.get(0),
        )?)
    }

    /// Saves how far a play got. `ended` is `None` while it goes on.
    pub fn save_play(
        &self,
        play: i64,
        listened_ms: u64,
        heard: bool,
        ended: Option<Ended>,
    ) -> Result<()> {
        self.0.execute(
            "UPDATE plays SET listened_ms = ?2, heard = ?3, ended_by = ?4 WHERE id = ?1",
            params![play, listened_ms, heard, ended.map(Ended::name)],
        )?;
        Ok(())
    }

    pub(crate) fn today(&self) -> Result<Today> {
        let now = now();
        Ok(self.0.query_row(
            "SELECT date(?1 / 1000, 'unixepoch', 'localtime', '-4 hours') AS day",
            [now],
            |r| {
                let day: String = r.get("day")?;
                let year = day.get(..4).and_then(|year| year.parse().ok()).unwrap_or_default();
                Ok(Today { day, year, now })
            },
        )?)
    }

    /// Every signal there was, newest first.
    pub(crate) fn offers(&self) -> Result<Vec<Offer>> {
        let mut query = self.0.prepare("SELECT * FROM signals ORDER BY id DESC")?;
        let offers = query.query_map([], |r| {
            Ok(Offer {
                id: r.get("id")?,
                day: r.get("day")?,
                track: r.get("track_id")?,
                reason: r.get("reason")?,
                offered_at: r.get("offered_at")?,
                answered: r.get::<_, Option<String>>("answer")?.is_some(),
            })
        })?;
        Ok(offers.collect::<rusqlite::Result<_>>()?)
    }

    /// Returns its ID.
    pub(crate) fn offer(&self, today: &Today, track: i64, reason: &str) -> Result<i64> {
        Ok(self.0.query_row(
            "INSERT INTO signals (day, track_id, reason, offered_at) VALUES (?1, ?2, ?3, ?4)
             RETURNING id",
            params![today.day, track, reason, today.now],
            |r| r.get(0),
        )?)
    }

    /// Only the first answer counts.
    pub fn answer(&self, signal: i64, answer: Answer) -> Result<()> {
        self.0.execute(
            "UPDATE signals SET answer = ?2 WHERE id = ?1 AND answer IS NULL",
            params![signal, answer.name()],
        )?;
        Ok(())
    }

    /// Gives these tracks a verdict, all at once. Returns when.
    pub fn judge(&mut self, tracks: &[i64], verdict: Verdict) -> Result<i64> {
        let at = now();
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for track in tracks {
            tx.execute(
                "INSERT INTO verdicts (track_id, at, verdict) VALUES (?1, ?2, ?3)",
                params![track, at, verdict.name()],
            )?;
        }
        tx.commit()?;
        Ok(at)
    }

    /// The last plays, newest first.
    pub fn history(&self, limit: u32) -> Result<Vec<PastPlay>> {
        // A track has a name even if all its files are gone.
        let mut query = self.0.prepare(
            "SELECT strftime('%Y-%m-%d %H:%M', started_at / 1000 + utc_offset_min * 60, 'unixepoch')
                        AS at,
                    listened_ms, heard, ended_by, plays.track_id, files.*, min(missing_since IS NOT NULL)
             FROM plays JOIN files USING (track_id)
             GROUP BY plays.id ORDER BY plays.id DESC LIMIT ?1",
        )?;
        let plays = query.query_map([limit], |r| {
            let song = Song {
                id: 0,
                track: r.get("track_id")?,
                path: PathBuf::from(r.get::<_, String>("path")?),
                tags: tags(r)?,
                heard: 0,
                last_heard: None,
                resting_until: None,
                retired: false,
            };
            Ok(PastPlay {
                at: r.get("at")?,
                listened_ms: r.get("listened_ms")?,
                heard: r.get("heard")?,
                ended_by: r.get("ended_by")?,
                title: song.title(),
                artist: song.artist(),
            })
        })?;
        Ok(plays.collect::<rusqlite::Result<_>>()?)
    }

    pub fn totals(&self) -> Result<Totals> {
        let (files, tracks, duration_ms, charted) = self.0.query_row(
            "SELECT coalesce(sum(files), 0), count(*), coalesce(sum(duration_ms), 0),
                    count(*) FILTER (WHERE track_id IN (SELECT track_id FROM plays WHERE heard))
             FROM (SELECT track_id, count(*) AS files, max(duration_ms) AS duration_ms
                   FROM files WHERE missing_since IS NULL GROUP BY track_id)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        let (plays, listened_ms) = self.0.query_row(
            "SELECT count(*), coalesce(sum(listened_ms), 0) FROM plays",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(Totals { files, tracks, duration_ms, charted, plays, listened_ms })
    }

    /// Copies the database into `folder` once a week, and keeps the last few. Does nothing while
    /// there's no history to lose. Returns the new copy.
    pub fn back_up(&self, folder: &Path) -> Result<Option<PathBuf>> {
        let today: Option<String> = self
            .0
            .query_row("SELECT date('now') WHERE EXISTS (SELECT 1 FROM plays)", [], |r| r.get(0))
            .or_else(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                e => Err(e),
            })?;
        let Some(today) = today else { return Ok(None) };
        fs::create_dir_all(folder)?;
        let mut copies: Vec<PathBuf> = fs::read_dir(folder)?
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                name.starts_with("tycho-") && name.ends_with(".db")
            })
            .collect();
        // Their names have the date, so this is by age.
        copies.sort();
        if let Some(newest) = copies.last() {
            let age = SystemTime::now().duration_since(fs::metadata(newest)?.modified()?);
            if age.unwrap_or_default() < BACKUP_EVERY {
                return Ok(None);
            }
        }
        let copy = folder.join(format!("tycho-{today}.db"));
        // Under another name until it's complete.
        let partial = folder.join("partial.db");
        if partial.exists() {
            fs::remove_file(&partial)?;
        }
        self.0.execute("VACUUM INTO ?1", [text(&partial)?])?;
        fs::rename(&partial, &copy)?;
        copies.retain(|path| *path != copy);
        let keep = BACKUPS - 1;
        for old in &copies[..copies.len().saturating_sub(keep)] {
            fs::remove_file(old)?;
        }
        Ok(Some(copy))
    }
}

fn tags(r: &Row) -> rusqlite::Result<Tags> {
    Ok(Tags {
        title: r.get("title")?,
        artist: r.get("artist")?,
        album: r.get("album")?,
        album_artist: r.get("album_artist")?,
        genre: r.get("genre")?,
        year: r.get("year")?,
        disc: r.get("disc")?,
        number: r.get("number")?,
        duration_ms: r.get("duration_ms")?,
    })
}

fn text(path: &Path) -> Result<&str> {
    path.to_str().with_context(|| format!("{} isn't a valid name", path.display()))
}

/// Milliseconds since 1970.
pub fn now() -> i64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    since.as_millis() as i64
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn found(path: &str, print: u8, modified_at: i64) -> Found {
        let tags =
            Tags { title: Some(format!("Title {print}")), duration_ms: 1000, ..Tags::default() };
        Found { path: path.into(), size: 1, modified_at, fingerprint: vec![print], tags }
    }

    impl Db {
        /// For a test that needs a second connection.
        pub fn copy_to(&self, path: &Path) -> Self {
            self.0.execute("VACUUM INTO ?1", [text(path).unwrap()]).unwrap();
            Self::open(path).unwrap()
        }
    }

    /// Each with a track of its own, a second long.
    pub fn with_songs(paths: &[&str]) -> Db {
        let files = paths.iter().zip(1..).map(|(path, print)| found(path, print, 5));
        with_files(&files.collect::<Vec<_>>())
    }

    fn with_files(files: &[Found]) -> Db {
        let mut db = Db::in_memory().unwrap();
        db.save_scan(Path::new("music"), files, &[]).unwrap();
        db
    }

    #[test]
    fn copies_share_their_history() {
        let db =
            with_files(&[found("music/a", 1, 5), found("music/b", 1, 5), found("music/c", 2, 5)]);
        let songs = db.songs().unwrap();
        assert_eq!(songs[0].track, songs[1].track);
        let play = db.start_play(songs[0].track, From::Picked).unwrap();
        db.save_play(play, 900, true, Some(Ended::Finished)).unwrap();

        let heard: Vec<u32> = db.songs().unwrap().iter().map(|s| s.heard).collect();
        assert_eq!(heard, [1, 1, 0]);
        let totals = db.totals().unwrap();
        let expected = Totals {
            files: 3,
            tracks: 2,
            duration_ms: 2000,
            charted: 1,
            plays: 1,
            listened_ms: 900,
        };
        assert_eq!(totals, expected);
        // One play, though there are two files.
        assert_eq!(db.history(10).unwrap().len(), 1);
    }

    #[test]
    fn only_heard_plays_chart_a_track() {
        let db = with_files(&[found("music/a", 1, 5)]);
        let track = db.songs().unwrap()[0].track;
        let play = db.start_play(track, From::Shuffle).unwrap();
        db.save_play(play, 100, false, Some(Ended::Skipped)).unwrap();
        assert_eq!(db.songs().unwrap()[0].heard, 0);
        assert_eq!(db.totals().unwrap().charted, 0);
        assert_eq!(db.history(1).unwrap()[0].ended_by.as_deref(), Some("skipped"));
    }

    #[test]
    fn an_older_database_is_brought_up_to_date() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("old.db");
        let db = with_files(&[found("music/a", 1, 5)]).copy_to(&path);
        db.start_play(db.songs().unwrap()[0].track, From::Picked).unwrap();
        db.0.execute_batch(
            "DROP TABLE signals; DROP TABLE fixes; DROP TABLE skips; DROP TABLE verdicts;
             DROP TABLE left_out; PRAGMA user_version = 1;",
        )
        .unwrap();
        drop(db);

        let db = Db::open(&path).unwrap();
        assert!(db.offers().unwrap().is_empty());
        assert_eq!(db.totals().unwrap().plays, 1);
    }

    #[test]
    fn a_fix_shows_until_it_is_undone() {
        let mut db = with_songs(&["music/a", "music/b"]);
        let song = &db.songs().unwrap()[0];
        let change = Change {
            song: song.id,
            path: song.path.clone(),
            field: Field::Year,
            before: None,
            after: Some("1993".into()),
        };
        db.fix(std::slice::from_ref(&change), "folder", "A: the year").unwrap();
        assert_eq!(db.songs().unwrap()[0].tags.year, Some(1993));
        assert_eq!(db.songs().unwrap()[1].tags.year, None);
        // A later fix to the same tag takes its place.
        db.fix(&[Change { after: Some("1994".into()), ..change }], "typed", "A: the year").unwrap();
        assert_eq!(db.songs().unwrap()[0].tags.year, Some(1994));
        assert_eq!(db.fixes().unwrap().len(), 1);
        db.undo_fixes(None).unwrap();
        assert_eq!(db.songs().unwrap()[0].tags.year, None);
        assert!(db.fixes().unwrap().is_empty());
    }

    #[test]
    fn a_file_left_out_isnt_a_song_until_its_brought_back() {
        let mut db = with_files(&[found("music/a", 1, 5), found("music/b", 2, 5)]);
        let at = db.leave_out(&["music/b".into()], "Album in one file").unwrap();
        let songs = db.songs().unwrap();
        assert_eq!((songs.len(), songs[0].path.as_path()), (1, Path::new("music/a")));
        assert_eq!(db.left_out().unwrap()[0].decided_at, at);
        db.bring_back(Some(at)).unwrap();
        assert_eq!(db.songs().unwrap().len(), 2);
        assert!(db.left_out().unwrap().is_empty());
    }

    #[test]
    fn the_latest_verdict_counts() {
        let mut db =
            with_files(&[found("music/a", 1, 5), found("music/b", 1, 5), found("music/c", 2, 5)]);
        let songs = db.songs().unwrap();
        let (one, other) = (songs[0].track, songs[2].track);
        let rested = db.judge(&[one], Verdict::Rest).unwrap();
        db.judge(&[other], Verdict::Retire).unwrap();
        let songs = db.songs().unwrap();
        // Copies share it.
        let until: Vec<_> = songs.iter().map(|s| s.resting_until).collect();
        assert_eq!(until, [Some(rested + REST_MS), Some(rested + REST_MS), None]);
        let retired: Vec<_> = songs.iter().map(|s| s.retired).collect();
        assert_eq!(retired, [false, false, true]);
        assert!(songs[0].is_passed_over(rested + REST_MS - 1));
        assert!(!songs[0].is_passed_over(rested + REST_MS));

        db.judge(&[one, other], Verdict::Back).unwrap();
        let songs = db.songs().unwrap();
        assert!(songs.iter().all(|s| s.resting_until.is_none() && !s.retired));
    }

    #[test]
    fn history_outlives_the_file() {
        let mut db = with_files(&[found("music/a", 1, 5)]);
        let track = db.songs().unwrap()[0].track;
        db.start_play(track, From::Picked).unwrap();
        db.save_scan(Path::new("music"), &[], &["music/a".into()]).unwrap();

        assert!(db.songs().unwrap().is_empty());
        assert_eq!(db.history(10).unwrap()[0].title, "Title 1");
    }

    #[test]
    fn the_first_date_is_kept() {
        let mut db = with_files(&[found("music/a", 1, 500)]);
        db.save_scan(Path::new("music"), &[found("music/a", 1, 900)], &[]).unwrap();
        let first: i64 =
            db.0.query_row("SELECT first_modified_at FROM tracks", [], |r| r.get(0)).unwrap();
        assert_eq!(first, 500);
    }

    #[test]
    fn a_song_keeps_its_id() {
        let mut db = with_songs(&["music/a", "music/b"]);
        let ids = |db: &Db| db.songs().unwrap().iter().map(|s| s.id).collect::<Vec<_>>();
        let before = ids(&db);
        db.save_scan(Path::new("music"), &[found("music/a", 9, 900)], &[]).unwrap();
        assert_eq!(ids(&db), before);
    }

    #[test]
    fn a_folder_can_be_forgotten() {
        let mut db = with_songs(&["music/a", "music/deep/b"]);
        db.save_scan(Path::new("music/deep"), &[], &[]).unwrap();
        let track = db.songs().unwrap()[0].track;
        db.start_play(track, From::Picked).unwrap();

        db.forget_folder(Path::new("music")).unwrap();
        assert_eq!(db.folders().unwrap(), [Path::new("music/deep")]);
        // The other folder still has that one.
        let left: Vec<PathBuf> = db.songs().unwrap().into_iter().map(|s| s.path).collect();
        assert_eq!(left, [Path::new("music/deep/b")]);
        assert_eq!(db.history(10).unwrap().len(), 1);
    }

    #[test]
    fn backs_up_once_there_is_history() {
        let folder = tempfile::tempdir().unwrap();
        let db = with_files(&[found("music/a", 1, 5)]);
        assert_eq!(db.back_up(folder.path()).unwrap(), None);

        let track = db.songs().unwrap()[0].track;
        db.start_play(track, From::Picked).unwrap();
        let copy = db.back_up(folder.path()).unwrap().unwrap();
        assert_eq!(Db::open(&copy).unwrap().totals().unwrap().plays, 1);
        // Not again for a week.
        assert_eq!(db.back_up(folder.path()).unwrap(), None);
    }

    #[test]
    fn only_the_last_backups_stay() {
        let folder = tempfile::tempdir().unwrap();
        let db = with_files(&[found("music/a", 1, 5)]);
        db.start_play(db.songs().unwrap()[0].track, From::Picked).unwrap();
        let old = SystemTime::now() - 2 * BACKUP_EVERY;
        for day in 1..=6 {
            let file = fs::File::create(folder.path().join(format!("tycho-2020-01-0{day}.db")));
            file.unwrap().set_modified(old).unwrap();
        }
        fs::write(folder.path().join("mine.db"), "").unwrap();

        let copy = db.back_up(folder.path()).unwrap().unwrap();
        let mut left: Vec<_> =
            fs::read_dir(folder.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        left.sort();
        let newest = copy.file_name().unwrap();
        assert_eq!(
            left,
            [
                "mine.db".as_ref(),
                "tycho-2020-01-04.db".as_ref(),
                "tycho-2020-01-05.db".as_ref(),
                "tycho-2020-01-06.db".as_ref(),
                newest
            ]
        );
    }
}
