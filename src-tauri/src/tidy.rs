//! Tidying tags, as the window asks about it: the gaps, one at a time, and the fixes made.

use anyhow::{Context, Result};
use serde::Serialize;
use tauri::{AppHandle, State};
use tycho_core::tidy::{self, Change, Gap};

use crate::{Tycho, library};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TidyView {
    /// The most noticed first.
    gaps: Vec<Gap>,
    /// What was decided, the latest first.
    decisions: Vec<DecisionView>,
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
    let gaps = tidy::gaps(&tycho.library(), &db.skips()?);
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
    Ok(TidyView { gaps, decisions })
}

fn the(tycho: &Tycho, key: &str) -> Result<Gap> {
    let db = tycho.open_db()?;
    let gaps = tidy::gaps(&tycho.library(), &db.skips()?);
    gaps.into_iter().find(|gap| gap.key == key).context("That was tidied already.")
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

/// Undoes one decision, or all of them.
#[tauri::command(async)]
pub fn undo_fixes(app: AppHandle, tycho: State<'_, Tycho>, at: Option<i64>) -> Result<(), String> {
    let undo = || -> Result<()> {
        tycho.open_db()?.undo_fixes(at)?;
        library::reload(&app)
    };
    undo().map_err(|e| format!("{e:#}"))
}
