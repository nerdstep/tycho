import { Button } from '@nerdstep/medina/ui/button'
import { FlaskConical, LocateFixed, Minus, Orbit, Play, Plus, X } from 'lucide-react'
import {
  memo,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type MouseEvent,
  type PointerEvent,
} from 'react'

import { api, type Album, type Item, type Signal } from '@/api'
import { smallCover } from '@/lib/covers'
import { number } from '@/lib/format'
import { pretend } from '@/lib/pretend'
import { REGIONS, chart as layout } from '@/lib/sky'
import { SkyCanvas } from '@/lib/skyCanvas'
import { ago, albumBrightness, chartedOf } from '@/lib/stars'
import { useRun, type Sky } from '@/lib/state'
import { cn } from '@/lib/utils'

import { Cover } from './Cover'
import { IconButton, Night } from './IconButton'
import { SPARK, StarRow } from './Stars'

/** The whole library as stars. */
export const StarField = memo(function StarField({
  albums,
  sky,
  signal,
  current,
  sonar,
  entered,
  isScanning,
  hidden,
  onOpen,
}: {
  albums: Album[]
  sky: Sky
  signal: Signal | null
  current: Item | null
  /** Goes up each time someone asks for music to be looked for, which sends out a sonar. */
  sonar: number
  /** Goes up each time someone switches to the star field, which sweeps it again, quickly. */
  entered: number
  isScanning: boolean
  /** It stays where it was moved to. */
  hidden: boolean
  onOpen: (album: number) => void
}) {
  const chart = useMemo(() => layout(albums), [albums])
  const where = useMemo(
    () => ({
      stars: new Map(chart.stars.map((star, i) => [star.track, i])),
      places: new Map(chart.albums.map((placed, i) => [placed.album.id, i])),
    }),
    [chart],
  )
  const [canvas] = useState(() => new SkyCanvas())
  const box = useRef<HTMLDivElement>(null)
  const [size, setSize] = useState({ w: 0, h: 0 })
  /** The star under the mouse, and where it is. */
  const [pointed, setPointed] = useState<{ star: number; x: number; y: number } | null>(null)
  /** The album that was picked, and the song it was picked by. */
  const [picked, setChosen] = useState<{ album: number; track: number } | null>(null)
  /** The artist whose albums are lit, after a double-click, by their key. */
  const [artist, setArtist] = useState<string | null>(null)
  const [moved, setMoved] = useState(false)
  const [tilted, setTilted] = useState(false)
  const [failed, setFailed] = useState<string | null>(null)
  /** A prototype's made-up history, to see the field full of charted stars. */
  const [isPretend, setPretend] = useState(false)
  const shown = useMemo(() => (isPretend ? pretend(chart, sky) : sky), [isPretend, chart, sky])

  // Both can be gone once the library changes.
  const hover = pointed && pointed.star < chart.stars.length ? pointed : null
  const chosen = picked === null ? null : (where.places.get(picked.album) ?? null)
  const pickedStar = picked === null ? null : (where.stars.get(picked.track) ?? null)
  const playing = current ? (where.stars.get(current.track) ?? null) : null
  const signalled = signal ? (where.places.get(signal.album) ?? null) : null

  useEffect(() => {
    const marks = {
      playing,
      signal: signalled,
      hover: hover?.star ?? null,
      chosen,
      picked: pickedStar,
      artist,
    }
    canvas.show(chart, shown, marks, hidden)
  }, [canvas, chart, shown, hidden, playing, signalled, hover?.star, chosen, pickedStar, artist])

  useEffect(() => {
    if (entered > 0) canvas.sweepAgain()
  }, [canvas, entered])

  // A sonar for each time someone asks for music to be looked for, but only once. One asked for
  // while there was no star field, as the library was empty, brings in the whole sky.
  const opening = useRef(true)
  useEffect(() => {
    const fresh = opening.current
    opening.current = false
    if (sonar <= answered) return
    answered = sonar
    canvas.ping(fresh)
  }, [canvas, sonar])
  useEffect(() => canvas.scan(isScanning), [canvas, isScanning])

  // A star just charted flares up.
  const before = useRef(sky.heard)
  useEffect(() => {
    const was = before.current
    before.current = sky.heard
    if (was === sky.heard || was.size === 0) return
    for (const [track, at] of sky.heard) {
      const star = where.stars.get(track)
      if (star !== undefined && was.get(track) !== at) canvas.flare(star)
    }
  }, [canvas, sky.heard, where])

  useEffect(() => {
    const element = box.current
    if (!element) return undefined
    canvas.attach(
      ['back', 'stars', 'front', 'over'].map((layer) =>
        element.querySelector<HTMLCanvasElement>(`canvas[data-layer=${layer}]`),
      ),
      setFailed,
    )
    const watch = new ResizeObserver(([entry]) => {
      const { width, height } = entry.contentRect
      setSize({ w: Math.round(width), h: Math.round(height) })
      canvas.resize(Math.round(width), Math.round(height))
    })
    watch.observe(element)
    const onShow = () => canvas.kick()
    document.addEventListener('visibilitychange', onShow)
    // Text on the canvas needs the fonts.
    void document.fonts.ready.then(() => canvas.redraw())
    // The wheel has to be able to stop the page from scrolling.
    const onWheel = (e: WheelEvent) => {
      e.preventDefault()
      const r = element.getBoundingClientRect()
      canvas.zoom(Math.exp(-e.deltaY * 0.0016), { x: e.clientX - r.left, y: e.clientY - r.top })
      setPointed(null)
      setMoved(true)
    }
    element.addEventListener('wheel', onWheel, { passive: false })
    return () => {
      watch.disconnect()
      document.removeEventListener('visibilitychange', onShow)
      element.removeEventListener('wheel', onWheel)
      canvas.stop()
    }
  }, [canvas])

  const zoom = (factor: number) => {
    canvas.zoom(factor)
    setPointed(null)
    setMoved(true)
  }
  const turn = (dx: number, dy: number) => {
    canvas.orbit(dx, dy, false)
    setPointed(null)
  }
  const pan = (dx: number, dy: number) => {
    canvas.pan(dx, dy)
    setPointed(null)
  }

  const drag = useRef<{ x: number; y: number; far: number; turning: boolean } | null>(null)
  const tilt = (on: boolean) => {
    canvas.tilt(on)
    setTilted(on)
    setPointed(null)
  }
  const pick = (e: PointerEvent | MouseEvent) => {
    const r = e.currentTarget.getBoundingClientRect()
    const star = canvas.starAt(e.clientX - r.left, e.clientY - r.top)
    const at = star === null ? null : canvas.placeOf(star)
    return star === null || !at ? null : { star, ...at }
  }

  const hovered = hover ? chart.stars[hover.star] : null
  const hoveredAlbum = hovered ? chart.albums[hovered.album].album : null
  const chosenAlbum = chosen === null ? null : chart.albums[chosen].album
  const lit = useMemo(() => {
    const theirs = artist ? chart.albums.filter((placed) => placed.album.artistKey === artist) : []
    return theirs.length > 1 ? { name: theirs[0].album.artist, count: theirs.length } : null
  }, [chart, artist])
  const charted = useMemo(
    () => chart.stars.filter((star) => shown.heard.has(star.track)).length,
    [chart, shown],
  )

  return (
    // A night sky whatever the Theme setting says: `dark` gives it, and everything on it, the
    // theme's dark colors. `Night` tells the tooltips, which are drawn outside of it.
    <Night value>
      <div
        className={cn(
          'dark relative min-h-0 flex-1 overflow-hidden bg-background text-foreground',
          hidden && 'hidden',
        )}
      >
        {/* A canvas can't have buttons for its stars. The keys below stand in for them. */}
        {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions */}
        <div
          ref={box}
          // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex
          tabIndex={0}
          role="application"
          aria-roledescription="star field"
          aria-label={`Star field of ${number(chart.stars.length)} tracks, ${number(charted)} charted. The oldest music is in the middle, the newest at the rim, and each family of genres has its own region. Arrow keys move, and with Shift lean it back and turn it. Plus and minus zoom, 0 goes back, T switches to a galaxy and back.`}
          className={cn(
            'absolute inset-0 touch-none outline-none focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:ring-inset',
            !hover ? 'cursor-grab active:cursor-grabbing' : 'cursor-pointer',
          )}
          onContextMenu={(e) => e.preventDefault()}
          onPointerDown={(e) => {
            // The same everywhere: dragging moves it, and the right button, or the left one with
            // Shift, leans it back into a galaxy and turns it.
            const turning = e.button === 2 || (e.button === 0 && e.shiftKey)
            if (e.button !== 0 && !turning) return
            drag.current = { x: e.clientX, y: e.clientY, far: 0, turning }
            e.currentTarget.setPointerCapture(e.pointerId)
          }}
          onPointerMove={(e) => {
            const held = drag.current
            if (held) {
              const [dx, dy] = [e.clientX - held.x, e.clientY - held.y]
              held.far += Math.abs(dx) + Math.abs(dy)
              Object.assign(held, { x: e.clientX, y: e.clientY })
              if (held.turning) {
                canvas.orbit(dx, dy)
                setTilted(canvas.tilted)
                setPointed(null)
                setMoved(true)
                return
              }
              if (held.far > 4) {
                canvas.pan(dx, dy, true)
                setPointed(null)
                setMoved(true)
                return
              }
            }
            const next = pick(e)
            if (next?.star !== hover?.star) setPointed(next)
          }}
          onPointerUp={(e) => {
            const held = drag.current
            drag.current = null
            if (held && !held.turning && held.far <= 4) {
              const at = pick(e)
              const star = at && chart.stars[at.star]
              setChosen(star && { album: chart.albums[star.album].album.id, track: star.track })
            }
          }}
          onPointerLeave={() => setPointed(null)}
          onDoubleClick={(e) => {
            // On a star by an artist with more albums, it lights them all up, or puts them out
            // again. Anywhere else, it zooms in.
            const at = pick(e)
            const key = at && chart.albums[chart.stars[at.star].album].album.artistKey
            if (key && albumsBy(chart, key) > 1) {
              setArtist(key === artist ? null : key)
              return
            }
            const r = e.currentTarget.getBoundingClientRect()
            canvas.zoom(2.2, { x: e.clientX - r.left, y: e.clientY - r.top })
            setMoved(true)
          }}
          onKeyDown={(e) => {
            const step = 70
            const keys: Record<string, () => void> = {
              // With Shift, as with the mouse, they lean and turn it instead.
              ArrowLeft: () => (e.shiftKey ? turn(-step, 0) : pan(step, 0)),
              ArrowRight: () => (e.shiftKey ? turn(step, 0) : pan(-step, 0)),
              ArrowUp: () => (e.shiftKey ? turn(0, -step / 2) : pan(0, step)),
              ArrowDown: () => (e.shiftKey ? turn(0, step / 2) : pan(0, -step)),
              '+': () => zoom(1.5),
              '=': () => zoom(1.5),
              '-': () => zoom(1 / 1.5),
              '0': () => canvas.home(),
              t: () => tilt(!tilted),
              Enter: () => chosenAlbum && onOpen(chosenAlbum.id),
            }
            const act = keys[e.key]
            if (act) {
              e.preventDefault()
              act()
            } else if (e.key === 'Escape' && (chosen !== null || artist !== null)) {
              e.stopPropagation()
              if (artist === null) setChosen(null)
              else setArtist(null)
            }
          }}
        >
          {['back', 'stars', 'front', 'over'].map((layer) => (
            <canvas key={layer} data-layer={layer} className="absolute inset-0 size-full" />
          ))}
        </div>

        {hover && hovered && hoveredAlbum && (
          <HoverCard
            album={hoveredAlbum}
            track={hovered.track}
            song={hovered.song}
            sky={shown}
            style={{
              top: Math.max(8, Math.min(size.h - 120, hover.y - 36)),
              ...(hover.x < size.w - 300
                ? { left: hover.x + 18 }
                : { right: size.w - hover.x + 18 }),
            }}
          />
        )}

        {chosenAlbum && (
          <ChosenCard
            album={chosenAlbum}
            sky={shown}
            onOpen={() => onOpen(chosenAlbum.id)}
            onClose={() => setChosen(null)}
          />
        )}

        {failed && (
          <p className="absolute inset-x-0 top-1/3 text-center text-warning select-text">
            The stars couldn’t be drawn: {failed}
          </p>
        )}

        {lit && (
          <div className="absolute top-3 left-1/2 z-10 flex -translate-x-1/2 items-center gap-2 rounded-full border bg-card/95 py-1 pr-1 pl-3.5 text-[13px] shadow-[0_8px_24px_rgb(0_0_0/0.45)] backdrop-blur-sm">
            <span>
              Albums by <span className="font-medium">{lit.name}</span>
              <span className="ml-1.5 text-data tabular-nums">{lit.count}</span>
            </span>
            <IconButton
              icon={X}
              label="Show all artists"
              size="icon-sm"
              className="size-6"
              onClick={() => setArtist(null)}
            />
          </div>
        )}

        <Legend charted={charted} total={chart.stars.length} hint={!moved} tilted={tilted} />

        <div className="absolute top-3 right-3 flex items-center gap-2">
          {isPretend && (
            <span className="rounded-md bg-warning/15 px-2 py-1 text-xs text-warning">
              Made-up history, only on screen
            </span>
          )}
          <Button
            variant="outline"
            size="sm"
            aria-pressed={isPretend}
            className="aria-pressed:border-warning/60 aria-pressed:text-warning"
            onClick={() => setPretend(!isPretend)}
          >
            <FlaskConical />
            Pretend history
          </Button>
        </div>

        <div className="absolute right-3 bottom-3 flex flex-col rounded-lg border bg-background/80 p-0.5 backdrop-blur-sm">
          <IconButton icon={Plus} label="Zoom in" size="icon-sm" onClick={() => zoom(1.6)} />
          <IconButton icon={Minus} label="Zoom out" size="icon-sm" onClick={() => zoom(1 / 1.6)} />
          <IconButton
            icon={Orbit}
            label={tilted ? 'Flat chart' : 'Galaxy'}
            size="icon-sm"
            aria-pressed={tilted}
            className="aria-pressed:text-data"
            onClick={() => tilt(!tilted)}
          />
          <IconButton
            icon={LocateFixed}
            label="Whole sky"
            size="icon-sm"
            onClick={() => canvas.home()}
          />
        </div>

        <span className="sr-only" aria-live="polite">
          {hoveredAlbum ? `${hoveredAlbum.title} by ${hoveredAlbum.artist}` : ''}
        </span>
      </div>
    </Night>
  )
})

