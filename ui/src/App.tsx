import { UpdateBar } from '@nerdstep/medina/shell/update-bar'
import { Button } from '@nerdstep/medina/ui/button'
import {
  LayoutGrid,
  Library as LibraryIcon,
  ListMusic,
  Search,
  Shuffle,
  Sparkles,
  WandSparkles,
  X,
} from 'lucide-react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'

import { api, type Scan } from './api'
import { AlbumPage } from './components/AlbumPage'
import { Albums } from './components/Albums'
import { Folders, Reading, Welcome } from './components/Folders'
import { IconButton } from './components/IconButton'
import { Player } from './components/Player'
import { FailedFiles, Problem } from './components/Problem'
import { Results } from './components/Results'
import { Settings } from './components/Settings'
import { StarField } from './components/StarField'
import { TidyPage } from './components/Tidy'
import { count } from './lib/format'
import {
  RunContext,
  useLibrary,
  useSearch,
  useSignal,
  useSongs,
  useTidy,
  useCoverSides,
  useUpdates,
} from './lib/state'
import { cn } from './lib/utils'
import { inSky } from './lib/verdicts'

export function App() {
  const [failed, setFailed] = useState<string | null>(null)
  const { library, places, scan, sky, reload } = useLibrary(setFailed)
  const songs = useSongs()
  const signal = useSignal(library, setFailed)
  const [tidy, refreshTidy] = useTidy(library, setFailed)
  const sides = useCoverSides(library)
  const [updates, refreshUpdates] = useUpdates(setFailed)
  const [tidying, setTidying] = useState(false)
  const [query, setQuery] = useState('')
  const matches = useSearch(query, library)
  const [opened, setOpened] = useState<number | null>(null)
  /** The last scan whose problems someone has seen. */
  const [seen, setSeen] = useState<Scan | null>(null)
  /** What a small window shows. */
  const [small, setSmall] = useState<'player' | 'library'>('library')
  const [view, setView, entered] = useView()
  /** The album each view had open when someone switched away from it, to show again on return. */
  const kept = useRef<Record<View, number | null>>({ albums: null, stars: null })
  /** Counts the times someone asked for a scan, which the star field answers with a sonar. */
  const [sonar, setSonar] = useState(0)
  const search = useRef<HTMLInputElement>(null)
  /** Retired songs leave the star field. */
  const inTheSky = useMemo(
    () => library?.albums.flatMap((album) => inSky(album) ?? []) ?? [],
    [library],
  )

  const run = useCallback((act: () => Promise<unknown>) => {
    setFailed(null)
    act().catch((e: unknown) => setFailed(String(e)))
  }, [])
  const open = useCallback((album: number) => {
    setOpened(album)
    setSmall('library')
  }, [])
  /** Switches to a view, as it was left. The one that's showing goes back from its album. */
  const switchTo = (next: View) => {
    if (next === view) {
      setOpened(null)
      return
    }
    kept.current[view] = opened
    setOpened(kept.current[next])
    kept.current[next] = null
    setView(next)
  }
  const find = (text: string) => {
    setOpened(null)
    setQuery(text)
  }

  useKeys({
    onBack: () => {
      if (opened !== null) setOpened(null)
      else if (tidying && query === '') setTidying(false)
      else setQuery('')
    },
    onSearch: () => {
      setSmall('library')
      // Once it's there.
      requestAnimationFrame(() => search.current?.select())
    },
  })

  if (!library) {
    return failed && <p className="p-8 text-warning select-text">{failed}</p>
  }
  const album = opened === null ? undefined : places.get(opened)?.album
  const playing = songs.current?.song
  const isEmpty = library.albums.length === 0
  const isSeen = seen !== null && isSame(seen, scan)
  const problem = failed ?? (isSeen ? null : scan.problem)

  return (
    <RunContext value={run}>
      <div className="flex h-full flex-col">
        {updates?.ready && (
          <UpdateBar
            name="Tycho"
            version={updates.ready}
            // If it works, Tycho closes and comes back as the new version.
            onInstall={() => api.installUpdate().catch((e: unknown) => setFailed(String(e)))}
            onWhatsNew={() => run(api.openRelease)}
          />
        )}
        <div className="flex min-h-0 flex-1">
          <section
            aria-label="Library"
            className={cn('flex min-w-0 flex-1 flex-col', small === 'player' && 'max-wide:hidden')}
          >
            {!isEmpty && (
              <div className="flex items-center gap-2 px-3 pt-4 pb-3 wide:gap-3 wide:px-5">
                <Mark />
                <label className="flex h-10 min-w-0 flex-1 items-center gap-2.5 rounded-lg border bg-card px-3 text-muted-foreground focus-within:border-input focus-within:ring-3 focus-within:ring-ring/50">
                  <Search className="size-4.5 shrink-0" />
                  <input
                    ref={search}
                    value={query}
                    onChange={(e) => find(e.target.value)}
                    placeholder="Search"
                    aria-label="Search albums, artists and tracks"
                    autoComplete="off"
                    spellCheck={false}
                    className="peer min-w-0 flex-1 bg-transparent text-foreground caret-primary outline-none select-text placeholder:text-muted-foreground"
                  />
                  {query === '' ? (
                    <kbd className="rounded border border-input px-1.5 font-sans text-xs peer-focus:hidden max-wide:hidden">
                      /
                    </kbd>
                  ) : (
                    <IconButton icon={X} label="Clear" size="icon-sm" onClick={() => find('')} />
                  )}
                </label>
                <Views
                  value={view}
                  onChange={switchTo}
                  // Something else is shown in place of the library, with its own way back.
                  disabled={tidying || matches !== null}
                />
                <Button className="h-10 px-3.5" onClick={() => run(api.shuffle)}>
                  <Shuffle className="size-4.5" />
                  Shuffle
                </Button>
                {(tidy.gaps.length > 0 || tidy.decisions.length > 0) && (
                  <Button
                    variant="outline"
                    aria-label={`Tidy up, ${count(tidy.gaps.length, 'gap')}`}
                    aria-pressed={tidying}
                    title={tidying ? 'Back to the library' : 'Tidy up'}
                    className="h-10 gap-2 px-3 aria-pressed:border-data/50 aria-pressed:bg-muted"
                    onClick={() => {
                      setOpened(null)
                      setTidying(!tidying)
                      setSmall('library')
                    }}
                  >
                    <WandSparkles className="size-4.5" />
                    {tidy.gaps.length > 0 && (
                      <span className="text-data tabular-nums">{tidy.gaps.length}</span>
                    )}
                  </Button>
                )}
                <Folders
                  folders={library.folders}
                  isScanning={scan.running !== null}
                  onChange={() => void reload()}
                  onScan={() => setSonar((n) => n + 1)}
                />
                <Settings updates={updates} onUpdates={refreshUpdates} onError={setFailed} />
                <Button
                  variant="outline"
                  aria-label="Show what’s playing"
                  className="size-10 wide:hidden"
                  onClick={() => setSmall('player')}
                >
                  <ListMusic className="size-4.5" />
                </Button>
              </div>
            )}
            {problem && (
              <Problem
                text={problem}
                className={cn('px-3 pb-3 wide:px-5', isEmpty && 'pt-3')}
                onSeen={() => (failed === null ? setSeen(scan) : setFailed(null))}
              />
            )}
            {scan.failed.length > 0 && !isSeen && (
              <FailedFiles
                files={scan.failed}
                className={cn('px-3 pb-3 wide:px-5', isEmpty && 'pt-3')}
                onSeen={() => setSeen(scan)}
              />
            )}
            {isEmpty ? (
              <Welcome
                scan={scan}
                onAdded={() => void reload()}
                onScan={() => setSonar((n) => n + 1)}
              />
            ) : (
              <>
                {scan.running && scan.running[0] < scan.running[1] && (
                  <div className="px-3 pb-3 wide:px-5">
                    <Reading running={scan.running} />
                  </div>
                )}
                <Albums
                  albums={library.albums}
                  signal={signal}
                  signalInPlayer={!songs.current}
                  sky={sky}
                  playing={songs.current}
                  hidden={view !== 'albums' || tidying || album !== undefined || matches !== null}
                  sides={sides}
                  onOpen={open}
                />
                <StarField
                  albums={inTheSky}
                  sky={sky}
                  signal={signal}
                  current={songs.current}
                  sonar={sonar}
                  entered={entered}
                  isScanning={scan.running !== null}
                  hidden={view !== 'stars' || tidying || album !== undefined || matches !== null}
                  onOpen={open}
                />
                {tidying && album === undefined && matches === null && (
                  <TidyPage
                    tidy={tidy}
                    places={places}
                    sky={sky}
                    onBack={() => setTidying(false)}
                    onOpen={open}
                    onChange={() => void refreshTidy()}
                  />
                )}
                {matches && (
                  <Results
                    query={query}
                    matches={matches}
                    places={places}
                    sky={sky}
                    playing={playing}
                    hidden={album !== undefined}
                    onOpen={open}
                    onClear={() => {
                      find('')
                      search.current?.focus()
                    }}
                  />
                )}
                {album && (
                  <AlbumPage
                    key={album.id}
                    album={album}
                    sky={sky}
                    playing={playing}
                    back={
                      matches
                        ? 'Search results'
                        : tidying
                          ? 'Tidy up'
                          : view === 'stars'
                            ? 'Star field'
                            : 'Albums'
                    }
                    lookups={tidy.lookups}
                    onBack={() => setOpened(null)}
                    onArtist={find}
                    onAllowLookups={async () => {
                      await api.allowLookups(true)
                      await refreshTidy()
                    }}
                  />
                )}
              </>
            )}
          </section>
          {(!isEmpty || songs.current) && (
            <aside
              aria-label="Player"
              className={cn(
                'flex w-full shrink-0 flex-col pt-4 wide:w-82 wide:border-l wide:bg-card/60',
                small === 'library' && 'max-wide:hidden',
              )}
            >
              <div className="px-4 pb-3 wide:hidden">
                <Button
                  variant="outline"
                  size="lg"
                  className="w-full"
                  onClick={() => setSmall('library')}
                >
                  <LibraryIcon />
                  Find music
                </Button>
              </div>
              <Player songs={songs} places={places} sky={sky} signal={signal} onOpen={open} />
            </aside>
          )}
        </div>
      </div>
    </RunContext>
  )
}

