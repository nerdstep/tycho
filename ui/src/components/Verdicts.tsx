import { Button } from '@nerdstep/medina/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@nerdstep/medina/ui/dropdown-menu'
import { Archive, Ellipsis, Moon, Undo2 } from 'lucide-react'

import { api, type Song, type Verdict } from '@/api'
import { useRun } from '@/lib/state'
import { isResting } from '@/lib/verdicts'

import { IconButton } from './IconButton'

const LABEL = 'Rest or retire'

/** Resting, retiring and bringing back, for one track or for all of an album. */
export function VerdictMenu({
  songs,
  now,
  isAlbum = false,
  className,
}: {
  songs: Song[]
  now: number
  /** For all of an album, with a button like the others next to it. */
  isAlbum?: boolean
  className?: string
}) {
  const run = useRun()
  const judge = (verdict: Verdict, which = songs) =>
    run(() =>
      api.judge(
        which.map((song) => song.id),
        verdict,
      ),
    )
  const kept = songs.filter((song) => !song.retired)
  const isAllResting = kept.every((song) => isResting(song, now))
  const isJudged = songs.some((song) => song.retired || isResting(song, now))
  const the = isAlbum ? ' the album' : ''

  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={
          isAlbum ? (
            <Button variant="outline" size="lg" aria-label={LABEL} title={LABEL} className="px-2.5">
              <Ellipsis />
            </Button>
          ) : (
            <IconButton icon={Ellipsis} label={LABEL} className={className} />
          )
        }
      />
      <DropdownMenuContent align="end" className="w-auto min-w-44">
        {kept.length > 0 && !isAllResting && (
          // What was retired stays that way.
          <DropdownMenuItem onClick={() => judge('rest', kept)}>
            <Moon />
            Rest{the} for 90 days
          </DropdownMenuItem>
        )}
        {kept.length > 0 && (
          <DropdownMenuItem onClick={() => judge('retire')}>
            <Archive />
            Retire{the}
          </DropdownMenuItem>
        )}
        {isJudged && (
          <DropdownMenuItem onClick={() => judge('back')}>
            <Undo2 />
            {isAlbum ? 'Bring the album back' : 'Bring back'}
          </DropdownMenuItem>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

/** What's said about a track that rests or was retired: a word, and more when pointed at. */
export function verdictOf(song: Song, now: number) {
  if (song.retired) {
    return { word: 'Retired', about: 'Left out of shuffle, the signal and the star field' }
  }
  if (song.restingUntil !== null && isResting(song, now)) {
    const until = new Date(song.restingUntil).toLocaleDateString(undefined, {
      month: 'long',
      day: 'numeric',
    })
    return { word: 'Resting', about: `Left out of shuffle and the signal until ${until}` }
  }
  return null
}
