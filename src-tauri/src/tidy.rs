//! Tidying tags, as the window asks about it: the gaps, one at a time, and the fixes made.

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::{Context, Result};
use serde::Serialize;
use tauri::{AppHandle, State};
use tycho_core::{
    Db, Fix,
    cover_art::Offered,
    discogs,
    lookup::{self, Answer, Known, Site},
    tidy::{self, Change, Field, Gap, Kind, Looked},
    track_list::Ours,
};

use crate::{Tycho, desktop, library};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TidyView {
    /// The most noticed first.
    gaps: Vec<Gap>,
    /// What was decided, the latest first.
    decisions: Vec<DecisionView>,
    /// Whether things may be looked up online.
    lookups: bool,
    /// Whether Discogs has a token, so it's asked too.
    discogs: bool,
}

/// Whether someone said yes to looking things up online, Discogs's token if they gave one, and
/// what was found, by album.
pub struct Lookups {
    allowed: AtomicBool,
    discogs: Mutex<Option<String>>,
    found: Mutex<HashMap<String, Vec<Answer>>>,
    /// The covers the sites have for an album, by its key, once someone asked for them.
    offers: Mutex<HashMap<String, Vec<Offered>>>,
}

impl Lookups {
    pub fn new(allowed: bool, discogs: Option<String>) -> Self {
        Self {
            allowed: AtomicBool::new(allowed),
            discogs: Mutex::new(discogs),
            found: Mutex::default(),
            offers: Mutex::default(),
        }
    }

    pub fn allowed(&self) -> bool {
        self.allowed.load(Ordering::Relaxed)
    }

