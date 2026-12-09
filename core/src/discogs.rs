//! Looking albums up at Discogs, which knows the records MusicBrainz often doesn't: vinyl, EPs,
//! DJ compilations. It needs a token from a free Discogs account, which someone gives Tycho.
//!
//! An album is found by its songs as much as by its name: what's on it says it's the same record
//! even where the artist was tagged wrong, and a record of the same name with other songs isn't it.

use std::collections::HashSet;

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::{
    lookup::{self, Known, Matched, Site, plain_title},
    names,
    track_list::Listed,
};

const API: &str = "https://api.discogs.com";
/// How many of each search's results are opened to see their songs.
const OPENED_A_SEARCH: usize = 3;
/// How many records one lookup opens at most, a few seconds' worth.
const MOST_OPENED: usize = 6;
/// The share of an album's songs that have to be on a record, for it to be that record.
const ON_IT: f64 = 2.0 / 3.0;

/// The album, if Discogs has it, found by its title, its artist, and its songs.
pub fn album(
    token: &str,
    artist: Option<&str>,
    title: &str,
    songs: &[&str],
) -> Result<Option<Known>> {
    let mut opened = HashSet::new();
    for search in searches(artist, title, songs) {
        let mut query: Vec<(&str, &str)> =
            search.iter().map(|(name, value)| (*name, value.as_str())).collect();
        query.extend([("type", "release"), ("per_page", "10")]);
        let body =
            lookup::get(Site::Discogs, &format!("{API}/database/search"), &query, Some(token))?;
        let found: Search =
            serde_json::from_str(&body).context("Discogs answered with nonsense")?;
        for result in found.results.into_iter().take(OPENED_A_SEARCH) {
            // A release of a record that has others is opened as the record, which says when
            // the first of them came out.
            let id = match result.master_id {
                Some(master) if master > 0 => format!("masters/{master}"),
                _ => format!("releases/{}", result.id),
            };
            if !opened.insert(id.clone()) {
                continue;
            }
            if opened.len() > MOST_OPENED {
                return Ok(None);
            }
            let body = lookup::get(Site::Discogs, &format!("{API}/{id}"), &[], Some(token))?;
            let record: Record =
                serde_json::from_str(&body).context("Discogs answered with nonsense")?;
            if let Some(known) = judge(record, id, artist, title, songs) {
                return Ok(Some(known));
            }
        }
    }
    Ok(None)
}

/// How an artist spells their name, if Discogs knows them by it, give or take its case,
/// punctuation or a "The": "Lootpack" for "Loot Pack".
pub fn artist(token: &str, name: &str) -> Result<Option<Known>> {
    let query = [("type", "artist"), ("q", name), ("per_page", "10")];
    let body = lookup::get(Site::Discogs, &format!("{API}/database/search"), &query, Some(token))?;
    spelled(&body, name)
}

#[derive(Deserialize)]
struct Artists {
    #[serde(default)]
    results: Vec<FoundArtist>,
}

#[derive(Deserialize)]
struct FoundArtist {
    id: u64,
    #[serde(default)]
    title: String,
}

/// Of the artists found, the first with the same name, as Discogs spells it, without the number
/// it tells artists of one name apart by.
fn spelled(body: &str, name: &str) -> Result<Option<Known>> {
    let found: Artists = serde_json::from_str(body).context("Discogs answered with nonsense")?;
    let key = names::key(name);
    let artist = found.results.into_iter().find_map(|artist| {
        let spelled = plain(&artist.title).to_owned();
        (names::key(&spelled) == key).then_some((artist.id, spelled))
    });
    Ok(artist.map(|(id, spelled)| Known {
        site: Site::Discogs,
        title: spelled.clone(),
        artist: spelled,
        year: None,
        id: format!("artists/{id}"),
        matched: None,
        listed: Vec::new(),
        genres: Vec::new(),
    }))
}

/// Whether Discogs takes the token, with one small search.
pub fn check(token: &str) -> Result<()> {
    let query = [("q", "tycho"), ("per_page", "1")];
    lookup::get(Site::Discogs, &format!("{API}/database/search"), &query, Some(token)).map(drop)
}

