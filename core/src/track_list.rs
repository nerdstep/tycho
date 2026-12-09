//! An album's track list as a site has it, and which of someone's songs each listed one is.
//!
//! A song is paired by its title first, or by what its title was before it was cut short. Only
//! when both have as many songs, and the titles paired so far are in the same places, are the
//! rest paired by their places, and then only if their lengths say it's the same order.

use crate::names;

/// A song as a site lists it on an album.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// Counted from 1.
    pub disc: u32,
    /// Its place on its disc, counted from 1.
    pub number: u32,
    pub title: String,
    /// Who it's credited to there, which on a compilation is each song's own artist.
    pub artist: String,
    /// Those it features, whom MusicBrainz credits rather than putting them in the title:
    /// "Ersguterjunge" by "Bushido feat. Baba Saad & Bushido".
    pub featured: Option<String>,
    pub duration_ms: Option<u64>,
}

impl Listed {
    /// The whole of a title that was cut short, if this is it: its title, or its title with those
    /// it features, written the way the cut one starts to.
    pub fn whole(&self, cut: &str) -> Option<String> {
        if is_cut(cut, &self.title) {
            return Some(self.title.clone());
        }
        let featured = self.featured.as_deref()?;
        // Two guests can be the other way around: "Baba Saad and Bass Sultan Hengzt".
        let swapped = featured.split_once(" & ").map(|(one, other)| format!("{other} & {one}"));
        let guests = std::iter::once(featured).chain(swapped.as_deref());
        // However the cut one wrote it, it's written "feat.", as is usual.
        let words = ["feat.", "ft.", "featuring"];
        guests
            .flat_map(|guests| words.iter().map(move |word| (word, guests)))
            .find(|(word, guests)| is_cut(cut, &format!("{} ({word} {guests})", self.title)))
            .map(|(_, guests)| format!("{} (feat. {guests})", self.title))
    }

    /// Its own title, with those it features, for a title cut inside brackets that goes on
    /// another way here: "Kors (Skit) (feat. Se Left Crowd)" for "Kors (Feat. Se Left Crowd) (Sk".
    /// Only when the two are the same before their brackets.
    pub fn instead(&self, cut: &str) -> Option<String> {
        let before = |title: &str| {
            names::key(unfeatured(title.split(['(', '[']).next().unwrap_or_default()))
        };
        let ours = before(cut);
        if !is_open(cut) || ours.is_empty() || before(&self.title) != ours {
            return None;
        }
        Some(match &self.featured {
            Some(featured) if !names::key(&self.title).contains(&names::key(featured)) => {
                format!("{} (feat. {featured})", self.title)
            }
            _ => self.title.clone(),
        })
    }
}

/// A title with its guests written the usual way: "Ewige Nacht (Feat. Azad Chaker)" and
/// "Song (ft. Someone)" are "Ewige Nacht (feat. Azad Chaker)" and "Song (feat. Someone)".
pub fn with_feat(title: &str) -> String {
    let lower = title.to_ascii_lowercase();
    for word in ["featuring", "feat.", "feat", "ft.", "ft"] {
        for open in ['(', '['] {
            if let Some(at) = lower.find(&format!("{open}{word} ")) {
                let rest = &title[at + 1 + word.len()..];
                return format!("{}{open}feat.{rest}", &title[..at]);
            }
        }
    }
    title.to_owned()
}

/// A title with its guests written the usual way, "Song (feat. Someone)", if it writes them
/// another way: "Song Ft. (Someone)", "Song (Featuring Someone)" or "Song ft. Someone (Remix)".
/// One that ends inside brackets was cut short, which is another question.
pub fn usual_guests(title: &str) -> Option<String> {
    if is_open(title) {
        return None;
    }
    let lower = title.to_ascii_lowercase();
    let words = ["featuring", "feat.", "feat", "ft.", "ft"];
    // The word before the brackets.
    for word in words {
        for open in ['(', '['] {
            let written = format!(" {word} {open}");
            if let Some(at) = lower.find(&written) {
                let rest = &title[at + written.len()..];
                return Some(format!("{} {open}feat. {rest}", &title[..at]));
            }
        }
    }
    // Another way inside the brackets.
    let bracketed = with_feat(title);
    if bracketed != title {
        return Some(bracketed);
    }
    // No brackets, up to the next ones if there are any.
    for word in words {
        let written = format!(" {word} ");
        let Some(at) = lower.find(&written) else { continue };
        let before = title[..at].trim_end();
        let inside = before.matches(['(', '[']).count() > before.matches([')', ']']).count();
        // "50 Ft. Queenie" is a song's name.
        if before.is_empty() || inside || before.ends_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        let rest = &title[at + written.len()..];
        // Up to the next brackets, or a " - " that goes on about the song.
        let end = [" (", " [", " - "].iter().filter_map(|stop| rest.find(stop)).min();
        let end = end.unwrap_or(rest.len());
        let (guests, after) = rest.split_at(end);
        if !guests.trim().is_empty() {
            return Some(format!("{before} (feat. {}){after}", guests.trim()));
        }
    }
    None
}

