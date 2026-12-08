import type { Levels } from '@/api'

import {
  MOST_TILT,
  MOST_ZOOM,
  GALAXY,
  colors,
  frameOf,
  nearest,
  paintBack,
  paintFront,
  paintOver,
  placeStars,
  toChart,
  type Colors,
  type Frame,
  type View,
} from './paintSky'
import type { Chart } from './sky'
import { StarLayer } from './skyGl'
import type { Sky } from './state'

/** How long the opening sweep takes. */
const SWEEP_MS = 1300
/** And when switching back to it, so it doesn't keep anyone waiting. */
const QUICK_SWEEP_MS = 800
/** How long its beam takes to fade once it's round. */
const AFTERGLOW_MS = 600
/** And the flare of a star that was just charted. */
const FLARE_MS = 1800
/** A sonar pulse goes out from the core every so often while music is looked for, taking this
 * long to reach the rim. */
const PULSE_MS = 2400
const TRAVEL_MS = 1900
/** A scan that has just ended may still bring new music, a moment later. */
const SETTLE_MS = 700

/** How long a galaxy waits after being touched before it drifts round on its own. */
const DRIFT_AFTER_MS = 4000
/** While it drifts, 30 times a second is smooth enough, as it moves so slowly. */
const DRIFT_MS = 33
/** How fast it drifts, in radians a millisecond: once round in about two and a half minutes. */
const DRIFT = 0.00004
/** While only something slow moves, 20 times a second is enough. */
const SLOW_MS = 50
const HOME: View = { zoom: 1, x: 0, y: 0, tilt: 0, turn: 0 }

/** While only the spectrum moves, 30 times a second, and 60 while the playing star swells, as it
 * moves farther. */
const SOUND_FRAME_MS = 33
const SWELL_FRAME_MS = 16
/** The bands of the spectrum the playing star swells with: from the top of the ring round to two
 * o'clock, up to about 350 Hz, where a kick and the body of a snare are. */
const PUNCH_BANDS = 12
/** The star swells when they jump above how loud they've been over about this long, so a held
 * note doesn't keep it swollen. A jump is the mean of the three biggest, so one band flickering
 * doesn't swell it. */
const USUAL_MS = 150
const JUMPS = 3
/** Jumps smaller than this are left out, and the rest swell it this much. */
const SMALLEST_JUMP = 0.06
const PUNCH = 2.6
/** A swell already under way is only started again by one this much bigger, so it settles
 * smoothly through the small hits between big ones. */
const BIGGER = 0.15
/** A swell takes about this long to grow, and this long to settle. */
const SWELL_MS = 30
const PUNCH_MS = 120
/** What's drawn shows about a frame later, so the spectrum is drawn that much early. */
const SHOWN_AFTER_MS = 16
/** A band of the spectrum rises at once, and falls back over about this long. */
const FALL_MS = 110
/** The top of each band stays this long, then falls this much of the way down a millisecond. */
const HOLD_MS = 350
const PEAK_FALL = 0.0012
/** A spectrum this old with nothing after it means nothing more is coming, as after a pause. */
const STALE_MS = 80

/** Whether the system asks for less motion. */
export const calm = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches

/** Places in the chart's stars and albums. */
export interface Pointed {
  playing: number | null
  signal: number | null
  hover: number | null
  chosen: number | null
  /** The star the album was picked by. */
  picked: number | null
  /** The artist whose albums are lit, by their key. */
  artist: string | null
}

