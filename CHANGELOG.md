# Changelog

Changes that people using Tycho will notice. Add a line under **Unreleased** as they land. `bun run release` renames that section to the new version, and it becomes the text of the GitHub release.

## Unreleased

## 0.3.0 (2026-12-09)

- **Larger covers.** An album's page has **Find a larger cover**, which shows your cover next to what MusicBrainz's Cover Art Archive and Discogs have, each with its size. The one you pick shows in Tycho right away, and applying it in Tidy up writes it into the album's files and as cover.jpg next to them. Undoing puts your old cover back. Tidy up also asks about each album that has no cover. A picked cover is made 800 px first, so it adds about 150 KB to each song. An album's page says how large its cover is, and whether you picked and applied a new one, and next to Fading, **Small covers** shows the albums whose covers are under 500 px, and **No cover** those without one.

- **Albums in one file.** Some CD rips keep the whole album as one file, often with a cue sheet, next to its songs as files of their own. Tycho counted that file as one very long song, which shuffle could play. Tidy up now asks about it, and accepting leaves it out of Tycho. The file stays where it is, and you can bring it back from the list of fixes.
- Tidy up uses more of a wide window, so long titles fit, and a question with many changes can show all of them before you accept it.
- **Guests the usual way.** A last question in Tidy up offers to write the guests in your titles as most players do, "Song (feat. Someone)", where they say "Song ft. Someone", "Song (Featuring Someone)" or "Song Ft. (Someone)".
- The settings menu ends with **Quit Tycho**, as the tray menu does. In Tidy up, fixes already written into your files show only the latest few, with the rest a click away.
- **Tidy up reads track lists.** When you let Tycho look an album up, MusicBrainz and Discogs also say what its songs are called and where they go. That names untitled songs, takes numbers off titles, fills in missing track numbers, and on a compilation, each song's artist. Untitled songs on a mix also take their artists from file names such as "01 L.D - Clock Watching.mp3", and when every song's artist tag also holds the album's name, such as "Revealomatic - No Bull Halfstep", Tidy up asks whether that name belongs in the album's. When an album's songs disagree on its year, Tycho can look up when it came out. Albums whose names were cut off inside brackets, such as "DIRECT FEED (04", get their whole name back from a song title, and a date with a two-digit year such as "04-02-07" now counts as its year. When an album's songs disagree on its genre, Tycho can look up what Discogs files it under, and suggests the one of your genres that's closest, with Discogs's own one click away. MusicBrainz can be checked too, and is asked instead when Discogs isn't set up. Artists whose spellings disagree are looked up at Discogs too, and each question can show its song's file in its folder. Crediting a compilation to "Various Artists" keeps each song's artist when that was only in its album artist tag. The list of what will be written into your files is easier to read. Looking things up at MusicBrainz and Discogs are now switches in a menu next to the Tidy up heading. A new question finds titles that old tags cut off at 30 characters, such as "Ewige Nacht (Feat. Azad Chaker", and makes them whole again, from the file name or the track list, putting back the guests that MusicBrainz and Discogs list apart from the title, written "feat.". When nothing has the rest, it suggests the title as MusicBrainz or Discogs has it, or the title with a guest's name finished from the artists in your library, such as "Supermodel (feat. Ghostface Killah)", or else without the cut-off bracket.
- **Rest and retire tracks.** The new **⋯** menu on each track, on an album, and next to the volume in the player can rest a track for 90 days or retire it. Shuffle and today's signal leave out both, and if the track is playing, Tycho skips to the next one. Playing an album skips its retired tracks, which also leave the star field, but they stay on their album, marked, so you can bring them back from the same menu. An album you retired shows in black and white, and **Resting** and **Retired** next to **Fading** list the albums with tracks you rested or retired. A retired track still plays if you pick it, and your files are never touched.

## 0.2.0 (2026-12-08)

- **The star field moves with the music.** While something plays, a ring of bars inside the rim shows the music from its lowest notes, at the top, to its highest, at the bottom. The playing star swells when the kick or snare hits. It's off when your computer asks for less motion.
- While a song that isn't charted yet plays, its cover stays dim, and it lights up in one go the moment the song is charted. It used to brighten a little every second, which was hard to notice, and redrew the whole window as fast as the screen could show it, taking about a sixth of a processor core.
- On an album without a cover, the playing track's star is marked with sights, as in the star field.
- The settings menu says which version of Tycho you have.
- **Albums** and **Star field** can be switched while an album is open. Each remembers the album it had open, and the one that's showing takes you back from the album to the grid or the star field.

## 0.1.1 (2026-12-07)

- **Check for updates** in Settings now answers. It stayed on "Checking…" until the menu was closed.
- When you let Tycho look an album up, it tells MusicBrainz and Discogs which version of Tycho is asking. It said 0.0.0.
- In the tray menu, **Panel on the desktop** is now called **Desktop widget**, and **Bring the panel forward** is **Bring the widget forward**. They do the same things.
- The star field no longer has a **Pretend history** button. It was left over from building it, and made up a listening history on screen only.

## 0.1.0 (2026-12-06)

- The first release. Tycho plays the music in the folders you give it, charts each track as you hear it, and lets the ones you neglect fade.
- **Today's signal:** once a day, one forgotten album and why it's worth another listen.
- **The star field:** your whole collection as a sky, with the oldest music in the middle.
- **Tidy up:** finds what's missing or misspelled in your tags, one question at a time. Nothing in a file changes until you've seen the list and said yes, and it can be undone.
- **Theme:** light or dark as your computer is, or always one of them.
- **Updates:** Tycho updates itself. On Windows it does that while its window is closed and nothing is playing. Otherwise a bar at the top offers to restart. Settings can turn it off.
- On Windows, a small player on the desktop and the media keys. The Mac version has neither yet.
