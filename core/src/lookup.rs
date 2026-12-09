//! Looking albums up online, once someone has said yes to it: at MusicBrainz, and at Discogs for
//! someone who gave Tycho a token for it.
//!
//! Only names are sent: the album's and its artist's, and for Discogs, one of its songs'. Both
//! sites ask for a name that says what's asking, and for no more than about one request a second.

use std::{
    sync::{Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::{
    names,
    track_list::{self, Listed, Ours},
};

const SEARCH: &str = "https://musicbrainz.org/ws/2/release-group";
const RELEASES: &str = "https://musicbrainz.org/ws/2/release";
const ARTISTS: &str = "https://musicbrainz.org/ws/2/artist";

/// What Tycho calls itself when it asks, which MusicBrainz wants from every program.
static AGENT: OnceLock<String> = OnceLock::new();

fn named(version: &str) -> String {
    format!("Tycho/{version} (a music player)")
}

/// Says which version of Tycho is asking. The app calls this once as it starts, with its own
/// version. Without it, as in the command line, it's this library's.
pub fn set_version(version: &str) {
    let _ = AGENT.set(named(version));
}

fn asking_as() -> &'static str {
    AGENT.get_or_init(|| named(env!("CARGO_PKG_VERSION")))
}

/// Where an album can be looked up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Site {
    MusicBrainz,
    Discogs,
}

impl Site {
    /// Where an album it knows is, on its own site.
    pub fn page(self, id: &str) -> Option<String> {
        let plain =
            |id: &str| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        match self {
            // An album's release group, or an artist.
            Self::MusicBrainz => {
                let (kind, id) = id.split_once('/')?;
                (["release-group", "artist"].contains(&kind) && plain(id))
                    .then(|| format!("https://musicbrainz.org/{kind}/{id}"))
            }
            // "masters/123" in its API is "master/123" on its site.
            Self::Discogs => {
                let (kind, number) = id.split_once('/')?;
                let kind = kind
                    .strip_suffix('s')
                    .filter(|kind| ["master", "release", "artist"].contains(kind))?;
                plain(number).then(|| format!("https://www.discogs.com/{kind}/{number}"))
            }
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::MusicBrainz => "MusicBrainz",
            Self::Discogs => "Discogs",
        }
    }

    /// How long it wants between requests.
    fn apart(self) -> Duration {
        match self {
            Self::MusicBrainz => Duration::from_millis(1100),
            Self::Discogs => Duration::from_millis(1000),
        }
    }
}

/// An album as a site knows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Known {
    pub site: Site,
    pub title: String,
    pub artist: String,
    /// When it first came out.
    pub year: Option<u16>,
    /// Where it is on its site, to find it there again.
    pub id: String,
    /// How many of the album's songs are on it, when it was found by its songs.
    pub matched: Option<Matched>,
    /// Its songs, in order, if the site lists them.
    #[serde(skip)]
    pub listed: Vec<Listed>,
    /// The genres it's filed under, the broadest or most agreed on first.
    pub genres: Vec<String>,
}

/// How many of someone's songs are on an album found online.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Matched {
    pub songs: usize,
    pub of: usize,
}

/// What one site said about one album.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Answer {
    pub site: Site,
    pub known: Option<Known>,
}

/// The album by that artist, if MusicBrainz has it. Without an artist, as for a compilation, by
/// its title alone.
pub fn album(artist: Option<&str>, title: &str) -> Result<Option<Known>> {
    // "Grounded EP" is "Grounded" there, and "Album (Deluxe)" is "Album".
    let mut titles = vec![title.trim()];
    let short = plain_title(title);
    if short != title.trim() && !short.is_empty() {
        titles.push(short);
    }
    let quoted = |text: &str| format!("\"{}\"", text.replace(['\\', '"'], " "));
    for title in titles {
        let mut query = format!("releasegroup:{}", quoted(title));
        if let Some(artist) = artist {
            query.push_str(&format!(" AND artist:{}", quoted(artist)));
        }
        let query = [("query", query.as_str()), ("limit", "10")];
        if let Some(known) = best(&get(Site::MusicBrainz, SEARCH, &query, None)?, artist, title)? {
            return Ok(Some(known));
        }
    }
    Ok(None)
}

