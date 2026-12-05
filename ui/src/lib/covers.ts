/** Where the covers are that Tycho makes. See src-tauri/src/covers.rs. */
export const smallCover = (album: number) => `http://cover.localhost/small/${album}`
/** The song's own, or else its album's. */
export const largeCover = (song: number) => `http://cover.localhost/large/${song}`

/** Those that were asked for in vain, so they aren't asked for again while scrolling. */
export const missingCovers = new Set<string>()
