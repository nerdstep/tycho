//! Tycho on the command line, for trying out the core.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    env,
    io::{Write, stdout},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::mpsc::Receiver,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use crossterm::{
    cursor::MoveToColumn,
    event::{self, Event as Input, KeyCode, KeyEventKind, KeyModifiers},
    execute,
    terminal::{Clear, ClearType, disable_raw_mode, enable_raw_mode, size},
};
use tycho_core::{
    Db, Ended, From, Library, Recorder, Song,
    player::{Command, Event, Item, Player},
    scan,
};

const HELP: &str = "\
tycho-cli scan [folder]      Add a folder to the library, or look for changes in all of them
tycho-cli play <words>       Play what matches all the words, in album order
tycho-cli shuffle [words]    Play tracks at random, uncharted ones first
tycho-cli history            The last plays
tycho-cli stats              How much of the collection is charted
tycho-cli issues             Files whose tags could use some attention
tycho-cli gaps               What Tycho would ask to tidy, and what it suggests
tycho-cli covers             How large the albums' covers are, and where they're from
tycho-cli lookup <a> | <b>   What MusicBrainz knows of album <b> by artist <a>

--volume <0-100> sets how loud it starts. Keys while playing:
space  pause      n  next      left/right  10 seconds      up/down  volume      q  quit

The database is in %APPDATA%\\dev.nerdstep.tycho, or in TYCHO_DATA_DIR if that's set.";

const SEEK_MS: i64 = 10_000;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let mut args: Vec<String> = env::args().skip(1).collect();
    let mut volume = 100;
    if let Some(at) = args.iter().position(|arg| arg == "--volume") {
        let value = args.get(at + 1).context("--volume needs a number")?;
        volume = value.parse().ok().filter(|v| *v <= 100).context("--volume goes from 0 to 100")?;
        args.drain(at..at + 2);
    }
    let Some((command, rest)) = args.split_first() else {
        println!("{HELP}");
        return Ok(());
    };
    let words = rest.join(" ");
    let folder = data_folder()?;
    match command.as_str() {
        "scan" => scan_folders(&mut open(&folder)?, rest.first().map(Path::new)),
        "play" => {
            ensure!(!words.is_empty(), "What should be played? Try: tycho-cli play pink floyd");
            let db = open(&folder)?;
            let songs = find(&db, &words)?;
            play(&db, &songs, From::Picked, volume)
        }
        "shuffle" => {
            let db = open(&folder)?;
            let library = Library::new(find(&db, &words)?);
            let songs = library.shuffled(usize::MAX, &HashSet::new(), tycho_core::now());
            play(&db, &songs.into_iter().cloned().collect::<Vec<_>>(), From::Shuffle, volume)
        }
        "history" => history(&open(&folder)?),
        "stats" => stats(&open(&folder)?),
        "issues" => issues(&open(&folder)?),
        "gaps" => gaps(&open(&folder)?),
        "covers" => covers(&open(&folder)?),
        "lookup" => {
            let (artist, album) = words.split_once('|').context("Say \"artist | album\".")?;
            let artist = Some(artist.trim()).filter(|artist| !artist.is_empty());
            match tycho_core::lookup::album(artist, album.trim())? {
                Some(known) => println!("{known:?}"),
                None => println!("MusicBrainz doesn't know it."),
            }
            Ok(())
        }
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(())
        }
        other => bail!("There's no command called {other}.\n\n{HELP}"),
    }
}

fn data_folder() -> Result<PathBuf> {
    if let Some(folder) = env::var_os("TYCHO_DATA_DIR") {
        return Ok(folder.into());
    }
    let roaming = env::var_os("APPDATA").context("APPDATA isn't set")?;
    Ok(Path::new(&roaming).join("dev.nerdstep.tycho"))
}

fn open(folder: &Path) -> Result<Db> {
    let db = Db::open(&folder.join("tycho.db"))?;
    // Listening is still possible without.
    if let Err(e) = db.back_up(&folder.join("backups")) {
        eprintln!("Backing up the history failed: {e:#}");
    }
    Ok(db)
}

fn scan_folders(db: &mut Db, folder: Option<&Path>) -> Result<()> {
    let folders = match folder {
        // The same folder must always have the same name.
        Some(folder) => vec![std::path::absolute(folder)?.components().collect()],
        None => db.folders()?,
    };
    ensure!(!folders.is_empty(), "Which folder? Try: tycho-cli scan C:\\Users\\you\\Music");
    for folder in folders {
        println!("{}", folder.display());
        let result = scan(db, &folder, |done, all| {
            if done % 50 == 0 || done == all {
                print!("\r  {done} of {all}");
                let _ = stdout().flush();
            }
        })?;
        println!(
            "\r  {} read, {} unchanged, {} gone",
            result.read, result.unchanged, result.missing
        );
        for (path, e) in &result.failed {
            println!("  {}: {e}", path.display());
        }
        if result.incomplete {
            println!("  Not everything could be read, so nothing was marked as gone.");
        }
    }
    stats(db)
}

