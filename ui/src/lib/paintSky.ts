import { HUB, REGIONS, type Chart, type Star } from './sky'
import { brightness, random } from './stars'
import type { Sky } from './state'

// Draws the star field, except the stars themselves, which skyGl.ts draws. From the back: the
// face of the chart, the stars, names and the rim, and in front what moves on its own, like the
// star that's playing. All but the last are drawn again only when something changes or moves.

export interface View {
  zoom: number
  /** The point of the chart in the middle of the canvas. */
  x: number
  y: number
  /** How far the dial leans back, from 0 for looking straight down. */
  tilt: number
  /** How far it's turned, clockwise. */
  turn: number
}

export interface Frame {
  w: number
  h: number
  /** Where the middle of the view is on screen. */
  cx: number
  cy: number
  /** Pixels per unit of the chart. */
  scale: number
  view: View
  /** Whether it's looked at straight down, the right way up. */
  flat: boolean
  /** How much it's a galaxy, from 0 for the flat chart to 1. */
  lift: number
  sinTilt: number
  cosTilt: number
  sinTurn: number
  cosTurn: number
}

export const MOST_ZOOM = 24
/** As far as the dial leans back. */
export const MOST_TILT = 1.5
/** The tilt of the galaxy button, at which it's all galaxy. */
export const GALAXY = 1.05
/** How far the regions wind into arms at the rim, in radians. */
export const TWIST = 2.6
/** How far the halo reaches above and below the middle of the disc, at the rim. */
export const HALO = 0.5
/** How far the eye is from the middle, for perspective. */
export const EYE = 3.2
/** Room around the rim for the names of regions. */
const MARGIN = 1.25
/** Left free at the bottom for the legend, if there's room. */
const LEGEND = 40

export function frameOf(w: number, h: number, view: View): Frame {
  const high = h > 420 ? h - LEGEND : h
  // A tilted dial is lower than it's wide, so it can be bigger.
  const tall = Math.min(high * 1.8, high / (0.15 + 0.85 * Math.cos(view.tilt)))
  const scale = (Math.min(w, tall) / 2 / MARGIN) * view.zoom
  const flat = view.tilt < 0.001 && Math.abs(view.turn) < 0.001
  return {
    w,
    h,
    view,
    scale,
    cx: w / 2,
    cy: high / 2,
    flat,
    lift: Math.min(1, view.tilt / GALAXY),
    sinTilt: Math.sin(view.tilt),
    cosTilt: Math.cos(view.tilt),
    sinTurn: Math.sin(view.turn),
    cosTurn: Math.cos(view.turn),
  }
}

/** Where a point of the chart is in the galaxy: farther out, it's wound further round into an arm. */
export function twist(f: Frame, x: number, y: number) {
  if (f.lift === 0) return [x, y]
  const turn = TWIST * f.lift * Math.hypot(x, y)
  const [cos, sin] = [Math.cos(turn), Math.sin(turn)]
  return [x * cos - y * sin, x * sin + y * cos]
}

/** Where a point of the chart, `z` above it, is on screen, and how much nearer than the middle. */
export function project(f: Frame, x: number, y: number, z = 0) {
  const [tx, ty] = twist(f, x, y)
  const [dx, dy] = [tx - f.view.x, ty - f.view.y]
  const rx = dx * f.cosTurn - dy * f.sinTurn
  const ry = dx * f.sinTurn + dy * f.cosTurn
  const far = -ry * f.sinTilt - z * f.cosTilt
  const near = EYE / Math.max(0.3, EYE + far)
  return {
    x: f.cx + rx * f.scale * near,
    y: f.cy + (ry * f.cosTilt - z * f.sinTilt) * f.scale * near,
    near,
  }
}

export const toScreen = (f: Frame, x: number, y: number) => project(f, x, y)

/** The point of the galaxy's middle plane under a point on screen, as wound into arms. */
export function toChart(f: Frame, x: number, y: number) {
  const [u, v] = [(x - f.cx) / f.scale, (y - f.cy) / f.scale]
  const ry = (v * EYE) / (EYE * f.cosTilt + v * f.sinTilt)
  const rx = u / (EYE / (EYE - ry * f.sinTilt))
  return {
    x: f.view.x + rx * f.cosTurn + ry * f.sinTurn,
    y: f.view.y - rx * f.sinTurn + ry * f.cosTurn,
  }
}

/**
 * Where each star is in the halo, from about -1 to 1, mostly near 0. An album's stars are nearly
 * at one height, so its constellation stays a small shape. The same every time.
 */
const scatters = new WeakMap<Chart, Float32Array>()
export function scatterOf(chart: Chart) {
  let found = scatters.get(chart)
  if (!found) {
    found = new Float32Array(chart.stars.length)
    for (const placed of chart.albums) {
      const next = random(placed.album.id * 31 + 7)
      const height = (next() + next() + next() - 1.5) / 1.5
      for (let i = placed.first; i < placed.first + placed.count; i++) {
        found[i] = height * (1 + (next() - 0.5) * 0.12)
      }
    }
    scatters.set(chart, found)
  }
  return found
}

/**
 * How forgotten each album is, from about 0 for one heard lately to 1 for an uncharted one: how
 * far out into the halo it drifts. By the album's stars together.
 */
const forgotten = new WeakMap<Sky, { chart: Chart; away: Float32Array }>()
export function awayOf(chart: Chart, sky: Sky) {
  const found = forgotten.get(sky)
  if (found?.chart === chart) return found.away
  const away = new Float32Array(chart.albums.length)
  for (const [n, placed] of chart.albums.entries()) {
    let sum = 0
    for (let i = placed.first; i < placed.first + placed.count; i++) {
      const heardAt = sky.heard.get(chart.stars[i].track)
      sum += heardAt === undefined ? 1 : 0.05 + 0.75 * ((1 - brightness(heardAt, sky.now)) / 0.65)
    }
    away[n] = sum / placed.count
  }
  forgotten.set(sky, { chart, away })
  return away
}

