import { Button } from '@nerdstep/medina/ui/button'
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuLabel,
  DropdownMenuTrigger,
} from '@nerdstep/medina/ui/dropdown-menu'
import {
  ArrowLeft,
  ArrowRight,
  Check,
  Ellipsis,
  ExternalLink,
  EyeOff,
  FileCheck,
  Globe,
  HardDriveDownload,
  ImageUp,
  LoaderCircle,
  Pencil,
  Undo2,
} from 'lucide-react'
import { useCallback, useEffect, useRef, useState } from 'react'

import {
  api,
  type Answer,
  type Change,
  type Decision,
  type Field,
  type Gap,
  type Known,
  type Site,
  type Planned,
  type Tidy,
  type Written,
} from '@/api'
import { coversChanged, smallCover } from '@/lib/covers'
import { bytes, count, number } from '@/lib/format'
import { ago } from '@/lib/stars'
import { useRun, type Places, type Sky } from '@/lib/state'
import { cn } from '@/lib/utils'

import { Cover } from './Cover'
import { CoverFinder } from './CoverFinder'
import { IconButton } from './IconButton'
import { TextButton } from './TextButton'

/** What each kind of gap is called, for people. */
const KINDS: Record<Gap['kind'], string> = {
  noYear: 'No year',
  spellings: 'Spellings disagree',
  artist: 'Credited to someone else',
  years: 'Years disagree',
  noTitles: 'No titles',
  numberedTitles: 'Numbers in titles',
  cutTitles: 'Titles cut short',
  albumInArtist: 'Album name in the artist tag',
  cutAlbum: 'Album name cut short',
  albumFile: 'Album in one file',
  guests: 'Guests written another way',
  noCover: 'No cover',
  genres: 'Genres disagree',
  noNumbers: 'No track numbers',
}

/** What a decision did, for the list of fixes: "Year of Cross: 1993", or "Titles of Cross". */
const labelOf = ({ about, value }: Decision) =>
  value && !about.endsWith(value) ? `${about}: ${value}` : about

/** What a decision did, as a sentence: "Year of Cross is now 1993." */
const said = ({ about, value, leftOut }: Decision) =>
  leftOut > 0
    ? `${about} left out.`
    : value && !about.endsWith(value)
      ? `${about} is now ${value}.`
      : `${about} fixed.`

/** How many of the genres a site files an album under are shown. */
const GENRES_SHOWN = 4

/** Whether what a site found is an artist, not an album. */
const isArtist = (known: Known) => known.id.startsWith('artist/')

/** What each site is called. */
const SITES: Record<Site, string> = { musicBrainz: 'MusicBrainz', discogs: 'Discogs' }

/** How many fixes that are in the files already are listed, the latest. */
const DONE_SHOWN = 3

/** Whether a decision's fixes are all in the files, so nothing is left to do. */
const isDone = (decision: Decision) => decision.applied === decision.fixes

/** How wide the page's content is, which grows with the room it has. */
const COLUMN = 'max-w-2xl @3xl:max-w-3xl @4xl:max-w-4xl'

/** How many changes are shown before "and so many more". */
const SHOWN = 6

