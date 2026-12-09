import { convertFileSrc } from '@tauri-apps/api/core'

import type { Site } from '@/api'

// Where Tycho's own `cover` protocol is: `http://cover.localhost/` in WebView2, and
// `cover://localhost/` in macOS's webview. Tauri knows which.
const COVERS = convertFileSrc('', 'cover')

/** Those that were asked for in vain, so they aren't asked for again while scrolling. */
export const missingCovers = new Set<string>()

/** Goes up when a cover is picked, applied or undone, so the window asks for them again. */
let version = 0
const fresh = () => (version > 0 ? `?v=${version}` : '')

/** After a cover was picked, applied or undone. */
export const coversChanged = () => {
  version += 1
  missingCovers.clear()
}

/** Where the covers are that Tycho makes. See src-tauri/src/covers.rs. */
export const smallCover = (album: number) => `${COVERS}small/${album}${fresh()}`
/** The song's own, or else its album's. */
export const largeCover = (song: number) => `${COVERS}large/${song}${fresh()}`
/** A cover a site has for an album, once it was looked for. */
export const offeredCover = (album: number, site: Site) => `${COVERS}offer/${album}/${site}`
