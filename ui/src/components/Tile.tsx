import { Play } from 'lucide-react'
import { memo } from 'react'

import { api, type Album } from '@/api'
import { smallCover } from '@/lib/covers'
import { albumBrightness } from '@/lib/stars'
import { useRun, type Sky } from '@/lib/state'
import { cn } from '@/lib/utils'
import { toPlay } from '@/lib/verdicts'

import { Cover } from './Cover'
import { StarRow } from './Stars'

/** An album in a grid. */
export const Tile = memo(function Tile({
  album,
  sky,
  playing,
  group,
  onOpen,
}: {
  album: Album
  sky: Sky
  /** The song that's playing, if it's on this album. */
  playing: number | undefined
  /** Set on the first one of each, so it can be jumped to. */
  group?: string
  onOpen: (album: number) => void
}) {
  const run = useRun()
  const lit = albumBrightness(album, sky.heard, sky.now)
  const isPlaying = playing !== undefined
  const isRetired = album.songs.every((song) => song.retired)
  return (
    <div className="tile group relative min-w-0" data-group={group}>
      <button
        type="button"
        onClick={() => onOpen(album.id)}
        title={album.title}
        className="block w-full rounded-lg text-left outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
      >
        <Cover
          src={smallCover(album.id)}
          album={album}
          sky={sky}
          lit={lit}
          playing={playing}
          isRetired={isRetired}
        />
        <StarRow album={album} sky={sky} />
        <span
          className={cn(
            'block truncate font-medium',
            isPlaying ? 'text-data' : isRetired && 'text-muted-foreground',
          )}
          style={
            isPlaying || isRetired
              ? undefined
              : {
                  color: `color-mix(in srgb, var(--foreground) ${Math.round(45 + 55 * lit)}%, var(--muted-foreground))`,
                }
          }
        >
          {album.title}
        </span>
        <span className="block truncate text-[13px] text-muted-foreground">
          {/* First, as the rest can be cut off. */}
          {isRetired && 'Retired · '}
          {album.artist}
          {album.year !== null && `, ${album.year}`}
        </span>
      </button>
      {/* As tall as the cover, for the button in its corner. */}
      <div className="pointer-events-none absolute inset-x-0 top-0 flex aspect-square items-end justify-end p-2">
        <button
          type="button"
          aria-label={`Play ${album.title}`}
          onClick={() => run(() => api.play(toPlay(album.songs)))}
          className="pointer-events-auto grid size-9.5 place-items-center rounded-full bg-primary text-primary-foreground opacity-0 transition-opacity outline-none group-hover:opacity-100 hover:brightness-110 focus-visible:opacity-100 focus-visible:ring-3 focus-visible:ring-ring/50"
        >
          <Play className="size-4.5 fill-current" />
        </button>
      </div>
    </div>
  )
})

export const GRID =
  'grid grid-cols-[repeat(auto-fill,minmax(130px,1fr))] gap-x-4 gap-y-5 wide:grid-cols-[repeat(auto-fill,minmax(148px,1fr))]'
