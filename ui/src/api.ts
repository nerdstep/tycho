import { getVersion } from '@tauri-apps/api/app'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

// The same as the structs in src-tauri/src/library.rs and player.rs. Times are in
// milliseconds, and points in time are since 1970.

export interface Song {
  id: number
  track: number
  title: string
  artist: string
  disc: number | null
  number: number | null
  durationMs: number
  /** When the track was last heard, or null if it's uncharted. */
  heardAt: number | null
  /** Until when the track rests, if it was rested and not brought back. It can be over. */
  restingUntil: number | null
  retired: boolean
}

export interface Album {
  id: number
  title: string
  artist: string
  /** The same for all spellings of the artist, and what albums are sorted by. */
  artistKey: string
  year: number | null
  /** The family of genres most of its songs are in, and so its region in the star field. */
  region:
    | 'rock'
    | 'punk'
    | 'metal'
    | 'electronic'
    | 'hipHop'
    | 'reggae'
    | 'soul'
    | 'roots'
    | 'classical'
    | 'soundtrack'
    | 'other'
  songs: Song[]
}

/** Rest or retire, or bringing back, which clears either. See "Verdicts" in PLAN.md. */
export type Verdict = 'rest' | 'retire' | 'back'

/** A file that couldn't be read. */
export interface Failed {
  path: string
  name: string
  folder: string
  why: string
}

export interface Scan {
  /** How many files were looked at, and how many there are. */
  running: [number, number] | null
  problem: string | null
  failed: Failed[]
}

export interface Library {
  folders: string[]
  /** By artist and year. */
  albums: Album[]
  scan: Scan
}

/** IDs. */
export interface Matches {
  albums: number[]
  songs: number[]
}

/** A song's turn. The same song can have more than one. */
export interface Item {
  id: number
  song: number
  track: number
  /** Null if the song is gone from the library. It still plays. */
  album: number | null
  title: string
  artist: string
  albumTitle: string
  durationMs: number
  /** How much of it has to be listened to until it counts as heard. */
  enoughMs: number
}

export interface Songs {
  current: Item | null
  next: Item[]
  /** Whether more will follow at random. */
  endless: boolean
}

export interface Progress {
  positionMs: number
  /** Without pauses and skipped parts. */
  listenedMs: number
  paused: boolean
  /** From 0 to 1. */
  volume: number
  problem: string | null
  /** The file that the problem is about, if any. */
  file: string | null
}

/** The daily signal. */
export interface Signal {
  album: number
  /** For people. */
  reason: string
}

/** A tag that can be fixed. */
export type Field =
  | 'title'
  | 'artist'
  | 'albumArtist'
  | 'album'
  | 'genre'
  | 'year'
  | 'number'
  /** The front cover, in a music file or as a picture next to it. */
  | 'cover'

/** What a fix would change in one file. */
export interface Change {
  song: number
  path: string
  field: Field
  before: string | null
  after: string | null
}

/** Something the tags leave out or disagree on, and what Tycho suggests. See core/src/tidy.rs. */
/** Where an album can be looked up. */
export type Site = 'musicBrainz' | 'discogs'

/** How large a picture is. */
export interface Size {
  width: number
  height: number
}

/** A front cover a site has for an album. */
export interface Offered extends Size {
  site: Site
}

/** How large an album's cover is, by the shorter of its sides, or null if it has none. */
export interface Side {
  album: number
  side: number | null
}

/** An album's cover: how large it is, and whether it's one picked in Tycho, and applied. */
export interface CoverOf {
  size: Size | null
  picked: 'kept' | 'applied' | null
}

/** An album's cover now, and those the sites have. See src-tauri/src/cover_art.rs. */
export interface CoversView {
  /** The one it has, or the one picked for it. */
  yours: Size | null
  offers: Offered[]
  /** The sites that were asked, whether they had one or not. */
  asked: Site[]
}

/** An album as a site knows it. */
export interface Known {
  site: Site
  title: string
  artist: string
  year: number | null
  id: string
  /** How many of the album's songs are on it, when it was found by its songs. */
  matched: { songs: number; of: number } | null
  /** The genres it's filed under, the broadest or most agreed on first. */
  genres: string[]
}

/** What one site said about an album. */
export interface Answer {
  site: Site
  known: Known | null
}