/** The last request for a sonar that was answered, kept when the star field goes and comes. */
let answered = 0

/** How many albums an artist has in the chart. Compilations aren't by one. */
function albumsBy(chart: ReturnType<typeof layout>, key: string) {
  if (key === 'variousartists') return 0
  return chart.albums.filter((placed) => placed.album.artistKey === key).length
}

/** What's under the mouse. */
function HoverCard({
  album,
  track,
  song,
  sky,
  style,
}: {
  album: Album
  track: number
  song: number
  sky: Sky
  style: CSSProperties
}) {
  const title = album.songs.find((s) => s.id === song)?.title ?? ''
  const heardAt = sky.heard.get(track)
  const details = [album.artist, album.year].filter((part) => part !== null).join(', ')
  return (
    <div
      style={style}
      className="pointer-events-none absolute z-10 flex w-max max-w-72 gap-3 rounded-lg border bg-popover/95 p-2.5 pr-3.5 shadow-[0_8px_24px_rgb(0_0_0/0.45)] backdrop-blur-sm"
    >
      <Cover
        src={smallCover(album.id)}
        album={album}
        sky={sky}
        lit={albumBrightness(album, sky.heard, sky.now)}
        className="size-14 shrink-0 rounded-md"
      />
      <div className="min-w-0">
        <p className="truncate font-medium">{title}</p>
        <p className="truncate text-[13px] text-muted-foreground">{album.title}</p>
        <p className="truncate text-[13px] text-muted-foreground">{details}</p>
        <p
          className={cn(
            'mt-1 text-xs tabular-nums',
            heardAt === undefined ? 'text-muted-foreground' : 'text-data',
          )}
        >
          {heardAt === undefined ? 'Uncharted' : `Heard ${ago(heardAt, sky.now).toLowerCase()}`}
        </p>
      </div>
    </div>
  )
}

