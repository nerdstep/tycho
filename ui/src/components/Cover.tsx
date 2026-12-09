import { useState } from 'react'

import type { Album } from '@/api'
import { missingCovers } from '@/lib/covers'
import type { Sky } from '@/lib/state'
import { cn } from '@/lib/utils'

import { Constellation } from './Stars'

declare module 'react' {
  /** The custom properties that styles.css uses. */
  interface CSSProperties {
    /** How bright a cover is, from 0 to 1. */
    '--lit'?: string
    /** Up to where a slider is filled. */
    '--at'?: string
  }
}

/** An album's cover, or its constellation if it has none. */
export function Cover({
  src,
  album,
  sky,
  lit = 1,
  playing,
  isRetired = false,
  className,
}: {
  src: string
  album: Album
  sky: Sky
  /** The song that's playing, if it's on this album, which a constellation marks. */
  playing?: number
  /** How bright it is, from 0 to 1. */
  lit?: number
  /** In black and white, as all of its songs were retired. */
  isRetired?: boolean
  className?: string
}) {
  const [failed, setFailed] = useState<string | null>(null)
  return (
    <span
      className={cn(
        'cover block aspect-square overflow-hidden rounded-lg bg-card',
        isRetired && 'retired',
        className,
      )}
      style={{ '--lit': lit.toFixed(2) }}
    >
      {failed === src || missingCovers.has(src) ? (
        <Constellation album={album} sky={sky} playing={playing} />
      ) : (
        <img
          // A new one for each, so the last cover doesn't stay until the next has loaded.
          key={src}
          src={src}
          alt=""
          loading="lazy"
          draggable={false}
          className="block size-full object-cover"
          onError={() => {
            missingCovers.add(src)
            setFailed(src)
          }}
        />
      )}
    </span>
  )
}
