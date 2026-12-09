//! Finding the gaps in tags that people notice, and what fills them, from the library itself.
//!
//! A gap is about an album or an artist, and one question at a time is asked about it, with a
//! suggestion and why. The answer becomes fixes, kept in Tycho until they're applied to the files.

use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
};

use serde::Serialize;

use crate::{
    db::Song,
    library::{Album, Library},
    lookup::{Answer, Known, Site},
    names,
    region::Region,
    tags::Tags,
    track_list::{self, Listed, Ours},
};

/// A tag that can be fixed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    Title,
    Artist,
    AlbumArtist,
    Album,
    Genre,
    Year,
    Number,
    /// The front cover: a picture in a music file, or a picture next to its songs. A fix's value
    /// is where the picture is kept, in Tycho's data folder.
    Cover,
}

impl Field {
    /// Its column in the database.
    pub fn name(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Artist => "artist",
            Self::AlbumArtist => "album_artist",
            Self::Album => "album",
            Self::Genre => "genre",
            Self::Year => "year",
            Self::Number => "number",
            Self::Cover => "cover",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let all = [
            Self::Title,
            Self::Artist,
            Self::AlbumArtist,
            Self::Album,
            Self::Genre,
            Self::Year,
            Self::Number,
            Self::Cover,
        ];
        all.into_iter().find(|field| field.name() == name)
    }

    pub fn get(self, tags: &Tags) -> Option<String> {
        match self {
            Self::Title => tags.title.clone(),
            Self::Artist => tags.artist.clone(),
            Self::AlbumArtist => tags.album_artist.clone(),
            Self::Album => tags.album.clone(),
            Self::Genre => tags.genre.clone(),
            Self::Year => tags.year.map(|year| year.to_string()),
            Self::Number => tags.number.map(|number| number.to_string()),
            // A cover isn't read with the tags.
            Self::Cover => None,
        }
    }

    /// Sets it, or takes it away. A number that isn't one is left as it was.
    pub fn set(self, tags: &mut Tags, value: Option<&str>) {
        let text = || value.map(str::to_owned);
        match self {
            Self::Title => tags.title = text(),
            Self::Artist => tags.artist = text(),
            Self::AlbumArtist => tags.album_artist = text(),
            Self::Album => tags.album = text(),
            Self::Genre => tags.genre = text(),
            Self::Year => match value {
                None => tags.year = None,
                Some(year) => tags.year = year.trim().parse().ok().or(tags.year),
            },
            Self::Number => match value {
                None => tags.number = None,
                Some(number) => tags.number = number.trim().parse().ok().or(tags.number),
            },
            Self::Cover => {}
        }
    }
}

/// Writes fixes into a file, and puts it back as it was if that goes wrong. See `tags::write`.
pub fn write(path: &Path, fixes: &[(Field, Option<&str>)]) -> anyhow::Result<()> {
    crate::tags::write(path, fixes)
}

/// The front cover in a music file, as it's stored there, so it can be put back.
pub fn front_cover(path: &Path) -> anyhow::Result<Option<Vec<u8>>> {
    crate::tags::front_cover(path)
}

/// What a fix would change in one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub song: i64,
    pub path: PathBuf,
    pub field: Field,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// The kinds of gaps, the most noticed first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// No song of an album has a year, so it's in the hub of the star field.
    NoYear,
    /// An artist is spelled more than one way, which can split their albums.
    Spellings,
    /// An album found online by its songs is credited to someone else than it's tagged with.
    Artist,
    /// The songs of an album disagree on the year.
    Years,
    /// Songs without a title, which show their file names.
    NoTitles,
    /// Titles that start with their track number.
    NumberedTitles,
    /// Titles cut off at 30 characters, as the oldest kind of tag does.
    CutTitles,
    /// The songs of an album disagree on the genre, and so on its region.
    Genres,
    /// Songs without a track number, which their file names have.
    NoNumbers,
    /// The album's name is in its songs' artist tag, after the album's artist: "Revealomatic - No
    /// Bull Halfstep" on an album called "Disc A: The Soft Core".
    AlbumInArtist,
    /// The album's name was cut off inside brackets, and a song's title or file name has it
    /// whole: "DIRECT FEED (04" and "DIRECT FEED (04-02-07)".
    CutAlbum,
    /// One file holds the whole album, beside its songs as files of their own, as a CD ripped
    /// with a cue sheet often is: "The Eminem Show.flac".
    AlbumFile,
    /// Titles that write their guests another way than "Song (feat. Someone)", across the
    /// library: "Da Rockwilder Ft. (Redman)", "Song ft. Someone".
    Guests,
    /// An album without a cover, in its files or next to them, which shows a constellation.
    NoCover,
}

/// Something the tags leave out or disagree on, and what Tycho suggests.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gap {
    /// What it's about and what the tags say now, so a skip lasts until they change.
    pub key: String,
    pub kind: Kind,
    /// The album it's about, if it's about one.
    pub album: Option<i64>,
    /// For people: "When did this come out?"
    pub question: String,
    /// Why the suggestion is what it is.
    pub evidence: Vec<String>,
    /// One value for everything it's about, which someone can change, or none if each song gets
    /// a value of its own.
    pub suggestion: Option<String>,
    /// Other values the evidence points to, to take with one click instead.
    pub alternatives: Vec<String>,
    /// Whether someone can give a value of their own.
    pub open: bool,
    /// Whether looking it up online might fill it, which it hasn't been yet.
    pub can_look_up: bool,
    /// A site that can still be asked for a second opinion, which isn't asked by itself as the
    /// question comes up: MusicBrainz, once Discogs has said what an album's genre is.
    pub can_check: Option<Site>,
    /// What each site said when it was looked up, in the order they were asked.
    pub found: Vec<Answer>,
    /// What taking the suggestion would change.
    pub changes: Vec<Change>,
    /// Every tag it's about, including those that say the suggestion already, so another answer
    /// changes the right ones. Empty when that's the same as `changes`.
    #[serde(skip)]
    pub all: Vec<Change>,
    /// Changes that come with the answer whatever it is, such as a song's own artist moving out of
    /// the album artist tag before the album is credited to someone else. They're in `changes`
    /// too, and shown apart, so taking the answer is agreeing to them as well.
    pub kept: Vec<Change>,
    /// Where the suggestion came from: the album, a folder, a title, a file, or the artist.
    pub source: &'static str,
    /// The files that taking the answer leaves out of the library, which stay as they are.
    pub leaves_out: Vec<PathBuf>,
}

impl Gap {
    /// What would change with another value, someone's own or one of the alternatives, for a gap
    /// that's open to one. Tags that say it already stay out.
    pub fn changes_with(&self, value: &str) -> Vec<Change> {
        let value = value.trim();
        let value = Some(value.to_owned()).filter(|value| !value.is_empty());
        let about = if self.all.is_empty() { &self.changes } else { &self.all };
        about
            .iter()
            .filter(|change| !self.kept.contains(change))
            .map(|change| Change { after: value.clone(), ..change.clone() })
            .filter(|change| change.before != change.after)
            .chain(self.kept.iter().cloned())
            .collect()
    }

    /// What was fixed, for the list of fixes: what of which, such as "Year of Cross" or
    /// "Spelling of Korn". `value` is the answer taken.
    pub fn about(&self, library: &Library, value: Option<&str>) -> String {
        let what = match self.kind {
            Kind::NoYear | Kind::Years => "Year",
            Kind::Spellings => "Spelling",
            Kind::Artist => "Artist",
            Kind::AlbumInArtist | Kind::CutAlbum => "Album",
            Kind::Genres => "Genre",
            Kind::NoTitles | Kind::NumberedTitles | Kind::CutTitles => "Titles",
            Kind::NoNumbers => "Track numbers",
            Kind::AlbumFile => "Album in one file",
            Kind::Guests => "Guests",
            Kind::NoCover => "Cover",
        };
        let album = self.album.and_then(|id| library.album(id)).map(|album| album.title.clone());
        if self.kind == Kind::AlbumFile {
            return format!("{} in one file", album.unwrap_or_default());
        }
        if self.kind == Kind::Guests {
            return format!("Guests in {}", plural(self.changes.len(), "title", "titles"));
        }
        let value = value.or(self.suggestion.as_deref()).unwrap_or_default();
        // A spelling is of the artist, as it's spelled now.
        let which = album.filter(|_| self.kind != Kind::Spellings).unwrap_or(value.to_owned());
        format!("{what} of {which}")
    }
}

/// What was looked up online, by album, and the sites that can be asked.
pub struct Looked {
    /// By [`album_key`], in the order the sites were asked.
    pub answers: HashMap<String, Vec<Answer>>,
    pub sites: Vec<Site>,
    /// The albums without a cover, by [`album_key`], which only someone who reads their
    /// pictures can tell.
    pub coverless: HashSet<String>,
}

impl Default for Looked {
    fn default() -> Self {
        Self { answers: HashMap::new(), sites: vec![Site::MusicBrainz], coverless: HashSet::new() }
    }
}

/// What's known online about one album's songs.
struct Online<'a> {
    /// For each of its songs, the listed one it pairs with, from the site that pairs the most.
    listing: Vec<Option<&'a Listed>>,
    site: Option<Site>,
    /// Whether a site that can be asked hasn't been yet.
    can_ask: bool,
}

impl<'a> Online<'a> {
    fn new(songs: &[&Song], answers: &'a [Answer], looked: &Looked) -> Self {
        let titles = compared(songs);
        let ours: Vec<Ours> = songs
            .iter()
            .zip(&titles)
            .map(|(song, title)| Ours {
                title: title.as_deref(),
                duration_ms: song.tags.duration_ms,
            })
            .collect();
        let mut best: Option<(usize, Site, Vec<Option<&Listed>>)> = None;
        for answer in answers {
            let Some(known) = &answer.known else { continue };
            let pairs = track_list::pair(&ours, &known.listed);
            let paired = pairs.iter().flatten().count();
            if paired > 0 && best.as_ref().is_none_or(|(most, ..)| paired > *most) {
                let listing = pairs.iter().map(|pair| pair.map(|at| &known.listed[at])).collect();
                best = Some((paired, answer.site, listing));
            }
        }
        let (site, listing) = match best {
            Some((_, site, listing)) => (Some(site), listing),
            None => (None, vec![None; songs.len()]),
        };
        let unasked = |site: &Site| !answers.iter().any(|answer| answer.site == *site);
        Self { listing, site, can_ask: looked.sites.iter().any(unasked) }
    }

    /// Where what's listed came from, as a fix's source.
    fn source(&self) -> &'static str {
        self.site.map_or("file", source_of)
    }

    /// "MusicBrainz lists 9 of them."
    fn says(&self, listed: usize, of: usize) -> Option<String> {
        let site = self.site.filter(|_| listed > 0)?;
        Some(match (listed, of) {
            (1, 1) => format!("{} lists it.", site.name()),
            (listed, of) if listed == of => format!("{} lists them.", site.name()),
            (listed, of) => format!("{} lists {listed} of the {of}.", site.name()),
        })
    }
}

/// The songs' titles as they're compared with a track list: without the numbers some start with,
/// which a site doesn't have.
pub fn compared(songs: &[&Song]) -> Vec<Option<String>> {
    songs
        .iter()
        .map(|song| {
            let title = song.tags.title.as_deref()?;
            Some(numbered(title).map_or(title.to_owned(), |(_, rest)| rest))
        })
        .collect()
}

fn source_of(site: Site) -> &'static str {
    match site {
        Site::MusicBrainz => "musicbrainz",
        Site::Discogs => "discogs",
    }
}

/// What an artist's lookup is kept by, which is the same for all their spellings.
pub fn artist_key(name: &str) -> String {
    format!("artist|{}", names::key(name))
}

/// How the sites spell an artist, which goes into the gap about their spellings: the first that
/// knows them gives the suggestion, with the spellings in the tags as the alternatives. Until one
/// does, the next site can still be asked.
fn spelled(gap: &mut Gap, answers: &[Answer], sites: &[Site]) {
    if answers.is_empty() {
        return;
    }
    gap.found = answers.to_vec();
    let known = answers.iter().find_map(|answer| Some((answer.site, answer.known.as_ref()?)));
    let unasked = |site: &Site| !answers.iter().any(|answer| answer.site == *site);
    gap.can_look_up = known.is_none() && sites.iter().any(unasked);
    let Some((site, known)) = known else { return };
    let name = known.artist.clone();
    let suggested = gap.suggestion.take().unwrap_or_default();
    let others = std::iter::once(suggested).chain(gap.alternatives.drain(..));
    gap.alternatives = others.filter(|other| *other != name).collect();
    gap.changes = gap.changes_with(&name);
    gap.suggestion = Some(name);
    gap.source = source_of(site);
}

/// What an album's lookups are kept by. It stays when its year is fixed, and goes when its artist
/// or title is.
pub fn album_key(album: &Album) -> String {
    format!("{}|{}", album.artist_key, names::key(&album.title))
}

