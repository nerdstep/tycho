import { describe, expect, test } from 'bun:test'

import type { Album } from '@/api'

import { ago, albumBrightness, brightness, constellation, isFading } from './stars'

const NOW = new Date(2026, 11, 4, 15).getTime()
const daysAgo = (days: number) => NOW - days * 24 * 60 * 60 * 1000

/** With tracks 1, 2 and so on. */
const album = (songs: number): Album => ({
  id: 1,
  title: '',
  artist: '',
  artistKey: '',
  year: null,
  region: 'other',
  songs: Array.from({ length: songs }, (_, i) => ({
    id: i + 1,
    track: i + 1,
    title: '',
    artist: '',
    disc: null,
    number: i + 1,
    durationMs: 1000,
    heardAt: null,
    restingUntil: null,
    retired: false,
  })),
})

test('a star fades, but never to uncharted', () => {
  expect(brightness(undefined, NOW)).toBe(0)
  expect(brightness(NOW, NOW)).toBe(1)
  expect(brightness(daysAgo(30), NOW)).toBeLessThan(brightness(daysAgo(10), NOW))
  expect(brightness(daysAgo(10_000), NOW)).toBeCloseTo(0.35)
  // The clock was wrong.
  expect(brightness(NOW + 1000, NOW)).toBe(1)
})

test('an album lights up with its stars', () => {
  expect(albumBrightness(album(4), new Map(), NOW)).toBe(0)
  const some = albumBrightness(album(4), new Map([[1, NOW]]), NOW)
  expect(some).toBeGreaterThan(0.25)
  expect(some).toBeLessThan(1)
  const all = new Map([1, 2, 3, 4].map((track) => [track, NOW]))
  expect(albumBrightness(album(4), all, NOW)).toBe(1)
  expect(albumBrightness(album(0), new Map(), NOW)).toBe(0)
})

test('an album fades once its latest play is a month ago', () => {
  expect(isFading(album(2), new Map(), NOW)).toBe(false)
  expect(isFading(album(2), new Map([[1, daysAgo(40)]]), NOW)).toBe(true)
  const heard = new Map([
    [1, daysAgo(40)],
    [2, daysAgo(3)],
  ])
  expect(isFading(album(2), heard, NOW)).toBe(false)
})

test('how long ago goes by the calendar', () => {
  expect(ago(NOW, NOW)).toBe('Today')
  // Yesterday evening is less than a day ago.
  expect(ago(new Date(2026, 11, 3, 23).getTime(), NOW)).toBe('Yesterday')
  expect(ago(daysAgo(5), NOW)).toBe('5 days ago')
  expect(ago(daysAgo(21), NOW)).toBe('3 weeks ago')
  expect(ago(daysAgo(91), NOW)).toBe('3 months ago')
  expect(ago(daysAgo(800), NOW)).toBe('2 years ago')
})

describe('constellations', () => {
  test('stay the same', () => {
    expect(constellation(7, 12)).toEqual(constellation(7, 12))
    expect(constellation(7, 12)).not.toEqual(constellation(8, 12))
  })

  test('connect all of their stars', () => {
    for (const count of [1, 2, 15]) {
      const { stars, lines } = constellation(3, count)
      expect(stars).toHaveLength(count)
      expect(lines).toHaveLength(count - 1)
      expect(new Set([0, ...lines.map(([, to]) => to)]).size).toBe(count)
    }
  })
})
