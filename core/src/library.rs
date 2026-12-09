//! The songs as people look for them: in albums, by search, or at random.

use std::{
    collections::{HashMap, HashSet},
    hash::{BuildHasher, Hash, RandomState},
    path::{Path, PathBuf},
};

use crate::{
    db::{REST_MS, Song, Verdict},
    names::{self, Words},
    region::Region,
};

#[derive(Debug)]
pub struct Album {
    /// The same as its first song's.
    pub id: i64,
    pub title: String,
    pub artist: String,
    /// The same for all spellings of the artist.
    pub artist_key: String,
    pub year: Option<u16>,
    /// The family of genres most of its songs are in.
    pub region: Region,
    /// Songs without an album, put together because they share a folder.
    pub loose: bool,
    /// With the disc they're on, in order.
    pub songs: Vec<(Option<u32>, i64)>,
}

impl Album {
    /// Whether its artist isn't really one.
    pub fn is_compilation(&self) -> bool {
        ["variousartists", "soundtrack", "originalsoundtrack"].contains(&&*self.artist_key)
    }
}

#[derive(Debug, Default)]
pub struct Library {
    songs: HashMap<i64, Song>,
    /// By artist and year.
    albums: Vec<Album>,
    /// Which of the albums a song is on.
    places: HashMap<i64, usize>,
    /// What's searched in, for every album and then for every song on them.
    album_words: Vec<Words>,
    song_words: Vec<SongWords>,
}

#[derive(Debug)]
struct SongWords {
    song: i64,
    /// Where its album is.
    album: usize,
    title: Words,
    artist: Words,
}

/// IDs of albums and songs.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Matches {
    pub albums: Vec<i64>,
    pub songs: Vec<i64>,
}

impl Library {
    pub fn new(songs: Vec<Song>) -> Self {
        let mut groups = HashMap::<Key, Vec<(Option<u32>, &Song)>>::new();
        for song in &songs {
            let (key, disc) = place(song);
            groups.entry(key).or_default().push((disc.or(song.tags.disc), song));
        }
        let mut albums: Vec<Album> = groups.into_values().map(album).collect();
        albums.sort_by_cached_key(|album| {
            let year = album.year.unwrap_or(u16::MAX);
            (album.artist_key.clone(), year, names::key(&album.title), album.id)
        });

        let songs: HashMap<i64, Song> = songs.into_iter().map(|song| (song.id, song)).collect();
        let album_words = albums.iter().map(|a| Words::new(&[&a.title, &a.artist])).collect();
        let on_albums = albums
            .iter()
            .enumerate()
            .flat_map(|(at, album)| album.songs.iter().map(move |(_, id)| (at, *id)));
        let song_words = on_albums
            .map(|(album, song)| SongWords {
                song,
                album,
                title: Words::new(&[&songs[&song].title()]),
                artist: Words::new(&[&songs[&song].artist()]),
            })
            .collect();
        let places = albums
            .iter()
            .enumerate()
            .flat_map(|(at, album)| album.songs.iter().map(move |(_, song)| (*song, at)));
        Self { songs, places: places.collect(), albums, album_words, song_words }
    }

    pub fn is_empty(&self) -> bool {
        self.songs.is_empty()
    }

    pub fn song(&self, id: i64) -> Option<&Song> {
        self.songs.get(&id)
    }

    /// By artist and year.
    pub fn albums(&self) -> &[Album] {
        &self.albums
    }

    pub fn album(&self, id: i64) -> Option<&Album> {
        self.album_of(id).filter(|album| album.id == id)
    }

    pub fn album_of(&self, song: i64) -> Option<&Album> {
        self.albums.get(*self.places.get(&song)?)
    }

    pub fn songs_of(&self, album: &Album) -> impl Iterator<Item = &Song> {
        album.songs.iter().filter_map(|(_, id)| self.songs.get(id))
    }

    /// The album that starts with a track, or else one that has it.
    pub fn album_with(&self, track: i64) -> Option<&Album> {
        let is_first = |album: &&Album| self.song(album.id).is_some_and(|s| s.track == track);
        let has_it = |album: &&Album| self.songs_of(album).any(|song| song.track == track);
        self.albums.iter().find(is_first).or_else(|| self.albums.iter().find(has_it))
    }

    /// Albums whose title and artist have every word of `query`, and songs that it fits.
    ///
    /// A song needs at least one of the words in its title. Otherwise a band's name would find
    /// all of its songs on top of all of its albums. A guest's name finds their songs.
    pub fn search(&self, query: &str) -> Matches {
        let query = names::words(query);
        if query.is_empty() {
            return Matches::default();
        }
        let all = |has: &dyn Fn(&str) -> bool| query.iter().all(|word| has(word));
        let found: Vec<bool> = self.album_words.iter().map(|on| all(&|w| on.has(w))).collect();
        let fits = |song: &&SongWords| {
            let on = &self.album_words[song.album];
            let named = query.iter().any(|w| song.title.has(w))
                && all(&|w| song.title.has(w) || song.artist.has(w) || on.has(w));
            named || (!found[song.album] && all(&|w| song.artist.has(w)))
        };
        let albums = self.albums.iter().zip(&found).filter(|(_, found)| **found);
        Matches {
            albums: albums.map(|(album, _)| album.id).collect(),
            songs: self.song_words.iter().filter(fits).map(|words| words.song).collect(),
        }
    }