/// What looking an album up online found, which goes into its gap: the year it came out, as the
/// suggestion, with what the library said before among the alternatives, or why there isn't one,
/// and whether another site could still be asked.
fn looked_up(gap: &mut Gap, answers: &[Answer], sites: &[Site]) {
    if !gap.can_look_up {
        return;
    }
    gap.found = answers.to_vec();
    let dated = answers.iter().find_map(|answer| Some((answer.site, answer.known.as_ref()?.year?)));
    if let Some((site, year)) = dated {
        suggest(gap, year.to_string());
        gap.source = source_of(site);
    }
    let unasked = |site: &Site| !answers.iter().any(|answer| answer.site == *site);
    gap.can_look_up = dated.is_none() && sites.iter().any(unasked);
}

/// Makes a value found online the suggestion, with the one before it first among the
/// alternatives.
fn suggest(gap: &mut Gap, value: String) {
    if gap.suggestion.as_deref() == Some(value.as_str()) {
        return;
    }
    if let Some(before) = gap.suggestion.take() {
        gap.alternatives.insert(0, before);
    }
    gap.alternatives.retain(|other| *other != value);
    gap.changes = gap.changes_with(&value);
    gap.suggestion = Some(value);
}

/// What the first site with genres for an album files it under, which goes into the gap about
/// its genre. Of the genres its songs say, the one that's the same as the first of the site's
/// that any is, or else in the same family, becomes the suggestion: an album filed under
/// "Electronic" first and "Rock" second is "Dance & DJ" rather than "Alternative Rock". A genre
/// the songs have goes before the site's, so the library keeps its own names for them, and the
/// site's first genre is offered as the first alternative.
fn genred(gap: &mut Gap, answers: &[Answer], sites: &[Site]) {
    if !gap.can_look_up {
        return;
    }
    let order = asking_order(Kind::Genres, sites);
    let at = |site: Site| order.iter().position(|other| *other == site);
    gap.found = answers.to_vec();
    gap.found.sort_by_key(|answer| at(answer.site));
    let unasked: Vec<Site> = order
        .iter()
        .copied()
        .filter(|site| !answers.iter().any(|answer| answer.site == *site))
        .collect();
    let filed = gap.found.iter().find_map(|answer| {
        let known = answer.known.as_ref()?;
        (!known.genres.is_empty()).then(|| (answer.site, known.genres.clone()))
    });
    // The first site is asked whatever the others said, and the rest until one has genres. Then
    // the rest are a second opinion.
    let first_unasked = order.first().is_some_and(|site| unasked.contains(site));
    gap.can_look_up = first_unasked || (filed.is_none() && !unasked.is_empty());
    gap.can_check = if gap.can_look_up { None } else { unasked.first().copied() };
    let Some((site, genres)) = filed else { return };
    let ours: Vec<String> = gap.suggestion.iter().chain(&gap.alternatives).cloned().collect();
    let agreed = genres.iter().find_map(|genre| {
        let region = Region::of(genre);
        let same = ours.iter().find(|ours| names::key(ours) == names::key(genre));
        let near =
            || ours.iter().find(|ours| region != Region::Other && Region::of(ours) == region);
        same.or_else(near)
    });
    if let Some(genre) = agreed.cloned() {
        suggest(gap, genre);
        gap.source = source_of(site);
    }
    // The site's own name for it is one click away, as it can say it better than the tags.
    let theirs = capitalized(&genres[0]);
    if !ours.iter().any(|ours| names::key(ours) == names::key(&theirs)) {
        gap.alternatives.insert(0, theirs);
    }
}

/// The order the sites are asked in about a gap: about a genre, Discogs first, as each of its
/// records has a few genres someone chose, where MusicBrainz has what a few people voted for,
/// 15 genres for *Recharged*. About anything else, MusicBrainz first, as it needs no token.
pub fn asking_order(kind: Kind, sites: &[Site]) -> Vec<Site> {
    let mut sites = sites.to_vec();
    if kind == Kind::Genres {
        sites.sort_by_key(|site| *site != Site::Discogs);
    }
    sites
}

/// A genre as MusicBrainz spells it, "drum and bass", as tags spell them: "Drum and Bass".
/// One that has capitals already stays as it is.
fn capitalized(genre: &str) -> String {
    if genre.chars().any(char::is_uppercase) {
        return genre.to_owned();
    }
    let words = genre.split(' ').enumerate().map(|(at, word)| {
        let mut chars = word.chars();
        match chars.next() {
            Some(first) if at == 0 || !["and", "n", "of", "the"].contains(&word) => {
                first.to_uppercase().chain(chars).collect()
            }
            _ => word.to_owned(),
        }
    });
    words.collect::<Vec<String>>().join(" ")
}

