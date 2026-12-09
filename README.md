# Tycho

Tycho is a small music player for Windows and macOS, for rediscovering a collection you already own. Every track starts as an uncharted star. Playing it charts it, and the ones you neglect slowly fade.

It's young, and nobody has tried the macOS version yet.

<img src="docs/screenshot.png" width="760" alt="Tycho's star field: a music collection drawn as a galaxy, with one album marked as today's signal and a song playing beside it">

## Install

Download the installer from the [latest release](https://github.com/nerdstep/tycho/releases/latest).

- **Windows 10 or 11 (64-bit):** run the `_x64-setup.exe`. Windows may say that it protected your PC, because Tycho isn't signed with a paid certificate. If you trust it, choose **More info**, then **Run anyway**.
- **macOS 15.3 or later (Apple Silicon):** open the `.dmg` and drag Tycho to Applications. Open it once, then go to **System Settings → Privacy & Security** and choose **Open Anyway**.

Give it the folders your music is in. It plays MP3, AAC, FLAC and Ogg Vorbis files. Closing the window leaves Tycho in the tray, and the music goes on.

## What it does

- **Charts what you hear.** A track counts as heard after half of it, or 4 minutes. A charted track is bright at first and fades with the time since you last heard it. It never becomes uncharted again.
- **Today's signal** offers one forgotten album a day and says why: "From 2008. Uncharted. You have 3 more by them." Play it, swap it or ignore it. It never sends a notification.
- **The star field** shows your whole collection as a sky: the oldest music in the middle, the newest at the rim, and each family of genres in its own region.
- **Shuffle** plays uncharted tracks first.
- **Rest or retire** a track or an album you don't want to hear for a while, or at all. Tycho leaves it out of shuffle and the signal, and never touches the file.
- **Tidy up** finds what's missing or misspelled in your tags, such as an album without a year or an artist spelled two ways, and asks one question at a time with a suggested answer. A fix is kept in Tycho first. It's written into your files only when you ask, after a list of every change, and it can be undone.
- **Desktop widget,** on Windows, is a small player in a corner of your desktop, behind your windows: what's playing, with buttons for back, pause and next. Scroll over it to change the volume, or click the cover to open Tycho. It's off until you turn on **Desktop widget** in the tray menu. If [ROCI](https://github.com/nerdstep/roci)'s or [Tightbeam](https://github.com/nerdstep/tightbeam)'s widget is on the desktop too, they line up in the same corner.
- **Media keys** work on Windows. The macOS version has neither the widget nor the keys yet.

<img src="docs/widget.png" width="420" alt="Tycho's desktop widget: a small see-through card with a song's cover, title and artist, how far it has played, and buttons for back, pause and next">

There are no streaks, scores or reminders. Not listening for a month costs nothing but a little starlight.

## Privacy

There's no account, and nothing about you or your music is collected. Your library and listening history stay on your computer. Tycho only goes online for two things:

- **Updates.** It checks GitHub a minute after it starts and then every 6 hours, which tells GitHub your IP address and that you use Tycho. You can turn it off in Settings.
- **Looking up an album,** in Tidy up, and only after you've said yes once. It sends the names of the artist and the album to MusicBrainz, and to Discogs if you give it a token from your own Discogs account. Nothing about what you listen to is sent, and you can turn it off again.

Tycho never changes, moves or deletes a music file unless you asked it to, after seeing what will change.

## Updates

Tycho downloads a new version in the background and checks its signature. On Windows, with the window closed and nothing playing, it installs it and comes back in the tray. Otherwise a bar at the top of the window offers to restart.

## Build it yourself

You need [Rust](https://rustup.rs) and [Bun](https://bun.sh).

```powershell
bun install
bun run tauri dev               # the app, reloading as you edit
bun run tauri build --no-bundle # target/release/tycho.exe
bun run tauri build             # also an installer, in target/release/bundle
```

A copy that wasn't installed never updates itself. To run a test copy next to your own, set `TYCHO_DATA_DIR` to an empty folder first.

- `core/`: the library, the player and what Tycho remembers, without the app.
- `cli/`: a command line for trying out the core.
- `src-tauri/`: the app: the tray, the window and the commands the UI calls.
- `ui/`: the React UI.
- [PLAN.md](PLAN.md): what's next, and the reasons behind what's there. [GLOSSARY.md](GLOSSARY.md) has its words.

The theme, the shared components, the tooling config, the updater and the release steps come from [Medina](https://github.com/nerdstep/medina), which Tycho shares with its sibling apps.

CI runs these on Windows and macOS, on every push to main and every pull request:

```powershell
bun run check; bun run test
cargo fmt --check; cargo clippy --all-targets -- -D warnings; cargo test
```

## Release it

Add what changed under **Unreleased** in [CHANGELOG.md](CHANGELOG.md), push, and let CI pass. Then:

```powershell
bun run release 0.1.0
```

It sets the version and pushes a tag, and GitHub builds the Windows installer and the macOS app into a draft release. Installed copies update once you publish it.

Both halves can be tried without releasing anything. `bun run release 0.1.0 -DryRun` shows the commit it would make and puts the files back. `gh workflow run release.yml` builds both on GitHub and keeps them with the run.

The update is signed with a private key, which the build reads from the repository secret `TAURI_SIGNING_PRIVATE_KEY`. Keep a backup of it. Without it, installed copies can't update any more.

## License

[MIT](LICENSE)
