import { describe, expect, test } from 'bun:test'

import { frameOf, project, toChart, twist } from './paintSky'

describe('looking at the star field', () => {
  test('finds the point under the mouse at any angle, galaxy or not', () => {
    for (const [tilt, turn] of [
      [0, 0],
      [0.95, 0],
      [1.15, 2.4],
    ]) {
      const f = frameOf(900, 700, { zoom: 3, x: 0.2, y: -0.3, tilt, turn })
      for (const [x, y] of [
        [0.1, -0.2],
        [0.35, -0.4],
        [0.25, -0.15],
      ]) {
        const at = project(f, x, y)
        const back = toChart(f, at.x, at.y)
        // As wound into the arms of the galaxy, if it is one.
        const [wx, wy] = twist(f, x, y)
        expect(back.x).toBeCloseTo(wx, 9)
        expect(back.y).toBeCloseTo(wy, 9)
      }
    }
  })

  test('is a plain chart when flat', () => {
    const f = frameOf(900, 700, { zoom: 2, x: 0, y: 0, tilt: 0, turn: 0 })
    const middle = project(f, 0, 0)
    const right = project(f, 0.5, 0)
    expect(right.x - middle.x).toBeCloseTo(0.5 * f.scale, 9)
    expect(right.y).toBeCloseTo(middle.y, 9)
    expect(f.lift).toBe(0)
    expect(twist(f, 0.5, 0)).toEqual([0.5, 0])
  })
})