/// An album found online by its songs, which is credited to someone else there.
fn credited(album: &Album, songs: &[&Song], known: &Known) -> Option<Gap> {
    let matched = known.matched?;
    if matched.of < 3 || (matched.songs as f64) < matched.of as f64 * AGREEING {
        return None;
    }
    let various = names::key(&known.artist) == "variousartists";
    if names::key(&known.artist) == album.artist_key || (various && album.is_compilation()) {
        return None;
    }
    let after = Some(known.artist.clone());
    let mut changes: Vec<Change> = songs
        .iter()
        .flat_map(|song| {
            let is_theirs = |field: Field| {
                field.get(&song.tags).is_some_and(|value| names::key(&value) == album.artist_key)
            };
            // A compilation's songs keep their own artists, and the album gets the credit.
            let artist = (!various && is_theirs(Field::Artist))
                .then(|| change(song, Field::Artist, after.clone()));
            let album_artist = (various || is_theirs(Field::AlbumArtist))
                .then(|| change(song, Field::AlbumArtist, after.clone()));
            [artist, album_artist].into_iter().flatten()
        })
        .collect();
    if changes.is_empty() {
        return None;
    }
    // A song whose own artist is only in its album artist tag would lose it, so it moves to its
    // artist tag, whatever the album is credited to.
    let kept: Vec<Change> = if various {
        songs
            .iter()
            .filter(|song| song.tags.artist.is_none())
            .filter_map(|song| {
                let own = song.tags.album_artist.clone()?;
                let is_someone = !["variousartists", "various", "va"].contains(&&*names::key(&own));
                is_someone.then(|| change(song, Field::Artist, Some(own)))
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut evidence = vec![format!(
        "Its songs are on a record {} credits to {}, not {}.",
        known.site.name(),
        known.artist,
        album.artist
    )];
    if !kept.is_empty() {
        evidence.push(format!(
            "{} who made {} only in {} album artist tag, so that moves to {} artist tag.",
            plural(kept.len(), "song says", "songs say"),
            if kept.len() == 1 { "it" } else { "them" },
            if kept.len() == 1 { "its" } else { "their" },
            if kept.len() == 1 { "its" } else { "their" },
        ));
    }
    changes.extend(kept.iter().cloned());
    Some(Gap {
        key: key(Kind::Artist, &album_key(album), &changes),
        kind: Kind::Artist,
        album: Some(album.id),
        question: "Who made this album?".to_owned(),
        evidence,
        suggestion: after,
        alternatives: Vec::new(),
        open: true,
        can_look_up: false,
        can_check: None,
        leaves_out: Vec::new(),
        found: vec![Answer { site: known.site, known: Some(known.clone()) }],
        changes,
        all: Vec::new(),
        kept,
        source: source_of(known.site),
    })
}

/// Every gap that wasn't skipped, the most noticed first.
pub fn gaps(library: &Library, skipped: &HashSet<String>, looked: &Looked) -> Vec<Gap> {
    let mut found = Vec::new();
    // Asked about by someone just now, so they come right after their album's year.
    let mut credits = Vec::new();
    // Asked before anything else about their album, as fixing its artists would hide them.
    let mut named = Vec::new();
    // Everyone the library has songs by, to finish a guest's name that was cut short.
    let artists = artists_of(library);
    for album in library.albums() {
        if album.loose {
            continue;
        }
        let mut songs: Vec<&Song> = library.songs_of(album).collect();
        // The whole album in one file isn't one of its songs, so nothing else asks about it.
        if let Some((mut whole, gap)) = album_file(album, &songs) {
            found.push(gap);
            whole.sort_unstable();
            for at in whole.into_iter().rev() {
                songs.remove(at);
            }
        }
        let answers = looked.answers.get(&album_key(album)).map_or(&[][..], Vec::as_slice);
        let known = answers.iter().filter_map(|answer| answer.known.as_ref());
        credits.extend(known.filter_map(|known| credited(album, &songs, known)).take(1));
        named.extend(album_in_artist(album, &songs));
        named.extend(cut_album(album, &songs));
        let online = Online::new(&songs, answers, looked);
        // A folder of singles has no one year or genre, and its songs no order.
        let collection = songs.len() > MOST_SONGS || names::key(&album.title).contains("singles");
        if !collection && looked.coverless.contains(&album_key(album)) {
            found.push(no_cover(album, &songs));
        }
        if !collection {
            found.extend(years(album, &songs).map(|mut gap| {
                looked_up(&mut gap, answers, &looked.sites);
                gap
            }));
            if !album.is_compilation() {
                found.extend(agreement(album.id, &songs, Field::Genre).map(|mut gap| {
                    genred(&mut gap, answers, &looked.sites);
                    gap
                }));
            }
            found.extend(numbers(album.id, &songs, &online));
        }
        found.extend(titles(album.id, &songs, &online));
        found.extend(cut_titles(album.id, &songs, &online, &artists));
    }
    found.extend(spellings(library, looked));
    found.retain(|gap| !skipped.contains(&gap.key));
    // What's noticed most first: by its kind, and then by how much it changes.
    let weight = |gap: &Gap| {
        let kind = match gap.kind {
            Kind::NoYear => 5.0,
            Kind::Spellings | Kind::Years | Kind::Artist | Kind::AlbumInArtist | Kind::CutAlbum => {
                4.0
            }
            Kind::NoTitles | Kind::NumberedTitles | Kind::CutTitles => 3.0,
            Kind::Genres => 2.0,
            Kind::NoNumbers => 1.0,
            // One very long song, which shuffle can play.
            Kind::AlbumFile => 4.0,
            // Asked after everything else, at the end.
            Kind::Guests => 0.0,
            // A constellation instead of a cover is plain to see, but asks a lookup to fill.
            Kind::NoCover => 3.0,
        };
        // One that waits for a lookup changes nothing yet.
        kind * (1.0 + (gap.changes.len().max(1) as f64).ln())
    };
    found.sort_by(|a, b| weight(b).total_cmp(&weight(a)).then(a.kind.cmp(&b.kind)));
    for credit in credits.into_iter().filter(|gap| !skipped.contains(&gap.key)) {
        let year =
            found.iter().position(|gap| gap.album == credit.album && gap.kind == Kind::NoYear);
        found.insert(year.map_or(0, |at| at + 1), credit);
    }
    for gap in named.into_iter().filter(|gap| !skipped.contains(&gap.key)) {
        let first = found.iter().position(|other| other.album == gap.album);
        found.insert(first.unwrap_or(found.len()), gap);
    }
    // How guests are written is only a matter of style, so it comes last.
    found.extend(guests(library).filter(|gap| !skipped.contains(&gap.key)));
    found
}

/// How much the whole album in one file can differ from its songs together, which is a fraction
/// of a second where it was measured.
const ALBUM_FILE_WITHIN_MS: u64 = 2_000;

/// Files as long as all the other songs in their folder together, so each the whole album in one,
/// or the whole disc of a set, as a CD ripped with a cue sheet is: 7 of the 8 such files in the
/// collection it's designed against are, to within a second. There have to be at least 3 other
/// songs, so it's no coincidence. Returns where they are among the songs.
fn album_file(album: &Album, songs: &[&Song]) -> Option<(Vec<usize>, Gap)> {
    let mut folders: Vec<(Option<&Path>, Vec<usize>)> = Vec::new();
    for (at, song) in songs.iter().enumerate() {
        let folder = song.path.parent();
        match folders.iter_mut().find(|(other, _)| *other == folder) {
            Some((_, ats)) => ats.push(at),
            None => folders.push((folder, vec![at])),
        }
    }
    let whole: Vec<(usize, usize)> = folders
        .iter()
        .filter(|(_, ats)| ats.len() >= 4)
        .filter_map(|(_, ats)| {
            let length = |at: &usize| songs[*at].tags.duration_ms;
            let longest = *ats.iter().max_by_key(|at| length(at))?;
            let rest: u64 = ats.iter().filter(|at| **at != longest).map(length).sum();
            (rest > ALBUM_FILE_WITHIN_MS && length(&longest).abs_diff(rest) <= ALBUM_FILE_WITHIN_MS)
                .then_some((longest, ats.len() - 1))
        })
        .collect();
    if whole.is_empty() {
        return None;
    }
    let mut evidence: Vec<String> = whole
        .iter()
        .map(|(at, others)| {
            let song = songs[*at];
            let name = song.path.file_name().unwrap_or_default().to_string_lossy();
            format!(
                "\u{201c}{name}\u{201d} is {} long, as long as the other {others} songs in its \
                 folder together.",
                clock(song.tags.duration_ms)
            )
        })
        .collect();
    let (question, left) = match whole.len() {
        1 => (
            "Is this file the whole album in one?",
            "Left out, it\u{2019}s no longer a song in Tycho. The file itself isn\u{2019}t touched.",
        ),
        _ => (
            "Are these files each a whole disc in one?",
            "Left out, they\u{2019}re no longer songs in Tycho. The files themselves aren\u{2019}t \
             touched.",
        ),
    };
    evidence.push(left.to_owned());
    let about: Vec<Change> =
        whole.iter().map(|(at, _)| change(songs[*at], Field::Title, None)).collect();
    Some((
        whole.iter().map(|(at, _)| *at).collect(),
        Gap {
            key: key(Kind::AlbumFile, &album_key(album), &about),
            kind: Kind::AlbumFile,
            album: Some(album.id),
            question: question.to_owned(),
            evidence,
            suggestion: None,
            alternatives: Vec::new(),
            open: false,
            can_look_up: false,
            can_check: None,
            found: Vec::new(),
            changes: Vec::new(),
            all: Vec::new(),
            kept: Vec::new(),
            source: "file",
            leaves_out: whole.iter().map(|(at, _)| songs[*at].path.clone()).collect(),
        },
    ))
}

/// A length as a clock shows it: "1:17:30", or "45:12".
fn clock(ms: u64) -> String {
    let seconds = ms / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// An album whose name was cut off inside brackets, when a song's title or file name has it whole:
/// "DIRECT FEED (04" and a song called "DIRECT FEED (04-02-07)". Its whole name is from where the
/// cut one starts to where the brackets close.
fn cut_album(album: &Album, songs: &[&Song]) -> Option<Gap> {
    let name = album.title.as_str();
    let opened = name.matches('(').count() > name.matches(')').count()
        || name.matches('[').count() > name.matches(']').count();
    if !opened {
        return None;
    }
    let whole_in = |text: &str| -> Option<String> {
        // The same length in bytes either way, so where it starts is the same in both.
        let start = text.to_ascii_lowercase().find(&name.to_ascii_lowercase())?;
        let rest = &text[start..];
        let close = rest[name.len()..].find([')', ']'])? + name.len() + 1;
        Some(rest[..close].to_owned()).filter(|whole| whole.len() > name.len())
    };
    let titles = songs.iter().filter_map(|song| {
        let title = song.tags.title.as_deref()?;
        Some((whole_in(title)?, format!("A song is called \u{201c}{title}\u{201d}.")))
    });
    let files = songs.iter().filter_map(|song| {
        let file = song.path.file_stem()?.to_string_lossy().into_owned();
        Some((whole_in(&file)?, format!("A file is called \u{201c}{file}\u{201d}.")))
    });
    let (whole, because) = titles.chain(files).next()?;
    let changes: Vec<Change> = songs
        .iter()
        .filter(|song| song.tags.album.as_deref() == Some(name))
        .map(|song| change(song, Field::Album, Some(whole.clone())))
        .collect();
    if changes.is_empty() {
        return None;
    }
    let source = if because.starts_with("A file") { "file" } else { "song" };
    let evidence =
        vec![format!("Its name, \u{201c}{name}\u{201d}, stops inside brackets."), because];
    Some(Gap {
        key: key(Kind::CutAlbum, &album_key(album), &changes),
        kind: Kind::CutAlbum,
        album: Some(album.id),
        question: "Was the album\u{2019}s name cut short?".to_owned(),
        evidence,
        suggestion: Some(whole),
        alternatives: Vec::new(),
        open: true,
        can_look_up: false,
        can_check: None,
        leaves_out: Vec::new(),
        found: Vec::new(),
        changes,
        all: Vec::new(),
        kept: Vec::new(),
        source,
    })
}

/// An album whose songs' artist tag is its artist and then its name, or that of the series it's
/// part of: "Revealomatic - No Bull Halfstep" on "Disc A: The Soft Core". Its name goes into the
/// album's, before what it says already.
fn album_in_artist(album: &Album, songs: &[&Song]) -> Option<Gap> {
    let artist = songs.first()?.tags.artist.clone()?;
    if songs.iter().any(|song| song.tags.artist.as_deref() != Some(&artist)) {
        return None;
    }
    let (by, name) = artist.split_once(" - ")?;
    let (by, name) = (by.trim(), name.trim());
    if names::key(by) != album.artist_key
        || name.is_empty()
        || names::key(&album.title).contains(&names::key(name))
    {
        return None;
    }
    let after = format!("{name} - {}", album.title);
    let changes: Vec<Change> =
        songs.iter().map(|song| change(song, Field::Album, Some(after.clone()))).collect();
    let evidence = vec![
        format!(
            "Every song\u{2019}s artist is \u{201c}{artist}\u{201d}: the album\u{2019}s artist, \
             {by}, and then a name the album\u{2019}s title doesn\u{2019}t have."
        ),
        "Fixing who the songs are by would leave that name in no tag.".to_owned(),
    ];
    Some(Gap {
        key: key(Kind::AlbumInArtist, &album_key(album), &changes),
        kind: Kind::AlbumInArtist,
        album: Some(album.id),
        question: format!("Is \u{201c}{name}\u{201d} part of the album\u{2019}s name?"),
        evidence,
        suggestion: Some(after),
        alternatives: Vec::new(),
        open: true,
        can_look_up: false,
        can_check: None,
        leaves_out: Vec::new(),
        found: Vec::new(),
        changes,
        all: Vec::new(),
        kept: Vec::new(),
        source: "artist",
    })
}

/// More songs than an album has, as the daily signal goes by too (core/src/signal.rs).
const MOST_SONGS: usize = 60;
/// How many of the songs that say something have to agree, for Tycho to suggest it.
const AGREEING: f64 = 2.0 / 3.0;

/// A key that changes when what it's about changes.
fn key(kind: Kind, about: &str, changes: &[Change]) -> String {
    let mut hash = DefaultHasher::new();
    for change in changes {
        (&change.path, change.field, &change.before).hash(&mut hash);
    }
    format!("{kind:?}:{about}:{:016x}", hash.finish())
}

fn change(song: &Song, field: Field, after: Option<String>) -> Change {
    Change { song: song.id, path: song.path.clone(), field, before: field.get(&song.tags), after }
}

fn plural(count: usize, one: &str, more: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { more })
}

/// A year from the name of a folder, such as "Album (1993)" or "1993 - Album".
fn year_in(name: &str) -> Option<u16> {
    let digits: Vec<(usize, char)> = name.char_indices().collect();
    for (at, window) in digits.windows(4).enumerate() {
        let text: String = window.iter().map(|(_, c)| c).collect();
        let Ok(year) = text.parse::<u16>() else { continue };
        if !(1900..=2099).contains(&year) {
            continue;
        }
        let before = at.checked_sub(1).map(|i| digits[i].1);
        let after = digits.get(at + 4).map(|(_, c)| *c);
        let apart = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        if apart(before) && apart(after) {
            return Some(year);
        }
    }
    None
}

/// The year of a whole date, such as "07/03/2007", "2007-03-07" or "7.3.2007". With a two-digit
/// year, as in "04-02-07", also the year it would be read the other way round, year first.
fn dated(text: &str) -> Option<(u16, Option<u16>)> {
    text.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '[' | ']' | ',')).find_map(
        |word| {
            let parts: Vec<&str> = word.split(['/', '-', '.']).collect();
            let [a, b, c] = parts[..] else { return None };
            if ![a, b, c]
                .iter()
                .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
            {
                return None;
            }
            let short = |part: &str| part.len() <= 2;
            let full = |year: &str| year.parse().ok().filter(|year| (1900..=2099).contains(year));
            match (a.len(), b.len(), c.len()) {
                (4, _, _) if short(b) && short(c) => Some((full(a)?, None)),
                (_, _, 4) if short(a) && short(b) => Some((full(c)?, None)),
                // Day and month, or month and day, and then the year, as most write it. Only
                // two digits each, so "Mix 1.2.3" isn't a date.
                (2, 2, 2) => {
                    let [a, b, c] = [a, b, c].map(|part| part.parse::<u16>().unwrap_or(0));
                    let day_and_month = |x: u16, y: u16| {
                        (1..=31).contains(&x) && (1..=31).contains(&y) && (x <= 12 || y <= 12)
                    };
                    let last = day_and_month(a, b).then(|| century(c));
                    let first =
                        ((1..=12).contains(&b) && (1..=31).contains(&c)).then(|| century(a));
                    match (last, first) {
                        (Some(last), first) => Some((last, first.filter(|first| *first != last))),
                        (None, Some(first)) => Some((first, None)),
                        (None, None) => None,
                    }
                }
                _ => None,
            }
        },
    )
}

/// A two-digit year: up to 30 in this century, and the rest in the last.
fn century(year: u16) -> u16 {
    if year <= 30 { 2000 + year } else { 1900 + year }
}

/// The folders an album's songs are in, and the ones above those, which a disc set has.
fn folders<'a>(songs: &[&'a Song]) -> Vec<&'a Path> {
    let mut seen = Vec::new();
    for song in songs {
        let folder = song.path.parent();
        for folder in [folder, folder.and_then(Path::parent)].into_iter().flatten() {
            if !seen.contains(&folder) {
                seen.push(folder);
            }
        }
    }
    seen
}

/// No year at all, or songs that disagree on it.
fn years(album: &Album, songs: &[&Song]) -> Option<Gap> {
    let known: Vec<u16> = songs.iter().filter_map(|song| song.tags.year).collect();
    if known.is_empty() {
        // Its folders first, then its title, then the names of its files.
        let folders = folders(songs).into_iter().filter_map(|folder| {
            let name = folder.file_name()?.to_string_lossy().into_owned();
            let because = format!("Its folder is called \u{201c}{name}\u{201d}.");
            Some((name, because))
        });
        let title = album.title.clone();
        let titled = [(title.clone(), format!("Its title is \u{201c}{title}\u{201d}."))];
        let files = songs.iter().filter_map(|song| {
            let name = song.path.file_stem()?.to_string_lossy().into_owned();
            let because = format!("A file is called \u{201c}{name}\u{201d}.");
            Some((name, because))
        });
        let found = folders
            .chain(titled)
            .chain(files)
            .find_map(|(name, because)| Some((year_in(&name)?, because)));
        // A song can be called "1999", so only a whole date in its title, as a recorded mix has.
        let mut other = None;
        let found = found.or_else(|| {
            songs.iter().find_map(|song| {
                let title = song.tags.title.as_deref()?;
                let because = format!("A song is called \u{201c}{title}\u{201d}.");
                let (year, read_otherwise) = dated(title)?;
                other = read_otherwise;
                Some((year, because))
            })
        });
        let source = match &found {
            Some((_, because)) if because.starts_with("Its folder") => "folder",
            Some((_, because)) if because.starts_with("Its title") => "title",
            Some((_, because)) if because.starts_with("A song") => "song",
            Some(_) => "file",
            None => "none",
        };
        let (suggestion, mut evidence) = match &found {
            Some((year, because)) => (
                Some(year.to_string()),
                vec!["No song on it has a year.".to_owned(), because.clone()],
            ),
            None => (
                None,
                vec![
                    "No song on it has a year, and nothing in its folders or files says when it \
                     came out."
                        .to_owned(),
                ],
            ),
        };
        if let (Some((year, _)), Some(other)) = (&found, other) {
            evidence.push(format!(
                "Its year has two digits, so it\u{2019}s {year} if the day or month comes first, \
                 or {other} if the year does."
            ));
        }
        let after = suggestion.clone();
        let changes: Vec<Change> =
            songs.iter().map(|song| change(song, Field::Year, after.clone())).collect();
        let can_look_up = suggestion.is_none();
        return Some(Gap {
            key: key(Kind::NoYear, &album.id.to_string(), &changes),
            kind: Kind::NoYear,
            album: Some(album.id),
            question: "When did this album come out?".to_owned(),
            evidence,
            suggestion,
            alternatives: other.map(|other| other.to_string()).into_iter().collect(),
            open: true,
            can_look_up,
            can_check: None,
            leaves_out: Vec::new(),
            found: Vec::new(),
            changes,
            all: Vec::new(),
            kept: Vec::new(),
            source,
        });
    }
    agreement(album.id, songs, Field::Year)
}