/** The gaps in the tags, one question at a time, and what was fixed. */
export function TidyPage({
  tidy,
  places,
  sky,
  onBack,
  onOpen,
  onChange,
}: {
  tidy: Tidy
  places: Places
  sky: Sky
  onBack: () => void
  onOpen: (album: number) => void
  /** After a skip, which the library doesn't notice. */
  onChange: () => void
}) {
  const run = useRun()
  const { gaps } = tidy
  const [gap] = gaps
  const next = gaps.slice(1, 4)
  /** What came of the last writing into files that didn't all work, until it's put away. */
  const [written, setWritten] = useState<Outcome | null>(null)
  /** That writing into files worked, for a moment. */
  const [toast, setToast] = useState<string | null>(null)
  /** The album of the last answer taken, and the latest decision before it, to say what it did. */
  const [answered, setAnswered] = useState<{ album: number | null; after: number | null } | null>(
    null,
  )
  /** While an answer is being saved, so it can't be given twice. */
  const [saving, setSaving] = useState(false)
  /** The same, at once: a second click can come before the button shows it's disabled. */
  const isSavingNow = useRef(false)
  const [latest] = tidy.decisions
  const justFixed = answered && latest && latest.at !== answered.after ? latest : null
  /** The gap being looked up online, and the one waiting for a yes to that. */
  const [looking, setLooking] = useState<string | null>(null)
  const [asking, setAsking] = useState<{ key: string | null } | null>(null)
  /** Whether Discogs's token is being given, and for which gap, to look it up right after. */
  const [addingDiscogs, setAddingDiscogs] = useState<{ key: string | null } | null>(null)
  /** Why the last lookup didn't work, for the gap it was for. */
  const [failed, setFailed] = useState<{ key: string; why: string } | null>(null)
  const tried = useRef(new Set<string>())
  const lookUp = useCallback(
    (key: string, again = false) => {
      // By itself only once a visit, as someone can always try again.
      if (tried.current.has(key) && !again) return
      tried.current.add(key)
      setLooking(key)
      setFailed(null)
      api
        .lookUp(key)
        .then(onChange, (e: unknown) => setFailed({ key, why: String(e) }))
        // Only its own: another gap's lookup can have started since.
        .finally(() => setLooking((current) => (current === key ? null : current)))
    },
    [onChange],
  )

  return (
    <div className="@container min-h-0 flex-1 overflow-y-auto px-3 pt-1 pb-8 wide:px-5">
      <button
        type="button"
        onClick={onBack}
        className="flex h-7.5 items-center gap-1.5 rounded-lg pr-2 text-muted-foreground outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50"
      >
        <ArrowLeft className="size-4.5" />
        Library
      </button>
      <div className={cn(COLUMN, 'mt-2 mb-5')}>
        <div className="flex items-center justify-between gap-2">
          <h1 className="text-2xl">Tidy up</h1>
          <Lookups
            tidy={tidy}
            onAllow={() => setAsking({ key: null })}
            onStop={() => run(() => api.allowLookups(false).then(onChange))}
            onAddDiscogs={() => setAddingDiscogs({ key: null })}
            onForgetDiscogs={() => run(() => api.setDiscogs(null).then(onChange))}
          />
        </div>
        <p className="mt-1 text-muted-foreground">
          {gaps.length === 0
            ? 'Nothing left to tidy.'
            : `${count(gaps.length, 'gap')} in your tags, the ones you’d notice first at the top.`}{' '}
          Fixes show in Tycho right away, and reach your files only when you apply them.
        </p>
      </div>

      {gap && justFixed && (
        <p
          className={cn(
            COLUMN,
            'mb-2 flex items-center gap-1.5 text-[13px] text-muted-foreground animate-in fade-in',
          )}
        >
          <Check className="size-4 shrink-0 text-data" />
          <span className="truncate">
            {said(justFixed)}
            {gap.album !== null &&
              gap.album === answered?.album &&
              ' One more question about this album.'}
          </span>
        </p>
      )}
      {gap ? (
        <Question
          // A fresh one for each gap, so nothing typed carries over, and once it was looked up.
          key={`${gap.key} ${gap.suggestion ?? ''}`}
          gap={gap}
          places={places}
          sky={sky}
          lookups={tidy.lookups}
          discogs={tidy.discogs}
          isLooking={looking === gap.key}
          lookupFailed={failed?.key === gap.key ? failed.why : null}
          onLookUp={() => (tidy.lookups ? lookUp(gap.key, true) : setAsking({ key: gap.key }))}
          onLookUpByItself={() => lookUp(gap.key)}
          onSearch={(on) => run(() => api.searchFor(gap.key, on))}
          onAddDiscogs={() => setAddingDiscogs({ key: gap.key })}
          onShowFound={(site) => run(() => api.showFound(gap.key, site))}
          onShowSong={(song) => run(() => api.showSong(song))}
          onAllowLookups={async () => {
            await api.allowLookups(true)
            onChange()
          }}
          onOpen={onOpen}
          isSaving={saving}
          onAccept={(value) => {
            if (isSavingNow.current) return
            isSavingNow.current = true
            setSaving(true)
            const after = latest?.at ?? null
            run(async () => {
              try {
                await api.acceptGap(gap.key, value)
                setAnswered({ album: gap.album, after })
              } finally {
                isSavingNow.current = false
                setSaving(false)
              }
            })
          }}
          onSkip={() =>
            run(async () => {
              setAnswered(null)
              await api.skipGap(gap.key)
              onChange()
            })
          }
        />
      ) : (
        <p className={cn(COLUMN, 'rounded-xl border bg-card p-6 text-muted-foreground')}>
          Every gap Tycho can find is fixed or skipped. It looks again whenever your music changes.
        </p>
      )}

      {next.length > 0 && (
        <section aria-labelledby="next" className={cn(COLUMN, 'mt-6')}>
          <h2 id="next" className="mb-2 font-sans text-[13px] text-muted-foreground">
            After this
          </h2>
          <ul className="space-y-1">
            {next.map((later) => (
              <li key={later.key} className="flex gap-2 text-muted-foreground">
                <ArrowRight className="mt-0.5 size-4 shrink-0" />
                <span className="truncate">
                  {KINDS[later.kind]}
                  {later.album !== null && `: ${places.get(later.album)?.album.title ?? ''}`}
                  {later.kind === 'spellings' && later.suggestion && `: ${later.suggestion}`}
                </span>
              </li>
            ))}
          </ul>
        </section>
      )}

      {addingDiscogs && (
        <AddDiscogs
          onAdded={() => {
            const { key } = addingDiscogs
            setAddingDiscogs(null)
            onChange()
            if (key) lookUp(key, true)
          }}
          onCancel={() => setAddingDiscogs(null)}
        />
      )}

      {asking && (
        <Consent
          onAllow={() => {
            const { key } = asking
            setAsking(null)
            run(async () => {
              await api.allowLookups(true)
              onChange()
              if (key) lookUp(key)
            })
          }}
          onCancel={() => setAsking(null)}
        />
      )}

      {written && <Result {...written} onClose={() => setWritten(null)} />}
      {toast && <Toast key={toast} message={toast} onDone={() => setToast(null)} />}
      {tidy.decisions.length > 0 && (
        <Fixed
          tidy={tidy}
          sky={sky}
          onChange={onChange}
          onWritten={(outcome) => {
            const { written: result, undoing } = outcome
            const worked = result.failed.length === 0
            setWritten(worked ? null : outcome)
            setToast(
              worked ? `${undoing ? 'Put back' : 'Wrote'} ${count(result.files, 'file')}.` : null,
            )
          }}
        />
      )}
    </div>
  )
}

