import { BLOCK, PRIM, type Core, type Geometry, type LiveGeometry, type PlayState, type Reading, type Sheet } from '../engine/core'
import { Atlas, labelShapes, MusicFont } from './atlas'
import { blockVertex, boxFragment, quadVertex, staffFragment, staffVertex } from './shaders'

type Color = [number, number, number, number]
const rgb = (r: number, g: number, b: number, a = 1): Color => [r / 255, g / 255, b / 255, a]

/** Colours of the terminal version (src/keys.rs and src/app.rs). */
const palette = {
  background: rgb(16, 18, 24),
  staffBackground: rgb(22, 25, 33),
  staff: rgb(92, 98, 114),
  ink: rgb(226, 230, 238),
  playhead: rgb(212, 84, 96),
  hands: [rgb(86, 196, 255), rgb(255, 170, 76)],
  bright: [rgb(106, 216, 255), rgb(255, 190, 96)],
  done: [rgb(64, 122, 156), rgb(158, 112, 62)],
  live: rgb(134, 226, 122),
  // Behind the next note, and wrong notes (src/reader.rs)
  next: rgb(255, 232, 60, 84 / 255),
  wrong: rgb(255, 72, 72),
  laneWhite: rgb(24, 27, 35),
  laneBlack: rgb(19, 21, 28),
  laneC: rgb(38, 43, 56),
  whiteKey: rgb(232, 232, 226),
  whiteEdge: rgb(150, 150, 148),
  blackKey: rgb(30, 31, 36),
}

export interface PianoKey { midi: number; x: number; width: number; black: boolean }

/** Which keys are on screen: number of the first white key (A0 = 0) and how many. */
export interface KeyRange { first: number; count: number }

/** The keyboard, in units of which the whole is 312 wide. */
export class Keys {
  readonly whites: PianoKey[]
  readonly blacks: PianoKey[]
  private all: PianoKey[]

  constructor(core: Core) {
    this.all = Array.from({ length: 88 }, (_, i) => ({ midi: 21 + i, ...core.keySpan(21 + i) }))
    this.whites = this.all.filter((k) => !k.black)
    this.blacks = this.all.filter((k) => k.black)
  }

  private white(midi: number) {
    return Math.floor((this.all[Math.min(Math.max(midi, 21), 108) - 21].x + 2) / 6)
  }

  /** Everything if it fits, otherwise at least the range that is used (as Keyboard::fit does). */
  fit(width: number, minKey: number, low: number, high: number): KeyRange {
    const a = this.white(low)
    const need = this.white(high) - a + 1
    const count = Math.min(52, Math.max(need, Math.floor(width / minKey)))
    return { first: Math.min(Math.max(a - Math.trunc((count - need) / 2), 0), 52 - count), count }
  }

  /** For playing by hand: keys of a comfortable size, starting at `base`. */
  hand(width: number, base: number): KeyRange {
    const count = Math.min(52, Math.max(8, Math.floor(width / 50)))
    return { first: Math.min(base <= 24 ? 0 : this.white(base), 52 - count), count }
  }
}

/** The three areas, in pixels: staff from 0, waterfall from `fall`, piano from `piano`. */
export interface Layout { width: number; height: number; scale: number; fall: number; piano: number }

export function layout(width: number, height: number, scale: number, free: boolean): Layout {
  // Free play needs keys that are long enough to play on
  const [a, b] = free ? [0.34, 0.62] : height > width ? [0.36, 0.76] : [0.42, 0.75]
  return { width, height, scale, fall: Math.round(height * a), piano: Math.round(height * b) }
}

/** Everything that changes from frame to frame. */
export interface Frame {
  layout: Layout
  range: KeyRange
  keys: Uint8Array
  play: PlayState | null
  live: LiveGeometry | null
  /** MIDI note of the lowest computer key; its caps are drawn on the piano when set. */
  typingBase: number | null
}

/** The same for the full screen score. */
export interface ReadFrame {
  width: number
  height: number
  /** Pixels per staff space. */
  space: number
  reading: Reading
  tick: number
}

