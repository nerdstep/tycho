import { expect, test } from 'bun:test'

import type { Album, Song } from '@/api'

import { inSky, isResting, playFrom, toPlay } from './verdicts'

const song = (id: number, retired = false, restingUntil: number | null = null): Song => ({
  id,
  track: id,
  title: '',
  artist: '',
  disc: null,
  number: null,
  durationMs: 1000,
  heardAt: null,
  restingUntil,
  retired,
})

const album = (songs: Song[]): Album => ({
  id: songs[0].id,
  title: '',
  artist: '',
  artistKey: '',
  year: null,
  region: 'other',
  songs,
})

test('a rest runs out', () => {
  expect(isResting(song(1, false, 100), 99)).toBe(true)
  expect(isResting(song(1, false, 100), 100)).toBe(false)
  expect(isResting(song(1), 0)).toBe(false)
})

test('playing an album skips what was retired', () => {
  const songs = [song(1), song(2, true), song(3, false, 100)]
  expect(toPlay(songs)).toEqual([1, 3])
  // Unless that's all of it.
  expect(toPlay([song(1, true), song(2, true)])).toEqual([1, 2])
})

test('a retired song that was picked still plays', () => {
  const songs = [song(1), song(2, true), song(3), song(4, true)]
  expect(playFrom(songs, 1)).toEqual([2, 3])
  expect(playFrom(songs, 0)).toEqual([1, 3])
})

test('retired songs leave the star field', () => {
  const kept = album([song(1), song(2)])
  expect(inSky(kept)).toBe(kept)
  expect(inSky(album([song(1, true), song(2)]))?.songs.map((s) => s.id)).toEqual([2])
  expect(inSky(album([song(1, true)]))).toBeNull()
})