/** One gap: what it's about, why, and what Tycho suggests. */
function Question({
  gap,
  places,
  sky,
  lookups,
  discogs,
  isSaving,
  isLooking,
  lookupFailed,
  onLookUp,
  onLookUpByItself,
  onSearch,
  onAddDiscogs,
  onShowFound,
  onShowSong,
  onAllowLookups,
  onOpen,
  onAccept,
  onSkip,
}: {
  gap: Gap
  places: Places
  sky: Sky
  /** Whether things may be looked up online, so it happens by itself. */
  lookups: boolean
  /** Whether Discogs is asked too. */
  discogs: boolean
  /** While an answer is being saved. */
  isSaving: boolean
  isLooking: boolean
  /** Why looking it up didn't work, if it didn't. */
  lookupFailed: string | null
  /** When someone asks, which can be again. */
  onLookUp: () => void
  /** Once it's allowed, as soon as it comes up. */
  onLookUpByItself: () => void
  /** Opens a search for it in the browser. */
  onSearch: (on: 'discogs' | 'web') => void
  onAddDiscogs: () => void
  onShowFound: (site: Site) => void
  /** Shows a song's file in its folder. */
  onShowSong: (song: number) => void
  /** After a yes to looking things up, given somewhere else than in Tidy up's own dialog. */
  onAllowLookups: () => Promise<void>
  onOpen: (album: number) => void
  onAccept: (value: string | null) => void
  onSkip: () => void
}) {
  const album = gap.album === null ? undefined : places.get(gap.album)?.album
  // Once allowed, a gap that could be looked up is, as soon as it comes up.
  const asked = useRef(false)
  useEffect(() => {
    if (asked.current || !gap.canLookUp || !lookups) return
    asked.current = true
    onLookUpByItself()
  }, [gap.canLookUp, lookups, onLookUpByItself])
  // Without a suggestion, there's nothing to take, so it starts as a question to answer.
  const [typing, setTyping] = useState(gap.open && gap.suggestion === null)
  const [value, setValue] = useState(gap.suggestion ?? '')
  const input = useRef<HTMLInputElement>(null)
  useEffect(() => {
    if (typing) input.current?.select()
  }, [typing])

  const isYear = gap.kind === 'noYear' || gap.kind === 'years'
  const valid = !typing || (isYear ? /^(19|20)\d\d$/.test(value.trim()) : value.trim() !== '')
  const accept = () => {
    if (valid && !isSaving) onAccept(typing ? value.trim() : null)
  }
  /** Back to the suggestion, if there is one to go back to. */
  const canCancel = typing && gap.suggestion !== null
  const cancel = () => {
    setValue(gap.suggestion ?? '')
    setTyping(false)
  }
  const songs = new Set(gap.changes.map((change) => change.song)).size
  const leaves = gap.leavesOut.length
  // The whole album in one file is the longest of its songs.
  const longest = album?.songs.reduce((a, b) => (b.durationMs > a.durationMs ? b : a))
  const firstSong =
    gap.changes[0]?.song ?? (leaves > 0 ? longest?.id : album ? album.songs[0]?.id : undefined)
  const [isFinding, setFinding] = useState(false)
  /** Nothing to take until a lookup finds it, which only some questions ask for. */
  const waits = !gap.open && gap.changes.length === 0 && leaves === 0

  return (
    <section
      aria-labelledby="question"
      className={cn(COLUMN, 'rounded-xl border bg-card p-4 wide:p-5')}
    >
      <p className="text-[13px] font-medium text-data">{KINDS[gap.kind]}</p>
      <h2 id="question" className="mt-1 text-xl text-balance">
        {gap.question}
      </h2>

      {album && (
        <button
          type="button"
          onClick={() => onOpen(album.id)}
          className="mt-3.5 flex w-full items-center gap-3 rounded-lg text-left outline-none hover:bg-muted/50 focus-visible:ring-3 focus-visible:ring-ring/50"
        >
          <Cover src={smallCover(album.id)} album={album} sky={sky} className="size-14 shrink-0" />
          <span className="min-w-0">
            <span className="block truncate font-medium">{album.title}</span>
            <span className="block truncate text-[13px] text-muted-foreground">
              {album.artist}
              {album.year !== null && `, ${album.year}`} · {count(album.songs.length, 'track')}
            </span>
          </span>
        </button>
      )}

      <ul className="mt-3.5 space-y-0.5 text-muted-foreground">
        {gap.evidence.map((line) => (
          <li key={line}>{line}</li>
        ))}
      </ul>
      {/* To see for oneself what a file is, and what other programs say about it. */}
      {firstSong !== undefined && (
        <p className="mt-1.5 text-[13px] text-muted-foreground">
          <TextButton onClick={() => onShowSong(firstSong)}>Show in folder</TextButton>
        </p>
      )}
      <Found
        answers={gap.found}
        used={gap.source}
        genres={gap.kind === 'genres'}
        onShow={onShowFound}
      />
      {(gap.canLookUp || gap.canCheck !== null) &&
        (isLooking ? (
          <p className="mt-2 flex items-center gap-2 text-data">
            <LoaderCircle className="size-4 animate-spin" />
            Looking it up online…
          </p>
        ) : (
          <div className="mt-2.5 flex flex-wrap items-center gap-x-3 gap-y-1.5">
            <Button variant="outline" size="sm" onClick={onLookUp}>
              <Globe />
              {lookupFailed
                ? 'Try again'
                : gap.canLookUp || gap.canCheck === null
                  ? 'Look it up online'
                  : `Check ${SITES[gap.canCheck]} too`}
            </Button>
            {lookupFailed && <span className="text-warning">{lookupFailed}</span>}
          </div>
        ))}
      {gap.kind === 'noYear' && gap.suggestion === null && !isLooking && (
        <div className="mt-2.5 space-y-2">
          {lookups && !discogs && !gap.canLookUp && (
            <p className="text-[13px] text-muted-foreground">
              Discogs knows many records MusicBrainz doesn’t.{' '}
              <TextButton onClick={onAddDiscogs}>Ask Discogs too</TextButton>
            </p>
          )}
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-[13px] text-muted-foreground">Find out yourself</span>
            <Button variant="outline" size="sm" onClick={() => onSearch('discogs')}>
              <ExternalLink />
              Search Discogs
            </Button>
            <Button variant="outline" size="sm" onClick={() => onSearch('web')}>
              <ExternalLink />
              Search the web
            </Button>
          </div>
        </div>
      )}

      {!waits && (
        <div className="mt-4">
          {typing ? (
            <label className="block">
              <span className="mb-1.5 block text-[13px] text-muted-foreground">
                {isYear ? 'The year it came out' : 'Your own'}
              </span>
              <input
                ref={input}
                value={value}
                onChange={(e) => setValue(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') accept()
                  if (e.key === 'Escape' && canCancel) {
                    // Not also back out of Tidy up.
                    e.stopPropagation()
                    cancel()
                  }
                }}
                inputMode={isYear ? 'numeric' : 'text'}
                placeholder={isYear ? 'Year' : ''}
                autoComplete="off"
                spellCheck={false}
                className="h-10 w-full max-w-xs rounded-lg border bg-background px-3 font-heading text-lg caret-primary outline-none select-text focus:border-input focus:ring-3 focus:ring-ring/50"
              />
            </label>
          ) : gap.suggestion !== null ? (
            <div>
              <span className="block text-[13px] text-muted-foreground">Suggested</span>
              <span className="font-heading text-2xl">{gap.suggestion}</span>
              {gap.alternatives.length > 0 && (
                <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
                  <span className="text-[13px] text-muted-foreground">Or</span>
                  {gap.alternatives.map((other) => (
                    <Button
                      key={other}
                      variant="outline"
                      size="sm"
                      title={`Use ${other} instead`}
                      disabled={isSaving}
                      onClick={() => onAccept(other)}
                    >
                      {other}
                    </Button>
                  ))}
                </div>
              )}
            </div>
          ) : leaves > 0 ? (
            <div>
              <span className="block text-[13px] text-muted-foreground">Suggested</span>
              <span className="font-heading text-2xl">
                Leave {leaves === 1 ? 'it' : 'them'} out of Tycho
              </span>
              <ul className="mt-1 space-y-0.5">
                {gap.leavesOut.map((path) => (
                  <li key={path} className="truncate">
                    {fileName(path)}
                  </li>
                ))}
              </ul>
            </div>
          ) : (
            <Changes changes={gap.changes} />
          )}
          <p className="mt-2 text-[13px] text-muted-foreground">
            {leaves > 0
              ? 'No tags change. It can be undone.'
              : typing || gap.suggestion !== null
                ? `For ${count(songs, 'song')}.`
                : `Changes ${count(gap.changes.length, 'tag')} on ${count(songs, 'song')}.`}
          </p>
          {/* Shown apart, so taking the answer is agreeing to them too. */}
          {gap.suggestion !== null && gap.kept.length > 0 && (
            <div className="mt-3.5">
              <Changes changes={gap.kept} heading="And whatever the answer" labelled />
            </div>
          )}
        </div>
      )}

      <div className="mt-4 flex flex-wrap gap-2">
        {/* What the sites have is picked from in a dialog of its own. */}
        {gap.kind === 'noCover' && album && (
          <Button onClick={() => setFinding(true)}>
            <ImageUp />
            Find a cover
          </Button>
        )}
        {!waits && (
          <Button onClick={accept} disabled={!valid || isSaving}>
            <Check />
            {typing ? 'Use this' : 'Accept'}
          </Button>
        )}
        {gap.open && !typing && (
          <Button variant="outline" onClick={() => setTyping(true)}>
            <Pencil />
            Change
          </Button>
        )}
        {canCancel ? (
          <Button variant="ghost" onClick={cancel}>
            Cancel
          </Button>
        ) : (
          <Button variant="ghost" onClick={onSkip}>
            Skip
          </Button>
        )}
      </div>
      {isFinding && album && (
        <CoverFinder
          album={album}
          hasCover={false}
          lookups={lookups}
          onAllow={onAllowLookups}
          onClose={() => setFinding(false)}
        />
      )}
    </section>
  )
}