    /// Up to `count` songs at random, uncharted ones first. Never two of the same track, none of
    /// the tracks in `except`, and none that rest or were retired.
    pub fn shuffled(&self, count: usize, except: &HashSet<i64>, now: i64) -> Vec<&Song> {
        let mut songs: Vec<&Song> = self.songs.values().collect();
        // Always the same copy.
        songs.sort_unstable_by_key(|song| song.id);
        let mut seen = except.clone();
        songs.retain(|song| !song.is_passed_over(now) && seen.insert(song.track));
        // Good enough for music: every `RandomState` has other random keys.
        let random = RandomState::new();
        songs.sort_by_cached_key(|song| (song.heard > 0, random.hash_one(song.track)));
        songs.truncate(count);
        songs
    }

    /// A track was just heard, so all of its songs were.
    pub fn heard(&mut self, track: i64, at: i64) {
        for song in self.songs.values_mut().filter(|song| song.track == track) {
            song.heard += 1;
            song.last_heard = Some(at);
        }
    }

    /// These tracks were just given a verdict, so all of their songs were.
    pub fn judged(&mut self, tracks: &HashSet<i64>, verdict: Verdict, at: i64) {
        for song in self.songs.values_mut().filter(|song| tracks.contains(&song.track)) {
            song.resting_until = (verdict == Verdict::Rest).then_some(at + REST_MS);
            song.retired = verdict == Verdict::Retire;
        }
    }
}

/// A folder and an album's name. The artist isn't part of it, as guests would split albums.
type Key = (PathBuf, Option<String>);

/// The album a song belongs to, and the disc if that's in a name. The discs of a set can have
/// names and folders of their own: "The Wall [Disc 1]", or "CD2" in the album's folder.
fn place(song: &Song) -> (Key, Option<u32>) {
    let folder = song.path.parent().unwrap_or(Path::new(""));
    let above = || folder.parent().unwrap_or(folder).to_owned();
    let Some(name) = &song.tags.album else { return ((folder.to_owned(), None), None) };
    let (title, disc) = names::split_disc(name);
    if disc.is_some() {
        return ((above(), Some(names::key(title))), disc);
    }
    let key = Some(names::key(name));
    match names::split_disc(&folder.file_name().unwrap_or_default().to_string_lossy()) {
        ("", disc @ Some(_)) => ((above(), key), disc),
        _ => ((folder.to_owned(), key), None),
    }
}

fn album(mut songs: Vec<(Option<u32>, &Song)>) -> Album {
    songs.sort_by_key(|(disc, song)| (*disc, song.tags.number, &song.path));
    let first = songs[0].1;
    let title = match &first.tags.album {
        Some(name) => names::split_disc(name).0.to_owned(),
        None => {
            let folder = first.path.parent().and_then(Path::file_name).unwrap_or_default();
            folder.to_string_lossy().into_owned()
        }
    };
    let on_album = songs.iter().filter_map(|(_, song)| song.tags.album_artist.clone());
    let artist = most_common(on_album).map(|(artist, _)| artist).or_else(|| {
        // Someone has to be on at least half of it.
        let (artist, times) = most_common(songs.iter().map(|(_, song)| song.artist()))?;
        (times * 2 >= songs.len()).then_some(artist)
    });
    let is_someone = |artist: &String| !["va", "various"].contains(&&*names::key(artist));
    let artist = artist.filter(is_someone).unwrap_or_else(|| "Various artists".into());
    Album {
        id: first.id,
        title,
        artist_key: names::key(&artist),
        artist,
        year: most_common(songs.iter().filter_map(|(_, song)| song.tags.year)).map(|(y, _)| y),
        region: most_common(
            songs.iter().filter_map(|(_, song)| song.tags.genre.as_deref()).map(Region::of),
        )
        .map_or(Region::Other, |(region, _)| region),
        loose: first.tags.album.is_none(),
        songs: songs.iter().map(|(disc, song)| (*disc, song.id)).collect(),
    }
}