/// What to search for, the surest first: by artist and title, by title, and by one of its songs.
fn searches(artist: Option<&str>, title: &str, songs: &[&str]) -> Vec<Vec<(&'static str, String)>> {
    let title = title.trim();
    let mut all = Vec::new();
    if let Some(artist) = artist {
        all.push(vec![("artist", artist.to_owned()), ("release_title", title.to_owned())]);
    }
    all.push(vec![("release_title", title.to_owned())]);
    let plain = plain_title(title);
    if plain != title && !plain.is_empty() {
        all.push(vec![("release_title", plain.to_owned())]);
    }
    // The song with the longest name says the most, unless it's named like the album.
    let song = songs
        .iter()
        .filter(|song| names::key(song) != names::key(title))
        .max_by_key(|song| names::key(song).len());
    if let Some(song) = song {
        all.push(vec![("track", (*song).to_owned())]);
    }
    all
}

/// Whether a record is the album: most of its songs are on it, or it has the same title and
/// artist and doesn't leave out most of its songs.
fn judge(
    record: Record,
    id: String,
    artist: Option<&str>,
    title: &str,
    songs: &[&str],
) -> Option<Known> {
    let mut theirs = Vec::new();
    tracks(&record.tracklist, &mut theirs);
    let matched = songs.iter().filter(|song| theirs.iter().any(|track| same(song, track))).count();
    let by = artist_of(&record.artists);
    let same_title = same(title, &record.title);
    let same_artist = artist.is_none_or(|artist| names::key(artist) == names::key(&by));
    let mostly_on_it = songs.len() >= 3 && matched as f64 >= songs.len() as f64 * ON_IT;
    let named = same_title && same_artist && (songs.len() < 3 || matched * 2 >= songs.len());
    if !(mostly_on_it || named) {
        return None;
    }
    let songs_of = listed(&record.tracklist, &by);
    let year = match record.year {
        serde_json::Value::Number(year) => year.as_u64(),
        serde_json::Value::String(year) => year.get(..4).and_then(|year| year.parse().ok()),
        _ => None,
    };
    Some(Known {
        site: Site::Discogs,
        year: year.and_then(|year| u16::try_from(year).ok()).filter(|year| *year > 0),
        title: record.title,
        artist: by,
        id,
        matched: (!theirs.is_empty() && !songs.is_empty())
            .then_some(Matched { songs: matched, of: songs.len() }),
        listed: songs_of,
        // Its broad genres, then its styles within them.
        genres: record.genres.into_iter().chain(record.styles).collect(),
    })
}

/// The record's songs in order, as a track list. A medley is one song. Discs are told by
/// positions such as "2-05"; on a record without them, songs are counted from the first.
fn listed(list: &[Track], by: &str) -> Vec<Listed> {
    let mut all: Vec<Listed> = Vec::new();
    for track in list.iter().filter(|track| track.kind != "heading") {
        let title = match track.title.trim() {
            "" => {
                track.sub_tracks.iter().map(|sub| sub.title.trim()).collect::<Vec<_>>().join(" / ")
            }
            title => title.to_owned(),
        };
        if title.is_empty() {
            continue;
        }
        let disc = track
            .position
            .split_once('-')
            .and_then(|(disc, _)| disc.trim().parse().ok())
            .filter(|disc| *disc > 0)
            .unwrap_or(1);
        let number = all.iter().filter(|other| other.disc == disc).count() as u32 + 1;
        let artist =
            if track.artists.is_empty() { by.to_owned() } else { artist_of(&track.artists) };
        let duration_ms = duration(&track.duration);
        let featured = featured(track);
        all.push(Listed { disc, number, title, artist, featured, duration_ms });
    }
    all
}

