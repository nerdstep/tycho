import { convertFileSrc } from '@tauri-apps/api/core'

// Where Tycho's own `cover` protocol is: `http://cover.localhost/` in WebView2, and
// `cover://localhost/` in macOS's webview. Tauri knows which.
const COVERS = convertFileSrc('', 'cover')

/** Where the covers are that Tycho makes. See src-tauri/src/covers.rs. */
export const smallCover = (album: number) => `${COVERS}small/${album}`
/** The song's own, or else its album's. */
export const largeCover = (song: number) => `${COVERS}large/${song}`

/** Those that were asked for in vain, so they aren't asked for again while scrolling. */
export const missingCovers = new Set<string>()
