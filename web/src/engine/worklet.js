// Plays what the engine renders, in its own WebAssembly instance; the render callback is the
// clock of the whole app. Served as it is, so it must not import anything.

class Speaker extends AudioWorkletProcessor {
  constructor(options) {
    super()
    this.waiting = []
    this.port.onmessage = ({ data }) => (this.waiting ? this.waiting.push(data) : this.receive(data))
    // Compiled here because not every browser can send a compiled module to a worklet. This
    // happens once, before there is any sound.
    WebAssembly.instantiate(options.processorOptions.wasm, {}).then(
      ({ instance }) => {
        this.f = instance.exports
        this.self = this.f.audio_new(sampleRate)
        const w = this.waiting
        this.waiting = null
        w.forEach((m) => this.receive(m))
      },
      (e) => this.port.postMessage({ error: String(e) }),
    )
  }

  give(bytes) {
    const p = this.f.web_alloc(bytes.length)
    new Uint8Array(this.f.memory.buffer).set(bytes, p)
    return p
  }

  receive(m) {
    if (m.commands) {
      this.f.audio_commands(this.self, this.give(m.commands), m.commands.length)
    } else if (m.soundfont) {
      const b = new Uint8Array(m.soundfont)
      this.f.sf_language_set(m.chinese)
      const ok = this.f.audio_soundfont(this.self, this.give(b), b.length, m.builtin)
      // There is no TextDecoder in here
      const at = this.f.audio_text(this.self)
      const why = new Uint8Array(this.f.memory.buffer).slice(at, at + this.f.audio_text_len(this.self))
      this.port.postMessage(ok ? { ready: true } : { refused: why })
    } else if (m.measure) {
      this.cost = { ms: 0, blocks: 0 }
    } else if (m.report) {
      this.port.postMessage({ cost: this.cost })
      this.cost = undefined
    }
  }

  process(_, [out]) {
    if (this.waiting) return true
    const n = out[0].length
    const t = this.cost && Date.now()
    const report = this.f.audio_render(this.self, currentTime, n)
    const buffer = this.f.memory.buffer
    if (this.buffer !== buffer || this.left.length !== n) {
      this.buffer = buffer
      this.left = new Float32Array(buffer, this.f.audio_left(this.self), n)
      this.right = new Float32Array(buffer, this.f.audio_right(this.self), n)
    }
    out[0].set(this.left)
    if (out[1]) out[1].set(this.right)
    if (report) this.port.postMessage(new Float64Array(buffer, report, 6).slice())
    if (this.cost) {
      // The only clock here counts whole milliseconds; summed over many blocks it averages out
      this.cost.ms += Date.now() - t
      this.cost.blocks++
    }
    return true
  }
}

registerProcessor('staveflow', Speaker)