/** Keeps the two canvases of the star field drawn, and where they look. */
export class SkyCanvas {
  private back: HTMLCanvasElement | null = null
  private stars: StarLayer | null = null
  private front: HTMLCanvasElement | null = null
  private over: HTMLCanvasElement | null = null
  /** The last frame drawn, for finding stars under the mouse, and whether they were found for it. */
  private drawn: Frame | null = null
  private placed = false
  private chart: Chart | null = null
  private sky: Sky | null = null
  private c: Colors | null = null
  private pointed: Pointed = {
    playing: null,
    signal: null,
    hover: null,
    chosen: null,
    picked: null,
    artist: null,
  }
  private size = { w: 0, h: 0 }
  private hidden = true
  private view: View = { ...HOME }
  private goal: View = { ...HOME }
  /** Where each star is on screen, as x and y. */
  private places = new Float32Array(0)
  private flares: { star: number; at: number }[] = []
  /** The spectrum of what's playing, as it comes, and as it shows: rising and falling, and the
   * top of each band lately, and when that was. */
  private sounds: { at: number; bands: number[] }[] = []
  private levels = new Float32Array(0)
  private peaks = new Float32Array(0)
  private peaked = new Float64Array(0)
  private heard = 0
  /** How loud each of those bands has been lately, the last jump above that, and when it was
   * heard. */
  private usual = new Float32Array(PUNCH_BANDS)
  private punch = 0
  private punched = 0
  /** How swollen the playing star is drawn, growing toward the punch, and when it was drawn. */
  private swell = 0
  private swelled = 0
  private opened = 0
  private dirty = true
  private frame = 0
  private timer = 0
  /** When it was last moved by someone, and last drawn. */
  private touched = 0
  /** How long the sweep takes this time. */
  private sweep = SWEEP_MS
  /**
   * The sonar, while someone's asked for music to be looked for: when it started, the tracks known
   * then, when the library last changed during it, and the last pulse that went out.
   */
  private sonar: {
    start: number
    known: Set<number>
    changed: number | null
    pulse: number
  } | null = null
  private scanning = false
  private scanned = 0
  /** Which stars wait for the sonar, as new music it found. */
  private waiting: boolean[] | null = null
  private last = 0

  /** The layers, from the back: lines, stars, names, and what moves on its own. */
  attach(canvases: (HTMLCanvasElement | null)[], onFail: (why: string) => void) {
    const [back, stars, front, over] = canvases
    try {
      this.stars = stars ? new StarLayer(stars) : null
    } catch (e) {
      // The rest of the window still works.
      onFail(String(e))
      this.stars = null
    }
    Object.assign(this, { back, front, over, dirty: true })
  }

  show(chart: Chart, sky: Sky, pointed: Pointed, hidden: boolean) {
    if (chart !== this.chart) {
      this.places = new Float32Array(chart.stars.length * 2).fill(Number.NaN)
      this.flares = []
      // New music found while the sonar's out waits for a pulse to reach it.
      if (this.sonar) {
        this.sonar.changed = performance.now()
        const { known } = this.sonar
        this.waiting = chart.stars.map((star) => !known.has(star.track))
      }
    }
    // The drift waits a while after the mouse leaves a star or an album is put away, too.
    if (this.pointed.hover !== null || this.pointed.chosen !== null || this.pointed.artist !== null)
      this.touched = performance.now()
    Object.assign(this, { chart, sky, pointed, hidden, dirty: true })
    this.kick()
  }

  /**
   * Someone asked for music to be looked for: a sonar goes out, at least once. When `fresh`, the
   * star field has only just appeared with the music that was found.
   */
  ping(fresh = false) {
    if (calm() || !this.chart) return
    const now = performance.now()
    if (fresh) {
      // The whole sky is new: it comes in with the first ring, instead of the opening sweep.
      this.sonar = { start: now, known: new Set(), changed: now, pulse: 0 }
      this.waiting = this.chart.stars.map(() => true)
      this.opened = now - SWEEP_MS - AFTERGLOW_MS
    } else {
      const known = new Set(this.chart.stars.map((star) => star.track))
      this.sonar = { start: now, known, changed: null, pulse: 0 }
    }
    this.scanned = now
    this.dirty = true
    this.kick()
  }

  /** Sweeps the sky again, quickly, after someone switched back to it. Not the first time. */
  sweepAgain() {
    if (!this.opened || this.sonar) return
    this.opened = 0
    this.sweep = QUICK_SWEEP_MS
    this.kick()
  }

  /** Whether music is being looked for, so the sonar keeps going. */
  scan(running: boolean) {
    if (this.scanning && !running) this.scanned = performance.now()
    this.scanning = running
  }