    pub fn discogs(&self) -> Option<String> {
        self.discogs.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub(crate) fn found(&self) -> std::sync::MutexGuard<'_, HashMap<String, Vec<Answer>>> {
        self.found.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn offers(&self) -> std::sync::MutexGuard<'_, HashMap<String, Vec<Offered>>> {
        self.offers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The sites that can be asked, in the order they are.
    pub(crate) fn sites(&self) -> Vec<Site> {
        let mut sites = vec![Site::MusicBrainz];
        sites.extend(self.discogs().map(|_| Site::Discogs));
        sites
    }
}

/// The gaps, with what was looked up for them.
fn gaps(tycho: &Tycho) -> Result<Vec<Gap>> {
    let skips = tycho.open_db()?.skips()?;
    let looked = Looked {
        answers: tycho.lookups.found().clone(),
        sites: tycho.lookups.sites(),
        coverless: coverless(tycho),
    };
    Ok(tidy::gaps(&tycho.library(), &skips, &looked))
}

/// The albums without a cover, or a picked one, by their keys. Each album's small cover is made
/// once and kept, so after the first time this only reads what was kept.
fn coverless(tycho: &Tycho) -> std::collections::HashSet<String> {
    let albums: Vec<(String, Vec<PathBuf>)> = {
        let library = tycho.library();
        let albums = library.albums().iter().filter(|album| !album.loose);
        albums
            .map(|album| {
                let files = library.songs_of(album).map(|song| song.path.clone()).collect();
                (tidy::album_key(album), files)
            })
            .collect()
    };
    albums
        .into_iter()
        .filter(|(_, files)| {
            let files: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
            matches!(tycho.covers.small(&files), Ok(None))
        })
        .map(|(key, _)| key)
        .collect()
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
    /// What it set every tag to, when that's one value.
    value: Option<String>,
    /// Whether it's a cover, which its fixes are the files of.
    cover: bool,
    /// How many files it left out of the library, which no fix is needed for.
    left_out: usize,
    #[serde(skip)]
    varied: bool,
}

fn view(tycho: &Tycho) -> Result<TidyView> {
    let db = tycho.open_db()?;
    let gaps = gaps(tycho)?;
    let mut decisions: Vec<DecisionView> = Vec::new();
    for mut fix in db.fixes()?.into_iter().rev() {
        let cover = fix.field == Field::Cover;
        // Where a cover is kept says nothing to anyone.
        if cover {
            fix.value = None;
        }
        match decisions.last_mut() {
            Some(last) if last.at == fix.decided_at => {
                last.fixes += 1;
                last.applied += usize::from(fix.applied_at.is_some());
                last.varied |= last.value != fix.value;
            }
            _ => decisions.push(DecisionView {
                at: fix.decided_at,
                about: fix.about,
                fixes: 1,
                applied: usize::from(fix.applied_at.is_some()),
                value: fix.value,
                cover,
                left_out: 0,
                varied: false,
            }),
        }
    }
    for decision in decisions.iter_mut().filter(|decision| decision.varied) {
        decision.value = None;
    }
    for left in db.left_out()? {
        match decisions.iter_mut().find(|decision| decision.at == left.decided_at) {
            Some(decision) => decision.left_out += 1,
            None => decisions.push(DecisionView {
                at: left.decided_at,
                about: left.about,
                fixes: 0,
                applied: 0,
                value: None,
                cover: false,
                left_out: 1,
                varied: false,
            }),
        }
    }
    // The latest first.
    decisions.sort_by_key(|decision| std::cmp::Reverse(decision.at));
    Ok(TidyView {
        gaps,
        decisions,
        lookups: tycho.lookups.allowed(),
        discogs: tycho.lookups.discogs().is_some(),
    })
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

/// Gives Discogs's token, after seeing that Discogs takes it, or forgets it. It's kept.
#[tauri::command(async)]
pub fn set_discogs(tycho: State<'_, Tycho>, token: Option<String>) -> Result<(), String> {
    let set = || -> Result<()> {
        let token = token.map(|token| token.trim().to_owned()).filter(|token| !token.is_empty());
        if let Some(token) = &token {
            discogs::check(token)?;
        }
        *tycho.lookups.discogs.lock().unwrap_or_else(PoisonError::into_inner) = token;
        tycho.save_settings();
        Ok(())
    };
    set().map_err(|e| format!("{e:#}"))
}

/// The album a gap is about, as it's looked up.
pub(crate) struct Asked {
    /// What its answers are kept by.
    pub(crate) key: String,
    /// Unless it's a compilation.
    artist: Option<String>,
    title: String,
    /// Each song's title as it's compared with a track list, and its length.
    songs: Vec<(Option<String>, u64)>,
}

impl Asked {
    fn titles(&self) -> Vec<&str> {
        self.songs.iter().filter_map(|(title, _)| title.as_deref()).collect()
    }

    fn ours(&self) -> Vec<Ours<'_>> {
        self.songs
            .iter()
            .map(|(title, ms)| Ours { title: title.as_deref(), duration_ms: *ms })
            .collect()
    }
}

fn album_of(tycho: &Tycho, gap: &Gap) -> Result<Asked> {
    asked(tycho, gap.album.context("No album")?)
}

/// An album, as it's looked up.
pub(crate) fn asked(tycho: &Tycho, album: i64) -> Result<Asked> {
    let library = tycho.library();
    let album = library.album(album).context("No album")?;
    let songs: Vec<&tycho_core::Song> = library.songs_of(album).collect();
    let titles = tidy::compared(&songs);
    Ok(Asked {
        key: tidy::album_key(album),
        artist: (!album.is_compilation()).then(|| album.artist.clone()),
        title: album.title.clone(),
        songs: titles.into_iter().zip(songs.iter().map(|song| song.tags.duration_ms)).collect(),
    })
}

/// Looks a gap's album up, if that's allowed, at each site that wasn't asked yet, until the gap is
/// filled. MusicBrainz is asked for the album's track list too. What each says is kept until
/// Tycho closes.
#[tauri::command(async)]
pub fn look_up(tycho: State<'_, Tycho>, key: String) -> Result<TidyView, String> {
    let look = || -> Result<TidyView> {
        anyhow::ensure!(tycho.lookups.allowed(), "Looking things up online isn’t allowed.");
        let gap = the(&tycho, &key)?;
        if gap.can_look_up && gap.kind == Kind::Spellings {
            // How the artist spells their name, at each site in turn until one knows them.
            let name = gap.suggestion.clone().context("No artist")?;
            let key = tidy::artist_key(&name);
            for site in tycho.lookups.sites() {
                let asked = tycho
                    .lookups
                    .found()
                    .get(&key)
                    .is_some_and(|answers| answers.iter().any(|answer| answer.site == site));
                if asked {
                    continue;
                }
                let known = match site {
                    Site::MusicBrainz => lookup::artist(&name)?,
                    Site::Discogs => {
                        let token = tycho.lookups.discogs().context("Discogs has no token.")?;
                        discogs::artist(&token, &name)?
                    }
                };
                let is_known = known.is_some();
                tycho.lookups.found().entry(key.clone()).or_default().push(Answer { site, known });
                if is_known {
                    break;
                }
            }
        } else if gap.can_look_up || gap.can_check.is_some() {
            let album = album_of(&tycho, &gap)?;
            for site in tidy::asking_order(gap.kind, &tycho.lookups.sites()) {
                let asked = tycho
                    .lookups
                    .found()
                    .get(&album.key)
                    .is_some_and(|answers| answers.iter().any(|answer| answer.site == site));
                if asked {
                    continue;
                }
                album_at(&tycho, &album, site)?;
                // Filled, or gone, as there was nothing to fill after all.
                match the(&tycho, &key) {
                    Ok(gap) if gap.can_look_up => {}
                    _ => break,
                }
            }
        }
        view(&tycho)
    };
    look().map_err(|e| format!("{e:#}"))
}

/// What a site says about an album, asked once until Tycho closes. MusicBrainz is asked for its
/// track list too.
pub(crate) fn album_at(tycho: &Tycho, album: &Asked, site: Site) -> Result<Option<Known>> {
    let found = tycho.lookups.found().get(&album.key).and_then(|answers| {
        answers.iter().find(|answer| answer.site == site).map(|answer| answer.known.clone())
    });
    if let Some(known) = found {
        return Ok(known);
    }
    let artist = album.artist.as_deref();
    let known = match site {
        Site::MusicBrainz => match lookup::album(artist, &album.title)? {
            Some(mut known) => {
                lookup::releases_of(&mut known, &album.ours())?;
                Some(known)
            }
            None => None,
        },
        Site::Discogs => {
            let token = tycho.lookups.discogs().context("Discogs has no token.")?;
            discogs::album(&token, artist, &album.title, &album.titles())?
        }
    };
    let answer = Answer { site, known: known.clone() };
    tycho.lookups.found().entry(album.key.clone()).or_default().push(answer);
    Ok(known)
}

/// The covers someone picked, by the files they're for, as the fixes say until they're undone.
pub fn chosen_covers(db: &Db) -> Result<HashMap<PathBuf, PathBuf>> {
    let fixes = db.fixes()?.into_iter().filter(|fix| fix.field == Field::Cover);
    Ok(fixes.filter_map(|fix| Some((fix.path, PathBuf::from(fix.value?)))).collect())
}

/// Where picked covers, and the covers they replaced, are kept. Never deleted from, so a cover
/// can always be put back.
pub(crate) fn pictures(tycho: &Tycho, kind: &str) -> PathBuf {
    tycho.folder.join("pictures").join(kind)
}

/// Whether a fix's file is a picture of its own, such as `cover.jpg`, rather than a music file.
fn is_picture(path: &Path) -> bool {
    let extension = path.extension().and_then(|e| e.to_str()).map(str::to_lowercase);
    extension.is_some_and(|extension| ["jpg", "jpeg", "png"].contains(&extension.as_str()))
}

/// About how much larger a cover fix makes its file. A picture of its own is as large as it is.
/// In a music file, Ogg and Opus keep pictures as text, which is a third larger.
fn grows(fix: &Fix, undoing: bool) -> i64 {
    let size = |path: &Path| fs::metadata(path).map_or(0, |metadata| metadata.len() as i64);
    let kept =
        |picture: &Option<String>| picture.as_deref().map_or(0, |path| size(Path::new(path)));
    let (now, after) = if is_picture(&fix.path) {
        let now = size(&fix.path);
        (now, if undoing { kept(&fix.before) } else { kept(&fix.value) })
    } else if undoing {
        (kept(&fix.value), kept(&fix.before))
    } else {
        let now = tidy::front_cover(&fix.path).ok().flatten().map_or(0, |cover| cover.len() as i64);
        (now, kept(&fix.value))
    };
    let extension = fix.path.extension().and_then(|e| e.to_str()).map(str::to_lowercase);
    let as_text = extension.is_some_and(|e| ["ogg", "oga", "opus", "spx"].contains(&e.as_str()));
    let stored = |bytes: i64| if as_text { bytes * 4 / 3 } else { bytes };
    if is_picture(&fix.path) { after - now } else { stored(after) - stored(now) }
}

/// What a cover is, for the list of what will be written: "1200 × 1200".
fn described(picture: Option<&str>) -> Option<String> {
    let (width, height) = tycho_core::measure_file(Path::new(picture?))?;
    Some(format!("{width} \u{d7} {height}"))
}

/// Where someone can search for an album themselves.
#[derive(serde::Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub enum SearchOn {
    Discogs,
    Web,
}

