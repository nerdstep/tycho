import { HUB, REGIONS, type Chart, type Star } from './sky'
import { brightness } from './stars'
import type { Sky } from './state'

// Draws the star field on two canvases: one with the sky, drawn again only when it changes or
// moves, and one in front with what moves on its own, like the star that's playing.

export interface View {
  zoom: number
  /** The point of the chart in the middle of the canvas. */
  x: number
  y: number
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
}

export const MOST_ZOOM = 24
/** Room around the rim for the names of regions. */
const MARGIN = 1.25
/** Left free at the bottom for the legend, if there's room. */
const LEGEND = 40

export function frameOf(w: number, h: number, view: View): Frame {
  const high = h > 420 ? h - LEGEND : h
  const scale = (Math.min(w, high) / 2 / MARGIN) * view.zoom
  return { w, h, view, scale, cx: w / 2, cy: high / 2 }
}

export const toScreen = (f: Frame, x: number, y: number) => ({
  x: f.cx + (x - f.view.x) * f.scale,
  y: f.cy + (y - f.view.y) * f.scale,
})

export const toChart = (f: Frame, x: number, y: number) => ({
  x: f.view.x + (x - f.cx) / f.scale,
  y: f.view.y + (y - f.cy) / f.scale,
})

/** The palette, from styles.css. */
export interface Colors {
  background: string
  foreground: string
  muted: string
  border: string
  input: string
  data: string
  dataTrack: string
  primary: string
  uncharted: string
  star: string
  starFaded: string
}