/**
 * How far a star is above or below the middle of the galaxy. Albums heard lately lie in the
 * bright middle, and the uncharted and long-faded drift out into the halo. The halo is thickest
 * at the core, where the oldest music is.
 */
export function heightOf(f: Frame, chart: Chart, sky: Sky, i: number) {
  if (f.lift === 0) return 0
  const placed = chart.albums[chart.stars[i].album]
  const thick = HALO * (0.45 + 1.4 * Math.exp(-((Math.hypot(placed.x, placed.y) / 0.3) ** 2)))
  return f.lift * scatterOf(chart)[i] * thick * awayOf(chart, sky)[chart.stars[i].album]
}

/** A circle around the middle of the chart, at `radius`, from one angle to another. */
function circle(
  ctx: CanvasRenderingContext2D,
  f: Frame,
  radius: number,
  from = 0,
  to = 2 * Math.PI,
) {
  if (f.flat) {
    const middle = toScreen(f, 0, 0)
    ctx.arc(middle.x, middle.y, radius * f.scale, from - Math.PI / 2, to - Math.PI / 2)
    return
  }
  const steps = Math.max(8, Math.ceil(((to - from) / (2 * Math.PI)) * 144))
  for (let i = 0; i <= steps; i++) {
    const angle = from + ((to - from) * i) / steps
    const p = project(f, Math.sin(angle) * radius, -Math.cos(angle) * radius)
    if (i === 0) ctx.moveTo(p.x, p.y)
    else ctx.lineTo(p.x, p.y)
  }
}

/** A point at an angle and radius, on screen. */
const polar = (f: Frame, angle: number, radius: number, z = 0) =>
  project(f, Math.sin(angle) * radius, -Math.cos(angle) * radius, z)

/** The palette, from the theme and styles.css, each as `#rrggbb`. */
export interface Colors {
  background: string
  foreground: string
  muted: string
  border: string
  input: string
  data: string
  dataTrack: string
  secondary: string
  uncharted: string
  star: string
  starFaded: string
}

export function colors(): Colors {
  // The theme's tokens are `light-dark()` pairs, which only an element can pick from, so each
  // is read back as the color an element gets. The sky is a night sky whatever the Theme
  // setting says, so the element is a dark one.
  const probe = document.createElement('i')
  probe.className = 'dark'
  probe.hidden = true
  document.body.append(probe)
  const get = (name: string) => {
    probe.style.color = `var(--${name})`
    const [r, g, b] = getComputedStyle(probe).color.match(/\d+/g)!.map(Number)
    return `#${((r << 16) | (g << 8) | b).toString(16).padStart(6, '0')}`
  }
  const palette = {
    background: get('background'),
    foreground: get('foreground'),
    muted: get('muted-foreground'),
    border: get('border'),
    input: get('input'),
    data: get('data'),
    dataTrack: get('data-track'),
    secondary: get('secondary'),
    uncharted: get('uncharted'),
    star: get('star'),
    starFaded: get('star-faded'),
  }
  probe.remove()
  return palette
}

const rgb = (hex: string) => {
  const value = Number.parseInt(hex.slice(1), 16)
  return [(value >> 16) & 255, (value >> 8) & 255, value & 255]
}

/** `a` with `alpha`, or as much of `a` as `share` says, and `b` for the rest. */
export function mix(a: string, b: string, share: number, alpha = 1) {
  const [x, y] = [rgb(a), rgb(b)]
  const part = (i: number) => Math.round(x[i] * share + y[i] * (1 - share))
  return `rgb(${part(0)} ${part(1)} ${part(2)} / ${alpha})`
}

export const fade = (color: string, alpha: number) => mix(color, color, 1, alpha)

/** Constellations open up when zoomed in, so their stars can be told apart. */
export const SPREAD = (f: Frame) => 1 + 0.6 * Math.log2(f.view.zoom)
/** How wide a charted star's light is, as a part of its size and more for brighter ones. */
export const GLOW = [3.2, 3.8] as const

/** Where a star is on screen, `z` above the chart. */
export function starAt(f: Frame, chart: Chart, i: number, z = 0) {
  const star = chart.stars[i]
  const placed = chart.albums[star.album]
  const open = SPREAD(f)
  const [x, y] = [placed.x + (star.x - placed.x) * open, placed.y + (star.y - placed.y) * open]
  return project(f, x, y, z)
}

/** How far an album's stars go from its middle, on screen. */
export const reachOf = (f: Frame, chart: Chart, album: number) =>
  chart.albums[album].radius * f.scale * SPREAD(f)

/** Stars get a little bigger when zoomed in, but not as much as the space between them. */
export const grow = (f: Frame) => Math.min(3.2, f.view.zoom ** 0.5)

/** How big a star's middle is, in pixels. `bright` is null for an uncharted one. */
export const coreOf = (f: Frame, star: Star, bright: number | null) =>
  (bright === null ? 0.8 : 1.15 + 1.6 * bright) * star.size * grow(f)

let halo: HTMLCanvasElement | undefined

/** The soft light around a charted star. */
function glow(c: Colors) {
  if (halo) return halo
  halo = document.createElement('canvas')
  halo.width = halo.height = 64
  const ctx = halo.getContext('2d')
  if (!ctx) return halo
  const light = ctx.createRadialGradient(32, 32, 0, 32, 32, 32)
  light.addColorStop(0, fade(c.star, 0.9))
  light.addColorStop(0.18, fade(c.data, 0.32))
  light.addColorStop(0.5, fade(c.data, 0.06))
  light.addColorStop(1, fade(c.data, 0))
  ctx.fillStyle = light
  ctx.fillRect(0, 0, 64, 64)
  return halo
}

