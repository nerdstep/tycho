# Tycho

A music player for rediscovering a collection you already own. These are the words it uses for music, for listening, and for the sky it draws from them.

## The collection

**Library**:
The music Tycho knows about right now, from the folders it was given.
_Avoid_: Collection (that's the person's, and includes what Tycho hasn't seen), database

**Track**:
A recording, recognized by its audio. It stays the same track when its file is moved, renamed or retagged.
_Avoid_: Recording, file

**Song**:
A track as it appears in the library: one file, with that file's title, artist and place on an album. Two copies of a file are two songs of one track. People see the word "track" for both.
_Avoid_: Entry

**Copy**:
Another song of the same track.
_Avoid_: Duplicate

**Album**:
Songs that share a folder and an album name. A disc set is one album, even if its discs have folders and names of their own.
_Avoid_: Release, record

**Loose songs**:
Songs without an album name. Those in the same folder are shown together, under the folder's name.

## Listening

**Play**:
One time a track was started, however briefly.
_Avoid_: Listen, scrobble

**Heard**:
Said of a play that covered half of the track or four minutes, whichever comes first. Pauses and skipped parts don't count.
_Avoid_: Completed, finished

**History**:
Every play there ever was. It can't be rebuilt, unlike the library.

**Up next**:
What follows the current song, in order.
_Avoid_: Queue, playlist

**Picked**:
Said of a play someone chose by song or album, as opposed to one from a shuffle or the daily signal.

**Shuffle**:
Songs at random, uncharted ones first, that keep coming until something else is played or up next is cleared.

## The sky

**Star**:
A track, as Tycho shows it. Copies share one star.

**Uncharted**:
Said of a track that was never heard.
_Avoid_: Unplayed, new

**Charted**:
Said of a track that was heard at least once. That never goes away again.
_Avoid_: Played, discovered

**Brightness**:
How recently a charted track was heard. An album is as bright as its stars are together.

**Fading**:
Said of an album with charted stars that hasn't been heard for a month.
_Avoid_: Stale

**Constellation**:
What's drawn for an album without a cover, with one star for each song.

**Star field**:
The view of the whole library as stars, on a round chart: the oldest music in the middle, the newest at the rim, and a region for each family of genres around it. Each album is a constellation.
_Avoid_: Map, galaxy

**Galaxy**:
The star field leaned back into a spiral galaxy. Regions wind into arms, and stars heard lately lie in its bright middle, while uncharted and long-faded ones drift out into the haze around it.
_Avoid_: 3D view, tilt

**Pulse**:
The star field moving with the music while it plays: the spectrum round the rim, and the playing star swelling when the kick or snare hits.
_Avoid_: Visualizer

**Sonar**:
The rings that go out over the star field when someone asks Tycho to look for new music. Music it finds appears as they pass.
_Avoid_: Scan (that's the reading of the files itself)

**Spectrum**:
The ring just inside the rim of the star field that shows how loud the music is from its lowest notes, at the top, down both sides to its highest, at the bottom, as it plays.
_Avoid_: Equalizer, EQ (an equalizer changes the sound; the spectrum only shows it)

**Region**:
A slice of the star field for a family of genres, such as rock or electronic. An album is in the region most of its songs are in.
_Avoid_: Sector, genre (that's a tag, of which a region has many)

## Rediscovering

**Forgotten**:
Said of an album that's uncharted or fading, and long enough to be a real album: not a single, nor a folder full of them.

**Daily signal**:
The one forgotten album Tycho offers each day, with the reason for it. A day starts at 4 in the morning.
_Avoid_: Recommendation, album of the day

**Answer**:
What someone made of a signal: played, swapped for another one, or dismissed for today. Leaving it alone is fine too, and none of these is a verdict.
_Avoid_: Response, feedback

**Time dial**:
Plays music from around a chosen release year. Not built yet.

**Verdict**:
An explicit choice about a track: rest or retire. A skip, a play or an answer to a signal isn't one.
_Avoid_: Rating, like, keep

**Resting**:
"Not now": left out of shuffle, the daily signal and the time dial for 90 days. Playing it meanwhile doesn't end the rest.

**Retired**:
Left out of shuffle, the daily signal, the time dial and the star field until it's brought back. Its album still lists it, and skips it when the album is played. The file stays.
_Avoid_: Deleted, hidden

**Bring back**:
To clear a track's rest or retirement.
_Avoid_: Restore, unretire

## Tidying

**Gap**:
Something about an album, artist or song that its tags leave out or disagree on, such as a missing year or an artist spelled two ways.
_Avoid_: Error, problem, issue

**Suggestion**:
What Tycho thinks fills a gap, and why: "8 of 10 songs say 1993."

**Lookup**:
Asking MusicBrainz, and Discogs once someone has given Tycho a token for it, what the library can't say, such as when an album came out or how an artist spells their name. Only after one yes, and only with names: the album's, the artist's, and for Discogs, one of its songs'.
_Avoid_: Search, sync

**Track list**:
The songs a site lists for an album, in order, with their lengths. A lookup brings it along, and Tycho pairs each of the album's songs with one on it, to fill titles and track numbers.
_Avoid_: Tracklist, listing

**Cut short**:
Said of a title that the oldest kind of tag cut off at 30 characters: "Ewige Nacht (Feat. Azad Chaker".
_Avoid_: Truncated

**Guest**:
An artist a song features, besides its own. A title names them the usual way as "Song (feat. Someone)".
_Avoid_: Featured artist, feature

**Album in one file**:
A file that holds a whole album, or a whole disc of a set, beside its songs as files of their own, as a CD ripped with a cue sheet often is. It's as long as the other songs in its folder together.
_Avoid_: Image, rip

**Left out**:
Said of a file that isn't a song in Tycho, as someone said in Tidy up that it's an album in one file. Nothing plays, shows or counts it, and the file stays as it is. Undoing the decision brings it back.
_Avoid_: Hidden, ignored, excluded, retired

**Cover**:
An album's front, as a picture in its music files or next to them. One someone picks in Tycho comes before those until it's undone, and applying it writes it into the files and as `cover.jpg`.
_Avoid_: Artwork, art, thumbnail

**Search for it yourself**:
Opening a search for an album in someone's own browser, at Discogs or on the web, when no lookup knows it. Tycho sends nothing itself.
_Avoid_: Lookup

**Fix**:
A change to what a file's tags say, decided in Tycho. It's shown in Tycho straight away, while the file stays as it was until the fix is applied.
_Avoid_: Edit, correction

**Applying**:
Writing fixes into the files, which happens only when someone asks, after seeing every change. What the tags said before is kept, so it can be undone.
_Avoid_: Saving, syncing

## On screen

**Window**:
Where music is found and played. Closing it doesn't stop the music.

**Player**:
The part of the window with the current song, its controls and what's up next. In a small window, it's all there is.
_Avoid_: Now playing, sidebar

**Panel**:
A small view of the player on the desktop, behind all windows, docked to ROCI's overlay if that's there. The tray menu and the README call it the desktop widget, the word people know. The code says panel.
_Avoid_: Overlay (that's ROCI's), mini player
