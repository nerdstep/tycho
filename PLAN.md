# Tycho

A small Windows music player for rediscovering a collection you already own. Every track starts as an uncharted star. Playing it charts it, and stars you neglect slowly fade.

Named after Tycho Station in *The Expanse*, and Tycho Brahe, the astronomer who cataloged about a thousand stars by eye.

Status: 4 December 2026. Tycho is a desktop app with a window, a tray icon and media keys. It offers one forgotten album a day, has a panel on the desktop that docks to ROCI's overlay, and shows the whole library as a star field. This replaces `tycho-plan.html`, which described a YouTube Music client.

[GLOSSARY.md](GLOSSARY.md) has the words used here, in the code and on screen.

## Goals

1. Be fun to build and fun to use.
2. Belong with its siblings: [ROCI](https://github.com/nerdstep/roci), [StarTune](https://github.com/nerdstep/startune), [Tightbeam](https://github.com/nerdstep/tightbeam) and Eos.
3. Bring forgotten music back.

## What Tycho must stay

- **Read-only.** It never changes, moves or deletes a music file. Tags included.
- **Local.** No account and no telemetry. Listening history stays on the PC.
- **Lean.** Like ROCI, its window is destroyed when closed. Target: under 50 MB of private memory while playing with the window closed.
- **Relaxed.** No streaks, scores, badges or reminders. Not listening for a month costs nothing but a little starlight.

## Charting

| State | Meaning |
| --- | --- |
| Uncharted | Never properly heard in Tycho. Dim. |
| Charted | Heard at least once. Bright at first, then fading with time since the last listen. |
| Resting | "Not now." Left out of suggestions for a while. |
| Retired | Hidden from suggestions and the star field until brought back. The file stays. |

- A track counts as **heard** after half of it or 4 minutes, whichever comes first. Seeking past a part doesn't count as hearing it.
- A charted star never becomes uncharted again. It only fades.
- A skip isn't a verdict. Only an explicit choice (keep, rest, retire) is.

**The daily signal.** Once a day Tycho offers one forgotten album and says why: "From 2008. Uncharted. You have 3 more by them." It can be played, swapped, dismissed or ignored. While nothing plays, it waits in the player, laid out like what's playing, and in the panel. While something plays, it's at the top of the albums instead. In the star field, it calls out with orange rings. It never sends a notification.

- **Which albums:** uncharted or fading ones with 4 to 60 songs and 15 minutes to 3 hours of music.
- **Which one:** a random artist first, and then one of their albums. Otherwise those with many albums would come up all the time. An album isn't offered again for 90 days, nor its artist for the next 7 signals, unless there's nothing else.
- **The reason** has only facts: the year, how much of the album is charted and when it was last heard, and what else there is by the artist. It's chosen once, and stays for the day.
- **Picking anything on that album is the answer,** wherever that's done. The card is gone for the day then, and the plays are marked, to see later whether signals work.
- **A day starts at 4 in the morning,** so a late night doesn't bring the next one.

**The time dial.** Plays music from around a chosen release year. The file's modified date is only a weak hint at when something was collected: in the collection this was tried on, 789 of 5,162 files share one day, which looks like a bulk edit. It's saved on the first scan anyway, since retagging can overwrite it.

## Data

SQLite, through `rusqlite` with the bundled library, WAL mode and `user_version` migrations. Tightbeam does the same. Everything is in one file, `tycho.db`, in the app's data folder. `TYCHO_DATA_DIR` overrides the folder for development.

There are two kinds of data:

- **The library** (`folders`, `files`) comes from the files and can be rebuilt by scanning.
- **The history** (`tracks`, `plays`, `signals`, and later `verdicts`) can't be replaced, so it's treated with more care.

### Tables

```sql
-- Library: rebuilt by scanning
folders  (path PRIMARY KEY)
files    (path PRIMARY KEY, track_id, size, modified_at, missing_since,
          title, artist, album, album_artist, genre, year, disc, number,
          duration_ms)

-- History: rows are never deleted
tracks   (id, fingerprint UNIQUE, first_modified_at)
plays    (id, track_id, started_at, utc_offset_min, listened_ms, heard,
          ended_by, source)
signals  (id, day, track_id, reason, offered_at, answer)

-- Not built yet
verdicts (id, track_id, at, verdict)
```

- Tags belong to the file, since copies of a track can be on different albums. `first_modified_at` belongs to the track, so it survives moving and retagging.
- `ended_by` is finished, skipped, stopped or failed. It's empty while playing, and stays empty after a crash.
- `source` is signal, dial, shuffle or picked. It shows whether the suggestions work.
- A signal points to the first track of its album, so it's found again after moving or retagging. A day has several if others were asked for.
- `heard` is saved with each play, so a later change to the rule doesn't rewrite the past.
- A file that's gone is only marked as missing, so its track keeps its name in the history. Nothing is marked if a folder can't be read or is suddenly empty.

### Rules

- **Record what happened and work out the rest.** Charted, brightness and "forgotten" are calculated from `plays` and `verdicts`, never stored. The fading can then be tuned at any time, over all of the history.
- **A play is saved when it starts,** then updated every 30 seconds, the moment it counts as heard, and when it ends. A crash loses at most 30 seconds.
- **The audio thread never touches the database.** Plays are saved by a thread of their own. A scan has its own connection, and does all of its reading before one short write.
- **A song keeps its ID when it's read again,** so a scan doesn't disturb what's playing or on screen.
- **Back up the history.** A weekly `VACUUM INTO` copy, keeping the last four.

### Recognizing a track

History belongs to a fingerprint, not a path, so it survives moving and retagging files. The fingerprint is a SHA-256 of the first 256 KB of audio, without tags. An MP3 is read as it is after its ID3v2 tags. Other formats mix tags and audio, so their audio packets are taken out first.

Tried on a real collection of 5,162 files: the first scan took 8 seconds with tags, or 25 if Windows hadn't read the files lately. One without changes takes 0.07 seconds, so Tycho looks for changes whenever the window is opened. It found 5,137 tracks, 24 extra copies and one file without audio. Copies share one track and so one star. Retagging seven files each of MP3, Ogg, M4A and FLAC changed none of their fingerprints.

Known gap: the same song from an album and a compilation usually has two fingerprints. Grouping those is for later.

### Untidy tags

Tycho works around them and never edits them:

- **Genres and artists** are compared without case, punctuation, accents or a leading "The". A small table merges genres that mean the same, such as "Hip-Hop" and "Rap & Hip Hop".
- **An album is a folder plus an album tag,** not an artist plus an album. Guest artists and compilations otherwise split albums: 503 albums instead of 388, with 142 of them down to one or two tracks.
- **A disc set is one album,** whether its discs are called "The Wall [Disc 1]" or lie in folders called "CD1". That makes 382 of the 388.
- **A missing title** falls back to the file name, and a missing artist to the folder.
- **Loose songs, singles and folders full of them** are never the daily signal.

## Design

A Rust library (`core/`), a Tauri 2 app (`src-tauri/`) and a React UI (`ui/`), as in ROCI. `cli/` is a command line for trying out the core.

- **Playback:** Symphonia decodes MP3, AAC, FLAC and Ogg Vorbis, and cpal plays it. Windows converts the sample rate and channels. Tracks with the same sample rate follow each other without a gap.
- **The deck** (`core/src/deck.rs`) ties the player, what's up next and the history together. The window, the tray, the media keys and the panel are only views of it.
- **Covers:** from the first songs of an album, or a picture in its folder. Small ones are kept in the data folder. Those of playing songs are made each time.
- **Unreadable files:** after someone asks for a scan, the window lists them with the reason and a way to show each in Explorer. Deleting is up to them, and Tycho looks again when they come back.
- **Damaged files:** they play as far as they go. Where seeking fails, the file is decoded up to that point instead. Of the 5,161 playable files, 7 end well before their tags say.
- **Window:** where music is found and played. It's created when opened and destroyed when closed, and playback carries on from the tray. The library is shown as albums or as the star field.
- **Panel:** a small native window on the desktop. It's drawn directly, not a web page.
- **Windows:** media keys and the system media controls. They need a window, and Tycho's own comes and goes, so there's a second one that's never shown.

### The window

It uses ROCI's dark palette and fonts. As there, orange means "press this" and cyan is a measurement. It's always dark, since brightness has a meaning here.

- **Albums are as bright as they're charted.** Under each cover is a row with a star per track: a ring if uncharted, filled if charted. Pointing at a cover shows it in full.
- **An album without a cover** gets a constellation instead, with a star per track. In the collection this was tried on, that's about one in six.
- **What's playing and what's next** are in a column on the right. In a small window that column is all there is, with a button to find music.
- **The seek bar marks where the track gets charted.** Skipping a part moves the mark, as skipped parts don't count.
- **One search box** for albums, artists and tracks.
- **Shuffle** plays uncharted tracks first, and keeps going.
- **Brightness** starts at full, and loses about two thirds of the way to its lowest, 35%, over 40 days. An uncharted cover has half its brightness, which could become a setting if people ask for one.

It has no playlists, tag editing, equalizer, skins or settings screen.

### The star field

The whole library on one round chart, like a planisphere. A button next to the search box switches between it and the albums, and the window remembers which.

- **Every track is a star,** and copies share one. Uncharted ones are faint dust, in two shades so it isn't flat. Charted ones glow as bright as they are, and those heard in about the last week shine with four points.
- **Out from the middle is time:** a ring per decade, from the oldest year most of the music is from (the earliest 2% are pulled in) to the newest at the rim. Albums without a year are inside the hub.
- **Around it are regions,** one per family of genres, in an order where neighbors sound alike: rock, punk, metal, electronic, hip hop, reggae, pop & soul, roots, classical, soundtrack and other. Genre tags are sorted into them by parts of their names (`core/src/region.rs`). A region is wider for more tracks, but less than in proportion, and never narrower than 6°. A gap at the top holds the years.
- **Inside a region, artists are in alphabetical order,** so an artist's albums line up from the middle outward. A compilation gets a place of its own.
- **Each album is a constellation,** the same one its tile shows without a cover. Constellations open up when zoomed in.
- **The rim** has a tick for each artist, lit if anything by them is charted, and an arc per region showing how much of it is charted, with the count.
- **What's marked:** the playing star with cyan sights and its constellation drawn, today's signal with orange rings going out, and the album under the mouse with its constellation drawn.
- **Double-clicking a star lights up all of its artist's albums:** the rest of the sky dims, each of theirs is lit and named with its year, and they're joined in the order they came out. It stays while moving around, until Escape, the chip at the top, or double-clicking that artist again. It's not on hover, where it jumped about too much. Double-clicking anywhere else zooms in. A star flares when it's charted.
- **Moving around:** the wheel zooms toward the mouse, dragging moves, and double-clicking empty space zooms in. Arrow keys, plus, minus and 0 do the same. Names of albums appear when zoomed in, the brightest first, as many as fit.
- **Clicking a star** picks its album: a dashed circle goes around the album, a small ring marks the song it was picked by, and a card shows how much of it is charted, with buttons to play it or see its tracks.
- **It opens with a sweep** around the dial, the first time it's shown in a window, and a quicker one, 0.8 seconds, each time someone switches back to it from the albums. In a galaxy, the beam and its trail lie in its plane and stay straight, like a radar on a table, uncovering stars where they've been wound to. Not when coming back from an album's tracks or a search, nor when the system asks for less motion.
- **A sonar goes out when someone asks for music to be looked for,** with "Look for new music" or by adding a folder. A ring travels from the core to the rim every 2.4 seconds while the scan runs, lighting what it passes. It goes out at least once, even when the scan is over in a moment. New music it finds stays hidden until a ring that went out after it was found reaches it, so it appears across the years as the ring passes. Scans of their own, when the window opens, are silent. When music is added to an empty library, the star field appears once it's read, and the whole sky comes in with the first ring instead of the opening sweep.
- **Cost:** the stars are drawn by the graphics card with WebGL (`ui/src/lib/skyGl.ts`), all in one go. Lines and text are drawn on canvases behind and in front of them, and the mouse finds stars with the same math, worked out only when it moves. The sky is drawn again only when it changes or moves, and the front 20 times a second while the signal or a playing star is in it. That's about 2% of one core, and nothing while the window is closed, hidden, or showing albums.

#### The galaxy

A button next to the zoom buttons, or T, leans the chart back into a galaxy. The flat chart is what it looks like from straight above, and it's what the star field opens with, as it's the easiest to read.

- **Regions wind into spiral arms** as it leans back, and unwind as it comes back flat. Their names are at the ends of the arms, moved apart where they'd overlap, and the rim and the years fade away.
- **How far an album is from the middle of the disc is how forgotten it is.** Albums heard lately lie in the bright middle. Uncharted and long-faded ones drift out into the haze above and below it, which is thickest around the core, where the oldest music is. An album's stars stay together at one height, so its constellation keeps its shape. Whether it's above or below, and exactly how far, is only for looks.
- **A faint glow around each album** adds up to a haze along the arms: bluer where the music is heard, greyer where it's forgotten. It's drawn at a quarter of the size and spread out, as it's soft anyway, and fades when zoomed in.
- **The same controls everywhere:** dragging moves it, and right-dragging, or dragging with Shift, leans it back and turns it, as in Google Earth. The near side follows the mouse, dragging up leans it back as far as edge-on, and dragging down brings it back flat. The arrow keys move it, and with Shift lean and turn it.
- **Left alone for 4 seconds, it drifts round,** about once in two and a half minutes, 30 times a second. That's about 6% of one core. It holds still while the mouse is on a star or an album is picked, so nothing slides away from under it.
- **The marks for a picked album and today's signal** go around its stars wherever they are, at any angle.
- **For now, a "Pretend history" button** makes up a year of listening on screen, without saving it, to judge what it looks like with many charted stars. It goes before Tycho is public.

### The panel

A small player on the desktop, behind all windows. It's off at first, and the tray menu turns it on.

- **Docked to ROCI:** it finds ROCI's overlay by its window class, `ROCI overlay`, takes its width, and goes above it, or below it at the top of the screen. It looks every 2 seconds, so it follows. Without ROCI, it stays in the corner it was last in.
- **Order:** ROCI's overlay keeps putting itself right above the desktop. Tycho's goes right above that, or the two would trade places forever.
- **While playing:** the cover, title, artist, a bar with the charting mark, and previous, pause and next. Clicking the bar seeks, the mouse wheel changes the volume, and clicking the song opens the window.
- **While nothing plays:** the daily signal, or shuffle once that was answered.
- **Clicks don't take the keyboard away** from the window that has it.
- **Ctrl+Alt+T** brings it in front of other windows, until the mouse has been away for 6 seconds or it's pressed again.
- **Cost:** nothing is drawn while it's covered. Visible and playing, all of Tycho takes 0.4% of one core.

It began as a copy of ROCI's overlay code (`core/src/panel/`). A shared crate is worth it once a third app wants one, or once the same fix is needed in both.

## Milestones

### 1. Play

- [x] Scan a folder into the database, and rescan only what changed
- [x] Play, pause, seek and skip
- [x] Record plays
- [x] The window, with a tray icon and media keys
- [x] A first daily signal, at the top of the window
- [x] The panel, docked to ROCI
- [ ] Measure memory and CPU over an hour of playback. Over 20 seconds with the window closed, it was 17 MB of private memory and 0.3% of one core. WebView2 adds 270 to 360 MB while the window is open, and all of it is freed when it closes.

Done when it's the player used every day.

### 2. Chart

- [x] The star field in the window, borrowing from StarTune's
- [ ] Keep, rest and retire
- [ ] Fading, tuned against real history
- [ ] The time dial

### 3. Drift

- [ ] Work out tempo, energy and timbre from the audio while idle
- [ ] A map by sound, and paths between two tracks

### Maybe

- Skins for the panel
- Eos as a visualizer
- Sharing what's playing over Tightbeam

## Open questions

- How fast should a star fade? Start with a guess, and change it once there's some history.
- Should the star field show the map by sound from milestone 3 as another layout, or replace the regions?
