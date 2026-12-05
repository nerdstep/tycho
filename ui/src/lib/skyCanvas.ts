import {
  MOST_ZOOM,
  colors,
  frameOf,
  nearest,
  paintBase,
  paintOver,
  toChart,
  type Colors,
  type View,
} from './paintSky'
import type { Chart } from './sky'
import type { Sky } from './state'

/** How long the opening sweep takes. */
const SWEEP_MS = 1300
/** And the flare of a star that was just charted. */
const FLARE_MS = 1800
/** While only something slow moves, 20 times a second is enough. */
const SLOW_MS = 50
const HOME: View = { zoom: 1, x: 0, y: 0 }

const calm = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches

/** Places in the chart's stars and albums. */
export interface Pointed {
  playing: number | null
  signal: number | null
  hover: number | null
  chosen: number | null
}

/** Keeps the two canvases of the star field drawn, and where they look. */
export class SkyCanvas {
  private base: HTMLCanvasElement | null = null
  private over: HTMLCanvasElement | null = null
  private chart: Chart | null = null
  private sky: Sky | null = null
  private c: Colors | null = null
  private pointed: Pointed = { playing: null, signal: null, hover: null, chosen: null }
  private size = { w: 0, h: 0 }
  private hidden = true
  private view: View = { ...HOME }
  private goal: View = { ...HOME }
  /** Where each star is on screen, as x and y. */
  private places = new Float32Array(0)
  private flares: { star: number; at: number }[] = []
  private opened = 0
  private dirty = true
  private frame = 0
  private timer = 0

  /** The sky, and what's drawn in front of it. */
  attach(base: HTMLCanvasElement | null, over: HTMLCanvasElement | null) {
    Object.assign(this, { base, over, dirty: true })
  }

  show(chart: Chart, sky: Sky, pointed: Pointed, hidden: boolean) {
    if (chart !== this.chart) {
      this.places = new Float32Array(chart.stars.length * 2).fill(Number.NaN)
      this.flares = []
    }
    Object.assign(this, { chart, sky, pointed, hidden, dirty: true })
    this.kick()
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

  /** The star at a point on screen, if any. */
  starAt(x: number, y: number) {
    return nearest(this.places, x, y)
  }

  /** Where a star is on screen, if it's on it. */
  placeOf(star: number) {
    const [x, y] = [this.places[2 * star], this.places[2 * star + 1]]
    return Number.isNaN(x) ? null : { x, y }
  }

  /** Zooms by `factor`, keeping the point under `at` where it is. */
  zoom(factor: number, at?: { x: number; y: number }) {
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
    const g = this.goal
    const { scale } = frameOf(this.size.w, this.size.h, g)
    g.x -= dx / scale
    g.y -= dy / scale
    this.keepNear()
    if (now) Object.assign(this.view, g)
    this.dirty = true
    this.kick()
  }

  home() {
    Object.assign(this.goal, HOME)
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

  /** Draws on the next frame. Something that moves slowly may be waiting, but not this. */
  kick = () => {
    clearTimeout(this.timer)
    this.timer = 0
    if (!this.frame) this.frame = requestAnimationFrame(this.draw)
  }

  private draw = (now: number) => {
    this.frame = 0
    const { base, over, chart, sky } = this
    const { w, h } = this.size
    if (this.hidden || document.hidden || w === 0 || !base || !over || !chart || !sky) return
    const c = (this.c ??= colors())

    // Eases toward where it's going.
    const [v, g] = [this.view, this.goal]
    const isMoving =
      Math.abs(g.zoom / v.zoom - 1) > 0.002 || Math.hypot(g.x - v.x, g.y - v.y) * v.zoom > 0.0004
    if (isMoving) {
      v.zoom += (g.zoom - v.zoom) * 0.28
      v.x += (g.x - v.x) * 0.28
      v.y += (g.y - v.y) * 0.28
    } else {
      Object.assign(v, g)
    }

    this.opened ||= now
    const swept = calm() ? 1 : Math.min(1, (now - this.opened) / SWEEP_MS)
    const reveal = 1 - (1 - swept) ** 3
    const dpr = window.devicePixelRatio || 1
    for (const canvas of [base, over]) {
      if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
        canvas.width = Math.round(w * dpr)
        canvas.height = Math.round(h * dpr)
        this.dirty = true
      }
    }
    const f = frameOf(w, h, v)
    const { playing, signal } = this.pointed
    const named = [playing === null ? null : chart.stars[playing].album, signal]
    const scene = { chart, sky, c, named }
    const context = (canvas: HTMLCanvasElement) => {
      const ctx = canvas.getContext('2d')
      ctx?.setTransform(dpr, 0, 0, dpr, 0, 0)
      return ctx
    }
    if (this.dirty || isMoving || reveal < 1) {
      const ctx = context(base)
      if (ctx) paintBase(ctx, f, scene, reveal, this.places)
      this.dirty = false
    }
    this.flares = this.flares.filter((flare) => now - flare.at < FLARE_MS)
    const ctx = context(over)
    if (ctx) paintOver(ctx, f, scene, { ...this.pointed, flares: this.flares, reveal }, now)

    if (isMoving || reveal < 1 || this.flares.length > 0) {
      this.kick()
    } else if ((playing !== null || signal !== null) && !calm()) {
      this.timer = window.setTimeout(this.kick, SLOW_MS)
    }
  }
}