/// Opens a search for a gap's album in the browser, where someone can find out for themselves.
/// Tycho sends nothing.
#[tauri::command(async)]
pub fn search_for(tycho: State<'_, Tycho>, key: String, on: SearchOn) -> Result<(), String> {
    let search = || -> Result<()> {
        let gap = the(&tycho, &key)?;
        let Asked { artist, title, .. } = album_of(&tycho, &gap)?;
        let words = artist.map_or(title.clone(), |artist| format!("{artist} {title}"));
        let at = match on {
            SearchOn::Discogs => "https://www.discogs.com/search/?type=all&q=",
            SearchOn::Web => "https://www.google.com/search?q=",
        };
        desktop::open_web(&format!("{at}{}", desktop::url_encoded(&words)))
    };
    search().map_err(|e| format!("{e:#}"))
}

/// Opens the page of an album a site found for a gap, to see whether it's the same.
#[tauri::command(async)]
pub fn show_found(tycho: State<'_, Tycho>, key: String, site: Site) -> Result<(), String> {
    let show = || -> Result<()> {
        let gap = the(&tycho, &key)?;
        let known = gap.found.iter().find(|answer| answer.site == site);
        let known =
            known.and_then(|answer| answer.known.as_ref()).context("Nothing was found there.")?;
        let page = site.page(&known.id).context("That page can't be opened.")?;
        desktop::open_web(&page)
    };
    show().map_err(|e| format!("{e:#}"))
}

