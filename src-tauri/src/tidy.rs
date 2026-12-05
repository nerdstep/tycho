//! Tidying tags, as the window asks about it: the gaps, one at a time, and the fixes made.

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::{Context, Result};
use serde::Serialize;
use tauri::{AppHandle, State};
use tycho_core::{
    Fix,
    lookup::{self, Known},
    tidy::{self, Change, Field, Gap},
};

use crate::{Tycho, library};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TidyView {
    /// The most noticed first.
    gaps: Vec<Gap>,
    /// What was decided, the latest first.
    decisions: Vec<DecisionView>,
    /// Whether things may be looked up online.
    lookups: bool,
}

/// Whether someone said yes to looking things up online, and what was found, by gap.
pub struct Lookups {
    allowed: AtomicBool,
    found: Mutex<HashMap<String, Option<Known>>>,
}

impl Lookups {
    pub fn new(allowed: bool) -> Self {
        Self { allowed: AtomicBool::new(allowed), found: Mutex::default() }
    }

    pub fn allowed(&self) -> bool {
        self.allowed.load(Ordering::Relaxed)
    }

    fn found(&self) -> std::sync::MutexGuard<'_, HashMap<String, Option<Known>>> {
        self.found.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The gaps, with what was looked up for them.
fn gaps(tycho: &Tycho) -> Result<Vec<Gap>> {
    let mut gaps = tidy::gaps(&tycho.library(), &tycho.open_db()?.skips()?);
    let found = tycho.lookups.found();
    for gap in &mut gaps {
        if let Some(known) = found.get(&gap.key) {
            tidy::looked_up(gap, known.as_ref());
        }
    }
    Ok(gaps)
}

/// One decision, which made fixes to one or more files.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DecisionView {
    /// When it was made, which also says which it is.
    at: i64,
    about: String,
    /// How many tags it fixes.
    fixes: usize,
    /// How many of those were written to the files.
    applied: usize,
}

fn view(tycho: &Tycho) -> Result<TidyView> {
    let db = tycho.open_db()?;
    let gaps = gaps(tycho)?;
    let mut decisions: Vec<DecisionView> = Vec::new();
    for fix in db.fixes()?.into_iter().rev() {
        match decisions.last_mut() {
            Some(last) if last.at == fix.decided_at => {
                last.fixes += 1;
                last.applied += usize::from(fix.applied_at.is_some());
            }
            _ => decisions.push(DecisionView {
                at: fix.decided_at,
                about: fix.about,
                fixes: 1,
                applied: usize::from(fix.applied_at.is_some()),
            }),
        }
    }
    Ok(TidyView { gaps, decisions, lookups: tycho.lookups.allowed() })
}

fn the(tycho: &Tycho, key: &str) -> Result<Gap> {
    let gaps = gaps(tycho)?;
    gaps.into_iter().find(|gap| gap.key == key).context("That was tidied already.")
}

/// Says yes or no to looking things up online, which is kept.
#[tauri::command(async)]
pub fn allow_lookups(tycho: State<'_, Tycho>, allowed: bool) {
    tycho.lookups.allowed.store(allowed, Ordering::Relaxed);
    tycho.save_settings();
}

/// Looks a gap's album up at MusicBrainz, if that's allowed, and says what was found.
#[tauri::command(async)]
pub fn look_up(tycho: State<'_, Tycho>, key: String) -> Result<TidyView, String> {
    let look = || -> Result<TidyView> {
        anyhow::ensure!(tycho.lookups.allowed(), "Looking things up online isn’t allowed.");
        let gap = the(&tycho, &key)?;
        if gap.can_look_up {
            let (artist, title) = {
                let library = tycho.library();
                let album = gap.album.and_then(|id| library.album(id)).context("No album")?;
                let artist = (!album.is_compilation()).then(|| album.artist.clone());
                (artist, album.title.clone())
            };
            let known = lookup::album(artist.as_deref(), &title)?;
            tycho.lookups.found().insert(key, known);
        }
        view(&tycho)
    };
    look().map_err(|e| format!("{e:#}"))
}

#[tauri::command(async)]
pub fn get_tidy(tycho: State<'_, Tycho>) -> Result<TidyView, String> {
    view(&tycho).map_err(|e| format!("{e:#}"))
}

/// Takes the suggestion, or someone's own value for a gap that's open to one.
#[tauri::command(async)]
pub fn accept_gap(
    app: AppHandle,
    tycho: State<'_, Tycho>,
    key: String,
    value: Option<String>,
) -> Result<(), String> {
    let accept = || -> Result<()> {
        let gap = the(&tycho, &key)?;
        let (changes, source) = match value.as_deref() {
            Some(value) if gap.open => (gap.changes_with(value), "typed"),
            _ => (gap.changes.clone(), gap.source),
        };
        let changes: Vec<Change> =
            changes.into_iter().filter(|change| change.before != change.after).collect();
        anyhow::ensure!(!changes.is_empty(), "Nothing would change.");
        let about = gap.about(&tycho.library());
        tycho.open_db()?.fix(&changes, source, &about)?;
        library::reload(&app)
    };
    accept().map_err(|e| format!("{e:#}"))
}

