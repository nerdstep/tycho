# Tycho

A small music player for Windows and macOS, for rediscovering a collection you already own. Every track starts as an uncharted star. Playing it charts it, and stars you neglect slowly fade.

Named after Tycho Station in *The Expanse*, and Tycho Brahe, the astronomer who cataloged about a thousand stars by eye.

Status: 8 December 2026, after 0.2.0. Tycho is a desktop app with a window, a tray icon and media keys. It offers one forgotten album a day, has a panel on the desktop that docks to ROCI's overlay, shows the whole library as a star field that moves with the music, tidies tags one question at a time, and lets tracks be rested or retired. This replaces `tycho-plan.html`, which described a YouTube Music client.

Since 6 December 2026 it's built for macOS as well, without the panel or the media keys for now. Nobody has run the macOS build yet: CI only compiles it and runs its tests.

[GLOSSARY.md](GLOSSARY.md) has the words used here, in the code and on screen.

## Goals

1. Be fun to build and fun to use.
2. Belong with its siblings: [ROCI](https://github.com/nerdstep/roci), [StarTune](https://github.com/nerdstep/startune), [Tightbeam](https://github.com/nerdstep/tightbeam) and Eos.
3. Bring forgotten music back.

## What Tycho must stay

- **Nothing changes without consent.** Tycho never changes, moves or deletes a music file, tags included, unless someone asked it to, after seeing what will change. What it changed can be put back.
- **Local.** No account and no telemetry. Listening history stays on the PC. Looking things up online, by the names of artists and albums, needs one yes, once, and can be turned off again.
- **Lean.** Like ROCI, its window is destroyed when closed. Target: under 50 MB of private memory while playing with the window closed.
- **Relaxed.** No streaks, scores, badges or reminders. Not listening for a month costs nothing but a little starlight.

## Charting

| State | Meaning |
| --- | --- |
| Uncharted | Never properly heard in Tycho. Dim. |
| Charted | Heard at least once. Bright at first, then fading with time since the last listen. |
| Resting | "Not now." Left out of shuffle, the daily signal and the time dial for 90 days. |
| Retired | Left out of those and the star field until brought back. The file stays. |

- A track counts as **heard** after half of it or 4 minutes, whichever comes first. Seeking past a part doesn't count as hearing it.
- A charted star never becomes uncharted again. It only fades.

**Verdicts.** Rest and retire are the two verdicts, and bringing a track back clears either one. Only these choices make one: a skip, a play or an answer to the daily signal never does.

- **A song or a whole album** can be rested or retired. Doing it to an album gives each of its songs the verdict. A verdict belongs to the track, so copies of it share one.
- **They're given** from a menu on each song row, on album pages and in search results, from one on the album itself, and in the player for the song that's playing. Resting an album rests only the songs that weren't retired.
- **Not now means now.** What's rested or retired comes out of up next, and the song that's playing is skipped if it's one of them.
- **A rest lasts 90 days,** however much the track is played meanwhile. Bringing it back ends it sooner.
- **Retired songs stay on their albums,** dimmed and marked, and they're brought back from the same menu. An album whose songs are all retired stays in Albums, in black and white and marked "Retired", so it isn't taken for an uncharted one, which is only dim. It leaves the star field.
- **Shuffle, the daily signal and the time dial pass over both.** The signal doesn't count an album's retired songs, and leaves the album out when all that's left of it is resting.
- **Playing an album skips its retired songs,** and plays its rested ones. Picking a retired song itself still plays it, and so does playing an album that has nothing else.
- **Albums can show only those with a resting or a retired song,** to bring them back from there. Each choice is there while some album fits it. Uncharted and Fading leave out albums whose songs are all retired, as those aren't to be rediscovered.
- **There's no "keep".** It was planned as a third verdict, and dropped: plays already say what's loved, and a mark for favourites would be a rating by another name.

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
- **The history** (`tracks`, `plays`, `signals`, `verdicts`) can't be replaced, so it's treated with more care.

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
verdicts (id, track_id, at, verdict)
```

- Tags belong to the file, since copies of a track can be on different albums. `first_modified_at` belongs to the track, so it survives moving and retagging.
- `ended_by` is finished, skipped, stopped or failed. It's empty while playing, and stays empty after a crash.
- `source` is signal, dial, shuffle or picked. It shows whether the suggestions work.
- A signal points to the first track of its album, so it's found again after moving or retagging. A day has several if others were asked for.
- `verdict` is rest, retire or back. A track's latest one is the one that counts, and a rest runs out by itself 90 days after its `at`.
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

Tycho works around them, and helps tidy them (see [Tidying](#tidying)):

- **Genres and artists** are compared without case, punctuation, accents or a leading "The". A small table merges genres that mean the same, such as "Hip-Hop" and "Rap & Hip Hop".
- **An album is a folder plus an album tag,** not an artist plus an album. Guest artists and compilations otherwise split albums: 503 albums instead of 388, with 142 of them down to one or two tracks.
- **A disc set is one album,** whether its discs are called "The Wall [Disc 1]" or lie in folders called "CD1". That makes 382 of the 388.
- **A missing title** falls back to the file name, and a missing artist to the folder.
- **Loose songs, singles and folders full of them** are never the daily signal.

## Tidying

Tycho shows where tags have gaps, as the star field makes them plain to see: albums without a year in the hub, an artist split in two by spelling. Tools like Mp3tag show every field of every file, and leave the deciding to you. Tycho does the opposite: it finds the gaps that matter, suggests the answer and says why, and asks one question at a time.

Measured on the collection it's designed against, at first: 16 albums have no year at all, 9 disagree within themselves about the year and 8 about the genre, 16 artists are spelled more than one way, 96 songs have no title and 40 titles start with their track number, and 417 songs have no track number. That's about 60 decisions, not 5,161 files.

- **A button with the number of gaps,** next to the folders, opens "Tidy up". `tycho-cli gaps` lists them all, for checking the suggestions.
- **One question at a time,** with a suggested answer and the evidence for it: "8 of 10 songs say 1993, 2 say 2004. 1993?" It can be taken, changed or skipped. A skipped one doesn't come back unless the tags change. "Show in folder" under the evidence opens the folder of a song it's about, with the file picked, to see for oneself, or with another program.
- **Taking an answer is agreeing to everything it changes,** so the question names every kind of tag it changes ("Should these songs take their titles and artists from their files?"), and when there's more than one kind, each change in the list says which tag it is. Nothing changes until it's taken, and the files only when it's applied.
- **The gaps people notice first come first:** what moves something in the star field or splits it, such as a missing year or an artist spelled two ways, before what only a tag editor would show, such as a missing album artist.
- **Evidence from the library itself:** what most songs of an album agree on, the names of folders ("Artist - Album (1993)"), its title and files ("03 - Title.mp3"), a whole date in a song's title, as a recorded mix has ("Primary Element 07/03/2007", but not a song called "1999"), also with a two-digit year, as "DIRECT FEED (04-02-07)" has: that's taken as the day or month first, so 2007, with 2004, for the year first, one click away when it could be that too, and how an artist is spelled on their other albums. Songs have to agree by two to one for Tycho to suggest their year or genre. A close call between spellings goes to the tidier one: "Steve Angello" over "Steve angello". Folders of singles, and albums of more than 60 songs, aren't asked for one year, genre or order.
- **An album's name cut short:** a name that stops inside brackets, when a song's title or file name has it whole, from where the cut one starts to where the brackets close. Three recorded mixes in the collection it's designed against were cut that way, two characters into their date, such as "DIRECT FEED (04" for "DIRECT FEED (04-02-07)". It's asked before anything else about the album, so a lookup goes by its whole name.
- **A mix of many artists in its file names:** on an album of untitled songs whose file names read "Artist - Title", with two or more artists, each song takes its title and its own artist from its file name. *No Bull Halfstep* is a dubstep mix by Revealomatic on two discs, each its own album, where every song's artist is "Revealomatic - No Bull Halfstep", and only the file names, such as "01 L.D - Clock Watching.mp3", say who made each: 32 artists on one disc and 35 on the other. Its album artist stays, so each disc stays one album. File names by one artist, as "Someone - Song" throughout, stay titles. The mix's own page lists the same 38 of Disc A's 39 songs; it has "Burial - Broken Home" where the file says "Burial - Forgive".
- **An album's name in its artist tag:** when every song's artist is the album's artist and then a name the album's title doesn't have, such as "Revealomatic - No Bull Halfstep" on "Disc A: The Soft Core", that name is the album's or its series'. Tycho asks whether it belongs in the album's name, suggesting "No Bull Halfstep - Disc A: The Soft Core", and the answer can be changed. It's asked before anything else about the album, as crediting each song to who made it would leave the name in no tag.
- **An album in one file:** a file as long as the other songs in its folder together, to within 2 seconds, with at least 3 of them, holds the whole album, or a whole disc of a set, as a CD ripped with a cue sheet often is. Tycho counted it as one very long song, which shuffle could play, and asked for its title. Tidy up asks whether it's the whole album in one, once per album, and taking the answer leaves it out: it isn't a song in Tycho any more, but the file stays as it is, and undoing the decision in the list of fixes brings it back. Nothing else is asked about it, answered or not. The collection it's designed against has 8 such files, each with a cue sheet. 7 are within half a second of their songs, on 6 albums, as *Creamfields* has one for each of its two discs. The eighth's cue sheet doesn't follow its songs, so it's 14 minutes shorter and isn't asked about. The cue sheets can't say which file they're for either, as they name files by names they no longer have.
- **Guests written another way:** one question for the whole library, asked after every other, as it's only a matter of style: titles that write their guests another way than "Song (feat. Someone)", as most sites and players do. "Da Rockwilder Ft. (Redman)", "Song (Featuring Someone)" and "Song ft. Someone (Remix)" are "Da Rockwilder (feat. Redman)", "Song (feat. Someone)" and "Song (feat. Someone) (Remix)". Guests without brackets end at the next brackets or a " - ": "Ghosts 'n' Stuff feat. Rob Swire - Nero Remix" is "Ghosts 'n' Stuff (feat. Rob Swire) - Nero Remix". A number before "Ft." makes it a name, as in "50 Ft. Queenie", and one cut short is the other question's. In the collection it's designed against, 157 titles on 44 albums write them another way, and about 110 the usual way. A question this long shows its first 6 changes, and the rest a click away, as taking it is agreeing to all of them.
- **What's found on the collection it's designed against:** 56 gaps. 19 artists spelled more than one way, 11 albums without a year (of which 3 get one from their names), 4 that disagree on the year and 3 on the genre, 8 albums with songs that have no title, 2 with numbers in their titles, and 9 without track numbers that their files have.
- **Evidence from online, after one yes:** MusicBrainz for years, track lists and genres, and the Cover Art Archive for missing covers and albums that show their back first. Only the names of the artist and album are sent, and nothing about listening.
  - **Years:** an album without one, that nothing in the library dates, can be looked up, and so can one whose songs disagree on it, where when it came out settles it. The year found becomes the suggestion, and what the songs said stays among the alternatives. The first time, Tycho asks, and says what's sent. After that it looks up each such album as its question comes up. A menu next to Tidy up's heading has a switch for MusicBrainz and one for Discogs, which asks for a token as it's turned on and forgets it as it's turned off. Turning MusicBrainz on from there asks first too. The yes is kept in `settings.json`.
  - **Only an album with the same title and artist counts,** the first of those to come out, as a wrong year is worse than none. So Justice's *Cross* isn't found: MusicBrainz has it as "†". A title is also tried without "EP" or what's in brackets at its end. Compilations are looked up by title alone.
  - **MusicBrainz asks for a request a second at most,** and for a name: "Tycho/0.1.1 (a music player)", with the version of the app that asks. When it has too much to do, it turns requests away for a while, for everyone, and says how long to wait. Tycho waits that long and a little more each time, for about 20 seconds in all. Then the question says it's too busy, with a way to try again.
  - Of the 8 albums in the collection that nothing dated: 2 found with a year, 1 found without one, and the rest not known there.
  - **Discogs is asked next,** for someone who gives Tycho a token from a free Discogs account, as its API needs one, even to read a release. It knows what MusicBrainz often doesn't: vinyl, EPs, DJ compilations. Searched by hand, it dated *Grounded EP* (2000) and *Destination Goa 5* (1997) of the albums MusicBrainz didn't know. The token is kept in `settings.json`, and turning Discogs off in the menu forgets it.
  - **Discogs finds an album by its songs:** a record is it when two in three of its songs are on it, or when it has the same title and artist and doesn't leave out most of them. It's searched by artist and title, by title, and by the song with the longest name, and at most 6 records are opened, one a second. Found by its songs, a record can be credited to another artist than the files are: *Grounded EP* is by Atmos, not Atmosphere. Then a question about who made it comes right after the year, and a compilation's credit goes to its album artist only. Where a song says who made it only in its album artist tag, as all of *Destination Goa 5* did, crediting the album to "Various Artists" there would have lost that, so the song's own artist moves to its artist tag first. The question shows that apart, under "And whatever the answer", as it comes with any answer.
  - **How an artist spells their name** is looked up too, by the name alone, when their spellings disagree: at MusicBrainz, and at Discogs when MusicBrainz doesn't know them, as with "Lootpack". The first spelling found becomes the suggestion, and the ones in the tags the alternatives: "System of a Down" over "System Of A Down", "The White Stripes" over "White Stripes". A name only counts if it's the same give or take its case, punctuation or a "The".
  - **Track lists:** the album's songs as a site lists them, in order, with their lengths. MusicBrainz is asked for the releases of the album it found, and the one most of the songs pair up with is used. Discogs has them on the record it opened anyway. A lookup asks one site after another until the question is answered, so a year from MusicBrainz no longer stops Discogs being asked for titles.
    - **A song pairs with a listed one by its title,** or by what its title was before it was cut short, without the number some titles start with. The rest pair by their places, only when both have as many songs, the titles paired so far are in theirs, and 4 in 5 of the lengths agree within 4 seconds, or, without lengths, two titles are in place.
    - **What they fill:** titles for songs without one, rather than their file names; titles that start with their number; track numbers, also where the file names have none; and on a compilation, each song's artist, where its tag says only "Various Artists". Titles that only differ in case or punctuation are left as they are: a site's spelling isn't always better.
    - **Titles cut short:** the oldest kind of tag holds 30 characters. In the collection it's designed against, 84 titles are exactly that long, against about 50 of each length around it, so about 35 were cut. A title of 30 that ends inside brackets, as 23 do, was cut for sure, and is asked about right away. Two or more of that length on one album are only asked about once their file names have the rest. One that ends with its brackets closed is whole, such as "Burn It Down (Tom Swoon Remix)": counting those too asked about whole titles on well-known albums, which the lookups then found nothing to add to. The whole title comes from the file name if that has it, or else from the track list, looked up as the question comes up. When nothing lists it whole, a title cut inside brackets can still be tidied: to the site's own title for the song, with its guests, when the two are the same before their brackets, such as "Kors (Skit) (feat. Se Left Crowd)" for "Kors (Feat. Se Left Crowd) (Sk", or else to the title without the brackets it was cut inside, as half a guest's name says nothing: "Wenn Wir Kommen" for "Wenn Wir Kommen (Feat. Baba Sa". A "Ft." just before the brackets goes with them, as in "NYC Everything Ft. (Method Man". Before that, a title cut inside the names of its guests keeps them, when the last is the start of the name of exactly one artist the library has songs by, or the whole of one: *Unlocking The Chambers* writes "Da Rockwilder Ft. (Redman)", and its "Supermodel Ft. (Ghostface Kill" is "Supermodel (feat. Ghostface Killah)", as the library has songs by Ghostface Killah. What came after the cut is lost, so there may have been more guests than these. "Cold World Ft. (Inspectah Deck" loses its guest, as nothing in the library is by Inspectah Deck. That's suggested before a lookup too, which can still find the whole title instead. 5 of *Electro Ghetto*'s 9 cut titles were made whole from Discogs, and the other 4 needed this. MusicBrainz credits guests rather than putting them in the title, so "3 Freaks (Feat Keak Da Sneak a" is "3 Freaks" by "DJ Shadow feat. Keak da Sneak & Turf Talk" there. The title and its guests are put back together, as "3 Freaks (feat. Keak da Sneak & Turf Talk)", and taken only when that goes on where the cut one stops. Whatever a title is made whole from, its guests are written "feat.", as is usual, however the tag wrote it: "Feat", "ft." or "featuring". Writing it the way each cut title did was tried, and left one album with both. Two guests are tried either way round. Discogs keeps guests out of titles too, as "Featuring" credits on a track or after "Feat." among its artists, and they're put back the same way, named as the record credits them, which can be another name than Discogs knows them by: "Baba Saad" rather than "Saad". That's how *Electro Ghetto*'s titles were cut: 8 of its 9 cut ones stop inside "(Feat. …". A title of 29 that ends inside brackets counts as one of 30: it was cut just before a space, which was then taken off, as "Gangbang (Feat. Baba Saad and" was. Only 2 of that length in the collection end inside brackets, against 23 of 30.
    - **Only what's asked is looked up,** as it comes up, and never ahead of time: someone may never get that far, and an album's name shouldn't leave the PC for a question nobody saw. So a gap that only a lookup could fill, such as track numbers that nothing in the library says, isn't asked about, apart from a title cut inside brackets. Its track list can still fill it once the album was looked up for another question. Looking such gaps up quietly in the background was tried, and dropped for that reason.
    - Tried on the collection it's designed against: MusicBrainz gave *How the Days Collide* its titles without numbers, and its cut one whole: "Never Far From Right (Ben Sage remix)". It named *Angst*'s 10 untitled songs, and made 4 of *The Outsider*'s 6 cut titles whole. It didn't know the mix *Revealomatic*, whose file names say who each song is by (see above). None of the 24 albums whose missing track numbers only a lookup could give got any: the songs without a number are the ones a site doesn't list, such as a hidden 13th song on *Hybrid Theory*.
  - **Covers:** an album's page has "Find a larger cover", and Tidy up asks about each album without one. The window shows the album's cover and those the sites have side by side, each with its size: the Cover Art Archive's front for the album MusicBrainz knows, at most 1200 px, as the largest it keeps can be many megabytes, and Discogs's main picture of the record it found. Each is downloaded once, when it's looked for, so what's shown is what's kept, and nothing is sent but the names. `tycho-cli covers` says how large a library's covers are. Of the 378 albums in the collection it's designed against, 59 had none, 93 had one under 300 px and 110 one of 300 to 499, as Tycho shows an album from a 360 px one and the one playing from 640. Only 16 had one of 700 px or more. About 7 in 10 are in the music files, the rest pictures next to them.
    - **A picked cover is at most 800 px,** made smaller first, as a JPEG at quality 88, as it goes into every song of its album: about 150 KB a song, where the archive's 1200 px ones were about 470 KB. That's sharp in the player even on a sharp screen. WebP or AVIF would save another 20 or 30 KB a song, but many players, Windows Explorer and phones don't show them in a music file, and JPEG works everywhere.
    - **How large each album's cover is** is measured as its small one is made, and kept with it, so it's known without reading the files again. An album's page says it, under its name, and whether it's one that was picked, and applied: "Cover 500 × 500, picked, not applied yet · Find a larger cover". The albums can show only those with **Small covers**, under 500 px, as that's less than the player shows on the screen it was tried on, or those with **No cover**. They were one choice at first, "Small covers" with those without one among them, which its name didn't say.
    - **The one picked is kept in Tycho first,** like a fix to each of the album's songs and to a `cover.jpg` in each of its folders, and comes before any other until it's undone, everywhere a cover is shown. Applying writes it into the files, after the same list, which says how large each cover is now and will be, about how much larger each file gets, and how much all of them do: a cover takes room, and in Ogg and Opus files a third more, as they keep pictures as text. For *Hybrid Theory* that said 473 KB a song and about 6 MB in all, where writing it took 485 KB a song. The cover goes in as the front cover of every kind of tag that holds pictures, and is saved as `cover.jpg` too. Most players, Tycho included, look in the files first, so a `cover.jpg` alone wouldn't have changed what they show. A PNG is made a JPEG first, as every player takes those.
    - **What it replaces is kept,** in Tycho's data folder, as it's applied: the front cover of each file, and a picture already called `cover.jpg`. Undoing writes those back, or takes the cover away where there was none. Tried on a copy of *Hybrid Theory*, whose 301 px cover was a picture next to its songs: the archive's 1200 px one went into its 12 files and a `cover.jpg`, about half a megabyte a file, and undoing left them with no cover again and the same audio, but not byte for byte, as writing a file's tags again adds padding, as it does for any fix.
    - **An album without a cover** is asked about in Tidy up, unless it's a folder of singles or more than 60 songs, which have no one cover. In the collection it's designed against, that's 55 albums. The question has nothing to take until someone looks: it's answered by picking a cover, or skipped.
  - **Later, covers that show their back first:** albums whose first picture is the back of the case.
  - **Genres, when an album's songs disagree:** what a site files the album under, Discogs first. Each of its records has a few broad genres someone chose, such as "Electronic", then its styles within them, such as "Dubstep", where MusicBrainz has what people voted for, the most votes first, and few vote: 15 genres for *Recharged*, none with more than 3 votes. So Discogs is asked first and decides, even when MusicBrainz was asked earlier for the year, and MusicBrainz decides only when Discogs has no genres or no token. Once one has, the other is a second opinion: "Check MusicBrainz too" asks it, and isn't pressed by itself as the question comes up. Of the genres the songs say, the one that's the same as the first of the site's that any is, or else in the same region, becomes the suggestion, so the library keeps its own names, such as "Dance & DJ". The site's first genre is the first alternative, one click away, in capitals where MusicBrainz has none: "Drum and Bass". Each site's row under the question says what it files the album under. Discogs files *Recharged*, with 12 songs saying "Dance & DJ" and 2 "Alternative Rock", under "Electronic", with the styles Dubstep, Progressive Trance and Trance.
  - **Later, missing genres:** from MusicBrainz or Discogs, for albums whose genre is missing or says nothing, such as "None", "Other" or "Remix", which puts them in the Other region. 8 albums of the collection, with 205 songs, are that, and only one has no genre at all.
  - **When nothing knows it,** buttons open a search at Discogs or on the web in someone's own browser. Tycho sends nothing itself. A best-of put together at home has no year to find, and is fine in the hub.
- **Other values the evidence points to** are offered too, to take with one click: the year a folder is named with, other years or genres the songs say, and other spellings.
- **A fix is kept in Tycho first.** It's shown everywhere in Tycho straight away, and the file stays as it was. Fixes are undone one by one, or all at once.
- **Applying fixes writes them into the files,** only when someone asks, after a list of every file and what will change in it. The list is by folder, with each file's name shortened by what all names in its folder start with, and under it each tag, what it says now and what it will say, the new value in bold. The tags they replace are kept, so applying can be undone too. Writing tags doesn't change a track's fingerprint, which is of the audio, so its history stays.
  - **Each decision can be applied on its own, or all at once,** and the list says whether each is applied, or not applied yet, in the words of the button that does it. It said "in your files" and "in Tycho" at first, which read as if something had been found in the files. Undoing an applied one writes the old tags back, after the same kind of list. Every decision only in Tycho is listed, as it still needs something, and of those in the files only the latest 3, with the rest a click away: the list grows with every answer.
  - **Every kind of tag in a file gets the fix,** so an older one can't still show the old value. Pictures and everything else stay as they were.
  - **A file is put back byte for byte** if writing fails halfway, or if its audio comes out any different, which its fingerprint shows. A file that's playing isn't written. Either way the fix stays in Tycho, and the list says why.
  - **The files are read again afterwards,** so the library has what they say now.
  - Tried on copies of three albums: 17 files written and put back again, each keeping its track and its cover.

### Fixes and skips

```sql
-- History: rows are never deleted
fixes  (id, path, field, value, before, source, about, decided_at, applied_at, undone_at)
skips  (gap PRIMARY KEY, decided_at)  -- a gap that was left as it is, by what it was about
```

- **A fix belongs to a file,** as tags do. `before` is what the tag said, kept for undoing. `source` is where the suggestion came from: the album, the folder, the file name, a song's title, the artist, MusicBrainz, Discogs, or someone typing it.
- **Leftover comments, maybe later:** about 2,400 of the collection's 5,800 comments are leftovers: store receipts ("Amazon.com Song ID: …"), rippers' and sites' signatures, "Track 8". Judging what a comment says doesn't scale past one collection. Where it repeats does: the same comment, with digits alike, on many albums by different artists isn't about the music. Technical ones, such as iTunes' gapless data, are known by their labels and never touched. Left out for now, as comments never show in Tycho, and the one way they hurt, a comment in no language that blocked writing, is fixed.
- **A decision is labelled what of which,** the same way for every kind: "Year of Cross: 1993", "Spelling of Korn", "Titles of Disc A". Labels written before that were rewritten to match.
- **A gap is known by what it's about,** such as "the year of this album", so skipping survives a rescan, but not a change to the tags it was about.

## Design

A Rust library (`core/`), a Tauri 2 app (`src-tauri/`) and a React UI (`ui/`), as in ROCI. `cli/` is a command line for trying out the core. The Tauri app gets the tray icon with "Open Tycho" and "Quit Tycho" around its own items, the opening of the window, staying in the tray once it's closed, the saving of `settings.json` and its updates from [Medina](https://github.com/nerdstep/medina)'s crate, at the tag named in `src-tauri/Cargo.toml`. How the window is built and what the tray's items do stay Tycho's. CI runs Medina's checks on Windows and macOS (`.github/workflows/ci.yml`).

- **Playback:** Symphonia decodes MP3, AAC, FLAC and Ogg Vorbis, and cpal plays it. Windows converts the sample rate and channels. Whether macOS does the same for it is untried. Tracks with the same sample rate follow each other without a gap.
- **The deck** (`core/src/deck.rs`) ties the player, what's up next and the history together. The window, the tray, the media keys and the panel are only views of it.
- **Covers:** from the first songs of an album, or a picture in its folder. Small ones are kept in the data folder. Those of playing songs are made each time.
- **Unreadable files:** after someone asks for a scan, the window lists them with the reason and a way to show each in Explorer or Finder. Deleting is up to them, and Tycho looks again when they come back.
- **Damaged files:** they play as far as they go. Where seeking fails, the file is decoded up to that point instead. Of the 5,161 playable files, 7 end well before their tags say.
- **Window:** where music is found and played. It's created when opened and destroyed when closed, and playback carries on from the tray. On macOS, clicking the Dock icon opens it again. The library is shown as albums or as the star field.
- **Panel:** a small native window on the desktop. It's drawn directly, not a web page. Windows only, for now.
- **Media keys** and the system media controls, on Windows only for now. They need a window, and Tycho's own comes and goes, so there's a second one that's never shown.
- **Windows and macOS:** what only Windows has is behind `#[cfg(windows)]`, on the smallest thing that differs. The panel's corner is saved on both, so `Corner` is in `core/src/panel/mod.rs` and the Win32 code in `win32.rs` and `paint.rs` beside it.

### The window

It uses the theme it shares with the other apps, with the same fonts. The theme comes from [Medina](https://github.com/nerdstep/medina), as the TypeScript, oxlint, oxfmt and Vite config, the buttons, the menus, the tooltips and the Theme setting do, at the tag named in `package.json`. As in ROCI, the accent means "press this" and cyan is a measurement. The accent was orange until it became the teal that all the apps share. The station in the header keeps the icon's orange, as it's the icon and not something to press.

It's light or dark as the system has it, or as the **Theme** setting says: System, Light or Dark, in a settings menu next to the folders, as in the other apps. The page tells Tauri the choice once it has loaded, and the title bar follows. The window is built hidden and shown in the theme's background for the app's theme, so it doesn't flash while the page loads. Known gap: the first window of a run opens in the system's colors when someone chose the other one, and turns once the page has loaded, as only the page knows the choice. Every window after that in the run opens in the right colors. It was always dark at first, since brightness has a meaning here. It keeps that meaning in both:

- **In dark,** what was heard lately is brightest, and the rest sinks into the night.
- **In light,** what was heard lately is the darkest ink, and the rest pales toward the page.
- **The star field is a night sky in both.** In a light window it's a dark pane under the header, and the cards and buttons on it are dark too. It was tried as a printed star chart, with ink for light. Nothing can glow on paper, so the stars heard lately, which should stand out most, were blots.

- **Albums are as bright as they're charted.** Under each cover is a row with a star per track: a ring if uncharted, filled if charted. Pointing at a cover shows it in full.
- **An album without a cover** gets a constellation instead, with a star per track. In the collection this was tried on, that's about one in six. While one of its tracks plays, that track's star is in cyan sights, as in the star field, on its tile, its page and in the player.
- **What's playing and what's next** are in a column on the right. In a small window that column is all there is, with a button to find music.
- **The seek bar marks where the track gets charted.** Skipping a part moves the mark, as skipped parts don't count.
- **One search box** for albums, artists and tracks.
- **Shuffle** plays uncharted tracks first, and keeps going.
- **Brightness** starts at full, and loses about two thirds of the way to its lowest, 35%, over 40 days. An uncharted cover has half its brightness, which could become a setting if people ask for one. In dark, a cover loses brightness toward black, and in light the same share toward white, as an old print fades, and it loses color in both.
- **The player's cover of an uncharted track stays dim,** and lights up in one go, over 1.1 seconds, the moment the track is charted, with the star on the seek bar. It used to brighten a little every second as it was heard, which nobody noticed, and its transitions ran end to end, redrawing the window at the display's rate for as long as the track played.

It has no playlists, tag editing, equalizer, skins or settings screen. The settings menu has only the theme and updates, and ends with "Quit Tycho" and its version, as in ROCI and Tightbeam.

### The star field

The whole library on one round chart, like a planisphere. A button next to the search box switches between it and the albums, and the window remembers which. Each remembers the album it had open, so switching back shows it again, and the button for the one that's showing goes back from its album. It's off while Tidy up or a search is shown, which have their own way back.

- **Every track is a star,** and copies share one. Uncharted ones are faint dust, in two shades so it isn't flat. Charted ones glow as bright as they are, and those heard in about the last week shine with four points.
- **Out from the middle is time:** a ring per decade, from the oldest year most of the music is from (the earliest 2% are pulled in) to the newest at the rim. Albums without a year are inside the hub.
- **Around it are regions,** one per family of genres, in an order where neighbors sound alike: rock, punk, metal, electronic, hip hop, reggae, pop & soul, roots, classical, soundtrack and other. Genre tags are sorted into them by parts of their names (`core/src/region.rs`). A region is wider for more tracks, but less than in proportion, and never narrower than 6°. A gap at the top holds the years.
- **Inside a region, artists are in alphabetical order,** so an artist's albums line up from the middle outward. A compilation gets a place of its own.
- **Each album is a constellation,** the same one its tile shows without a cover. Constellations open up when zoomed in.
- **The rim** has a tick for each artist, lit if anything by them is charted, and an arc per region showing how much of it is charted, with the count.
- **What's marked:** the playing star with cyan sights and its constellation drawn, today's signal with orange rings going out, in the theme's `secondary`, and the album under the mouse with its constellation drawn.
- **Double-clicking a star lights up all of its artist's albums:** the rest of the sky dims, each of theirs is lit and named with its year, and they're joined in the order they came out. It stays while moving around, until Escape, the chip at the top, or double-clicking that artist again. It's not on hover, where it jumped about too much. Double-clicking anywhere else zooms in. A star flares when it's charted.
- **Moving around:** the wheel zooms toward the mouse, dragging moves, and double-clicking empty space zooms in. Arrow keys, plus, minus and 0 do the same. Names of albums appear when zoomed in, the brightest first, as many as fit.
- **Clicking a star** picks its album: a dashed circle goes around the album, a small ring marks the song it was picked by, and a card shows how much of it is charted, with buttons to play it or see its tracks.
- **It opens with a sweep** around the dial, the first time it's shown in a window, and a quicker one, 0.8 seconds, each time someone switches back to it from the albums. In a galaxy, the beam and its trail lie in its plane and stay straight, like a radar on a table, uncovering stars where they've been wound to. Not when coming back from an album's tracks or a search, nor when the system asks for less motion.
- **A sonar goes out when someone asks for music to be looked for,** with "Look for new music" or by adding a folder. A ring travels from the core to the rim every 2.4 seconds while the scan runs, lighting what it passes. It goes out at least once, even when the scan is over in a moment. New music it finds stays hidden until a ring that went out after it was found reaches it, so it appears across the years as the ring passes. Scans of their own, when the window opens, are silent. When music is added to an empty library, the star field appears once it's read, and the whole sky comes in with the first ring instead of the opening sweep.
- **It pulses with the music,** while something plays and the star field shows. The spectrum moves round the inside of the rim, so different parts of the music move different parts of the ring, and the playing star swells, glows and brightens its constellation when the kick or snare hits.
  - **The spectrum** is 32 bands, from 40 Hz at the top down both sides to 16 kHz at the bottom, each about a third of an octave. The player measures it with an FFT over the last 46 ms of the music, 86 times a second. Each band adds up the power in the bins it covers, so music that's as loud in each octave shows level. Bands above 1 kHz are lifted 2 dB an octave, as music is quieter up there. It shows 30 dB down from the loudest band lately, which falls 4 dB a second in a quieter part, so a quiet song still moves. On screen a band rises at once and falls back over about 110 ms, and a cap stays at its top for 350 ms before it falls. It sits inside the rim because the artists' ticks and the regions' names are outside it.
  - **The star swells on jumps in the low bands, not on beats or loudness.** It first swelled on beats found in the bass, with a ripple across the dust on strong ones, but it was hard to tell what it hit on, and the ripples looked off. Then it followed how loud the bass was, which held it swollen through a held note. Now it watches the ring from the top round to two o'clock, 40 to about 350 Hz, where a kick and the body of a snare are. A hit is the mean of the three biggest jumps of those bands above how loud each has been over the last 150 ms, less 0.06, times 2.6, so one band flickering doesn't swell it. A swell under way is only started again by a hit 0.15 bigger, so it settles smoothly through the small ones between big ones. It grows over about 30 ms and settles over 120 ms, drawn 60 times a second while it moves. A held note gives one swell as it starts. It's worked out in the window from every measurement, so it moves with what the ring shows.
  - **Each spectrum is measured in the player,** as it puts music into the sound device's buffer, up to two seconds ahead, **and kept by its place in what the device was given,** and the device says when what it's given is heard, its own delay included. Pauses, seeks and skips need nothing more. A thread hands them to the window 120 ms before they're heard, and the window draws each on time.
  - **Only while it's wanted:** without the star field showing, the music isn't listened to, and nothing is sent. Not when the system asks for less motion. While only the pulse moves, the front is drawn 30 times a second, which costs about 2–3% of one core more than the star field does anyway.
  - **Later,** beats from a beat grid that Drift works out ahead of time. It could feed Eos too.
- **Cost:** the stars are drawn by the graphics card with WebGL (`ui/src/lib/skyGl.ts`), all in one go. Lines and text are drawn on canvases behind and in front of them, and the mouse finds stars with the same math, worked out only when it moves. The sky is drawn again only when it changes or moves, and the front 20 times a second while the signal or a playing star is in it. That's about 2% of one core, and nothing while the window is closed, hidden, or showing albums.

#### The galaxy

A button next to the zoom buttons, or T, leans the chart back into a galaxy. The flat chart is what it looks like from straight above, and it's what the star field opens with, as it's the easiest to read.

- **Regions wind into spiral arms** as it leans back, and unwind as it comes back flat. Their names are at the ends of the arms, moved apart where they'd overlap, and the rim and the years fade away.
- **How far an album is from the middle of the disc is how forgotten it is.** Albums heard lately lie in the bright middle. Uncharted and long-faded ones drift out into the haze above and below it, which is thickest around the core, where the oldest music is. An album's stars stay together at one height, so its constellation keeps its shape. Whether it's above or below, and exactly how far, is only for looks.
- **A faint glow around each album** adds up to a haze along the arms: bluer where the music is heard, greyer where it's forgotten. It's drawn at a quarter of the size and spread out, as it's soft anyway, and fades when zoomed in.
- **The same controls everywhere:** dragging moves it, and right-dragging, or dragging with Shift, leans it back and turns it, as in Google Earth. The near side follows the mouse, dragging up leans it back as far as edge-on, and dragging down brings it back flat. The arrow keys move it, and with Shift lean and turn it.
- **Left alone for 4 seconds, it drifts round,** about once in two and a half minutes, 30 times a second. That's about 6% of one core. It holds still while the mouse is on a star or an album is picked, so nothing slides away from under it.
- **The marks for a picked album and today's signal** go around its stars wherever they are, at any angle.

### Updates and releases

Tycho updates itself from its GitHub releases, through Medina's `updates`. It checks a minute after it starts and every 6 hours, downloads a new version, and checks it against the public key in `tauri.conf.json`. "Update automatically" in the settings menu turns the checks off, and "Check for updates" looks now.

- **With the window closed and nothing playing, it installs by itself** and comes back in the tray. That's Windows only: its installer can start the new version without the window, and macOS can't be told to. An update that was tried this way isn't tried again for a day, so one that fails can't restart Tycho over and over.
- **Otherwise it waits.** A bar at the top of the window says the version is ready, with "What's new" and "Restart to update".
- **A copy that wasn't installed never updates itself,** nor does a test copy.
- **A release** is `bun run release 0.1.0`, which tags it, and the Release workflow, which builds the Windows installer and the macOS app into a draft. Both come from Medina, and so do the update bar and the two settings items. What's Tycho's is `src-tauri/src/updates.rs`: when nobody would notice, what to save before the installer ends it, and the commands the window calls.
- **Not tried yet:** a real update. It takes two releases, and the second one is the test.

### The panel

A small player on the desktop, behind all windows. It's off at first, and **Desktop widget** in the tray menu turns it on. It's only on Windows for now: on macOS the tray has no items for it, and its hotkey isn't registered.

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
- [x] Rest and retire
- [ ] Fading, tuned against real history
- [ ] The time dial
- [x] Pulse with the music while it plays, from the audio as it plays
- [ ] Pulse from a beat grid that Drift works out ahead of time

### 3. Tidy

- [x] Find gaps from the library itself, ranked by what's noticed first
- [x] One question at a time, with a suggestion and the evidence
- [x] Fixes kept in Tycho, shown everywhere, undone one by one
- [x] Apply fixes to the files, after a list of the changes, and undo that
- [x] Look up years online, after one yes
- [x] Ask Discogs too, with a token, and find albums by their songs
- [x] Look up track lists, for titles, titles cut short and track numbers
- [x] Look up covers, kept in Tycho and written into the files and next to them when applied
- [ ] Covers that show their back first
- [x] Look up genres, for albums whose songs disagree on it
- [ ] Look up genres, for albums whose genre says nothing

### 4. Drift

- [ ] Work out tempo, energy and timbre from the audio while idle
- [ ] A map by sound, and paths between two tracks

### Maybe

- Skins for the panel
- Eos as a visualizer
- Sharing what's playing over Tightbeam

## Open questions

- How fast should a star fade? Start with a guess, and change it once there's some history.
- Should the star field show the map by sound from milestone 4 as another layout, or replace the regions?