/// Opens the page at Discogs where someone makes a token for Tycho.
#[tauri::command(async)]
pub fn open_discogs_tokens() -> Result<(), String> {
    desktop::open_web("https://www.discogs.com/settings/developers").map_err(|e| format!("{e:#}"))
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
        if !gap.leaves_out.is_empty() {
            let about = gap.about(&tycho.library(), None);
            tycho.open_db()?.leave_out(&gap.leaves_out, &about)?;
            return library::reload(&app);
        }
        let taken = value.as_deref().filter(|_| gap.open);
        let (changes, source) = match taken {
            // One of the alternatives came from the same evidence, and anything else was typed.
            Some(value) if gap.alternatives.iter().any(|other| other == value) => {
                (gap.changes_with(value), gap.source)
            }
            Some(value) => (gap.changes_with(value), "typed"),
            None => (gap.changes.clone(), gap.source),
        };
        let changes: Vec<Change> =
            changes.into_iter().filter(|change| change.before != change.after).collect();
        anyhow::ensure!(
            !changes.is_empty(),
            "The tags say that already, so there’s nothing to change."
        );
        let about = gap.about(&tycho.library(), taken);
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
    /// About how many bytes larger the file gets, or smaller if it's less than nothing, for a
    /// change that takes room, as a cover does.
    grows: Option<i64>,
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
                let grows = (fix.field == Field::Cover).then(|| grows(&fix, undoing));
                let (from, to) = match (undoing, fix.field) {
                    // A cover by its size, as it's in the file now, and as it will be.
                    (false, Field::Cover) => {
                        let now = tycho_core::measure_file(&fix.path)
                            .map(|(width, height)| format!("{width} \u{d7} {height}"));
                        (now, described(fix.value.as_deref()))
                    }
                    (true, Field::Cover) => {
                        (described(fix.value.as_deref()), described(fix.before.as_deref()))
                    }
                    (true, _) => (fix.value, fix.before),
                    (false, _) => (fix.before, fix.value),
                };
                Planned { path: fix.path, field: fix.field, from, to, grows }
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
        let failed = |why: String| NotWritten { path: path.clone(), why };
        if is_picture(path) {
            match place(tycho, path, &fixes, undoing) {
                Ok(()) => {
                    written.files += 1;
                    done.extend(fixes.iter().map(|fix| fix.id));
                }
                Err(e) => written.failed.push(failed(format!("{e:#}"))),
            }
            continue;
        }
        if playing.as_ref() == Some(path) {
            written.failed.push(failed("It’s playing. Try again once it isn’t.".to_owned()));
            continue;
        }
        if !undoing && let Err(e) = keep_covers(tycho, path, &fixes) {
            written.failed.push(failed(format!("{e:#}")));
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

/// Keeps the front cover a music file has, before a fix replaces it, so undoing can put it back.
/// A fix to a file without one says so with nothing.
fn keep_covers(tycho: &Tycho, path: &Path, fixes: &[&Fix]) -> Result<()> {
    let Some(fix) = fixes.iter().find(|fix| fix.field == Field::Cover) else { return Ok(()) };
    let kept = match tidy::front_cover(path).context("reading its cover failed")? {
        Some(cover) => Some(tycho_core::keep(&pictures(tycho, "before"), &cover)?),
        None => None,
    };
    let kept = kept.map(|kept| kept.to_string_lossy().into_owned());
    tycho.open_db()?.set_before(fix.id, kept.as_deref())
}

/// Puts a picked cover next to the songs, such as `cover.jpg`, keeping one that was there, or
/// with `undoing`, puts back what was there, or takes it away.
fn place(tycho: &Tycho, path: &Path, fixes: &[&Fix], undoing: bool) -> Result<()> {
    let fix = fixes.first().context("nothing to write")?;
    if undoing {
        match &fix.before {
            Some(kept) => fs::copy(kept, path).map(drop).context("putting it back failed")?,
            None => match fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(e).context("taking it away failed");
                }
                _ => {}
            },
        }
        return Ok(());
    }
    let picked = fix.value.as_deref().context("no cover was picked")?;
    let kept = match fs::read(path) {
        Ok(there) => Some(tycho_core::keep(&pictures(tycho, "before"), &there)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).context("reading the picture there failed"),
    };
    let kept = kept.map(|kept| kept.to_string_lossy().into_owned());
    tycho.open_db()?.set_before(fix.id, kept.as_deref())?;
    fs::copy(picked, path).context("writing the cover failed")?;
    Ok(())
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
        let mut db = tycho.open_db()?;
        db.undo(&done)?;
        db.bring_back(at)?;
        library::reload(&app)?;
        if written.files > 0 {
            library::refresh(&app, false);
        }
        Ok(written)
    };
    undo().map_err(|e| format!("{e:#}"))
}
