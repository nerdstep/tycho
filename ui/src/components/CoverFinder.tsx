import { Button } from '@nerdstep/medina/ui/button'
import { Check, Globe, LoaderCircle } from 'lucide-react'
import { useCallback, useEffect, useRef, useState } from 'react'

import { api, type Album, type CoversView, type Site, type Size } from '@/api'
import { coversChanged, largeCover, offeredCover } from '@/lib/covers'
import { cn } from '@/lib/utils'

/** What each site is called. */
const SITES: Record<Site, string> = { musicBrainz: 'MusicBrainz', discogs: 'Discogs' }

const sized = ({ width, height }: Size) => `${width} × ${height}`

/** "MusicBrainz and Discogs". */
const named = (sites: Site[]) => sites.map((site) => SITES[site]).join(' and ')

/**
 * The covers the sites have for an album, next to its own, with how large each is, to pick a
 * larger one. Nothing is looked up until looking things up is allowed, and the one picked is
 * kept in Tycho until it's applied in Tidy up.
 */
export function CoverFinder({
  album,
  hasCover = true,
  lookups,
  onAllow,
  onClose,
}: {
  album: Album
  /** Whether it has one now, so a new one is a larger one. */
  hasCover?: boolean
  /** Whether looking things up online is allowed. */
  lookups: boolean
  /** Allows it, after the yes below. */
  onAllow: () => Promise<void>
  onClose: () => void
}) {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    dialog.current?.showModal()
  }, [])
  const [found, setFound] = useState<CoversView | null>(null)
  const [failed, setFailed] = useState<string | null>(null)
  const [isAsking, setAsking] = useState(false)
  const [isPicking, setPicking] = useState(false)

  const find = useCallback(async () => {
    setAsking(true)
    setFailed(null)
    try {
      setFound(await api.findCovers(album.id))
    } catch (e) {
      setFailed(String(e))
    } finally {
      setAsking(false)
    }
  }, [album.id])
  // Once allowed, it's looked for as it opens.
  const asked = useRef(false)
  useEffect(() => {
    if (asked.current || !lookups) return
    asked.current = true
    void find()
  }, [lookups, find])

  const pick = async (site: Site) => {
    setPicking(true)
    try {
      await api.chooseCover(album.id, site)
      coversChanged()
      onClose()
    } catch (e) {
      setFailed(String(e))
      setPicking(false)
    }
  }

  const yours = found?.yours ?? null
  return (
    <dialog
      ref={dialog}
      aria-labelledby="covers"
      onCancel={onClose}
      onKeyDown={(e) => e.key === 'Escape' && e.stopPropagation()}
      className="m-auto w-[min(92vw,42rem)] rounded-xl border bg-popover p-6 text-foreground shadow-[0_24px_64px_light-dark(rgb(0_0_0/0.18),rgb(0_0_0/0.6))] backdrop:bg-background/70 backdrop:backdrop-blur-[2px]"
    >
      <h2 id="covers" className="text-xl">
        {hasCover ? 'A larger cover' : 'A cover'} for {album.title}
      </h2>

      {!lookups ? (
        <div className="mt-3 space-y-2.5 text-muted-foreground">
          <p>
            Tycho can ask <span className="text-foreground">MusicBrainz</span>’s Cover Art Archive,
            and Discogs if you’ve added it, for this album’s cover. It sends only the album’s and
            the artist’s names.
          </p>
          <p>You can stop it again at any time, in the menu at the top of Tidy up.</p>
        </div>
      ) : isAsking ? (
        <p className="mt-4 flex items-center gap-2 text-data">
          <LoaderCircle className="size-4 animate-spin" />
          Looking for covers…
        </p>
      ) : (
        found && (
          <>
            <ul className="mt-4 grid grid-cols-2 gap-3 wide:grid-cols-3">
              {yours && (
                <li>
                  <Picture src={largeCover(album.songs[0]?.id ?? 0)} label="Yours" size={yours} />
                </li>
              )}
              {found.offers.map((offer) => {
                const isLarger = !yours || offer.width * offer.height > yours.width * yours.height
                return (
                  <li key={offer.site}>
                    <Picture
                      src={offeredCover(album.id, offer.site)}
                      label={SITES[offer.site]}
                      size={offer}
                      note={isLarger ? 'Larger' : 'Not larger'}
                      isGood={isLarger}
                    />
                    <Button
                      size="sm"
                      variant={isLarger ? 'default' : 'outline'}
                      className="mt-2"
                      disabled={isPicking}
                      onClick={() => void pick(offer.site)}
                    >
                      <Check />
                      Use this
                    </Button>
                  </li>
                )
              })}
            </ul>
            {found.offers.length === 0 && (
              <p className="mt-3 text-muted-foreground">
                {named(found.asked)} {found.asked.length === 1 ? 'has' : 'have'} no cover for this
                album.
              </p>
            )}
            {found.offers.length > 0 && (
              <p className="mt-4 text-[13px] text-muted-foreground">
                The one you pick shows in Tycho right away. Applying it in Tidy up writes it into
                the album’s files, and as cover.jpg next to them. One larger than 800 px is made 800
                px first, which adds about 150 KB to each song.
              </p>
            )}
          </>
        )
      )}
      {failed && <p className="mt-3 text-warning">{failed}</p>}

      <div className="mt-5 flex justify-end gap-2">
        <Button variant="ghost" onClick={onClose}>
          {lookups ? 'Close' : 'Not now'}
        </Button>
        {!lookups && (
          <Button
            onClick={() =>
              void onAllow().catch((e: unknown) => {
                setFailed(String(e))
              })
            }
          >
            <Globe />
            Look it up
          </Button>
        )}
        {lookups && failed && !isAsking && (
          <Button variant="outline" onClick={() => void find()}>
            Try again
          </Button>
        )}
      </div>
    </dialog>
  )
}

/** A cover, with whose it is and how large. */
function Picture({
  src,
  label,
  size,
  note,
  isGood = false,
}: {
  src: string
  label: string
  size: Size | null
  note?: string
  isGood?: boolean
}) {
  const [isMissing, setMissing] = useState(false)
  return (
    <figure>
      <div className="aspect-square overflow-hidden rounded-lg border bg-muted">
        {!isMissing && (
          <img
            src={src}
            alt=""
            onError={() => setMissing(true)}
            className="size-full object-contain"
          />
        )}
      </div>
      <figcaption className="mt-1.5 text-[13px]">
        <span className="block font-medium">{label}</span>
        <span className="text-muted-foreground tabular-nums">
          {size ? sized(size) : 'No cover'}
        </span>
        {note && (
          <span className={cn('ml-1.5', isGood ? 'text-data' : 'text-muted-foreground')}>
            {note}
          </span>
        )}
      </figcaption>
    </figure>
  )
}