/** What would change, for gaps where each song gets its own value. */
function Changes({
  changes,
  heading = 'Suggested',
  labelled = false,
}: {
  changes: Change[]
  heading?: string
  /** Whether each says which tag it is anyway. */
  labelled?: boolean
}) {
  /** Every change, as taking the answer is agreeing to all of them. */
  const [isAll, setAll] = useState(false)
  const shown = isAll ? changes : changes.slice(0, SHOWN)
  // Which tag each is, when it's more than one kind, so taking it is agreeing to all of them.
  const isMixed = labelled || new Set(changes.map((change) => change.field)).size > 1
  return (
    <div>
      <span className="mb-1.5 block text-[13px] text-muted-foreground">{heading}</span>
      <ul className="space-y-1">
        {shown.map((change) => (
          <li
            key={`${change.path} ${change.field}`}
            className="grid grid-cols-[minmax(0,2fr)_auto_minmax(0,3fr)] items-center gap-2.5"
          >
            <span
              title={change.before ?? fileName(change.path)}
              className={cn('truncate', change.before === null && 'text-muted-foreground')}
            >
              {isMixed && (
                <span className="mr-1.5 text-[13px] text-data">{FIELDS[change.field]}</span>
              )}
              {change.before ?? fileName(change.path)}
            </span>
            <ArrowRight className="size-4 text-muted-foreground" />
            <span title={change.after ?? undefined} className="truncate font-medium">
              {change.after ?? '—'}
            </span>
          </li>
        ))}
      </ul>
      {changes.length > SHOWN && (
        <p className="mt-1 text-[13px] text-muted-foreground">
          {isAll ? (
            <TextButton onClick={() => setAll(false)}>Show fewer</TextButton>
          ) : (
            <>
              and {number(changes.length - SHOWN)} more ·{' '}
              <TextButton onClick={() => setAll(true)}>Show all</TextButton>
            </>
          )}
        </p>
      )}
    </div>
  )
}