type View = 'albums' | 'stars'

/** Which view the library is in. It's the same the next time the window opens. */
function useView() {
  const [view, setView] = useState<View>(() =>
    localStorage.getItem('view') === 'stars' ? 'stars' : 'albums',
  )
  /** How often someone switched to the star field, which sweeps it again. */
  const [entered, setEntered] = useState(0)
  const change = useCallback(
    (next: View) => {
      localStorage.setItem('view', next)
      if (next === 'stars' && view !== 'stars') setEntered((n) => n + 1)
      setView(next)
    },
    [view],
  )
  return [view, change, entered] as const
}

const VIEWS = [
  ['albums', 'Albums', LayoutGrid],
  ['stars', 'Star field', Sparkles],
] as const

function Views({
  value,
  onChange,
  disabled,
}: {
  value: View
  onChange: (view: View) => void
  /** While something else is shown in place of the library: Tidy up or a search. */
  disabled: boolean
}) {
  return (
    <fieldset
      aria-label="View"
      disabled={disabled}
      className="flex h-10 shrink-0 gap-0.5 rounded-lg border bg-card p-0.5 disabled:opacity-45"
    >
      {VIEWS.map(([view, label, Icon]) => (
        <button
          key={view}
          type="button"
          aria-pressed={view === value}
          aria-label={label}
          title={label}
          onClick={() => onChange(view)}
          className="flex items-center gap-2 rounded-md px-2.5 font-medium text-muted-foreground outline-none not-disabled:hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50 disabled:cursor-default aria-pressed:bg-muted aria-pressed:text-foreground"
        >
          <Icon className="size-4.5" />
          <span className="max-[60rem]:hidden">{label}</span>
        </button>
      ))}
    </fieldset>
  )
}

