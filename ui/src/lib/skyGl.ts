import type { Colors, Frame } from './paintSky'
import { EYE, GLOW, HALO, SPREAD, TWIST, awayOf, grow, scatterOf } from './paintSky'
import type { Chart } from './sky'
import { brightness } from './stars'
import type { Sky } from './state'

// The stars of the star field, drawn by the graphics card: every one in a single draw, however
// many there are and however the view moves. Where each one goes is worked out the same way as
// in paintSky.ts, which finds them again for the mouse and draws what's around them. In a
// galaxy, a faint glow around each album adds up to a haze along the arms.

/** Where a point is on screen, the same as `project` in paintSky.ts. */
const PLACE = /* glsl */ `
uniform vec2 u_canvas;
uniform vec2 u_center;
uniform vec2 u_view;
uniform float u_scale;
uniform vec4 u_angles;
uniform float u_lift;

const float TWIST = ${TWIST.toFixed(4)};
const float HALO = ${HALO.toFixed(4)};
const float EYE = ${EYE.toFixed(4)};

/** How far above or below the middle of the galaxy, for a place on the chart. */
float height(vec2 middle, float scatter, float away) {
  float thick = HALO * (0.45 + 1.4 * exp(-pow(length(middle) / 0.3, 2.0)));
  return u_lift * scatter * thick * away;
}

/** Where it is on screen in pixels, and how much nearer than the middle. */
vec3 place(vec2 p, float z) {
  // Wound into an arm, the farther out the more.
  float t = TWIST * u_lift * length(p);
  vec2 q = vec2(p.x * cos(t) - p.y * sin(t), p.x * sin(t) + p.y * cos(t));
  // Turned, tilted and seen in perspective.
  vec2 d = q - u_view;
  float sinTilt = u_angles.x, cosTilt = u_angles.y, sinTurn = u_angles.z, cosTurn = u_angles.w;
  float rx = d.x * cosTurn - d.y * sinTurn;
  float ry = d.x * sinTurn + d.y * cosTurn;
  float far = -ry * sinTilt - z * cosTilt;
  float near = EYE / max(0.3, EYE + far);
  return vec3(u_center + vec2(rx, ry * cosTilt - z * sinTilt) * u_scale * near, near);
}

vec4 clip(vec2 s) {
  return vec4(s.x / u_canvas.x * 2.0 - 1.0, 1.0 - s.y / u_canvas.y * 2.0, 0.0, 1.0);
}
`

const STAR_VERTEX = /* glsl */ `#version 300 es
in vec2 a_pos;
in vec2 a_middle;
in float a_scatter;
in float a_away;
in float a_size;
in float a_shade;
in float a_bright;
in float a_new;

uniform float u_spread;
uniform float u_ping;
uniform float u_uncovered;
uniform float u_grow;
uniform float u_reveal;
uniform float u_dpr;

out float v_kind;
out float v_bright;
out float v_core;
out float v_diameter;
out float v_fog;
out float v_ping;

const float GLOW_BASE = ${GLOW[0].toFixed(4)};
const float GLOW_BRIGHT = ${GLOW[1].toFixed(4)};
${PLACE}

void main() {
  float lit = step(0.0, a_bright);
  float b = max(a_bright, 0.0);

  // Constellations open up when zoomed in.
  vec3 s = place(a_middle + (a_pos - a_middle) * u_spread, height(a_middle, a_scatter, a_away));
  float near = s.z;
  gl_Position = clip(s.xy);

  float core = mix(0.8, 1.15 + 1.6 * b, lit) * a_size * u_grow * near;
  float glow = core * (GLOW_BASE + GLOW_BRIGHT * b);
  float spikes = b > 0.78 ? core * (2.5 + 14.0 * (b - 0.78)) * 2.0 : 0.0;
  float diameter = mix(2.0 * core + 2.0, max(glow, spikes) + 2.0, lit);

  // Uncovered by the opening sweep, clockwise from the top. Its beam is straight, so in a galaxy
  // it goes by where a star has been wound to.
  float angle = mod(atan(a_pos.x, -a_pos.y) + TWIST * u_lift * length(a_pos), 6.2831853);
  float shown = step(angle, u_reveal * 6.2831853);
  // Music just found waits for the sonar to reach it.
  float out_ = length(a_pos);
  shown *= 1.0 - step(0.5, a_new) * step(u_uncovered, out_);

  // The sonar lights up what it passes, and a little behind it.
  float ping = 0.0;
  if (u_ping > 0.0) {
    float behind = u_ping - out_;
    ping = behind >= 0.0 ? exp(-behind / 0.05) : exp(-pow(behind / 0.008, 2.0));
  }
  v_ping = ping;
  core *= 1.0 + 0.8 * ping;
  diameter *= 1.0 + 0.8 * ping;

  gl_PointSize = diameter * u_dpr;
  // A point is never smaller than a pixel, so one that isn't shown goes off the canvas.
  if (shown < 0.5) gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
  v_kind = lit > 0.5 ? 2.0 : a_shade;
  v_bright = b;
  v_core = core;
  v_diameter = diameter;
  // In a galaxy, farther dust is fainter.
  v_fog = mix(1.0, clamp(0.45 + (near - 0.72) / 0.14 * 0.2, 0.45, 1.05), step(0.02, u_lift));
}
`