const SANS = "'DM Sans Variable', system-ui, sans-serif"
const HEADING = "'Oxanium Variable', 'DM Sans Variable', sans-serif"

/** Text with an outline in the color behind it, so it stays readable over stars. */
function label(ctx: CanvasRenderingContext2D, text: string, x: number, y: number, behind: string) {
  ctx.strokeStyle = behind
  ctx.lineWidth = 3.5
  ctx.lineJoin = 'round'
  ctx.strokeText(text, x, y)
  ctx.fillText(text, x, y)
}

/**
 * Text along the circle at `radius`, centered on `angle`. It's turned around where it would be
 * upside down. Returns whether it was, as the lines above and below then swap.
 */
function curved(
  ctx: CanvasRenderingContext2D,
  f: Frame,
  text: string,
  radius: number,
  angle: number,
) {
  const tangent = (at: number) => {
    const [a, b] = [polar(f, at - 0.002, radius), polar(f, at + 0.002, radius)]
    return { dx: b.x - a.x, dy: b.y - a.y, near: (a.near + b.near) / 2 }
  }
  const middle = tangent(angle)
  const flip = middle.dx < 0
  const way = flip ? -1 : 1
  const chars = text.split('')
  const widths = chars.map((char) => ctx.measureText(char).width)
  const pixels = radius * f.scale * middle.near
  let along = angle - (way * widths.reduce((sum, w) => sum + w, 0)) / pixels / 2
  ctx.textAlign = 'center'
  ctx.textBaseline = 'middle'
  for (const [i, char] of chars.entries()) {
    const turn = along + (way * widths[i]) / pixels / 2
    const at = polar(f, turn, radius)
    const { dx, dy } = tangent(turn)
    ctx.save()
    ctx.translate(at.x, at.y)
    ctx.rotate(Math.atan2(dy, dx) + (flip ? Math.PI : 0))
    ctx.fillText(char, 0, 0)
    ctx.restore()
    along += (way * widths[i]) / pixels
  }
  ctx.textBaseline = 'alphabetic'
  return flip
}

/** Whether text along the circle at this angle would be turned around. */
function flipsAt(f: Frame, angle: number, radius: number) {
  const [a, b] = [polar(f, angle - 0.002, radius), polar(f, angle + 0.002, radius)]
  return b.x - a.x < 0
}

export interface Scene {
  chart: Chart
  sky: Sky
  c: Colors
  /** Albums that the front canvas names, so the sky leaves them out. */
  named?: (number | null)[]
  /** While an artist's albums are lit, the names of regions stay out of the way. */
  quiet?: boolean
}

/**
 * What's behind the stars, which skyGl.ts draws: the face of the chart, its rings and the lines
 * between regions, or the light of a galaxy's core. `reveal` from 0 to 1 says how much of the
 * circle the opening sweep has uncovered.
 */
export function paintBack(ctx: CanvasRenderingContext2D, f: Frame, scene: Scene, reveal: number) {
  const { chart, c } = scene
  const { w, h, scale } = f
  ctx.clearRect(0, 0, w, h)
  const middle = toScreen(f, 0, 0)

  // The face of the chart, a little lighter than the night around it.
  const face = ctx.createRadialGradient(middle.x, middle.y, 0, middle.x, middle.y, scale)
  face.addColorStop(0, mix(c.input, c.background, 0.42))
  face.addColorStop(0.7, mix(c.input, c.background, 0.16))
  face.addColorStop(1, mix(c.input, c.background, 0.1))
  ctx.fillStyle = face
  // A galaxy floats in the dark, without the face of the chart.
  ctx.globalAlpha = 1 - 0.9 * f.lift
  ctx.beginPath()
  circle(ctx, f, 1)
  ctx.fill()
  ctx.globalAlpha = 1
  if (f.lift > 0) {
    // The light of the core.
    const core = ctx.createRadialGradient(middle.x, middle.y, 0, middle.x, middle.y, 0.5 * scale)
    core.addColorStop(0, fade(c.star, 0.2 * f.lift))
    core.addColorStop(0.25, fade(c.data, 0.08 * f.lift))
    core.addColorStop(1, fade(c.data, 0))
    ctx.fillStyle = core
    ctx.fillRect(middle.x - scale, middle.y - scale, 2 * scale, 2 * scale)
  }
  ctx.globalAlpha = Math.min(1, reveal * 1.6) * (1 - 0.55 * f.lift)

  // A ring for each decade, and one around the albums without a year.
  ctx.lineWidth = 1
  for (const ring of chart.rings) {
    ctx.strokeStyle = fade(c.data, ring.year % 50 === 0 ? 0.16 : 0.09)
    ctx.beginPath()
    circle(ctx, f, ring.radius)
    ctx.stroke()
  }
  ctx.setLineDash([2, 4])
  ctx.strokeStyle = fade(c.data, 0.14)
  ctx.beginPath()
  circle(ctx, f, HUB)
  ctx.stroke()
  ctx.setLineDash([])

  // Between the regions.
  const spoke = (angle: number, alpha: number) => {
    ctx.strokeStyle = fade(c.muted, alpha)
    ctx.beginPath()
    // Straight on the chart, and curved along the arms of the galaxy.
    const steps = f.flat ? 1 : 24
    for (let k = 0; k <= steps; k++) {
      const at = polar(f, angle, HUB + ((1 - HUB) * k) / steps)
      if (k === 0) ctx.moveTo(at.x, at.y)
      else ctx.lineTo(at.x, at.y)
    }
    ctx.stroke()
  }
  for (const [i, wedge] of chart.wedges.entries()) {
    if (i > 0) spoke((wedge.from + chart.wedges[i - 1].to) / 2, 0.07)
  }
  const first = chart.wedges[0]
  const last = chart.wedges.at(-1)
  if (first && last) {
    spoke(first.from, 0.14)
    spoke(last.to, 0.14)
  }
  ctx.globalAlpha = 1
}