/// A title without "EP" or "LP" at its end, or what's in brackets there.
pub(crate) fn plain_title(title: &str) -> &str {
    let title = title.trim();
    for end in [" EP", " LP", " E.P.", " ep"] {
        if let Some(start) = title.strip_suffix(end) {
            return start.trim_end();
        }
    }
    if title.ends_with([')', ']'])
        && let Some(at) = title.rfind(['(', '['])
    {
        return title[..at].trim_end();
    }
    title
}

/// When a site turns requests away for a while, as it does when it has too much to do.
#[derive(Debug)]
pub struct Busy(pub Site);

impl std::fmt::Display for Busy {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} is too busy right now. Try again in a minute.", self.0.name())
    }
}

impl std::error::Error for Busy {}

/// How often to ask while a site is too busy, which takes about 20 seconds in all.
const TRIES: u64 = 6;

/// Asks a site, and again a little later while it's too busy, as both ask clients to. They say
/// how long to wait, and Tycho waits a little longer each time. Discogs needs a token.
pub(crate) fn get(
    site: Site,
    url: &str,
    query: &[(&str, &str)],
    token: Option<&str>,
) -> Result<String> {
    match fetch(site, url, query, token, "application/json")? {
        Some(body) => Ok(String::from_utf8(body).context("an answer wasn't text")?),
        None => anyhow::bail!("{} answered with an error (404)", site.name()),
    }
}

/// The same for anything, such as a picture, or nothing when the site doesn't have it.
pub(crate) fn fetch(
    site: Site,
    url: &str,
    query: &[(&str, &str)],
    token: Option<&str>,
    accept: &str,
) -> Result<Option<Vec<u8>>> {
    let agent: ureq::Agent =
        ureq::Agent::config_builder().http_status_as_error(false).build().into();
    let name = site.name();
    for tries in 1..=TRIES {
        wait_turn(site);
        let mut request = agent
            .get(url)
            .header("User-Agent", asking_as())
            .header("Accept", accept)
            .query_pairs(query.iter().copied());
        if let Some(token) = token {
            request = request.header("Authorization", format!("Discogs token={token}"));
        }
        let mut answer = request.call().with_context(|| format!("{name} couldn't be reached"))?;
        match answer.status().as_u16() {
            200 => return Ok(Some(answer.body_mut().read_to_vec()?)),
            404 => return Ok(None),
            // MusicBrainz says it with 503, Discogs with 429.
            429 | 503 if tries < TRIES => {
                let asked = answer.headers().get("retry-after");
                let asked = asked.and_then(|value| value.to_str().ok()?.trim().parse().ok());
                thread::sleep(Duration::from_secs(asked.unwrap_or(1).max(1) + tries));
            }
            429 | 503 => break,
            401 | 403 if token.is_some() => {
                anyhow::bail!(
                    "{name} didn’t take the token. Check it was copied whole, or make a new one."
                )
            }
            status => anyhow::bail!("{name} answered with an error ({status})"),
        }
    }
    Err(Busy(site).into())
}

/// No sooner after the last request to the same site than it asks for.
fn wait_turn(site: Site) {
    static MUSICBRAINZ: Mutex<Option<Instant>> = Mutex::new(None);
    static DISCOGS: Mutex<Option<Instant>> = Mutex::new(None);
    let last = match site {
        Site::MusicBrainz => &MUSICBRAINZ,
        Site::Discogs => &DISCOGS,
    };
    let mut last = last.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(at) = *last {
        let since = at.elapsed();
        if since < site.apart() {
            thread::sleep(site.apart() - since);
        }
    }
    *last = Some(Instant::now());
}

#[derive(Deserialize)]
struct Found {
    #[serde(rename = "release-groups", default)]
    groups: Vec<Group>,
}

#[derive(Deserialize)]
struct Group {
    id: String,
    #[serde(default)]
    score: u8,
    title: String,
    #[serde(rename = "first-release-date", default)]
    first: String,
    #[serde(rename = "artist-credit", default)]
    credit: Vec<Credit>,
}

#[derive(Deserialize)]
struct Credit {
    name: String,
}