const STAR_FRAGMENT = /* glsl */ `#version 300 es
precision mediump float;

in float v_kind;
in float v_bright;
in float v_core;
in float v_diameter;
in float v_fog;
in float v_ping;

uniform vec3 u_uncharted;
uniform vec3 u_foreground;
uniform vec3 u_star;
uniform vec3 u_faded;
uniform vec3 u_data;
/** 1 when the sky is ink on paper, in light mode, and 0 when it's light on the night. */
uniform float u_paper;

out vec4 color;

const float GLOW_BASE = ${GLOW[0].toFixed(4)};
const float GLOW_BRIGHT = ${GLOW[1].toFixed(4)};

void main() {
  vec2 at = (gl_PointCoord - 0.5) * v_diameter;
  float d = length(at);
  float disc = clamp(v_core + 0.5 - d, 0.0, 1.0);

  if (v_kind < 1.5) {
    // Dust, in two shades.
    vec3 shade = v_kind < 0.5 ? u_uncharted : mix(u_uncharted, u_foreground, 0.3);
    // Brighter and bluer as the sonar passes.
    shade = mix(shade, u_data, v_ping * 0.8);
    float alpha = min(1.0, (v_kind < 0.5 ? 0.5 : 0.85) * v_fog + v_ping * 0.6) * disc;
    color = vec4(shade * alpha, alpha);
    return;
  }

  float b = v_bright;
  float reach = v_core * (GLOW_BASE + GLOW_BRIGHT * b) * 0.5;
  float t = d / reach;

  // Those heard in the last week or so shine with four points.
  float points = 0.0;
  if (b > 0.78) {
    float spikeLength = v_core * (2.5 + 14.0 * (b - 0.78));
    float spikeWidth = max(0.6, v_core * 0.28) * 0.5;
    float across = min(abs(at.x), abs(at.y));
    float along = max(abs(at.x), abs(at.y));
    float spike = clamp(spikeWidth + 0.5 - across, 0.0, 1.0) * step(along, spikeLength);
    points = spike * min(0.85, (b - 0.78) * 4.0);
  }
  // The star itself covers what's behind it.
  vec3 middle = mix(u_faded, u_star, b);

  if (u_paper > 0.5) {
    // On paper nothing can glow, so it's drawn in ink, like a printed star chart: a dot as dark
    // as it's bright, a faint wash of color around it, and its points in ink too.
    float wash = t < 0.18 ? mix(0.9, 0.32, t / 0.18)
      : t < 0.5 ? mix(0.32, 0.06, (t - 0.18) / 0.32)
      : t < 1.0 ? mix(0.06, 0.0, (t - 0.5) / 0.5)
      : 0.0;
    wash = wash * (0.1 + 0.4 * b) * 0.6 + v_ping * 0.5 * clamp(1.0 - t, 0.0, 1.0);
    vec4 ink = vec4(u_star * points, points) + vec4(u_data * wash, wash) * (1.0 - points);
    color = vec4(middle, 1.0) * disc + ink * (1.0 - disc);
    return;
  }

  // The soft light around it, which adds up where stars are close.
  vec3 light = t < 0.18 ? mix(u_star * 0.9, u_data * 0.32, t / 0.18)
    : t < 0.5 ? mix(u_data * 0.32, u_data * 0.06, (t - 0.18) / 0.32)
    : t < 1.0 ? mix(u_data * 0.06, vec3(0.0), (t - 0.5) / 0.5)
    : vec3(0.0);
  light *= 0.1 + 0.4 * b;
  light += u_data * v_ping * 0.5 * clamp(1.0 - t, 0.0, 1.0);
  light += u_star * points;
  color = vec4(middle * disc + light * (1.0 - disc), disc);
}
`