/** Where each star is on screen, for the mouse, or NaN if it's off it. */
export function placeStars(f: Frame, { chart, sky }: Scene, places: Float32Array) {
  for (let i = 0; i < chart.stars.length; i++) {
    const at = starAt(f, chart, i, heightOf(f, chart, sky, i))
    const off = at.x < -40 || at.y < -40 || at.x > f.w + 40 || at.y > f.h + 40
    places[2 * i] = off ? Number.NaN : at.x
    places[2 * i + 1] = at.y
  }
}

/** What's in front of the stars: the names of albums, the rim and the years. */
export function paintFront(ctx: CanvasRenderingContext2D, f: Frame, scene: Scene, reveal: number) {
  const { chart, sky, c } = scene
  const { w, h, scale } = f
  ctx.clearRect(0, 0, w, h)
  /** Pixels past the rim, in units of the chart. */
  const past = (pixels: number) => 1 + pixels / scale
  const behind = mix(c.input, c.background, 0.2 * (1 - f.lift))
  const shown = Math.min(1, reveal * 1.6) * (1 - 0.55 * f.lift)

  // The names of albums, once there's room for them.
  if (f.view.zoom >= 2.2 && reveal >= 1) albumNames(ctx, f, scene, behind)

  // The rim: a tick for each artist, and how much of each region is charted. A galaxy has no
  // rim, so it fades away there, leaving the names of the regions at the ends of their arms.
  const rimmed = Math.min(1, reveal * 1.6) * (1 - f.lift)
  ctx.globalAlpha = rimmed
  ctx.strokeStyle = c.border
  ctx.lineWidth = 1
  ctx.beginPath()
  circle(ctx, f, 1)
  ctx.stroke()
  for (const wedge of rimmed > 0.01 ? chart.wedges : []) {
    for (const artist of wedge.artists) {
      let most = -1
      for (const track of artist.tracks) {
        const heardAt = sky.heard.get(track)
        if (heardAt !== undefined) most = Math.max(most, brightness(heardAt, sky.now))
      }
      const long = Math.min(11, 2.5 + 2.2 * Math.log2(1 + artist.tracks.length))
      const [from, to] = [polar(f, artist.angle, past(2)), polar(f, artist.angle, past(2 + long))]
      ctx.strokeStyle = most < 0 ? c.input : mix(c.star, c.starFaded, most)
      ctx.beginPath()
      ctx.moveTo(from.x, from.y)
      ctx.lineTo(to.x, to.y)
      ctx.stroke()
    }
  }

  if (f.lift > 0.5 && !scene.quiet) armNames(ctx, f, scene)

  const band = 19
  ctx.lineWidth = 2
  for (const wedge of chart.wedges) {
    const charted = wedge.tracks.filter((track) => sky.heard.has(track)).length
    const angle = (wedge.from + wedge.to) / 2
    if (f.lift > 0.5) continue
    if (scene.quiet) continue
    ctx.globalAlpha = rimmed * (1 - 2 * f.lift)
    ctx.strokeStyle = c.dataTrack
    ctx.beginPath()
    circle(ctx, f, past(band), wedge.from, wedge.to)
    ctx.stroke()
    if (charted > 0) {
      const share = Math.max(0.004, charted / wedge.tracks.length)
      ctx.strokeStyle = c.data
      ctx.beginPath()
      circle(ctx, f, past(band), wedge.from, wedge.from + share * (wedge.to - wedge.from))
      ctx.stroke()
    }

    const room = (wedge.to - wedge.from) * (scale + band) * polar(f, angle, 1).near
    ctx.font = `600 11px ${HEADING}`
    ctx.letterSpacing = '2px'
    const name = REGIONS[wedge.region].toUpperCase()
    ctx.fillStyle = c.muted
    if (ctx.measureText(name).width > room + 10) {
      // A narrow region's name goes outward instead, along its middle.
      ctx.font = `600 10px ${HEADING}`
      ctx.letterSpacing = '1px'
      const [at, out] = [polar(f, angle, past(band + 8)), polar(f, angle, past(band + 30))]
      const left = out.x < at.x
      ctx.save()
      ctx.translate(at.x, at.y)
      ctx.rotate(Math.atan2(out.y - at.y, out.x - at.x) + (left ? Math.PI : 0))
      ctx.textAlign = left ? 'right' : 'left'
      ctx.textBaseline = 'middle'
      ctx.fillText(name, 0, 0)
      ctx.restore()
      ctx.textBaseline = 'alphabetic'
      continue
    }
    const flip = flipsAt(f, angle, past(band + 20))
    curved(ctx, f, name, past(flip ? band + 13 : band + 27), angle)
    ctx.font = `500 10px ${SANS}`
    ctx.letterSpacing = '0.5px'
    const measure = `${charted.toLocaleString('en-US')} of ${wedge.tracks.length.toLocaleString('en-US')}`
    if (ctx.measureText(measure).width < room + 10) {
      ctx.fillStyle = fade(c.data, 0.8)
      curved(ctx, f, measure, past(flip ? band + 27 : band + 13), angle)
    }
  }
  ctx.letterSpacing = '0px'
  ctx.globalAlpha = shown

  // The years, up the gap at the top. They'd only confuse on the arms of a galaxy.
  ctx.globalAlpha = Math.min(1, reveal * 1.6) * Math.max(0, 1 - 2 * f.lift)
  ctx.font = `500 10px ${SANS}`
  ctx.textAlign = 'center'
  ctx.fillStyle = fade(c.data, 0.75)
  let previous: { x: number; y: number } | null = null
  for (const ring of f.lift < 0.5 ? chart.rings : []) {
    const at = polar(f, 0, ring.radius)
    if (previous && Math.hypot(previous.x - at.x, previous.y - at.y) < 16) continue
    previous = at
    label(ctx, String(ring.year), at.x, at.y + 3.5, behind)
  }
  if (HUB * scale > 26 && f.lift < 0.3) {
    const at = polar(f, 0, HUB)
    ctx.fillStyle = fade(c.data, 0.55)
    label(ctx, 'No year', at.x, at.y + 13 * at.near * f.cosTilt, behind)
  }
  ctx.globalAlpha = 1
}

