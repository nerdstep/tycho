import { describe, expect, test } from 'bun:test'

import type { Album } from '@/api'

import { HUB, chart, type Region } from './sky'

let next = 1

/** An album with songs whose tracks are given. */
function album(artist: string, year: number | null, region: Region, tracks: number[]): Album {
  const id = next++
  return {
    id,
    title: `Album ${id}`,
    artist,
    artistKey: artist.toLowerCase(),
    year,
    region,
    songs: tracks.map((track) => ({
      id: track * 10,
      track,
      title: '',
      artist,
      disc: null,
      number: null,
      durationMs: 200_000,
      heardAt: null,
      restingUntil: null,
      retired: false,
    })),
  }
}

const out = ({ x, y }: { x: number; y: number }) => Math.hypot(x, y)
/** Clockwise from the top. */
const angle = ({ x, y }: { x: number; y: number }) =>
  (Math.atan2(x, -y) + 2 * Math.PI) % (2 * Math.PI)

describe('the star field', () => {
  test('has a star for each track, and copies share one', () => {
    const sky = chart([album('A', 2000, 'rock', [1, 2, 3]), album('B', 2001, 'rock', [3, 4])])
    expect(sky.stars.map((star) => star.track)).toEqual([1, 2, 3, 4])
    expect(sky.albums.map((placed) => placed.count)).toEqual([3, 1])
  })

  test('puts older music nearer the middle', () => {
    const sky = chart([album('A', 1975, 'rock', [1]), album('A', 2015, 'rock', [2])])
    const [old, young] = sky.albums
    expect(out(old)).toBeLessThan(out(young))
    expect(out(young)).toBeLessThan(1)
    expect(sky.rings.map((ring) => ring.year)).toEqual([1970, 1980, 1990, 2000, 2010, 2020])
  })

  test('puts albums without a year in the hub', () => {
    const sky = chart([album('A', null, 'rock', [1]), album('A', 2000, 'rock', [2])])
    expect(out(sky.albums[0])).toBeLessThan(HUB)
    expect(out(sky.albums[1])).toBeGreaterThan(HUB)
  })

  test('keeps each region in its own part of the circle', () => {
    const sky = chart([
      album('A', 2000, 'metal', [1, 2]),
      album('B', 2000, 'rock', [3, 4, 5, 6, 7, 8]),
      album('C', 2000, 'other', [9]),
    ])
    expect(sky.wedges.map((wedge) => wedge.region)).toEqual(['rock', 'metal', 'other'])
    for (const wedge of sky.wedges) {
      for (const placed of sky.albums.filter((each) => each.album.region === wedge.region)) {
        expect(angle(placed)).toBeGreaterThan(wedge.from)
        expect(angle(placed)).toBeLessThan(wedge.to)
      }
    }
    // Bigger, but not in proportion, and never too small.
    const [rock, metal, other] = sky.wedges.map((wedge) => wedge.to - wedge.from)
    expect(rock).toBeGreaterThan(metal)
    expect(rock).toBeLessThan(metal * 3)
    expect(other).toBeGreaterThanOrEqual((6 * Math.PI) / 180 - 1e-9)
  })

  test('lines up an artist’s albums', () => {
    const sky = chart([
      album('Aa', 1990, 'rock', [1]),
      album('Zz', 1990, 'rock', [2]),
      album('Aa', 2010, 'rock', [3]),
    ])
    const [a1, a2, z] = sky.albums
    expect([a1, a2, z].map((each) => each.album.artist)).toEqual(['Aa', 'Aa', 'Zz'])
    expect(Math.abs(angle(a1) - angle(a2))).toBeLessThan(Math.abs(angle(a1) - angle(z)))
    expect(sky.wedges[0].artists.map((artist) => artist.key)).toEqual(['aa', 'zz'])
  })

  test('is the same every time', () => {
    const albums = [album('A', 1999, 'punk', [1, 2, 3, 4]), album('B', null, 'soul', [5])]
    expect(chart(albums)).toEqual(chart(albums))
  })
})