  /**
   * How far out the sonar is now, and how far new stars are uncovered, or null once it's done. A
   * new pulse only goes out while the scan runs, or to bring in what it found.
   */
  private ringAt(now: number) {
    const sonar = this.sonar
    if (!sonar) return null
    const pulse = Math.floor((now - sonar.start) / PULSE_MS)
    const started = sonar.start + pulse * PULSE_MS
    if (pulse > sonar.pulse) {
      // What the last ring brought in is known now, and stays when the library changes again.
      const before = started - PULSE_MS
      if (sonar.changed !== null && before >= sonar.changed && this.chart) {
        sonar.known = new Set(this.chart.stars.map((star) => star.track))
        sonar.changed = null
        this.waiting = null
        this.dirty = true
      }
      const found = sonar.changed !== null && sonar.changed > before
      const busy = this.scanning || now - this.scanned < SETTLE_MS
      if (!busy && !found) {
        this.sonar = null
        this.waiting = null
        this.dirty = true
        return null
      }
      sonar.pulse = pulse
    }
    const t = (now - started) / TRAVEL_MS
    const radius = t < 1 ? (1 - (1 - t) ** 2) * 1.12 : null
    // New stars appear with the first pulse that went out after they were found.
    const uncovered = sonar.changed !== null && started >= sonar.changed ? (radius ?? 9) : 0
    return { radius, uncovered }
  }

  resize(w: number, h: number) {
    this.size = { w, h }
    this.dirty = true
    this.kick()
  }

  /** After the fonts have loaded, for example. */
  redraw() {
    this.dirty = true
    this.kick()
  }

  flare(star: number) {
    this.flares.push({ star, at: performance.now() })
    this.kick()
  }

  /** Where the stars are on screen, worked out only when someone points at one. */
  private findStars() {
    if (!this.placed && this.drawn && this.chart && this.sky) {
      placeStars(
        this.drawn,
        { chart: this.chart, sky: this.sky, c: this.c ?? colors() },
        this.places,
      )
      this.placed = true
    }
    return this.places
  }

  /** The star at a point on screen, if any. */
  starAt(x: number, y: number) {
    return nearest(this.findStars(), x, y)
  }

  /** Where a star is on screen, if it's on it. */
  placeOf(star: number) {
    const places = this.findStars()
    const [x, y] = [places[2 * star], places[2 * star + 1]]
    return Number.isNaN(x) ? null : { x, y }
  }

  /** Zooms by `factor`, keeping the point under `at` where it is. */
  zoom(factor: number, at?: { x: number; y: number }) {
    this.touched = performance.now()
    const { w, h } = this.size
    const point = at ?? { x: w / 2, y: h / 2 }
    const g = this.goal
    const before = toChart(frameOf(w, h, g), point.x, point.y)
    g.zoom = Math.min(MOST_ZOOM, Math.max(1, g.zoom * factor))
    const after = toChart(frameOf(w, h, g), point.x, point.y)
    g.x += before.x - after.x
    g.y += before.y - after.y
    this.keepNear()
    this.kick()
  }

  /** Moves by pixels. With `now`, straight away, so it stays under the mouse. */
  pan(dx: number, dy: number, now = false) {
    this.touched = performance.now()
    const { w, h } = this.size
    const g = this.goal
    // The point of the chart under the middle goes where the mouse took it, at any angle.
    const f = frameOf(w, h, g)
    const [from, to] = [toChart(f, f.cx, f.cy), toChart(f, f.cx + dx, f.cy + dy)]
    g.x -= to.x - from.x
    g.y -= to.y - from.y
    this.keepNear()
    if (now) Object.assign(this.view, g)
    this.dirty = true
    this.kick()
  }

  /** Turns and tilts the dial by pixels of dragging, straight away. Without `now`, it eases. */
  orbit(dx: number, dy: number, now = true) {
    this.touched = performance.now()
    const g = this.goal
    // As in Google Earth: the near side follows the mouse, dragging up leans it back toward
    // the horizon, and dragging down brings it back to looking straight down.
    g.turn -= dx * 0.006
    g.tilt = Math.min(MOST_TILT, Math.max(0, g.tilt - dy * 0.005))
    if (now) Object.assign(this.view, g)
    this.dirty = true
    this.kick()
  }

  get tilted() {
    return this.goal.tilt > 0.001
  }

  /** Leans the dial back, or brings it back flat and the right way up. */
  tilt(on: boolean) {
    this.touched = performance.now()
    const g = this.goal
    // The short way round.
    const turns = Math.round(this.view.turn / (2 * Math.PI)) * 2 * Math.PI
    this.view.turn -= turns
    g.turn -= turns
    Object.assign(g, on ? { tilt: GALAXY } : { tilt: 0, turn: 0 })
    this.kick()
  }

  /** The whole sky in view, at the same angle. */
  home() {
    Object.assign(this.goal, { ...HOME, tilt: this.goal.tilt, turn: 0 })
    this.kick()
  }

