import type { Album, Song } from '@/api'

export const isResting = (song: Song, now: number) =>
  song.restingUntil !== null && now < song.restingUntil

/**
 * What plays when all of these are played: those that weren't retired, unless that's none of
 * them. Then someone picked them anyway.
 */
export function toPlay(songs: Song[]) {
  const kept = songs.filter((song) => !song.retired)
  return (kept.length > 0 ? kept : songs).map((song) => song.id)
}

/** What plays when a song in a list is picked: that one, and the rest of the list after it. */
export const playFrom = (songs: Song[], at: number) => [
  songs[at].id,
  ...songs
    .slice(at + 1)
    .filter((song) => !song.retired)
    .map((song) => song.id),
]

/** The album as the star field shows it, without retired songs. Null if they all were. */
export function inSky(album: Album): Album | null {
  if (!album.songs.some((song) => song.retired)) return album
  const songs = album.songs.filter((song) => !song.retired)
  return songs.length > 0 ? { ...album, songs } : null
}