export interface Gap {
  /** Also says what the tags were, so a skip lasts until they change. */
  key: string
  kind:
    | 'noYear'
    | 'spellings'
    | 'artist'
    | 'years'
    | 'noTitles'
    | 'numberedTitles'
    | 'cutTitles'
    | 'albumInArtist'
    | 'cutAlbum'
    | 'albumFile'
    | 'guests'
    | 'noCover'
    | 'genres'
    | 'noNumbers'
  album: number | null
  question: string
  evidence: string[]
  /** One value for everything, or null if each song gets its own. */
  suggestion: string | null
  /** Other values the evidence points to, to take with one click instead. */
  alternatives: string[]
  /** Whether someone can give a value of their own. */
  open: boolean
  /** Whether looking it up online might fill it, which it hasn't been yet. */
  canLookUp: boolean
  /** A site that can still be asked for a second opinion, which isn't asked by itself. */
  canCheck: Site | null
  /** The files that taking the answer leaves out of Tycho, which stay as they are. */
  leavesOut: string[]
  /** What each site said when it was looked up, in the order they were asked. */
  found: Answer[]
  changes: Change[]
  /** What comes with the answer whatever it is, such as a song's own artist moving out of the
   * album artist tag. They're in `changes` too. */
  kept: Change[]
  /** Where the suggestion came from, such as "folder" or "discogs". */
  source: string
}

/** One decision, which fixed one or more tags. */
export interface Decision {
  at: number
  /** What of which: "Year of Cross", "Spelling of Korn". */
  about: string
  fixes: number
  applied: number
  /** What it set every tag to, when that's one value. */
  value: string | null
  /** How many files it left out of Tycho, which nothing is applied for. */
  leftOut: number
  /** Whether it's a cover, which its fixes are the files of. */
  cover: boolean
}

/** One tag of one file, as it would be written. */
export interface Planned {
  /** About how many bytes larger the file gets, for a change that takes room, as a cover does. */
  grows: number | null
  path: string
  field: Field
  from: string | null
  to: string | null
}

/** What came of writing into files. */
export interface Written {
  files: number
  failed: { path: string; why: string }[]
}

export interface Tidy {
  /** The most noticed first. */
  gaps: Gap[]
  /** The latest first. */
  decisions: Decision[]
  /** Whether things may be looked up online. */
  lookups: boolean
  /** Whether Discogs has a token, so it's asked too. */
  discogs: boolean
}

export interface Heard {
  track: number
  at: number
}

/** The same as `Info` in Medina's `updates`. */
export interface Updates {
  /** Whether Tycho updates by itself. Null if this copy can't update itself. */
  auto: boolean | null
  /** The version that's downloaded and ready to install. */
  ready: string | null
}