/** The album that was clicked. */
function ChosenCard({
  album,
  sky,
  onOpen,
  onClose,
}: {
  album: Album
  sky: Sky
  onOpen: () => void
  onClose: () => void
}) {
  const run = useRun()
  const charted = chartedOf(album, sky.heard)
  const last = Math.max(0, ...album.songs.map((song) => sky.heard.get(song.track) ?? 0))
  const where = [album.year, REGIONS[album.region]].filter((part) => part !== null).join(' · ')
  return (
    <section
      aria-label={album.title}
      className="absolute top-3 left-3 z-10 w-76 rounded-xl border bg-card/95 p-3.5 shadow-[0_12px_32px_rgb(0_0_0/0.5)] backdrop-blur-sm max-wide:right-3 max-wide:w-auto"
    >
      <div className="flex gap-3.5">
        <Cover
          src={smallCover(album.id)}
          album={album}
          sky={sky}
          lit={albumBrightness(album, sky.heard, sky.now)}
          className="size-20 shrink-0"
        />
        <div className="min-w-0 flex-1 pr-6">
          <h2 className="line-clamp-2 text-base leading-snug" title={album.title}>
            {album.title}
          </h2>
          <p className="truncate">{album.artist}</p>
          <p className="text-[13px] text-muted-foreground">{where}</p>
        </div>
      </div>
      <StarRow album={album} sky={sky} />
      <p className="text-xs text-data tabular-nums">
        {charted === 0
          ? `Uncharted, ${album.songs.length} tracks`
          : `${charted} of ${album.songs.length} charted · last heard ${ago(last, sky.now).toLowerCase()}`}
      </p>
      <div className="mt-3 flex gap-2">
        <Button onClick={() => run(() => api.play(album.songs.map((song) => song.id)))}>
          <Play className="fill-current" />
          Play
        </Button>
        <Button variant="outline" onClick={onOpen}>
          See tracks
        </Button>
      </div>
      <IconButton
        icon={X}
        label="Close"
        size="icon-sm"
        className="absolute top-2 right-2"
        onClick={onClose}
      />
    </section>
  )
}