const HAZE_VERTEX = /* glsl */ `#version 300 es
in vec2 a_middle;
in float a_scatter;
in float a_away;
in float a_count;

uniform float u_dpr;
uniform float u_zoom;
uniform float u_reveal;

out float v_away;
out float v_strength;
${PLACE}

void main() {
  vec3 s = place(a_middle, height(a_middle, a_scatter, a_away));
  gl_Position = clip(s.xy);
  // Wider for bigger albums, and in proportion to the galaxy, within what a point can be.
  float reach = (0.045 + 0.01 * sqrt(a_count)) * u_scale * s.z;
  gl_PointSize = min(2.0 * reach * u_dpr, 1000.0);
  v_away = a_away;
  // It fades as the view comes close, where the stars themselves are enough.
  v_strength = u_lift * clamp(2.5 / u_zoom, 0.0, 1.0) * (0.6 + 0.4 * sqrt(a_count / 12.0));

  // It comes in behind the opening sweep with the stars, fading in as the beam goes by.
  float angle = mod(atan(a_middle.x, -a_middle.y) + TWIST * u_lift * length(a_middle), 6.2831853);
  float behind = u_reveal * 6.2831853 - angle;
  if (behind < 0.0) gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
  v_strength *= u_reveal >= 1.0 ? 1.0 : clamp(behind / 0.8, 0.0, 1.0);
}
`

const HAZE_FRAGMENT = /* glsl */ `#version 300 es
precision mediump float;

in float v_away;
in float v_strength;

uniform vec3 u_uncharted;
uniform vec3 u_data;
uniform float u_paper;

out vec4 color;

void main() {
  float d = length(gl_PointCoord - 0.5) * 2.0;
  // Soft all the way to its edge.
  float alpha = exp(-d * d * 4.0) * (1.0 - smoothstep(0.8, 1.0, d)) * 0.07 * v_strength;
  // Bluer where the music is heard, dimmer and greyer where it's forgotten.
  vec3 tint = mix(u_data, u_uncharted, v_away) * (1.2 - 0.5 * v_away);
  // Light adds up on the night. On paper it's a wash of ink instead, which covers, and half as
  // strong, or it looks like smudges.
  alpha *= 1.0 - 0.5 * u_paper;
  color = vec4(tint * alpha, alpha * u_paper);
}
`

/** Spreads the haze, drawn small, over the whole canvas. */
const SPREAD_VERTEX = /* glsl */ `#version 300 es
out vec2 v_at;
void main() {
  // One triangle that covers the canvas.
  vec2 corner = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
  v_at = corner;
  gl_Position = vec4(corner * 2.0 - 1.0, 0.0, 1.0);
}
`