/** Rectangles, or pieces of the label atlas, drawn with one call. */
class Quads {
  static readonly FLOATS = 13
  private vao: WebGLVertexArrayObject
  private buffer: WebGLBuffer
  private data: number[] = []
  count = 0

  constructor(private gl: WebGL2RenderingContext) {
    this.vao = gl.createVertexArray()!
    this.buffer = gl.createBuffer()!
    gl.bindVertexArray(this.vao)
    gl.bindBuffer(gl.ARRAY_BUFFER, this.buffer)
    ;[4, 4, 4, 1].forEach((n, i) => {
      gl.enableVertexAttribArray(i)
      gl.vertexAttribPointer(i, n, gl.FLOAT, false, Quads.FLOATS * 4, i * 16)
      gl.vertexAttribDivisor(i, 1)
    })
  }

  clear() { this.data.length = 0 }

  box(x: number, y: number, w: number, h: number, c: Color, radius = 0) {
    this.data.push(x, y, x + w, y + h, ...c, 0, 0, 0, 0, radius)
  }

  textured(rect: number[], uv: number[], c: Color) {
    this.data.push(...rect, ...c, ...uv, -1)
  }

  upload() {
    const { gl } = this
    this.count = this.data.length / Quads.FLOATS
    gl.bindBuffer(gl.ARRAY_BUFFER, this.buffer)
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(this.data), gl.DYNAMIC_DRAW)
  }

  draw() {
    if (!this.count) return
    this.gl.bindVertexArray(this.vao)
    this.gl.drawArraysInstanced(this.gl.TRIANGLE_STRIP, 0, 4, this.count)
  }
}

/** Primitives or blocks straight from the engine; any run of them can be drawn. */
class Instances {
  private vao: WebGLVertexArrayObject
  private buffer: WebGLBuffer
  count = 0

  constructor(
    private gl: WebGL2RenderingContext,
    private stride: number,
    /** Components, offset in bytes, integer. */
    private attributes: [number, number, boolean][],
  ) {
    this.vao = gl.createVertexArray()!
    this.buffer = gl.createBuffer()!
    gl.bindVertexArray(this.vao)
    attributes.forEach((_, i) => {
      gl.enableVertexAttribArray(i)
      gl.vertexAttribDivisor(i, 1)
    })
  }

  upload(data: Uint8Array<ArrayBuffer>, usage: number) {
    this.count = data.length / this.stride
    this.gl.bindBuffer(this.gl.ARRAY_BUFFER, this.buffer)
    this.gl.bufferData(this.gl.ARRAY_BUFFER, data, usage)
  }

  draw(first = 0, count = this.count) {
    if (count <= 0) return
    const { gl } = this
    gl.bindVertexArray(this.vao)
    gl.bindBuffer(gl.ARRAY_BUFFER, this.buffer)
    // WebGL has no "first instance": move the start of the attributes instead
    this.attributes.forEach(([n, offset, integer], i) => {
      const at = first * this.stride + offset
      if (integer) gl.vertexAttribIPointer(i, n, gl.UNSIGNED_INT, this.stride, at)
      else gl.vertexAttribPointer(i, n, gl.FLOAT, false, this.stride, at)
    })
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, count)
  }
}

const primLayout: [number, number, boolean][] = [[4, 8, false], [1, 24, false], [2, 32, false], [2, 40, true]]
const blockLayout: [number, number, boolean][] = [[4, 0, false], [1, 16, false], [2, 20, true]]

class Program {
  readonly program: WebGLProgram
  private uniforms: Record<string, WebGLUniformLocation> = {}

  constructor(gl: WebGL2RenderingContext, vertex: string, fragment: string) {
    const p = this.program = gl.createProgram()!
    for (const [type, source] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]] as const) {
      const s = gl.createShader(type)!
      gl.shaderSource(s, source)
      gl.compileShader(s)
      gl.attachShader(p, s)
    }
    gl.linkProgram(p)
    if (!gl.getProgramParameter(p, gl.LINK_STATUS) && !gl.isContextLost()) {
      const why = gl.getAttachedShaders(p)!.map((s) => gl.getShaderInfoLog(s)).join('\n')
      throw new Error(`${gl.getProgramInfoLog(p)}\n${why}`)
    }
    for (let i = gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS) - 1; i >= 0; i--) {
      const name = gl.getActiveUniform(p, i)!.name
      this.uniforms[name.replace('[0]', '')] = gl.getUniformLocation(p, name)!
    }
    gl.useProgram(p)
    if (this.uniforms.glyphs) gl.uniform1i(this.uniforms.glyphs, 1)
  }

  at(name: string) { return this.uniforms[name] }
}

