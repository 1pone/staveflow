// Checks the production build in Safari on an iOS simulator, through safaridriver:
//   node test/safari.mjs <id of a booted simulator>
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'
import { serve } from '../scripts/serve.mjs'

const out = new URL('./out/safari/', import.meta.url).pathname
mkdirSync(out, { recursive: true })
const server = await serve(0, '/some/folder/')
const port = 4798
const driver = spawn('safaridriver', ['-p', String(port)], { stdio: 'inherit' })
const wait = (ms) => new Promise((r) => setTimeout(r, ms))
const call = async (method, path, body) => {
  const r = await fetch(`http://localhost:${port}/session${path}`, { method, body: body && JSON.stringify(body) })
  const { value } = await r.json()
  if (value?.error) throw new Error(`${value.error}: ${value.message}`)
  return value
}
let session
try {
  await wait(1500)
  const { sessionId } = await call('POST', '', { capabilities: { alwaysMatch: {
    browserName: 'safari', platformName: 'iOS', 'safari:useSimulator': true, 'safari:deviceUDID': process.argv[2],
  } } })
  session = `/${sessionId}`
  const run = (f, ...args) => call('POST', `${session}/execute/async`, {
    script: `const done = arguments[arguments.length - 1]; (${f})(...arguments).then(done, e => done({ failed: String(e) }))`, args,
  }).then((v) => { if (v?.failed) throw new Error(v.failed); return v })
  const until = async (f, what) => {
    for (let i = 0; i < 100; i++) {
      if (await run(f)) return
      await wait(100)
    }
    throw new Error(`Timeout: ${what}`)
  }
  const shot = async (n) => writeFileSync(`${out}${n}.png`, Buffer.from(await call('GET', `${session}/screenshot`), 'base64'))
  const finger = (id, x, y) => ({
    type: 'pointer', id, parameters: { pointerType: 'touch' }, actions: [
      { type: 'pointerMove', duration: 0, x: Math.round(x), y: Math.round(y) }, { type: 'pointerDown', button: 0 },
      { type: 'pause', duration: 60 },
    ],
  })
  const press = (f) => call('POST', `${session}/actions`, { actions: [f] })
  // The driver only lifts fingers when it is told to forget them
  const lift = () => call('DELETE', `${session}/actions`)
  const touch = async (f) => {
    await press(f)
    await lift()
    await wait(100)
  }
  const tap = async (selector) => {
    const [x, y] = await run(async (s) => {
      for (let i = 0; i < 30 && !document.querySelector(s); i++) await new Promise((r) => setTimeout(r, 100))
      const r = document.querySelector(s).getBoundingClientRect()
      return [r.x + r.width / 2, r.y + r.height / 2]
    }, selector)
    await touch(finger('f1', x, y))
  }
  const measure = () => run(async () => {
    const { model, stage } = window.staveflow, { audio, core } = model
    for (let i = 0; i < 50 && !audio.node; i++) await new Promise((r) => setTimeout(r, 50))
    const a = audio.ctx.createAnalyser()
    a.fftSize = 8192
    audio.node?.connect(a)
    const d = new Float32Array(a.fftSize), cost = []
    let peak = 0, frames = 0
    stage.onFrame = (_, ms) => { frames++; cost.push(ms) }
    const t0 = performance.now(), p0 = core.playState()?.pos
    while (performance.now() - t0 < 3000) {
      await new Promise((r) => setTimeout(r, 100))
      a.getFloatTimeDomainData(d)
      for (const v of d) peak = Math.max(peak, Math.abs(v))
    }
    const t = (performance.now() - t0) / 1000
    stage.onFrame = null
    return {
      context: audio.ctx.state, rate: audio.ctx.sampleRate, output: audio.ctx.outputLatency ?? null, base: audio.ctx.baseLatency,
      peak, fps: frames / t, cpu: cost.reduce((x, y) => x + y, 0) / cost.length, advance: (core.playState()?.pos - p0) / t,
      sound: audio.sound, toast: model.state.toast, midi: model.state.midi,
    }
  })

  await call('POST', `${session}/url`, { url: `${server.url}?debug&lang=en` })
  await until(async () => window.staveflow?.model.state.sound.state === 'ready', 'start')
  await wait(500)
  await shot('library')
  await tap('[data-id="piece-4"]')
  await run(async () => window.staveflow.model.scrub(228))
  await tap('[data-id="play"]')
  await wait(800)
  const playing = await measure()
  console.log('nocturne ', playing)
  await shot('nocturne')
  assert.ok(playing.peak > 0.02, 'silent')
  assert.ok(Math.abs(playing.advance - 1) < 0.05, 'wrong speed')
  // Tap on the staff: pause
  await touch(finger('f1', 400, 200))
  assert.equal(await run(async () => window.staveflow.model.state.play.playing), false)
  await tap('[data-id="back"]')
  await tap('[data-id="piece-3"]')
  await run(async () => window.staveflow.model.scrub(7.3))
  await wait(300)
  await shot('entertainer')
  await tap('[data-id="back"]')

  await tap('.action')
  await wait(300)
  const size = await run(async () => [innerWidth, innerHeight])
  const held = () => run(async () => [...window.staveflow.model.core.keys()].flatMap((v, k) => (v ? [k] : [])))
  // The driver has only one finger, so chords are tested in Chrome. Slide over the keys:
  const y = size[1] - 110
  const slide = finger('f1', 40, y)
  slide.actions.push({ type: 'pointerMove', duration: 100, x: 140, y }, { type: 'pointerMove', duration: 100, x: 240, y })
  await press(slide)
  assert.deepEqual(await held(), [55])
  const free = await measure()
  console.log('free play', free)
  assert.ok(free.peak > 0.01, 'silent')
  await shot('free')
  await lift()
  assert.deepEqual(await held(), [])

  // An imported file must survive a reload
  await run(async () => {
    const bytes = new TextEncoder().encode(`<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1">
      <measure number="1"><attributes><divisions>1</divisions></attributes>
      <note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration></note></measure></part></score-partwise>`)
    window.staveflow.model.close()
    await window.staveflow.model.importFile(new File([bytes], 'one note.xml'))
  })
  await call('POST', `${session}/refresh`, {})
  await until(async () => window.staveflow?.model.state.pieces.length === 6, 'imported file after reload')
  console.log('import    kept after reload')
} finally {
  if (session) await call('DELETE', session).catch(() => {})
  driver.kill()
  server.close()
}
