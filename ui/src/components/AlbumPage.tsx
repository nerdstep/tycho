import { Button } from '@nerdstep/medina/ui/button'
import { ArrowLeft, ListPlus, ListStart, Play } from 'lucide-react'
import { Fragment, useEffect, useState } from 'react'

import { api, type Album, type CoverOf } from '@/api'
import { largeCover } from '@/lib/covers'
import { count, span } from '@/lib/format'
import { chartedOf } from '@/lib/stars'
import { useRun, type Sky } from '@/lib/state'
import { playFrom, toPlay } from '@/lib/verdicts'

import { Cover } from './Cover'
import { CoverFinder } from './CoverFinder'
import { SongRow } from './SongRow'
import { TextButton } from './TextButton'
import { VerdictMenu } from './Verdicts'

/** "Cover 301 × 301", and whether it's one that was picked: "picked, not applied yet". */
function about({ size, picked }: CoverOf) {
  if (!size) return 'No cover'
  const sized = `Cover ${size.width} × ${size.height}`
  if (picked === 'applied') return `${sized}, picked and applied`
  if (picked === 'kept') return `${sized}, picked, not applied yet`
  return sized
}

export function AlbumPage({
  album,
  sky,
  playing,
  back,
  lookups,
  onBack,
  onArtist,
  onAllowLookups,
}: {
  album: Album
  sky: Sky
  /** The song that's playing. */
  playing: number | undefined
  /** Where "back" goes. */
  back: string
  /** Whether looking things up online is allowed. */
  lookups: boolean
  onBack: () => void
  onArtist: (artist: string) => void
  onAllowLookups: () => Promise<void>
}) {
  const run = useRun()
  const ids = toPlay(album.songs)
  const retired = album.songs.filter((song) => song.retired).length
  const charted = chartedOf(album, sky.heard)
  const duration = album.songs.reduce((sum, song) => sum + song.durationMs, 0)
  const discs = new Set(album.songs.map((song) => song.disc))
  const facts = [album.year, count(album.songs.length, 'track'), span(duration)]
  const [isFinding, setFinding] = useState(false)
  // Asked again when the album changes, as it does when a cover is picked or applied.
  const [cover, setCover] = useState<CoverOf | null>(null)
  useEffect(() => {
    let isCurrent = true
    api.coverOf(album.id).then(
      (found) => isCurrent && setCover(found),
      () => isCurrent && setCover(null),
    )
    return () => {
      isCurrent = false
    }
  }, [album])

  return (
    <div className="min-h-0 flex-1 overflow-y-auto px-3 pt-1 pb-6 wide:px-5">
      <button
        type="button"
        onClick={onBack}
        className="flex h-7.5 items-center gap-1.5 rounded-lg pr-2 text-muted-foreground outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50"
      >
        <ArrowLeft className="size-4.5" />
        {back}
      </button>
      <div className="mt-2.5 mb-5 flex items-start gap-3.5 wide:items-end wide:gap-5.5">
        <Cover
          src={largeCover(album.id)}
          album={album}
          sky={sky}
          playing={playing}
          isRetired={retired === album.songs.length}
          className="w-28 shrink-0 wide:w-48"
        />
        <div className="min-w-0 select-text">
          <h1 className="mb-1 text-2xl leading-tight text-balance">{album.title}</h1>
          <button
            type="button"
            onClick={() => onArtist(album.artist)}
            className="max-w-full truncate rounded outline-none hover:underline hover:underline-offset-3 focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            {album.artist}
          </button>
          <p className="text-muted-foreground">
            {facts.filter((fact) => fact !== null).join(', ')}.{' '}
            {charted === 0
              ? 'Uncharted.'
              : charted === album.songs.length
                ? 'All charted.'
                : `${charted} charted.`}
            {retired > 0 && ` ${retired} retired.`}
          </p>
          <p className="mt-0.5 text-[13px] text-muted-foreground tabular-nums">
            {cover && <>{about(cover)} · </>}
            <TextButton onClick={() => setFinding(true)}>
              {cover && !cover.size ? 'Find a cover' : 'Find a larger cover'}
            </TextButton>
          </p>
          <div className="mt-3.5 flex flex-wrap gap-2">
            <Button size="lg" className="px-3.5" onClick={() => run(() => api.play(ids))}>
              <Play className="fill-current" />
              Play
            </Button>
            <Button
              size="lg"
              variant="outline"
              className="px-3.5"
              onClick={() => run(() => api.playNext(ids))}
            >
              <ListStart />
              Play next
            </Button>
            <Button
              size="lg"
              variant="outline"
              className="px-3.5"
              onClick={() => run(() => api.add(ids))}
            >
              <ListPlus />
              Add to up next
            </Button>
            <VerdictMenu songs={album.songs} now={sky.now} isAlbum />
          </div>
        </div>
      </div>
      <ol>
        {album.songs.map((song, i) => (
          <Fragment key={song.id}>
            {discs.size > 1 && song.disc !== album.songs[i - 1]?.disc && song.disc !== null && (
              <li>
                <h2 className="mt-5 mb-1.5 pl-3 text-base">Disc {song.disc}</h2>
              </li>
            )}
            <SongRow
              song={song}
              sky={sky}
              isPlaying={song.id === playing}
              number={song.number}
              about={song.artist === album.artist ? undefined : song.artist}
              onPlay={() => run(() => api.play(playFrom(album.songs, i)))}
            />
          </Fragment>
        ))}
      </ol>
      {isFinding && (
        <CoverFinder
          album={album}
          lookups={lookups}
          onAllow={onAllowLookups}
          onClose={() => setFinding(false)}
        />
      )}
    </div>
  )
}
