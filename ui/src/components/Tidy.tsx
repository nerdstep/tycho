import { ArrowLeft, ArrowRight, Check, Pencil, Undo2 } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'

import { api, type Change, type Gap, type Tidy } from '@/api'
import { Button } from '@/components/ui/button'
import { smallCover } from '@/lib/covers'
import { count, number } from '@/lib/format'
import { ago } from '@/lib/stars'
import { useRun, type Places, type Sky } from '@/lib/state'
import { cn } from '@/lib/utils'

import { Cover } from './Cover'

/** What each kind of gap is called, for people. */
const KINDS: Record<Gap['kind'], string> = {
  noYear: 'No year',
  spellings: 'Spelled more than one way',
  years: 'Years disagree',
  noTitles: 'No titles',
  numberedTitles: 'Numbers in titles',
  genres: 'Genres disagree',
  noNumbers: 'No track numbers',
}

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
  const [gap] = tidy.gaps
  const next = tidy.gaps.slice(1, 4)
  const fixed = tidy.decisions.reduce((sum, decision) => sum + decision.fixes, 0)

  return (
    <div className="min-h-0 flex-1 overflow-y-auto px-3 pt-1 pb-8 wide:px-5">
      <button
        type="button"
        onClick={onBack}
        className="flex h-7.5 items-center gap-1.5 rounded-lg pr-2 text-muted-foreground outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50"
      >
        <ArrowLeft className="size-4.5" />
        Library
      </button>
      <div className="mt-2 mb-5 max-w-2xl">
        <h1 className="text-2xl">Tidy up</h1>
        <p className="mt-1 text-muted-foreground">
          {tidy.gaps.length === 0
            ? 'Nothing left to tidy.'
            : `${count(tidy.gaps.length, 'gap')} in your tags, the ones you’d notice first at the top.`}{' '}
          Fixes show in Tycho right away. Your files stay as they are.
        </p>
      </div>

      {gap ? (
        <Question
          // A fresh one for each gap, so nothing typed carries over.
          key={gap.key}
          gap={gap}
          places={places}
          sky={sky}
          onOpen={onOpen}
          onAccept={(value) => run(() => api.acceptGap(gap.key, value))}
          onSkip={() => run(() => api.skipGap(gap.key).then(onChange))}
        />
      ) : (
        <p className="max-w-2xl rounded-xl border bg-card p-6 text-muted-foreground">
          Every gap Tycho can find is fixed or skipped. It looks again whenever your music changes.
        </p>
      )}

      {next.length > 0 && (
        <section aria-labelledby="next" className="mt-6 max-w-2xl">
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

      {tidy.decisions.length > 0 && (
        <section aria-labelledby="fixed" className="mt-8 max-w-2xl">
          <div className="mb-2 flex items-center justify-between gap-3">
            <h2 id="fixed" className="text-lg">
              Fixed in Tycho
              <span className="ml-2 font-sans text-sm text-muted-foreground">
                {count(fixed, 'tag')}, not in your files yet
              </span>
            </h2>
            <Button variant="ghost" size="sm" onClick={() => run(() => api.undoFixes())}>
              <Undo2 />
              Undo all
            </Button>
          </div>
          <ul className="divide-y rounded-xl border bg-card">
            {tidy.decisions.map((decision) => (
              <li key={decision.at} className="flex items-center gap-3 px-3.5 py-2">
                <Check className="size-4 shrink-0 text-data" />
                <span className="min-w-0 flex-1 truncate">{decision.about}</span>
                <span className="shrink-0 text-[13px] text-muted-foreground tabular-nums">
                  {count(decision.fixes, 'tag')} · {ago(decision.at, sky.now)}
                </span>
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => run(() => api.undoFixes(decision.at))}
                >
                  Undo
                </Button>
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  )
}

/** One gap: what it's about, why, and what Tycho suggests. */
function Question({
  gap,
  places,
  sky,
  onOpen,
  onAccept,
  onSkip,
}: {
  gap: Gap
  places: Places
  sky: Sky
  onOpen: (album: number) => void
  onAccept: (value: string | null) => void
  onSkip: () => void
}) {
  const album = gap.album === null ? undefined : places.get(gap.album)?.album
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
    if (valid) onAccept(typing ? value.trim() : null)
  }
  /** Back to the suggestion, if there is one to go back to. */
  const canCancel = typing && gap.suggestion !== null
  const cancel = () => {
    setValue(gap.suggestion ?? '')
    setTyping(false)
  }
  const songs = new Set(gap.changes.map((change) => change.song)).size

  return (
    <section
      aria-labelledby="question"
      className="max-w-2xl rounded-xl border bg-card p-4 wide:p-5"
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
          </div>
        ) : (
          <Changes changes={gap.changes} />
        )}
        <p className="mt-2 text-[13px] text-muted-foreground">
          {typing || gap.suggestion !== null
            ? `For ${count(songs, 'song')}.`
            : `Changes ${count(gap.changes.length, 'tag')} on ${count(songs, 'song')}.`}
        </p>
      </div>

      <div className="mt-4 flex flex-wrap gap-2">
        <Button onClick={accept} disabled={!valid}>
          <Check />
          {typing ? 'Use this' : 'Accept'}
        </Button>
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
    </section>
  )
}

/** What would change, for gaps where each song gets its own value. */
function Changes({ changes }: { changes: Change[] }) {
  const shown = changes.slice(0, SHOWN)
  return (
    <div>
      <span className="mb-1.5 block text-[13px] text-muted-foreground">Suggested</span>
      <ul className="space-y-1">
        {shown.map((change) => (
          <li
            key={`${change.path} ${change.field}`}
            className="grid grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] items-center gap-2.5"
          >
            <span className={cn('truncate', change.before === null && 'text-muted-foreground')}>
              {change.before ?? fileName(change.path)}
            </span>
            <ArrowRight className="size-4 text-muted-foreground" />
            <span className="truncate font-medium">{change.after ?? '—'}</span>
          </li>
        ))}
      </ul>
      {changes.length > SHOWN && (
        <p className="mt-1 text-[13px] text-muted-foreground">
          and {number(changes.length - SHOWN)} more
        </p>
      )}
    </div>
  )
}

const fileName = (path: string) => path.split(/[\\/]/).at(-1) ?? path
