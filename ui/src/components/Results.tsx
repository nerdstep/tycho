import { Button } from '@nerdstep/medina/ui/button'

import { api, type Matches } from '@/api'
import { count, number } from '@/lib/format'
import { useRun, type Places, type Sky } from '@/lib/state'
import { cn } from '@/lib/utils'

import { SongRow } from './SongRow'
import { GRID, Tile } from './Tile'

const MOST_ALBUMS = 60
const MOST_SONGS = 100

/** What a search found. */
export function Results({
  query,
  matches,
  places,
  sky,
  playing,
  hidden,
  onOpen,
  onClear,
}: {
  query: string
  matches: Matches
  places: Places
  sky: Sky
  /** The song that's playing. */
  playing: number | undefined
  hidden: boolean
  onOpen: (album: number) => void
  onClear: () => void
}) {
  const run = useRun()
  const playingAlbum = playing === undefined ? undefined : places.get(playing)?.album.id
  return (
    <div
      // Another search starts at the top.
      key={query}
      className={cn('min-h-0 flex-1 overflow-y-auto px-3 pt-1 pb-6 wide:px-5', hidden && 'hidden')}
    >
      {matches.albums.length + matches.songs.length === 0 && (
        <div className="flex flex-col items-center gap-3.5 py-16 text-muted-foreground">
          <p>Nothing matches “{query.trim()}”.</p>
          <Button variant="outline" size="lg" className="px-3.5 text-foreground" onClick={onClear}>
            Clear search
          </Button>
        </div>
      )}
      {matches.albums.length > 0 && (
        <section className="mb-7">
          <h1 className="mb-3.5 text-xl">{count(matches.albums.length, 'album')}</h1>
          <div className={GRID}>
            {matches.albums.slice(0, MOST_ALBUMS).map((id) => {
              const album = places.get(id)?.album
              return (
                album && (
                  <Tile
                    key={id}
                    album={album}
                    sky={sky}
                    playing={id === playingAlbum ? playing : undefined}
                    onOpen={onOpen}
                  />
                )
              )
            })}
          </div>
          <More all={matches.albums.length} most={MOST_ALBUMS} />
        </section>
      )}
      {matches.songs.length > 0 && (
        <section>
          <h1 className="mb-1.5 text-xl">{count(matches.songs.length, 'track')}</h1>
          <ul>
            {matches.songs.slice(0, MOST_SONGS).map((id) => {
              const place = places.get(id)
              if (!place) return null
              const song = place.album.songs[place.at]
              return (
                <SongRow
                  key={id}
                  song={song}
                  sky={sky}
                  isPlaying={id === playing}
                  about={`${song.artist}, ${place.album.title}`}
                  onPlay={() => run(() => api.playNow(id))}
                />
              )
            })}
          </ul>
          <More all={matches.songs.length} most={MOST_SONGS} />
        </section>
      )}
    </div>
  )
}

function More({ all, most }: { all: number; most: number }) {
  if (all <= most) return null
  return (
    <p className="mt-3 text-muted-foreground">
      And {number(all - most)} more. Another word narrows it down.
    </p>
  )
}