  stop() {
    cancelAnimationFrame(this.frame)
    clearTimeout(this.timer)
    this.frame = 0
    this.timer = 0
  }

  /** Not so far away that the sky is lost. */
  private keepNear() {
    const far = Math.hypot(this.goal.x, this.goal.y)
    if (far > 1.1) {
      this.goal.x *= 1.1 / far
      this.goal.y *= 1.1 / far
    }
  }

  /** The spectrum of what's playing, about to be heard. */
  hear(levels: Levels[]) {
    const now = performance.now()
    for (const { bands, inMs } of levels) {
      this.sounds.push({ at: now + Math.max(0, inMs - SHOWN_AFTER_MS), bands })
    }
    // Drawn already, unless nothing was moving.
    if (!this.timer && !this.frame) this.kick()
  }

  /** Brings the spectrum up to `now`, and says how much of it shows. */
  private listen(now: number) {
    const sounds = this.sounds
    // Each measurement heard since the last frame counts for the punch, so none is missed.
    for (const sound of sounds) {
      if (sound.at > now) break
      if (sound.at <= this.punched) continue
      this.hit(sound)
    }
    while (sounds.length > 1 && sounds[1].at <= now) sounds.shift()
    const latest = sounds[0]?.at <= now ? sounds[0] : null
    if (latest && now - latest.at > STALE_MS) sounds.shift()
    const bands = latest && now - latest.at <= STALE_MS ? latest.bands : null
    const n = bands?.length ?? this.levels.length
    if (this.levels.length !== n) {
      this.levels = new Float32Array(n)
      this.peaks = new Float32Array(n)
      this.peaked = new Float64Array(n)
    }
    const since = Math.min(100, now - (this.heard || now))
    this.heard = now
    const falls = 1 - Math.exp(-since / FALL_MS)
    let most = 0
    for (let i = 0; i < n; i++) {
      const to = bands ? bands[i] / 255 : 0
      const level = to >= this.levels[i] ? to : this.levels[i] + (to - this.levels[i]) * falls
      this.levels[i] = level
      if (level >= this.peaks[i]) {
        this.peaks[i] = level
        this.peaked[i] = now
      } else if (now - this.peaked[i] > HOLD_MS) {
        this.peaks[i] = Math.max(level, this.peaks[i] - since * PEAK_FALL)
      }
      most = Math.max(most, this.peaks[i])
    }
    return most
  }

  /** A jump in the low bands above how loud they've been lately, which swells the playing star. */
  private hit({ at, bands }: { at: number; bands: number[] }) {
    const since = Math.min(100, at - (this.punched || at))
    const follows = 1 - Math.exp(-since / USUAL_MS)
    const jumps: number[] = []
    for (let i = 0; i < PUNCH_BANDS; i++) {
      const level = (bands[i] ?? 0) / 255
      jumps.push(level - this.usual[i])
      this.usual[i] += (level - this.usual[i]) * follows
    }
    jumps.sort((a, b) => b - a)
    const jump = jumps.slice(0, JUMPS).reduce((sum, each) => sum + each, 0) / JUMPS
    const hit = Math.min(1, Math.max(0, jump - SMALLEST_JUMP) * PUNCH)
    this.punch *= Math.exp(-since / PUNCH_MS)
    if (hit > this.punch + BIGGER) this.punch = hit
    this.punched = at
  }

  /** How swollen the playing star is now, from 0 to 1: growing quickly toward the punch, and
   * settling with it. */
  private swellAt(now: number) {
    const punch = this.punch * Math.exp(-Math.max(0, now - this.punched) / PUNCH_MS)
    const since = Math.min(100, now - (this.swelled || now))
    this.swelled = now
    this.swell =
      punch > this.swell
        ? this.swell + (punch - this.swell) * (1 - Math.exp(-since / SWELL_MS))
        : punch
    return this.swell
  }

  /** Draws on the next frame. Something that moves slowly may be waiting, but not this. */
  kick = () => {
    clearTimeout(this.timer)
    this.timer = 0
    if (!this.frame) this.frame = requestAnimationFrame(this.draw)
  }

