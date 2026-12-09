import { ListPlus, ListStart } from 'lucide-react'

import { api, type Song } from '@/api'
import { clock } from '@/lib/format'
import { ago } from '@/lib/stars'
import { useRun, type Sky } from '@/lib/state'
import { cn } from '@/lib/utils'

import { IconButton } from './IconButton'
import { Star } from './Stars'
import { VerdictMenu, verdictOf } from './Verdicts'

/** A song in a list. Clicking it plays it. */
export function SongRow({
  song,
  sky,
  isPlaying,
  number,
  about,
  onPlay,
}: {
  song: Song
  sky: Sky
  isPlaying: boolean
  /** Its place on the album. Left out elsewhere. */
  number?: number | null
  /** What else to say, after the title. */
  about?: string
  onPlay: () => void
}) {
  const run = useRun()
  const heardAt = sky.heard.get(song.track)
  const verdict = verdictOf(song, sky.now)
  return (
    <li className="group relative flex h-10.5 items-center gap-2 rounded-lg pr-2.5 pl-3 focus-within:bg-card hover:bg-card">
      <button
        type="button"
        aria-label={`Play ${song.title}`}
        onClick={onPlay}
        className="absolute inset-0 rounded-lg outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
      />
      <span className={cn('contents', song.retired && '*:opacity-45')}>
        <Star track={song.track} sky={sky} />
        {number !== undefined && (
          <span className="hidden w-7 shrink-0 text-right text-[13px] text-muted-foreground tabular-nums wide:inline">
            {number}
          </span>
        )}
        <span
          className={cn(
            'pointer-events-none min-w-0 flex-1 truncate pl-1',
            isPlaying && 'font-medium text-data',
          )}
        >
          {song.title}
          {about && (
            <span className="ml-2 text-[13px] font-normal text-muted-foreground">{about}</span>
          )}
        </span>
      </span>
      {/* Also while its menu is open, which the row loses the pointer to. */}
      <span className="relative flex opacity-0 group-focus-within:opacity-100 group-hover:opacity-100 has-data-popup-open:opacity-100">
        <IconButton
          icon={ListStart}
          label="Play next"
          onClick={() => run(() => api.playNext([song.id]))}
        />
        <IconButton
          icon={ListPlus}
          label="Add to up next"
          onClick={() => run(() => api.add([song.id]))}
        />
        <VerdictMenu songs={[song]} now={sky.now} />
      </span>
      {verdict ? (
        <span title={verdict.about} className="relative text-[13px] text-muted-foreground">
          {verdict.word}
        </span>
      ) : (
        heardAt !== undefined && (
          <span className="pointer-events-none hidden text-[13px] text-muted-foreground wide:inline">
            {ago(heardAt, sky.now)}
          </span>
        )
      )}
      <span className="pointer-events-none w-12 shrink-0 text-right text-[13px] text-muted-foreground tabular-nums">
        {clock(song.durationMs)}
      </span>
    </li>
  )
}