/** How much is charted, and what the stars mean. */
function Legend({
  charted,
  total,
  hint,
  tilted,
}: {
  charted: number
  total: number
  hint: boolean
  tilted: boolean
}) {
  return (
    <div className="pointer-events-none absolute bottom-1.5 left-1.5 space-y-1.5 rounded-lg bg-background/75 px-2.5 py-2 text-xs text-muted-foreground backdrop-blur-sm">
      <p className="text-[13px] text-foreground tabular-nums">
        <span className="text-data">{number(charted)}</span> of {number(total)} stars charted
      </p>
      <div className="flex flex-wrap items-center gap-x-3.5 gap-y-1">
        <span className="flex items-center gap-1.5">
          <svg viewBox="0 0 10 10" className="size-2.5" aria-hidden>
            <circle cx="5" cy="5" r="1.6" fill="var(--uncharted)" />
          </svg>
          Uncharted
        </span>
        <span className="flex items-center gap-1.5">
          <svg viewBox="0 0 16 16" className="size-3" aria-hidden>
            <path d={SPARK} fill="var(--star)" />
          </svg>
          Heard lately
        </span>
        <span className="flex items-center gap-1.5">
          <svg viewBox="0 0 10 10" className="size-2.5" aria-hidden>
            <circle cx="5" cy="5" r="2.4" fill="var(--star-faded)" />
          </svg>
          Fading
        </span>
        {tilted ? (
          <span className="max-wide:hidden">
            Heard lately shines in the middle, the forgotten drift out. Right-drag to turn,
            double-click a star for all by its artist
          </span>
        ) : (
          hint && (
            <span className="max-wide:hidden">
              Scroll to zoom, drag to move, right-drag to lean it back
            </span>
          )
        )}
      </div>
    </div>
  )
}