/// Songs of an album that disagree on a tag, or leave it out while others have it.
fn agreement(album: i64, songs: &[&Song], field: Field) -> Option<Gap> {
    let values: Vec<Option<String>> = songs.iter().map(|song| field.get(&song.tags)).collect();
    let mut counts: Vec<(String, usize)> = Vec::new();
    for value in values.iter().flatten() {
        match counts.iter_mut().find(|(known, _)| names::key(known) == names::key(value)) {
            Some((_, times)) => *times += 1,
            None => counts.push((value.clone(), 1)),
        }
    }
    let missing = values.iter().filter(|value| value.is_none()).count();
    // Spellings of one value, such as "Hip-Hop" and "Hip Hop", don't count as disagreeing.
    if counts.is_empty() || (counts.len() < 2 && missing == 0) {
        return None;
    }
    // The most common one, and of those the first, if most of those that say something agree.
    let most = counts.iter().max_by_key(|(_, times)| *times)?.1;
    let (best, times) = counts.iter().find(|(_, times)| *times == most)?.clone();
    let known = songs.len() - missing;
    if (times as f64) < known as f64 * AGREEING {
        return None;
    }
    let all: Vec<Change> =
        songs.iter().map(|song| change(song, field, Some(best.clone()))).collect();
    let changes: Vec<Change> =
        all.iter().filter(|change| change.before != change.after).cloned().collect();
    let mut evidence: Vec<String> = counts
        .iter()
        .map(|(value, times)| format!("{} {value}.", plural(*times, "song says", "songs say")))
        .collect();
    if missing > 0 {
        evidence.push(format!("{} {}.", plural(missing, "song has", "songs have"), "none"));
    }
    if known * 2 < songs.len() {
        evidence.push("Most songs say nothing, so this is a guess.".to_owned());
    }
    let mut alternatives: Vec<String> =
        counts.iter().map(|(value, _)| value.clone()).filter(|value| *value != best).collect();
    // How someone named the folder can say more than the tags.
    if field == Field::Year
        && let Some((year, folder)) = folders(songs).into_iter().find_map(|folder| {
            let name = folder.file_name()?.to_string_lossy().into_owned();
            Some((year_in(&name)?.to_string(), name))
        })
    {
        evidence.push(format!("Its folder, \u{201c}{folder}\u{201d}, says {year}."));
        if year != best && !alternatives.contains(&year) {
            alternatives.insert(0, year);
        }
    }
    let (kind, question) = match field {
        Field::Year => (Kind::Years, "When did this album come out?"),
        _ => (Kind::Genres, "Which genre is this album?"),
    };
    Some(Gap {
        key: key(kind, &album.to_string(), &changes),
        kind,
        album: Some(album),
        question: question.to_owned(),
        evidence,
        suggestion: Some(best),
        alternatives,
        open: true,
        // When the songs disagree, when it came out or what it's filed under settles it.
        can_look_up: true,
        can_check: None,
        leaves_out: Vec::new(),
        found: Vec::new(),
        changes,
        all,
        kept: Vec::new(),
        source: "album",
    })
}

/// A track number, if there is one, and a title.
type Numbered = (Option<u32>, String);

/// A file name without its track number and extension: "03 - Title.mp3" is "Title".
fn from_file(path: &Path) -> Option<Numbered> {
    let stem = path.file_stem()?.to_string_lossy().replace('_', " ");
    let (number, rest) = numbered(&stem).unwrap_or((None, stem.trim().to_owned()));
    Some((number, rest)).filter(|(_, rest)| !rest.is_empty())
}

/// A title from a song's file name, without the artist if it starts with them: on compilations,
/// files are often called "03 - Artist - Title.mp3".
fn title_from_file(song: &Song) -> Option<String> {
    let (_, title) = from_file(&song.path)?;
    let artist = song.tags.artist.as_deref().map(names::key);
    if let Some((start, rest)) = title.split_once(" - ")
        && artist.is_some_and(|artist| !artist.is_empty() && artist == names::key(start))
    {
        return Some(rest.trim().to_owned());
    }
    Some(title)
}

/// "03 - Title", "03. Title" or "03 Title", as the number and the title.
fn numbered(text: &str) -> Option<Numbered> {
    let digits = text.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits > 3 {
        return None;
    }
    let number: u32 = text[..digits].parse().ok()?;
    let rest = &text[digits..];
    let rest = rest.trim_start_matches([' ', '-', '.', '_', ')']);
    // Something has to come between, or "1979" would be a number and a title.
    if rest.len() == text.len() - digits || rest.is_empty() {
        return None;
    }
    Some((Some(number), rest.trim().to_owned()))
}

/// A gap where each song gets a value of its own, which `changes` has. `about` is what its key is
/// made of, which stays the same whatever is suggested.
struct PerSong {
    kind: Kind,
    question: &'static str,
    evidence: Vec<String>,
    about: Vec<Change>,
    changes: Vec<Change>,
    can_look_up: bool,
    source: &'static str,
}

impl PerSong {
    /// Only once something suggests what goes there. Nothing is looked up for a question that
    /// isn't asked.
    fn gap(self, album: i64) -> Option<Gap> {
        (!self.changes.is_empty()).then(|| self.asked(album))
    }

    /// Even before anything suggests what goes there.
    fn asked(self, album: i64) -> Gap {
        Gap {
            key: key(self.kind, &album.to_string(), &self.about),
            kind: self.kind,
            album: Some(album),
            question: self.question.to_owned(),
            evidence: self.evidence,
            suggestion: None,
            alternatives: Vec::new(),
            open: false,
            can_look_up: self.can_look_up,
            can_check: None,
            leaves_out: Vec::new(),
            found: Vec::new(),
            changes: self.changes,
            all: Vec::new(),
            kept: Vec::new(),
            source: self.source,
        }
    }
}

/// A title from a track list, and on a compilation its artist too, for a song whose artist tag
/// says nothing about who it's by.
fn from_listed(song: &Song, listed: &Listed, into: &mut Vec<Change>) {
    into.push(change(song, Field::Title, Some(listed.title.clone())));
    let says_nothing =
        song.tags.artist.as_deref().is_none_or(|artist| {
            ["variousartists", "various", "va"].contains(&&*names::key(artist))
        });
    let is_someone = !["variousartists", "various"].contains(&&*names::key(&listed.artist));
    if says_nothing && is_someone && !listed.artist.is_empty() {
        into.push(change(song, Field::Artist, Some(listed.artist.clone())));
    }
}

/// Who each untitled song is by and what it's called, where their file names say both, as on a
/// mix of many artists: "01 L.D - Clock Watching.mp3". Only when most of them read that way, and
/// name at least two artists, as "Artist - Title" by one artist is that artist's album.
fn credited_in_files(songs: &[&Song], untitled: &[usize]) -> Vec<Option<(String, String)>> {
    let mut credited: Vec<Option<(String, String)>> = vec![None; songs.len()];
    for &at in untitled {
        let Some((_, name)) = from_file(&songs[at].path) else { continue };
        let Some((artist, title)) = name.split_once(" - ") else { continue };
        let (artist, title) = (artist.trim(), title.trim());
        if !artist.is_empty() && !title.is_empty() {
            credited[at] = Some((artist.to_owned(), title.to_owned()));
        }
    }
    let split = credited.iter().flatten().count();
    let artists: HashSet<String> =
        credited.iter().flatten().map(|(artist, _)| names::key(artist)).collect();
    if split * 2 < untitled.len() || artists.len() < 2 {
        return vec![None; songs.len()];
    }
    credited
}

/// Songs without titles, which show their file names, or titles that start with their number.
/// Their album's track list says best what they're called, and their files otherwise.
fn titles(album: i64, songs: &[&Song], online: &Online) -> Option<Gap> {
    let untitled: Vec<usize> =
        (0..songs.len()).filter(|at| songs[*at].tags.title.is_none()).collect();
    if !untitled.is_empty() {
        let credited = credited_in_files(songs, &untitled);
        let mut changes = Vec::new();
        let mut listed = 0;
        for &at in &untitled {
            let song = songs[at];
            if let Some(entry) = online.listing[at] {
                from_listed(song, entry, &mut changes);
                listed += 1;
            } else if let Some((artist, title)) = &credited[at] {
                changes.push(change(song, Field::Title, Some(title.clone())));
                if song.tags.artist.as_deref() != Some(artist.as_str()) {
                    changes.push(change(song, Field::Artist, Some(artist.clone())));
                }
            } else if let Some(title) = title_from_file(song) {
                changes.push(change(song, Field::Title, Some(title)));
            }
        }
        // As it was before track lists, so what was skipped stays skipped.
        let filed: Vec<usize> =
            untitled.iter().copied().filter(|at| title_from_file(songs[*at]).is_some()).collect();
        let about = (if filed.is_empty() { &untitled } else { &filed })
            .iter()
            .map(|at| change(songs[*at], Field::Title, None))
            .collect();
        let mut evidence = vec![format!(
            "{} no title, so {} file {} {}, with the track number.",
            plural(untitled.len(), "song has", "songs have"),
            if untitled.len() == 1 { "its" } else { "their" },
            if untitled.len() == 1 { "name" } else { "names" },
            if untitled.len() == 1 { "shows" } else { "show" },
        )];
        let by_file = credited.iter().flatten().count();
        if by_file > 0 && listed < by_file {
            let artists: HashSet<String> =
                credited.iter().flatten().map(|(artist, _)| names::key(artist)).collect();
            evidence.push(format!(
                "Their file names say who each is by, {} in all, as on a mix.",
                plural(artists.len(), "artist", "artists")
            ));
        }
        evidence.extend(online.says(listed, untitled.len()));
        return PerSong {
            kind: Kind::NoTitles,
            // What changes besides titles is in the question, so taking it is agreeing to that.
            question: match (listed > 0, changes.iter().any(|c| c.field == Field::Artist)) {
                (true, true) => {
                    "Should these songs take their titles and artists from the album's track list?"
                }
                (true, false) => "Should these songs be named as the album lists them?",
                (false, true) => {
                    "Should these songs take their titles and artists from their files?"
                }
                (false, false) => "Should these songs be named after their files?",
            },
            evidence,
            about,
            can_look_up: listed < untitled.len() && online.can_ask,
            changes,
            source: if listed > 0 { online.source() } else { "file" },
        }
        .gap(album);
    }

    // Only when most of the album does it, and the numbers agree, so "99 Problems" stays.
    let parts: Vec<Option<Numbered>> =
        songs.iter().map(|song| song.tags.title.as_deref().and_then(numbered)).collect();
    let with: Vec<usize> = (0..songs.len()).filter(|at| parts[*at].is_some()).collect();
    if songs.len() < 3 || with.len() * 5 < songs.len() * 4 {
        return None;
    }
    let agrees = with.iter().all(|at| {
        let number = parts[*at].as_ref().and_then(|(number, _)| *number);
        songs[*at].tags.number.is_none() || songs[*at].tags.number == number
    });
    if !agrees {
        return None;
    }
    let mut changes = Vec::new();
    let mut listed = 0;
    for &at in &with {
        let (song, Some((number, title))) = (songs[at], &parts[at]) else { continue };
        let entry = online.listing[at];
        match entry {
            Some(entry) => {
                changes.push(change(song, Field::Title, Some(entry.title.clone())));
                listed += 1;
            }
            None => changes.push(change(song, Field::Title, Some(title.clone()))),
        }
        if song.tags.number.is_none() {
            let number = entry.map(|entry| entry.number).or(*number);
            changes.push(change(song, Field::Number, number.map(|n| n.to_string())));
        }
    }
    // As it was before track lists, so what was skipped stays skipped.
    let about = with
        .iter()
        .flat_map(|at| {
            let song = songs[*at];
            let number = song.tags.number.is_none().then(|| change(song, Field::Number, None));
            [Some(change(song, Field::Title, None)), number].into_iter().flatten()
        })
        .collect();
    let mut evidence =
        vec![format!("{} of {} titles start with their track number.", with.len(), songs.len())];
    evidence.extend(online.says(listed, with.len()));
    PerSong {
        kind: Kind::NumberedTitles,
        question: "Should the track numbers come off these titles?",
        evidence,
        about,
        changes,
        can_look_up: listed < with.len() && online.can_ask,
        source: if listed > 0 { online.source() } else { "title" },
    }
    .gap(album)
}

