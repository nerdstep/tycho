use std::{
    fs,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
    thread::sleep,
    time::Duration,
};

use anyhow::{Result, bail};

use super::{
    output::{Breaker, Device, Feed},
    *,
};

const RATE: u32 = 8000;

/// Plays into memory, faster than a real device.
#[derive(Default)]
pub struct Fake {
    heard: Mutex<Vec<f32>>,
    /// How often opening it fails first.
    missing: AtomicU32,
    opened: AtomicU32,
    breaker: Mutex<Option<Breaker>>,
}

struct FakeDevice {
    playing: Arc<AtomicBool>,
    open: Arc<AtomicBool>,
}

impl Device for FakeDevice {
    fn play(&self) -> Result<()> {
        self.playing.store(true, Relaxed);
        Ok(())
    }

    fn pause(&self) -> Result<()> {
        self.playing.store(false, Relaxed);
        Ok(())
    }
}

impl Drop for FakeDevice {
    fn drop(&mut self) {
        self.open.store(false, Relaxed);
    }
}

impl Fake {
    pub fn opener(self: &Arc<Self>) -> Open {
        let fake = self.clone();
        Box::new(move |_, mut feed: Feed| {
            if fake.missing.load(Relaxed) > 0 {
                fake.missing.fetch_sub(1, Relaxed);
                bail!("unplugged");
            }
            fake.opened.fetch_add(1, Relaxed);
            *fake.breaker.lock().unwrap() = Some(feed.breaker());
            let device = FakeDevice {
                playing: Arc::new(AtomicBool::new(false)),
                open: Arc::new(AtomicBool::new(true)),
            };
            let (playing, open, fake) = (device.playing.clone(), device.open.clone(), fake.clone());
            std::thread::spawn(move || {
                let mut out = [0.0; 800];
                while open.load(Relaxed) {
                    if playing.load(Relaxed) {
                        feed.fill(&mut out, Duration::ZERO);
                        let audio = out.iter().step_by(2).filter(|s| **s != 0.0);
                        fake.heard.lock().unwrap().extend(audio);
                    }
                    sleep(Duration::from_millis(1));
                }
            });
            Ok(Box::new(device))
        })
    }

    /// How much was heard of the track with this sample in it.
    fn heard_ms(&self, sample: i16, rate: u32) -> u64 {
        let wanted = f32::from(sample) / 32768.0;
        let heard = self.heard.lock().unwrap();
        let frames = heard.iter().filter(|s| (**s - wanted).abs() < 1e-4).count();
        frames as u64 * 1000 / u64::from(rate)
    }
}