/// Those a track features, as Discogs keeps them out of its title: after "Feat." among its
/// artists, or credited as "Featuring" on it, as "Baba Saad & Bushido".
fn featured(track: &Track) -> Option<String> {
    let is_feat = |join: &str| {
        let join = join.trim().to_lowercase();
        join.starts_with("feat") || join == "ft."
    };
    // As this record credits them, which can be another name than Discogs knows them by: "Baba
    // Saad" for "Saad".
    if let Some(at) = track.artists.iter().position(|artist| is_feat(&artist.join)) {
        let them = joined(&track.artists[at + 1..], |artist| credited(&artist.name, &artist.anv));
        return Some(them).filter(|them| !them.is_empty());
    }
    let names: Vec<&str> = track
        .extraartists
        .iter()
        .filter(|credit| credit.role.trim().starts_with("Featuring"))
        .map(|credit| credited(&credit.name, &credit.anv))
        .collect();
    match names.as_slice() {
        [] => None,
        [one] => Some((*one).to_owned()),
        [most @ .., last] => Some(format!("{} & {last}", most.join(", "))),
    }
}

/// "3:45", or "1:02:03" for a long mix.
fn duration(text: &str) -> Option<u64> {
    let mut seconds = 0;
    for part in text.trim().split(':') {
        seconds = seconds * 60 + part.parse::<u64>().ok()?;
    }
    (seconds > 0).then_some(seconds * 1000)
}

/// The same name, or the same without what's added at its end, such as "EP" or "(Remix)".
fn same(ours: &str, theirs: &str) -> bool {
    names::key(ours) == names::key(theirs)
        || names::key(plain_title(ours)) == names::key(plain_title(theirs))
}

/// Every song's title, also those inside a medley or a mix.
fn tracks<'a>(list: &'a [Track], into: &mut Vec<&'a str>) {
    for track in list {
        if track.kind != "heading" && !track.title.is_empty() {
            into.push(&track.title);
        }
        tracks(&track.sub_tracks, into);
    }
}

/// The artists as people would write them: "Atmos (2)" is Discogs's second Atmos, and an artist
/// that was credited another way has a star. "Various" is a compilation.
fn artist_of(artists: &[Artist]) -> String {
    let by = joined(artists, |artist| plain(&artist.name));
    if by == "Various" { "Various Artists".to_owned() } else { by }
}

/// A name as a record credits it, if it says, or else as Discogs knows them.
fn credited<'a>(name: &'a str, anv: &'a str) -> &'a str {
    if anv.trim().is_empty() { plain(name) } else { plain(anv) }
}

/// The artists, each named as `name` says, as they're joined.
fn joined<'a>(artists: &'a [Artist], name: impl Fn(&'a Artist) -> &'a str) -> String {
    let mut by = String::new();
    for (at, artist) in artists.iter().enumerate() {
        by.push_str(name(artist));
        let join = artist.join.trim();
        if at + 1 < artists.len() {
            match join {
                "" | "," => by.push_str(", "),
                join => by.push_str(&format!(" {join} ")),
            }
        }
    }
    by
}

/// An artist's name without what Discogs adds: "Atmos (2)" is its second Atmos, and one credited
/// another way has a star.
fn plain(name: &str) -> &str {
    let name = name.trim().trim_end_matches('*');
    match name.rsplit_once(" (") {
        Some((name, number))
            if number.strip_suffix(')').is_some_and(|n| n.parse::<u32>().is_ok()) =>
        {
            name
        }
        _ => name,
    }
}

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    results: Vec<Result_>,
}

#[derive(Deserialize)]
struct Result_ {
    id: u64,
    #[serde(default)]
    master_id: Option<u64>,
}

/// A release, or a master: the record its releases are of.
#[derive(Deserialize)]
struct Record {
    #[serde(default)]
    title: String,
    /// Zero when it isn't known.
    #[serde(default)]
    year: serde_json::Value,
    #[serde(default)]
    artists: Vec<Artist>,
    #[serde(default)]
    tracklist: Vec<Track>,
    /// Broad ones, such as "Electronic".
    #[serde(default)]
    genres: Vec<String>,
    /// Narrow ones, such as "Dubstep".
    #[serde(default)]
    styles: Vec<String>,
}

#[derive(Deserialize)]
struct Artist {
    name: String,
    /// The name it's credited with on this record, when that's another.
    #[serde(default)]
    anv: String,
    #[serde(default)]
    join: String,
}