/// Titles that the oldest kind of tag cut off at 30 characters: one that ends inside brackets, or
/// a few of that length on one album. What follows comes from the track list, or from the file
/// name if that has it.
fn cut_titles(album: i64, songs: &[&Song], online: &Online, artists: &[String]) -> Option<Gap> {
    // One that ends with its brackets closed is whole: "Burn It Down (Tom Swoon Remix)".
    let long: Vec<usize> = (0..songs.len())
        .filter(|at| {
            songs[*at]
                .tags
                .title
                .as_deref()
                .is_some_and(|t| track_list::is_cut_length(t) && !t.ends_with([')', ']']))
        })
        .collect();
    // One that ends inside brackets was cut for sure, and asked about even before anything says
    // how it goes on. A few of that length on one album are only asked about once their file
    // names say.
    let opened =
        long.iter().any(|at| songs[*at].tags.title.as_deref().is_some_and(track_list::is_open));
    if !opened && long.len() < 2 {
        return None;
    }
    let mut changes = Vec::new();
    let (mut listed, mut filed, mut renamed, mut finished, mut stripped) = (0, 0, 0, 0, 0);
    // Whatever it's made whole from, its guests are written the usual way.
    let retitled = |song: &Song, title: String| {
        change(song, Field::Title, Some(track_list::with_feat(&title)))
    };
    for &at in &long {
        let song = songs[at];
        let Some(title) = song.tags.title.as_deref() else { continue };
        let entry = online.listing[at];
        // The whole title, or else the site's own for the song, or else the title without the
        // brackets it was cut inside, as half a guest's name says nothing.
        if let Some(whole) = entry.and_then(|entry| entry.whole(title)) {
            changes.push(retitled(song, whole));
            listed += 1;
        } else if let Some(whole) =
            title_from_file(song).filter(|whole| track_list::is_cut(title, whole))
        {
            changes.push(retitled(song, whole));
            filed += 1;
        } else if let Some(theirs) = entry.and_then(|entry| entry.instead(title)) {
            changes.push(retitled(song, theirs));
            renamed += 1;
        } else if let Some(guested) = with_guests_finished(title, artists) {
            changes.push(retitled(song, guested));
            finished += 1;
        } else if let Some(kept) = track_list::without_cut(title) {
            changes.push(retitled(song, kept));
            stripped += 1;
        }
    }
    let mut evidence = vec![format!(
        "{} at 30 characters, where old tags cut titles off.",
        plural(long.len(), "title stops", "titles stop")
    )];
    if filed > 0 {
        evidence.push(format!(
            "{} the rest.",
            if filed == 1 { "A file name has" } else { "Their file names have" }
        ));
    }
    evidence.extend(online.says(listed, long.len()).map(|says| {
        says.replace("lists them.", "lists them whole.").replace("lists it.", "lists it whole.")
    }));
    if let Some(site) = online.site.filter(|_| renamed > 0) {
        evidence.push(format!(
            "{} has its own {} for {}.",
            site.name(),
            if renamed == 1 { "title" } else { "titles" },
            if long.len() == 1 { "it".to_owned() } else { format!("{renamed} of them") }
        ));
    }
    if changes.is_empty() && !opened {
        return None;
    }
    let can_look_up = listed + filed < long.len() && online.can_ask;
    if finished > 0 {
        evidence.push(match finished {
            1 => "1 was cut inside a guest\u{2019}s name, which an artist in your library \
                  completes."
                .to_owned(),
            _ => format!(
                "{finished} were cut inside guests\u{2019} names, which artists in your library \
                 complete."
            ),
        });
    }
    if stripped > 0 {
        let titles = plural(stripped, "title", "titles");
        let brackets = match stripped {
            1 => "its cut-off bracket comes off",
            _ => "their cut-off brackets come off",
        };
        evidence.push(if can_look_up {
            format!("Unless a lookup finds the rest of {titles}, {brackets}.")
        } else {
            format!("Nothing has the rest of {titles}, so {brackets}.")
        });
    } else if changes.is_empty() && !can_look_up {
        evidence.push("Nothing that was asked online lists them whole.".to_owned());
    }
    let about = long.iter().map(|at| change(songs[*at], Field::Title, None)).collect();
    let gap = PerSong {
        kind: Kind::CutTitles,
        question: "Were these titles cut short?",
        evidence,
        about,
        can_look_up,
        changes,
        source: match (listed + renamed, filed) {
            (1.., _) => online.source(),
            (0, 1..) => "file",
            _ => "title",
        },
    };
    Some(gap.asked(album))
}

/// An album without a cover. What the sites have is looked for, and picked from, in the window,
/// so the question has nothing to take until then.
fn no_cover(album: &Album, songs: &[&Song]) -> Gap {
    let about: Vec<Change> = songs.iter().map(|song| change(song, Field::Cover, None)).collect();
    Gap {
        key: key(Kind::NoCover, &album_key(album), &about),
        kind: Kind::NoCover,
        album: Some(album.id),
        question: "Which cover should this album have?".to_owned(),
        evidence: vec![
            "It has no cover, in its files or next to them, so it shows a constellation."
                .to_owned(),
        ],
        suggestion: None,
        alternatives: Vec::new(),
        open: false,
        can_look_up: false,
        can_check: None,
        found: Vec::new(),
        changes: Vec::new(),
        all: Vec::new(),
        kept: Vec::new(),
        source: "album",
        leaves_out: Vec::new(),
    }
}

/// Every title in the library that writes its guests another way than "Song (feat. Someone)", in
/// one question, as it's a matter of style that's the same for every album.
fn guests(library: &Library) -> Option<Gap> {
    let (mut changes, mut usual) = (Vec::new(), 0);
    let mut albums = HashSet::new();
    for album in library.albums() {
        for song in library.songs_of(album) {
            let Some(title) = song.tags.title.as_deref() else { continue };
            match track_list::usual_guests(title) {
                Some(written) => {
                    changes.push(change(song, Field::Title, Some(written)));
                    albums.insert(album.id);
                }
                None if title.contains("(feat. ") || title.contains("[feat. ") => usual += 1,
                None => {}
            }
        }
    }
    if changes.is_empty() {
        return None;
    }
    let mut evidence = vec![format!(
        "{} on {} {} their guests another way than \u{201c}Song (feat. Someone)\u{201d}.",
        plural(changes.len(), "title", "titles"),
        plural(albums.len(), "album", "albums"),
        if changes.len() == 1 { "writes" } else { "write" },
    )];
    if usual > 0 {
        evidence.push(format!(
            "{} {} them that way already, as most sites and players do.",
            plural(usual, "title", "titles"),
            if usual == 1 { "writes" } else { "write" },
        ));
    }
    Some(Gap {
        key: key(Kind::Guests, "library", &changes),
        kind: Kind::Guests,
        album: None,
        question: "Should guests be written the usual way?".to_owned(),
        evidence,
        suggestion: None,
        alternatives: Vec::new(),
        open: false,
        can_look_up: false,
        can_check: None,
        found: Vec::new(),
        changes,
        all: Vec::new(),
        kept: Vec::new(),
        source: "title",
        leaves_out: Vec::new(),
    })
}

/// Everyone the library has songs by, as their tags spell them, each once.
fn artists_of(library: &Library) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut artists = Vec::new();
    for album in library.albums() {
        for song in library.songs_of(album) {
            for name in [&song.tags.artist, &song.tags.album_artist].into_iter().flatten() {
                if seen.insert(names::key(name)) {
                    artists.push(name.clone());
                }
            }
        }
    }
    artists
}

/// A title cut inside the names of its guests, with the last finished by the one artist in the
/// library whose name it's the start of, and written the usual way: "Supermodel Ft. (Ghostface
/// Kill" is "Supermodel (feat. Ghostface Killah)", where the library has songs by Ghostface
/// Killah. A guest's name that's whole stays: "NYC Everything Ft. (Method Man" is "NYC
/// Everything (feat. Method Man)". What follows the cut is lost, so more guests than these may
/// have been there.
fn with_guests_finished(title: &str, artists: &[String]) -> Option<String> {
    let at = title.rfind(['(', '['])?;
    if title[at..].contains([')', ']']) {
        return None;
    }
    let inside = title[at + 1..].trim();
    let start = &title[..at];
    // Its guests follow a "feat." inside the brackets, or one just before them.
    let lower = inside.to_lowercase();
    let word =
        ["featuring ", "feat. ", "feat ", "ft. ", "ft "].into_iter().find(|w| lower.starts_with(w));
    let (start, guests) = match word {
        Some(word) => (start.trim_end(), inside[word.len()..].trim()),
        None if track_list::unfeatured(start) != start.trim_end() => {
            (track_list::unfeatured(start), inside)
        }
        None => return None,
    };
    let joined = guests.replace(" and ", " & ").replace(", ", " & ");
    let mut them: Vec<&str> = joined.split(" & ").map(str::trim).collect();
    // Cut just after "and" or "&", the last guest is gone altogether.
    let last = them.pop()?;
    let last = last.trim_end_matches(" and").trim_end_matches([' ', '&', ',']);
    let key = names::key(last);
    if key.len() < 3 {
        return None;
    }
    let exact = artists.iter().find(|artist| names::key(artist) == key);
    let started: Vec<&String> =
        artists.iter().filter(|artist| names::key(artist).starts_with(&key)).collect();
    let finished = match (exact, started.as_slice()) {
        (Some(artist), _) => artist.as_str(),
        (None, [artist]) => artist.as_str(),
        _ => return None,
    };
    them.push(finished);
    let guests = match them.as_slice() {
        [one] => (*one).to_owned(),
        [most @ .., last] => format!("{} & {last}", most.join(", ")),
        [] => return None,
    };
    Some(format!("{start} (feat. {guests})"))
}

/// Songs without a track number, which their album's track list or their file names have.
fn numbers(album: i64, songs: &[&Song], online: &Online) -> Option<Gap> {
    let numberless: Vec<usize> =
        (0..songs.len()).filter(|at| songs[*at].tags.number.is_none()).collect();
    if numberless.is_empty() {
        return None;
    }
    let mut changes = Vec::new();
    let (mut listed, mut filed) = (0, 0);
    for &at in &numberless {
        let song = songs[at];
        let from_file = from_file(&song.path).and_then(|(number, _)| number);
        let number = match online.listing[at] {
            Some(entry) => {
                listed += 1;
                Some(entry.number)
            }
            None => from_file.filter(|n| (1..100).contains(n)).inspect(|_| filed += 1),
        };
        if let Some(number) = number {
            changes.push(change(song, Field::Number, Some(number.to_string())));
        }
    }
    let mut evidence =
        vec![format!("{} no track number.", plural(numberless.len(), "song has", "songs have"))];
    if filed > 0 {
        evidence
            .push(format!("{} with one.", plural(filed, "file name starts", "file names start")));
    }
    evidence
        .extend(online.says(listed, numberless.len()).map(|says| says.replace("lists", "places")));
    // As it was before track lists, those with a number in their file names, so what was skipped
    // stays skipped.
    let in_files: Vec<usize> = numberless
        .iter()
        .copied()
        .filter(|at| {
            from_file(&songs[*at].path).and_then(|(n, _)| n).is_some_and(|n| (1..100).contains(&n))
        })
        .collect();
    let about = (if in_files.is_empty() { &numberless } else { &in_files })
        .iter()
        .map(|at| change(songs[*at], Field::Number, None))
        .collect();
    PerSong {
        kind: Kind::NoNumbers,
        question: if listed > 0 {
            "Should these songs take their places from the album's track list?"
        } else {
            "Should these songs take their track numbers from their files?"
        },
        evidence,
        about,
        can_look_up: listed + filed < numberless.len() && online.can_ask,
        changes,
        source: if listed > 0 { online.source() } else { "file" },
    }
    .gap(album)
}

/// How untidy a name looks: punctuation at its ends, or a long word without a capital.
fn untidy(name: &str) -> u8 {
    let ends = name.starts_with(|c: char| !c.is_alphanumeric())
        || name.ends_with(|c: char| !c.is_alphanumeric() && !matches!(c, ')' | ']' | '.' | '!'));
    let lower = name
        .split_whitespace()
        .any(|word| word.chars().count() > 3 && word.starts_with(char::is_lowercase));
    u8::from(ends) + u8::from(lower)
}

