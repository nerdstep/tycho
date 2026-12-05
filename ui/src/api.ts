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

export interface Heard {
  track: number
  at: number
}

export const api = {
  getLibrary: () => invoke<Library>('get_library'),
  search: (query: string) => invoke<Matches>('search', { query }),
  suggestFolder: () => invoke<string | null>('suggest_folder'),
  chooseFolder: () => invoke<string | null>('choose_folder'),
  addFolder: (folder: string) => invoke<void>('add_folder', { folder }),
  forgetFolder: (folder: string) => invoke<void>('forget_folder', { folder }),
  lookForChanges: () => invoke<void>('look_for_changes'),
  /** In Explorer. */
  showFile: (path: string) => invoke<void>('show_file', { path }),

  /** Today's, or null if it was answered. */
  getSignal: () => invoke<Signal | null>('get_signal'),
  swapSignal: () => invoke<void>('swap_signal'),
  dismissSignal: () => invoke<void>('dismiss_signal'),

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
}

interface Events {
  library: null
  scan: Scan
  songs: Songs
  progress: Progress
  heard: Heard
  signal: Signal | null
}

/** Returns what stops it. */
export function on<E extends keyof Events>(event: E, act: (payload: Events[E]) => void) {
  const stop = listen<Events[E]>(event, ({ payload }) => act(payload))
  return () => void stop.then((off) => off())
}
