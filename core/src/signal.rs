//! The daily signal: one forgotten album a day, and why it's worth another listen.

use std::{
    collections::{HashMap, HashSet},
    hash::{BuildHasher, RandomState},
};

use anyhow::Result;

use crate::{
    db::{Db, Song},
    library::{Album, Library},
};

const MINUTE_MS: u64 = 60 * 1000;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// An album that was heard since isn't forgotten. The window calls albums fading after the same
/// time (`ui/src/lib/stars.ts`).
const FORGOTTEN_AFTER_DAYS: i64 = 30;
/// Less isn't much of an album, and more is a folder full of singles.
const SONGS: std::ops::RangeInclusive<usize> = 4..=60;
const DURATION_MS: std::ops::RangeInclusive<u64> = 15 * MINUTE_MS..=180 * MINUTE_MS;
/// How long an album isn't offered again, and for how many signals the same goes for an artist.
const ALBUM_RESTS_DAYS: i64 = 90;
const ARTIST_RESTS: usize = 7;

/// What became of a signal. None of them is a verdict about the album.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Something on it was picked while it was offered.
    Played,
    /// Another one was asked for.
    Swapped,
    /// Not today.
    Dismissed,
}

impl Answer {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Played => "played",
            Self::Swapped => "swapped",
            Self::Dismissed => "dismissed",
        }
    }
}

/// An album that was offered, as it's in the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub id: i64,
    pub day: String,
    /// The album's first one, which is how it's found again after it was moved or retagged.
    pub track: i64,
    pub reason: String,
    pub offered_at: i64,
    pub answered: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signal {
    pub id: i64,
    /// The ID it has in the library.
    pub album: i64,
    /// For people.
    pub reason: String,
}

/// When it is. A day starts at 4 in the morning, so a late night still belongs to the one before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Today {
    pub day: String,
    pub year: u16,
    /// In milliseconds since 1970.
    pub now: i64,
}

/// Today's signal, which is chosen the first time someone asks. `None` if it was answered, or if
/// nothing in the library is forgotten.
pub fn today(db: &Db, library: &Library) -> Result<Option<Signal>> {
    let today = db.today()?;
    let offers = db.offers()?;
    if let Some(last) = offers.first().filter(|offer| offer.day == today.day) {
        if last.answered {
            return Ok(None);
        }
        if let Some(album) = library.album_with(last.track) {
            let (id, reason) = (last.id, last.reason.clone());
            return Ok(Some(Signal { id, album: album.id, reason }));
        }
        // Its folder was removed since.
    }
    offer(db, library, &today, &offers)
}

/// Offers another one instead. `None` if there's no other, and then nothing changes.
pub fn swap(db: &Db, library: &Library, id: i64) -> Result<Option<Signal>> {
    let next = offer(db, library, &db.today()?, &db.offers()?)?;
    if next.is_some() {
        db.answer(id, Answer::Swapped)?;
    }
    Ok(next)
}

fn offer(db: &Db, library: &Library, today: &Today, past: &[Offer]) -> Result<Option<Signal>> {
    let Some(album) = choose(library, today, past) else { return Ok(None) };
    let Some(first) = library.song(album.id) else { return Ok(None) };
    let reason = why(library, album, today);
    let id = db.offer(today, first.track, &reason)?;
    Ok(Some(Signal { id, album: album.id, reason }))
}

/// A random album, but not one or someone that was offered lately if that can be helped. `past`
/// starts with the newest.
fn choose<'a>(library: &'a Library, today: &Today, past: &[Offer]) -> Option<&'a Album> {
    let mut offered = HashMap::<i64, i64>::new();
    for offer in past {
        if let Some(album) = library.album_with(offer.track) {
            offered.entry(album.id).or_insert(offer.offered_at);
        }
    }
    let artists = past.iter().take(ARTIST_RESTS).filter_map(|o| library.album_with(o.track));
    let artists: HashSet<&str> = artists.map(|album| album.artist_key.as_str()).collect();
    // Never the same one again right away.
    let last = past.first().and_then(|offer| Some(library.album_with(offer.track)?.id));

    let forgotten: Vec<&Album> = library
        .albums()
        .iter()
        .filter(|album| Some(album.id) != last && is_forgotten(library, album, today.now))
        .collect();
    let rested = |album: &Album| {
        offered.get(&album.id).is_none_or(|at| today.now - at >= ALBUM_RESTS_DAYS * DAY_MS)
    };
    let pick = |fits: &dyn Fn(&Album) -> bool| {
        // First the artist, so those with many albums don't come up all the time.
        let random = RandomState::new();
        let order =
            |album: &&Album| (random.hash_one(&album.artist_key), random.hash_one(album.id));
        forgotten.iter().copied().filter(|album| fits(album)).min_by_key(order)
    };
    pick(&|album| rested(album) && !artists.contains(album.artist_key.as_str()))
        .or_else(|| pick(&rested))
        // In a small library, whatever was offered the longest ago.
        .or_else(|| forgotten.iter().copied().min_by_key(|album| offered.get(&album.id)))
}