#[derive(Deserialize)]
struct Track {
    #[serde(default)]
    title: String,
    /// "3", "A1", or "2-05" on a second disc.
    #[serde(default)]
    position: String,
    /// "3:45", or empty.
    #[serde(default)]
    duration: String,
    /// Only where it isn't the record's, as on a compilation.
    #[serde(default)]
    artists: Vec<Artist>,
    /// "track", or "heading" for a side's or a disc's name, or "index" for a medley.
    #[serde(rename = "type_", default)]
    kind: String,
    #[serde(default)]
    sub_tracks: Vec<Track>,
    /// Who else is credited on it, and for what: "Featuring", "Producer".
    #[serde(default)]
    extraartists: Vec<Credit>,
}

#[derive(Deserialize)]
struct Credit {
    #[serde(default)]
    name: String,
    #[serde(default)]
    anv: String,
    #[serde(default)]
    role: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As Discogs has the EP, credited to another artist than the files are.
    const GROUNDED: &str = r#"{"id": 382845, "title": "Grounded EP", "year": 2000,
        "artists": [{"name": "Atmos (2)", "anv": "", "join": ""}],
        "tracklist": [
            {"position": "A1", "type_": "track", "title": "Multiple Connotations"},
            {"position": "A2", "type_": "track", "title": "Blinds Pulled"},
            {"position": "B1", "type_": "track", "title": "Beatitude"},
            {"position": "B2", "type_": "track", "title": "4 By 4"},
            {"position": "B3", "type_": "track", "title": "Multiple Connotations (Instrumental)"}
        ]}"#;

    const SONGS: [&str; 5] = [
        "Multiple Connotations",
        "Blinds Pulled",
        "Beatitude",
        "4 By 4",
        "Multiple Connotations (Instrumental)",
    ];

    fn record(json: &str) -> Record {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn an_album_is_found_by_its_songs_whoever_it_was_tagged_by() {
        let known =
            judge(record(GROUNDED), "masters/1".into(), Some("Atmosphere"), "Grounded EP", &SONGS)
                .unwrap();
        assert_eq!((known.artist.as_str(), known.year), ("Atmos", Some(2000)));
        assert_eq!(known.matched, Some(Matched { songs: 5, of: 5 }));
    }

    #[test]
    fn the_same_name_with_other_songs_isnt_it() {
        let other = ["One", "Two", "Three", "Four"];
        assert_eq!(judge(record(GROUNDED), "x".into(), Some("Atmos"), "Grounded EP", &other), None);
    }

    #[test]
    fn the_same_name_is_enough_with_too_few_songs_to_tell() {
        let known = judge(record(GROUNDED), "x".into(), Some("Atmos"), "Grounded", &["Mix"]);
        assert_eq!(known.map(|known| known.year), Some(Some(2000)));
        assert_eq!(judge(record(GROUNDED), "x".into(), Some("Else"), "Grounded", &["Mix"]), None);
    }

    #[test]
    fn a_compilation_is_by_various_artists() {
        let json = r#"{"title": "Destination Goa - The Fifth Chapter - DG5", "year": "1997",
            "artists": [{"name": "Various", "join": ""}],
            "tracklist": [
                {"type_": "heading", "title": "CD1"},
                {"type_": "track", "title": "Gnocchi"},
                {"type_": "track", "title": "Lunar Civilization"},
                {"type_": "index", "title": "", "sub_tracks": [
                    {"type_": "track", "title": "Life On Mars"}]}
            ]}"#;
        let songs = ["Gnocchi", "Lunar Civilization", "Life On Mars"];
        let known = judge(record(json), "x".into(), None, "Destination Goa 5", &songs).unwrap();
        assert_eq!((known.artist.as_str(), known.year), ("Various Artists", Some(1997)));
    }

    #[test]
    fn a_tracks_guests_are_those_it_features() {
        let json = r#"{"title": "Album", "artists": [{"name": "Someone"}], "tracklist": [
            {"type_": "track", "position": "1", "title": "Credited",
             "extraartists": [{"name": "Saad", "anv": "Guest", "role": "Featuring"},
                              {"name": "Other*", "role": "Featuring"},
                              {"name": "Third", "role": "Featuring"},
                              {"name": "Maker", "role": "Producer"}]},
            {"type_": "track", "position": "2", "title": "Joined",
             "artists": [{"name": "Someone", "join": "Feat."}, {"name": "Guest", "join": ""}]},
            {"type_": "track", "position": "3", "title": "Alone"}
        ]}"#;
        let known = judge(record(json), "x".into(), None, "Album", &[]).unwrap();
        let featured: Vec<Option<&str>> =
            known.listed.iter().map(|listed| listed.featured.as_deref()).collect();
        assert_eq!(featured, [Some("Guest, Other & Third"), Some("Guest"), None]);
    }

    #[test]
    fn its_songs_are_its_track_list() {
        let json = r#"{"title": "Set", "year": 2001, "artists": [{"name": "Various"}],
            "genres": ["Electronic"], "styles": ["Goa Trance", "Psy-Trance"],
            "tracklist": [
                {"type_": "heading", "title": "CD1", "position": ""},
                {"type_": "track", "position": "1-01", "title": "Gnocchi", "duration": "7:05",
                 "artists": [{"name": "Lunar (2)", "join": ""}]},
                {"type_": "index", "position": "1-02", "title": "", "sub_tracks": [
                    {"type_": "track", "title": "Part A"}, {"type_": "track", "title": "Part B"}]},
                {"type_": "track", "position": "2-01", "title": "Mars", "duration": ""}
            ]}"#;
        let known = judge(record(json), "x".into(), None, "Set", &[]).unwrap();
        let listed: Vec<(u32, u32, &str, &str, Option<u64>)> = known
            .listed
            .iter()
            .map(|l| (l.disc, l.number, l.title.as_str(), l.artist.as_str(), l.duration_ms))
            .collect();
        assert_eq!(
            listed,
            [
                (1, 1, "Gnocchi", "Lunar", Some(425_000)),
                (1, 2, "Part A / Part B", "Various Artists", None),
                (2, 1, "Mars", "Various Artists", None),
            ]
        );
        assert_eq!(known.genres, ["Electronic", "Goa Trance", "Psy-Trance"]);
    }

    #[test]
    fn an_unknown_year_is_none() {
        let json = r#"{"title": "X", "year": 0, "artists": [{"name": "A"}], "tracklist": []}"#;
        let known = judge(record(json), "x".into(), Some("A"), "X", &[]).unwrap();
        assert_eq!((known.year, known.matched), (None, None));
    }

    #[test]
    fn artists_read_as_people_write_them() {
        let artists: Vec<Artist> = serde_json::from_str(
            r#"[{"name": "Noisia", "join": "&"}, {"name": "Mefjus*", "join": ","},
                {"name": "Hybris (3)", "join": ""}]"#,
        )
        .unwrap();
        assert_eq!(artist_of(&artists), "Noisia & Mefjus, Hybris");
    }

    #[test]
    fn an_artist_is_spelled_as_discogs_has_them() {
        let body = r#"{"results": [
            {"id": 1, "title": "Loot", "type": "artist"},
            {"id": 2, "title": "Lootpack", "type": "artist"},
            {"id": 3, "title": "Loot Pack (2)", "type": "artist"}
        ]}"#;
        let known = spelled(body, "Loot Pack").unwrap().unwrap();
        assert_eq!((known.artist.as_str(), known.id.as_str()), ("Lootpack", "artists/2"));
        let numbered = r#"{"results": [{"id": 9, "title": "Atmos (2)"}]}"#;
        assert_eq!(spelled(numbered, "atmos").unwrap().unwrap().artist, "Atmos");
        assert_eq!(spelled(body, "Someone Else").unwrap(), None);
    }

    #[test]
    fn a_song_is_searched_for_last() {
        let found = searches(Some("A"), "Grounded EP", &SONGS);
        let names: Vec<&str> = found.iter().map(|search| search[0].0).collect();
        assert_eq!(names, ["artist", "release_title", "release_title", "track"]);
        assert_eq!(found[3][0].1, "Multiple Connotations (Instrumental)");
    }
}
