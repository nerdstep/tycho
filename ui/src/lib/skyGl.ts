import type { Colors, Frame } from './paintSky'
import { GLOW, HALO, SPREAD, TWIST, EYE, grow, scatterOf } from './paintSky'
import type { Chart } from './sky'
import { brightness } from './stars'
import type { Sky } from './state'

// The stars of the star field, drawn by the graphics card: every one in a single draw, however
// many there are and however the view moves. Where each one goes is worked out the same way as
// in paintSky.ts, which finds them again for the mouse and draws what's around them.

const VERTEX = /* glsl */ `#version 300 es
in vec2 a_pos;
in vec2 a_middle;
in float a_scatter;
in float a_size;
in float a_shade;
in float a_bright;

uniform vec2 u_canvas;
uniform vec2 u_center;
uniform vec2 u_view;
uniform float u_scale;
uniform vec4 u_angles;
uniform float u_lift;
uniform float u_spread;
uniform float u_grow;
uniform float u_reveal;
uniform float u_dpr;

out float v_kind;
out float v_bright;
out float v_core;
out float v_diameter;
out float v_fog;

const float TWIST = ${TWIST.toFixed(4)};
const float HALO = ${HALO.toFixed(4)};
const float EYE = ${EYE.toFixed(4)};
const float GLOW_BASE = ${GLOW[0].toFixed(4)};
const float GLOW_BRIGHT = ${GLOW[1].toFixed(4)};

void main() {
  float lit = step(0.0, a_bright);
  float b = max(a_bright, 0.0);

  // Constellations open up when zoomed in.
  vec2 p = a_middle + (a_pos - a_middle) * u_spread;

  // Charted stars heard lately lie in the middle of the galaxy, the rest drift into the halo.
  float thick = HALO * (0.45 + 1.4 * exp(-pow(length(a_pos) / 0.3, 2.0)));
  float away = mix(1.0, 0.05 + 0.75 * ((1.0 - b) / 0.65), lit);
  float z = u_lift * a_scatter * thick * away;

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
  vec2 s = u_center + vec2(rx, ry * cosTilt - z * sinTilt) * u_scale * near;
  gl_Position = vec4(s.x / u_canvas.x * 2.0 - 1.0, 1.0 - s.y / u_canvas.y * 2.0, 0.0, 1.0);

  float core = mix(0.8, 1.15 + 1.6 * b, lit) * a_size * u_grow * near;
  float glow = core * (GLOW_BASE + GLOW_BRIGHT * b);
  float spikes = b > 0.78 ? core * (2.5 + 14.0 * (b - 0.78)) * 2.0 : 0.0;
  float diameter = mix(2.0 * core + 2.0, max(glow, spikes) + 2.0, lit);

  // Uncovered by the opening sweep, clockwise from the top.
  float angle = atan(a_pos.x, -a_pos.y);
  if (angle < 0.0) angle += 6.2831853;
  float shown = step(angle, u_reveal * 6.2831853);

  gl_PointSize = diameter * u_dpr * shown;
  v_kind = lit > 0.5 ? 2.0 : a_shade;
  v_bright = b;
  v_core = core;
  v_diameter = diameter;
  // In a galaxy, farther dust is fainter.
  v_fog = mix(1.0, clamp(0.45 + (near - 0.72) / 0.14 * 0.2, 0.45, 1.05), step(0.02, u_lift));
}
`

const FRAGMENT = /* glsl */ `#version 300 es
precision mediump float;

in float v_kind;
in float v_bright;
in float v_core;
in float v_diameter;
in float v_fog;

uniform vec3 u_uncharted;
uniform vec3 u_foreground;
uniform vec3 u_star;
uniform vec3 u_faded;
uniform vec3 u_data;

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
    float alpha = (v_kind < 0.5 ? 0.5 : 0.85) * v_fog * disc;
    color = vec4(shade * alpha, alpha);
    return;
  }

  float b = v_bright;
  // The soft light around it, which adds up where stars are close.
  float reach = v_core * (GLOW_BASE + GLOW_BRIGHT * b) * 0.5;
  float t = d / reach;
  vec3 light = t < 0.18 ? mix(u_star * 0.9, u_data * 0.32, t / 0.18)
    : t < 0.5 ? mix(u_data * 0.32, u_data * 0.06, (t - 0.18) / 0.32)
    : t < 1.0 ? mix(u_data * 0.06, vec3(0.0), (t - 0.5) / 0.5)
    : vec3(0.0);
  light *= 0.1 + 0.4 * b;

  // Those heard in the last week or so shine with four points.
  if (b > 0.78) {
    float spikeLength = v_core * (2.5 + 14.0 * (b - 0.78));
    float spikeWidth = max(0.6, v_core * 0.28) * 0.5;
    float across = min(abs(at.x), abs(at.y));
    float along = max(abs(at.x), abs(at.y));
    float spike = clamp(spikeWidth + 0.5 - across, 0.0, 1.0) * step(along, spikeLength);
    light += u_star * spike * min(0.85, (b - 0.78) * 4.0);
  }

  // The star itself covers what's behind it.
  vec3 middle = mix(u_faded, u_star, b);
  color = vec4(middle * disc + light * (1.0 - disc), disc);
}
`