/** The names of regions at the ends of a galaxy's arms, the biggest first, moved apart to fit. */
function armNames(ctx: CanvasRenderingContext2D, f: Frame, { chart, c }: Scene) {
  ctx.globalAlpha = Math.min(1, (f.lift - 0.5) * 2) * 0.9
  ctx.font = `600 10.5px ${HEADING}`
  ctx.letterSpacing = '2px'
  ctx.fillStyle = c.muted
  ctx.textAlign = 'center'
  const taken: { x: number; y: number; w: number }[] = []
  const biggest = chart.wedges.toSorted((a, b) => b.tracks.length - a.tracks.length)
  for (const wedge of biggest) {
    const name = REGIONS[wedge.region].toUpperCase()
    const width = ctx.measureText(name).width + 12
    const at = polar(f, (wedge.from + wedge.to) / 2, 1.06)
    const free = [0, -14, 14, -28, 28]
      .map((dy) => at.y + dy)
      .find((y) =>
        taken.every((o) => Math.abs(o.y - y) > 14 || Math.abs(o.x - at.x) > (o.w + width) / 2),
      )
    if (free === undefined) continue
    taken.push({ x: at.x, y: free, w: width })
    ctx.fillText(name, at.x, free)
  }
  ctx.letterSpacing = '0px'
}

/** As many as fit without overlapping, the brightest first. */
function albumNames(
  ctx: CanvasRenderingContext2D,
  f: Frame,
  { chart, sky, c, named = [] }: Scene,
  behind: string,
) {
  const all = f.view.zoom >= 3
  const choices = chart.albums.flatMap((placed, index) => {
    if (named.includes(index)) return []
    const floor = toScreen(f, placed.x, placed.y)
    if (floor.x < -60 || floor.y < -60 || floor.x > f.w + 60 || floor.y > f.h + 60) return []
    let sum = 0
    let charted = 0
    for (let i = placed.first; i < placed.first + placed.count; i++) {
      const heardAt = sky.heard.get(chart.stars[i].track)
      if (heardAt === undefined) continue
      charted++
      sum += brightness(heardAt, sky.now)
    }
    if (charted === 0 && !all) return []
    const bright = sum / placed.count
    // Beside its stars, wherever they are in the halo.
    const at = project(f, placed.x, placed.y, heightOf(f, chart, sky, placed.first))
    if (at.x < 0 || at.y < 0 || at.x > f.w || at.y > f.h) return []
    return [{ placed, index, at, bright, rank: bright * 100 + placed.count }]
  })
  choices.sort((a, b) => b.rank - a.rank)
  const taken: { x: number; y: number; w: number; h: number }[] = []
  const deep = f.view.zoom >= 5
  for (const { placed, index, at, bright } of choices.slice(0, 160)) {
    const x = at.x + reachOf(f, chart, index) + 6
    const y = at.y + 4
    ctx.font = `500 11.5px ${SANS}`
    const width = Math.max(
      ctx.measureText(placed.album.title).width,
      deep ? ctx.measureText(placed.album.artist).width : 0,
    )
    const box = { x: x - 2, y: y - 12, w: width + 4, h: deep ? 28 : 16 }
    const hits = taken.some(
      (o) => box.x < o.x + o.w && box.x + box.w > o.x && box.y < o.y + o.h && box.y + box.h > o.y,
    )
    if (hits || box.x + box.w > f.w) continue
    taken.push(box)
    ctx.textAlign = 'left'
    ctx.fillStyle = bright > 0 ? mix(c.foreground, c.muted, 0.3 + 0.7 * bright) : fade(c.muted, 0.8)
    label(ctx, placed.album.title, x, y, behind)
    if (deep) {
      ctx.font = `400 10.5px ${SANS}`
      ctx.fillStyle = fade(c.muted, 0.85)
      label(ctx, placed.album.artist, x, y + 13, behind)
    }
  }
}

export interface Marks {
  /** Places in the chart's stars and albums. */
  playing: number | null
  signal: number | null
  hover: number | null
  chosen: number | null
  /** The star the album was picked by. */
  picked: number | null
  /** The artist whose albums are lit, by their key. */
  artist: string | null
  /** Stars just charted, and when, by the clock of `paintOver`. */
  flares: { star: number; at: number }[]
  reveal: number
  /** How much of the sweep's beam is left once it's round, fading from 1 to 0. */
  afterglow?: number
  /** How far out the sonar is, while music is looked for. */
  ring?: number | null
  /** The beat of what's playing, from 1 as it's heard down to 0. */
  beat?: number
  /** Strong beats going out from the playing star: how far, from 0 to 1, and how strong. */
  ripples?: { age: number; strength: number }[]
  /** How loud each band of what's playing is, from the lowest notes to the highest, and the top
   * of each lately, from 0 to 1. */
  spectrum?: { levels: Float32Array; peaks: Float32Array } | null
}