const fileName = (path: string) => path.split(/[\\/]/).at(-1) ?? path

/** What each tag is called, for people. */
const FIELDS: Record<Field, string> = {
  title: 'Title',
  artist: 'Artist',
  albumArtist: 'Album artist',
  album: 'Album',
  genre: 'Genre',
  year: 'Year',
  number: 'Track number',
  cover: 'Cover',
}

/** About to be written into the files, once someone has seen it. */
interface Writing {
  /** One decision, or all of them. */
  at: number | null
  undoing: boolean
  plan: Planned[]
}

/** What came of writing into files, and whether it was putting things back. */
interface Outcome {
  written: Written
  undoing: boolean
}

/** What was decided, whether it's in the files yet, and the ways to apply or undo it. */
function Fixed({
  tidy,
  sky,
  onChange,
  onWritten,
}: {
  tidy: Tidy
  sky: Sky
  onChange: () => void
  onWritten: (outcome: Outcome) => void
}) {
  const run = useRun()
  const [writing, setWriting] = useState<Writing | null>(null)
  /** Whether every fix that's in the files is listed, not just the latest. */
  const [isAll, setAll] = useState(false)
  const tagged = tidy.decisions.filter((decision) => !decision.cover)
  const fixes = tagged.reduce((sum, decision) => sum + decision.fixes, 0)
  const applied = tagged.reduce((sum, decision) => sum + decision.applied, 0)
  const covers = tidy.decisions.filter((decision) => decision.cover).length
  const leftOut = tidy.decisions.reduce((sum, decision) => sum + decision.leftOut, 0)
  const isAllApplied = tidy.decisions.every(isDone)
  const counts = [
    fixes > 0 && `${count(fixes, 'tag')}, ${applied === 0 ? 'none' : number(applied)} applied`,
    covers > 0 && count(covers, 'cover'),
    leftOut > 0 && `${count(leftOut, 'file')} left out`,
  ]
  // What's only in Tycho still needs something, so it's all there. What's in the files is done.
  const done = tidy.decisions.filter(isDone)
  const hidden = isAll ? 0 : Math.max(0, done.length - DONE_SHOWN)
  const shown = tidy.decisions.filter(
    (decision) => !isDone(decision) || done.indexOf(decision) < done.length - hidden,
  )

  /** Shows what would be written first. Undoing what's only in Tycho needs nothing written. */
  const ask = (at: number | null, undoing: boolean) =>
    run(async () => {
      const plan = await api.planWriting(at, undoing)
      if (plan.length > 0) setWriting({ at, undoing, plan })
      else if (undoing) {
        await api.undoFixes(at)
        coversChanged()
      }
    })
  const write = ({ at, undoing }: Writing) =>
    run(async () => {
      setWriting(null)
      const result = await (undoing ? api.undoFixes(at) : api.applyFixes(at))
      // A cover may be another one now.
      coversChanged()
      onWritten({ written: result, undoing })
      onChange()
    })

  return (
    <section aria-labelledby="fixed" className={cn(COLUMN, 'mt-8')}>
      <div className="mb-2 flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
        <h2 id="fixed" className="text-lg">
          Fixed
          <span className="ml-2 font-sans text-sm text-muted-foreground">
            {counts.filter(Boolean).join(' · ')}
          </span>
        </h2>
        <div className="flex gap-1">
          {!isAllApplied && (
            <Button variant="outline" size="sm" onClick={() => ask(null, false)}>
              <HardDriveDownload />
              Apply all
            </Button>
          )}
          <Button variant="ghost" size="sm" onClick={() => ask(null, true)}>
            <Undo2 />
            Undo all
          </Button>
        </div>
      </div>

      <ul className="divide-y rounded-xl border bg-card">
        {shown.map((decision) => {
          const inFiles = isDone(decision)
          return (
            <li key={decision.at} className="flex items-center gap-3 py-1.5 pr-1.5 pl-3.5">
              {decision.fixes === 0 ? (
                <EyeOff className="size-4 shrink-0 text-muted-foreground" />
              ) : inFiles ? (
                <FileCheck className="size-4 shrink-0 text-data" />
              ) : (
                <Check className="size-4 shrink-0 text-muted-foreground" />
              )}
              <span className="min-w-0 flex-1">
                <span className="block truncate">{labelOf(decision)}</span>
                <span className="block text-[13px] text-muted-foreground tabular-nums">
                  {decision.fixes === 0
                    ? `${count(decision.leftOut, 'file')} left out`
                    : `${count(decision.fixes, decision.cover ? 'file' : 'tag')} · ${
                        inFiles
                          ? 'applied'
                          : decision.applied > 0
                            ? `${number(decision.applied)} of ${number(decision.fixes)} applied`
                            : 'not applied yet'
                      }`}{' '}
                  · {ago(decision.at, sky.now)}
                </span>
              </span>
              {!inFiles && (
                <Button variant="outline" size="sm" onClick={() => ask(decision.at, false)}>
                  Apply
                </Button>
              )}
              <Button variant="ghost" size="sm" onClick={() => ask(decision.at, true)}>
                Undo
              </Button>
            </li>
          )
        })}
      </ul>
      {(hidden > 0 || (isAll && done.length > DONE_SHOWN)) && (
        <Button variant="ghost" size="sm" className="mt-1.5" onClick={() => setAll(!isAll)}>
          {isAll ? 'Show fewer' : `Show ${number(hidden)} more applied`}
        </Button>
      )}

      {writing && (
        <Review
          writing={writing}
          onWrite={() => write(writing)}
          onCancel={() => setWriting(null)}
        />
      )}
    </section>
  )
}

