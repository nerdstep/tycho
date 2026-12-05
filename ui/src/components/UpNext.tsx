import { X } from 'lucide-react'
import { memo } from 'react'

import { api, type Songs } from '@/api'
import { clock, count, span } from '@/lib/format'
import { useRun, type Sky } from '@/lib/state'

import { IconButton } from './IconButton'
import { Star } from './Stars'

/** Nobody scrolls further than that. */
const MOST = 200

export const UpNext = memo(function UpNext({ songs, sky }: { songs: Songs; sky: Sky }) {
  const run = useRun()
  const { next, endless } = songs
  const duration = next.reduce((sum, item) => sum + item.durationMs, 0)
  if (!songs.current && next.length === 0) return null
  return (
    <section className="flex min-h-0 flex-1 flex-col border-t pt-2.5">
      <header className="flex min-h-8 items-center pr-2 pb-1 pl-4">
        <h2 className="mr-auto text-[15px]">
          Up next
          <span className="ml-2 font-sans text-[13px] font-normal text-muted-foreground">
            {endless
              ? 'Shuffled, uncharted first'
              : next.length > 0 && `${count(next.length, 'track')}, ${span(duration)}`}
          </span>
        </h2>
        {next.length > 0 && <IconButton icon={X} label="Clear" onClick={() => run(api.clear)} />}
      </header>
      {next.length === 0 && <p className="px-4 text-muted-foreground">Nothing after this.</p>}
      <ol className="min-h-0 flex-1 overflow-y-auto px-2 pb-3">
        {next.slice(0, MOST).map((item) => (
          <li
            key={item.id}
            className="group relative flex h-11.5 items-center gap-2.5 rounded-lg px-2 focus-within:bg-muted hover:bg-muted"
          >
            <button
              type="button"
              aria-label={`Play ${item.title}`}
              onClick={() => run(() => api.playFrom(item.id))}
              className="absolute inset-0 rounded-lg outline-none focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:ring-inset"
            />
            <Star track={item.track} sky={sky} />
            <span className="pointer-events-none min-w-0 flex-1 leading-snug">
              <span className="block truncate">{item.title}</span>
              <span className="block truncate text-[12.5px] text-muted-foreground">
                {item.artist}
              </span>
            </span>
            <span className="pointer-events-none text-[13px] text-muted-foreground tabular-nums group-focus-within:hidden group-hover:hidden">
              {clock(item.durationMs)}
            </span>
            <IconButton
              icon={X}
              label="Remove"
              className="relative hidden group-focus-within:inline-flex group-hover:inline-flex"
              onClick={() => run(() => api.remove(item.id))}
            />
          </li>
        ))}
      </ol>
    </section>
  )
})
