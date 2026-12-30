import soundfontUrl from '../../../assets/soundfont/UprightPianoKW-small.sf2?url'
import { tr } from '../lang'
import workletUrl from './worklet.js?url'

/** Seconds on the clock that requestAnimationFrame and pointer events use. */
export const now = () => performance.now() / 1000

export type Sound =
  | { state: 'loading'; done: number } // 0...1
  | { state: 'ready' }
  | { state: 'failed'; why: string }

const CACHE = 'staveflow-soundfont'

/** Owns the AudioContext and the worklet with the audio engine. */
export class AudioOutput {
  /** Position reports: `host` is when the sound leaves the audio clock, in seconds of `now`. */
  onHeard: (host: number, report: Float64Array) => void = () => {}
  /** The system took the sound away, e.g. for a call. */
  onInterrupt: () => void = () => {}
  onSound: (s: Sound) => void = () => {}
  onError: (why: string) => void = () => {}
  onCost: (c: { ms: number; blocks: number }) => void = () => {}

  ctx?: AudioContext
  node?: AudioWorkletNode
  /** Time from the audio clock to the ear. */
  latency = 0
  sound: Sound = { state: 'loading', done: 0 }

  private wanted = false
  private queue: Uint8Array<ArrayBuffer>[] = []
  private soundfont?: { data: ArrayBuffer; builtin: boolean }
  /** Counts the sounds asked for: only the last one counts. */
  private job = 0
  private answer?: { ok: () => void; fail: (e: Error) => void }
  // Context time minus `now`: the largest seen in the current and in the previous half second.
  // currentTime moves in steps, and just after a step it is right.
  private ahead = [-Infinity, -Infinity]
  private aheadSince = 0

  constructor(private wasm: ArrayBuffer) {}

  get running() { return this.ctx?.state === 'running' }

  /** Call from a tap or key press: browsers allow sound only after one. */
  start() {
    this.wanted = true
    try {
      if (!this.ctx) this.connect()
      // Also from "interrupted", which iOS uses after calls and when another app plays
      if (!this.running) this.ctx!.resume().catch(() => {})
    } catch (e) {
      this.onError(String(e))
    }
  }

  stop() {
    this.wanted = false
    this.ctx?.suspend().catch(() => {})
  }

  private connect() {
    // Without this the ring/silent switch mutes web pages on iPhones and iPads
    const session = (navigator as { audioSession?: { type: string } }).audioSession
    if (session) session.type = 'playback'
    const ctx = new AudioContext({ latencyHint: 'interactive' })
    this.ctx = ctx
    ctx.onstatechange = () => {
      this.ahead = [-Infinity, -Infinity]
      if (ctx.state === 'running') {
        if (!this.wanted) this.stop()
      } else if (this.wanted) {
        this.onInterrupt()
      }
    }
    if (!ctx.audioWorklet) {
      this.onError(tr('this page needs https', '页面需要通过 https 打开'))
      return
    }
    ctx.audioWorklet.addModule(workletUrl).then(() => {
      const node = new AudioWorkletNode(ctx, 'staveflow', {
        numberOfInputs: 0,
        outputChannelCount: [2],
        processorOptions: { wasm: this.wasm },
      })
      node.port.onmessage = (e) => this.receive(e.data)
      node.onprocessorerror = () => this.onError(tr('the audio engine stopped', '音频引擎已停止'))
      node.connect(ctx.destination)
      this.node = node
      this.queue.forEach((c) => this.send(c))
      this.queue = []
      this.handOver()
    }, (e) => this.onError(String(e)))
  }

  private receive(m: Float64Array | { ready?: true; refused?: Uint8Array; error?: string; cost?: { ms: number; blocks: number } }) {
    if (m instanceof Float64Array) {
      this.track()
      this.onHeard(m[0] - Math.max(...this.ahead), m)
    } else if (m.ready) {
      this.set({ state: 'ready' })
      this.reply()?.ok()
    } else if (m.cost) {
      this.onCost(m.cost)
    } else {
      const why = m.refused ? new TextDecoder().decode(m.refused) : m.error!
      const a = this.reply()
      // The sound used so far goes on
      if (a) a.fail(new Error(why))
      else this.set({ state: 'failed', why })
    }
  }