const ATTRIBUTES = ['a_pos', 'a_middle', 'a_scatter', 'a_size', 'a_shade', 'a_bright'] as const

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

/** Draws the stars on a canvas of their own. */
export class StarLayer {
  private gl: WebGL2RenderingContext
  private program: WebGLProgram
  private buffers = new Map<string, WebGLBuffer>()
  private order: WebGLBuffer
  private uniforms = new Map<string, WebGLUniformLocation | null>()
  private chart: Chart | null = null
  private sky: Sky | null = null
  private count = 0
  readonly canvas: HTMLCanvasElement

  constructor(canvas: HTMLCanvasElement) {
    const gl = canvas.getContext('webgl2', { premultipliedAlpha: true, antialias: false })
    if (!gl) throw new Error('This computer can’t draw the stars')
    this.gl = gl
    this.canvas = canvas
    const program = gl.createProgram()
    gl.attachShader(program, compile(gl, gl.VERTEX_SHADER, VERTEX))
    gl.attachShader(program, compile(gl, gl.FRAGMENT_SHADER, FRAGMENT))
    gl.linkProgram(program)
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      throw new Error(gl.getProgramInfoLog(program) ?? 'The stars could not be drawn')
    }
    this.program = program
    for (const name of ATTRIBUTES) {
      const buffer = gl.createBuffer()
      this.buffers.set(name, buffer)
    }
    this.order = gl.createBuffer()
  }

  private fill(name: string, data: Float32Array, size: number) {
    const { gl } = this
    const at = gl.getAttribLocation(this.program, name)
    gl.bindBuffer(gl.ARRAY_BUFFER, this.buffers.get(name) ?? null)
    gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW)
    if (at < 0) return
    gl.enableVertexAttribArray(at)
    gl.vertexAttribPointer(at, size, gl.FLOAT, false, 0, 0)
  }

  private uniform(name: string) {
    if (!this.uniforms.has(name)) {
      this.uniforms.set(name, this.gl.getUniformLocation(this.program, name))
    }
    return this.uniforms.get(name) ?? null
  }

  /** Where the stars are, and which are charted. Each only when it changed. */
  show(chart: Chart, sky: Sky) {
    const { gl } = this
    gl.useProgram(this.program)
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
      this.fill('a_pos', pos, 2)
      this.fill('a_middle', middle, 2)
      this.fill('a_scatter', scatterOf(chart), 1)
      this.fill('a_size', size, 1)
      this.fill('a_shade', shade, 1)
      this.count = n
    }
    if (chart !== this.chart || sky !== this.sky) {
      const bright = new Float32Array(chart.stars.length)
      for (const [i, star] of chart.stars.entries()) {
        const heardAt = sky.heard.get(star.track)
        bright[i] = heardAt === undefined ? -1 : brightness(heardAt, sky.now)
      }
      this.fill('a_bright', bright, 1)
      // Dust first, then charted stars, the brightest last, so they're on top.
      const indices = [...bright.keys()].toSorted((a, b) => bright[a] - bright[b])
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, this.order)
      gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint32Array(indices), gl.STATIC_DRAW)
    }
    this.chart = chart
    this.sky = sky
  }

  draw(f: Frame, c: Colors, reveal: number, dpr: number) {
    const { gl } = this
    gl.viewport(0, 0, this.canvas.width, this.canvas.height)
    gl.clearColor(0, 0, 0, 0)
    gl.clear(gl.COLOR_BUFFER_BIT)
    if (this.count === 0) return
    gl.useProgram(this.program)
    gl.enable(gl.BLEND)
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA)
    gl.uniform2f(this.uniform('u_canvas'), f.w, f.h)
    gl.uniform2f(this.uniform('u_center'), f.cx, f.cy)
    gl.uniform2f(this.uniform('u_view'), f.view.x, f.view.y)
    gl.uniform1f(this.uniform('u_scale'), f.scale)
    gl.uniform4f(this.uniform('u_angles'), f.sinTilt, f.cosTilt, f.sinTurn, f.cosTurn)
    gl.uniform1f(this.uniform('u_lift'), f.lift)
    gl.uniform1f(this.uniform('u_spread'), SPREAD(f))
    gl.uniform1f(this.uniform('u_grow'), grow(f))
    gl.uniform1f(this.uniform('u_reveal'), reveal)
    gl.uniform1f(this.uniform('u_dpr'), dpr)
    gl.uniform3fv(this.uniform('u_uncharted'), rgb(c.uncharted))
    gl.uniform3fv(this.uniform('u_foreground'), rgb(c.foreground))
    gl.uniform3fv(this.uniform('u_star'), rgb(c.star))
    gl.uniform3fv(this.uniform('u_faded'), rgb(c.starFaded))
    gl.uniform3fv(this.uniform('u_data'), rgb(c.data))
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, this.order)
    gl.drawElements(gl.POINTS, this.count, gl.UNSIGNED_INT, 0)
  }
}