fn is_forgotten(library: &Library, album: &Album, now: i64) -> bool {
    let songs: Vec<&Song> = counted(library, album).collect();
    let duration = songs.iter().map(|song| song.tags.duration_ms).sum::<u64>();
    !album.loose
        && SONGS.contains(&songs.len())
        && DURATION_MS.contains(&duration)
        // Not when all that's left of it rests.
        && songs.iter().any(|song| !song.is_passed_over(now))
        && days_since_heard(library, album, now).is_none_or(|days| days >= FORGOTTEN_AFTER_DAYS)
}

/// Its songs, apart from those that were retired, which the signal doesn't count.
fn counted<'a>(library: &'a Library, album: &'a Album) -> impl Iterator<Item = &'a Song> {
    library.songs_of(album).filter(|song| !song.retired)
}

fn days_since_heard(library: &Library, album: &Album, now: i64) -> Option<i64> {
    let last = library.songs_of(album).filter_map(|song| song.last_heard).max()?;
    Some((now - last).max(0) / DAY_MS)
}

/// Only facts, like "From 1994. Uncharted. You have 3 more by them."
fn why(library: &Library, album: &Album, today: &Today) -> String {
    let mut facts = Vec::new();
    if let Some(year) = album.year {
        let age = today.year.saturating_sub(year);
        facts.push(match age {
            10.. if age % 10 == 0 => format!("From {year}, so it’s {age} years old this year."),
            _ => format!("From {year}."),
        });
    }

    let is_charted = |song: &&Song| song.heard > 0;
    let (charted, all) =
        (counted(library, album).filter(is_charted).count(), counted(library, album).count());
    let ago = days_since_heard(library, album, today.now).map(ago);
    facts.push(match ago {
        None => "Uncharted.".to_owned(),
        Some(ago) if charted == all => format!("You last heard it {ago}."),
        Some(ago) => format!("You’ve charted {charted} of its {all} tracks, the last one {ago}."),
    });

    if !album.is_compilation() {
        let same = |other: &&Album| {
            other.id != album.id && !other.loose && other.artist_key == album.artist_key
        };
        let others: Vec<&Album> = library.albums().iter().filter(same).collect();
        let last =
            others.iter().filter_map(|other| days_since_heard(library, other, today.now)).min();
        match (others.len(), last) {
            (0, _) => {}
            (_, Some(days)) if days < FORGOTTEN_AFTER_DAYS => {
                facts.push("You’ve been listening to them lately.".into());
            }
            (more @ 2.., None) => {
                facts.push(format!("You have {more} more by them, all uncharted."));
            }
            (1, _) => facts.push("You have one more by them.".into()),
            (more, _) => facts.push(format!("You have {more} more by them.")),
        }
    }
    facts.join(" ")
}