  private draw = (now: number) => {
    this.frame = 0
    const { back, stars, front, over, chart, sky } = this
    const { w, h } = this.size
    const ready = back && stars && front && over && chart && sky
    if (this.hidden || document.hidden || w === 0 || !ready) return
    const c = (this.c ??= colors())

    // Eases toward where it's going.
    const [v, g] = [this.view, this.goal]
    // A galaxy left alone drifts round, but not while someone points at a star or has an album
    // picked, so it doesn't slide away from them.
    if (this.pointed.hover !== null || this.pointed.chosen !== null || this.pointed.artist !== null)
      this.touched = now
    const idle = now - this.touched
    const drifting = g.tilt > 0.3 && idle > DRIFT_AFTER_MS && !calm()
    if (drifting) {
      const turn = Math.min(60, now - (this.last || now)) * DRIFT
      g.turn += turn
      v.turn += turn
      this.dirty = true
    }
    this.last = now
    const isMoving =
      Math.abs(g.zoom / v.zoom - 1) > 0.002 ||
      Math.hypot(g.x - v.x, g.y - v.y) * v.zoom > 0.0004 ||
      Math.abs(g.tilt - v.tilt) > 0.001 ||
      Math.abs(g.turn - v.turn) > 0.001
    if (isMoving) {
      v.zoom += (g.zoom - v.zoom) * 0.28
      v.x += (g.x - v.x) * 0.28
      v.y += (g.y - v.y) * 0.28
      // Leaning back is slower, so the stars can be seen rising.
      v.tilt += (g.tilt - v.tilt) * 0.12
      v.turn += (g.turn - v.turn) * 0.12
    } else {
      Object.assign(v, g)
    }

    this.opened ||= now
    const swept = calm() ? 1 : Math.min(1, (now - this.opened) / this.sweep)
    const reveal = 1 - (1 - swept) ** 3
    const afterglow =
      swept < 1 || calm() ? 0 : Math.max(0, 1 - (now - this.opened - this.sweep) / AFTERGLOW_MS)
    const dpr = window.devicePixelRatio || 1
    for (const canvas of [back, stars.canvas, front, over]) {
      if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
        canvas.width = Math.round(w * dpr)
        canvas.height = Math.round(h * dpr)
        this.dirty = true
      }
    }
    const f = frameOf(w, h, v)
    const { playing, signal } = this.pointed
    const named = [playing === null ? null : chart.stars[playing].album, signal]
    const scene = { chart, sky, c, named, quiet: this.pointed.artist !== null }
    const context = (canvas: HTMLCanvasElement) => {
      const ctx = canvas.getContext('2d')
      ctx?.setTransform(dpr, 0, 0, dpr, 0, 0)
      return ctx
    }
    const sonar = this.ringAt(now)
    if (this.dirty || isMoving || reveal < 1 || sonar) {
      const [behind, inFront] = [context(back), context(front)]
      if (behind) paintBack(behind, f, scene, reveal)
      stars.show(chart, sky, this.waiting)
      stars.draw(f, c, reveal, dpr, sonar)
      if (inFront) paintFront(inFront, f, scene, reveal)
      this.drawn = f
      this.placed = false
      this.dirty = false
    }
    this.flares = this.flares.filter((flare) => now - flare.at < FLARE_MS)
    const sounding = playing !== null && this.listen(now) > 0.005
    const spectrum = sounding ? { levels: this.levels, peaks: this.peaks } : null
    // The playing star swells when the kick or snare hits, and settles while a note is held.
    const bass = sounding ? this.swellAt(now) : 0
    const ctx = context(over)
    const ring = sonar?.radius ?? null
    const marks = {
      ...this.pointed,
      flares: this.flares,
      reveal,
      afterglow,
      ring,
      bass,
      spectrum,
    }
    if (ctx) paintOver(ctx, f, scene, marks, now)

    if (isMoving || reveal < 1 || afterglow > 0 || this.flares.length > 0 || sonar) {
      this.kick()
    } else if (sounding || drifting) {
      const every = bass > 0.02 ? SWELL_FRAME_MS : sounding ? SOUND_FRAME_MS : DRIFT_MS
      this.timer = window.setTimeout(this.kick, every)
    } else if ((playing !== null || signal !== null) && !calm()) {
      this.timer = window.setTimeout(this.kick, SLOW_MS)
    } else if (g.tilt > 0.3 && !calm()) {
      // Nothing moves now, but the galaxy will start to drift, and needs waking for that.
      this.timer = window.setTimeout(this.kick, Math.max(0, DRIFT_AFTER_MS - idle) + 20)
    }
  }
}
