import type { Album } from '@/api'

import { constellation, random } from './stars'

// Where everything goes in the star field: a round chart, like a planisphere, of radius 1. The
// oldest music is in the middle and the newest at the rim. Each family of genres has a region
// around it, with the artists in alphabetical order, and each album is a small constellation.

export type Region = Album['region']

/** What people see. They go around clockwise from the top, in the order of core/src/region.rs. */
export const REGIONS: Record<Region, string> = {
  rock: 'Rock',
  punk: 'Punk',
  metal: 'Metal',
  electronic: 'Electronic',
  hipHop: 'Hip hop',
  reggae: 'Reggae',
  soul: 'Pop & soul',
  roots: 'Roots',
  classical: 'Classical',
  soundtrack: 'Soundtrack',
  other: 'Other',
}

const ORDER: Region[] = [
  'rock',
  'punk',
  'metal',
  'electronic',
  'hipHop',
  'reggae',
  'soul',
  'roots',
  'classical',
  'soundtrack',
  'other',
]

/** Albums without a year are inside this. */
export const HUB = 0.12
/** Where the oldest and newest years are. */
const OLDEST = 0.18
const NEWEST = 0.95
/** Left free at the top, for the years. */
const MERIDIAN = (9 * Math.PI) / 180
/** Between two regions. */
const GAP = (1.4 * Math.PI) / 180
/** No region is narrower, however few tracks it has. */
const NARROWEST = (6 * Math.PI) / 180

export interface Star {
  x: number
  y: number
  track: number
  song: number
  /** Which of the chart's albums it's on. */
  album: number
  /** From 0.6 to 1, as longer tracks get bigger stars. */
  size: number
}

export interface Placed {
  album: Album
  /** The middle of its constellation. */
  x: number
  y: number
  /** How far its stars go from the middle. */
  radius: number
  /** Its stars are these in the chart's. */
  first: number
  count: number
  /** Between two of its stars, by their place in the chart's. */
  lines: [number, number][]
}

export interface Artist {
  key: string
  angle: number
  tracks: number[]
}

export interface Wedge {
  region: Region
  /** Clockwise from the top, in radians. */
  from: number
  to: number
  tracks: number[]
  artists: Artist[]
}

export interface Chart {
  stars: Star[]
  albums: Placed[]
  wedges: Wedge[]
  /** The decades that get a ring, and how far out each is. */
  rings: { year: number; radius: number }[]
}

/** Clockwise from the top. */
export const at = (angle: number, radius: number) => ({
  x: Math.sin(angle) * radius,
  y: -Math.cos(angle) * radius,
})

/** Copies are left out, as they share a star with the first one. */
function unique(albums: Album[]) {
  const seen = new Set<number>()
  return albums.flatMap((album) => {
    const songs = album.songs.filter((song) => !seen.has(song.track) && seen.add(song.track))
    return songs.length > 0 ? [{ album, songs }] : []
  })
}

/** Which years the chart spans. A few very old albums don't squeeze all the rest. */
function span(albums: { album: Album; songs: unknown[] }[]) {
  const years = albums
    .flatMap(({ album, songs }) => (album.year === null ? [] : songs.map(() => album.year ?? 0)))
    .toSorted((a, b) => a - b)
  if (years.length === 0) return { from: 1990, to: 2030 }
  const early = years[Math.floor(years.length * 0.02)]
  const from = Math.floor(early / 10) * 10
  const to = Math.max(from + 10, Math.ceil((years[years.length - 1] + 1) / 5) * 5)
  return { from, to }
}

/** How much of the circle each region gets: more for more tracks, but less than in proportion. */
function widths(counts: number[]) {
  const room = 2 * Math.PI - MERIDIAN - GAP * Math.max(0, counts.length - 1)
  const weights = counts.map((count) => count ** 0.8)
  const narrow = new Set<number>()
  for (;;) {
    const left = room - narrow.size * NARROWEST
    const total = weights.reduce((sum, weight, i) => (narrow.has(i) ? sum : sum + weight), 0)
    const fits = weights.findIndex((w, i) => !narrow.has(i) && (left * w) / total < NARROWEST)
    if (fits === -1) return weights.map((w, i) => (narrow.has(i) ? NARROWEST : (left * w) / total))
    narrow.add(fits)
  }
}

export function chart(albums: Album[]): Chart {
  const found = unique(albums)
  const years = span(found)
  const radius = (year: number) =>
    OLDEST +
    ((NEWEST - OLDEST) * (Math.max(year, years.from - 0.5) - years.from)) / (years.to - years.from)

  const regions = ORDER.flatMap((region) => {
    const inside = found.filter(({ album }) => album.region === region)
    return inside.length > 0 ? [{ region, inside }] : []
  })
  const sizes = widths(regions.map(({ inside }) => inside.reduce((n, a) => n + a.songs.length, 0)))

  const stars: Star[] = []
  const placed: Placed[] = []
  const wedges: Wedge[] = []
  let start = MERIDIAN / 2
  for (const [i, { region, inside }] of regions.entries()) {
    const wedge: Wedge = { region, from: start, to: start + sizes[i], tracks: [], artists: [] }
    start = wedge.to + GAP

    // Compilations aren't by one artist, so each has a place of its own.
    const lanes = Map.groupBy(inside, ({ album }) =>
      album.artistKey === 'variousartists' ? `${album.artistKey} ${album.id}` : album.artistKey,
    )
    const keys = [...lanes.keys()].toSorted()
    const weight = (key: string) =>
      Math.sqrt((lanes.get(key) ?? []).reduce((n, a) => n + a.songs.length, 0)) + 1
    const total = keys.reduce((sum, key) => sum + weight(key), 0)
    const margin = Math.min(GAP, (wedge.to - wedge.from) * 0.04)
    const room = wedge.to - wedge.from - 2 * margin
    let lane = wedge.from + margin

    for (const key of keys) {
      const width = (room * weight(key)) / total
      const artist: Artist = { key, angle: lane + width / 2, tracks: [] }
      for (const { album, songs } of lanes.get(key) ?? []) {
        const next = random(album.id)
        const turn = artist.angle + (next() - 0.5) * width * 0.6
        const out =
          album.year === null
            ? 0.03 + next() * (HUB - 0.05)
            : radius(album.year + 0.15 + next() * 0.7)
        const middle = at(turn, out)
        const reach = 0.006 + 0.003 * Math.sqrt(songs.length)
        const shape = constellation(album.id, songs.length)
        const longest = Math.max(1, ...songs.map((song) => song.durationMs))
        const first = stars.length
        for (const [n, song] of songs.entries()) {
          const [px, py] = shape.stars[n]
          stars.push({
            x: middle.x + ((px - 50) / 39) * reach,
            y: middle.y + ((py - 50) / 39) * reach,
            track: song.track,
            song: song.id,
            album: placed.length,
            size: 0.6 + 0.4 * Math.sqrt(song.durationMs / longest),
          })
          artist.tracks.push(song.track)
          wedge.tracks.push(song.track)
        }
        const lines = shape.lines.map(([a, b]): [number, number] => [first + a, first + b])
        placed.push({ album, ...middle, radius: reach, first, count: songs.length, lines })
      }
      wedge.artists.push(artist)
      lane += width
    }
    wedges.push(wedge)
  }

  const rings = []
  for (let year = Math.ceil(years.from / 10) * 10; year <= years.to; year += 10) {
    rings.push({ year, radius: radius(year) })
  }
  return { stars, albums: placed, wedges, rings }
}