fn find(db: &Db, words: &str) -> Result<Vec<Song>> {
    let mut songs = db.songs()?;
    ensure!(!songs.is_empty(), "The library is empty. Scan a folder first.");
    songs.retain(|song| song.matches(words));
    ensure!(!songs.is_empty(), "Nothing matches \"{words}\".");
    Ok(songs)
}

fn play(db: &Db, songs: &[Song], from: From, volume: u32) -> Result<()> {
    let items: Vec<Item> = songs.iter().map(|song| Item::new(song, from)).collect();
    let songs = items.iter().map(|item| item.id).zip(songs).collect();
    println!("{} tracks. Space pauses, n is next, q quits.\n", items.len());
    let (player, events) = Player::start(volume as f32 / 100.0)?;
    player.send(Command::Play(items));
    // Without a terminal there are no keys, but it can still play.
    let keys = enable_raw_mode().is_ok();
    let result = follow(db, &songs, &player, &events, volume, keys);
    if keys {
        let _ = disable_raw_mode();
    }
    result
}

/// Shows what's playing and passes on the keys, until it ends.
fn follow(
    db: &Db,
    songs: &HashMap<u64, &Song>,
    player: &Player,
    events: &Receiver<Event>,
    mut volume: u32,
    keys: bool,
) -> Result<()> {
    let mut recorder = Recorder::default();
    loop {
        while let Ok(event) = events.try_recv() {
            recorder.record(db, &event)?;
            match event {
                Event::Started(item) => {
                    let song = songs[&item.id];
                    let album = song.tags.album.as_deref().unwrap_or("no album");
                    let year = song.tags.year.map(|y| format!(", {y}")).unwrap_or_default();
                    let state = match song.heard {
                        0 => "uncharted".to_owned(),
                        1 => "heard once".to_owned(),
                        times => format!("heard {times} times"),
                    };
                    line(&format!("{} - {}", song.artist(), song.title()))?;
                    line(&format!("  {album}{year} ({state})"))?;
                }
                Event::Progress { id, position_ms, paused, .. } => {
                    let duration = clock(songs[&id].tags.duration_ms);
                    let paused = if paused { "  paused" } else { "" };
                    status(&format!("  {} / {duration}{paused}", clock(position_ms)))?;
                }
                Event::Ended { listened_ms, how, error, .. } => {
                    let how = match how {
                        Ended::Finished => "finished".to_owned(),
                        Ended::Skipped => "skipped".to_owned(),
                        Ended::Stopped => "stopped".to_owned(),
                        Ended::Failed => format!("failed: {}", error.unwrap_or_default()),
                    };
                    line(&format!("  {how}, listened for {}", clock(listened_ms)))?;
                }
                Event::NoDevice(e) => line(&format!("  waiting for a sound device: {e}"))?,
                Event::Done { gaps } => {
                    if gaps > 0 {
                        line(&format!("The sound broke off {gaps} times."))?;
                    }
                    return Ok(());
                }
            }
        }
        let wait = Duration::from_millis(100);
        if !keys {
            std::thread::sleep(wait);
            continue;
        }
        if !event::poll(wait)? {
            continue;
        }
        let Input::Key(key) = event::read()? else { continue };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        let set_volume = |volume: u32| Command::Volume(volume as f32 / 100.0);
        player.send(match key.code {
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => Command::Stop,
            KeyCode::Char('q') | KeyCode::Esc => Command::Stop,
            KeyCode::Char(' ') => Command::PlayPause,
            KeyCode::Char('n') => Command::Next,
            KeyCode::Left => Command::SeekBy(-SEEK_MS),
            KeyCode::Right => Command::SeekBy(SEEK_MS),
            KeyCode::Up => {
                volume = (volume + 5).min(100);
                set_volume(volume)
            }
            KeyCode::Down => {
                volume = volume.saturating_sub(5);
                set_volume(volume)
            }
            _ => continue,
        });
    }
}

/// Replaces the line at the bottom, which shows the time.
fn status(text: &str) -> Result<()> {
    let width = size().map_or(80, |(width, _)| usize::from(width).max(2));
    let text: String = text.chars().take(width - 1).collect();
    execute!(stdout(), MoveToColumn(0), Clear(ClearType::CurrentLine))?;
    print!("{text}");
    Ok(stdout().flush()?)
}

/// A line that stays, above the time.
fn line(text: &str) -> Result<()> {
    status(text)?;
    print!("\r\n");
    Ok(stdout().flush()?)
}

fn clock(ms: u64) -> String {
    let (minutes, seconds) = (ms / 60_000, ms / 1000 % 60);
    match minutes / 60 {
        0 => format!("{minutes}:{seconds:02}"),
        hours => format!("{hours}:{:02}:{seconds:02}", minutes % 60),
    }
}