/** Every file and tag that would be written, before anything is. */
function Review({
  writing,
  onWrite,
  onCancel,
}: {
  writing: Writing
  onWrite: () => void
  onCancel: () => void
}) {
  const dialog = useRef<HTMLDialogElement>(null)
  const cancel = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    dialog.current?.showModal()
    // Not the button that writes, so Enter can't do that by accident.
    cancel.current?.focus()
  }, [])
  const files = Map.groupBy(writing.plan, (planned) => planned.path)
  const folders = Map.groupBy(files.keys(), folderOf)
  const changes = count(writing.plan.length, 'change')
  // What covers add to the files, as it's part of what's agreed to.
  const growing = writing.plan.filter((planned) => planned.grows !== null)
  const grows = growing.reduce((sum, planned) => sum + (planned.grows ?? 0), 0)
  const title = writing.undoing
    ? `Put back ${changes} in ${count(files.size, 'file')}?`
    : `Write ${changes} into ${count(files.size, 'file')}?`

  return (
    <dialog
      ref={dialog}
      aria-labelledby="review"
      onCancel={onCancel}
      // Escape closes this, and nothing behind it.
      onKeyDown={(e) => e.key === 'Escape' && e.stopPropagation()}
      className="m-auto flex max-h-[min(80vh,44rem)] w-[min(92vw,40rem)] flex-col rounded-xl border bg-popover p-0 text-foreground shadow-[0_24px_64px_light-dark(rgb(0_0_0/0.18),rgb(0_0_0/0.6))] backdrop:bg-background/70 backdrop:backdrop-blur-[2px]"
    >
      <div className="border-b p-5 pb-4">
        <h2 id="review" className="text-xl">
          {title}
        </h2>
        <p className="mt-1.5 text-muted-foreground">
          {writing.undoing
            ? 'What these tags said before is written back into the files.'
            : `Only these ${growing.length > 0 ? 'tags and covers' : 'tags'} change. Tycho checks that the music itself stays the same, and leaves a file as it was if anything goes wrong.`}{' '}
          It can be undone.
        </p>
        {growing.length > 0 && grows !== 0 && (
          <p className="mt-1.5">
            Altogether, the files get about {bytes(grows)} {grows > 0 ? 'larger' : 'smaller'}.
          </p>
        )}
      </div>
      <ul className="min-h-0 flex-1 space-y-5 overflow-y-auto p-5">
        {[...folders].map(([folder, paths]) => (
          <li key={folder}>
            <p className="mb-1.5 truncate text-[13px] text-muted-foreground" title={folder}>
              {fileName(folder)}
            </p>
            <ul className="space-y-3">
              {paths.map((path) => (
                <FileChanges
                  key={path}
                  path={path}
                  name={shortName(path, paths)}
                  planned={files.get(path) ?? []}
                />
              ))}
            </ul>
          </li>
        ))}
      </ul>
      <div className="flex justify-end gap-2 border-t p-4">
        <Button ref={cancel} variant="ghost" onClick={onCancel}>
          Cancel
        </Button>
        <Button onClick={onWrite}>
          <HardDriveDownload />
          {writing.undoing ? 'Put back' : 'Write'} {count(files.size, 'file')}
        </Button>
      </div>
    </dialog>
  )
}

/** A file's name without its extension. */
const bare = (path: string) => fileName(path).replace(/\.[^.]+$/, '')

/**
 * A file's name as it's listed with the others in its folder: without its extension, or what all
 * of their names start with, such as "Destination Goa 5 - ".
 */
function shortName(path: string, all: string[]) {
  const names = all.map(bare)
  let shared = names[0] ?? ''
  for (const name of names) {
    while (!name.startsWith(shared)) shared = shared.slice(0, -1)
  }
  // Only up to where a part ends, so a name isn't cut in the middle of a word.
  const end = shared.lastIndexOf(' - ')
  const cut = names.length > 1 && end > 0 ? end + 3 : 0
  return bare(path).slice(cut) || bare(path)
}

/** The tags of one file that would be written: what each says now, and what it will say. */
function FileChanges({ path, name, planned }: { path: string; name: string; planned: Planned[] }) {
  return (
    <li>
      <p className="truncate text-[13px] text-muted-foreground" title={path}>
        {name}
      </p>
      <ul className="mt-0.5 space-y-0.5 border-l-2 pl-3">
        {planned.map((one) => (
          <li key={one.field} className="flex min-w-0 items-baseline gap-2">
            <span className="w-24 shrink-0 text-[13px] text-muted-foreground">
              {FIELDS[one.field]}
            </span>
            <span className="flex min-w-0 items-baseline gap-1.5">
              <span className="truncate text-muted-foreground">{one.from ?? '—'}</span>
              <ArrowRight className="size-3.5 shrink-0 self-center text-muted-foreground" />
              <span className="truncate font-medium">{one.to ?? '—'}</span>
              {one.grows !== null && one.grows !== 0 && (
                <span className="shrink-0 text-[13px] text-muted-foreground tabular-nums">
                  {one.grows > 0 ? '+' : '−'}
                  {bytes(one.grows)}
                </span>
              )}
            </span>
          </li>
        ))}
      </ul>
    </li>
  )
}