/// A file with the same sample all through, to recognize it by.
pub fn wav(folder: &Path, sample: i16, ms: u32, rate: u32) -> Item {
    let frames = rate / 1000 * ms;
    let mut file = b"RIFF".to_vec();
    file.extend((36 + frames * 2).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    file.extend(rate.to_le_bytes());
    file.extend((rate * 2).to_le_bytes());
    file.extend(b"\x02\0\x10\0data");
    file.extend((frames * 2).to_le_bytes());
    file.extend((0..frames).flat_map(|_| sample.to_le_bytes()));
    let path = folder.join(format!("{sample}.wav"));
    fs::write(&path, file).unwrap();
    item(path, u64::from(ms))
}

fn item(path: PathBuf, duration_ms: u64) -> Item {
    Item { id: 0, song: 0, track: 0, from: From::Picked, path, duration_ms }
}

fn damaged(folder: &Path, name: &str) -> Item {
    let path = folder.join(name);
    fs::write(&path, "not music").unwrap();
    item(path, 1000)
}

struct Setup {
    fake: Arc<Fake>,
    player: Player,
    events: Receiver<Event>,
    folder: tempfile::TempDir,
}

/// Their IDs count up from 1.
fn play(fake: Fake, items: impl FnOnce(&Path) -> Vec<Item>) -> Setup {
    let folder = tempfile::tempdir().unwrap();
    let fake = Arc::new(fake);
    let (player, events) = Player::start_with(fake.opener(), 1.0).unwrap();
    player.send(Command::Play(numbered(1, items(folder.path()))));
    Setup { fake, player, events, folder }
}

fn numbered(first: u64, items: Vec<Item>) -> Vec<Item> {
    (first..).zip(items).map(|(id, item)| Item { id, ..item }).collect()
}

impl Setup {
    fn next(&self) -> Event {
        self.events.recv_timeout(Duration::from_secs(20)).expect("the player got stuck")
    }

    fn wait_for(&self, wanted: impl Fn(&Event) -> bool) -> Event {
        loop {
            let event = self.next();
            if wanted(&event) {
                return event;
            }
            assert!(!matches!(event, Event::Done { .. }), "it ended too early");
        }
    }

    /// What's left until nothing plays anymore, as "ID, how, listened_ms".
    fn ends(&self) -> Vec<(u64, Ended, u64)> {
        let mut ends = Vec::new();
        let mut started = None;
        loop {
            match self.next() {
                Event::Started(item) => {
                    assert_eq!(started, None, "two tracks at once");
                    started = Some(item.id);
                }
                Event::Ended { id, how, listened_ms, .. } => {
                    assert!(started.is_none() || started == Some(id));
                    started = None;
                    ends.push((id, how, listened_ms));
                }
                Event::Done { .. } => return ends,
                _ => {}
            }
        }
    }
}

fn progressed(event: &Event) -> bool {
    matches!(event, Event::Progress { listened_ms: 200.., .. })
}

#[test]
fn a_list_plays_to_its_end_without_gaps() {
    let setup = play(Fake::default(), |dir| {
        vec![wav(dir, 1000, 3000, RATE), wav(dir, 2000, 500, RATE), wav(dir, 3000, 2500, RATE)]
    });
    let ends = setup.ends();
    assert_eq!(
        ends.iter().map(|e| (e.0, e.1)).collect::<Vec<_>>(),
        [(1, Ended::Finished), (2, Ended::Finished), (3, Ended::Finished)]
    );
    for ((_, _, listened), real) in ends.iter().zip([3000, 500, 2500]) {
        assert!(listened.abs_diff(real) <= 60, "{listened} instead of {real}");
    }
    assert!(ends.iter().map(|e| e.2).sum::<u64>().abs_diff(6000) <= 2);
    assert_eq!(setup.fake.heard_ms(1000, RATE), 3000);
    assert_eq!(setup.fake.heard_ms(2000, RATE), 500);
    assert_eq!(setup.fake.heard_ms(3000, RATE), 2500);
    // All through the same device.
    assert_eq!(setup.fake.opened.load(Relaxed), 1);
}

#[test]
fn another_sample_rate_gets_another_device() {
    let setup = play(Fake::default(), |dir| {
        vec![wav(dir, 1000, 1000, RATE), wav(dir, 2000, 1000, 2 * RATE)]
    });
    let ends = setup.ends();
    assert_eq!(ends, [(1, Ended::Finished, 1000), (2, Ended::Finished, 1000)]);
    assert_eq!(setup.fake.heard_ms(1000, RATE), 1000);
    assert_eq!(setup.fake.heard_ms(2000, 2 * RATE), 1000);
    assert_eq!(setup.fake.opened.load(Relaxed), 2);
}

#[test]
fn damaged_files_are_passed_over() {
    let setup = play(Fake::default(), |dir| {
        vec![
            damaged(dir, "a.mp3"),
            damaged(dir, "b.mp3"),
            wav(dir, 1000, 1000, RATE),
            damaged(dir, "c.mp3"),
            wav(dir, 2000, 1000, RATE),
            damaged(dir, "d.mp3"),
        ]
    });
    let ends = setup.ends();
    let hows: Vec<Ended> = ends.iter().map(|e| e.1).collect();
    use Ended::{Failed, Finished};
    assert_eq!(hows, [Failed, Failed, Finished, Failed, Finished, Failed]);
    assert_eq!(setup.fake.heard_ms(1000, RATE), 1000);
    assert_eq!(setup.fake.heard_ms(2000, RATE), 1000);
}

#[test]
fn an_empty_list_is_nothing() {
    let setup = play(Fake::default(), |_| Vec::new());
    // And it's still there for the next one.
    setup.player.send(Command::Play(numbered(1, vec![wav(setup.folder.path(), 1000, 500, RATE)])));
    assert_eq!(setup.ends(), [(1, Ended::Finished, 500)]);
}

#[test]
fn skipping_counts_only_what_was_heard() {
    let setup =
        play(Fake::default(), |dir| vec![wav(dir, 1000, 60_000, RATE), wav(dir, 2000, 1000, RATE)]);
    setup.wait_for(progressed);
    setup.player.send(Command::Next);
    let ends = setup.ends();
    assert_eq!((ends[0].0, ends[0].1), (1, Ended::Skipped));
    assert!(ends[0].2 > 0);
    assert_eq!((ends[1].0, ends[1].1), (2, Ended::Finished));
    // A moment can pass between the count and the skip. It must not be lost, but can end up
    // with the next track.
    let heard = setup.fake.heard_ms(1000, RATE) + setup.fake.heard_ms(2000, RATE);
    assert!((ends[0].2 + ends[1].2).abs_diff(heard) <= 2);
    assert_eq!(setup.fake.heard_ms(2000, RATE), 1000);
}

#[test]
fn skipping_the_last_track_ends_the_list() {
    let setup = play(Fake::default(), |dir| vec![wav(dir, 1000, 60_000, RATE)]);
    setup.wait_for(progressed);
    setup.player.send(Command::Next);
    assert_eq!(setup.ends().iter().map(|e| e.1).collect::<Vec<_>>(), [Ended::Skipped]);
}

#[test]
fn skipped_parts_are_not_listened_to() {
    let setup = play(Fake::default(), |dir| vec![wav(dir, 1000, 100_000, RATE)]);
    setup.wait_for(progressed);
    setup.player.send(Command::SeekBy(80_000));
    let after = setup.wait_for(|e| matches!(e, Event::Progress { position_ms: 80_000.., .. }));
    let Event::Progress { listened_ms: before, .. } = after else { unreachable!() };
    assert!(before < 20_000);

    let Event::Ended { how, duration_ms, listened_ms, .. } =
        setup.wait_for(|e| matches!(e, Event::Ended { .. }))
    else {
        unreachable!()
    };
    assert_eq!(how, Ended::Finished);
    assert!(duration_ms.abs_diff(100_000) <= 2, "{duration_ms}");
    assert!(listened_ms.abs_diff(setup.fake.heard_ms(1000, RATE)) <= 2);
    // The last 20 seconds, and what came before the jump.
    assert!((20_000..=20_100 + before).contains(&listened_ms), "{listened_ms}");
}

#[test]
fn going_back_is_listened_to_twice() {
    let setup = play(Fake::default(), |dir| vec![wav(dir, 1000, 4000, RATE)]);
    setup.wait_for(|e| matches!(e, Event::Progress { position_ms: 2000.., .. }));
    setup.player.send(Command::SeekBy(-60_000));
    let ends = setup.ends();
    assert_eq!(ends[0].1, Ended::Finished);
    assert!(ends[0].2 >= 6000, "{}", ends[0].2);
}

#[test]
fn seeking_past_the_end_skips() {
    let setup =
        play(Fake::default(), |dir| vec![wav(dir, 1000, 60_000, RATE), wav(dir, 2000, 500, RATE)]);
    setup.wait_for(progressed);
    setup.player.send(Command::SeekBy(90_000));
    let hows: Vec<Ended> = setup.ends().iter().map(|e| e.1).collect();
    assert_eq!(hows, [Ended::Skipped, Ended::Finished]);
}

#[test]
fn nothing_is_listened_to_while_paused() {
    let setup = play(Fake::default(), |dir| vec![wav(dir, 1000, 4000, RATE)]);
    setup.wait_for(progressed);
    setup.player.send(Command::PlayPause);
    setup.wait_for(|e| matches!(e, Event::Progress { paused: true, .. }));
    sleep(Duration::from_millis(50));
    let before = setup.fake.heard.lock().unwrap().len();
    sleep(Duration::from_millis(400));
    assert_eq!(setup.fake.heard.lock().unwrap().len(), before);

    setup.player.send(Command::PlayPause);
    let ends = setup.ends();
    assert_eq!(ends[0].1, Ended::Finished);
    assert!(ends[0].2.abs_diff(4000) <= 2, "{}", ends[0].2);
    assert_eq!(setup.fake.heard_ms(1000, RATE), 4000);
}

#[test]
fn stopping_ends_the_track() {
    let setup =
        play(Fake::default(), |dir| vec![wav(dir, 1000, 60_000, RATE), wav(dir, 2000, 500, RATE)]);
    setup.wait_for(progressed);
    setup.player.send(Command::PlayPause);
    setup.player.send(Command::Stop);
    assert_eq!(setup.ends().iter().map(|e| (e.0, e.1)).collect::<Vec<_>>(), [(1, Ended::Stopped)]);
}

#[test]
fn it_waits_for_a_device() {
    let fake = Fake { missing: AtomicU32::new(2), ..Fake::default() };
    let setup = play(fake, |dir| vec![wav(dir, 1000, 1000, RATE)]);
    assert_eq!(setup.next(), Event::NoDevice("unplugged".into()));
    // Said once, though it was tried more often.
    assert!(matches!(setup.next(), Event::Started(Item { id: 1, .. })));
    assert!(matches!(setup.next(), Event::Progress { .. }));
    assert_eq!(setup.ends(), [(1, Ended::Finished, 1000)]);
}

#[test]
fn it_goes_on_after_the_device_breaks() {
    let setup = play(Fake::default(), |dir| vec![wav(dir, 1000, 8000, RATE)]);
    setup.wait_for(|e| matches!(e, Event::Progress { position_ms: 1000.., .. }));
    setup.fake.breaker.lock().unwrap().as_ref().unwrap().broke();
    let ends = setup.ends();
    assert_eq!(ends[0].1, Ended::Finished);
    // The fake device plays 50 ms at a time, and a few of those can fall between two looks at it.
    // With a real one, that's 10 ms each.
    assert!(ends[0].2.abs_diff(8000) <= 250, "{}", ends[0].2);
    assert_eq!(setup.fake.opened.load(Relaxed), 2);
}

#[test]
fn up_next_can_change_while_it_plays() {
    let setup =
        play(Fake::default(), |dir| vec![wav(dir, 1000, 60_000, RATE), wav(dir, 2000, 500, RATE)]);
    setup.wait_for(progressed);
    let dir = setup.folder.path();
    let next = vec![wav(dir, 3000, 1000, RATE), wav(dir, 4000, 1000, RATE)];
    setup.player.send(Command::UpNext(numbered(3, next)));
    let ends = setup.ends();
    assert_eq!(ends.iter().map(|e| e.0).collect::<Vec<_>>(), [1, 3, 4]);
    // Nothing was prepared yet, so it wasn't interrupted.
    assert_eq!(setup.fake.heard_ms(1000, RATE), 60_000);
    assert_eq!(setup.fake.heard_ms(2000, RATE), 0);
}

#[test]
fn what_is_prepared_already_can_still_change() {
    // So short that the next ones are in the buffer from the start.
    let setup = play(Fake::default(), |dir| {
        vec![wav(dir, 1000, 1500, RATE), wav(dir, 2000, 200, RATE), wav(dir, 3000, 200, RATE)]
    });
    // It pauses once everything is prepared.
    setup.player.send(Command::PlayPause);
    setup.wait_for(|e| matches!(e, Event::Progress { id: 1, paused: true, .. }));
    let dir = setup.folder.path();
    let other = wav(dir, 4000, 500, RATE);
    setup.player.send(Command::UpNext(numbered(4, vec![other])));
    setup.player.send(Command::PlayPause);
    let ends = setup.ends();
    assert_eq!(ends.iter().map(|e| e.0).collect::<Vec<_>>(), [1, 4]);
    assert_eq!(setup.fake.heard_ms(2000, RATE), 0);
    assert_eq!(setup.fake.heard_ms(4000, RATE), 500);
    // It went on where it was.
    assert!(setup.fake.heard_ms(1000, RATE).abs_diff(1500) <= 2);
}

#[test]
fn what_is_prepared_already_can_stay() {
    let setup = play(Fake::default(), |dir| {
        vec![wav(dir, 1000, 900, RATE), wav(dir, 2000, 500, RATE), wav(dir, 3000, 500, RATE)]
    });
    let Event::Started(_) = setup.next() else { panic!("it didn't start") };
    let dir = setup.folder.path();
    // Sent by someone who thinks that nothing has started yet. The files that are there already
    // aren't written again, as the player may be reading them.
    let same = vec![
        item(dir.join("1000.wav"), 900),
        item(dir.join("2000.wav"), 500),
        item(dir.join("3000.wav"), 500),
        wav(dir, 4000, 500, RATE),
    ];
    setup.player.send(Command::UpNext(numbered(1, same)));
    let ends = setup.ends();
    let expected = [(1, 900), (2, 500), (3, 500), (4, 500)];
    assert_eq!(ends.iter().map(|e| e.0).collect::<Vec<_>>(), expected.map(|e| e.0));
    assert_eq!(ends.iter().map(|e| e.2).sum::<u64>(), 2400, "{ends:?}");
    assert_eq!(setup.fake.heard_ms(1000, RATE), 900);
}

#[test]
fn what_is_added_too_late_still_plays() {
    let setup = play(Fake::default(), |dir| vec![wav(dir, 1000, 500, RATE)]);
    assert_eq!(setup.ends().len(), 1);
    let dir = setup.folder.path();
    let late = vec![wav(dir, 1000, 500, RATE), wav(dir, 2000, 500, RATE)];
    setup.player.send(Command::UpNext(numbered(1, late)));
    assert_eq!(setup.ends(), [(2, Ended::Finished, 500)]);
}

#[test]
fn something_else_can_play_instead() {
    let setup =
        play(Fake::default(), |dir| vec![wav(dir, 1000, 60_000, RATE), wav(dir, 2000, 500, RATE)]);
    setup.wait_for(progressed);
    setup.player.send(Command::PlayPause);
    let other = wav(setup.folder.path(), 3000, 1000, RATE);
    setup.player.send(Command::Play(numbered(3, vec![other])));
    let ends = setup.ends();
    assert_eq!((ends[0].0, ends[0].1), (1, Ended::Skipped));
    assert_eq!((ends[1].0, ends[1].1), (3, Ended::Finished));
    assert_eq!(ends.len(), 2);
    assert_eq!(setup.fake.heard_ms(3000, RATE), 1000);
    assert_eq!(setup.fake.heard_ms(2000, RATE), 0);
}

#[test]
fn it_can_go_to_a_position() {
    let setup = play(Fake::default(), |dir| vec![wav(dir, 1000, 100_000, RATE)]);
    setup.wait_for(progressed);
    setup.player.send(Command::SeekTo(95_000));
    let ends = setup.ends();
    assert_eq!(ends[0].1, Ended::Finished);
    assert!(ends[0].2 < 30_000, "{}", ends[0].2);
}
