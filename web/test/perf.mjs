// Measures the production build in the busiest passage of the Nocturne: npm run perf [-- --window]
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { cpus } from 'node:os'
import { gzipSync } from 'node:zlib'
import { launch } from './browser.mjs'

const SECONDS = 20
const b = await launch({ headless: !process.argv.includes('--window') })
const p = await b.page({ viewport: { width: 1210, height: 834 }, deviceScaleFactor: 2 })
await p.goto(`${b.url}?debug&open=4&seek=228`)
await p.waitForFunction(() => window.staveflow?.model.state.sound.state === 'ready')
const page = await p.evaluate(() => {
  const paint = performance.getEntriesByName('first-contentful-paint')[0]?.startTime
  const { gl } = window.staveflow.stage
  const info = gl.getExtension('WEBGL_debug_renderer_info')
  return { paint, gpu: info && gl.getParameter(info.UNMASKED_RENDERER_WEBGL) }
})
await p.locator('[data-id="play"]').click()
await p.waitForTimeout(1500)

const r = await p.evaluate(async (seconds) => {
  const { model, stage } = window.staveflow, { audio, core } = model, { gl } = stage
  // GPU time, where the browser tells it
  const timer = gl.getExtension('EXT_disjoint_timer_query_webgl2')
  const queries = [], gpu = []
  const render = stage.renderer.render.bind(stage.renderer)
  stage.renderer.render = (f) => {
    const q = timer && gl.createQuery()
    if (q) gl.beginQuery(timer.TIME_ELAPSED_EXT, q)
    render(f)
    if (q) {
      gl.endQuery(timer.TIME_ELAPSED_EXT)
      queries.push(q)
    }
    while (queries.length && gl.getQueryParameter(queries[0], gl.QUERY_RESULT_AVAILABLE)) {
      const done = queries.shift()
      gpu.push(gl.getQueryParameter(done, gl.QUERY_RESULT) / 1e6)
      gl.deleteQuery(done)
    }
  }
  // Which part of the piece belongs to which moment of the audio clock
  let heard, holes = 0
  const onHeard = audio.onHeard
  audio.onHeard = (host, m) => {
    if (heard && Math.abs(heard[0] + heard[1] - m[0]) > 0.001) holes++
    heard = m
    onHeard(host, m)
  }
  const cost = [], gaps = [], off = []
  let last = 0, blocks
  audio.onCost = (c) => (blocks = c)
  audio.node.port.postMessage({ measure: true })
  stage.onFrame = (at, ms) => {
    cost.push(ms)
    if (last) gaps.push(at - last)
    last = at
    const o = audio.ctx.getOutputTimestamp()
    if (heard && o.performanceTime) {
      // What the browser says is leaving the speaker when this frame is seen
      const audible = o.contextTime + (at + stage.interval * 1000 - o.performanceTime) / 1000
      off.push((core.playState().pos - (heard[2] + audible - heard[0])) * 1000)
    }
  }
  await new Promise((r) => setTimeout(r, seconds * 1000))
  stage.onFrame = null
  audio.node.port.postMessage({ report: true })
  while (!blocks) await new Promise((r) => setTimeout(r, 10))
  const stats = (a) => {
    const s = [...a].sort((x, y) => x - y)
    return a.length ? { mean: a.reduce((x, y) => x + y, 0) / a.length, p99: s[Math.floor(s.length * 0.99)], max: s.at(-1) } : null
  }
  return {
    canvas: `${gl.drawingBufferWidth} × ${gl.drawingBufferHeight}`,
    fps: (1000 * gaps.length) / gaps.reduce((x, y) => x + y, 0),
    gap: stats(gaps), late: gaps.filter((g) => g > 25).length, cpu: stats(cost), gpu: stats(gpu), sync: stats(off),
    audio: blocks.ms / ((blocks.blocks * 128 * 1000) / audio.ctx.sampleRate), holes,
    rate: audio.ctx.sampleRate, latency: audio.ctx.outputLatency * 1000,
    still: model.state.play.playing,
  }
}, SECONDS)

// The same passage in the page instead of the worklet, where the clock is precise
const offline = await p.evaluate(async () => {
  const get = async (match) => {
    const url = performance.getEntriesByType('resource').map((e) => e.name).find((n) => n.endsWith(match))
    return new Uint8Array(await (await fetch(url)).arrayBuffer())
  }
  const wasm = await get('.wasm')
  const [{ instance: { exports: f } }, sf] = [await WebAssembly.instantiate(wasm, {}), await get('.sf2')]
  const give = (d) => {
    const at = f.web_alloc(d.length)
    new Uint8Array(f.memory.buffer).set(d, at)
    return at
  }
  const s = f.audio_new(48000)
  const t0 = performance.now()
  f.audio_soundfont(s, give(sf), sf.length)
  const load = performance.now() - t0
  const w = f.web_new(), app = f.web_app(w)
  f.sf_open(app, 4)
  f.sf_seek(app, 228)
  f.sf_play(app, 1)
  const n = f.web_commands(w), c = f.web_commands_data(w)
  const commands = new Uint8Array(f.memory.buffer).slice(c, c + n)
  f.audio_commands(s, give(commands), n)
  const each = []
  for (let i = 0; i < 20 * 375; i++) {
    const t = performance.now()
    f.audio_render(s, i * 128 / 48000, 128)
    each.push(performance.now() - t)
  }
  return { load, share: each.reduce((a, b) => a + b, 0) / 20000, max: Math.max(...each) }
})

const ms = (v) => (v ? `mean ${v.mean.toFixed(2)}, 99% ${v.p99.toFixed(2)}, longest ${v.max.toFixed(2)} ms` : 'not available')
console.log(`${cpus()[0].model}, ${b.browser.browserType().name()} ${b.browser.version()}, ${page.gpu}
canvas            ${r.canvas}, ${SECONDS} s of playing${r.still ? '' : ' (stopped early!)'}
frames            ${r.fps.toFixed(1)} per second; interval ${ms(r.gap)}; ${r.late} later than 25 ms
CPU per frame     ${ms(r.cpu)}
GPU per frame     ${ms(r.gpu)}
audio, worklet    ${(r.audio * 100).toFixed(1)}% of real time at ${r.rate} Hz; ${r.holes} interruptions
audio, in page    ${(offline.share * 100).toFixed(1)}%; longest block ${offline.max.toFixed(2)} of 2.67 ms; soundfont ready in ${offline.load.toFixed(0)} ms
picture − sound   ${r.sync ? `mean ${r.sync.mean.toFixed(1)}, 99% ${r.sync.p99.toFixed(1)} ms` : 'not available'} (output latency ${r.latency.toFixed(0)} ms)
first contents    ${page.paint?.toFixed(0)} ms from a local server`)
const dir = new URL('../dist/assets/', import.meta.url).pathname
for (const f of readdirSync(dir)) {
  const kb = (n) => `${(n / 1024).toFixed(0)} KB`
  console.log(`${f.padEnd(40)} ${kb(statSync(dir + f).size).padStart(8)}   compressed ${kb(gzipSync(readFileSync(dir + f)).length).padStart(8)}`)
}
if (b.problems.length) console.log(b.problems)
await b.close()