/** What came of writing, until it's put away. */
function Result({
  written,
  undoing,
  onClose,
}: {
  written: Written
  undoing: boolean
  onClose: () => void
}) {
  const done = `${undoing ? 'Put back' : 'Wrote'} ${count(written.files, 'file')}.`
  return (
    <output
      className={cn(
        'mt-6 block rounded-xl border p-3.5',
        COLUMN,
        written.failed.length > 0 ? 'border-warning/40 bg-warning/5' : 'bg-card',
      )}
    >
      <div className="flex items-start justify-between gap-3">
        <p>
          {done}
          {written.failed.length > 0 &&
            ` ${count(written.failed.length, 'file')} couldn’t be written, and stayed as ${written.failed.length === 1 ? 'it was' : 'they were'}. Their fixes are still in Tycho.`}
        </p>
        <Button variant="ghost" size="sm" onClick={onClose}>
          OK
        </Button>
      </div>
      {written.failed.length > 0 && (
        <ul className="mt-2 space-y-1 text-[13px]">
          {written.failed.map((failed) => (
            <li key={failed.path}>
              <span className="font-medium">{fileName(failed.path)}</span>
              <span className="text-muted-foreground">: {failed.why}</span>
            </li>
          ))}
        </ul>
      )}
    </output>
  )
}

const folderOf = (path: string) => path.split(/[\\/]/).slice(0, -1).join('\\')

/** Whether things are looked up online, and where, as switches in a menu. */
function Lookups({
  tidy,
  onAllow,
  onStop,
  onAddDiscogs,
  onForgetDiscogs,
}: {
  tidy: Tidy
  /** Asks first, saying what's sent. */
  onAllow: () => void
  onStop: () => void
  /** Asks for a token first. */
  onAddDiscogs: () => void
  onForgetDiscogs: () => void
}) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger render={<IconButton icon={Ellipsis} label="Looking things up" />} />
      <DropdownMenuContent align="end" className="w-auto min-w-60">
        <DropdownMenuGroup>
          <DropdownMenuLabel>When your files don’t say</DropdownMenuLabel>
          <DropdownMenuCheckboxItem
            checked={tidy.lookups}
            onCheckedChange={(on) => (on ? onAllow() : onStop())}
          >
            Look things up at MusicBrainz
          </DropdownMenuCheckboxItem>
          <DropdownMenuCheckboxItem
            checked={tidy.discogs}
            disabled={!tidy.lookups}
            onCheckedChange={(on) => (on ? onAddDiscogs() : onForgetDiscogs())}
          >
            Ask Discogs too
          </DropdownMenuCheckboxItem>
        </DropdownMenuGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

/** Asks, once, whether things may be looked up online, and says exactly what that sends. */
function Consent({ onAllow, onCancel }: { onAllow: () => void; onCancel: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    dialog.current?.showModal()
  }, [])
  return (
    <dialog
      ref={dialog}
      aria-labelledby="consent"
      onCancel={onCancel}
      onKeyDown={(e) => e.key === 'Escape' && e.stopPropagation()}
      className="m-auto w-[min(92vw,32rem)] rounded-xl border bg-popover p-6 text-foreground shadow-[0_24px_64px_light-dark(rgb(0_0_0/0.18),rgb(0_0_0/0.6))] backdrop:bg-background/70 backdrop:backdrop-blur-[2px]"
    >
      <h2 id="consent" className="text-xl">
        Look things up online?
      </h2>
      <div className="mt-3 space-y-2.5 text-muted-foreground">
        <p>
          When your files leave something out, such as when an album came out, what its songs are
          called, how an artist spells their name or what its cover looks like, Tycho can ask{' '}
          <span className="text-foreground">MusicBrainz</span>, a free and open encyclopedia of
          music.
        </p>
        <p>
          It sends only names: the album’s and the artist’s. Nothing about you, and nothing about
          what you listen to.
        </p>
        <p>You can stop it again at any time, in the menu at the top of Tidy up.</p>
      </div>
      <div className="mt-5 flex justify-end gap-2">
        <Button variant="ghost" onClick={onCancel}>
          Not now
        </Button>
        <Button onClick={onAllow}>
          <Globe />
          Look things up
        </Button>
      </div>
    </dialog>
  )
}