const SPREAD_FRAGMENT = /* glsl */ `#version 300 es
precision mediump float;
in vec2 v_at;
uniform sampler2D u_haze;
out vec4 color;
void main() {
  color = texture(u_haze, v_at);
}
`

/** The haze is soft, so a quarter of the size in each direction loses nothing. */
const HAZE_SCALE = 4

const rgb = (hex: string) => {
  const value = Number.parseInt(hex.slice(1), 16)
  return [((value >> 16) & 255) / 255, ((value >> 8) & 255) / 255, (value & 255) / 255]
}

function compile(gl: WebGL2RenderingContext, kind: number, source: string) {
  const shader = gl.createShader(kind)
  if (!shader) throw new Error('No shader')
  gl.shaderSource(shader, source)
  gl.compileShader(shader)
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    throw new Error(gl.getShaderInfoLog(shader) ?? 'The stars could not be drawn')
  }
  return shader
}

/** A program with its own buffers, kept in a vertex array of its own. */
class Pass {
  readonly program: WebGLProgram
  readonly vertices: WebGLVertexArrayObject
  private gl: WebGL2RenderingContext
  private buffers = new Map<string, WebGLBuffer>()
  private uniforms = new Map<string, WebGLUniformLocation | null>()

  constructor(gl: WebGL2RenderingContext, vertex: string, fragment: string) {
    this.gl = gl
    const program = gl.createProgram()
    gl.attachShader(program, compile(gl, gl.VERTEX_SHADER, vertex))
    gl.attachShader(program, compile(gl, gl.FRAGMENT_SHADER, fragment))
    gl.linkProgram(program)
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      throw new Error(gl.getProgramInfoLog(program) ?? 'The stars could not be drawn')
    }
    this.program = program
    this.vertices = gl.createVertexArray()
  }

  fill(name: string, data: Float32Array, size: number) {
    const { gl } = this
    const at = gl.getAttribLocation(this.program, name)
    if (at < 0) return
    let buffer = this.buffers.get(name)
    if (!buffer) {
      buffer = gl.createBuffer()
      this.buffers.set(name, buffer)
    }
    gl.bindVertexArray(this.vertices)
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer)
    gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW)
    gl.enableVertexAttribArray(at)
    gl.vertexAttribPointer(at, size, gl.FLOAT, false, 0, 0)
    gl.bindVertexArray(null)
  }

  uniform(name: string) {
    if (!this.uniforms.has(name)) {
      this.uniforms.set(name, this.gl.getUniformLocation(this.program, name))
    }
    return this.uniforms.get(name) ?? null
  }

  /** Where the view is, for `place`. */
  look(f: Frame) {
    const { gl } = this
    gl.useProgram(this.program)
    gl.uniform2f(this.uniform('u_canvas'), f.w, f.h)
    gl.uniform2f(this.uniform('u_center'), f.cx, f.cy)
    gl.uniform2f(this.uniform('u_view'), f.view.x, f.view.y)
    gl.uniform1f(this.uniform('u_scale'), f.scale)
    gl.uniform4f(this.uniform('u_angles'), f.sinTilt, f.cosTilt, f.sinTurn, f.cosTurn)
    gl.uniform1f(this.uniform('u_lift'), f.lift)
  }
}

/** Draws the stars on a canvas of their own. */
export class StarLayer {
  readonly canvas: HTMLCanvasElement
  private gl: WebGL2RenderingContext
  private stars: Pass
  private haze: Pass
  private spread: Pass
  private order: WebGLBuffer
  /** Where the haze is drawn small, and its size. */
  private hazeTexture: WebGLTexture
  private hazeBuffer: WebGLFramebuffer
  private hazeSize = [0, 0]
  private chart: Chart | null = null
  private sky: Sky | null = null
  private count = 0
  private albums = 0
  private waiting: boolean[] | null = null