/** What moves: the sweep, the star that's playing, the signal and the moment a star is charted. */
export function paintOver(
  ctx: CanvasRenderingContext2D,
  f: Frame,
  { chart, sky, c }: Scene,
  marks: Marks,
  now: number,
) {
  ctx.clearRect(0, 0, f.w, f.h)
  const middle = toScreen(f, 0, 0)
  const behind = mix(c.input, c.background, 0.2)

  // The sonar, going out from the oldest music to the newest. It fades as it reaches the rim.
  if (marks.ring != null) {
    const fading = Math.max(0, Math.min(1, (1.12 - marks.ring) / 0.25))
    ctx.lineWidth = 1.5
    ctx.strokeStyle = fade(c.data, 0.75 * fading)
    ctx.beginPath()
    circle(ctx, f, marks.ring)
    ctx.stroke()
    ctx.lineWidth = 6
    ctx.strokeStyle = fade(c.data, 0.08 * fading)
    ctx.beginPath()
    circle(ctx, f, Math.max(0, marks.ring - 0.012))
    ctx.stroke()
  }

  const afterglow = marks.afterglow ?? 0
  if (marks.reveal < 1 || afterglow > 0) {
    ctx.globalAlpha = marks.reveal < 1 ? 1 : afterglow ** 1.5
    const sweep = marks.reveal * 2 * Math.PI
    if (f.flat) {
      const angle = sweep - Math.PI / 2
      const trail = ctx.createConicGradient(angle - 0.9, middle.x, middle.y)
      trail.addColorStop(0, fade(c.data, 0))
      trail.addColorStop(0.9 / (2 * Math.PI), fade(c.data, 0.16))
      trail.addColorStop(0.9 / (2 * Math.PI) + 0.001, fade(c.data, 0))
      ctx.fillStyle = trail
      ctx.beginPath()
      ctx.arc(middle.x, middle.y, f.scale, 0, 2 * Math.PI)
      ctx.fill()
    } else {
      // In a galaxy, the trail lies in its plane, in slices that fade behind the beam. Both are
      // straight, so they're unwound from the arms.
      const straight = (angle: number, radius: number) =>
        polar(f, angle - TWIST * f.lift * radius, radius)
      const slices = 14
      for (let k = 0; k < slices; k++) {
        const [from, to] = [sweep - (0.9 * (k + 1)) / slices, sweep - (0.9 * k) / slices]
        ctx.fillStyle = fade(c.data, 0.16 * (1 - k / slices))
        ctx.beginPath()
        ctx.moveTo(middle.x, middle.y)
        for (let n = 0; n <= 6; n++) {
          const at = straight(to, n / 6)
          ctx.lineTo(at.x, at.y)
        }
        for (let n = 6; n >= 0; n--) {
          const at = straight(from + ((to - from) * n) / 6, 1)
          ctx.lineTo(at.x, at.y)
        }
        for (let n = 6; n >= 0; n--) {
          const at = straight(from, n / 6)
          ctx.lineTo(at.x, at.y)
        }
        ctx.fill()
      }
    }
    // The beam: straight, even across a galaxy.
    ctx.strokeStyle = fade(c.data, 0.7)
    ctx.lineWidth = 1
    ctx.beginPath()
    for (let n = 0; n <= 8; n++) {
      const at = polar(f, sweep - TWIST * f.lift * (n / 8), n / 8)
      if (n === 0) ctx.moveTo(at.x, at.y)
      else ctx.lineTo(at.x, at.y)
    }
    ctx.stroke()
    ctx.globalAlpha = 1
    if (marks.reveal < 1) return
  }

  if (marks.spectrum && f.lift < 1) paintSpectrum(ctx, f, c, marks.spectrum)

  const bright = (i: number) => {
    const heardAt = sky.heard.get(chart.stars[i].track)
    return heardAt === undefined ? null : brightness(heardAt, sky.now)
  }
  const place = (i: number) => starAt(f, chart, i, heightOf(f, chart, sky, i))
  const lines = (album: number, color: string, width = 1) => {
    const placed = chart.albums[album]
    ctx.strokeStyle = color
    ctx.lineWidth = width
    ctx.beginPath()
    for (const [a, b] of placed.lines) {
      const [from, to] = [place(a), place(b)]
      ctx.moveTo(from.x, from.y)
      ctx.lineTo(to.x, to.y)
    }
    ctx.stroke()
  }
  const ring = (x: number, y: number, r: number, color: string, width = 1) => {
    ctx.strokeStyle = color
    ctx.lineWidth = width
    ctx.beginPath()
    ctx.arc(x, y, r, 0, 2 * Math.PI)
    ctx.stroke()
  }
  /** The middle of an album's stars on screen, and how far they reach, wherever they are. */
  const around = (album: number) => {
    const placed = chart.albums[album]
    let [left, top, right, bottom] = [Infinity, Infinity, -Infinity, -Infinity]
    for (let i = placed.first; i < placed.first + placed.count; i++) {
      const at = place(i)
      ;[left, right] = [Math.min(left, at.x), Math.max(right, at.x)]
      ;[top, bottom] = [Math.min(top, at.y), Math.max(bottom, at.y)]
    }
    const [x, y] = [(left + right) / 2, (top + bottom) / 2]
    return { x, y, r: Math.max(4, Math.hypot(right - left, bottom - top) / 2) + 2 }
  }

  // An artist's albums, after a double-click: the rest of the sky dims, and each of theirs is lit
  // with a soft edge. Drawn first, so the light only takes away the dimming.
  const theirs =
    marks.artist === null
      ? []
      : chart.albums.flatMap((placed, i) => (placed.album.artistKey === marks.artist ? [i] : []))
  const spots = (theirs.length > 1 ? theirs : []).map((i) => {
    const { x, y, r } = around(i)
    // Big enough for the constellation, within a calm range.
    return { i, x, y, r: Math.min(70, Math.max(24, r + 12)) }
  })
  if (spots.length > 0) {
    ctx.fillStyle = fade(c.background, 0.72)
    ctx.fillRect(0, 0, f.w, f.h)
    ctx.globalCompositeOperation = 'destination-out'
    for (const { x, y, r } of spots) {
      const light = ctx.createRadialGradient(x, y, r * 0.7, x, y, r + 10)
      light.addColorStop(0, 'rgb(0 0 0 / 1)')
      light.addColorStop(1, 'rgb(0 0 0 / 0)')
      ctx.fillStyle = light
      ctx.beginPath()
      ctx.arc(x, y, r + 10, 0, 2 * Math.PI)
      ctx.fill()
    }
    ctx.globalCompositeOperation = 'source-over'
  }

  // The album under the mouse.
  const hovered = marks.hover === null ? null : chart.stars[marks.hover].album
  if (hovered !== null && hovered !== marks.chosen) lines(hovered, fade(c.foreground, 0.4))

  if (spots.length > 0) {
    // Joined in the order they came out, from the edge of one to the edge of the next. Those
    // without a year are lit, but have no place in it.
    const dated = spots
      .filter(({ i }) => chart.albums[i].album.year !== null)
      .toSorted((a, b) => (chart.albums[a.i].album.year ?? 0) - (chart.albums[b.i].album.year ?? 0))
    ctx.strokeStyle = fade(c.foreground, 0.45)
    ctx.lineWidth = 1
    ctx.setLineDash([3, 4])
    ctx.beginPath()
    for (const [n, { x, y, r }] of dated.entries()) {
      const next = dated[n + 1]
      if (!next) break
      const angle = Math.atan2(next.y - y, next.x - x)
      if (Math.hypot(next.x - x, next.y - y) < r + next.r + 12) continue
      ctx.moveTo(x + Math.cos(angle) * (r + 4), y + Math.sin(angle) * (r + 4))
      ctx.lineTo(next.x - Math.cos(angle) * (next.r + 4), next.y - Math.sin(angle) * (next.r + 4))
    }
    ctx.stroke()
    ctx.setLineDash([])

    for (const { i } of spots) {
      if (i !== marks.chosen && i !== hovered) lines(i, fade(c.foreground, 0.3))
    }

    // A year and title beside each, wherever there's room. The card under the mouse already
    // names the hovered one.
    const taken: { x: number; y: number; w: number; h: number }[] = []
    for (const { i, x, y, r } of spots.filter((spot) => spot.i !== hovered)) {
      const { year, title } = chart.albums[i].album
      const when = year === null ? 'No year' : String(year)
      ctx.font = `500 11.5px ${SANS}`
      const w = Math.max(ctx.measureText(title).width, 40) + 6
      const h = 30
      const gap = r + 4
      const places = [
        { x: x + gap, y: y - 15 },
        { x: x - gap - w, y: y - 15 },
        { x: x - w / 2, y: y - gap - h },
        { x: x - w / 2, y: y + gap },
        { x: x + gap, y: y - 35 },
        { x: x + gap, y: y + 5 },
        { x: x - gap - w, y: y - 35 },
        { x: x - gap - w, y: y + 5 },
      ]
      const free = places.find(
        (p) =>
          p.x > 4 &&
          p.y > 4 &&
          p.x + w < f.w - 4 &&
          p.y + h < f.h - 4 &&
          taken.every((o) => p.x > o.x + o.w || p.x + w < o.x || p.y > o.y + o.h || p.y + h < o.y),
      )
      if (!free) continue
      taken.push({ ...free, w, h })
      ctx.textAlign = 'left'
      ctx.font = `600 11px ${SANS}`
      ctx.fillStyle = c.data
      label(ctx, when, free.x + 3, free.y + 12, c.background)
      ctx.font = `500 11.5px ${SANS}`
      ctx.fillStyle = fade(c.foreground, 0.85)
      label(ctx, title, free.x + 3, free.y + 26, c.background)
    }
  }

  if (marks.chosen !== null) {
    const at = around(marks.chosen)
    lines(marks.chosen, fade(c.foreground, 0.6))
    ctx.setLineDash([3, 3])
    ring(at.x, at.y, at.r + 7, fade(c.foreground, 0.85))
    ctx.setLineDash([])
  }

  // Today's signal calls out, as if from far away, in the theme's orange and not the accent:
  // it isn't something to press.
  if (marks.signal !== null) {
    const placed = chart.albums[marks.signal]
    const at = around(marks.signal)
    for (let k = 0; k < 3; k++) {
      const phase = (now / 2800 + k / 3) % 1
      ring(at.x, at.y, at.r + 5 + phase * 30, fade(c.secondary, (1 - phase) ** 1.6 * 0.75), 1.2)
    }
    ring(at.x, at.y, at.r + 4, fade(c.secondary, 0.9), 1.2)
    const right = at.x < f.w - 190
    const x = right ? at.x + at.r + 16 : at.x - at.r - 16
    ctx.textAlign = right ? 'left' : 'right'
    ctx.font = `600 11px ${SANS}`
    ctx.fillStyle = c.secondary
    label(ctx, 'Today’s signal', x, at.y - 3, behind)
    ctx.font = `500 12px ${SANS}`
    ctx.fillStyle = c.foreground
    label(ctx, placed.album.title, x, at.y + 12, behind)
  }

  // The star that's playing, in the sights. On each beat they swell and settle, its constellation
  // brightens, and a strong one sends a ripple out across the dust around it.
  if (marks.playing !== null) {
    const star = chart.stars[marks.playing]
    const at = place(marks.playing)
    const beat = marks.beat ?? 0
    const core = coreOf(f, star, bright(marks.playing)) * at.near
    const r = core + 7 + Math.sin(now / 450) * 1.2 + beat * 4
    for (const ripple of marks.ripples ?? []) {
      const out = 1 - (1 - ripple.age) ** 3
      const reach = r + 6 + out * 90 * Math.max(0.5, at.near)
      const band = ctx.createRadialGradient(at.x, at.y, reach * 0.82, at.x, at.y, reach)
      const strength = (1 - ripple.age) ** 2 * ripple.strength
      band.addColorStop(0, fade(c.data, 0))
      band.addColorStop(0.75, fade(c.data, 0.07 * strength))
      band.addColorStop(1, fade(c.data, 0))
      ctx.globalCompositeOperation = 'lighter'
      ctx.fillStyle = band
      ctx.beginPath()
      ctx.arc(at.x, at.y, reach, 0, 2 * Math.PI)
      ctx.fill()
      ctx.globalCompositeOperation = 'source-over'
      ring(at.x, at.y, reach, fade(c.data, 0.3 * strength), 1)
    }
    if (beat > 0.01) {
      const size = (core * 10 + 26) * (0.7 + 0.5 * beat)
      ctx.globalCompositeOperation = 'lighter'
      ctx.globalAlpha = beat * 0.7
      ctx.drawImage(glow(c), at.x - size / 2, at.y - size / 2, size, size)
      ctx.globalAlpha = 1
      ctx.globalCompositeOperation = 'source-over'
    }
    lines(star.album, fade(c.data, 0.55 + 0.4 * beat), 1 + beat * 0.6)
    ring(at.x, at.y, r, c.data, 1.3 + beat)
    const turn = now / 2400
    ctx.beginPath()
    for (let k = 0; k < 4; k++) {
      const angle = turn + (k * Math.PI) / 2
      ctx.moveTo(at.x + Math.cos(angle) * (r + 3), at.y + Math.sin(angle) * (r + 3))
      ctx.lineTo(
        at.x + Math.cos(angle) * (r + 8 + beat * 3),
        at.y + Math.sin(angle) * (r + 8 + beat * 3),
      )
    }
    ctx.stroke()
    const placed = chart.albums[star.album]
    const right = at.x < f.w - 200
    const x = at.x + (right ? 1 : -1) * (coreOf(f, star, 1) + 20)
    ctx.textAlign = right ? 'left' : 'right'
    ctx.font = `600 12px ${SANS}`
    ctx.fillStyle = c.data
    label(ctx, placed.album.title, x, at.y + 4, behind)
  }

  // The song the album was picked by.
  if (marks.picked !== null && marks.picked !== marks.playing) {
    const at = place(marks.picked)
    const r = coreOf(f, chart.stars[marks.picked], bright(marks.picked)) * at.near
    ring(at.x, at.y, r + 4, c.foreground, 1.6)
  }

  if (marks.hover !== null && marks.hover !== marks.playing && marks.hover !== marks.picked) {
    const at = place(marks.hover)
    const r = coreOf(f, chart.stars[marks.hover], bright(marks.hover)) * at.near
    ring(at.x, at.y, r + 5, fade(c.foreground, 0.8))
  }

  // The moment a star is charted: a flash, and a ring going out.
  const light = glow(c)
  for (const { star, at: start } of marks.flares) {
    const t = (now - start) / 1800
    if (t < 0 || t >= 1) continue
    const at = place(star)
    const r = coreOf(f, chart.stars[star], 1)
    ring(at.x, at.y, r + 4 + (1 - (1 - t) ** 3) * 46, fade(c.star, (1 - t) ** 2), 1.5)
    const size = r * 26 * (1 - t) ** 2
    ctx.globalCompositeOperation = 'lighter'
    ctx.drawImage(light, at.x - size / 2, at.y - size / 2, size, size)
    ctx.globalCompositeOperation = 'source-over'
  }
}