/// A title cut inside brackets, without them: "Wenn Wir Kommen (Feat. Baba Sa" is "Wenn Wir
/// Kommen", and "Kors (Feat. Se Left Crowd) (Sk" is "Kors (Feat. Se Left Crowd)".
pub fn without_cut(title: &str) -> Option<String> {
    let at = title.rfind(['(', '['])?;
    let kept = unfeatured(&title[..at]);
    (!kept.is_empty() && !title[at..].contains([')', ']'])).then(|| kept.to_owned())
}

/// The start of a title without the "Ft." it ends with, which said who came next: "NYC
/// Everything Ft. (Method Man" starts "NYC Everything".
pub fn unfeatured(start: &str) -> &str {
    let start = start.trim_end();
    let Some((rest, last)) = start.rsplit_once(' ') else { return start };
    let is_feat =
        ["ft", "ft.", "feat", "feat.", "featuring", "with"].contains(&last.to_lowercase().as_str());
    if is_feat { rest.trim_end() } else { start }
}

/// One of someone's songs, as it's compared with a track list, in the album's order.
#[derive(Debug, Clone, Copy)]
pub struct Ours<'a> {
    pub title: Option<&'a str>,
    pub duration_ms: u64,
}

/// The longest title the oldest kind of tag holds. Many titles were cut off there.
pub const CUT_AT: usize = 30;
/// Two lengths closer than this are the same song's.
const CLOSE_MS: u64 = 4000;
/// How many of the songs whose lengths are known have to agree, for their places to count.
const IN_ORDER: f64 = 0.8;

/// Whether a title is as long as the oldest kind of tag holds: 30 characters, or 29 that end
/// inside brackets, cut just before a space that was then taken off, as "Gangbang (Feat. Baba
/// Saad and" was. Only 2 titles of 29 in the collection it's designed against end inside
/// brackets, against 23 of 30.
pub fn is_cut_length(title: &str) -> bool {
    match title.chars().count() {
        CUT_AT => true,
        length => length + 1 == CUT_AT && is_open(title),
    }
}

/// Whether a title ends inside brackets.
pub fn is_open(title: &str) -> bool {
    title.matches('(').count() > title.matches(')').count()
        || title.matches('[').count() > title.matches(']').count()
}

/// Whether `theirs` is what `ours` said before it was cut short, give or take case and
/// punctuation. Cut just before a closing bracket, the two have the same letters.
pub fn is_cut(ours: &str, theirs: &str) -> bool {
    let (ours_key, theirs_key) = (names::key(ours), names::key(theirs));
    is_cut_length(ours)
        && theirs.chars().count() > CUT_AT
        && !ours_key.is_empty()
        && theirs_key.starts_with(&ours_key)
}

/// Which listed song each of ours is, by its place in `listed`, where that can be told.
pub fn pair(ours: &[Ours], listed: &[Listed]) -> Vec<Option<usize>> {
    let mut pairs: Vec<Option<usize>> = vec![None; ours.len()];
    let mut used = vec![false; listed.len()];
    let apart = |song: &Ours, entry: &Listed| {
        entry.duration_ms.map_or(u64::MAX, |theirs| theirs.abs_diff(song.duration_ms))
    };
    for (at, song) in ours.iter().enumerate() {
        let Some(title) = song.title else { continue };
        let fits = |entry: &Listed| {
            names::key(title) == names::key(&entry.title) || entry.whole(title).is_some()
        };
        let found: Vec<usize> =
            (0..listed.len()).filter(|i| !used[*i] && fits(&listed[*i])).collect();
        // Of a few with one name, the one in the same place, or else the closest in length.
        let pick = if found.contains(&at) {
            Some(at)
        } else {
            found.into_iter().min_by_key(|i| apart(song, &listed[*i]))
        };
        if let Some(i) = pick {
            pairs[at] = Some(i);
            used[i] = true;
        }
    }

    let in_place = pairs.iter().enumerate().all(|(at, pair)| pair.is_none_or(|i| i == at));
    if ours.len() != listed.len() || !in_place {
        return pairs;
    }
    let measured: Vec<bool> = ours
        .iter()
        .zip(listed)
        .filter(|(song, entry)| song.duration_ms > 0 && entry.duration_ms.is_some())
        .map(|(song, entry)| apart(song, entry) <= CLOSE_MS)
        .collect();
    let close = measured.iter().filter(|close| **close).count();
    let titled = pairs.iter().flatten().count();
    let same_order = if measured.len() >= 2 {
        close as f64 >= measured.len() as f64 * IN_ORDER
    } else {
        // Without lengths, only titles in their places can say it.
        titled >= 2
    };
    if same_order {
        for (at, pair) in pairs.iter_mut().enumerate() {
            if pair.is_none() && !used[at] {
                *pair = Some(at);
            }
        }
    }
    pairs
}

