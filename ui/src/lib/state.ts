import { createContext, useCallback, useContext, useEffect, useMemo, useState } from 'react'

import {
  api,
  on,
  type Album,
  type Library,
  type Matches,
  type Progress,
  type Scan,
  type Signal,
  type Songs,
  type Tidy,
  type Updates,
} from '@/api'

import { missingCovers } from './covers'
import type { Heard } from './stars'

/** How often the sky is drawn again, as it fades, and how often there may be another signal. */
const REFRESH_MS = 10 * 60 * 1000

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
    const fade = () => setSky(({ heard }) => ({ heard, now: Date.now() }))
    const timer = setInterval(fade, REFRESH_MS)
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

/** Today's signal, unless it was answered. */
export function useSignal(library: Library | null, onError: (e: string) => void) {
  const [signal, setSignal] = useState<Signal | null>(null)
  useEffect(() => {
    // Its album can be gone once the library changes.
    if (!library) return undefined
    const look = () => void api.getSignal().then(setSignal, (e: unknown) => onError(String(e)))
    look()
    const stop = on('signal', setSignal)
    const timer = setInterval(look, REFRESH_MS)
    return () => {
      clearInterval(timer)
      stop()
    }
  }, [library, onError])
  return signal
}

/** Whether Tycho updates by itself, and the version that's ready. The second is to ask again. */
export function useUpdates(onError: (e: string) => void) {
  const [updates, setUpdates] = useState<Updates | null>(null)
  const refresh = useCallback(
    () => api.getUpdates().then(setUpdates, (e: unknown) => onError(String(e))),
    [onError],
  )
  useEffect(() => {
    void refresh()
    // One was downloaded while the window was open.
    return on('update-ready', () => void refresh())
  }, [refresh])
  return [updates, refresh] as const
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

/**
 * How large each album's cover is, by the shorter of its sides, or null where there's none.
 * Asked again whenever the library changes, as a picked cover changes it. The first time, this
 * can take a while, as each album's cover is measured as its small one is made.
 */
export function useCoverSides(library: Library | null) {
  const [sides, setSides] = useState<Map<number, number | null> | null>(null)
  const refresh = useCallback(
    () =>
      api.coverSides().then(
        (found) => setSides(new Map(found.map(({ album, side }) => [album, side]))),
        () => setSides(null),
      ),
    [],
  )
  useEffect(() => {
    if (library) void refresh()
  }, [library, refresh])
  return sides
}

/** The gaps in the tags and what was fixed, looked at again whenever the library changes. */
export function useTidy(library: Library | null, onError: (e: string) => void) {
  const [tidy, setTidy] = useState<Tidy>({
    gaps: [],
    decisions: [],
    lookups: false,
    discogs: false,
  })
  const refresh = useCallback(
    () => api.getTidy().then(setTidy, (e: unknown) => onError(String(e))),
    [onError],
  )
  useEffect(() => {
    if (library) void refresh()
  }, [library, refresh])
  return [tidy, refresh] as const
}