/** The nearest star to a point on screen, if one is close enough. */
/** How far in from the rim the spectrum starts, and reaches at most, in pixels. */
const SPECTRUM_GAP = 3
const SPECTRUM_REACH = 30

/**
 * The spectrum of what's playing, round the inside of the rim: the lowest notes at the top, and
 * higher ones down both sides to the highest at the bottom. Like the rim, a galaxy has none.
 */
function paintSpectrum(
  ctx: CanvasRenderingContext2D,
  f: Frame,
  c: Colors,
  { levels, peaks }: { levels: Float32Array; peaks: Float32Array },
) {
  const reach = Math.min(SPECTRUM_REACH, f.scale * 0.08)
  const inward = (pixels: number) => 1 - pixels / f.scale
  const step = Math.PI / levels.length
  ctx.globalAlpha = 1 - f.lift
  for (let i = 0; i < levels.length; i++) {
    // Eased, so the loud moments stand out from the rest.
    const [level, peak] = [levels[i] ** 1.6, peaks[i] ** 1.6]
    for (const side of [1, -1]) {
      const [from, to] = [side * (i + 0.25) * step, side * (i + 0.75) * step]
      if (level > 0.01) {
        const [outer, inner] = [inward(SPECTRUM_GAP), inward(SPECTRUM_GAP + level * reach)]
        const corners = [polar(f, from, outer), polar(f, to, outer), polar(f, to, inner)]
        ctx.fillStyle = fade(c.data, 0.1 + 0.4 * level)
        ctx.beginPath()
        ctx.moveTo(corners[0].x, corners[0].y)
        for (const at of [...corners.slice(1), polar(f, from, inner)]) ctx.lineTo(at.x, at.y)
        ctx.fill()
      }
      if (peak > 0.02) {
        const r = inward(SPECTRUM_GAP + peak * reach + 2)
        const [a, b] = [polar(f, from, r), polar(f, to, r)]
        ctx.strokeStyle = fade(c.data, 0.3 + 0.5 * peak)
        ctx.lineWidth = 1.2
        ctx.beginPath()
        ctx.moveTo(a.x, a.y)
        ctx.lineTo(b.x, b.y)
        ctx.stroke()
      }
    }
  }
  ctx.globalAlpha = 1
}

export function nearest(places: Float32Array, x: number, y: number, within = 11) {
  let best: number | null = null
  let closest = within * within
  for (let i = 0; i < places.length / 2; i++) {
    const dx = places[2 * i] - x
    const dy = places[2 * i + 1] - y
    const d = dx * dx + dy * dy
    if (d < closest) [best, closest] = [i, d]
  }
  return best
}