  /** Keeps the relation between the two clocks up to date; call once per frame. */
  track() {
    if (!this.ctx || !this.running) return
    const t = now()
    if (t - this.aheadSince > 0.5) {
      this.ahead = [-Infinity, this.ahead[0]]
      this.aheadSince = t
    }
    this.ahead[0] = Math.max(this.ahead[0], this.ctx.currentTime - t)
    // Older versions of Safari only tell the part inside the browser
    const l = this.ctx.outputLatency || this.ctx.baseLatency || 0
    this.latency = this.latency ? this.latency + (l - this.latency) * 0.05 : l
  }

  send(commands: Uint8Array<ArrayBuffer>) {
    if (this.node) this.node.port.postMessage({ commands }, [commands.buffer])
    else this.queue.push(commands)
  }

  // ---- The soundfont ----

  private reply() {
    const a = this.answer
    this.answer = undefined
    return a
  }

  /** Changes to another soundfont. Before the first tap this waits for the audio to start. */
  use(data: ArrayBuffer): Promise<void> {
    this.job++
    return new Promise((ok, fail) => {
      this.answer = { ok, fail }
      this.soundfont = { data, builtin: false }
      this.handOver()
    })
  }

  /** Fetches the built-in piano sound; nothing else waits for it. */
  async load() {
    const job = ++this.job
    this.answer = undefined
    this.set({ state: 'loading', done: 0 })
    try {
      // The cache is missing on plain http and in some private windows
      const cache = await globalThis.caches?.open(CACHE).catch(() => undefined)
      let r = await cache?.match(soundfontUrl)
      if (!r) {
        r = await fetch(soundfontUrl)
        if (!r.ok) throw new Error(`HTTP ${r.status}`)
        if (cache) {
          const copy = r.clone()
          // Older versions of the file go first; a full disk only costs the cache
          cache.keys()
            .then((old) => Promise.all(old.map((k) => cache.delete(k))))
            .then(() => cache.put(soundfontUrl, copy))
            .catch(() => {})
        }
      }
      const data = await this.read(r)
      if (job !== this.job) return
      this.soundfont = { data, builtin: true }
      this.handOver()
    } catch (e) {
      if (job === this.job) this.set({ state: 'failed', why: e instanceof Error ? e.message : String(e) })
    }
  }

  private async read(r: Response): Promise<ArrayBuffer> {
    const total = Number(r.headers.get('content-length')) || 9_456_310
    const out = new Uint8Array(total)
    const more: Uint8Array[] = []
    let n = 0
    for (const reader = r.body!.getReader(); ;) {
      const { done, value } = await reader.read()
      if (done) break
      // With compression the length in the header is not the final one
      if (n + value.length <= total && !more.length) out.set(value, n)
      else more.push(value)
      n += value.length
      this.set({ state: 'loading', done: Math.min(n / total, 0.99) })
    }
    if (n === total) return out.buffer
    const head = n - more.reduce((a, b) => a + b.length, 0)
    return new Blob([out.subarray(0, head), ...(more as Uint8Array<ArrayBuffer>[])]).arrayBuffer()
  }

  private handOver() {
    if (!this.soundfont) return
    if (this.node) {
      const { data, builtin } = this.soundfont
      this.node.port.postMessage({ soundfont: data, builtin, chinese: tr('', 'zh') !== '' }, [data])
      this.soundfont = undefined
    } else {
      // Loaded before the first tap: that is all the user needs to know
      this.set({ state: 'ready' })
    }
  }

  private set(s: Sound) {
    this.sound = s
    this.onSound(s)
  }
}
