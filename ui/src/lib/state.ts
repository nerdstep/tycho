import { createContext, useCallback, useContext, useEffect, useMemo, useState } from 'react'

import {
  api,
  on,
  type Album,
  type Library,
  type Matches,
  type Progress,
  type Scan,
  type Songs,
} from '@/api'

import { missingCovers } from './covers'
import type { Heard } from './stars'

/** How often the sky is drawn again, as it fades. */
const FADE_MS = 10 * 60 * 1000

/** Does something, and shows what went wrong if it fails. */
export type Run = (act: () => Promise<unknown>) => void

export const RunContext = createContext<Run>(() => {})
export const useRun = () => useContext(RunContext)

/** What's known about the sky. */
export interface Sky {
  heard: Heard
  now: number
}

/** Where a song is, from its ID. */
export type Places = ReadonlyMap<number, { album: Album; at: number }>

export function useLibrary(onError: (e: string) => void) {
  const [library, setLibrary] = useState<Library | null>(null)
  const [scan, setScan] = useState<Scan>({ running: null, problem: null, failed: [] })
  const [sky, setSky] = useState<Sky>(() => ({ heard: new Map(), now: Date.now() }))

  const reload = useCallback(
    () =>
      api.getLibrary().then(
        (next) => {
          const songs = next.albums.flatMap((album) => album.songs)
          const heard = songs.flatMap(({ track, heardAt }) =>
            heardAt === null ? [] : [[track, heardAt] as const],
          )
          // Some may have been added.
          missingCovers.clear()
          setLibrary(next)
          setScan(next.scan)
          setSky({ heard: new Map(heard), now: Date.now() })
        },
        (e: unknown) => onError(String(e)),
      ),
    [onError],
  )

  useEffect(() => {
    const stops = [
      on('library', () => void reload()),
      on('scan', setScan),
      on('heard', ({ track, at }) =>
        setSky(({ heard }) => ({ heard: new Map(heard).set(track, at), now: Date.now() })),
      ),
    ]
    void reload()
    const timer = setInterval(() => setSky(({ heard }) => ({ heard, now: Date.now() })), FADE_MS)
    return () => {
      clearInterval(timer)
      for (const stop of stops) stop()
    }
  }, [reload])

  const places: Places = useMemo(
    () =>
      new Map(
        library?.albums.flatMap((album) =>
          album.songs.map((song, at) => [song.id, { album, at }] as const),
        ),
      ),
    [library],
  )
  return { library, places, scan, sky, reload }
}

const NOTHING: Songs = { current: null, next: [], endless: false }

export function useSongs() {
  const [songs, setSongs] = useState(NOTHING)
  useEffect(() => {
    const stop = on('songs', setSongs)
    void api.getPlayer().then((player) => setSongs(player.songs))
    return stop
  }, [])
  return songs
}

/** Changes every second, so only for what shows it. */
export function useProgress() {
  const [progress, setProgress] = useState<Progress | null>(null)
  useEffect(() => {
    const stop = on('progress', setProgress)
    void api.getPlayer().then((player) => setProgress(player.progress))
    return stop
  }, [])
  return progress
}

/** What matches, or null if nothing is searched for. The last matches stay until there are new ones. */
export function useSearch(query: string, library: Library | null) {
  const [matches, setMatches] = useState<Matches | null>(null)
  const isSearch = query.trim() !== ''
  useEffect(() => {
    // It's searched again when the library changes.
    if (!isSearch || !library) return undefined
    let isLatest = true
    void api.search(query).then((next) => {
      if (isLatest) setMatches(next)
    })
    return () => {
      isLatest = false
    }
  }, [query, isSearch, library])
  return isSearch ? matches : null
}
