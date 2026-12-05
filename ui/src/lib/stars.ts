import type { Album } from '@/api'

const DAY_MS = 24 * 60 * 60 * 1000
/** A charted star never gets dimmer than this. */
const DIMMEST = 0.35
/** After that long, it has lost about two thirds of the rest. */
const FADES_OVER_DAYS = 40
/** An album that wasn't heard for longer is fading. The daily signal goes by the same time
 * (core/src/signal.rs). */
const FADING_AFTER_DAYS = 30

/** When each track was last heard. Those that aren't in here are uncharted. */
export type Heard = ReadonlyMap<number, number>

const daysSince = (at: number, now: number) => Math.max(0, now - at) / DAY_MS

/** How bright a star is, from 0 for uncharted to 1 for just heard. */
export const brightness = (heardAt: number | undefined, now: number) =>
  heardAt === undefined
    ? 0
    : DIMMEST + (1 - DIMMEST) * Math.exp(-daysSince(heardAt, now) / FADES_OVER_DAYS)

/** An album is as bright as its stars, but the first few count for more. */
export function albumBrightness(album: Album, heard: Heard, now: number) {
  let sum = 0
  for (const song of album.songs) sum += brightness(heard.get(song.track), now)
  return (sum / Math.max(1, album.songs.length)) ** 0.6
}

export const chartedOf = (album: Album, heard: Heard) =>
  album.songs.filter((song) => heard.has(song.track)).length

export function isFading(album: Album, heard: Heard, now: number) {
  const times = album.songs.flatMap((song) => heard.get(song.track) ?? [])
  return times.length > 0 && daysSince(Math.max(...times), now) > FADING_AFTER_DAYS
}

const midnight = (time: number) => new Date(time).setHours(0, 0, 0, 0)

/** For people, like "3 weeks ago". Days are those of the calendar. */
export function ago(at: number, now: number) {
  const days = Math.round((midnight(now) - midnight(at)) / DAY_MS)
  if (days < 1) return 'Today'
  if (days < 2) return 'Yesterday'
  if (days < 14) return `${days} days ago`
  if (days < 60) return `${Math.round(days / 7)} weeks ago`
  if (days < 700) return `${Math.round(days / 30.4)} months ago`
  return `${Math.round(days / 365)} years ago`
}

type Point = [x: number, y: number]

/** The same numbers every time, for the same seed. */
export function random(seed: number) {
  let state = Math.imul(seed, 97) + 13
  return () => {
    state = (state + 0x6d2b79f5) | 0
    let t = Math.imul(state ^ (state >>> 15), 1 | state)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

const distance = (a: Point, b: Point) => Math.hypot(a[0] - b[0], a[1] - b[1])

/** Stars that aren't too close together, and the lines between them. On a field from 0 to 100. */
export function constellation(seed: number, count: number) {
  const next = random(seed)
  const stars: Point[] = []
  while (stars.length < count) {
    // Of a few places, the one with the most room.
    let best: Point = [50, 50]
    let room = -1
    for (let i = 0; i < 9; i++) {
      const place: Point = [11 + next() * 78, 11 + next() * 78]
      const nearest = Math.min(1000, ...stars.map((star) => distance(star, place)))
      if (nearest > room) [best, room] = [place, nearest]
    }
    stars.push(best)
  }

  // The shortest lines that connect them all.
  const lines: [from: number, to: number][] = []
  const joined = [0]
  const left = new Set(stars.keys())
  left.delete(0)
  while (left.size > 0) {
    let [from, to, shortest] = [0, 0, Infinity]
    for (const a of joined) {
      for (const b of left) {
        const length = distance(stars[a], stars[b])
        if (length < shortest) [from, to, shortest] = [a, b, length]
      }
    }
    lines.push([from, to])
    joined.push(to)
    left.delete(to)
  }
  return { stars, lines }
}
