//! Looking albums up online, at MusicBrainz, once someone has said yes to it.
//!
//! Only the names of the album and its artist are sent. MusicBrainz asks for no more than one
//! request a second, and for a name that says what's asking.

use std::{
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::names;

const SEARCH: &str = "https://musicbrainz.org/ws/2/release-group";
const AGENT: &str = concat!("Tycho/", env!("CARGO_PKG_VERSION"), " (a music player)");
const APART: Duration = Duration::from_millis(1100);

/// An album as MusicBrainz knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub title: String,
    pub artist: String,
    /// When it first came out.
    pub year: Option<u16>,
    /// Its release group, to find it there again.
    pub id: String,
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
        if let Some(known) = best(&search(&query)?, artist, title)? {
            return Ok(Some(known));
        }
    }
    Ok(None)
}

/// A title without "EP" or "LP" at its end, or what's in brackets there.
fn plain_title(title: &str) -> &str {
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

/// When MusicBrainz turns requests away for a while, as it does when it has too much to do.
#[derive(Debug)]
pub struct Busy;

impl std::fmt::Display for Busy {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("MusicBrainz is too busy right now. Try again in a minute.")
    }
}

impl std::error::Error for Busy {}

/// How often to ask while MusicBrainz is too busy, which takes about 20 seconds in all.
const TRIES: u64 = 6;

/// Asks, and again a little later while MusicBrainz is too busy, as it asks clients to. It says
/// how long to wait, and Tycho waits a little longer each time.
fn search(query: &str) -> Result<String> {
    let agent: ureq::Agent =
        ureq::Agent::config_builder().http_status_as_error(false).build().into();
    for tries in 1..=TRIES {
        wait_turn();
        let mut answer = agent
            .get(SEARCH)
            .header("User-Agent", AGENT)
            .header("Accept", "application/json")
            .query("query", query)
            .query("limit", "10")
            .call()
            .context("MusicBrainz couldn't be reached")?;
        let status = answer.status().as_u16();
        match status {
            200 => return Ok(answer.body_mut().read_to_string()?),
            503 if tries < TRIES => {
                let asked = answer.headers().get("retry-after");
                let asked = asked.and_then(|value| value.to_str().ok()?.trim().parse().ok());
                thread::sleep(Duration::from_secs(asked.unwrap_or(1).max(1) + tries));
            }
            503 => break,
            status => anyhow::bail!("MusicBrainz answered with an error ({status})"),
        }
    }
    Err(Busy.into())
}

/// No sooner than a second after the last one.
fn wait_turn() {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(at) = *last {
        let since = at.elapsed();
        if since < APART {
            thread::sleep(APART - since);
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
        year: year(&group),
        artist: group
            .credit
            .iter()
            .map(|credit| credit.name.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        title: group.title,
        id: group.id,
    }))
}

#[cfg(test)]
mod tests {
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
        assert_eq!((known.year, known.id.as_str()), (Some(2010), "a"));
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