/** First index in [lo, hi) for which the sorted array reaches `v`. */
function lower(a: Float32Array, lo: number, hi: number, v: number): number {
  while (lo < hi) {
    const m = (lo + hi) >> 1
    if (a[m] < v) lo = m + 1
    else hi = m
  }
  return lo
}

const PLAYHEAD = 0.3
const LIVE_PLAYHEAD = 0.82

export class Renderer {
  /** Pixels per staff space in the last frame. */
  staffSpace = 1

  private staffProgram: Program
  private blockProgram: Program
  private quadProgram: Program
  private font: MusicFont

  // Static, per piece
  private piece: Geometry | null = null
  private prims: Instances
  private primStarts = new Float32Array()
  private blocks: Instances
  private blockStarts = new Float32Array()
  private headers = new Map<number, { prims: Uint8Array<ArrayBuffer>; width: number }>()
  /** The full screen score, and which primitives belong to each line. */
  private sheet: Instances
  private systems = new Uint32Array()

  // Static, per size
  private glyphs?: Atlas
  private glyphTable: WebGLTexture
  private glyphKey = { density: 0, brace: 0 }
  private labels?: Atlas
  private labelSize = 0
  private labelTexts: string[]
  private lanes: Quads
  private laneKey = ''
  private piano: Quads
  private pianoKey = ''

  // Per frame
  private shades: Quads
  private back: Quads
  private headBack: Quads
  private front: Instances
  private live: Instances
  private rising: Instances

