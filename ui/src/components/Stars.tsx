import { useMemo } from 'react'

import type { Album } from '@/api'
import { brightness, constellation } from '@/lib/stars'
import type { Sky } from '@/lib/state'

/** A star with four points, on a field of 16. */
export const SPARK = 'M8 0 9.7 6.3 16 8 9.7 9.7 8 16 6.3 9.7 0 8 6.3 6.3Z'
/** A constellation with more would be a mess. */
const MOST_STARS = 26

const shade = (bright: number) =>
  `color-mix(in srgb, var(--star) ${Math.round(bright * 100)}%, var(--star-faded))`

/** Says whether a track is charted, and how bright it is. */
export function Star({ track, sky }: { track: number; sky: Sky }) {
  const at = sky.heard.get(track)
  return at === undefined ? (
    <svg viewBox="0 0 14 14" className="size-3.5 shrink-0" role="img" aria-label="Uncharted">
      <circle cx="7" cy="7" r="3" fill="none" stroke="var(--uncharted)" strokeWidth="1.3" />
    </svg>
  ) : (
    <svg viewBox="0 0 16 16" className="size-3.5 shrink-0" role="img" aria-label="Charted">
      <path d={SPARK} fill={shade(brightness(at, sky.now))} />
    </svg>
  )
}

const WIDTH = 150

/** A row with a star for each song of an album. */
export function StarRow({ album, sky }: { album: Album; sky: Sky }) {
  const step = Math.min(10, (WIDTH - 2) / album.songs.length)
  const r = Math.min(2.4, step * 0.36)
  const x = (at: number) => r + 0.6 + at * step
  const small = r * 0.8
  // All uncharted ones are one shape, as most albums have nothing else.
  let rings = ''
  const charted = []
  for (const [at, song] of album.songs.entries()) {
    const heardAt = sky.heard.get(song.track)
    if (heardAt === undefined) {
      rings += `M${(x(at) - small).toFixed(2)} 5a${small} ${small} 0 1 0 ${2 * small} 0a${small} ${small} 0 1 0 ${-2 * small} 0`
    } else {
      const fill = shade(brightness(heardAt, sky.now))
      charted.push(<circle key={song.id} cx={x(at)} cy="5" r={r} fill={fill} />)
    }
  }
  return (
    <svg
      viewBox={`0 0 ${WIDTH} 10`}
      preserveAspectRatio="xMinYMid meet"
      className="mt-2 mb-0.5 block h-2.5 w-full"
      aria-hidden
    >
      <path d={rings} fill="none" stroke="var(--uncharted)" strokeWidth={r * 0.35} opacity="0.7" />
      {charted}
    </svg>
  )
}

/** A ring round the playing song's star, with four ticks, as in the star field. */
function Sights({ at: [cx, cy] }: { at: [number, number] }) {
  const r = 5.6
  const ticks = [0, 1, 2, 3].map((k) => {
    const angle = Math.PI / 4 + (k * Math.PI) / 2
    const [dx, dy] = [Math.cos(angle), Math.sin(angle)]
    return `M${cx + dx * (r + 1.2)} ${cy + dy * (r + 1.2)}L${cx + dx * (r + 3.4)} ${cy + dy * (r + 3.4)}`
  })
  return (
    <g fill="none" stroke="var(--data)" strokeWidth="0.9" strokeLinecap="round">
      <circle cx={cx} cy={cy} r={r} />
      <path d={ticks.join('')} />
    </g>
  )
}

/** Stands in for a missing cover. Longer tracks have bigger stars. */
export function Constellation({
  album,
  sky,
  playing,
}: {
  album: Album
  sky: Sky
  /** The song that's playing, if it's on this album: its star is in the sights, as in the star
   * field. */
  playing?: number
}) {
  const songs = album.songs.slice(0, MOST_STARS)
  const { stars, lines } = useMemo(
    () => constellation(album.id, songs.length),
    [album.id, songs.length],
  )
  const longest = Math.max(1, ...songs.map((song) => song.durationMs))
  return (
    <svg viewBox="0 0 100 100" className="block size-full bg-card" aria-hidden>
      <path
        d={lines.map(([from, to]) => `M${stars[from].join()}L${stars[to].join()}`).join('')}
        stroke="var(--input)"
        strokeWidth="0.55"
      />
      {songs.map((song, i) => {
        const heardAt = sky.heard.get(song.track)
        const r = 1.4 + 1.7 * Math.sqrt(song.durationMs / longest)
        const [cx, cy] = stars[i]
        return heardAt === undefined ? (
          <circle
            key={song.id}
            cx={cx}
            cy={cy}
            r={r * 0.75}
            fill="var(--card)"
            stroke="var(--uncharted)"
            strokeWidth="0.75"
          />
        ) : (
          <circle key={song.id} cx={cx} cy={cy} r={r} fill={shade(brightness(heardAt, sky.now))} />
        )
      })}
      {songs.map((song, i) => song.id === playing && <Sights key={song.id} at={stars[i]} />)}
    </svg>
  )
}