/// Of what was found, the one with the same title and artist, which came out first. A close
/// match isn't good enough: a wrong year is worse than none.
fn best(body: &str, artist: Option<&str>, title: &str) -> Result<Option<Known>> {
    let found: Found = serde_json::from_str(body).context("MusicBrainz answered with nonsense")?;
    let title_key = names::key(title);
    let artist_key = artist.map(names::key);
    let matching = found.groups.into_iter().filter(|group| {
        let by: String = group.credit.iter().map(|credit| credit.name.as_str()).collect();
        group.score >= 80
            && names::key(&group.title) == title_key
            && artist_key.as_ref().is_none_or(|key| {
                names::key(&by) == *key
                    || group.credit.iter().any(|credit| names::key(&credit.name) == *key)
            })
    });
    let year = |group: &Group| group.first.get(..4).and_then(|year| year.parse::<u16>().ok());
    let first = matching.min_by_key(|group| year(group).unwrap_or(u16::MAX));
    Ok(first.map(|group| Known {
        site: Site::MusicBrainz,
        year: year(&group),
        artist: group
            .credit
            .iter()
            .map(|credit| credit.name.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        title: group.title,
        id: format!("release-group/{}", group.id),
        matched: None,
        listed: Vec::new(),
        genres: Vec::new(),
    }))
}

/// What an album MusicBrainz knows has on its releases: the track list of whichever fits the songs
/// best, the one most of them pair up with, and of those one with as many songs; and the genres
/// it's filed under.
pub fn releases_of(known: &mut Known, ours: &[Ours]) -> Result<()> {
    let Some(group) = known.id.strip_prefix("release-group/") else { return Ok(()) };
    let inc = "recordings artist-credits release-groups genres";
    let query = [("release-group", group), ("inc", inc), ("limit", "25")];
    (known.listed, known.genres) =
        releases(&get(Site::MusicBrainz, RELEASES, &query, None)?, ours)?;
    Ok(())
}

#[derive(Deserialize)]
struct Releases {
    #[serde(default)]
    releases: Vec<Release>,
}

#[derive(Deserialize)]
struct Release {
    #[serde(default)]
    media: Vec<Medium>,
    #[serde(rename = "release-group")]
    group: Option<GroupGenres>,
}

#[derive(Deserialize)]
struct GroupGenres {
    #[serde(default)]
    genres: Vec<Genre>,
}

#[derive(Deserialize)]
struct Genre {
    name: String,
    #[serde(default)]
    count: u32,
}

#[derive(Deserialize)]
struct Medium {
    #[serde(default)]
    position: u32,
    #[serde(default)]
    tracks: Vec<ListedTrack>,
}

#[derive(Deserialize)]
struct ListedTrack {
    #[serde(default)]
    position: u32,
    title: String,
    #[serde(default)]
    length: Option<u64>,
    #[serde(rename = "artist-credit", default)]
    credit: Vec<JoinedCredit>,
}

#[derive(Deserialize)]
struct JoinedCredit {
    name: String,
    #[serde(default)]
    joinphrase: String,
}

/// Those a credit features: everyone after "feat." or "ft.", as they're joined.
fn featured(credit: &[JoinedCredit]) -> Option<String> {
    let at = credit.iter().position(|c| {
        let join = c.joinphrase.to_lowercase();
        join.contains("feat") || join.contains("ft.")
    })?;
    let rest = &credit[at + 1..];
    let joined: String = rest.iter().map(|c| format!("{}{}", c.name, c.joinphrase)).collect();
    Some(joined.trim().to_owned()).filter(|joined| !joined.is_empty())
}

/// Of the releases, the track list that fits the songs best, and the album's genres, the ones
/// most people filed it under first.
fn releases(body: &str, ours: &[Ours]) -> Result<(Vec<Listed>, Vec<String>)> {
    let mut found: Releases =
        serde_json::from_str(body).context("MusicBrainz answered with nonsense")?;
    // Every release has its album's genres.
    let mut genres = found
        .releases
        .iter_mut()
        .find_map(|release| release.group.take())
        .map(|group| group.genres)
        .unwrap_or_default();
    genres.retain(|genre| genre.count > 0);
    // Stable, so a tie stays in MusicBrainz's order.
    genres.sort_by_key(|genre| std::cmp::Reverse(genre.count));
    let genres = genres.into_iter().map(|genre| genre.name).collect();
    let lists = found.releases.into_iter().map(|release| {
        let tracks = release.media.into_iter().flat_map(|medium| {
            let disc = medium.position.max(1);
            medium.tracks.into_iter().map(move |track| Listed {
                disc,
                number: track.position,
                artist: track
                    .credit
                    .iter()
                    .map(|c| format!("{}{}", c.name, c.joinphrase))
                    .collect(),
                featured: featured(&track.credit),
                title: track.title,
                duration_ms: track.length.filter(|ms| *ms > 0),
            })
        });
        tracks.collect::<Vec<Listed>>()
    });
    // The first of the best, as MusicBrainz lists the most usual release first.
    let mut best: Option<((usize, bool), Vec<Listed>)> = None;
    for listed in lists {
        let fits = track_list::fit(ours, &listed);
        if best.as_ref().is_none_or(|(most, _)| fits > *most) {
            best = Some((fits, listed));
        }
    }
    let listed = best.filter(|((paired, _), _)| *paired > 0).map(|(_, listed)| listed);
    Ok((listed.unwrap_or_default(), genres))
}

/// How an artist spells their name, if MusicBrainz knows them by it, give or take its case,
/// punctuation or a "The". Their title is their name too.
pub fn artist(name: &str) -> Result<Option<Known>> {
    let query = format!("artist:\"{}\"", name.replace(['\\', '"'], " "));
    let query = [("query", query.as_str()), ("limit", "5")];
    spelled(&get(Site::MusicBrainz, ARTISTS, &query, None)?, name)
}

#[derive(Deserialize)]
struct Artists {
    #[serde(default)]
    artists: Vec<Artist>,
}

#[derive(Deserialize)]
struct Artist {
    id: String,
    #[serde(default)]
    score: u8,
    name: String,
}

/// Of the artists found, the best match with the same name, as MusicBrainz spells it.
fn spelled(body: &str, name: &str) -> Result<Option<Known>> {
    let found: Artists =
        serde_json::from_str(body).context("MusicBrainz answered with nonsense")?;
    let key = names::key(name);
    let artist = found
        .artists
        .into_iter()
        .find(|artist| artist.score >= 90 && names::key(&artist.name) == key);
    Ok(artist.map(|artist| Known {
        site: Site::MusicBrainz,
        title: artist.name.clone(),
        artist: artist.name,
        year: None,
        id: format!("artist/{}", artist.id),
        matched: None,
        listed: Vec::new(),
        genres: Vec::new(),
    }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn it_says_which_version_is_asking() {
        assert_eq!(super::named("0.1.1"), "Tycho/0.1.1 (a music player)");
    }

    use super::*;

    const ANSWER: &str = r#"{"release-groups": [
        {"id": "a", "score": 100, "title": "Split the Atom", "first-release-date": "2010-08-27",
         "artist-credit": [{"name": "Noisia"}]},
        {"id": "b", "score": 95, "title": "Split the Atom", "first-release-date": "2011-02-01",
         "artist-credit": [{"name": "Noisia"}]},
        {"id": "c", "score": 90, "title": "Split the Atom (remixes)", "first-release-date": "2009",
         "artist-credit": [{"name": "Noisia"}]},
        {"id": "d", "score": 85, "title": "Split The Atom", "first-release-date": "1999",
         "artist-credit": [{"name": "Someone Else"}]}
    ]}"#;

    #[test]
    fn the_first_of_the_same_album_wins() {
        let known = best(ANSWER, Some("Noisia"), "Split The Atom").unwrap().unwrap();
        assert_eq!((known.year, known.id.as_str()), (Some(2010), "release-group/a"));
    }

    #[test]
    fn a_found_album_has_a_page() {
        let page = |site: Site, id| site.page(id);
        assert_eq!(
            page(Site::Discogs, "masters/96114").unwrap(),
            "https://www.discogs.com/master/96114"
        );
        assert_eq!(page(Site::Discogs, "releases/5").unwrap(), "https://www.discogs.com/release/5");
        assert_eq!(page(Site::Discogs, "artists/5").unwrap(), "https://www.discogs.com/artist/5");
        assert_eq!(page(Site::Discogs, "labels/5"), None);
        assert_eq!(
            page(Site::MusicBrainz, "release-group/a-1").unwrap(),
            "https://musicbrainz.org/release-group/a-1"
        );
        assert_eq!(
            page(Site::MusicBrainz, "artist/b").unwrap(),
            "https://musicbrainz.org/artist/b"
        );
        assert_eq!(page(Site::MusicBrainz, "release-group/../x"), None);
        assert_eq!(page(Site::MusicBrainz, "a-1"), None);
    }

    #[test]
    fn an_artist_is_spelled_as_musicbrainz_has_them() {
        let body = r#"{"artists": [
            {"id": "x", "score": 100, "name": "System of a Down"},
            {"id": "y", "score": 60, "name": "System"}
        ]}"#;
        let known = spelled(body, "System Of A Down").unwrap().unwrap();
        assert_eq!((known.artist.as_str(), known.id.as_str()), ("System of a Down", "artist/x"));
        let the = r#"{"artists": [{"id": "z", "score": 100, "name": "The White Stripes"}]}"#;
        assert_eq!(spelled(the, "White Stripes").unwrap().unwrap().artist, "The White Stripes");
        assert_eq!(spelled(body, "Someone Else").unwrap(), None);
    }

    #[test]
    fn the_release_that_fits_the_songs_gives_the_track_list() {
        // A single, and the album with its songs on two discs.
        let body = r#"{"releases": [
            {"media": [{"position": 1, "tracks": [
                {"position": 1, "title": "Machine Gun", "length": 320000,
                 "artist-credit": [{"name": "Noisia", "joinphrase": ""}]}]}]},
            {"media": [
                {"position": 1, "tracks": [
                    {"position": 1, "title": "Machine Gun", "length": 320000,
                     "artist-credit": [{"name": "Noisia", "joinphrase": " feat. "},
                                       {"name": "Someone", "joinphrase": ""}]}]},
                {"position": 2, "tracks": [
                    {"position": 1, "title": "Split the Atom", "length": null}]}]}
        ]}"#;
        let ours = [
            Ours { title: Some("Machine Gun"), duration_ms: 320_000 },
            Ours { title: Some("Split The Atom"), duration_ms: 290_000 },
        ];
        let (listed, genres) = releases(body, &ours).unwrap();
        assert_eq!(listed.len(), 2);
        assert!(genres.is_empty());
        assert_eq!(listed[0].artist, "Noisia feat. Someone");
        assert_eq!(listed[0].featured.as_deref(), Some("Someone"));
        assert_eq!((listed[1].disc, listed[1].number, listed[1].duration_ms), (2, 1, None));
        assert!(releases(r#"{"releases": []}"#, &ours).unwrap().0.is_empty());
    }

    #[test]
    fn an_albums_genres_are_the_most_agreed_on_first() {
        let body = r#"{"releases": [{"media": [], "release-group": {"genres": [
            {"name": "electro", "count": 3},
            {"name": "house", "count": 20},
            {"name": "french", "count": 0}
        ]}}]}"#;
        let (listed, genres) = releases(body, &[]).unwrap();
        assert!(listed.is_empty());
        assert_eq!(genres, ["house", "electro"]);
    }

    #[test]
    fn titles_are_tried_without_what_they_add() {
        assert_eq!(plain_title("Grounded EP"), "Grounded");
        assert_eq!(plain_title("Album (Deluxe Edition)"), "Album");
        assert_eq!(plain_title("Plain"), "Plain");
    }

    #[test]
    fn another_title_or_artist_isnt_it() {
        assert_eq!(best(ANSWER, Some("Noisia"), "Split").unwrap(), None);
        assert_eq!(best(ANSWER, Some("Nobody"), "Split The Atom").unwrap(), None);
        assert_eq!(best(r#"{"release-groups": []}"#, None, "X").unwrap(), None);
        assert!(best("not json", None, "X").is_err());
    }
}
