//! Families of genres, as the star field has a region for each.
//!
//! Genre tags are spelled in many ways ("Rap & Hip-Hop", "hip hop", "Hip-Hop/Rap"), and a
//! collection has dozens of them. A few families are enough to find your way around.

use serde::Serialize;

use crate::names;

/// In the order they go around the star field, so neighbors sound a little alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Region {
    Rock,
    Punk,
    Metal,
    Electronic,
    HipHop,
    Reggae,
    Soul,
    Roots,
    Classical,
    Soundtrack,
    Other,
}

/// Parts of a genre's name, and the family it belongs to. The first one found wins, so those
/// inside another come first: "trip hop" isn't hip hop, and "dancehall" isn't dance.
const PARTS: &[(&str, Region)] = &[
    ("soundtrack", Region::Soundtrack),
    ("score", Region::Soundtrack),
    ("film", Region::Soundtrack),
    ("videogame", Region::Soundtrack),
    ("triphop", Region::Electronic),
    ("hiphop", Region::HipHop),
    ("rap", Region::HipHop),
    ("gangsta", Region::HipHop),
    ("grime", Region::HipHop),
    ("happyhardcore", Region::Electronic),
    ("hardcoretechno", Region::Electronic),
    ("metal", Region::Metal),
    ("grindcore", Region::Metal),
    ("deathcore", Region::Metal),
    ("thrash", Region::Metal),
    ("doom", Region::Metal),
    ("sludge", Region::Metal),
    ("djent", Region::Metal),
    ("punk", Region::Punk),
    ("hardcore", Region::Punk),
    ("emo", Region::Punk),
    ("dancehall", Region::Reggae),
    ("dubstep", Region::Electronic),
    ("reggae", Region::Reggae),
    ("dub", Region::Reggae),
    ("ska", Region::Reggae),
    ("electr", Region::Electronic),
    ("techno", Region::Electronic),
    ("trance", Region::Electronic),
    ("house", Region::Electronic),
    ("drumandbass", Region::Electronic),
    ("dnb", Region::Electronic),
    ("jungle", Region::Electronic),
    ("break", Region::Electronic),
    ("ambient", Region::Electronic),
    ("idm", Region::Electronic),
    ("goa", Region::Electronic),
    ("glitch", Region::Electronic),
    ("dance", Region::Electronic),
    ("edm", Region::Electronic),
    ("garage", Region::Electronic),
    ("downtempo", Region::Electronic),
    ("chill", Region::Electronic),
    ("industrial", Region::Electronic),
    ("synth", Region::Electronic),
    ("rock", Region::Rock),
    ("grunge", Region::Rock),
    ("alternative", Region::Rock),
    ("indie", Region::Rock),
    ("shoegaze", Region::Rock),
    ("psychedelic", Region::Rock),
    ("prog", Region::Rock),
    ("newwave", Region::Rock),
    ("pop", Region::Soul),
    ("rnb", Region::Soul),
    ("randb", Region::Soul),
    ("rhythmandblues", Region::Soul),
    ("soul", Region::Soul),
    ("funk", Region::Soul),
    ("disco", Region::Soul),
    ("motown", Region::Soul),
    ("blues", Region::Roots),
    ("jazz", Region::Roots),
    ("country", Region::Roots),
    ("folk", Region::Roots),
    ("bluegrass", Region::Roots),
    ("americana", Region::Roots),
    ("swing", Region::Roots),
    ("gospel", Region::Roots),
    ("latin", Region::Roots),
    ("world", Region::Roots),
    ("classical", Region::Classical),
    ("orchestra", Region::Classical),
    ("symphon", Region::Classical),
    ("opera", Region::Classical),
    ("baroque", Region::Classical),
    ("choral", Region::Classical),
];

impl Region {
    /// The family of a genre tag.
    pub fn of(genre: &str) -> Self {
        let genre = names::key(genre);
        PARTS.iter().find(|(part, _)| genre.contains(part)).map_or(Self::Other, |(_, r)| *r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spellings_of_a_genre_are_one_family() {
        for genre in ["Hip Hop", "Rap & Hip-Hop", "Hip-Hop/Rap", "rap", "Gangsta Rap"] {
            assert_eq!(Region::of(genre), Region::HipHop, "{genre}");
        }
        for genre in ["Drum & Bass", "dubstep", "PsyTrance", "Ethnic Techno", "Dance & DJ"] {
            assert_eq!(Region::of(genre), Region::Electronic, "{genre}");
        }
    }

    #[test]
    fn a_genre_inside_another_doesnt_count() {
        assert_eq!(Region::of("Trip-Hop"), Region::Electronic);
        assert_eq!(Region::of("Dance Hall"), Region::Reggae);
        assert_eq!(Region::of("Melodic Death Metal"), Region::Metal);
        assert_eq!(Region::of("Punk Rock"), Region::Punk);
        assert_eq!(Region::of("Pop Punk"), Region::Punk);
        assert_eq!(Region::of("Classic Rock"), Region::Rock);
        assert_eq!(Region::of("Soundtracks"), Region::Soundtrack);
    }

    #[test]
    fn the_rest_is_other() {
        for genre in ["", "Other", "Remix", "Beat", "Podcast"] {
            assert_eq!(Region::of(genre), Region::Other, "{genre}");
        }
    }
}