/// Leaves a gap as it is, until its tags change.
#[tauri::command(async)]
pub fn skip_gap(tycho: State<'_, Tycho>, key: String) -> Result<(), String> {
    tycho.open_db().and_then(|db| db.skip(&key)).map_err(|e| format!("{e:#}"))
}

/// One tag of one file, as it would be written.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Planned {
    path: PathBuf,
    field: Field,
    from: Option<String>,
    to: Option<String>,
}

/// What came of writing into files.
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Written {
    /// How many files were written.
    files: usize,
    failed: Vec<NotWritten>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NotWritten {
    path: PathBuf,
    why: String,
}

/// The fixes of one decision, or of all of them, and whether they're in their files.
fn fixes(tycho: &Tycho, at: Option<i64>, is_applied: bool) -> Result<Vec<Fix>> {
    let fixes = tycho.open_db()?.fixes()?;
    let picked = |fix: &Fix| at.is_none_or(|at| fix.decided_at == at);
    Ok(fixes
        .into_iter()
        .filter(|fix| picked(fix) && fix.applied_at.is_some() == is_applied)
        .collect())
}

/// What applying, or undoing what was applied, would write into the files.
#[tauri::command(async)]
pub fn plan_writing(
    tycho: State<'_, Tycho>,
    at: Option<i64>,
    undoing: bool,
) -> Result<Vec<Planned>, String> {
    let plan = || -> Result<Vec<Planned>> {
        let fixes = fixes(&tycho, at, undoing)?;
        Ok(fixes
            .into_iter()
            .map(|fix| {
                let (from, to) = match undoing {
                    true => (fix.value, fix.before),
                    false => (fix.before, fix.value),
                };
                Planned { path: fix.path, field: fix.field, from, to }
            })
            .collect())
    };
    plan().map_err(|e| format!("{e:#}"))
}

/// Writes each file's fixes into it, or with `undoing`, what it said before.
fn write(tycho: &Tycho, fixes: &[Fix], undoing: bool) -> (Vec<i64>, Written) {
    let playing = tycho.deck.state().queue.current().map(|item| item.path.clone());
    let mut by_file = BTreeMap::<&PathBuf, Vec<&Fix>>::new();
    for fix in fixes {
        by_file.entry(&fix.path).or_default().push(fix);
    }
    let mut done = Vec::new();
    let mut written = Written::default();
    for (path, fixes) in by_file {
        if playing.as_ref() == Some(path) {
            let why = "It’s playing. Try again once it isn’t.".to_owned();
            written.failed.push(NotWritten { path: path.clone(), why });
            continue;
        }
        let tags: Vec<(Field, Option<&str>)> = fixes
            .iter()
            .map(|fix| {
                (fix.field, if undoing { fix.before.as_deref() } else { fix.value.as_deref() })
            })
            .collect();
        match tidy::write(path, &tags) {
            Ok(()) => {
                written.files += 1;
                done.extend(fixes.iter().map(|fix| fix.id));
            }
            Err(e) => written.failed.push(NotWritten { path: path.clone(), why: format!("{e:#}") }),
        }
    }
    (done, written)
}

/// Writes the fixes of one decision, or of all of them, into their files.
#[tauri::command(async)]
pub fn apply_fixes(
    app: AppHandle,
    tycho: State<'_, Tycho>,
    at: Option<i64>,
) -> Result<Written, String> {
    let apply = || -> Result<Written> {
        let (done, written) = write(&tycho, &fixes(&tycho, at, false)?, false);
        tycho.open_db()?.applied(&done)?;
        // The files say something else now.
        library::refresh(&app, false);
        Ok(written)
    };
    apply().map_err(|e| format!("{e:#}"))
}

/// Undoes one decision, or all of them. What was applied is written back into the files first,
/// and stays if that fails.
#[tauri::command(async)]
pub fn undo_fixes(
    app: AppHandle,
    tycho: State<'_, Tycho>,
    at: Option<i64>,
) -> Result<Written, String> {
    let undo = || -> Result<Written> {
        let applied = fixes(&tycho, at, true)?;
        let (mut done, written) = write(&tycho, &applied, true);
        done.extend(fixes(&tycho, at, false)?.iter().map(|fix| fix.id));
        tycho.open_db()?.undo(&done)?;
        library::reload(&app)?;
        if written.files > 0 {
            library::refresh(&app, false);
        }
        Ok(written)
    };
    undo().map_err(|e| format!("{e:#}"))
}
