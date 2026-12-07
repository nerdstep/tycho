# AGENTS.md

Tycho is a music player for Windows and macOS, for rediscovering a collection someone already owns: a Rust library (`core/`), a command line for it (`cli/`), a Tauri 2 app (`src-tauri/`) and a React UI (`ui/`). `README.md` says what it does and how to build it. `PLAN.md` has the design, the measurements behind it and what's next: read the section about a feature before changing it. `GLOSSARY.md` holds its words: use them in code, docs and on screen, and add one when you bring in a new idea.

## Done

- A change is done when the checks in `.github/workflows/ci.yml` pass locally: `bun run check`, `bun run test`, `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings` and `cargo test --locked`, all from the project root. CI runs the Rust ones on Windows and on macOS, and a warning on either fails it.
- A change people will notice also gets a line under `## Unreleased` in `CHANGELOG.md`. That section becomes the release text, so write it for someone who uses Tycho, not for someone who works on it.
- A change to how something works also updates its section in `PLAN.md`.
- Commit messages and PR titles follow Conventional Commits (`feat:`, `fix:`, `refactor:`, `docs:`, `chore:` …). PRs squash-merge, so the title becomes the commit on `main`.

## What Tycho must stay

"What Tycho must stay" in `PLAN.md` has the four rules. The one that code breaks most easily: Tycho never changes, moves or deletes a music file unless someone asked it to, after seeing what will change.

## Gotchas

- There's no Mac to try things on. macOS code is compiled and tested by CI only, and nobody has run that build. Say so in a PR that touches it.
- The panel on the desktop and the media keys are Windows-only: `core/src/panel/win32.rs`, `src-tauri/src/panel.rs` and `src-tauri/src/media.rs`, behind `#[cfg(windows)]`. What only they use is behind it too, or macOS fails on unused code. `Corner` and the saved settings are the same on both systems.
- A running Tycho locks `target/release/tycho.exe`. Stop it before a release build.
- To try a build next to a real copy, set `TYCHO_DATA_DIR` to an empty folder first. That also turns off single instance, the saved window position and updates.
- Closing the window destroys it, so the webview's memory is freed. State that has to last lives in Rust.
- Build windows on their own thread. `desktop::show_main` does that, through Medina.
- The structs that commands return are mirrored by hand in `ui/src/api.ts`.
- The theme and its Theme setting, the shared UI components, the update bar and the update items in Settings, `store`, the window, tray and updater code (`medina::desktop` and `medina::updates`), the CI checks, the release workflow and script, and the TypeScript, oxlint, oxfmt and Vite config come from [Medina](https://github.com/nerdstep/medina), at the tag named in `package.json`, `src-tauri/Cargo.toml` and the two files in `.github/workflows/`. Change them there, then move all four to the new tag.
- The version lives only in `src-tauri/Cargo.toml`. Releases go through `bun run release` (see "Release it" in `README.md`), which is Medina's script.

## Public repo

Everything committed is public. Databases, lists and covers from real collections stay out of it, and test data is made up. Machine-specific notes go in gitignored `*.local.md` files. Secrets, such as the updater's signing key, go in GitHub repository secrets.
