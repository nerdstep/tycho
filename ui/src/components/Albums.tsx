import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react'

import type { Album, Signal } from '@/api'
import { count, number } from '@/lib/format'
import { chartedOf, isFading } from '@/lib/stars'
import type { Sky } from '@/lib/state'
import { cn } from '@/lib/utils'
import { isResting } from '@/lib/verdicts'

import { SignalCard } from './SignalCard'
import { GRID, Tile } from './Tile'

type Show = 'all' | 'uncharted' | 'fading' | 'resting' | 'retired' | 'small' | 'coverless'
type Sort = 'artist' | 'year'

const SHOW: [Show, string][] = [
  ['all', 'All'],
  ['uncharted', 'Uncharted'],
  ['fading', 'Fading'],
  ['resting', 'Resting'],
  ['retired', 'Retired'],
  ['small', 'Small covers'],
  ['coverless', 'No cover'],
]
/** Only there while some album has such a track, or such a cover. */
const SOMETIMES: Show[] = ['resting', 'retired', 'small', 'coverless']
/** A cover smaller than this, by its shorter side, is a small one: less than the player shows. */
const SMALL_COVER = 500
const SORT: [Sort, string][] = [
  ['artist', 'By artist'],
  ['year', 'By year'],
]
/** With fewer albums, there's no need to jump around. */
const FEW = 40

/** A letter or a decade. */
function groupOf(album: Album, sort: Sort) {
  if (sort === 'year') {
    if (album.year === null) return '?'
    return `${String(Math.floor(album.year / 10) * 10).slice(2)}s`
  }
  const first = album.artistKey.slice(0, 1).toUpperCase()
  return /^\p{L}$/u.test(first) ? first : '#'
}

/** The whole library. */
export const Albums = memo(function Albums({
  albums,
  signal,
  signalInPlayer,
  sky,
  playing,
  hidden,
  sides,
  onOpen,
}: {
  /** By artist and year. */
  albums: Album[]
  /** How large each album's cover is, once that's known: null for none. */
  sides: Map<number, number | null> | null
  signal: Signal | null
  /** The player offers the signal while nothing plays, so a wide window needn't here. */
  signalInPlayer: boolean
  sky: Sky
  /** The song that's playing, and its album. */
  playing: { song: number; album: number | null } | null
  /** It stays where it was scrolled to. */
  hidden: boolean
  onOpen: (album: number) => void
}) {
  const [show, setShow] = useState<Show>('all')
  const [sort, setSort] = useState<Sort>('artist')
  const scroller = useRef<HTMLDivElement>(null)

  const tracks = useMemo(
    () => new Set(albums.flatMap((album) => album.songs.map((song) => song.track))).size,
    [albums],
  )
  const fits = useMemo(() => {
    // A retired album isn't one to rediscover.
    const isKept = (album: Album) => album.songs.some((song) => !song.retired)
    return {
      all: () => true,
      uncharted: (album: Album) => isKept(album) && chartedOf(album, sky.heard) === 0,
      fading: (album: Album) => isKept(album) && isFading(album, sky.heard, sky.now),
      resting: (album: Album) => album.songs.some((song) => isResting(song, sky.now)),
      retired: (album: Album) => album.songs.some((song) => song.retired),
      small: (album: Album) => {
        const side = sides?.get(album.id)
        return typeof side === 'number' && side < SMALL_COVER
      },
      // Known to have none, rather than not measured yet.
      coverless: (album: Album) => sides?.get(album.id) === null,
    }
  }, [sky, sides])
  const options = useMemo(
    () => SHOW.filter(([option]) => !SOMETIMES.includes(option) || albums.some(fits[option])),
    [albums, fits],
  )
  // Once the last one is brought back, there's nothing left to show there.
  const showing = options.some(([option]) => option === show) ? show : 'all'
  if (showing !== show) setShow(showing)
  const shown = useMemo(() => {
    const found = albums.filter(fits[showing])
    const year = (album: Album) => album.year ?? Infinity
    // Sorting keeps the order of those that are equal, so it's still by artist within a year.
    const sorted = sort === 'artist' ? found : found.toSorted((a, b) => compare(year(a), year(b)))
    return sorted.map((album, i) => {
      const group = groupOf(album, sort)
      const isFirst = i === 0 || groupOf(sorted[i - 1], sort) !== group
      return { album, group: isFirst ? group : undefined }
    })
  }, [albums, fits, showing, sort])
  const groups = shown.flatMap(({ group }) => group ?? [])
  const offered = signal && albums.find((album) => album.id === signal.album)

  const change = (act: () => void) => {
    act()
    scroller.current?.scrollTo(0, 0)
  }

  return (
    <div className={cn('flex min-h-0 flex-1', hidden && 'hidden')}>
      <div
        ref={scroller}
        className="min-w-0 flex-1 overflow-y-auto pt-1 pr-2 pb-6 pl-3 [scrollbar-gutter:stable] wide:pl-5"
      >
        {offered && (
          <SignalCard
            album={offered}
            reason={signal.reason}
            sky={sky}
            onOpen={onOpen}
            className={signalInPlayer ? 'wide:hidden' : undefined}
          />
        )}
        <div className="mb-3.5 flex flex-wrap items-center gap-x-4 gap-y-1.5">
          <h1 className="mr-auto text-xl">
            {count(shown.length, 'album')}
            <span className="ml-2.5 font-sans text-sm font-normal text-muted-foreground">
              {sky.heard.size === 0
                ? `${number(tracks)} tracks, all uncharted`
                : `${number(sky.heard.size)} of ${number(tracks)} tracks charted`}
            </span>
          </h1>
          <Choice
            label="Show"
            options={options}
            value={showing}
            onChange={(v) => change(() => setShow(v))}
          />
          <Choice
            label="Sort"
            options={SORT}
            value={sort}
            onChange={(v) => change(() => setSort(v))}
          />
        </div>
        {shown.length === 0 && (
          <p className="py-16 text-center text-muted-foreground">
            {showing === 'fading'
              ? 'Nothing is fading. An album shows up here when you haven’t heard it for a month.'
              : 'You’ve charted something on every album.'}
          </p>
        )}
        <div className={GRID}>
          {shown.map(({ album, group }) => (
            <Tile
              key={album.id}
              album={album}
              sky={sky}
              group={group}
              playing={album.id === playing?.album ? playing.song : undefined}
              onOpen={onOpen}
            />
          ))}
        </div>
      </div>
      {shown.length > FEW && <Index groups={groups} scroller={scroller} />}
    </div>
  )
})

