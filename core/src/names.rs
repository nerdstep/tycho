//! Comparing names that are spelled differently but mean the same.

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Text to search in, where case, accents, spaces and punctuation don't matter: "wutang" finds
/// "Wu-Tang Clan". "&" counts as "and".
#[derive(Debug, Default)]
pub struct Words {
    text: String,
    /// Where in it a word starts.
    starts: Vec<u32>,
}

impl Words {
    pub fn new(fields: &[&str]) -> Self {
        let mut words = Self::default();
        for field in fields {
            words.add(field);
        }
        words
    }

    fn add(&mut self, field: &str) {
        let mut inside = false;
        for c in field.nfkd().filter(|c| !is_combining_mark(*c)) {
            let is_letter = c.is_alphanumeric();
            if c == '&' || (is_letter && !inside) {
                self.starts.push(self.text.len() as u32);
            }
            if c == '&' {
                self.text.push_str("and");
            } else if is_letter {
                self.text.extend(c.to_lowercase());
            }
            // "Don't" is one word.
            inside = is_letter || (inside && matches!(c, '\'' | '’'));
        }
    }

    /// Whether `word` is there, at the start of one of the words.
    pub fn has(&self, word: &str) -> bool {
        self.starts.iter().any(|start| self.text[*start as usize..].starts_with(word))
    }
}

/// Only the letters and digits, in lowercase and without accents.
fn plain(text: &str) -> String {
    Words::new(&[text]).text
}

/// What someone typed, for `Words::has`.
pub fn words(query: &str) -> Vec<String> {
    query.split_whitespace().map(plain).filter(|word| !word.is_empty()).collect()
}

/// The same for names that only differ in case, punctuation, accents or a leading "The".
pub fn key(name: &str) -> String {
    let name = name.trim();
    let rest = match name.get(..4) {
        Some(start) if start.eq_ignore_ascii_case("the ") => &name[4..],
        _ => name,
    };
    plain(rest)
}

/// Takes "[Disc 2]", "(CD2 - The Other Side)" or "Disc 2" off the end of an album's name.
pub fn split_disc(name: &str) -> (&str, Option<u32>) {
    let name = name.trim();
    if name.ends_with([')', ']'])
        && let Some(at) = name.rfind(['(', '['])
        && let Some((disc, _)) = disc(&name[at + 1..name.len() - 1])
    {
        return (name[..at].trim_end(), Some(disc));
    }
    // Without brackets, nothing can follow the number.
    for (at, _) in name.char_indices() {
        let (before, rest) = name.split_at(at);
        if !before.ends_with(char::is_alphanumeric)
            && let Some((disc, "")) = disc(rest)
        {
            return (before.trim_end_matches([' ', '-', ',', ':']), Some(disc));
        }
    }
    (name, None)
}

/// The number in "Disc 2", and what follows it.
fn disc(text: &str) -> Option<(u32, &str)> {
    let rest = ["disc", "disk", "cd"].iter().find_map(|word| {
        let start = text.get(..word.len())?;
        start.eq_ignore_ascii_case(word).then(|| &text[word.len()..])
    })?;
    let rest = rest.trim_start_matches([' ', '#', '.']);
    let (number, rest) =
        rest.split_at(rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len()));
    let number = number.parse().ok().filter(|number| (1..100).contains(number))?;
    Some((number, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spellings_of_a_name_are_the_same() {
        assert_eq!(key("KoRn"), key("Korn"));
        assert_eq!(key("The Prodigy"), key("Prodigy"));
        assert_eq!(key("Drum & Bass"), key("Drum and Bass"));
        assert_eq!(key("Hip-Hop"), key("Hip Hop"));
        assert_eq!(key("Björk"), key("Bjork"));
        assert_ne!(key("The Knife"), key("The Fugees"));
    }

    #[test]
    fn names_in_other_scripts_stay() {
        assert_ne!(key("Кино"), key("Аквариум"));
        assert_eq!(key("The"), "the");
    }

    #[test]
    fn words_are_found_where_they_start() {
        let has = |text: &str, query: &str| {
            let text = Words::new(&[text]);
            words(query).iter().all(|word| text.has(word))
        };
        assert!(has("Wu-Tang Clan", "wutang"));
        assert!(has("Wu-Tang Clan", "tang WU"));
        assert!(has("Outside the Wall", "wall"));
        assert!(!has("Swallow", "wall"));
        assert!(has("Don't Stop", "dont"));
        assert!(!has("Don't Stop", "t"));
        assert!(has("Early Days & Latter Days", "and latter"));
        assert!(has("Sigur Rós", "ros"));
    }

    #[test]
    fn discs_come_off_the_end() {
        assert_eq!(split_disc("The Wall [Disc 1]"), ("The Wall", Some(1)));
        assert_eq!(split_disc("The E.N.D.[Deluxe] [CD2]"), ("The E.N.D.[Deluxe]", Some(2)));
        assert_eq!(split_disc("Ummagumma Disc 2"), ("Ummagumma", Some(2)));
        assert_eq!(split_disc("Vegetarians (Disc1 - Trance Side)"), ("Vegetarians", Some(1)));
        assert_eq!(split_disc("CD 2"), ("", Some(2)));

        let others =
            ["Disc A: The Soft Core", "Best of 2", "Discovery", "Vol. 1 & 2", "ABCD 1", "É"];
        for name in others {
            assert_eq!(split_disc(name), (name, None));
        }
    }
}