/// How well a track list fits the songs: how many pair up, and whether it has as many.
pub fn fit(ours: &[Ours], listed: &[Listed]) -> (usize, bool) {
    let paired = pair(ours, listed).iter().flatten().count();
    (paired, ours.len() == listed.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(titles: &[(&str, u64)]) -> Vec<Listed> {
        (1..)
            .zip(titles)
            .map(|(number, (title, seconds))| Listed {
                disc: 1,
                number,
                title: (*title).to_owned(),
                artist: "A".into(),
                featured: None,
                duration_ms: (*seconds > 0).then_some(seconds * 1000),
            })
            .collect()
    }

    fn ours<'a>(songs: &[(Option<&'a str>, u64)]) -> Vec<Ours<'a>> {
        songs
            .iter()
            .map(|(title, seconds)| Ours { title: *title, duration_ms: seconds * 1000 })
            .collect()
    }

    #[test]
    fn a_cut_title_is_the_start_of_the_whole_one() {
        assert!(is_cut(
            "Ersguterjunge (Feat. Baba Saad",
            "Ersguterjunge (feat. Baba Saad & Bushido)"
        ));
        assert!(!is_cut("Ersguterjunge", "Ersguterjunge (feat. Baba Saad)"));
        assert_eq!(
            without_cut("Wenn Wir Kommen (Feat. Baba Sa").as_deref(),
            Some("Wenn Wir Kommen")
        );
        let skit = without_cut("Kors (Feat. Se Left Crowd) (Sk");
        assert_eq!(skit.as_deref(), Some("Kors (Feat. Se Left Crowd)"));
        assert_eq!(without_cut("Closed (Mix)"), None);
        // Its guests' word goes with them.
        let nyc = without_cut("NYC Everything Ft. (Method Man");
        assert_eq!(nyc.as_deref(), Some("NYC Everything"));
        assert_eq!(without_cut("Gift (Live"), Some("Gift".to_owned()));
        assert_eq!(without_cut("(Feat. Someone Who Has A Long N"), None);
        // Cut before a space, which was taken off.
        let gangbang = "Gangbang (feat. Baba Saad and Bushido)";
        assert!(is_cut("Gangbang (Feat. Baba Saad and", gangbang));
        assert!(!is_cut("A Whole Title of 29 Character", "A Whole Title of 29 Characters Or More"));
        assert!(!is_cut("Narrative Of Soul Against Soul", "Narrative of Soul Against Soul"));
    }

    #[test]
    fn songs_pair_by_title_wherever_they_are() {
        let theirs = listed(&[("One", 100), ("Two", 200), ("Three", 300)]);
        let songs = ours(&[(Some("Three"), 300), (Some("one"), 100)]);
        assert_eq!(pair(&songs, &theirs), [Some(2), Some(0)]);
    }

    #[test]
    fn untitled_songs_pair_by_place_when_lengths_agree() {
        let theirs = listed(&[("One", 100), ("Two", 200), ("Three", 300)]);
        let songs = ours(&[(None, 101), (Some("Two"), 199), (None, 302)]);
        assert_eq!(pair(&songs, &theirs), [Some(0), Some(1), Some(2)]);
        // Another order, or other lengths, isn't the same album.
        let other = ours(&[(None, 250), (None, 50), (None, 302)]);
        assert_eq!(pair(&other, &theirs), [None, None, None]);
        let moved = ours(&[(Some("Two"), 200), (None, 100), (None, 300)]);
        assert_eq!(pair(&moved, &theirs), [Some(1), None, None]);
    }

    #[test]
    fn without_lengths_titles_have_to_say_the_order() {
        let theirs = listed(&[("One", 0), ("Two", 0), ("Three", 0), ("Four", 0)]);
        let two = ours(&[(Some("One"), 1), (Some("Two"), 1), (Some("01 X"), 1), (None, 1)]);
        assert_eq!(pair(&two, &theirs), [Some(0), Some(1), Some(2), Some(3)]);
        let one = ours(&[(Some("One"), 1), (None, 1), (None, 1), (None, 1)]);
        assert_eq!(pair(&one, &theirs), [Some(0), None, None, None]);
    }

    #[test]
    fn a_cut_title_pairs_with_the_whole_one() {
        let theirs = listed(&[("Hoffnung Stirbt Zuletzt (feat. Someone Else)", 200)]);
        let songs = ours(&[(Some("Hoffnung Stirbt Zuletzt (Feat."), 0)]);
        assert_eq!(pair(&songs, &theirs), [Some(0)]);
        assert_eq!(fit(&songs, &theirs), (1, true));
    }

    #[test]
    fn guests_written_another_way_are_written_the_usual_way() {
        let usual = |title: &str| usual_guests(title);
        assert_eq!(
            usual("Da Rockwilder Ft. (Redman)").as_deref(),
            Some("Da Rockwilder (feat. Redman)")
        );
        assert_eq!(usual("Song (Featuring Someone)").as_deref(), Some("Song (feat. Someone)"));
        assert_eq!(usual("Song [Ft Someone]").as_deref(), Some("Song [feat. Someone]"));
        let unbracketed = usual("Song ft. Someone & Other (Remix)");
        assert_eq!(unbracketed.as_deref(), Some("Song (feat. Someone & Other) (Remix)"));
        assert_eq!(usual("Song Feat Someone").as_deref(), Some("Song (feat. Someone)"));
        let remix = usual("Ghosts 'n' Stuff feat. Rob Swire - Nero Remix");
        assert_eq!(remix.as_deref(), Some("Ghosts 'n' Stuff (feat. Rob Swire) - Nero Remix"));
        // Already usual, a name, a word inside another, or cut short.
        assert_eq!(usual("Song (feat. Someone)"), None);
        assert_eq!(usual("50 Ft. Queenie"), None);
        assert_eq!(usual("Defeat the Purpose"), None);
        assert_eq!(usual("Feat of Strength"), None);
        assert_eq!(usual("Song (Remix ft. Someone)"), None);
        assert_eq!(usual("Supermodel Ft. (Ghostface Kill"), None);
    }

    #[test]
    fn guests_are_written_the_usual_way() {
        let mut entry = listed(&[("Ersguterjunge", 0)]).remove(0);
        entry.featured = Some("Baba Saad".into());
        let whole = entry.whole("Ersguterjunge (Feat. Baba Saad");
        assert_eq!(whole.as_deref(), Some("Ersguterjunge (feat. Baba Saad)"));
        // And with two guests the other way around.
        let mut gangbang = listed(&[("Gangbang", 0)]).remove(0);
        gangbang.featured = Some("Bass Sultan Hengzt & Baba Saad".into());
        let whole = gangbang.whole("Gangbang (Feat. Baba Saad and");
        assert_eq!(whole.as_deref(), Some("Gangbang (feat. Baba Saad & Bass Sultan Hengzt)"));
        assert_eq!(with_feat("Kors (Feat. Se Left Crowd)"), "Kors (feat. Se Left Crowd)");
        assert_eq!(with_feat("Song [Ft Someone] (Remix)"), "Song [feat. Someone] (Remix)");
        assert_eq!(with_feat("Defeated (Live)"), "Defeated (Live)");
    }

    #[test]
    fn a_title_that_goes_on_another_way_is_taken_instead() {
        let mut skit = listed(&[("Kors (Skit)", 0)]).remove(0);
        skit.featured = Some("Se Left Crowd".into());
        let cut = "Kors (Feat. Se Left Crowd) (Sk";
        assert_eq!(skit.whole(cut), None);
        assert_eq!(skit.instead(cut).as_deref(), Some("Kors (Skit) (feat. Se Left Crowd)"));
        let nyc = listed(&[("NYC Everything (Remix)", 0)]).remove(0);
        let theirs = nyc.instead("NYC Everything Ft. (Method Man");
        assert_eq!(theirs.as_deref(), Some("NYC Everything (Remix)"));
        // Another song, or a title that wasn't cut inside brackets.
        assert_eq!(skit.instead("Korsika (Feat. Se Left Crowd) ("), None);
        assert_eq!(skit.instead("Kors Kors Kors Kors Kors Kors K"), None);
    }

    #[test]
    fn those_it_features_make_a_title_whole() {
        // As MusicBrainz has it, with the guests in the credit.
        let mut entry = listed(&[("3 Freaks", 0)]).remove(0);
        entry.featured = Some("Keak da Sneak & Turf Talk".into());
        assert_eq!(
            entry.whole("3 Freaks (Feat Keak Da Sneak a").as_deref(),
            Some("3 Freaks (feat. Keak da Sneak & Turf Talk)")
        );
        assert_eq!(entry.whole("3 Freaks (ft. Someone Else, an"), None);
        // Written with "and" where the site has "&", which is the same.
        let mut anded = listed(&[("Feuersturm", 0)]).remove(0);
        anded.featured = Some("Azad & Bob Someone".into());
        assert_eq!(
            anded.whole("Feuersturm (Feat. Azad and Bob").as_deref(),
            Some("Feuersturm (feat. Azad & Bob Someone)")
        );
        let songs = ours(&[(Some("3 Freaks (Feat Keak Da Sneak a"), 0)]);
        assert_eq!(pair(&songs, std::slice::from_ref(&entry)), [Some(0)]);
    }
}