/// Never less than a month.
fn ago(days: i64) -> String {
    match days {
        ..=59 => format!("{} weeks ago", (days + 3) / 7),
        60..=699 => format!("{} months ago", (days * 10 + 152) / 304),
        _ => format!("{} years ago", (days + 182) / 365),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        db::{Verdict, tests::with_songs},
        tags::Tags,
    };

    const TODAY: i64 = 2000 * DAY_MS;

    fn today_is(year: u16) -> Today {
        Today { day: "a day".into(), year, now: TODAY }
    }

    /// An album with ten songs of three minutes, some of which were heard.
    struct Given {
        artist: &'static str,
        title: &'static str,
        year: u16,
        heard: usize,
        days_ago: i64,
    }

    fn given(artist: &'static str, title: &'static str) -> Given {
        Given { artist, title, year: 2004, heard: 0, days_ago: 0 }
    }

    /// The first song of the first album is 1 and has track 1, and that of the second is 11.
    fn library(albums: &[Given]) -> Library {
        let songs = albums.iter().enumerate().flat_map(|(at, album)| {
            (0..10).map(move |song| {
                let id = (at * 10 + song + 1) as i64;
                let was_heard = song < album.heard;
                Song {
                    id,
                    track: id,
                    path: format!("{}/{}/{song}.mp3", album.artist, album.title).into(),
                    tags: Tags {
                        artist: Some(album.artist.into()),
                        album: Some(album.title.into()),
                        year: Some(album.year),
                        number: Some(song as u32 + 1),
                        duration_ms: 3 * MINUTE_MS,
                        ..Tags::default()
                    },
                    heard: was_heard.into(),
                    last_heard: was_heard.then_some(TODAY - album.days_ago * DAY_MS),
                    resting_until: None,
                    retired: false,
                }
            })
        });
        Library::new(songs.collect())
    }

    fn offered(track: i64, days_ago: i64) -> Offer {
        Offer {
            id: 1,
            day: "another day".into(),
            track,
            reason: String::new(),
            offered_at: TODAY - days_ago * DAY_MS,
            answered: false,
        }
    }

    /// Everything that can be chosen.
    fn choices(library: &Library, past: &[Offer]) -> Vec<String> {
        let chosen = (0..200).filter_map(|_| choose(library, &today_is(2026), past));
        let mut titles: Vec<String> = chosen.map(|album| album.title.clone()).collect();
        titles.sort();
        titles.dedup();
        titles
    }

    #[test]
    fn only_forgotten_albums_are_offered() {
        let library = library(&[
            given("A", "Never"),
            Given { heard: 10, days_ago: 31, ..given("B", "Long ago") },
            Given { heard: 1, days_ago: 29, ..given("C", "Lately") },
        ]);
        assert_eq!(choices(&library, &[]), ["Long ago", "Never"]);
    }

    #[test]
    fn singles_and_collections_of_them_are_not_albums() {
        let song = |path: String, album: &str, minutes: u64| Song {
            id: 0,
            track: 0,
            path: path.into(),
            tags: Tags {
                album: (!album.is_empty()).then(|| album.into()),
                duration_ms: minutes * MINUTE_MS,
                ..Tags::default()
            },
            heard: 0,
            last_heard: None,
            resting_until: None,
            retired: false,
        };
        let mut songs = vec![song("single/1".into(), "Single", 20)];
        songs.extend((0..98).map(|n| song(format!("singles/{n}"), "Singles", 4)));
        songs.extend((0..5).map(|n| song(format!("loose/{n}"), "", 5)));
        songs.extend((0..4).map(|n| song(format!("skits/{n}"), "Skits", 1)));
        songs.extend((0..4).map(|n| song(format!("ep/{n}"), "EP", 5)));
        for (song, id) in songs.iter_mut().zip(1..) {
            (song.id, song.track) = (id, id);
        }
        assert_eq!(choices(&Library::new(songs), &[]), ["EP"]);
    }

    #[test]
    fn retired_songs_dont_count_and_resting_albums_wait() {
        let mut library = library(&[
            given("A", "Half retired"),
            given("B", "All resting"),
            given("C", "Some resting"),
            given("D", "Three left"),
        ]);
        let tracks = |ids: std::ops::Range<i64>| ids.collect::<HashSet<i64>>();
        library.judged(&tracks(1..6), Verdict::Retire, TODAY);
        library.judged(&tracks(11..21), Verdict::Rest, TODAY);
        library.judged(&tracks(21..25), Verdict::Rest, TODAY);
        library.judged(&tracks(31..38), Verdict::Retire, TODAY);
        assert_eq!(choices(&library, &[]), ["Half retired", "Some resting"]);
        assert_eq!(
            why(&library, library.album(1).unwrap(), &today_is(2026)),
            "From 2004. Uncharted."
        );
    }

    #[test]
    fn what_was_offered_rests() {
        let library =
            library(&[given("A", "A1"), given("A", "A2"), given("B", "B1"), given("C", "C1")]);
        // Its artist does as well.
        assert_eq!(choices(&library, &[offered(1, 1)]), ["B1", "C1"]);
        // Until there's nobody else.
        let all = [offered(1, 1), offered(21, 2), offered(31, 3)];
        assert_eq!(choices(&library, &all), ["A2"]);
        // Then it's whatever was offered the longest ago.
        let all = [offered(1, 1), offered(21, 2), offered(31, 3), offered(11, 4)];
        assert_eq!(choices(&library, &all), ["A2"]);
        let all = [offered(11, 1), offered(21, 2), offered(31, 3), offered(1, 91)];
        assert_eq!(choices(&library, &all), ["A1"]);
    }

    #[test]
    fn an_artist_with_many_albums_is_not_offered_more() {
        let mut albums: Vec<Given> =
            ["1", "2", "3", "4", "5", "6", "7", "8", "9"].map(|title| given("Many", title)).into();
        albums.push(given("One", "Only"));
        let library = library(&albums);
        let chosen = (0..400).filter_map(|_| choose(&library, &today_is(2026), &[]));
        let only = chosen.filter(|album| album.title == "Only").count();
        assert!((120..280).contains(&only), "{only} of 400");
    }

    #[test]
    fn reasons_are_facts() {
        let reason = |albums: &[Given]| {
            let library = library(albums);
            why(&library, library.album(1).unwrap(), &today_is(2026))
        };
        let a = || given("A", "A1");
        assert_eq!(reason(&[a()]), "From 2004. Uncharted.");
        assert_eq!(
            reason(&[a(), given("A", "A2")]),
            "From 2004. Uncharted. You have one more by them."
        );
        assert_eq!(
            reason(&[a(), given("A", "A2"), given("The A", "A3")]),
            "From 2004. Uncharted. You have 2 more by them, all uncharted."
        );
        let lately = Given { heard: 3, days_ago: 2, ..given("A", "A2") };
        assert_eq!(
            reason(&[a(), lately]),
            "From 2004. Uncharted. You’ve been listening to them lately."
        );
        assert_eq!(
            reason(&[Given { year: 1996, heard: 4, days_ago: 125, ..a() }]),
            "From 1996, so it’s 30 years old this year. You’ve charted 4 of its 10 tracks, the last one 4 months ago."
        );
        assert_eq!(
            reason(&[Given { heard: 10, days_ago: 31, ..a() }]),
            "From 2004. You last heard it 4 weeks ago."
        );
        assert_eq!(
            reason(&[given("Various artists", "Hits"), given("Various artists", "More hits")]),
            "From 2004. Uncharted."
        );
    }

    #[test]
    fn it_stays_for_the_day() {
        let db = with_songs(&["x/1", "x/2", "x/3", "x/4", "y/1", "y/2", "y/3", "y/4"]);
        let mut songs = db.songs().unwrap();
        for song in &mut songs {
            let folder = song.path.parent().unwrap().to_string_lossy().into_owned();
            song.tags.artist = Some(folder.clone());
            song.tags.album = Some(folder);
            song.tags.duration_ms = 5 * MINUTE_MS;
        }
        let library = Library::new(songs.clone());

        let first = today(&db, &library).unwrap().unwrap();
        assert_eq!(today(&db, &library).unwrap(), Some(first.clone()));
        let second = swap(&db, &library, first.id).unwrap().unwrap();
        assert_ne!(second.album, first.album);
        assert_eq!(today(&db, &library).unwrap(), Some(second.clone()));

        // Without its album, there's another one.
        let left = songs
            .iter()
            .filter(|song| library.album_of(song.id).is_none_or(|album| album.id != second.album));
        let without = Library::new(left.cloned().collect());
        assert_eq!(today(&db, &without).unwrap().unwrap().album, first.album);

        let last = today(&db, &without).unwrap().unwrap();
        assert_eq!(swap(&db, &without, last.id).unwrap(), None);
        assert_eq!(today(&db, &without).unwrap(), Some(last.clone()));
        db.answer(last.id, Answer::Played).unwrap();
        assert_eq!(today(&db, &library).unwrap(), None);
    }

    #[test]
    fn an_empty_library_has_no_signal() {
        let db = with_songs(&[]);
        assert_eq!(today(&db, &Library::default()).unwrap(), None);
        assert!(db.offers().unwrap().is_empty());
    }
}
