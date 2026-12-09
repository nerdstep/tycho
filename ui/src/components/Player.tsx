import { Button } from '@nerdstep/medina/ui/button'
import { Pause, Play, RefreshCw, SkipBack, SkipForward, Volume2, X } from 'lucide-react'
import { useState } from 'react'

import { api, type Album, type Item, type Progress, type Signal, type Songs } from '@/api'
import { largeCover } from '@/lib/covers'
import { clock } from '@/lib/format'
import { ago, albumBrightness } from '@/lib/stars'
import { useProgress, useRun, type Places, type Sky } from '@/lib/state'
import { toPlay } from '@/lib/verdicts'

import { Cover } from './Cover'
import { IconButton } from './IconButton'
import { Problem } from './Problem'
import { SPARK } from './Stars'
import { UpNext } from './UpNext'
import { VerdictMenu } from './Verdicts'

/** How bright the cover of an uncharted track is, until it's charted. */
const DARK = 0.1

/** The current song, its controls, and what's up next. */
export function Player({
  songs,
  places,
  sky,
  signal,
  onOpen,
}: {
  songs: Songs
  places: Places
  sky: Sky
  /** Today's, unless it was answered, which is offered while nothing plays. */
  signal: Signal | null
  onOpen: (album: number) => void
}) {
  const progress = useProgress()
  const run = useRun()
  const { current } = songs
  const offered = signal ? places.get(signal.album)?.album : undefined
  return (
    <div className="player flex min-h-0 flex-1 flex-col">
      <div className="px-4">
        {current && progress ? (
          <Current
            // A new one for each turn, as it remembers how that began.
            key={current.id}
            item={current}
            progress={progress}
            places={places}
            sky={sky}
            onOpen={onOpen}
          />
        ) : offered ? (
          <Offered album={offered} reason={signal?.reason ?? ''} sky={sky} onOpen={onOpen} />
        ) : (
          <p className="py-16 text-center text-muted-foreground">
            Nothing is playing. Pick an album, or shuffle.
          </p>
        )}
        {progress?.problem && (
          <Problem
            text={progress.problem}
            file={progress.file}
            className="mb-3 text-[13px]"
            onSeen={() => run(api.dismiss)}
          />
        )}
      </div>
      <UpNext songs={songs} sky={sky} />
    </div>
  )
}

/** Today's signal, while nothing plays, laid out like what's playing. */
function Offered({
  album,
  reason,
  sky,
  onOpen,
}: {
  album: Album
  reason: string
  sky: Sky
  onOpen: (album: number) => void
}) {
  const run = useRun()
  return (
    <section aria-labelledby="offered">
      <Cover
        src={largeCover(album.id)}
        album={album}
        sky={sky}
        lit={albumBrightness(album, sky.heard, sky.now)}
        className="mx-auto mb-3.5 w-full max-w-[min(100%,38vh)] short:max-w-[24vh]"
      />
      <div className="flex items-center justify-between gap-2">
        <h2 id="offered" className="font-sans text-[13px] text-muted-foreground">
          Today’s signal
        </h2>
        <IconButton
          icon={X}
          label="Not today"
          size="icon-sm"
          className="-mr-1.5"
          onClick={() => run(api.dismissSignal)}
        />
      </div>
      <div className="select-text">
        <button
          type="button"
          onClick={() => onOpen(album.id)}
          className="block max-w-full rounded text-left outline-none hover:underline hover:underline-offset-3 focus-visible:ring-3 focus-visible:ring-ring/50"
        >
          <span className="line-clamp-2 font-heading text-[19px] leading-snug font-medium">
            {album.title}
          </span>
        </button>
        <p className="truncate text-muted-foreground">{album.artist}</p>
        <p className="mt-1 text-[13px] text-muted-foreground">{reason}</p>
      </div>
      <div className="mt-3.5 mb-3.5 flex flex-wrap gap-2">
        <Button onClick={() => run(() => api.play(toPlay(album.songs)))}>
          <Play className="fill-current" />
          Play
        </Button>
        <Button variant="outline" onClick={() => run(api.swapSignal)}>
          <RefreshCw />
          Another one
        </Button>
      </div>
    </section>
  )
}