/** Also for infinite numbers, whose difference isn't a number. */
const compare = (a: number, b: number) => (a === b ? 0 : a < b ? -1 : 1)

function Choice<T extends string>({
  label,
  options,
  value,
  onChange,
}: {
  label: string
  options: [T, string][]
  value: T
  onChange: (value: T) => void
}) {
  return (
    <fieldset aria-label={label} className="flex gap-0.5">
      {options.map(([option, text]) => (
        <button
          key={option}
          type="button"
          aria-pressed={option === value}
          onClick={() => onChange(option)}
          className="h-7.5 rounded-lg px-2.5 font-medium text-muted-foreground outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50 aria-pressed:bg-muted aria-pressed:text-foreground"
        >
          {text}
        </button>
      ))}
    </fieldset>
  )
}

/** Letters or decades to jump to, next to the list. */
function Index({
  groups,
  scroller,
}: {
  groups: string[]
  scroller: React.RefObject<HTMLDivElement | null>
}) {
  const [current, setCurrent] = useState(groups[0])

  const starts = useCallback(
    () => [...(scroller.current?.querySelectorAll<HTMLElement>('[data-group]') ?? [])],
    [scroller],
  )

  useEffect(() => {
    const list = scroller.current
    if (!list) return undefined
    let frame = 0
    const look = () => {
      // Still while it's hidden.
      if (list.offsetParent === null) return
      const top = list.getBoundingClientRect().top + 80
      const passed = starts().filter((start) => start.getBoundingClientRect().top < top)
      setCurrent(passed.at(-1)?.dataset.group ?? groups[0])
    }
    const onScroll = () => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(look)
    }
    look()
    list.addEventListener('scroll', onScroll, { passive: true })
    return () => {
      cancelAnimationFrame(frame)
      list.removeEventListener('scroll', onScroll)
    }
  }, [groups, scroller, starts])

  const jump = (group: string) => {
    const list = scroller.current
    const start = starts().find((element) => element.dataset.group === group)
    if (!list || !start) return
    list.scrollBy(0, start.getBoundingClientRect().top - list.getBoundingClientRect().top - 8)
  }

  return (
    <nav aria-label="Jump to" className="flex w-7.5 flex-col justify-center overflow-hidden pb-3">
      {groups.map((group) => (
        <button
          key={group}
          type="button"
          aria-current={group === current}
          onClick={() => jump(group)}
          className="min-h-0 shrink basis-5.5 rounded text-center text-[11px] leading-none text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/50 aria-[current=true]:font-bold aria-[current=true]:text-data"
        >
          {group}
        </button>
      ))}
    </nav>
  )
}