/** Whether two scans had the same problems. */
const isSame = (a: Scan, b: Scan) =>
  a.problem === b.problem &&
  a.failed.map((file) => file.path).join('|') === b.failed.map((file) => file.path).join('|')

/** Space, "/" and the ways to go back, wherever the focus is. */
function useKeys({ onBack, onSearch }: { onBack: () => void; onSearch: () => void }) {
  const acts = useRef({ onBack, onSearch })
  useEffect(() => {
    acts.current = { onBack, onSearch }
  })
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const { target } = e
      if (!(target instanceof Element)) return
      const isText = target.matches('input:not([type=range])')
      const isMenu = target.closest('[role=menu]') !== null
      if ((e.key === '/' && !isText) || (e.key === 'f' && e.ctrlKey)) {
        e.preventDefault()
        acts.current.onSearch()
      } else if (e.key === 'Escape' && !isMenu) {
        acts.current.onBack()
      } else if (e.key === ' ' && !isText && !isMenu && !target.matches('button:focus-visible')) {
        // Also after clicking a button, which would be pressed again otherwise.
        e.preventDefault()
        void api.playPause()
      }
    }
    // The button on the side of a mouse.
    const onMouse = (e: MouseEvent) => {
      if (e.button !== 3) return
      e.preventDefault()
      acts.current.onBack()
    }
    window.addEventListener('keydown', onKey)
    window.addEventListener('mouseup', onMouse)
    return () => {
      window.removeEventListener('keydown', onKey)
      window.removeEventListener('mouseup', onMouse)
    }
  }, [])
}

/** The station from the app's icon, with its ring. The station keeps the icon's own orange. */
const Mark = () => (
  <svg viewBox="0 0 64 64" className="hidden size-8.5 shrink-0 wide:block" aria-hidden>
    <g transform="rotate(-28 32 32)" fill="none" strokeWidth="5">
      <path d="M4 32a28 9 0 0 1 56 0" className="stroke-data" />
      <circle cx="32" cy="32" r="18" fill="#f0833f" />
      <path d="M4 32a28 9 0 0 0 56 0" className="stroke-background" strokeWidth="10" />
      <path d="M4 32a28 9 0 0 0 56 0" className="stroke-data" />
    </g>
  </svg>
)
