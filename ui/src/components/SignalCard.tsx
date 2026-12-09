import { Button } from '@nerdstep/medina/ui/button'
import { Play, RefreshCw, X } from 'lucide-react'

import { api, type Album } from '@/api'
import { smallCover } from '@/lib/covers'
import { useRun, type Sky } from '@/lib/state'
import { cn } from '@/lib/utils'
import { toPlay } from '@/lib/verdicts'

import { Cover } from './Cover'
import { IconButton } from './IconButton'

/** The daily signal: one forgotten album, and why. It's gone for the day once it's answered. */
export function SignalCard({
  album,
  reason,
  sky,
  onOpen,
  className,
}: {
  album: Album
  reason: string
  sky: Sky
  onOpen: (album: number) => void
  className?: string
}) {
  const run = useRun()
  return (
    <section
      aria-labelledby="signal"
      className={cn(
        'relative mb-5 grid grid-cols-[5.25rem_minmax(0,1fr)] gap-x-3.5 gap-y-3 rounded-xl border bg-card p-3.5 wide:grid-cols-[8rem_minmax(0,1fr)] wide:gap-x-4.5',
        className,
      )}
    >
      <Cover
        src={smallCover(album.id)}
        album={album}
        sky={sky}
        className="w-full self-start wide:row-span-2"
      />
      <div className="min-w-0 self-end">
        <h2 id="signal" className="pr-8 font-sans text-[13px] text-muted-foreground">
          Today’s signal
        </h2>
        <p className="truncate font-heading text-lg leading-snug font-medium" title={album.title}>
          {album.title}
        </p>
        <p className="truncate">{album.artist}</p>
        <p className="text-muted-foreground">{reason}</p>
      </div>
      <div className="col-span-2 flex flex-wrap gap-1.5 wide:col-span-1 wide:gap-2">
        <Button
          variant="outline"
          className="px-2 wide:px-3"
          onClick={() => run(() => api.play(toPlay(album.songs)))}
        >
          <Play className="fill-current" />
          Play
        </Button>
        <Button variant="outline" className="px-2 wide:px-3" onClick={() => onOpen(album.id)}>
          See tracks
        </Button>
        <Button variant="outline" className="px-2 wide:px-3" onClick={() => run(api.swapSignal)}>
          <RefreshCw className="max-wide:hidden" />
          Another one
        </Button>
      </div>
      <IconButton
        icon={X}
        label="Not today"
        size="icon-sm"
        className="absolute top-2 right-2"
        onClick={() => run(api.dismissSignal)}
      />
    </section>
  )
}