/// And how often it's there. If it's a tie, the first one.
fn most_common<T: Eq + Hash>(values: impl Iterator<Item = T>) -> Option<(T, usize)> {
    let mut times = HashMap::<T, (usize, usize)>::new();
    for (at, value) in values.enumerate() {
        times.entry(value).or_insert((0, at)).0 += 1;
    }
    let most = times.into_iter().max_by_key(|(_, (times, at))| (*times, usize::MAX - at))?;
    Some((most.0, most.1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tags::Tags;

    /// Each is "folder/file | artist | album", and an empty album is none. Their IDs count up
    /// from 1, and their tracks from 101.
    fn library(songs: &[&str]) -> Library {
        let song = |(id, text): (i64, &&str)| {
            let parts: Vec<&str> = text.split('|').map(str::trim).collect();
            let some = |text: &str| Some(text.to_owned()).filter(|text| !text.is_empty());
            Song {
                id,
                track: id + 100,
                path: parts[0].into(),
                tags: Tags { artist: some(parts[1]), album: some(parts[2]), ..Tags::default() },
                heard: 0,
                last_heard: None,
                resting_until: None,
                retired: false,
            }
        };
        Library::new((1..).zip(songs).map(song).collect())
    }

    /// Each as "artist: title (discs)".
    fn albums(songs: &[&str]) -> Vec<String> {
        let text = |album: &Album| {
            let discs = album.songs.iter().map(|(d, _)| d.map_or("-".into(), |d| d.to_string()));
            format!("{}: {} ({})", album.artist, album.title, discs.collect::<String>())
        };
        library(songs).albums().iter().map(text).collect()
    }

    #[test]
    fn guests_dont_split_an_album() {
        let songs = [
            "x/1 | Someone | Legacy of Blood",
            "x/2 | Someone | Legacy Of Blood",
            "x/3 | Someone and a guest | Legacy of Blood",
            "y/1 | Someone | Legacy of Blood",
        ];
        assert_eq!(
            albums(&songs),
            ["Someone: Legacy of Blood (---)", "Someone: Legacy of Blood (-)"]
        );
    }

    #[test]
    fn the_discs_of_a_set_are_one_album() {
        // In folders next to each other, in one folder, and in folders named only for the disc.
        let songs = [
            "a/Set [Disc 2]/1 | A | Set [Disc 2]",
            "a/Set [Disc 1]/1 | A | Set [Disc 1]",
            "b/x/1 | B | Set (CD1)",
            "b/x/2 | B | Set (CD2)",
            "c/Set/CD 1/1 | C | Set",
            "c/Set/CD 2/1 | C | Set",
        ];
        assert_eq!(albums(&songs), ["A: Set (12)", "B: Set (12)", "C: Set (12)"]);
    }

    #[test]
    fn a_compilation_is_by_various_artists() {
        let songs = ["x/1 | A | Hits", "x/2 | B | Hits", "x/3 | C | Hits"];
        assert_eq!(albums(&songs), ["Various artists: Hits (---)"]);
    }

    #[test]
    fn loose_songs_go_by_folder() {
        let songs = ["Mixes/1 | A | ", "Mixes/2 | A | ", "Mixes/3 | A | Album"];
        assert_eq!(albums(&songs), ["A: Album (-)", "A: Mixes (--)"]);
    }

    #[test]
    fn a_search_finds_albums_and_songs() {
        let library = library(&[
            "w/Hey You.mp3 | Pink Floyd | The Wall",
            "w/Vera.mp3 | Pink Floyd | The Wall",
            "s/Swallow.mp3 | KoRn | Life Is Peachy",
            "s/Wall of Sound.mp3 | Ice Cube | Life Is Peachy",
        ]);
        let search = |query| {
            let Matches { albums, songs } = library.search(query);
            (albums, songs)
        };
        // Only where a word starts.
        assert_eq!(search("wall"), (vec![1], vec![4]));
        // Not all the songs as well.
        assert_eq!(search("pink floyd"), (vec![1], vec![]));
        assert_eq!(search("floyd hey"), (vec![], vec![1]));
        assert_eq!(search("ice cube"), (vec![], vec![4]));
        assert_eq!(search("wall money"), (vec![], vec![]));
        assert_eq!(search("  "), (vec![], vec![]));
    }

    #[test]
    fn shuffling_starts_with_uncharted_tracks() {
        let mut library =
            library(&["x/1 | A | X", "x/2 | A | X", "x/3 | A | X", "x/4 | A | X", "x/5 | A | X"]);
        // A copy.
        library.songs.get_mut(&5).unwrap().track = 104;
        library.heard(101, 1);
        library.heard(102, 1);
        let shuffled = |count, except: &[i64]| -> Vec<i64> {
            let except = except.iter().copied().collect();
            library.shuffled(count, &except, 0).iter().map(|song| song.track).collect()
        };
        let all = shuffled(9, &[]);
        assert_eq!(all.len(), 4);
        assert!(all[..2].contains(&103) && all[..2].contains(&104), "{all:?}");
        assert_eq!(shuffled(1, &[103]), [104]);
    }

    #[test]
    fn shuffling_leaves_out_what_rests_or_was_retired() {
        let mut library = library(&["x/1 | A | X", "x/2 | A | X", "x/3 | A | X"]);
        library.judged(&HashSet::from([101]), Verdict::Rest, 0);
        library.judged(&HashSet::from([102]), Verdict::Retire, 0);
        let shuffled = |library: &Library, now| -> Vec<i64> {
            let mut tracks: Vec<i64> =
                library.shuffled(9, &HashSet::new(), now).iter().map(|song| song.track).collect();
            tracks.sort();
            tracks
        };
        assert_eq!(shuffled(&library, 0), [103]);
        // Until the rest runs out.
        assert_eq!(shuffled(&library, REST_MS), [101, 103]);
        library.judged(&HashSet::from([102]), Verdict::Back, 1);
        assert_eq!(shuffled(&library, 0), [102, 103]);
    }
}
