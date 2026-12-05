//! Keeps the history while music plays.

use anyhow::Result;

use crate::{
    db::Db,
    heard,
    player::{Event, Item},
};

/// A crash loses no more than this.
const SAVE_EVERY_MS: u64 = 30_000;

/// Turns what the player says into plays in the database.
#[derive(Default)]
pub struct Recorder(Option<Play>);

/// The play that's going on.
struct Play {
    id: i64,
    item: Item,
    /// How much of it is saved.
    saved_ms: u64,
    heard: bool,
}

impl Recorder {
    /// Returns the track if this is the moment that it counts as heard.
    pub fn record(&mut self, db: &Db, event: &Event) -> Result<Option<i64>> {
        match event {
            Event::Started(item) => {
                self.0 = None;
                let id = db.start_play(item.track, item.from)?;
                self.0 = Some(Play { id, item: item.clone(), saved_ms: 0, heard: false });
                Ok(None)
            }
            Event::Progress { listened_ms, .. } => {
                let Some(play) = &mut self.0 else { return Ok(None) };
                let now_heard = !play.heard && heard(*listened_ms, play.item.duration_ms);
                if now_heard || *listened_ms >= play.saved_ms + SAVE_EVERY_MS {
                    db.save_play(play.id, *listened_ms, play.heard || now_heard, None)?;
                    play.saved_ms = *listened_ms;
                    play.heard |= now_heard;
                }
                Ok(now_heard.then_some(play.item.track))
            }
            Event::Ended { listened_ms, duration_ms, how, .. } => {
                let Some(play) = self.0.take() else { return Ok(None) };
                let now_heard = !play.heard && heard(*listened_ms, *duration_ms);
                db.save_play(play.id, *listened_ms, play.heard || now_heard, Some(*how))?;
                Ok(now_heard.then_some(play.item.track))
            }
            Event::NoDevice(_) | Event::Done { .. } => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Ended, From, tests::with_songs};

    fn progress(listened_ms: u64) -> Event {
        Event::Progress { id: 1, position_ms: listened_ms, listened_ms, paused: false }
    }

    fn ended(listened_ms: u64, duration_ms: u64) -> Event {
        Event::Ended { id: 1, listened_ms, duration_ms, how: Ended::Skipped, error: None }
    }

    #[test]
    fn a_play_is_saved_as_it_goes() {
        let db = with_songs(&["music/a.mp3"]);
        let song = db.songs().unwrap().remove(0);
        let item = Item { duration_ms: 100_000, ..Item::new(&song, From::Picked) };
        let mut recorder = Recorder::default();
        let mut after = |event: Event| {
            let heard = recorder.record(&db, &event).unwrap().is_some();
            let play = db.history(1).unwrap().remove(0);
            (heard, play.listened_ms, play.heard, play.ended_by)
        };

        assert_eq!(after(Event::Started(item)), (false, 0, false, None));
        assert_eq!(after(progress(29_000)), (false, 0, false, None));
        assert_eq!(after(progress(30_500)), (false, 30_500, false, None));
        assert_eq!(after(progress(49_000)), (false, 30_500, false, None));
        // Right away, and said once.
        assert_eq!(after(progress(50_000)), (true, 50_000, true, None));
        assert_eq!(after(progress(51_000)), (false, 50_000, true, None));
        // It turns out to be longer, but what's charted stays charted.
        let skipped = Some("skipped".to_owned());
        assert_eq!(after(ended(70_000, 200_000)), (false, 70_000, true, skipped));
        assert_eq!(db.totals().unwrap().charted, 1);
    }

    #[test]
    fn a_shorter_file_than_expected_can_still_be_heard() {
        let db = with_songs(&["music/a.mp3"]);
        let song = db.songs().unwrap().remove(0);
        let item = Item { duration_ms: 400_000, ..Item::new(&song, From::Picked) };
        let mut recorder = Recorder::default();
        recorder.record(&db, &Event::Started(item)).unwrap();
        assert_eq!(recorder.record(&db, &ended(120_000, 120_000)).unwrap(), Some(song.track));
    }
}