export function colors(): Colors {
  const style = getComputedStyle(document.documentElement)
  const get = (name: string) => style.getPropertyValue(`--${name}`).trim()
  return {
    background: get('background'),
    foreground: get('foreground'),
    muted: get('muted-foreground'),
    border: get('border'),
    input: get('input'),
    data: get('data'),
    dataTrack: get('data-track'),
    primary: get('primary'),
    uncharted: get('uncharted'),
    star: get('star'),
    starFaded: get('star-faded'),
  }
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
const spread = (f: Frame) => 1 + 0.6 * Math.log2(f.view.zoom)

/** Where a star is on screen. */
export function starAt(f: Frame, chart: Chart, i: number) {
  const star = chart.stars[i]
  const placed = chart.albums[star.album]
  const open = spread(f)
  return toScreen(f, placed.x + (star.x - placed.x) * open, placed.y + (star.y - placed.y) * open)
}

/** How far an album's stars go from its middle, on screen. */
export const reachOf = (f: Frame, chart: Chart, album: number) =>
  chart.albums[album].radius * f.scale * spread(f)

/** Stars get a little bigger when zoomed in, but not as much as the space between them. */
const grow = (f: Frame) => Math.min(3.2, f.view.zoom ** 0.5)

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

/** Text along a circle, centered on `angle`. It's turned around on the lower half to be read. */
function curved(
  ctx: CanvasRenderingContext2D,
  text: string,
  middle: { x: number; y: number },
  radius: number,
  angle: number,
) {
  const flip = angle > Math.PI / 2 && angle < (3 * Math.PI) / 2
  const way = flip ? -1 : 1
  const chars = text.split('')
  const widths = chars.map((char) => ctx.measureText(char).width)
  let along = angle - (way * widths.reduce((sum, w) => sum + w, 0)) / radius / 2
  ctx.textAlign = 'center'
  ctx.textBaseline = 'middle'
  for (const [i, char] of chars.entries()) {
    const turn = along + (way * widths[i]) / radius / 2
    ctx.save()
    ctx.translate(middle.x + Math.sin(turn) * radius, middle.y - Math.cos(turn) * radius)
    ctx.rotate(turn + (flip ? Math.PI : 0))
    ctx.fillText(char, 0, 0)
    ctx.restore()
    along += (way * widths[i]) / radius
  }
  ctx.textBaseline = 'alphabetic'
}

const isUpper = (angle: number) => !(angle > Math.PI / 2 && angle < (3 * Math.PI) / 2)

export interface Scene {
  chart: Chart
  sky: Sky
  c: Colors
  /** Albums that the front canvas names, so the sky leaves them out. */
  named?: (number | null)[]
}

/**
 * The sky itself. `reveal` from 0 to 1 says how much of the circle the opening sweep has
 * uncovered. Where each star ends up on screen goes into `places`, or NaN if it's outside.
 */
export function paintBase(
  ctx: CanvasRenderingContext2D,
  f: Frame,
  scene: Scene,
  reveal: number,
  places: Float32Array,
) {
  const { chart, sky, c } = scene
  const { w, h, scale } = f
  ctx.clearRect(0, 0, w, h)
  const middle = toScreen(f, 0, 0)
  const rim = scale

  // The face of the chart, a little lighter than the night around it.
  const face = ctx.createRadialGradient(middle.x, middle.y, 0, middle.x, middle.y, rim)
  face.addColorStop(0, mix(c.input, c.background, 0.42))
  face.addColorStop(0.7, mix(c.input, c.background, 0.16))
  face.addColorStop(1, mix(c.input, c.background, 0.1))
  ctx.fillStyle = face
  ctx.beginPath()
  ctx.arc(middle.x, middle.y, rim, 0, 2 * Math.PI)
  ctx.fill()
  const behind = mix(c.input, c.background, 0.2)
  const shown = Math.min(1, reveal * 1.6)
  ctx.globalAlpha = shown

  // A ring for each decade, and one around the albums without a year.
  ctx.lineWidth = 1
  for (const ring of chart.rings) {
    ctx.strokeStyle = fade(c.data, ring.year % 50 === 0 ? 0.16 : 0.09)
    ctx.beginPath()
    ctx.arc(middle.x, middle.y, ring.radius * scale, 0, 2 * Math.PI)
    ctx.stroke()
  }
  ctx.setLineDash([2, 4])
  ctx.strokeStyle = fade(c.data, 0.14)
  ctx.beginPath()
  ctx.arc(middle.x, middle.y, HUB * scale, 0, 2 * Math.PI)
  ctx.stroke()
  ctx.setLineDash([])

  // Between the regions.
  const spoke = (angle: number, from: number, alpha: number) => {
    ctx.strokeStyle = fade(c.muted, alpha)
    ctx.beginPath()
    ctx.moveTo(middle.x + Math.sin(angle) * from * scale, middle.y - Math.cos(angle) * from * scale)
    ctx.lineTo(middle.x + Math.sin(angle) * rim, middle.y - Math.cos(angle) * rim)
    ctx.stroke()
  }
  for (const [i, wedge] of chart.wedges.entries()) {
    if (i > 0) spoke((wedge.from + chart.wedges[i - 1].to) / 2, HUB, 0.07)
  }
  const first = chart.wedges[0]
  const last = chart.wedges.at(-1)
  if (first && last) {
    spoke(first.from, HUB, 0.14)
    spoke(last.to, HUB, 0.14)
  }
  ctx.globalAlpha = 1

  // The stars, uncovered by the sweep while it lasts.
  ctx.save()
  if (reveal < 1) {
    ctx.beginPath()
    ctx.moveTo(middle.x, middle.y)
    ctx.arc(middle.x, middle.y, rim * 2, -Math.PI / 2, -Math.PI / 2 + reveal * 2 * Math.PI)
    ctx.closePath()
    ctx.clip()
  }
  const lit: [number, number][] = []
  // Uncharted stars in two shades, so the dust isn't flat.
  const dust = [new Path2D(), new Path2D()]
  for (const [i, star] of chart.stars.entries()) {
    const at = starAt(f, chart, i)
    if (at.x < -40 || at.y < -40 || at.x > w + 40 || at.y > h + 40) {
      places[2 * i] = Number.NaN
      continue
    }
    places[2 * i] = at.x
    places[2 * i + 1] = at.y
    const heardAt = sky.heard.get(star.track)
    if (heardAt !== undefined) {
      lit.push([i, brightness(heardAt, sky.now)])
      continue
    }
    const r = coreOf(f, star, null)
    const shade = dust[(star.track * 2654435761) % 7 < 2 ? 1 : 0]
    shade.moveTo(at.x + r, at.y)
    shade.arc(at.x, at.y, r, 0, 2 * Math.PI)
  }
  ctx.fillStyle = fade(c.uncharted, 0.5)
  ctx.fill(dust[0])
  ctx.fillStyle = mix(c.foreground, c.uncharted, 0.3, 0.85)
  ctx.fill(dust[1])

  // Charted stars, the brightest last. Their light adds up where they're close.
  lit.sort((a, b) => a[1] - b[1])
  const light = glow(c)
  ctx.globalCompositeOperation = 'lighter'
  for (const [i, bright] of lit) {
    const r = coreOf(f, chart.stars[i], bright)
    const size = r * (5 + 5 * bright)
    ctx.globalAlpha = 0.18 + 0.55 * bright
    ctx.drawImage(light, places[2 * i] - size / 2, places[2 * i + 1] - size / 2, size, size)
  }
  ctx.globalAlpha = 1
  ctx.globalCompositeOperation = 'source-over'
  for (const [i, bright] of lit) {
    const [x, y] = [places[2 * i], places[2 * i + 1]]
    const r = coreOf(f, chart.stars[i], bright)
    ctx.fillStyle = mix(c.star, c.starFaded, bright)
    ctx.beginPath()
    ctx.arc(x, y, r, 0, 2 * Math.PI)
    ctx.fill()
    // Those heard in the last week or so shine with four points.
    if (bright > 0.78) {
      const reach = r * (2.5 + 14 * (bright - 0.78))
      ctx.strokeStyle = fade(c.star, Math.min(0.85, (bright - 0.78) * 4))
      ctx.lineWidth = Math.max(0.6, r * 0.28)
      ctx.beginPath()
      ctx.moveTo(x - reach, y)
      ctx.lineTo(x + reach, y)
      ctx.moveTo(x, y - reach)
      ctx.lineTo(x, y + reach)
      ctx.stroke()
    }
  }
  ctx.restore()

  // The names of albums, once there's room for them.
  if (f.view.zoom >= 2.2 && reveal >= 1) albumNames(ctx, f, scene, behind)

  // The rim: a tick for each artist, and how much of each region is charted.
  ctx.globalAlpha = shown
  ctx.strokeStyle = c.border
  ctx.lineWidth = 1
  ctx.beginPath()
  ctx.arc(middle.x, middle.y, rim, 0, 2 * Math.PI)
  ctx.stroke()
  for (const wedge of chart.wedges) {
    for (const artist of wedge.artists) {
      let most = -1
      for (const track of artist.tracks) {
        const heardAt = sky.heard.get(track)
        if (heardAt !== undefined) most = Math.max(most, brightness(heardAt, sky.now))
      }
      const long = Math.min(11, 2.5 + 2.2 * Math.log2(1 + artist.tracks.length))
      const [sin, cos] = [Math.sin(artist.angle), Math.cos(artist.angle)]
      ctx.strokeStyle = most < 0 ? c.input : mix(c.star, c.starFaded, most)
      ctx.beginPath()
      ctx.moveTo(middle.x + sin * (rim + 2), middle.y - cos * (rim + 2))
      ctx.lineTo(middle.x + sin * (rim + 2 + long), middle.y - cos * (rim + 2 + long))
      ctx.stroke()
    }
  }

  const band = rim + 19
  ctx.lineWidth = 2
  for (const wedge of chart.wedges) {
    const charted = wedge.tracks.filter((track) => sky.heard.has(track)).length
    const start = wedge.from - Math.PI / 2
    ctx.strokeStyle = c.dataTrack
    ctx.beginPath()
    ctx.arc(middle.x, middle.y, band, start, wedge.to - Math.PI / 2)
    ctx.stroke()
    if (charted > 0) {
      const share = Math.max(0.004, charted / wedge.tracks.length)
      ctx.strokeStyle = c.data
      ctx.beginPath()
      ctx.arc(middle.x, middle.y, band, start, start + share * (wedge.to - wedge.from))
      ctx.stroke()
    }

    const angle = (wedge.from + wedge.to) / 2
    const room = (wedge.to - wedge.from) * band
    const upper = isUpper(angle)
    ctx.font = `600 11px ${HEADING}`
    ctx.letterSpacing = '2px'
    const name = REGIONS[wedge.region].toUpperCase()
    ctx.fillStyle = c.muted
    if (ctx.measureText(name).width > room + 10) {
      // A narrow region's name goes outward instead, along its middle.
      ctx.font = `600 10px ${HEADING}`
      ctx.letterSpacing = '1px'
      const left = angle > Math.PI
      ctx.save()
      ctx.translate(
        middle.x + Math.sin(angle) * (band + 8),
        middle.y - Math.cos(angle) * (band + 8),
      )
      ctx.rotate(angle + (left ? Math.PI / 2 : -Math.PI / 2))
      ctx.textAlign = left ? 'right' : 'left'
      ctx.textBaseline = 'middle'
      ctx.fillText(name, 0, 0)
      ctx.restore()
      ctx.textBaseline = 'alphabetic'
      continue
    }
    curved(ctx, name, middle, upper ? band + 27 : band + 13, angle)
    ctx.font = `500 10px ${SANS}`
    ctx.letterSpacing = '0.5px'
    const measure = `${charted.toLocaleString('en-US')} of ${wedge.tracks.length.toLocaleString('en-US')}`
    if (ctx.measureText(measure).width < room + 10) {
      ctx.fillStyle = fade(c.data, 0.8)
      curved(ctx, measure, middle, upper ? band + 13 : band + 27, angle)
    }
  }
  ctx.letterSpacing = '0px'

  // The years, up the gap at the top.
  ctx.font = `500 10px ${SANS}`
  ctx.textAlign = 'center'
  ctx.fillStyle = fade(c.data, 0.75)
  let above = Number.POSITIVE_INFINITY
  for (const ring of chart.rings) {
    const y = middle.y - ring.radius * scale
    if (above - y < 16) continue
    above = y
    label(ctx, String(ring.year), middle.x, y + 3.5, behind)
  }
  if (HUB * scale > 26) {
    ctx.fillStyle = fade(c.data, 0.55)
    label(ctx, 'No year', middle.x, middle.y - HUB * scale + 13, behind)
  }
  ctx.globalAlpha = 1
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
    const at = toScreen(f, placed.x, placed.y)
    if (at.x < 0 || at.y < 0 || at.x > f.w || at.y > f.h) return []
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
  /** Stars just charted, and when, by the clock of `paintOver`. */
  flares: { star: number; at: number }[]
  reveal: number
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

  if (marks.reveal < 1) {
    const angle = marks.reveal * 2 * Math.PI - Math.PI / 2
    const trail = ctx.createConicGradient(angle - 0.9, middle.x, middle.y)
    trail.addColorStop(0, fade(c.data, 0))
    trail.addColorStop(0.9 / (2 * Math.PI), fade(c.data, 0.16))
    trail.addColorStop(0.9 / (2 * Math.PI) + 0.001, fade(c.data, 0))
    ctx.fillStyle = trail
    ctx.beginPath()
    ctx.arc(middle.x, middle.y, f.scale, 0, 2 * Math.PI)
    ctx.fill()
    ctx.strokeStyle = fade(c.data, 0.7)
    ctx.lineWidth = 1
    ctx.beginPath()
    ctx.moveTo(middle.x, middle.y)
    ctx.lineTo(middle.x + Math.cos(angle) * f.scale, middle.y + Math.sin(angle) * f.scale)
    ctx.stroke()
    return
  }

  const bright = (i: number) => {
    const heardAt = sky.heard.get(chart.stars[i].track)
    return heardAt === undefined ? null : brightness(heardAt, sky.now)
  }
  const place = (i: number) => starAt(f, chart, i)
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
  const reach = (album: number) => reachOf(f, chart, album)

  // An artist's albums, joined in the order they came out.
  if (marks.hover !== null) {
    const { album } = chart.stars[marks.hover]
    const { artistKey } = chart.albums[album].album
    if (artistKey !== 'variousartists') {
      const theirs = chart.albums
        .filter((placed) => placed.album.artistKey === artistKey)
        .toSorted((a, b) => (a.album.year ?? 0) - (b.album.year ?? 0))
      if (theirs.length > 1) {
        ctx.setLineDash([2, 4])
        ctx.strokeStyle = fade(c.muted, 0.6)
        ctx.lineWidth = 1
        ctx.beginPath()
        for (const [i, placed] of theirs.entries()) {
          const at = toScreen(f, placed.x, placed.y)
          if (i === 0) ctx.moveTo(at.x, at.y)
          else ctx.lineTo(at.x, at.y)
        }
        ctx.stroke()
        ctx.setLineDash([])
      }
    }
    if (album !== marks.chosen) lines(album, fade(c.foreground, 0.4))
  }

  if (marks.chosen !== null) {
    const placed = chart.albums[marks.chosen]
    const at = toScreen(f, placed.x, placed.y)
    lines(marks.chosen, fade(c.foreground, 0.6))
    ctx.setLineDash([3, 3])
    ring(at.x, at.y, reach(marks.chosen) + 9, fade(c.foreground, 0.85))
    ctx.setLineDash([])
  }

  // Today's signal calls out, as if from far away.
  if (marks.signal !== null) {
    const placed = chart.albums[marks.signal]
    const at = toScreen(f, placed.x, placed.y)
    for (let k = 0; k < 3; k++) {
      const phase = (now / 2800 + k / 3) % 1
      ring(
        at.x,
        at.y,
        reach(marks.signal) + 5 + phase * 30,
        fade(c.primary, (1 - phase) ** 1.6 * 0.75),
        1.2,
      )
    }
    ring(at.x, at.y, reach(marks.signal) + 4, fade(c.primary, 0.9), 1.2)
    const right = at.x < f.w - 190
    const x = right ? at.x + reach(marks.signal) + 16 : at.x - reach(marks.signal) - 16
    ctx.textAlign = right ? 'left' : 'right'
    ctx.font = `600 11px ${SANS}`
    ctx.fillStyle = c.primary
    label(ctx, 'Today’s signal', x, at.y - 3, behind)
    ctx.font = `500 12px ${SANS}`
    ctx.fillStyle = c.foreground
    label(ctx, placed.album.title, x, at.y + 12, behind)
  }

  // The star that's playing, in the sights.
  if (marks.playing !== null) {
    const star = chart.stars[marks.playing]
    const at = place(marks.playing)
    const r = coreOf(f, star, bright(marks.playing)) + 7 + Math.sin(now / 450) * 1.2
    lines(star.album, fade(c.data, 0.55))
    ring(at.x, at.y, r, c.data, 1.3)
    const turn = now / 2400
    ctx.beginPath()
    for (let k = 0; k < 4; k++) {
      const angle = turn + (k * Math.PI) / 2
      ctx.moveTo(at.x + Math.cos(angle) * (r + 3), at.y + Math.sin(angle) * (r + 3))
      ctx.lineTo(at.x + Math.cos(angle) * (r + 8), at.y + Math.sin(angle) * (r + 8))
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

  if (marks.hover !== null && marks.hover !== marks.playing) {
    const at = place(marks.hover)
    ring(at.x, at.y, coreOf(f, chart.stars[marks.hover], bright(marks.hover)) + 5, c.foreground)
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
