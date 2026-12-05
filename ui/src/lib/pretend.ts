import type { Chart } from './sky'
import { random } from './stars'
import type { Sky } from './state'

const DAY_MS = 24 * 60 * 60 * 1000

/**
 * A prototype's stand-in for months of listening, to see what the star field becomes: about a
 * third of the albums heard, mostly in part, some lately and most a while ago. It's only on
 * screen and never saved. What was really heard stays as it is.
 */
export function pretend(chart: Chart, sky: Sky): Sky {
  const heard = new Map<number, number>()
  for (const placed of chart.albums) {
    const next = random(placed.album.id * 7 + 3)
    if (next() > 0.35) continue
    // Most of it long ago, some of it in the last few weeks.
    const daysAgo = -Math.log(1 - next() * 0.995) * 55
    const share = 0.3 + next() * 0.7
    for (let i = placed.first; i < placed.first + placed.count; i++) {
      if (next() > share) continue
      heard.set(chart.stars[i].track, sky.now - (daysAgo + next() * 6) * DAY_MS)
    }
  }
  for (const [track, at] of sky.heard) heard.set(track, at)
  return { heard, now: sky.now }
}