fn history(db: &Db) -> Result<()> {
    let plays = db.history(20)?;
    if plays.is_empty() {
        println!("Nothing was played yet.");
    }
    for play in plays {
        let star = if play.heard { "*" } else { " " };
        let ended = play.ended_by.as_deref().unwrap_or("playing, or cut off");
        let listened = clock(play.listened_ms);
        println!("{}  {star} {} - {}  ({listened}, {ended})", play.at, play.artist, play.title);
    }
    Ok(())
}

fn stats(db: &Db) -> Result<()> {
    let totals = db.totals()?;
    let copies = totals.files - totals.tracks;
    let hours = |ms: u64| ms as f64 / 3_600_000.0;
    println!(
        "{} tracks, {:.0} hours, {copies} extra copies",
        totals.tracks,
        hours(totals.duration_ms)
    );
    let share = 100.0 * f64::from(totals.charted) / f64::from(totals.tracks.max(1));
    println!("{} charted ({share:.1}%)", totals.charted);
    println!("{} plays, {:.1} hours listened", totals.plays, hours(totals.listened_ms));
    Ok(())
}

/// How many albums have a cover of each size, by its shorter side, and where they're from.
fn covers(db: &Db) -> Result<()> {
    let library = Library::new(db.songs()?);
    let bands = [300, 500, 700, 1000, u32::MAX];
    let mut by_band = vec![(0, 0); bands.len()];
    let mut none = 0;
    let albums = library.albums().iter().filter(|album| !album.loose);
    for album in albums {
        let songs: Vec<&Song> = library.songs_of(album).collect();
        let files: Vec<&Path> = songs.iter().map(|song| song.path.as_path()).collect();
        match tycho_core::measure(&files) {
            Some(cover) => {
                let side = cover.width.min(cover.height);
                let band = bands.iter().position(|top| side < *top).unwrap_or(bands.len() - 1);
                let (in_files, pictures) = &mut by_band[band];
                *(if cover.is_picture { pictures } else { in_files }) += 1;
            }
            None => none += 1,
        }
    }
    println!("{none} albums without a cover");
    let mut from = 0;
    for (top, (in_files, pictures)) in bands.iter().zip(by_band) {
        let range = match *top {
            u32::MAX => format!("{from} px or more"),
            top => format!("{from}-{} px", top - 1),
        };
        println!("{range:>14}: {in_files} in their files, {pictures} as pictures next to them");
        from = *top;
    }
    Ok(())
}

fn gaps(db: &Db) -> Result<()> {
    let library = Library::new(db.songs()?);
    let gaps = tycho_core::tidy::gaps(&library, &db.skips()?, &Default::default());
    let mut kinds = BTreeMap::<String, usize>::new();
    for gap in &gaps {
        *kinds.entry(format!("{:?}", gap.kind)).or_default() += 1;
    }
    println!(
        "{} gaps: {kinds:?}
",
        gaps.len()
    );
    for gap in &gaps {
        let album = gap.album.and_then(|id| library.album(id));
        let about = album.map_or(String::new(), |a| format!("  [{} - {}]", a.artist, a.title));
        println!("{}{about}", gap.question);
        for line in &gap.evidence {
            println!("    {line}");
        }
        if !gap.leaves_out.is_empty() {
            println!("    -> leaves out {} files", gap.leaves_out.len());
            continue;
        }
        let suggestion = gap.suggestion.as_deref().unwrap_or("(each song its own)");
        println!("    -> {suggestion}, changing {} tags", gap.changes.len());
        for change in gap.changes.iter().take(3) {
            let before = change.before.as_deref().unwrap_or("-");
            let after = change.after.as_deref().unwrap_or("-");
            println!("       {:?}: {before} => {after}", change.field);
        }
    }
    Ok(())
}

fn issues(db: &Db) -> Result<()> {
    let songs = db.songs()?;
    type Check = fn(&Song) -> bool;
    let checks: [(&str, Check); 5] = [
        ("No title", |s| s.tags.title.is_none()),
        ("No artist", |s| s.tags.artist.is_none()),
        ("No album", |s| s.tags.album.is_none()),
        ("No year", |s| s.tags.year.is_none()),
        ("No duration, so maybe damaged", |s| s.tags.duration_ms == 0),
    ];
    for (name, check) in checks {
        let mut folders = BTreeMap::<&Path, u32>::new();
        for song in songs.iter().filter(|song| check(song)) {
            *folders.entry(song.path.parent().unwrap_or(&song.path)).or_default() += 1;
        }
        println!("{name}: {} files", folders.values().sum::<u32>());
        for (folder, files) in folders {
            println!("  {files:4}  {}", folder.display());
        }
    }

    let mut copies = HashMap::<i64, Vec<&Path>>::new();
    for song in &songs {
        copies.entry(song.track).or_default().push(&song.path);
    }
    let mut copies: Vec<_> = copies.into_values().filter(|paths| paths.len() > 1).collect();
    copies.sort();
    println!("The same audio more than once: {} tracks", copies.len());
    for paths in copies {
        for (i, path) in paths.iter().enumerate() {
            println!("  {} {}", if i == 0 { "-" } else { " " }, path.display());
        }
    }
    Ok(())
}