export const api = {
  getLibrary: () => invoke<Library>('get_library'),
  search: (query: string) => invoke<Matches>('search', { query }),
  /** Rests or retires the tracks of these songs, or brings them back. */
  judge: (songs: number[], verdict: Verdict) => invoke<void>('judge', { songs, verdict }),
  suggestFolder: () => invoke<string | null>('suggest_folder'),
  chooseFolder: () => invoke<string | null>('choose_folder'),
  addFolder: (folder: string) => invoke<void>('add_folder', { folder }),
  forgetFolder: (folder: string) => invoke<void>('forget_folder', { folder }),
  lookForChanges: () => invoke<void>('look_for_changes'),
  /** In Explorer. */
  showFile: (path: string) => invoke<void>('show_file', { path }),
  /** A song's file, in Explorer or Finder. */
  showSong: (song: number) => invoke<void>('show_song', { song }),

  /** Today's, or null if it was answered. */
  getSignal: () => invoke<Signal | null>('get_signal'),
  swapSignal: () => invoke<void>('swap_signal'),
  dismissSignal: () => invoke<void>('dismiss_signal'),

  getTidy: () => invoke<Tidy>('get_tidy'),
  /** Takes the suggestion, or `value` instead for one that's open. */
  acceptGap: (key: string, value: string | null = null) =>
    invoke<void>('accept_gap', { key, value }),
  skipGap: (key: string) => invoke<void>('skip_gap', { key }),
  /** Yes or no to looking things up online. */
  allowLookups: (allowed: boolean) => invoke<void>('allow_lookups', { allowed }),
  /** At MusicBrainz, and at Discogs with a token, once that's allowed. */
  lookUp: (key: string) => invoke<Tidy>('look_up', { key }),
  findCovers: (album: number) => invoke<CoversView>('find_covers', { album }),
  coverSides: () => invoke<Side[]>('cover_sides'),
  coverOf: (album: number) => invoke<CoverOf>('cover_of', { album }),
  chooseCover: (album: number, site: Site) => invoke<void>('choose_cover', { album, site }),
  /** Opens the page of what a site found for a gap. */
  showFound: (key: string, site: Site) => invoke<void>('show_found', { key, site }),
  /** Discogs's token, which is checked there first, or none to forget it. */
  setDiscogs: (token: string | null) => invoke<void>('set_discogs', { token }),
  /** Opens a search for a gap's album in the browser. Tycho sends nothing itself. */
  searchFor: (key: string, site: 'discogs' | 'web') =>
    invoke<void>('search_for', { key, on: site }),
  /** Opens the page at Discogs where a token is made. */
  openDiscogsTokens: () => invoke<void>('open_discogs_tokens'),
  /** One decision, or all of them. What was applied is written back into the files. */
  undoFixes: (at: number | null = null) => invoke<Written>('undo_fixes', { at }),
  /** What applying, or undoing what was applied, would write into the files. */
  planWriting: (at: number | null, undoing: boolean) =>
    invoke<Planned[]>('plan_writing', { at, undoing }),
  /** Writes the fixes of one decision, or of all of them, into their files. */
  applyFixes: (at: number | null = null) => invoke<Written>('apply_fixes', { at }),

  getPlayer: () => invoke<{ songs: Songs; progress: Progress }>('get_player'),
  play: (songs: number[]) => invoke<void>('play', { songs }),
  /** What's up next stays. */
  playNow: (song: number) => invoke<void>('play_now', { song }),
  playNext: (songs: number[]) => invoke<void>('play_next', { songs }),
  add: (songs: number[]) => invoke<void>('add', { songs }),
  playFrom: (item: number) => invoke<void>('play_from', { item }),
  remove: (item: number) => invoke<void>('remove', { item }),
  clear: () => invoke<void>('clear'),
  shuffle: () => invoke<void>('shuffle'),
  back: () => invoke<void>('back'),
  skip: () => invoke<void>('skip'),
  playPause: () => invoke<void>('play_pause'),
  seek: (toMs: number) => invoke<void>('seek', { toMs: Math.round(toMs) }),
  setVolume: (volume: number) => invoke<void>('set_volume', { volume }),
  dismiss: () => invoke<void>('dismiss'),
  /** Whether the star field wants the spectrum of what's playing, as `sound` events. */
  setPulse: (wanted: boolean) => invoke<void>('set_pulse', { on: wanted }),
  getUpdates: () => invoke<Updates>('get_updates'),
  setAutoUpdates: (auto: boolean) => invoke<void>('set_auto_updates', { on: auto }),
  /** Checks now. Resolves to the version that's ready to install. */
  /** Tycho's version, from src-tauri/Cargo.toml. */
  version: () => getVersion(),
  checkForUpdates: () => invoke<string | null>('check_for_updates'),
  /** If it works, Tycho closes and comes back as the new version. */
  installUpdate: () => invoke<void>('install_update'),
  openRelease: () => invoke<void>('open_release'),
  /** As "Quit Tycho" in the tray does. */
  quit: () => invoke<void>('quit'),
}

/** How loud each band of what's playing is about to be. */
export interface Levels {
  inMs: number
  /** From the lowest notes to the highest, each from 0 to 255. */
  bands: number[]
}

interface Events {
  library: null
  /** What's about to be heard, in order. */
  sound: Levels[]
  scan: Scan
  songs: Songs
  progress: Progress
  heard: Heard
  signal: Signal | null
  /** The version that's ready, once it's downloaded. */
  'update-ready': string
}

/** Returns what stops it. */
export function on<E extends keyof Events>(event: E, act: (payload: Events[E]) => void) {
  const stop = listen<Events[E]>(event, ({ payload }) => act(payload))
  return () => void stop.then((off) => off())
}
