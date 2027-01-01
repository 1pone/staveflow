import type { Sheet } from '../engine/core'
import type { Model } from '../model'

interface Finger {
  startX: number
  startY: number
  x: number
  y: number
  time: number
  /** Pixels of the page per second, downwards. */
  speed: number
  moved: boolean
}

/** Gestures on the full screen score. Where it is and when it moves is up to the engine (src/reader.rs). */
export class Reader {
  /** Pixels per staff space. */
  space = 1

  /** What the lines were laid out for. */
  private laid = ''
  private width = 0
  private scale = 1
  private fingers = new Map<number, Finger>()
  private pinch: { distance: number; zoom: number } | null = null
  private wheeled = 0
  private lastWheel = 0
  private wheelTimer = 0

  constructor(private model: Model) {}

  get touched() { return this.fingers.size > 0 }

  /** Breaks the lines again if the size of the view or of the music has changed; returns them if so. */
  arrange(width: number, height: number, scale: number): Sheet | null {
    const want = [width, height, this.model.state.readZoom].join()
    if (want === this.laid) return null
    this.laid = want
    this.width = width / scale
    this.scale = scale
    this.space = this.model.layoutReading(width, height, scale)
    return this.model.core.sheet()
  }

  forget() { this.laid = '' }

  private get distance() {
    const [a, b] = [...this.fingers.values()]
    return Math.max(Math.hypot(a.x - b.x, a.y - b.y), 40)
  }

  private spaces(px: number) { return (px * this.scale) / this.space }

  down(id: number, x: number, y: number, time: number) {
    this.fingers.set(id, { startX: x, startY: y, x, y, time, speed: 0, moved: false })
    if (this.fingers.size === 2) this.pinch = { distance: this.distance, zoom: this.model.state.readSize }
  }

  move(id: number, x: number, y: number, time: number) {
    const f = this.fingers.get(id)
    if (!f) return
    const dy = y - f.y, dt = Math.max(time - f.time, 1) / 1000
    if (Math.hypot(x - f.startX, y - f.startY) > 10) f.moved = true
    if (f.moved && !this.pinch) this.model.dragSheet(this.spaces(dy))
    f.speed += (dy / dt - f.speed) * 0.4
    f.x = x
    f.y = y
    f.time = time
    if (this.pinch && this.fingers.size === 2) this.model.setZoom((this.pinch.zoom * this.distance) / this.pinch.distance)
  }

  up(id: number, tap: boolean, time: number) {
    const f = this.fingers.get(id)
    if (!f) return
    this.fingers.delete(id)
    const { model } = this, paged = model.state.readPaged
    if (!this.pinch) {
      const dx = f.x - f.startX, dy = f.y - f.startY
      // The strips at both sides turn the page
      const edge = Math.max(this.width * 0.08, 40)
      if (f.moved && !paged) {
        // A finger that rested before it left does not throw the music
        model.releaseSheet(time - f.time < 100 ? this.spaces(f.speed) : 0)
      } else if (f.moved) {
        if (tap && Math.abs(dx) > 40 && Math.abs(dx) > Math.abs(dy)) model.turn(dx < 0 ? 1 : -1)
      } else if (tap) {
        if (paged && f.x < edge) model.turn(-1)
        else if (paged && f.x > this.width - edge) model.turn(1)
        else model.tapSheet(this.spaces(f.x), this.spaces(f.y))
      }
    }
    if (!this.fingers.size) this.pinch = null
  }

  wheel(e: WheelEvent) {
    const { model } = this
    // Pinching on a trackpad arrives as a wheel event with ctrl
    if (e.ctrlKey) return model.setZoom(model.state.readZoom * Math.exp(-e.deltaY * 0.01))
    const d = (Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY) * (e.deltaMode ? 16 : 1)
    if (!model.state.readPaged) {
      model.dragSheet(-this.spaces(d))
      // A wheel does not say when it is let go
      clearTimeout(this.wheelTimer)
      this.wheelTimer = window.setTimeout(() => model.releaseSheet(0), 200)
      return
    }
    // One page for one push, however long the trackpad keeps rolling
    if (e.timeStamp - this.lastWheel > 150) this.wheeled = 0
    this.lastWheel = e.timeStamp
    const before = Math.abs(this.wheeled)
    this.wheeled += d
    if (before < 40 && Math.abs(this.wheeled) >= 40) model.turn(Math.sign(d))
  }
}