  constructor(canvas: HTMLCanvasElement) {
    const gl = canvas.getContext('webgl2', { premultipliedAlpha: true, antialias: false })
    if (!gl) throw new Error('This computer can’t draw the stars')
    this.gl = gl
    this.canvas = canvas
    this.stars = new Pass(gl, STAR_VERTEX, STAR_FRAGMENT)
    this.haze = new Pass(gl, HAZE_VERTEX, HAZE_FRAGMENT)
    this.spread = new Pass(gl, SPREAD_VERTEX, SPREAD_FRAGMENT)
    this.order = gl.createBuffer()
    this.hazeTexture = gl.createTexture()
    this.hazeBuffer = gl.createFramebuffer()
  }

  /** The small canvas for the haze, the right size for this one. */
  private hazeTarget() {
    const { gl } = this
    const size = [this.canvas.width, this.canvas.height].map((n) => Math.ceil(n / HAZE_SCALE))
    if (size[0] !== this.hazeSize[0] || size[1] !== this.hazeSize[1]) {
      gl.bindTexture(gl.TEXTURE_2D, this.hazeTexture)
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, size[0], size[1], 0, gl.RGBA, gl.UNSIGNED_BYTE, null)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
      gl.bindFramebuffer(gl.FRAMEBUFFER, this.hazeBuffer)
      gl.framebufferTexture2D(
        gl.FRAMEBUFFER,
        gl.COLOR_ATTACHMENT0,
        gl.TEXTURE_2D,
        this.hazeTexture,
        0,
      )
      gl.bindFramebuffer(gl.FRAMEBUFFER, null)
      this.hazeSize = size
    }
    return size
  }

  /**
   * Where the stars are, which are charted, and which wait for the sonar, as new music it found.
   * Each only when it changed.
   */
  show(chart: Chart, sky: Sky, waiting: boolean[] | null) {
    const { gl } = this
    if (chart !== this.chart) {
      const n = chart.stars.length
      const [pos, middle, size, shade] = [
        new Float32Array(2 * n),
        new Float32Array(2 * n),
        new Float32Array(n),
        new Float32Array(n),
      ]
      for (const [i, star] of chart.stars.entries()) {
        const placed = chart.albums[star.album]
        pos.set([star.x, star.y], 2 * i)
        middle.set([placed.x, placed.y], 2 * i)
        size[i] = star.size
        shade[i] = (star.track * 2654435761) % 7 < 2 ? 1 : 0
      }
      const scatter = scatterOf(chart)
      this.stars.fill('a_pos', pos, 2)
      this.stars.fill('a_middle', middle, 2)
      this.stars.fill('a_scatter', scatter, 1)
      this.stars.fill('a_size', size, 1)
      this.stars.fill('a_shade', shade, 1)
      this.count = n

      const albums = chart.albums.length
      const [centers, heights, counts] = [
        new Float32Array(2 * albums),
        new Float32Array(albums),
        new Float32Array(albums),
      ]
      for (const [i, placed] of chart.albums.entries()) {
        centers.set([placed.x, placed.y], 2 * i)
        heights[i] = scatter[placed.first]
        counts[i] = placed.count
      }
      this.haze.fill('a_middle', centers, 2)
      this.haze.fill('a_scatter', heights, 1)
      this.haze.fill('a_count', counts, 1)
      this.albums = albums
    }
    if (chart !== this.chart || sky !== this.sky) {
      const bright = new Float32Array(chart.stars.length)
      const away = awayOf(chart, sky)
      const eachAway = new Float32Array(chart.stars.length)
      for (const [i, star] of chart.stars.entries()) {
        const heardAt = sky.heard.get(star.track)
        bright[i] = heardAt === undefined ? -1 : brightness(heardAt, sky.now)
        eachAway[i] = away[star.album]
      }
      this.stars.fill('a_bright', bright, 1)
      this.stars.fill('a_away', eachAway, 1)
      this.haze.fill('a_away', away, 1)
      // Dust first, then charted stars, the brightest last, so they're on top.
      const indices = [...bright.keys()].toSorted((a, b) => bright[a] - bright[b])
      gl.bindVertexArray(this.stars.vertices)
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, this.order)
      gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint32Array(indices), gl.STATIC_DRAW)
      gl.bindVertexArray(null)
    }
    if (chart !== this.chart || waiting !== this.waiting) {
      const flags = new Float32Array(chart.stars.length)
      if (waiting?.length === flags.length)
        for (const [i, is] of waiting.entries()) flags[i] = is ? 1 : 0
      this.stars.fill('a_new', flags, 1)
      this.waiting = waiting
    }
    this.chart = chart
    this.sky = sky
  }

  /** `sonar` says how far out the sonar is, if it's out, and how far new stars are uncovered. */
  draw(
    f: Frame,
    c: Colors,
    reveal: number,
    dpr: number,
    sonar: { radius: number | null; uncovered: number } | null = null,
  ) {
    const { gl } = this
    gl.viewport(0, 0, this.canvas.width, this.canvas.height)
    gl.clearColor(0, 0, 0, 0)
    gl.clear(gl.COLOR_BUFFER_BIT)
    if (this.count === 0) return
    gl.enable(gl.BLEND)
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA)

    // The haze first, behind the stars, and only in a galaxy. It's drawn small, then spread.
    if (f.lift > 0.02) {
      const [w, h] = this.hazeTarget()
      gl.bindFramebuffer(gl.FRAMEBUFFER, this.hazeBuffer)
      gl.viewport(0, 0, w, h)
      gl.clear(gl.COLOR_BUFFER_BIT)
      const { haze, spread } = this
      haze.look(f)
      gl.uniform1f(haze.uniform('u_dpr'), dpr / HAZE_SCALE)
      gl.uniform1f(haze.uniform('u_zoom'), f.view.zoom)
      gl.uniform1f(haze.uniform('u_reveal'), reveal)
      gl.uniform3fv(haze.uniform('u_uncharted'), rgb(c.uncharted))
      gl.uniform3fv(haze.uniform('u_data'), rgb(c.data))
      gl.uniform1f(haze.uniform('u_paper'), c.paper ? 1 : 0)
      gl.bindVertexArray(haze.vertices)
      gl.drawArrays(gl.POINTS, 0, this.albums)
      gl.bindFramebuffer(gl.FRAMEBUFFER, null)
      gl.viewport(0, 0, this.canvas.width, this.canvas.height)
      gl.useProgram(spread.program)
      gl.activeTexture(gl.TEXTURE0)
      gl.bindTexture(gl.TEXTURE_2D, this.hazeTexture)
      gl.uniform1i(spread.uniform('u_haze'), 0)
      gl.bindVertexArray(spread.vertices)
      gl.drawArrays(gl.TRIANGLES, 0, 3)
    }

    const { stars } = this
    stars.look(f)
    gl.uniform1f(stars.uniform('u_spread'), SPREAD(f))
    gl.uniform1f(stars.uniform('u_grow'), grow(f))
    gl.uniform1f(stars.uniform('u_reveal'), reveal)
    gl.uniform1f(stars.uniform('u_dpr'), dpr)
    gl.uniform1f(stars.uniform('u_ping'), sonar?.radius ?? -1)
    gl.uniform1f(stars.uniform('u_uncovered'), sonar ? sonar.uncovered : 99)
    gl.uniform3fv(stars.uniform('u_uncharted'), rgb(c.uncharted))
    gl.uniform3fv(stars.uniform('u_foreground'), rgb(c.foreground))
    gl.uniform3fv(stars.uniform('u_star'), rgb(c.star))
    gl.uniform3fv(stars.uniform('u_faded'), rgb(c.starFaded))
    gl.uniform3fv(stars.uniform('u_data'), rgb(c.data))
    gl.uniform1f(stars.uniform('u_paper'), c.paper ? 1 : 0)
    gl.bindVertexArray(stars.vertices)
    gl.drawElements(gl.POINTS, this.count, gl.UNSIGNED_INT, 0)
    gl.bindVertexArray(null)
  }
}
