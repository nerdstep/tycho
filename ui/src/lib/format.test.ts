import { expect, test } from 'bun:test'

import { bytes, clock, count, span } from './format'

test('clocks', () => {
  expect(clock(0)).toBe('0:00')
  expect(clock(185_900)).toBe('3:05')
  expect(clock(3_723_000)).toBe('1:02:03')
  expect(clock(-1)).toBe('0:00')
})

test('spans', () => {
  expect(span(44 * 60_000)).toBe('44 min')
  expect(span(59.6 * 60_000)).toBe('1 h 0 min')
  expect(span(125 * 60_000)).toBe('2 h 5 min')
})

test('counts', () => {
  expect(count(1, 'track')).toBe('1 track')
  expect(count(1200, 'album')).toBe('1,200 albums')
})

test('bytes', () => {
  expect(bytes(512)).toBe('512 bytes')
  expect(bytes(485_123)).toBe('485 KB')
  expect(bytes(5_812_000)).toBe('5.8 MB')
  expect(bytes(-8_065)).toBe('8.1 KB')
})
