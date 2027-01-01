import type { Geometry, PlayState } from '../engine/core'
import type { Model } from '../model'
import { Reader } from './reader'
import { Keys, layout, Renderer, type Frame, type KeyRange, type Layout, type PianoKey } from './renderer'

interface Finger {
  area: 'staff' | 'fall' | 'piano'
  startX: number
  startY: number
  x: number
  y: number
  key: number | null
  moved: boolean
  /** Position when a drag began: staff spaces or seconds. */
  origin: number
}

const distance = (a: Finger, b: Finger) => Math.max(Math.hypot(a.x - b.x, a.y - b.y), 40)

/** Staff, waterfall and piano in one canvas, with all their gestures, or the full screen score.
 *  Lives outside React. */
export class Stage {
  readonly canvas = document.createElement('canvas')
  /** Called after every frame with the time stamp and the milliseconds spent on it. */
  onFrame: ((at: number, cost: number) => void) | null = null

  private keys: Keys
  private renderer: Renderer | null = null
  private gl: WebGL2RenderingContext | null
  private layout: Layout = layout(0, 0, 1, false)
  private range: KeyRange = { first: 0, count: 52 }
  private geometry: Geometry | null = null
  private last: PlayState | null = null
  private request = 0
  private lastFrame = 0
  /** Seconds between frames of this screen. */
  private interval = 1 / 60
  private fingers = new Map<number, Finger>()
  private pinch: { distance: number; window: number } | null = null
  private scrubbing = false
  /** Set while the score fills the screen. */
  private reader: Reader | null = null
  private observer = new ResizeObserver((e) => this.resize(e[e.length - 1]))

  constructor(private model: Model) {
    this.keys = new Keys(model.core)
    const c = this.canvas
    c.className = 'stage'
    c.setAttribute('role', 'img')
    this.gl = c.getContext('webgl2', { alpha: false, antialias: false, depth: false, powerPreference: 'high-performance' })
    if (this.gl) this.renderer = new Renderer(this.gl, model.core, this.keys)
    c.addEventListener('webglcontextlost', (e) => {
      e.preventDefault()
      this.renderer = null
    })
    c.addEventListener('webglcontextrestored', () => {
      this.renderer = new Renderer(this.gl!, model.core, this.keys)
      this.renderer.load(this.geometry)
      this.reader?.forget()
      this.wake()
    })
    c.addEventListener('pointerdown', (e) => this.down(e))
    c.addEventListener('pointermove', (e) => this.move(e))
    c.addEventListener('pointerup', (e) => this.up(e, true))
    c.addEventListener('pointercancel', (e) => this.up(e, false))
    c.addEventListener('lostpointercapture', (e) => this.up(e, false))
    c.addEventListener('contextmenu', (e) => e.preventDefault())
    // Pinching on a trackpad arrives as a wheel event with ctrl
    c.addEventListener('wheel', (e) => {
      if (this.reader) {
        e.preventDefault()
        return this.reader.wheel(e)
      }
      if (!e.ctrlKey || !this.last) return
      e.preventDefault()
      model.setWindow(this.last.window * Math.exp(e.deltaY * 0.01))
    }, { passive: false })
  }

  get supported() { return !!this.gl }

  /** Shows the piece or free play that is open now. */
  attach(parent: HTMLElement) {
    this.reader = this.model.state.reading ? new Reader(this.model) : null
    this.geometry = this.model.core.geometry()
    this.last = null
    this.renderer?.load(this.geometry)
    parent.append(this.canvas)
    // Real pixels where the browser tells them, so that lines stay sharp at any zoom
    try {
      this.observer.observe(this.canvas, { box: 'device-pixel-content-box' })
    } catch {
      this.observer.observe(this.canvas)
    }
    this.model.wakeStage = () => this.wake()
  }

  detach() {
    this.observer.disconnect()
    this.model.wakeStage = null
    cancelAnimationFrame(this.request)
    this.request = 0
    this.fingers.clear()
    this.pinch = null
    this.scrubbing = false
    this.canvas.remove()
  }