/** Takes a token from someone's own Discogs account, after Discogs says it takes it. */
function AddDiscogs({ onAdded, onCancel }: { onAdded: () => void; onCancel: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null)
  const [token, setToken] = useState('')
  const [checking, setChecking] = useState(false)
  const [failed, setFailed] = useState<string | null>(null)
  const input = useRef<HTMLInputElement>(null)
  useEffect(() => {
    dialog.current?.showModal()
    // Where the token goes, not the link before it.
    input.current?.focus()
  }, [])
  const add = () => {
    if (token.trim() === '' || checking) return
    setChecking(true)
    setFailed(null)
    api
      .setDiscogs(token)
      .then(onAdded, (e: unknown) => setFailed(String(e)))
      .finally(() => setChecking(false))
  }
  return (
    <dialog
      ref={dialog}
      aria-labelledby="discogs"
      onCancel={onCancel}
      onKeyDown={(e) => e.key === 'Escape' && e.stopPropagation()}
      className="m-auto w-[min(92vw,34rem)] rounded-xl border bg-popover p-6 text-foreground shadow-[0_24px_64px_light-dark(rgb(0_0_0/0.18),rgb(0_0_0/0.6))] backdrop:bg-background/70 backdrop:backdrop-blur-[2px]"
    >
      <h2 id="discogs" className="text-xl">
        Ask Discogs too?
      </h2>
      <div className="mt-3 space-y-2.5 text-muted-foreground">
        <p>
          <span className="text-foreground">Discogs</span> lists records MusicBrainz often doesn’t:
          vinyl, EPs, DJ compilations. Tycho can find an album there by its songs, even when the
          artist was tagged wrong.
        </p>
        <p>It needs a token from a free Discogs account:</p>
        <ol className="list-decimal space-y-1 pl-5">
          <li>Sign in at Discogs, or make an account.</li>
          <li>
            On its Developers page, choose{' '}
            <span className="text-foreground">Generate new token</span>.{' '}
            <TextButton onClick={() => void api.openDiscogsTokens()}>Open that page</TextButton>
          </li>
          <li>Copy the token, and paste it here.</li>
        </ol>
      </div>
      <label className="mt-4 block">
        <span className="mb-1.5 block text-[13px] text-muted-foreground">Your token</span>
        <input
          ref={input}
          value={token}
          onChange={(e) => setToken(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && add()}
          autoComplete="off"
          spellCheck={false}
          className="h-10 w-full rounded-lg border bg-background px-3 font-mono text-sm caret-primary outline-none select-text focus:border-input focus:ring-3 focus:ring-ring/50"
        />
      </label>
      {failed && <p className="mt-2 text-warning">{failed}</p>}
      <p className="mt-3 text-[13px] text-muted-foreground">
        Tycho sends Discogs an album’s title, its artist’s name, and the name of one of its songs.
        The token stays on this PC. Turning off Ask Discogs too, in the menu, forgets it.
      </p>
      <div className="mt-5 flex justify-end gap-2">
        <Button variant="ghost" onClick={onCancel}>
          Not now
        </Button>
        <Button onClick={add} disabled={token.trim() === '' || checking}>
          {checking ? <LoaderCircle className="animate-spin" /> : <Check />}
          {checking ? 'Checking…' : 'Use this token'}
        </Button>
      </div>
    </dialog>
  )
}

/** What each site said about an album, one row each: the record it has, and how sure that is. */
function Found({
  answers,
  used,
  genres,
  onShow,
}: {
  answers: Answer[]
  /** Where the suggestion came from. */
  used: string
  /** Whether it's about the genre, so each says what it files the album under. */
  genres: boolean
  onShow: (site: Site) => void
}) {
  if (answers.length === 0) return null
  return (
    <ul className="mt-3 divide-y rounded-lg border">
      {answers.map(({ site, known }) => {
        const matched = known?.matched
        const partly = matched && matched.songs < matched.of
        return (
          <li key={site} className="flex items-center gap-3 py-2 pr-1.5 pl-3">
            <span
              className={cn(
                'w-24 shrink-0 text-[13px]',
                used === site.toLowerCase() ? 'text-data' : 'text-muted-foreground',
              )}
            >
              {SITES[site]}
            </span>
            <div className="min-w-0 flex-1">
              {known ? (
                <>
                  <p className="truncate">
                    {known.title}
                    {!isArtist(known) && (
                      <span className="text-muted-foreground">
                        {' '}
                        · {known.artist}
                        {known.year !== null && ` · ${known.year}`}
                      </span>
                    )}
                  </p>
                  {genres ? (
                    <p className="truncate text-[13px] text-muted-foreground">
                      {known.genres.length > 0
                        ? known.genres.slice(0, GENRES_SHOWN).join(', ')
                        : 'No genres'}
                    </p>
                  ) : isArtist(known) ? null : known.year === null ? (
                    <p className="text-[13px] text-muted-foreground">No year</p>
                  ) : (
                    matched &&
                    matched.of > 1 && (
                      <p
                        className={cn(
                          'text-[13px]',
                          partly ? 'text-warning' : 'text-muted-foreground',
                        )}
                      >
                        {partly
                          ? `${matched.songs} of your ${matched.of} songs are on it, so it may be another edition`
                          : `All ${matched.of} of your songs are on it`}
                      </p>
                    )
                  )}
                </>
              ) : (
                <p className="text-muted-foreground">Doesn’t know it</p>
              )}
            </div>
            {known && (
              <Button
                variant="ghost"
                size="icon-sm"
                title={`See it at ${SITES[site]}`}
                aria-label={`See it at ${SITES[site]}`}
                onClick={() => onShow(site)}
              >
                <ExternalLink />
              </Button>
            )}
          </li>
        )
      })}
    </ul>
  )
}

/** Says something worked, for a few seconds, without asking for anything. */
function Toast({ message, onDone }: { message: string; onDone: () => void }) {
  useEffect(() => {
    const timer = setTimeout(onDone, 4000)
    return () => clearTimeout(timer)
  }, [onDone])
  return (
    <output className="fixed bottom-6 left-1/2 z-50 flex -translate-x-1/2 items-center gap-2 rounded-full border bg-popover py-2 pr-4 pl-3 shadow-[0_12px_32px_light-dark(rgb(0_0_0/0.14),rgb(0_0_0/0.5))] animate-in fade-in slide-in-from-bottom-2">
      <Check className="size-4 text-data" />
      {message}
    </output>
  )
}