function Current({
  item,
  progress,
  places,
  sky,
  onOpen,
}: {
  item: Item
  progress: Progress
  places: Places
  sky: Sky
  onOpen: (album: number) => void
}) {
  const run = useRun()
  const heardAt = sky.heard.get(item.track)
  const [before] = useState(heardAt)
  /** Where the star was charted just now. */
  const [chartedAt, setChartedAt] = useState<number | null>(null)
  if (before === undefined && heardAt !== undefined && chartedAt === null) {
    setChartedAt(progress.positionMs)
  }
  const place = places.get(item.song)
  const album = place?.album
  const song = place?.album.songs[place.at]

  return (
    <>
      {album && (
        <Cover
          src={largeCover(item.song)}
          album={album}
          sky={sky}
          lit={heardAt === undefined ? DARK : 1}
          playing={item.song}
          // In a low window, there has to be room for the rest.
          className="mx-auto mb-3.5 w-full max-w-[min(100%,38vh)] short:max-w-[24vh]"
        />
      )}
      <div className="select-text">
        <h2 className="line-clamp-2 text-[19px] leading-snug">{item.title}</h2>
        <p className="truncate text-muted-foreground">{item.artist}</p>
        <button
          type="button"
          onClick={() => item.album !== null && onOpen(item.album)}
          className="block max-w-full truncate rounded text-muted-foreground outline-none hover:text-foreground hover:underline hover:underline-offset-3 focus-visible:ring-3 focus-visible:ring-ring/50"
        >
          {item.albumTitle}
        </button>
      </div>
      <Seek item={item} progress={progress} before={before} chartedAt={chartedAt} sky={sky} />
      <div className="mt-2.5 mb-3.5 flex items-center gap-1.5">
        <IconButton
          icon={SkipBack}
          solid
          label="Previous"
          className="size-9.5 text-foreground [&_svg]:size-4.5!"
          onClick={() => run(api.back)}
        />
        <button
          type="button"
          aria-label={progress.paused ? 'Play' : 'Pause'}
          onClick={() => run(api.playPause)}
          className="grid size-11.5 place-items-center rounded-full bg-foreground text-background outline-none hover:bg-[light-dark(black,white)] focus-visible:ring-3 focus-visible:ring-ring/50 active:translate-y-px"
        >
          {progress.paused ? (
            <Play className="size-5 fill-current" />
          ) : (
            <Pause className="size-5 fill-current" />
          )}
        </button>
        <IconButton
          icon={SkipForward}
          solid
          label="Next"
          className="size-9.5 text-foreground [&_svg]:size-4.5!"
          onClick={() => run(api.skip)}
        />
        <Volume volume={progress.volume} />
        {song && <VerdictMenu songs={[song]} now={sky.now} className="-mr-2" />}
      </div>
    </>
  )
}

const filled = (share: number) => ({ '--at': `${Math.min(1, share) * 100}%` })

function Seek({
  item,
  progress,
  before,
  chartedAt,
  sky,
}: {
  item: Item
  progress: Progress
  /** When it was last heard before this. */
  before: number | undefined
  chartedAt: number | null
  sky: Sky
}) {
  const run = useRun()
  /** Where it's being dragged to, until the player is there. */
  const [held, setHeld] = useState<{ to: number; until: Progress | null } | null>(null)
  if (held?.until && held.until !== progress) setHeld(null)
  const position = held?.to ?? progress.positionMs
  const duration = Math.max(item.durationMs, progress.positionMs, 1)

  const go = () => {
    if (!held || held.until) return
    setHeld({ ...held, until: progress })
    run(() => api.seek(held.to))
  }

  // The star is where the track will be charted if it goes on from here. Seeking moves it, as
  // skipped parts don't count.
  const left = item.enoughMs - progress.listenedMs
  const goal = progress.positionMs + left
  const isUncharted = before === undefined && chartedAt === null
  const canBeCharted = isUncharted && goal < duration

  let state: string
  if (chartedAt !== null) state = 'Charted just now'
  else if (before !== undefined) state = `Last heard ${ago(before, sky.now).toLowerCase()}`
  else state = canBeCharted ? `Charted in ${clock(left + 999)}` : 'Uncharted'

  return (
    <>
      <div className="relative mt-3.5">
        <input
          type="range"
          aria-label="Position"
          aria-valuetext={`${clock(position)} of ${clock(duration)}`}
          min={0}
          max={duration}
          step={1000}
          value={position}
          onChange={(e) => setHeld({ to: Number(e.target.value), until: null })}
          onPointerUp={go}
          onKeyUp={go}
          onBlur={go}
          className="slider outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
          style={filled(position / duration)}
        />
        {canBeCharted && <Mark at={goal / duration} />}
        {chartedAt !== null && <Mark at={chartedAt / duration} charted />}
      </div>
      <div className="flex justify-between gap-2 text-xs whitespace-nowrap text-muted-foreground tabular-nums">
        <span>{clock(position)}</span>
        <span className={chartedAt === null ? '' : 'text-data'}>{state}</span>
        <span>{clock(duration)}</span>
      </div>
    </>
  )
}

/** On the seek bar. */
function Mark({ at, charted = false }: { at: number; charted?: boolean }) {
  return (
    <svg
      viewBox="0 0 16 16"
      className={`pointer-events-none absolute top-px -ml-2 size-4 overflow-visible ${charted ? 'charted' : ''}`}
      style={{ left: `${at * 100}%` }}
      aria-hidden
    >
      {charted ? (
        <path d={SPARK} fill="var(--star)" />
      ) : (
        <circle
          cx="8"
          cy="8"
          r="4.5"
          fill="var(--background)"
          stroke="var(--muted-foreground)"
          strokeWidth="1.5"
        />
      )}
    </svg>
  )
}

function Volume({ volume }: { volume: number }) {
  const run = useRun()
  /** While it's being dragged, as the player is a little behind. */
  const [held, setHeld] = useState<number | null>(null)
  const shown = held ?? volume
  const release = () => setHeld(null)
  return (
    <label className="ml-auto flex w-28 items-center gap-2 text-muted-foreground">
      <Volume2 className="size-4.5 shrink-0" />
      <input
        type="range"
        aria-label="Volume"
        min={0}
        max={100}
        value={Math.round(shown * 100)}
        onChange={(e) => {
          const next = Number(e.target.value) / 100
          setHeld(next)
          run(() => api.setVolume(next))
        }}
        onPointerUp={release}
        onKeyUp={release}
        onBlur={release}
        className="slider outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
        style={filled(shown)}
      />
    </label>
  )
}