  private resize(e: ResizeObserverEntry) {
    const { width, height } = e.contentRect
    if (!width || !height) return
    let w = Math.round(width * devicePixelRatio), h = Math.round(height * devicePixelRatio)
    // The exact number of pixels, which may differ by one. Emulated screens report other sizes.
    const px = e.devicePixelContentBoxSize?.[0]
    if (px && Math.abs(px.inlineSize - w) <= 1 && Math.abs(px.blockSize - h) <= 1) {
      w = px.inlineSize
      h = px.blockSize
    }
    this.layout = layout(w, h, w / width, !this.geometry)
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w
      this.canvas.height = h
    }
    // Changing the size clears the canvas; draw before it is shown
    this.draw(performance.now())
    this.wake()
  }

  private wake() {
    this.request ||= requestAnimationFrame(this.frame)
  }

  private frame = (at: number) => {
    this.request = 0
    const t0 = performance.now()
    const gap = (at - this.lastFrame) / 1000
    if (gap > 0.002 && gap < 0.04) this.interval += (gap - this.interval) * 0.05
    this.lastFrame = at
    // Keep going for what is under the fingers as well
    if (this.draw(at) || this.fingers.size || this.reader?.touched) this.wake()
    this.onFrame?.(at, performance.now() - t0)
  }

  private draw(at: number): boolean {
    // This frame is seen when the next one begins
    const host = at / 1000 + this.interval
    const { width, height, scale } = this.layout
    const sheet = width && this.reader?.arrange(width, height, scale)
    if (sheet) this.renderer?.loadSheet(sheet)
    const more = this.model.advance(host)
    if (!this.renderer || !width) return more
    if (this.reader) {
      const reading = this.model.core.reading(), play = this.model.core.playState()
      if (reading && play) this.renderer.renderSheet({ width, height, space: this.reader.space, reading, tick: play.tick })
    } else this.renderer.render(this.makeFrame(host))
    return more
  }

  private makeFrame(host: number): Frame {
    const { core } = this.model
    const { width, fall, scale } = this.layout
    const f: Frame = {
      layout: this.layout, range: this.range, keys: new Uint8Array(), play: null, live: null, typingBase: null,
    }
    if (this.geometry) {
      this.last = f.play = core.playState()
      this.range = this.keys.fit(width / scale, 11, this.geometry.lowKey, this.geometry.highKey)
    } else {
      // How long a note takes to cross the staff, at eight spaces a second
      f.live = core.liveGeometry(host, width / Math.max(fall / 21, 1) / 8 + 1, 4)
      const { base } = this.model.state.free
      this.range = this.keys.hand(width / scale, base)
      if (this.model.hasKeyboard) f.typingBase = base
    }
    f.range = this.range
    f.keys = core.keys()
    return f
  }

  // ---- Touch, pen and mouse ----

  private point(e: PointerEvent): [number, number] {
    const r = this.canvas.getBoundingClientRect()
    return [e.clientX - r.left, e.clientY - r.top]
  }

  /** The key under a finger, and how hard it was hit: harder towards the front edge. */
  private key(px: number, py: number): [number, number] | null {
    const { width, height, piano, scale } = this.layout
    const unit = width / scale / (this.range.count * 6)
    const x = px / unit + this.range.first * 6
    const y = (py * scale - piano) / (height - piano)
    const depth = Math.min(Math.max(y, 0), 1)
    const find = (keys: PianoKey[], more: number) => keys.find((k) => x >= k.x - more && x < k.x + k.width + more)
    const b = y < 0.6 && find(this.keys.blacks, 0.3)
    if (b) return [b.midi, 70 + (40 * depth) / 0.6]
    const w = find(this.keys.whites, 0)
    return w ? [w.midi, 60 + 50 * depth] : null
  }

  private others() { return [...this.fingers.values()].filter((f) => f.area !== 'piano') }

  private down(e: PointerEvent) {
    if (e.button !== 0) return
    this.canvas.setPointerCapture(e.pointerId)
    const [x, y] = this.point(e)
    if (this.reader) return this.reader.down(e.pointerId, x, y, e.timeStamp)
    const py = y * this.layout.scale
    const f: Finger = {
      area: py < this.layout.fall ? 'staff' : py < this.layout.piano ? 'fall' : 'piano',
      startX: x, startY: y, x, y, key: null, moved: false, origin: 0,
    }
    const k = f.area === 'piano' && this.key(x, y)
    if (k) {
      f.key = k[0]
      this.model.press(...k)
    }
    this.fingers.set(e.pointerId, f)
    const two = this.others()
    if (two.length === 2 && this.last) {
      this.stopScrub()
      this.pinch = { distance: distance(two[0], two[1]), window: this.last.window }
    }
  }

  private move(e: PointerEvent) {
    if (this.reader) return this.reader.move(e.pointerId, ...this.point(e), e.timeStamp)
    const f = this.fingers.get(e.pointerId)
    if (!f) return
    ;[f.x, f.y] = this.point(e)
    if (f.area === 'piano') {
      // Sliding along the keys plays them one after another
      const k = this.key(f.x, f.y)
      if ((k?.[0] ?? null) !== f.key) {
        if (f.key !== null) this.model.release(f.key)
        if (k) this.model.press(...k)
        f.key = k?.[0] ?? null
      }
      return
    }
    if (!this.geometry || !this.last) return
    const two = this.others()
    if (this.pinch) {
      if (two.length === 2) this.model.setWindow((this.pinch.window * this.pinch.distance) / distance(two[0], two[1]))
      return
    }
    const dx = f.x - f.startX, dy = f.y - f.startY
    const { scale, fall, piano } = this.layout
    if (!f.moved && Math.abs(f.area === 'staff' ? dx : dy) > 8 && !this.scrubbing) {
      f.moved = this.scrubbing = true
      this.model.beginScrub()
      f.startX = f.x
      f.startY = f.y
      f.origin = f.area === 'staff' ? this.last.scrollX : this.last.pos
    } else if (f.moved && f.area === 'staff') {
      this.model.scrubToX(f.origin - (dx * scale) / (this.renderer?.staffSpace ?? 1))
    } else if (f.moved) {
      this.model.scrub(f.origin + ((dy * scale) / (piano - fall)) * this.last.window)
    } else if (Math.hypot(dx, dy) > 12) {
      f.startX = -1e6 // too far for a tap
    }
  }

  private up(e: PointerEvent, tap: boolean) {
    if (this.reader) return this.reader.up(e.pointerId, tap, e.timeStamp)
    const f = this.fingers.get(e.pointerId)
    if (!f) return
    this.fingers.delete(e.pointerId)
    if (f.key !== null) this.model.release(f.key)
    if (f.moved) this.stopScrub()
    const near = Math.hypot(f.x - f.startX, f.y - f.startY) < 12
    if (tap && near && !f.moved && !this.pinch && f.area !== 'piano' && this.geometry) this.model.togglePlay()
    if (!this.others().length) this.pinch = null
  }

  private stopScrub() {
    if (!this.scrubbing) return
    this.scrubbing = false
    this.model.endScrub()
  }
}