/// Artists spelled more than one way, in either of the two artist tags.
fn spellings(library: &Library, looked: &Looked) -> Vec<Gap> {
    let mut by_key = HashMap::<String, Vec<(String, &Song, Field)>>::new();
    for album in library.albums() {
        for song in library.songs_of(album) {
            for field in [Field::Artist, Field::AlbumArtist] {
                if let Some(name) = field.get(&song.tags) {
                    by_key.entry(names::key(&name)).or_default().push((name, song, field));
                }
            }
        }
    }
    let mut keys: Vec<&String> = by_key.keys().collect();
    keys.sort();
    let mut found = Vec::new();
    for key_of in keys {
        let uses = &by_key[key_of];
        let mut counts: Vec<(&str, usize)> = Vec::new();
        for (name, _, _) in uses {
            match counts.iter_mut().find(|(known, _)| known == name) {
                Some((_, times)) => *times += 1,
                None => counts.push((name, 1)),
            }
        }
        if counts.len() < 2 || key_of.is_empty() {
            continue;
        }
        // The most common, unless it looks untidy and another doesn't.
        counts.sort_by(|a, b| untidy(a.0).cmp(&untidy(b.0)).then(b.1.cmp(&a.1)).then(a.0.cmp(b.0)));
        let best = counts[0].0.to_owned();
        let all: Vec<Change> =
            uses.iter().map(|(_, song, field)| change(song, *field, Some(best.clone()))).collect();
        let changes: Vec<Change> =
            all.iter().filter(|change| change.before != change.after).cloned().collect();
        let evidence = counts
            .iter()
            .map(|(name, times)| {
                format!("\u{201c}{name}\u{201d} on {}.", plural(*times, "tag", "tags"))
            })
            .collect();
        found.push(Gap {
            key: key(Kind::Spellings, key_of, &changes),
            kind: Kind::Spellings,
            album: None,
            question: "How should this artist be spelled?".to_owned(),
            evidence,
            alternatives: counts.iter().skip(1).map(|(name, _)| (*name).to_owned()).collect(),
            suggestion: Some(best),
            open: true,
            can_look_up: !looked.sites.is_empty(),
            can_check: None,
            leaves_out: Vec::new(),
            found: Vec::new(),
            changes,
            all,
            kept: Vec::new(),
            source: "artist",
        });
        let answers = looked.answers.get(&artist_key(key_of)).map_or(&[][..], Vec::as_slice);
        if let Some(gap) = found.last_mut() {
            spelled(gap, answers, &looked.sites);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each is "folder/file | artist | album | year | title", and an empty part is none.
    /// "path | artist | album | year | title | genre", with as many parts as it needs.
    fn song(id: i64, text: &str) -> Song {
        let parts: Vec<&str> = text.split('|').map(str::trim).collect();
        let some = |text: &str| Some(text.to_owned()).filter(|text| !text.is_empty());
        Song {
            id,
            track: id + 100,
            path: parts[0].into(),
            tags: Tags {
                artist: some(parts[1]),
                album: some(parts[2]),
                year: parts[3].parse().ok(),
                title: some(parts[4]),
                genre: parts.get(5).and_then(|genre| some(genre)),
                ..Tags::default()
            },
            heard: 0,
            last_heard: None,
            resting_until: None,
            retired: false,
        }
    }

    fn library(songs: &[&str]) -> Library {
        Library::new((1..).zip(songs).map(|(id, text)| song(id, text)).collect())
    }

    fn found(songs: &[&str]) -> Vec<(Kind, Option<String>, usize)> {
        let gaps = gaps(&library(songs), &HashSet::new(), &Looked::default());
        gaps.into_iter().map(|gap| (gap.kind, gap.suggestion, gap.changes.len())).collect()
    }

    #[test]
    fn a_year_can_come_from_the_folder() {
        let songs =
            ["Album (1993)/a.mp3 | A | Album | | a", "Album (1993)/b.mp3 | A | Album | | b"];
        assert_eq!(found(&songs), [(Kind::NoYear, Some("1993".into()), 2)]);
        assert_eq!(year_in("1993 - Album"), Some(1993));
        assert_eq!(year_in("Album 19934"), None);
        assert_eq!(year_in("Album"), None);
    }

    #[test]
    fn most_songs_decide_the_year() {
        let songs = [
            "x/a.mp3 | A | Album | 1993 | a",
            "x/b.mp3 | A | Album | 1993 | b",
            "x/c.mp3 | A | Album | 2004 | c",
            "x/d.mp3 | A | Album |      | d",
        ];
        assert_eq!(found(&songs), [(Kind::Years, Some("1993".into()), 2)]);
    }

    #[test]
    fn the_folder_has_a_say_in_the_year() {
        let songs = [
            "(2003) Album/a.mp3 | A | Album | 2006 | a",
            "(2003) Album/b.mp3 | A | Album | 2006 | b",
            "(2003) Album/c.mp3 | A | Album | 2003 | c",
        ];
        let gap = gaps(&library(&songs), &HashSet::new(), &Looked::default()).remove(0);
        assert_eq!(gap.suggestion.as_deref(), Some("2006"));
        assert_eq!(gap.alternatives, ["2003"]);
        assert!(gap.evidence.iter().any(|line| line.contains("folder")), "{:?}", gap.evidence);
    }

    #[test]
    fn an_artist_takes_the_most_common_spelling() {
        let songs = [
            "x/a.mp3 | The Prodigy | X | 1997 | a",
            "x/b.mp3 | The Prodigy | X | 1997 | b",
            "y/c.mp3 | Prodigy     | Y | 1992 | c",
        ];
        assert_eq!(found(&songs), [(Kind::Spellings, Some("The Prodigy".into()), 1)]);
    }

    #[test]
    fn a_tidy_spelling_wins_a_close_call() {
        let songs = [
            "x/a.mp3 | Steve angello | X | 2009 | a",
            "x/b.mp3 | Steve angello | X | 2009 | b",
            "y/c.mp3 | Steve Angello | Y | 2010 | c",
        ];
        assert_eq!(found(&songs), [(Kind::Spellings, Some("Steve Angello".into()), 2)]);
        assert_eq!(untidy("Children of Bodom"), 0);
        assert_eq!(untidy("Swedish House Mafia;"), 1);
    }

    #[test]
    fn a_collection_isnt_asked_for_one_year() {
        let songs = [
            "x/a.mp3 | A | Singles | 1999 | a",
            "x/b.mp3 | B | Singles | 2004 | b",
            "x/c.mp3 | C | Singles | 2004 | c",
        ];
        assert!(found(&songs).is_empty());
        let spread = [
            "x/a.mp3 | A | EP-LP | 1981 | a",
            "x/b.mp3 | A | EP-LP | 1982 | b",
            "x/c.mp3 | A | EP-LP | 1983 | c",
        ];
        assert!(found(&spread).is_empty());
    }

    #[test]
    fn numbers_come_off_titles_only_when_the_album_does_it() {
        let tracks = [
            "x/a.mp3 | A | X | 2000 | 01 - One",
            "x/b.mp3 | A | X | 2000 | 02 - Two",
            "x/c.mp3 | A | X | 2000 | 03 Three",
        ];
        let gaps = gaps(&library(&tracks), &HashSet::new(), &Looked::default());
        let titles: Vec<_> = gaps[0].changes.iter().filter(|c| c.field == Field::Title).collect();
        assert_eq!(titles[0].after.as_deref(), Some("One"));
        assert_eq!(titles[2].after.as_deref(), Some("Three"));

        let one = ["x/a.mp3 | A | X | 2000 | 99 Problems", "x/b.mp3 | A | X | 2000 | Other"];
        assert!(found(&one).is_empty());
        assert_eq!(numbered("1979"), None);
    }

    #[test]
    fn a_missing_title_comes_from_the_file() {
        let songs = ["x/03 - Song_Name.mp3 | A | X | 2000 |"];
        // And its number, too.
        assert_eq!(found(&songs), [(Kind::NoTitles, None, 1), (Kind::NoNumbers, None, 1)]);
        let gaps = gaps(&library(&songs), &HashSet::new(), &Looked::default());
        assert_eq!(gaps[0].changes[0].after.as_deref(), Some("Song Name"));
    }

    #[test]
    fn a_skipped_gap_stays_skipped_until_its_tags_change() {
        let songs = ["Album (1993)/a.mp3 | A | Album | | a"];
        let gap = gaps(&library(&songs), &HashSet::new(), &Looked::default()).remove(0);
        let skipped = HashSet::from([gap.key]);
        assert!(gaps(&library(&songs), &skipped, &Looked::default()).is_empty());
        let other =
            ["Album (1993)/a.mp3 | A | Album | | b", "Album (1993)/b.mp3 | A | Album | | a"];
        assert_eq!(gaps(&library(&other), &skipped, &Looked::default()).len(), 1);
    }

    #[test]
    fn a_whole_date_in_a_song_title_is_its_year() {
        let songs = ["x/mix.mp3 | Audio1 | Primary Element | | Primary Element 07/03/2007"];
        assert_eq!(found(&songs), [(Kind::NoYear, Some("2007".into()), 1)]);
        assert_eq!(dated("Live (2007-03-07)"), Some((2007, None)));
        assert_eq!(dated("Mix 7.3.2007"), Some((2007, None)));
        // A song called "1999" says nothing about when its album came out.
        assert_eq!(dated("1999"), None);
        assert_eq!(dated("Remix 2/3"), None);
        assert_eq!(dated("Live 12-2007"), None);
        assert_eq!(dated("Mix 1.2.3"), None);
        // Two digits for the year: most likely last, but it could be first.
        assert_eq!(dated("DIRECT FEED (04-02-07)"), Some((2007, Some(2004))));
        assert_eq!(dated("Show 25.12.98"), Some((1998, None)));
        assert_eq!(dated("Set 98-12-25"), Some((1998, None)));
    }

    #[test]
    fn an_album_name_cut_short_is_whole_again_and_dated() {
        let songs = [
            "Mixes/LM Radio - DIRECT FEED (04-02-07).mp3 | Direct Feed | DIRECT FEED (04 | | DIRECT FEED (04-02-07)",
        ];
        let gaps = gaps_of(&library(&songs), &Looked::default());
        let kinds: Vec<Kind> = gaps.iter().map(|gap| gap.kind).collect();
        assert_eq!(kinds, [Kind::CutAlbum, Kind::NoYear]);
        assert_eq!(gaps[0].suggestion.as_deref(), Some("DIRECT FEED (04-02-07)"));
        assert_eq!(gaps[0].changes[0].field, Field::Album);
        assert_eq!(gaps[1].suggestion.as_deref(), Some("2007"));
        assert_eq!(gaps[1].alternatives, ["2004"]);
        // A name with its brackets closed is whole.
        let whole = ["x/a.mp3 | A | Album (Live) | 2000 | Album (Live at Home)"];
        assert!(!found(&whole).iter().any(|(kind, ..)| *kind == Kind::CutAlbum));
    }

    fn grounded() -> (Library, Looked) {
        let songs = [
            "x/1.mp3 | Atmosphere | Grounded EP | | Multiple Connotations",
            "x/2.mp3 | Atmosphere | Grounded EP | | Blinds Pulled",
            "x/3.mp3 | Atmosphere | Grounded EP | | Beatitude",
        ];
        let library = library(&songs);
        let album = &library.albums()[0];
        let known = Known {
            site: Site::Discogs,
            title: "Grounded EP".into(),
            artist: "Atmos".into(),
            year: Some(2000),
            id: "releases/382845".into(),
            matched: Some(crate::lookup::Matched { songs: 3, of: 3 }),
            listed: Vec::new(),
            genres: Vec::new(),
        };
        let answers = vec![
            Answer { site: Site::MusicBrainz, known: None },
            Answer { site: Site::Discogs, known: Some(known) },
        ];
        let key = album_key(album);
        let looked = Looked {
            coverless: HashSet::new(),
            answers: HashMap::from([(key, answers)]),
            sites: vec![Site::MusicBrainz, Site::Discogs],
        };
        (library, looked)
    }

    #[test]
    fn what_was_looked_up_fills_the_year_and_says_who_has_it() {
        let (library, looked) = grounded();
        let gaps = gaps(&library, &HashSet::new(), &looked);
        let year = &gaps[0];
        assert_eq!((year.kind, year.suggestion.as_deref()), (Kind::NoYear, Some("2000")));
        assert_eq!((year.source, year.can_look_up), ("discogs", false));
        let sites: Vec<Site> = year.found.iter().map(|answer| answer.site).collect();
        assert_eq!(sites, [Site::MusicBrainz, Site::Discogs]);
    }

    #[test]
    fn another_site_can_still_be_asked() {
        let (library, mut looked) = grounded();
        looked.answers.values_mut().for_each(|answers| answers.truncate(1));
        let gaps = gaps(&library, &HashSet::new(), &looked);
        assert!(gaps[0].can_look_up);
        looked.sites.truncate(1);
        assert!(!gaps_of(&library, &looked)[0].can_look_up);
    }

    /// An album whose songs say "Dance & DJ" three times and "Alternative Rock" once, and what
    /// each site files it under: `None` for one that doesn't know it.
    fn filed(sites: &[(Site, Option<&[&str]>)]) -> Gap {
        let songs = [
            "x/1.mp3 | A | Album | 2001 | One | Dance & DJ",
            "x/2.mp3 | A | Album | 2001 | Two | Dance & DJ",
            "x/3.mp3 | A | Album | 2001 | Three | Dance & DJ",
            "x/4.mp3 | A | Album | 2001 | Four | Alternative Rock",
        ];
        let library = library(&songs);
        let answers = sites.iter().map(|(site, genres)| Answer {
            site: *site,
            known: genres.map(|genres| Known {
                site: *site,
                title: "Album".into(),
                artist: "A".into(),
                year: Some(2001),
                id: "masters/1".into(),
                matched: None,
                listed: Vec::new(),
                genres: genres.iter().map(|genre| (*genre).to_owned()).collect(),
            }),
        });
        let looked = Looked {
            coverless: HashSet::new(),
            answers: HashMap::from([(album_key(&library.albums()[0]), answers.collect())]),
            sites: vec![Site::MusicBrainz, Site::Discogs],
        };
        let mut gaps = gaps_of(&library, &looked);
        assert_eq!(gaps.len(), 1);
        gaps.remove(0)
    }

    #[test]
    fn what_an_album_is_filed_under_picks_its_genre() {
        let asked = filed(&[]);
        assert_eq!((asked.kind, asked.suggestion.as_deref()), (Kind::Genres, Some("Dance & DJ")));
        assert!(asked.can_look_up);
        // The first of the site's genres that one of the songs' is near decides.
        let rock = filed(&[(Site::Discogs, Some(&["Rock", "Electronic", "Dubstep"]))]);
        assert_eq!(rock.suggestion.as_deref(), Some("Alternative Rock"));
        assert_eq!(rock.alternatives, ["Rock", "Dance & DJ"]);
        assert_eq!((rock.changes.len(), rock.source, rock.can_look_up), (3, "discogs", false));
        // MusicBrainz is a second opinion, which isn't asked by itself.
        assert_eq!(rock.can_check, Some(Site::MusicBrainz));
        let electronic = filed(&[(Site::Discogs, Some(&["Electronic", "Rock"]))]);
        assert_eq!(electronic.suggestion.as_deref(), Some("Dance & DJ"));
        assert_eq!(electronic.alternatives, ["Electronic", "Alternative Rock"]);
        assert_eq!((electronic.changes.len(), electronic.source), (1, "discogs"));
    }

    #[test]
    fn discogs_decides_a_genre_before_musicbrainz() {
        // MusicBrainz was asked first, for the year, and Discogs is still to be.
        let asked = filed(&[(Site::MusicBrainz, Some(&["alternative rock"]))]);
        assert!(asked.can_look_up && asked.can_check.is_none());
        let both = filed(&[
            (Site::MusicBrainz, Some(&["alternative rock"])),
            (Site::Discogs, Some(&["Electronic"])),
        ]);
        assert_eq!((both.suggestion.as_deref(), both.source), (Some("Dance & DJ"), "discogs"));
        assert_eq!((both.can_look_up, both.can_check), (false, None));
        assert_eq!(both.found[0].site, Site::Discogs);
        assert_eq!(
            asking_order(Kind::Years, &[Site::MusicBrainz, Site::Discogs])[0],
            Site::MusicBrainz
        );
    }

    #[test]
    fn a_genre_none_of_the_songs_is_near_is_offered() {
        let jazz = filed(&[(Site::MusicBrainz, Some(&["free jazz"]))]);
        assert_eq!(jazz.suggestion.as_deref(), Some("Dance & DJ"));
        assert_eq!(jazz.alternatives, ["Free Jazz", "Alternative Rock"]);
        assert_eq!(jazz.source, "album");
        assert_eq!(capitalized("drum and bass"), "Drum and Bass");
        assert_eq!(capitalized("Drum n Bass"), "Drum n Bass");
    }

    #[test]
    fn a_site_without_genres_leaves_the_next_to_ask() {
        // MusicBrainz knows the album, but not what it's filed under.
        let gap = filed(&[(Site::MusicBrainz, Some(&[]))]);
        assert!(gap.can_look_up);
        assert_eq!(gap.found.len(), 1);
        let both = filed(&[(Site::MusicBrainz, None), (Site::Discogs, Some(&["Electronic"]))]);
        assert_eq!((both.source, both.can_look_up), ("discogs", false));
    }

    #[test]
    fn a_file_as_long_as_its_folders_songs_is_the_album_in_one() {
        let songs = vec![
            lasting(1, "x/1.ogg | A | Album | 2002 | One", 200_000),
            lasting(2, "x/2.ogg | A | Album | 2002 | Two", 300_000),
            lasting(3, "x/3.ogg | A | Album | 2002 | Three", 100_000),
            lasting(4, "x/Album.flac | A | Album | 2002 | ", 600_400),
        ];
        let library = Library::new(songs);
        let gaps = gaps_of(&library, &Looked::default());
        // Nothing asks for the file's title, as it isn't a song.
        let kinds: Vec<Kind> = gaps.iter().map(|gap| gap.kind).collect();
        assert_eq!(kinds, [Kind::AlbumFile]);
        assert_eq!(gaps[0].leaves_out, [PathBuf::from("x/Album.flac")]);
        assert!(gaps[0].evidence[0].contains("is 10:00 long"));
        assert_eq!(gaps[0].about(&library, None), "Album in one file");
        assert_eq!(clock(4_650_520), "1:17:30");
    }

    #[test]
    fn a_long_song_isnt_the_album_in_one() {
        let songs = vec![
            lasting(1, "x/1.ogg | A | Album | 2002 | One", 100_000),
            lasting(2, "x/2.ogg | A | Album | 2002 | Two", 100_000),
            lasting(3, "x/3.ogg | A | Album | 2002 | Three", 100_000),
            lasting(4, "x/4.ogg | A | Album | 2002 | Four", 290_000),
        ];
        assert!(gaps_of(&Library::new(songs), &Looked::default()).is_empty());
    }

    fn lasting(id: i64, text: &str, ms: u64) -> Song {
        let mut song = song(id, text);
        song.tags.duration_ms = ms;
        song
    }

    #[test]
    fn an_album_without_a_cover_is_asked_about() {
        let songs = ["x/1.mp3 | A | X | 2000 | One", "x/2.mp3 | A | X | 2000 | Two"];
        let library = library(&songs);
        let key = album_key(&library.albums()[0]);
        let looked = Looked { coverless: HashSet::from([key]), ..Looked::default() };
        let gaps = gaps_of(&library, &looked);
        assert_eq!((gaps[0].kind, gaps[0].changes.len()), (Kind::NoCover, 0));
        assert!(gaps_of(&library, &Looked::default()).is_empty());
    }

    #[test]
    fn guests_written_another_way_are_one_question_asked_last() {
        let songs = [
            "x/1.mp3 | A | X | 2000 | Da Rockwilder Ft. (Redman)",
            "x/2.mp3 | A | X | 2000 | Apollo Kids (feat. Raekwon)",
            "y/1.mp3 | B | Y | | Song ft. Someone",
        ];
        let library = library(&songs);
        let gaps = gaps_of(&library, &Looked::default());
        let last = gaps.last().unwrap();
        assert_eq!((last.kind, last.album), (Kind::Guests, None));
        let afters = afters(last, Field::Title);
        assert_eq!(afters, [Some("Da Rockwilder (feat. Redman)"), Some("Song (feat. Someone)")]);
        assert_eq!(
            last.evidence[0],
            "2 titles on 2 albums write their guests another way than \u{201c}Song (feat. Someone)\u{201d}."
        );
        assert!(last.evidence[1].starts_with("1 title writes them that way already"));
        assert_eq!(last.about(&library, None), "Guests in 2 titles");
    }

    #[test]
    fn a_guests_name_cut_short_is_finished_by_an_artist_in_the_library() {
        let artists: Vec<String> =
            ["Ghostface Killah", "Method Man", "Method Man & Redman", "Baba Saad", "Bob", "Bobby"]
                .map(String::from)
                .to_vec();
        let finished = |title: &str| with_guests_finished(title, &artists);
        let ghost = finished("Supermodel Ft. (Ghostface Kill");
        assert_eq!(ghost.as_deref(), Some("Supermodel (feat. Ghostface Killah)"));
        // A whole name stays, even when another starts with it.
        let nyc = finished("NYC Everything Ft. (Method Man");
        assert_eq!(nyc.as_deref(), Some("NYC Everything (feat. Method Man)"));
        let gangbang = finished("Gangbang (Feat. Baba Saad and");
        assert_eq!(gangbang.as_deref(), Some("Gangbang (feat. Baba Saad)"));
        let two = finished("Ewige Nacht (Feat. Baba Saad, Ghostf");
        assert_eq!(two.as_deref(), Some("Ewige Nacht (feat. Baba Saad & Ghostface Killah)"));
        // Nobody, or more than one, whose name it starts.
        assert_eq!(finished("Cold World Ft. (Inspectah Deck"), None);
        assert_eq!(finished("Feuersturm (Feat. Azad and Bo"), None);
        // Brackets that aren't guests.
        assert_eq!(finished("Never Again (Bonus Track"), None);
    }

    fn gaps_of(library: &Library, looked: &Looked) -> Vec<Gap> {
        gaps(library, &HashSet::new(), looked)
    }

    #[test]
    fn an_album_found_by_its_songs_asks_who_made_it_after_its_year() {
        let (library, looked) = grounded();
        let gaps = gaps_of(&library, &looked);
        let artist = &gaps[1];
        assert_eq!((artist.kind, artist.suggestion.as_deref()), (Kind::Artist, Some("Atmos")));
        assert_eq!(artist.changes.len(), 3);
        assert!(artist.changes.iter().all(|change| change.field == Field::Artist));
    }

    #[test]
    fn a_songs_own_artist_moves_out_of_the_album_artist_tag_first() {
        // As Destination Goa 5 was: no artist tags, and each song's in its album artist tag.
        let (library, mut looked) = grounded();
        let mut songs: Vec<Song> = library.albums()[0]
            .songs
            .iter()
            .map(|(_, id)| library.song(*id).unwrap().clone())
            .collect();
        for (song, own) in songs.iter_mut().zip(["Miranda", "Crop Circles", "X-Frame"]) {
            song.tags.album_artist = Some(own.into());
            song.tags.artist = None;
        }
        let library = Library::new(songs);
        let key = album_key(&library.albums()[0]);
        let mut answers = looked.answers.drain().next().unwrap().1;
        if let Some(known) = answers[1].known.as_mut() {
            known.artist = "Various Artists".into();
        }
        looked.answers.insert(key, answers);

        let gap = gaps_of(&library, &looked).into_iter().find(|g| g.kind == Kind::Artist).unwrap();
        assert_eq!(gap.suggestion.as_deref(), Some("Various Artists"));
        let moved: Vec<_> = gap.kept.iter().map(|c| c.after.as_deref().unwrap()).collect();
        assert_eq!(moved, ["Miranda", "Crop Circles", "X-Frame"]);
        assert!(gap.kept.iter().all(|c| c.field == Field::Artist && c.before.is_none()));
        assert!(gap.evidence.iter().any(|line| line.contains("moves to their artist tag")));
        // Whatever the album is credited to, the songs keep who made them.
        let other = gap.changes_with("Goa Compilations");
        assert_eq!(other.iter().filter(|c| c.field == Field::Artist).count(), 3);
        assert!(other.iter().any(|c| c.after.as_deref() == Some("Goa Compilations")));
    }

    #[test]
    fn another_spelling_changes_the_tags_spelled_like_the_suggestion() {
        let songs = [
            "a/1.mp3 | Del The Funky | A | 2000 | a",
            "a/2.mp3 | Del The Funky | A | 2000 | b",
            "b/1.mp3 | Del the Funky | B | 2001 | c",
        ];
        let gaps = gaps(&library(&songs), &HashSet::new(), &Looked::default());
        let gap = gaps.into_iter().find(|gap| gap.kind == Kind::Spellings).unwrap();
        let (best, other) = (gap.suggestion.clone().unwrap(), gap.alternatives[0].clone());
        let taken = gap.changes_with(&other);
        let spelled_best = if best == "Del The Funky" { 2 } else { 1 };
        assert_eq!(taken.len(), spelled_best);
        assert!(taken.iter().all(|change| change.before.as_deref() == Some(best.as_str())));
        assert_eq!(gap.changes_with(&best), gap.changes);
    }

    #[test]
    fn what_was_fixed_reads_what_of_which() {
        let songs = ["Album (1993)/a.mp3 | A | Album | | a"];
        let library = library(&songs);
        let gap = gaps(&library, &HashSet::new(), &Looked::default()).remove(0);
        assert_eq!(gap.about(&library, None), "Year of Album");
    }

    #[test]
    fn discogs_spells_an_artist_musicbrainz_doesnt_know() {
        let songs = ["a/1.mp3 | Loot Pack | A | 1999 | a", "b/1.mp3 | Lootpack | B | 1999 | b"];
        let library = library(&songs);
        let spelling = |answers: Vec<Answer>| {
            let looked = Looked {
                coverless: HashSet::new(),
                answers: HashMap::from([(artist_key("Loot Pack"), answers)]),
                sites: vec![Site::MusicBrainz, Site::Discogs],
            };
            gaps_of(&library, &looked).into_iter().find(|g| g.kind == Kind::Spellings).unwrap()
        };
        let unknown = Answer { site: Site::MusicBrainz, known: None };
        // MusicBrainz doesn't know them, so Discogs can still be asked.
        assert!(spelling(vec![unknown.clone()]).can_look_up);
        let known = Known {
            site: Site::Discogs,
            title: "Lootpack".into(),
            artist: "Lootpack".into(),
            year: None,
            id: "artists/2".into(),
            matched: None,
            listed: Vec::new(),
            genres: Vec::new(),
        };
        let gap = spelling(vec![unknown, Answer { site: Site::Discogs, known: Some(known) }]);
        assert_eq!((gap.suggestion.as_deref(), gap.source), (Some("Lootpack"), "discogs"));
        assert_eq!(
            (gap.alternatives.clone(), gap.can_look_up),
            (vec!["Loot Pack".to_owned()], false)
        );
        assert_eq!(gap.found.len(), 2);
    }

    #[test]
    fn musicbrainz_settles_how_an_artist_is_spelled() {
        let songs = [
            "a/1.mp3 | System Of A Down | A | 2001 | a",
            "a/2.mp3 | System Of A Down | A | 2001 | b",
            "b/1.mp3 | System of a Down | B | 2005 | c",
        ];
        let library = library(&songs);
        let known = Known {
            site: Site::MusicBrainz,
            title: "System of a Down".into(),
            artist: "System of a Down".into(),
            year: None,
            id: "artist/x".into(),
            matched: None,
            listed: Vec::new(),
            genres: Vec::new(),
        };
        let answers = vec![Answer { site: Site::MusicBrainz, known: Some(known) }];
        let looked = Looked {
            coverless: HashSet::new(),
            answers: HashMap::from([(artist_key("System Of A Down"), answers)]),
            ..Looked::default()
        };
        let gap = gaps(&library, &HashSet::new(), &looked)
            .into_iter()
            .find(|gap| gap.kind == Kind::Spellings)
            .unwrap();
        assert_eq!(gap.suggestion.as_deref(), Some("System of a Down"));
        assert_eq!(gap.alternatives, ["System Of A Down"]);
        assert_eq!((gap.changes.len(), gap.source, gap.can_look_up), (2, "musicbrainz", false));
    }

    /// What MusicBrainz lists for the first album, with each song a minute long.
    fn listing(library: &Library, titles: &[(&str, &str)]) -> Looked {
        let listed = (1..)
            .zip(titles)
            .map(|(number, (artist, title))| Listed {
                disc: 1,
                number,
                title: (*title).to_owned(),
                artist: (*artist).to_owned(),
                featured: None,
                duration_ms: Some(60_000),
            })
            .collect();
        let known = Known {
            site: Site::MusicBrainz,
            title: String::new(),
            artist: String::new(),
            year: Some(2000),
            id: "release-group/x".into(),
            matched: None,
            listed,
            genres: Vec::new(),
        };
        let answers = vec![Answer { site: Site::MusicBrainz, known: Some(known) }];
        Looked {
            coverless: HashSet::new(),
            answers: HashMap::from([(album_key(&library.albums()[0]), answers)]),
            ..Looked::default()
        }
    }

    /// Each song a minute long.
    fn minutes(songs: &[&str]) -> Library {
        let library = library(songs);
        let mut songs: Vec<Song> = library.albums()[0]
            .songs
            .iter()
            .map(|(_, id)| library.song(*id).unwrap().clone())
            .collect();
        for song in &mut songs {
            song.tags.duration_ms = 60_000;
        }
        Library::new(songs)
    }

    fn afters(gap: &Gap, field: Field) -> Vec<Option<&str>> {
        gap.changes.iter().filter(|c| c.field == field).map(|c| c.after.as_deref()).collect()
    }

    #[test]
    fn a_title_cut_short_is_whole_again() {
        let songs = [
            "x/01 Ewige Nacht (Feat. Azad Chaker).mp3 | A | X | 2000 | Ewige Nacht (Feat. Azad Chaker",
            "x/02 Two.mp3 | A | X | 2000 | Two",
        ];
        let library = minutes(&songs);
        let gaps = gaps(&library, &HashSet::new(), &Looked::default());
        let gap = gaps.iter().find(|gap| gap.kind == Kind::CutTitles).unwrap();
        assert_eq!(afters(gap, Field::Title), [Some("Ewige Nacht (feat. Azad Chaker)")]);
        assert_eq!(gap.source, "file");

        // Without the rest in its file name, one cut inside brackets is asked about anyway, and
        // looked up when it comes up. Until then, it can lose the brackets it was cut inside.
        let bare = [
            "x/a.mp3 | A | X | 2000 | Ewige Nacht (Feat. Azad Chaker",
            "x/b.mp3 | A | X | 2000 | Two",
        ];
        let library = minutes(&bare);
        let asked = gaps_of(&library, &Looked::default());
        let asked = asked.iter().find(|gap| gap.kind == Kind::CutTitles).unwrap();
        assert!(asked.can_look_up);
        assert_eq!(afters(asked, Field::Title), [Some("Ewige Nacht")]);

        let looked =
            listing(&library, &[("A", "Ewige Nacht (feat. Azad Chaker & Bo)"), ("A", "Two")]);
        let gaps = gaps_of(&library, &looked);
        let gap = gaps.iter().find(|gap| gap.kind == Kind::CutTitles).unwrap();
        assert_eq!(afters(gap, Field::Title), [Some("Ewige Nacht (feat. Azad Chaker & Bo)")]);
        assert_eq!((gap.source, gap.key.clone()), ("musicbrainz", asked.key.clone()));

        // When nothing lists it whole, it says so, and the brackets go.
        let looked = listing(&library, &[("A", "Something Else"), ("A", "Two")]);
        let gaps = gaps_of(&library, &looked);
        let gap = gaps.iter().find(|gap| gap.kind == Kind::CutTitles).unwrap();
        assert!(!gap.can_look_up);
        assert_eq!((afters(gap, Field::Title), gap.source), (vec![Some("Ewige Nacht")], "title"));
        assert!(
            gap.evidence.iter().any(
                |line| line.contains("Nothing has the rest of 1 title, so its cut-off bracket")
            )
        );

        // Or the site's own title goes instead, when it goes on another way.
        let looked = listing(&library, &[("A", "Ewige Nacht (Remix)"), ("A", "Two")]);
        let gaps = gaps_of(&library, &looked);
        let gap = gaps.iter().find(|gap| gap.kind == Kind::CutTitles).unwrap();
        assert_eq!(afters(gap, Field::Title), [Some("Ewige Nacht (Remix)")]);
        assert!(gap.evidence.iter().any(|line| line.contains("has its own title for it")));

        // A few of that length without brackets are only asked about once a file has the rest.
        let even = [
            "x/a.mp3 | A | X | 2000 | Rabbits Are Roadkill On Rt. 37",
            "x/b.mp3 | A | X | 2000 | Narrative Of Soul Against Soul",
        ];
        assert!(!found(&even).iter().any(|(kind, ..)| *kind == Kind::CutTitles));
    }

    #[test]
    fn untitled_songs_are_named_as_the_album_lists_them() {
        let songs = [
            "x/01 L.D - Clock Watching.mp3 | Various Artists | X | 2000 |",
            "x/02 Hijak - Dally.mp3 | Various Artists | X | 2000 |",
        ];
        let library = minutes(&songs);
        let before = gaps_of(&library, &Looked::default());
        let before = before.iter().find(|gap| gap.kind == Kind::NoTitles).unwrap();
        // Their files say who each is by, as on a mix.
        assert_eq!(afters(before, Field::Title), [Some("Clock Watching"), Some("Dally")]);
        assert_eq!(afters(before, Field::Artist), [Some("L.D"), Some("Hijak")]);
        assert!(before.can_look_up);

        let looked = listing(&library, &[("L.D", "Clock Watching"), ("Hijak", "Dally")]);
        let gaps = gaps_of(&library, &looked);
        let gap = gaps.iter().find(|gap| gap.kind == Kind::NoTitles).unwrap();
        assert_eq!(afters(gap, Field::Title), [Some("Clock Watching"), Some("Dally")]);
        assert_eq!(afters(gap, Field::Artist), [Some("L.D"), Some("Hijak")]);
        assert_eq!(
            (gap.source, gap.can_look_up, gap.key.clone()),
            ("musicbrainz", false, before.key.clone())
        );
    }

    #[test]
    fn file_names_say_who_each_song_on_a_mix_is_by() {
        let mix = [
            "x/01 L.D - Clock Watching.mp3 | Revealomatic - No Bull Halfstep | Disc A | 2008 |",
            "x/02 Hijak - Dally.mp3 | Revealomatic - No Bull Halfstep | Disc A | 2008 |",
            "x/03 Kromestar feat. Leebra - Corrupshun.mp3 | Revealomatic - No Bull Halfstep | Disc A | 2008 |",
        ];
        let gaps = gaps_of(&library(&mix), &Looked::default());
        let gap = gaps.iter().find(|gap| gap.kind == Kind::NoTitles).unwrap();
        assert_eq!(
            afters(gap, Field::Artist),
            [Some("L.D"), Some("Hijak"), Some("Kromestar feat. Leebra")]
        );
        assert!(gap.evidence.iter().any(|line| line.contains("3 artists")), "{:?}", gap.evidence);

        // One artist's names are titles, as before.
        let theirs = [
            "x/01 Someone - One Song.mp3 | Band | X | 2000 |",
            "x/02 Someone - Another.mp3 | Band | X | 2000 |",
        ];
        let gaps = gaps_of(&library(&theirs), &Looked::default());
        let gap = gaps.iter().find(|gap| gap.kind == Kind::NoTitles).unwrap();
        assert_eq!(
            afters(gap, Field::Title),
            [Some("Someone - One Song"), Some("Someone - Another")]
        );
        assert!(afters(gap, Field::Artist).is_empty());
    }

    #[test]
    fn an_album_name_in_the_artist_tag_is_asked_about_first() {
        let mix = [
            "x/01 L.D - Clock Watching.mp3 | Revealomatic - No Bull Halfstep | Disc A: The Soft Core | 2008 |",
            "x/02 Hijak - Dally.mp3 | Revealomatic - No Bull Halfstep | Disc A: The Soft Core | 2008 |",
        ];
        let library = library(&mix);
        let mut songs: Vec<Song> = library.albums()[0]
            .songs
            .iter()
            .map(|(_, id)| library.song(*id).unwrap().clone())
            .collect();
        for song in &mut songs {
            song.tags.album_artist = Some("Revealomatic".into());
        }
        let gaps = gaps_of(&Library::new(songs.clone()), &Looked::default());
        let kinds: Vec<Kind> = gaps.iter().map(|gap| gap.kind).collect();
        assert_eq!(kinds[..2], [Kind::AlbumInArtist, Kind::NoTitles]);
        let album = &gaps[0];
        assert_eq!(album.suggestion.as_deref(), Some("No Bull Halfstep - Disc A: The Soft Core"));
        assert!(album.changes.iter().all(|c| c.field == Field::Album));

        // Not when the title has it, nor without the album's artist in front.
        for song in &mut songs {
            song.tags.album = Some("No Bull Halfstep - Disc A".into());
        }
        let gaps = gaps_of(&Library::new(songs.clone()), &Looked::default());
        assert!(!gaps.iter().any(|gap| gap.kind == Kind::AlbumInArtist));
        for song in &mut songs {
            song.tags.album = Some("Disc A".into());
            song.tags.album_artist = Some("Someone Else".into());
        }
        let gaps = gaps_of(&Library::new(songs), &Looked::default());
        assert!(!gaps.iter().any(|gap| gap.kind == Kind::AlbumInArtist));
    }

    #[test]
    fn when_it_came_out_settles_years_that_disagree() {
        let songs = [
            "(2008) Cross/a.mp3 | Justice | Cross | 2007 | a",
            "(2008) Cross/b.mp3 | Justice | Cross | 2007 | b",
            "(2008) Cross/c.mp3 | Justice | Cross | 2008 | c",
        ];
        let library = library(&songs);
        let before = gaps_of(&library, &Looked::default()).remove(0);
        assert_eq!((before.kind, before.can_look_up), (Kind::Years, true));
        let known = |year| Known {
            site: Site::MusicBrainz,
            title: "Cross".into(),
            artist: "Justice".into(),
            year: Some(year),
            id: "release-group/x".into(),
            matched: None,
            listed: Vec::new(),
            genres: Vec::new(),
        };
        let answered = |year| {
            let answers = vec![Answer { site: Site::MusicBrainz, known: Some(known(year)) }];
            let looked = Looked {
                coverless: HashSet::new(),
                answers: HashMap::from([(album_key(&library.albums()[0]), answers)]),
                ..Looked::default()
            };
            gaps_of(&library, &looked).remove(0)
        };
        // The site's year wins, and what the songs said stays to take instead.
        let gap = answered(2008);
        assert_eq!(gap.suggestion.as_deref(), Some("2008"));
        assert_eq!(
            (gap.alternatives.clone(), gap.source),
            (vec!["2007".to_owned()], "musicbrainz")
        );
        assert_eq!(gap.changes.len(), 2);
        assert!(!gap.can_look_up);
        // Agreeing, it stays.
        let gap = answered(2007);
        assert_eq!(
            (gap.suggestion.as_deref(), gap.alternatives.clone()),
            (Some("2007"), vec!["2008".to_owned()])
        );
    }

    #[test]
    fn a_track_list_says_where_songs_go() {
        let songs = ["x/b.mp3 | A | X | 2000 | Second", "x/a.mp3 | A | X | 2000 | First"];
        let library = minutes(&songs);
        // Nothing to ask without a way to find out.
        assert!(!found(&songs).iter().any(|(kind, ..)| *kind == Kind::NoNumbers));
        let looked = listing(&library, &[("A", "First"), ("A", "Second")]);
        let gaps = gaps_of(&library, &looked);
        let gap = gaps.iter().find(|gap| gap.kind == Kind::NoNumbers).unwrap();
        let numbers: Vec<_> =
            gap.changes.iter().map(|c| (c.path.clone(), c.after.clone().unwrap())).collect();
        assert_eq!(
            numbers,
            [("x/a.mp3".into(), "1".to_owned()), ("x/b.mp3".into(), "2".to_owned())]
        );
    }
}