  constructor(private gl: WebGL2RenderingContext, private core: Core, private keys: Keys) {
    this.staffProgram = new Program(gl, staffVertex, staffFragment)
    this.blockProgram = new Program(gl, blockVertex, boxFragment)
    this.quadProgram = new Program(gl, quadVertex, boxFragment)
    this.font = new MusicFont(core.glyphs())
    this.labelTexts = Array.from({ length: 8 }, (_, i) => `C${i + 1}`)
    for (let i = 0, c; (c = core.typingLabel(i)); i++) this.labelTexts.push(c)
    const quads = () => new Quads(gl)
    this.lanes = quads()
    this.piano = quads()
    this.shades = quads()
    this.back = quads()
    this.headBack = quads()
    const prims = () => new Instances(gl, PRIM, primLayout)
    this.prims = prims()
    this.sheet = prims()
    this.front = prims()
    this.live = prims()
    this.blocks = new Instances(gl, BLOCK, blockLayout)
    this.rising = new Instances(gl, BLOCK, blockLayout)
    this.glyphTable = gl.createTexture()!
    gl.enable(gl.BLEND)
    gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ZERO, gl.ONE)
  }

  /** Replaces the padding by the index into the atlas. */
  private indexed(data: Uint8Array<ArrayBuffer>) {
    const v = new Uint32Array(data.buffer, data.byteOffset, data.length / 4)
    for (let i = 0; i < v.length; i += 12) v[i + 11] = this.font.index.get(v[i + 7]) ?? 0
    return data
  }

  /** Uploads a piece, or forgets it. */
  load(g: Geometry | null) {
    const { gl } = this
    this.piece = g
    this.headers.clear()
    if (!g) return
    const column = (b: Uint8Array<ArrayBuffer>, stride: number, at: number) => {
      const f = new Float32Array(b.buffer)
      return Float32Array.from({ length: b.length / stride }, (_, i) => f[(i * stride + at) / 4])
    }
    this.primStarts = column(g.prims, PRIM, 0)
    this.prims.upload(this.indexed(g.prims), gl.STATIC_DRAW)
    this.blockStarts = column(g.blocks, BLOCK, 8)
    // Infinity is not dependable in shaders
    const f = new Float32Array(g.blocks.buffer)
    for (let i = 4; i < f.length; i += BLOCK / 4) f[i] = Math.min(f[i], 1e9)
    this.blocks.upload(g.blocks, gl.STATIC_DRAW)
  }

  /** Uploads the lines of the full screen score, after `load`. */
  loadSheet(s: Sheet) {
    const height = (this.piece?.bassY ?? 9) + 4
    const f = new Float32Array(s.prims.buffer), v = new Uint32Array(s.prims.buffer)
    // The brace in the atlas has the height that the scrolling staff needs; here it equals its y
    for (let i = 0; i < f.length; i += PRIM / 4) if (v[i + 7] === MusicFont.BRACE) f[i + 5] = f[i + 3] / height
    this.sheet.upload(this.indexed(s.prims), this.gl.STATIC_DRAW)
    this.systems = s.systems
  }

  private useTexture(t: Atlas) {
    this.gl.activeTexture(this.gl.TEXTURE0)
    this.gl.bindTexture(this.gl.TEXTURE_2D, t.texture)
  }

  render(f: Frame) {
    const { gl } = this
    const l = f.layout
    this.prepare(f)
    gl.viewport(0, 0, l.width, l.height)
    gl.disable(gl.SCISSOR_TEST)
    gl.clearColor(...palette.background)
    gl.clear(gl.COLOR_BUFFER_BIT)
    if (l.fall < 8 || l.piano - l.fall < 8 || l.height - l.piano < 8) return
    for (const p of [this.staffProgram, this.blockProgram, this.quadProgram]) {
      gl.useProgram(p.program)
      gl.uniform2f(p.at('viewport'), l.width, l.height)
    }
    gl.enable(gl.SCISSOR_TEST)
    this.useTexture(this.labels!)
    gl.scissor(0, l.height - l.piano, l.width, l.piano - l.fall)
    this.drawFall(f)
    gl.scissor(0, 0, l.width, l.height - l.piano)
    gl.useProgram(this.quadProgram.program)
    this.piano.draw()
    gl.scissor(0, l.height - l.fall, l.width, l.fall)
    this.drawStaff(f)
  }

  renderSheet(f: ReadFrame) {
    const { gl } = this
    const { space: sp, reading: { cursor, places, ahead, slips } } = f
    this.prepareGlyphs(sp, (this.piece?.bassY ?? 9) + 4)
    gl.viewport(0, 0, f.width, f.height)
    gl.disable(gl.SCISSOR_TEST)
    gl.clearColor(...palette.staffBackground)
    gl.clear(gl.COLOR_BUFFER_BIT)
    this.useTexture(this.glyphs!)
    if (cursor || ahead) {
      const q = this.back, w = Math.max(0.16 * sp, 1)
      q.clear()
      if (ahead) q.box(ahead.left * sp, ahead.top * sp, (ahead.right - ahead.left) * sp, (ahead.bottom - ahead.top) * sp, palette.next, 0.4 * sp)
      if (cursor) {
        // The eye belongs on the next note
        const [r, g, b] = palette.playhead
        q.box(cursor.x * sp - w / 2, cursor.top * sp, w, (cursor.bottom - cursor.top) * sp, [r, g, b, ahead ? 0.45 : 1])
      }
      q.upload()
      gl.useProgram(this.quadProgram.program)
      gl.uniform2f(this.quadProgram.at('viewport'), f.width, f.height)
      q.draw()
    }
    const p = this.staffProgram
    gl.useProgram(p.program)
    gl.activeTexture(gl.TEXTURE1)
    gl.bindTexture(gl.TEXTURE_2D, this.glyphTable)
    gl.uniform2f(p.at('viewport'), f.width, f.height)
    gl.uniform1f(p.at('scroll'), 0)
    // Played notes turn back to ink: this is for reading
    this.staffColors(sp, f.tick, [palette.ink, palette.ink])
    for (const { system, x, y } of places) {
      gl.uniform2f(p.at('origin'), Math.round(x * sp), Math.round(y * sp))
      this.sheet.draw(this.systems[system * 2], this.systems[system * 2 + 1])
    }
    if (slips.length) {
      gl.uniform2f(p.at('origin'), 0, 0)
      gl.uniform4fv(p.at('staffColor'), palette.wrong)
      gl.uniform4fv(p.at('ink'), palette.wrong)
      this.live.upload(this.indexed(slips), gl.DYNAMIC_DRAW)
      this.live.draw()
    }
  }

  private staffColors(sp: number, tick: number, done: Color[]) {
    const { gl, staffProgram: p } = this
    gl.uniform1f(p.at('sp'), sp)
    gl.uniform1f(p.at('tick'), tick)
    gl.uniform4fv(p.at('staffColor'), palette.staff)
    gl.uniform4fv(p.at('ink'), palette.ink)
    gl.uniform4fv(p.at('hands'), palette.bright.flat())
    gl.uniform4fv(p.at('done'), done.flat())
  }

  /** Pixels per staff space, and the pixel of y = 0. */
  private staffMetrics(f: Frame) {
    const { top, bottom, bassY } = f.live ?? this.piece ?? { top: -4, bottom: 17, bassY: 9 }
    const h = bottom - top, l = f.layout
    // A whole number of pixels, so that the staff lines are even; in narrow windows small
    // enough to see some music next to the clefs. The extra space keeps the outermost beams off
    // the edges.
    const sp = Math.max(Math.floor(Math.min(l.fall / (h + 1), l.width / 30)), 3)
    this.staffSpace = sp
    return { sp, y0: Math.round((l.fall - h * sp) / 2) - top * sp, bass: bassY }
  }

  private prepareGlyphs(space: number, brace: number) {
    const { gl } = this
    const want = Math.min(space * 2, 90)
    const k = this.glyphKey
    if (!this.glyphs || k.brace !== brace || k.density < want * 0.7 || k.density > want * 1.8) {
      this.glyphs?.delete()
      gl.activeTexture(gl.TEXTURE0)
      this.glyphs = new Atlas(gl, this.font.shapes(want, brace), 1 / want, true)
      this.glyphKey = { density: want, brace }
      const table = new Float32Array(this.glyphs.entries.flatMap((e) => [...e.box, ...e.uv]))
      gl.activeTexture(gl.TEXTURE1)
      gl.bindTexture(gl.TEXTURE_2D, this.glyphTable)
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, table.length / 4, 1, 0, gl.RGBA, gl.FLOAT, table)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST)
    }
  }

  /** Rebuilds what depends on the size, the visible keys or the pressed keys. */
  private prepare(f: Frame) {
    const { gl } = this
    const m = this.staffMetrics(f)
    this.prepareGlyphs(m.sp, m.bass + 4)
    const l = f.layout, r = f.range
    const unit = l.width / (r.count * 6)
    const plain = f.typingBase === null && !f.live
    const size = Math.round(Math.min(Math.max(unit * 6 * (plain ? 0.5 : 0.3), 7 * l.scale), 15 * l.scale))
    if (!this.labels || this.labelSize !== size) {
      this.labels?.delete()
      gl.activeTexture(gl.TEXTURE0)
      this.labels = new Atlas(gl, labelShapes(this.labelTexts, size), 1, false)
      this.labelSize = size
      this.pianoKey = ''
    }
    const x = (u: number) => Math.round((u - r.first * 6) * unit)
    const place = [l.width, l.height, l.scale, l.fall, l.piano, r.first, r.count].join()
    if (this.laneKey !== place) {
      this.laneKey = place
      const q = this.lanes, h = l.piano - l.fall
      q.clear()
      for (const w of this.keys.whites) {
        const a = x(w.x)
        q.box(a, l.fall, x(w.x + w.width) - a, h, palette.laneWhite)
        if (w.midi % 12 === 0) q.box(a, l.fall, Math.max(1, Math.round(unit * 0.8)), h, palette.laneC)
      }
      for (const b of this.keys.blacks) q.box(x(b.x), l.fall, x(b.x + b.width) - x(b.x), h, palette.laneBlack)
      q.upload()
    }
    const pressed = `${place},${f.typingBase},${f.keys.join('')}`
    if (this.pianoKey !== pressed) {
      this.pianoKey = pressed
      this.buildPiano(f, x)
    }
  }

  private buildPiano(f: Frame, x: (u: number) => number) {
    const { piano: top, height: bottom, width, scale: s } = f.layout
    const q = this.piano
    const blackHeight = Math.round((bottom - top) * 0.6)
    const line = Math.max(1, Math.round(s / 2)), round = 3 * s
    const color = (m: number): Color | null =>
      [null, palette.hands[0], palette.hands[1], palette.live][f.keys[m]] ?? null
    const label = (text: string | null, centre: number, baseline: number, c: Color) => {
      const e = text && this.labels!.entries[this.labelTexts.indexOf(text)]
      if (!e) return
      const px = Math.round(centre - (e.box[0] + e.box[2]) / 2), py = Math.round(baseline)
      q.textured([px + e.box[0], py + e.box[1], px + e.box[2], py + e.box[3]], e.uv, c)
    }
    const cap = (m: number) => (f.typingBase === null ? null : this.core.typingLabel(m - f.typingBase))
    q.clear()
    for (const w of this.keys.whites) {
      const a = x(w.x), b = x(w.x + w.width)
      if (b <= 0 || a >= width) continue
      // Rounded at the bottom only: the top reaches above the clipped area
      q.box(a, top - round, b - a, bottom - top + round, palette.whiteEdge, round)
      q.box(a, top - round, b - a - line, bottom - top + round, color(w.midi) ?? palette.whiteKey, round)
      const base = bottom - 6 * s
      if (w.midi % 12 === 0) label(`C${w.midi / 12 - 1}`, (a + b) / 2, base, rgb(90, 90, 96))
      label(cap(w.midi), (a + b) / 2, base - this.labelSize * 1.5, rgb(40, 60, 110))
    }
    for (const k of this.keys.blacks) {
      const a = x(k.x), b = x(k.x + k.width)
      if (b <= 0 || a >= width) continue
      const c = color(k.midi)
      q.box(a, top - round, b - a, blackHeight + round,
        c ? [c[0] * 0.85, c[1] * 0.85, c[2] * 0.85, 1] : palette.blackKey, round)
      label(cap(k.midi), (a + b) / 2, top + blackHeight - 6 * s, rgb(200, 208, 230))
    }
    q.upload()
  }

  private drawFall(f: Frame) {
    const { gl } = this
    const { fall: y0, piano: y1, width } = f.layout
    const h = y1 - y0
    const span = f.play?.window ?? 4
    gl.useProgram(this.quadProgram.program)
    this.lanes.draw()
    if (f.play && this.piece) {
      // Every other measure is slightly lighter, to show the metre
      const { bars } = this.piece, { pos } = f.play
      const at = (t: number) => y1 - Math.min(Math.max((t - pos) / span, 0), 1) * h
      this.shades.clear()
      for (let i = Math.max(f.play.measure - 1, 0); i + 1 < bars.length && bars[i] < pos + span; i++) {
        if (i % 2 === 1 && bars[i + 1] > pos) {
          this.shades.box(0, at(bars[i + 1]), width, at(bars[i]) - at(bars[i + 1]), [1, 1, 1, 9 / 255])
        }
      }
      this.shades.upload()
      this.shades.draw()
    }

    const p = this.blockProgram
    const unit = width / (f.range.count * 6)
    const now = f.play?.pos ?? 0
    gl.useProgram(p.program)
    gl.uniform2f(p.at('origin'), -f.range.first * 6 * unit, y1)
    gl.uniform1f(p.at('unit'), unit)
    gl.uniform1f(p.at('height'), h)
    gl.uniform1f(p.at('now'), now)
    gl.uniform1f(p.at('span'), span)
    gl.uniform1i(p.at('rising'), f.live ? 1 : 0)
    gl.uniform2i(p.at('mute'), f.play?.muteRight ? 1 : 0, f.play?.muteLeft ? 1 : 0)
    gl.uniform4fv(p.at('hands'), palette.hands.flat())
    gl.uniform4fv(p.at('background'), palette.background)
    if (f.live) {
      this.rising.upload(f.live.blocks, gl.DYNAMIC_DRAW)
      this.rising.draw()
    } else if (this.piece) {
      const { whites, maxSeconds } = this.piece, n = this.blocks.count
      for (const [from, to] of [[0, whites], [whites, n]]) {
        const a = lower(this.blockStarts, from, to, now - maxSeconds)
        this.blocks.draw(a, lower(this.blockStarts, a, to, now + span) - a)
      }
    }
  }

  private header(measure: number) {
    let h = this.headers.get(measure)
    if (!h) {
      h = this.core.header(measure)
      this.headers.set(measure, h)
    }
    return h
  }

  private drawStaff(f: Frame) {
    const { gl } = this
    const { width: w, fall: h } = f.layout
    const { sp, y0, bass } = this.staffMetrics(f)
    const line = Math.max(1, Math.round(0.11 * sp))
    const staves = (q: Quads, x: number, width: number) => {
      for (const s of [0, bass]) {
        for (let i = 0; i < 5; i++) q.box(x, Math.round(y0 + (s + i) * sp - line / 2), width, line, palette.staff)
      }
    }
    const fixed = f.play && this.header(f.play.measure)
    const width = fixed?.width ?? 4.4
    // Never under the clefs
    const head = Math.max(w * (f.live ? LIVE_PLAYHEAD : PLAYHEAD), (width + 2) * sp)
    const q = this.back
    q.clear()
    q.box(0, 0, w, h, palette.staffBackground)
    staves(q, 0, w)
    q.box(head - Math.max(0.06 * sp, 0.5), 0, Math.max(0.12 * sp, 1), h, palette.playhead)
    q.upload()
    gl.useProgram(this.quadProgram.program)
    q.draw()

    const p = this.staffProgram
    const start = (origin: number, scroll: number) => {
      gl.useProgram(p.program)
      this.useTexture(this.glyphs!)
      gl.activeTexture(gl.TEXTURE1)
      gl.bindTexture(gl.TEXTURE_2D, this.glyphTable)
      gl.uniform2f(p.at('origin'), origin, y0)
      gl.uniform1f(p.at('scroll'), scroll)
    }
    gl.useProgram(p.program)
    this.staffColors(sp, f.play?.tick ?? 0, palette.done)

    let front: Uint8Array<ArrayBuffer>
    if (f.play && this.piece) {
      const x = f.play.scrollX
      start(head, x)
      const n = this.prims.count
      const a = lower(this.primStarts, 0, n, x + (width * sp - head) / sp - 1 - this.piece.maxWidth)
      this.prims.draw(a, lower(this.primStarts, a, n, x + (w - head) / sp) - a)
      front = fixed!.prims
    } else {
      start(head, 0)
      if (f.live) {
        this.live.upload(this.indexed(f.live.prims), gl.DYNAMIC_DRAW)
        this.live.draw()
      }
      front = concat(glyph(0xe050, 1.4, 3), glyph(0xe062, 1.4, bass + 1))
    }

    // Clefs, key and time signature stay at the left, over the music that scrolls under them
    const b = this.headBack
    b.clear()
    b.box(0, 0, width * sp, h, palette.staffBackground)
    staves(b, sp, width * sp)
    b.box(sp, y0, Math.max(0.16 * sp, 1), (bass + 4) * sp, palette.ink)
    b.upload()
    gl.useProgram(this.quadProgram.program)
    b.draw()
    this.front.upload(this.indexed(concat(front, glyph(MusicFont.BRACE, 0.1, bass + 4))), gl.DYNAMIC_DRAW)
    start(0, 0)
    this.front.draw()
  }
}

/** One glyph as an SFPrim. */
function glyph(code: number, x: number, y: number): Uint8Array<ArrayBuffer> {
  const b = new ArrayBuffer(PRIM)
  new Float32Array(b).set([0, 0, x, y, 1])
  new Uint32Array(b)[7] = code
  return new Uint8Array(b)
}

function concat(a: Uint8Array<ArrayBuffer>, b: Uint8Array<ArrayBuffer>): Uint8Array<ArrayBuffer> {
  const r = new Uint8Array(a.length + b.length)
  r.set(a)
  r.set(b, a.length)
  return r
}
