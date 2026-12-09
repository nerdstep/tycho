//! Tycho's library, history and player. `PLAN.md` has the design behind them.

pub mod cover_art;
mod covers;
mod db;
mod deck;
pub mod discogs;
mod fingerprint;
mod library;
pub mod lookup;
mod names;
pub mod panel;
pub mod player;
mod queue;
mod recorder;
mod region;
mod scan;
pub mod signal;
mod source;
mod tags;
pub mod tidy;
pub mod track_list;

pub use covers::{Covers, Measured, as_jpeg, keep, measure, measure_file};
pub use db::{Db, Ended, Fix, From, LeftOut, PastPlay, REST_MS, Song, Totals, Verdict, now};
pub use deck::{Change, Deck, State};
pub use library::{Album, Library, Matches};
pub use queue::Queue;
pub use recorder::Recorder;
pub use region::Region;
pub use scan::{Scan, scan};
pub use source::Source;

/// Half of a track, or this much of a long one, counts as having heard it.
const HEARD_MS: u64 = 4 * 60 * 1000;

/// Whether that much listening counts as having heard the track.
pub fn heard(listened_ms: u64, duration_ms: u64) -> bool {
    listened_ms >= enough_ms(duration_ms)
}

/// How much of a track has to be listened to. Without a known duration, only the fixed limit can
/// tell.
pub fn enough_ms(duration_ms: u64) -> u64 {
    match duration_ms {
        0 => HEARD_MS,
        duration => HEARD_MS.min(duration.div_ceil(2)),
    }
}

#[cfg(test)]
mod tests {
    use super::heard;

    #[test]
    fn half_a_track_is_heard() {
        assert!(!heard(89_999, 180_000));
        assert!(heard(90_000, 180_000));
    }

    #[test]
    fn four_minutes_of_a_mix_are_heard() {
        assert!(!heard(239_999, 3_600_000));
        assert!(heard(240_000, 3_600_000));
    }

    #[test]
    fn nothing_is_not_heard() {
        assert!(!heard(0, 0));
        assert!(!heard(0, 1));
    }
}
