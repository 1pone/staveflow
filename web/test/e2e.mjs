// End-to-end test of the production build in the installed Chrome: npm run build && npm test
import assert from 'node:assert/strict'
import { copyFileSync, mkdtempSync, readFileSync, rmSync, truncateSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { launch } from './browser.mjs'

const assets = new URL('../../assets/', import.meta.url).pathname
const scores = `${assets}scores/`
// Stands in for the sound to download: another soundfont, padded to the size in the catalogue
const temp = mkdtempSync(join(tmpdir(), 'staveflow-web-'))
const piano = `${assets}soundfont/UprightPianoKW-small.sf2`
const [soundName, soundSize] = readFileSync(`${assets}sounds.tsv`, 'utf8').split('\n')[1].split('\t')
const sound = join(temp, soundName)
copyFileSync(piano, sound)
truncateSync(sound, Number(soundSize))
const official = 'https://1pone.github.io/staveflow-scores/'
const b = await launch({ extra: { [`sounds/${soundName}`]: sound }, known: official })
const id = (n) => `[data-id="${n}"]`

/** Opens the app and waits for the piano sound. */
async function start(p, query = '') {
  await p.goto(`${b.url}?debug&${query}`)
  await p.waitForFunction(() => window.staveflow?.model.state.sound.state === 'ready')
}
const state = (p) => p.evaluate(() => window.staveflow.model.state)
const pos = (p) => p.evaluate(() => window.staveflow.model.core.playState()?.pos)

/** Loudest sample of the next `ms` milliseconds, taken behind the worklet. */
const loudness = (p, ms) => p.evaluate(async (ms) => {
  const { audio } = window.staveflow.model
  while (!audio.node || !audio.running) await new Promise((r) => setTimeout(r, 20))
  const a = audio.ctx.createAnalyser()
  a.fftSize = 8192
  audio.node.connect(a)
  const d = new Float32Array(a.fftSize)
  let peak = 0
  for (const end = performance.now() + ms; performance.now() < end;) {
    await new Promise((r) => setTimeout(r, 100))
    a.getFloatTimeDomainData(d)
    peak = d.reduce((m, v) => Math.max(m, Math.abs(v)), peak)
  }
  audio.node.disconnect(a)
  return peak
}, ms)

/** A stand-in for the browser's MIDI, because there is no keyboard here. */
const fakeMidi = () => {
  window.asked = 0
  const access = { inputs: new Map(), onstatechange: null }
  navigator.requestMIDIAccess = async () => (window.asked++, access)
  navigator.permissions.query = async () => ({ state: 'prompt' })
  window.plug = (name) => {
    access.inputs.set(name, { id: name, name, state: 'connected' })
    access.onstatechange()
  }
  window.unplug = (name) => {
    access.inputs.delete(name)
    access.onstatechange()
  }
  window.midi = (name, ...d) => access.inputs.get(name).onmidimessage({ data: new Uint8Array(d) })
}

/** Counts pixels of a frame per area and colour: [light ink on the staff, notes in the waterfall, white keys]. */
const picture = (p) => p.evaluate(() => {
  const { stage } = window.staveflow, { gl, layout: l } = stage
  stage.draw(performance.now())
  const count = (y0, y1, match) => {
    const d = new Uint8Array(l.width * (y1 - y0) * 4)
    gl.readPixels(0, l.height - y1, l.width, y1 - y0, gl.RGBA, gl.UNSIGNED_BYTE, d)
    let n = 0
    for (let i = 0; i < d.length; i += 4) if (match(d[i], d[i + 1], d[i + 2])) n++
    return n
  }
  const blue = (r, g, b) => b > 190 && b - r > 80, orange = (r, g, b) => r > 190 && r - b > 80
  return [
    count(0, l.fall, (r, g, b) => r > 200 && g > 200 && b > 200),
    count(l.fall, l.piano, (r, g, b) => blue(r, g, b) || orange(r, g, b)),
    count(l.piano, l.height, (r, g, b) => r > 225 && g > 225 && b > 215),
  ]
})

const near = (a, b, d, what) => assert.ok(Math.abs(a - b) <= d, `${what}: ${a} instead of ${b}`)

const tests = {
  async 'the library is there before the sound'() {
    // A service worker would fetch past the gate
    const p = await b.page({ serviceWorkers: 'block' })
    let release
    const gate = new Promise((r) => (release = r))
    await p.route('**/*.sf2', async (r) => {
      await gate
      await r.continue()
    })
    await p.goto(`${b.url}?debug`)
    await p.getByText('The Entertainer').waitFor()
    await p.locator(id('loading')).waitFor()
    // Playing already works: it begins when the sound is there
    await p.locator(id('piece-1')).click()
    await p.locator(id('play')).click()
    await p.waitForTimeout(500)
    assert.equal(await pos(p), 0)
    release()
    await p.waitForFunction(() => window.staveflow.model.core.playState().pos > 0.5)
    assert.equal(await p.locator(id('loading')).count(), 0)
  },

  async 'every built-in piece opens, draws and sounds'() {
    const p = await b.page()
    await start(p)
    assert.equal((await state(p)).pieces.length, 5)
    for (let i = 0; i < 5; i++) {
      await p.locator(id(`piece-${i}`)).click()
      await p.evaluate((s) => window.staveflow.model.scrub(s), [5, 5, 5, 20, 231][i])
      const [ink, notes, keys] = await picture(p)
      assert.ok(ink > 2000 && notes > 2000 && keys > 50000, `piece ${i}: ${[ink, notes, keys]}`)
      const from = await pos(p)
      await p.locator(id('play')).click()
      // Bluetooth headphones take almost a second to start
      await p.waitForFunction((t) => window.staveflow.model.core.playState().pos > t, from)
      assert.ok(await loudness(p, 700) > 0.02, `piece ${i} is silent`)
      await p.locator(id('play')).click()
      await p.waitForTimeout(1500)
      assert.ok(await loudness(p, 300) < 0.003, `piece ${i} rings on after a pause`)
      await p.locator(id('back')).click()
    }
  },

  async 'playing, seeking, speed, loop, mute'() {
    const p = await b.page()
    await start(p)
    await p.locator(id('piece-3')).click()
    await p.locator(id('play')).click()
    await p.waitForFunction(() => window.staveflow.model.core.playState().pos > 0.3)
    const timed = () => p.evaluate(async () => {
      const at = () => [performance.now() / 1000, window.staveflow.model.core.playState().pos]
      const [t0, p0] = at()
      await new Promise((r) => setTimeout(r, 1500))
      const [t1, p1] = at()
      return (p1 - p0) / (t1 - t0)
    })
    near(await timed(), 1, 0.04, 'speed 100%')
    for (let i = 0; i < 10; i++) await p.getByRole('button', { name: 'Less: Speed' }).click()
    assert.equal((await state(p)).play.speed, 50)
    await p.waitForTimeout(500) // until the change is heard, also with Bluetooth
    near(await timed(), 0.5, 0.03, 'speed 50%')

    const bar = await p.locator(id('progress')).boundingBox()
    await p.mouse.click(bar.x + bar.width / 2, bar.y + bar.height / 2)
    const s = await state(p)
    near(await pos(p), s.play.end / 2, 2, 'half of the piece')
    assert.ok(s.play.playing, 'goes on after dragging')
    await p.locator(id('measure')).click()
    await p.getByRole('slider', { name: 'Measure' }).fill('99')
    assert.equal((await state(p)).play.measure, 99)
    await p.keyboard.press('Escape')
    assert.equal((await state(p)).screen, 'play', 'Escape closes only the panel')

    await p.keyboard.press('l')
    await p.keyboard.press('ArrowRight')
    await p.keyboard.press('l')
    assert.equal((await state(p)).play.loop, 2)
    await p.keyboard.press('ArrowLeft')
    await p.keyboard.press('ArrowUp')
    await p.keyboard.press('m')
    await p.keyboard.press(']')
    await p.keyboard.press('-')
    const t = await state(p)
    assert.deepEqual([t.play.speed, t.play.metronome, t.play.window, t.volume], [55, true, 2.4, 70])

    await p.keyboard.press('m')
    await p.keyboard.press('1')
    await p.keyboard.press('2')
    await p.waitForTimeout(1500) // until the last notes have faded
    assert.ok(await loudness(p, 300) < 0.005, 'both hands muted')
    await p.keyboard.press('Space')
    assert.equal((await state(p)).play.playing, false)
    // Staff: tap plays, drag moves
    const c = await p.locator('canvas').boundingBox()
    await p.mouse.click(c.x + 400, c.y + 60)
    assert.equal((await state(p)).play.playing, true)
    await p.keyboard.press('Home')
    await p.keyboard.press('Space')
    await p.mouse.move(c.x + 600, c.y + 60)
    await p.mouse.down()
    await p.mouse.move(c.x + 500, c.y + 60, { steps: 5 })
    await p.mouse.up()
    assert.ok(await pos(p) > 0.3, 'dragging the staff to the left moves on')
  },

  async 'the score full screen: pages, strip, following, zoom'() {
    const p = await b.page({ viewport: { width: 1000, height: 700 } })
    await start(p)
    await p.locator(id('piece-4')).click()
    await p.locator(id('read')).click()
    const reading = () => p.evaluate(() => window.staveflow.model.core.reading())
    const read = async () => (await state(p)).read
    /** Until pages and lines have stopped moving. */
    const still = async () => {
      await p.waitForTimeout(100)
      await p.waitForFunction(() => {
        const { core } = window.staveflow.model
        return core.playState().playing || !core.busy()
      })
    }
    const label = (n) => p.locator(id(n)).getAttribute('aria-label')
    /** Light ink in the upper and the lower half, and red along the cursor. */
    const ink = () => p.evaluate(() => {
      const { stage } = window.staveflow, { gl, layout: l, reader } = stage
      stage.draw(performance.now())
      const count = (x, y, w, h, match) => {
        const d = new Uint8Array(w * h * 4)
        gl.readPixels(x, l.height - y - h, w, h, gl.RGBA, gl.UNSIGNED_BYTE, d)
        let n = 0
        for (let i = 0; i < d.length; i += 4) if (match(d[i], d[i + 1], d[i + 2])) n++
        return n
      }
      const half = l.height >> 1, light = (r, g, b) => r > 200 && g > 200 && b > 200
      const c = window.staveflow.model.core.reading().cursor
      const [x, y, h] = [c.x, c.top, c.bottom - c.top].map((v) => Math.round(v * reader.space))
      return [count(0, 0, l.width, half, light), count(0, half, l.width, half, light),
        count(x - 3, y, 6, h, (r, g, b) => r > 180 && g < 130 && b < 130) / h]
    })

    // Pages: sides, wheel, swipe and keys turn them, the music stays
    await still()
    const [top, bottom, red] = await ink()
    assert.ok(top > 2000 && bottom > 2000 && red > 0.5, `${[top, bottom, red]}`)
    assert.ok((await read()).pages > 3)
    const c = await p.locator('canvas').boundingBox()
    await p.mouse.click(c.x + c.width - 10, c.y + 300)
    assert.deepEqual([(await read()).page, (await read()).following], [1, false])
    await p.mouse.wheel(0, 120)
    await p.waitForFunction(() => window.staveflow.model.state.read.page === 2)
    await still()
    await p.mouse.move(c.x + 300, c.y + 300)
    await p.mouse.down()
    await p.mouse.move(c.x + 500, c.y + 310, { steps: 5 })
    await p.mouse.up()
    assert.equal((await read()).page, 1)
    await p.keyboard.press('PageUp')
    await p.keyboard.press('ArrowRight')
    await p.keyboard.press('ArrowRight')
    assert.deepEqual([(await read()).page, (await state(p)).play.measure], [2, 0])
    await p.locator(id('follow')).click()
    await still()
    assert.deepEqual([(await read()).page, await p.locator(id('follow')).count()], [0, 0])

    // A tap on the notes goes there
    await p.keyboard.press('ArrowRight')
    await still()
    await p.mouse.click(c.x + 500, c.y + 100)
    const { measure } = (await state(p)).play
    assert.ok(measure > 3, `measure ${measure}`)
    assert.deepEqual([(await read()).page, (await read()).following], [1, true])

    // Another size, the same place
    const { pages } = await read()
    await p.locator(id('more')).click()
    for (let i = 0; i < 4; i++) await p.getByRole('button', { name: 'More: Size' }).click()
    await p.keyboard.press('Escape')
    await still()
    assert.ok((await read()).pages > pages && (await state(p)).readSize > 1.4)
    assert.ok((await reading()).cursor)
    assert.equal((await state(p)).play.measure, measure)
    await p.setViewportSize({ width: 700, height: 900 })
    await still()
    assert.ok((await reading()).cursor)

    // The strip: the line that is played stays at the same height
    await p.locator(id('paged')).click()
    assert.match(await label('paged'), /^Scrolling/)
    await still()
    const line = (await reading()).cursor.top
    const seen = new Set()
    for (let i = 0; i < 8; i++) {
      await p.keyboard.press('.')
      await p.waitForTimeout(50)
      near((await reading()).cursor.top, line, 0.01, 'height of the cursor')
      seen.add((await reading()).places.map((l) => l.system).join())
    }
    assert.ok(seen.size > 2, 'lines went by')
    // Looking elsewhere while it plays
    await p.keyboard.press('Space')
    await p.mouse.move(c.x + 300, c.y + 300)
    await p.mouse.wheel(0, 900)
    await p.waitForTimeout(600)
    assert.equal((await read()).following, false)
    const away = (await reading()).places[0]
    await p.waitForTimeout(600)
    assert.deepEqual((await reading()).places[0], away, 'is left alone')
    await p.keyboard.press('Enter')
    await p.waitForTimeout(500)
    near((await reading()).cursor.top, line, 0.01, 'back at the cursor')
    await p.keyboard.press('Shift+Comma')
    assert.equal((await state(p)).play.speed, 95)

    // Out of the score, then out of the piece; how it was read is remembered
    const middle = async (k) => { const b = await p.locator(id(k)).boundingBox(); return b.x + b.width / 2 }
    const out = await middle('unread')
    await p.locator(id('unread')).click()
    near(await middle('read'), out, 1, 'the way out is where the way in was')
    assert.deepEqual([(await state(p)).reading, (await state(p)).play.playing], [false, true])
    assert.equal(await p.evaluate(() => !!document.fullscreenElement), false)
    await p.keyboard.press('f')
    assert.match(await label('paged'), /^Scrolling/)
    await p.keyboard.press('q')
    assert.equal((await state(p)).screen, 'play')
    await p.keyboard.press('q')
    assert.equal((await state(p)).screen, 'library')
    await p.reload()
    await p.waitForFunction(() => window.staveflow)
    assert.deepEqual([(await state(p)).readPaged, (await state(p)).readZoom > 1.4], [false, true])
  },

  async 'imported files are kept, found again and deleted'() {
    const c = await b.browser.newContext({ locale: 'en-US' })
    let p = await b.page({}, c)
    await start(p)
    const file = (name, buffer = readFileSync(`${scores}minuet-in-g.mxl`)) =>
      ({ name, mimeType: 'application/octet-stream', buffer })
    const pick = (f) => p.locator('input[type=file]').setInputFiles(f)
    await pick([file('Mine.mxl')])
    await p.getByText('Imported “').waitFor()
    await pick([file('Mine.mxl')])
    await p.getByText('is already in the library').waitFor()
    await pick([file('broken.mid', Buffer.from('not music'))])
    await p.getByText('Import failed: Unknown format').waitFor()
    assert.equal((await state(p)).pieces.length, 6)
    // Dropped on the page
    const data = [...readFileSync(`${scores}twinkle.musicxml`)]
    await p.evaluate((data) => {
      const d = new DataTransfer()
      d.items.add(new File([new Uint8Array(data)], '小星星.musicxml'))
      dispatchEvent(new DragEvent('drop', { dataTransfer: d, bubbles: true, cancelable: true }))
    }, data)
    await p.waitForFunction(() => window.staveflow.model.state.pieces.length === 7)
    await p.waitForTimeout(200)

    await p.reload()
    await p.waitForFunction(() => window.staveflow?.model.state.pieces.length === 7)
    await p.locator(id('piece-5')).click()
    await p.locator(id('play')).click()
    assert.ok(await loudness(p, 700) > 0.02)
    await p.locator(id('back')).click()
    await p.getByRole('button', { name: 'Delete “' }).nth(5).click()
    await p.getByRole('dialog').getByRole('button', { name: 'Delete' }).click()
    await p.getByText('Removed from the library').waitFor()
    await p.reload()
    await p.waitForFunction(() => window.staveflow?.model.state.pieces.length === 6)

    // Without a network, from the second visit on
    await p.evaluate(() => navigator.serviceWorker.ready)
    await c.setOffline(true)
    p = await b.page({}, c)
    await start(p)
    assert.equal((await state(p)).pieces.length, 6)
    await p.locator(id('piece-0')).click()
    await p.locator(id('play')).click()
    assert.ok(await loudness(p, 700) > 0.02, 'sounds offline')
    await c.close()
  },

  async 'sounds are downloaded, imported, remembered and deleted'() {
    // A service worker would fetch past the routes
    const c = await b.browser.newContext({ locale: 'en-US', serviceWorkers: 'block' })
    const p = await b.page({}, c)
    await start(p)
    const inUse = () => p.evaluate(() => window.staveflow.model.state.soundInUse)
    const row = (file) => p.locator(id(`sound-${file}`))
    const idle = () => p.waitForFunction(() => !window.staveflow.model.state.soundJob)
    await p.keyboard.press('s')
    await row(soundName).getByText('Download').waitFor()

    // Nothing is fetched before it is chosen; a stopped or broken download changes nothing
    let gate
    await p.route('**/sounds/*.sf2', (r) => new Promise((ok) => (gate = () => ok(r.abort()))))
    await row(soundName).click()
    await p.getByRole('button', { name: 'Stop' }).waitFor()
    while (!gate) await p.waitForTimeout(20)
    await p.getByRole('button', { name: 'Stop' }).click()
    await p.getByRole('dialog').getByText('Download stopped').waitFor()
    gate()
    await p.unroute('**/sounds/*.sf2')
    await p.route('**/sounds/*.sf2', (r) => r.fulfill({ body: 'short' }))
    await row(soundName).click()
    await p.getByRole('dialog').getByText('the download is damaged').waitFor()
    await p.unroute('**/sounds/*.sf2')
    await idle()
    assert.equal(await inUse(), '')

    await row(soundName).click()
    await row(soundName).getByText('In use').waitFor({ timeout: 60000 })
    assert.ok(await loudness(p, 700) > 0.01, 'a few notes to hear it')

    // The next visit starts with it and does not fetch it again
    let fetched = 0
    p.on('request', (r) => r.url().endsWith('.sf2') && fetched++)
    await p.reload()
    await p.waitForFunction(() => window.staveflow?.model.state.sound.state === 'ready')
    await p.locator(id('piece-1')).click()
    await p.locator(id('play')).click()
    assert.ok(await loudness(p, 700) > 0.02)
    await p.locator(id('back')).click()
    assert.deepEqual([await inUse(), fetched], [soundName, 0])

    // The user's own files
    const pick = (name, buffer) => p.locator('input[type=file]')
      .setInputFiles([{ name, mimeType: 'application/octet-stream', buffer }])
    await p.getByRole('button', { name: 'Sound' }).click()
    await pick('Mine.sf2', readFileSync(piano))
    await row('Mine.sf2').getByText('In use').waitFor()
    await idle()
    await pick('Mine.sf2', readFileSync(piano))
    await idle()
    await pick('broken.sf2', Buffer.from('RIFFxxxx'))
    await p.getByRole('dialog').getByText('Cannot use this sound').waitFor()
    await idle()
    assert.deepEqual([await inUse(), (await state(p)).sounds.length], ['Mine.sf2', 4])

    await p.getByRole('button', { name: 'Delete “Mine”' }).click()
    await p.getByRole('dialog', { name: 'Delete' }).getByRole('button', { name: 'Delete' }).click()
    await row('builtin').getByText('In use').waitFor()
    await p.keyboard.press('Escape')
    await p.locator(id('piece-1')).click()
    await p.locator(id('play')).click()
    assert.ok(await loudness(p, 700) > 0.02)
    await c.close()
  },

  async 'search, edit, folders, delete and restore'() {
    const c = await b.browser.newContext({ locale: 'en-US' })
    const p = await b.page({}, c)
    await start(p)
    const list = () => p.locator('.library li b').allTextContents()
    const dialog = p.getByRole('dialog'), save = dialog.getByRole('button', { name: 'Save' })
    const field = p.locator(id('search'))
    assert.equal((await list()).length, 5)

    // Search: with the keyboard only, accents and case do not matter
    await p.keyboard.press('/')
    await p.keyboard.type('CHÖPIN op')
    assert.deepEqual(await list(), ['Nocturne in C minor, Op. 48 No. 1'])
    await p.keyboard.press('Enter')
    assert.equal((await state(p)).play.title, 'Nocturne in C minor, Op. 48 No. 1')
    await p.locator(id('back')).click()
    await field.fill('zzz')
    await p.getByText('Nothing found').waitFor()
    await field.press('Escape')
    assert.equal((await list()).length, 5)

    // Edit, with a new folder on the way
    await p.getByRole('button', { name: 'Edit “The Entertainer”' }).click()
    await dialog.getByLabel('Title').fill('Rag')
    await dialog.getByLabel('Composer').fill('')
    await dialog.getByLabel('2', { exact: true }).check()
    await dialog.getByLabel('Folder').selectOption('New folder…')
    await dialog.getByLabel('Name of the new folder').fill('Ragtime')
    await save.click()
    await p.getByText('Saved').waitFor()
    assert.deepEqual((await list()).slice(0, 2), ['Ragtime', 'Twinkle, Twinkle, Little Star'])
    await p.locator(id('folder-0')).click()
    assert.deepEqual(await list(), ['Rag'])
    await p.getByRole('img', { name: 'Level 2 of 5' }).waitFor()

    // Imported here, stays here
    await p.locator('input[type=file]').setInputFiles([
      { name: 'Mine.mxl', mimeType: 'application/octet-stream', buffer: readFileSync(`${scores}minuet-in-g.mxl`) }])
    await p.getByText('Imported “').waitFor()
    assert.equal((await list()).length, 2)

    // Folders: rename, refuse a second one of the same name
    await p.getByRole('button', { name: 'Rename the folder' }).click()
    await dialog.getByLabel('Name').fill('Joplin')
    await dialog.getByLabel('Name').press('Enter')
    await p.getByRole('heading', { name: 'Joplin' }).waitFor()
    await p.keyboard.press('Escape')
    await p.keyboard.press('n')
    await dialog.getByLabel('Name').fill('joplin')
    await save.click()
    await dialog.getByText('There is already a folder with this name').waitFor()
    await dialog.getByLabel('Name').fill('Bach')
    await save.click()
    assert.deepEqual((await list()).slice(0, 2), ['Bach', 'Joplin'])

    // A built-in piece can go and come back
    await p.getByRole('button', { name: 'Delete “Twinkle' }).click()
    await dialog.getByRole('button', { name: 'Delete' }).click()
    await p.getByText('Removed from the library').waitFor()

    // All of it is there on the next visit, and in another tab
    const other = await b.page({}, c)
    await start(other)
    await p.reload()
    await p.waitForFunction(() => window.staveflow?.model.state.pieces.length === 5)
    assert.deepEqual((await list()).slice(0, 3), ['Bach', 'Joplin', 'Ode to Joy (Easy)'])
    await field.fill('joplin')
    assert.equal((await list()).length, 2)
    await p.getByRole('button', { name: 'Clear' }).click()
    await p.getByRole('button', { name: 'Restore built-in pieces (1)' }).click()
    assert.equal((await list())[2], 'Twinkle, Twinkle, Little Star')
    await p.getByRole('button', { name: 'Delete “Joplin”' }).click()
    await dialog.getByRole('button', { name: 'Delete' }).click()
    await p.getByText('Folder deleted').waitFor()
    assert.deepEqual([(await state(p)).pieces.length, (await list()).length], [6, 7])
    await other.waitForFunction(() => window.staveflow.model.state.folders.join() === 'Bach')
    await c.close()
  },

  async 'official library: search, download, open, offline'() {
    // A service worker would fetch past the routes
    const c = await b.browser.newContext({ locale: 'en-US', serviceWorkers: 'block' })
    const p = await b.page({}, c)
    const score = readFileSync(`${scores}minuet-in-g.mxl`), nocturne = 'scores/chopin/nocturnes/op-09-no-2.mxl'
    const row = (path, title, zh, composer, composerZh) => [path, score.length, title, zh, composer, composerZh,
      'Collection', '作品集', 4, 'Nickname', 'CC BY 4.0', 'Somebody', 'https://example.org'].join('\t')
    const index = `# test
path\tbytes\ttitle\ttitle_zh\tcomposer\tcomposer_zh\tcollection\tcollection_zh\tlevel\taliases\tlicense\tcredit\tsource
${row(nocturne, 'Nocturne, Op. 9 No. 2', '夜曲 Op. 9 No. 2', 'Frédéric Chopin', '肖邦')}
${row('scores/bach/suites/one.mxl', 'Suite, Op. 2 No. 9', '组曲', 'Bach', '巴赫')}
`
    // What the other server answers for the list and for a piece
    const answer = { list: index, piece: 'short' }
    let fetched = 0
    await p.route(`${official}**`, (r) => {
      const list = r.request().url().endsWith('index.tsv')
      if (!list) fetched++
      return r.fulfill({ body: list ? answer.list : answer.piece, headers: { 'access-control-allow-origin': '*' } })
    })
    await start(p)
    const dialog = p.getByRole('dialog'), list = () => p.locator('.official li b').allTextContents()
    await p.getByRole('button', { name: 'Official library' }).click()
    await dialog.getByText('CC BY 4.0 · Somebody').first().waitFor()
    assert.deepEqual(await list(), ['Suite, Op. 2 No. 9', 'Nocturne, Op. 9 No. 2'])
    for (const q of ['op9 no2', '9 2', 'FREDERIC', '肖邦 夜曲']) {
      await p.locator(id('official-search')).fill(q)
      assert.deepEqual(await list(), ['Nocturne, Op. 9 No. 2'], q)
    }
    // A broken download leaves nothing behind
    await p.keyboard.press('Enter')
    await dialog.getByText('the download is damaged').waitFor()
    assert.equal((await state(p)).pieces.length, 5)
    answer.piece = score
    await p.keyboard.press('Enter')
    await dialog.getByText('Downloaded “Nocturne').waitFor()
    await dialog.getByText('In your library').waitFor()
    assert.equal(fetched, 2)
    await p.keyboard.press('Enter')
    assert.deepEqual([(await state(p)).screen, (await state(p)).play.title], ['play', 'Nocturne, Op. 9 No. 2'])
    await p.locator(id('back')).click()
    assert.equal((await state(p)).folder, 'Frédéric Chopin')

    // Kept for the next visit, as is the list
    answer.list = '<html>'
    await p.reload()
    await p.waitForFunction(() => window.staveflow?.model.state.pieces.length === 6)
    await p.keyboard.press('o')
    await dialog.getByText('This is the list from last time').waitFor()
    assert.equal((await list()).length, 2)
    await p.locator(id(nocturne)).click()
    assert.deepEqual([(await state(p)).screen, fetched], ['play', 2])
    await c.close()
  },

  async 'free play with mouse, keyboard and fingers'() {
    const p = await b.page({ hasTouch: true, viewport: { width: 1200, height: 800 } })
    await start(p)
    await p.getByRole('button', { name: 'Free play' }).click()
    const c = await p.locator('canvas').boundingBox()
    const held = () => p.evaluate(() => [...window.staveflow.model.core.keys()].flatMap((v, k) => (v ? [k] : [])))
    const x = (white) => c.x + (white + 0.5) * (c.width / 24), y = c.y + c.height * 0.95
    await p.mouse.move(x(0), y)
    await p.mouse.down()
    assert.deepEqual(await held(), [48])
    assert.ok(await loudness(p, 400) > 0.02)
    await p.mouse.move(x(1), y) // slides to the next key
    assert.deepEqual(await held(), [50])
    await p.mouse.up()
    assert.deepEqual(await held(), [])

    const cdp = await p.context().newCDPSession(p)
    const touch = (type, points) => cdp.send('Input.dispatchTouchEvent', {
      type, touchPoints: points.map((w, id) => ({ x: x(w), y, id })),
    })
    await touch('touchStart', [7])
    await touch('touchStart', [7, 9, 11])
    assert.deepEqual(await held(), [60, 64, 67])
    await touch('touchEnd', [])
    assert.deepEqual(await held(), [])

    await p.keyboard.down('q')
    await p.keyboard.down('e')
    assert.deepEqual(await held(), [60, 64])
    await p.keyboard.up('q')
    await p.keyboard.press('ArrowRight')
    await p.keyboard.up('e')
    assert.deepEqual(await held(), [])
    await p.keyboard.press('Space')
    await p.keyboard.press('Tab')
    await p.keyboard.press('PageUp')
    const { free } = await state(p)
    assert.deepEqual([free.base, free.sustain, free.metronome, free.bpm], [60, true, true, 95])
    assert.ok((await picture(p))[1] > 500, 'notes rise from the keys')
    await p.keyboard.press('Backspace')
    assert.equal((await state(p)).free.hasNotes, false)
    await p.keyboard.press('Escape')
    assert.equal((await state(p)).screen, 'library')
  },

  async 'the score full screen follows a MIDI keyboard'() {
    const p = await b.page({ viewport: { width: 700, height: 420 } })
    await p.addInitScript(fakeMidi)
    await start(p)
    await p.locator(id('piece-2')).click()
    await p.locator(id('read')).click()
    const play = async (...notes) => {
      for (const k of notes) {
        await p.evaluate((k) => {
          window.midi('Piano One', 0x90, k, 80)
          window.midi('Piano One', 0x80, k, 0)
        }, k)
        await p.waitForTimeout(120)
      }
      return (await state(p)).play.measure
    }
    // Asks for the keyboard when it is switched on, not before
    assert.equal(await p.evaluate(() => window.asked), 0)
    await p.locator(id('listen')).click()
    await p.getByText('Will follow your playing').waitFor()
    assert.equal(await p.evaluate(() => window.asked), 1)
    await p.evaluate(() => window.plug('Piano One'))
    await p.getByText('MIDI connected: Piano One').waitFor()
    const bars = [[74, 67, 69, 71, 72], [74, 67, 67], [76, 72, 74, 76, 78], [79, 67, 67], [72, 74, 72, 71, 69]]
    for (const [i, notes] of bars.entries()) assert.equal(await play(...notes), i)
    // The next note stands out, and a wrong one is marked in red
    const colours = () => p.evaluate(() => {
      const { stage } = window.staveflow, { gl, layout: l } = stage
      stage.draw(performance.now())
      const d = new Uint8Array(l.width * l.height * 4)
      gl.readPixels(0, 0, l.width, l.height, gl.RGBA, gl.UNSIGNED_BYTE, d)
      let next = 0, wrong = 0
      for (let i = 0; i < d.length; i += 4) {
        const [r, g, b] = [d[i], d[i + 1], d[i + 2]]
        if (r > 70 && g > 70 && r < 130 && r - b > 30 && g - b > 25) next++
        if (r > 230 && g < 90 && b < 90) wrong++
      }
      return { next, wrong }
    })
    const before = await colours()
    assert.ok(before.next > 500 && before.wrong === 0, JSON.stringify(before))
    await play(75)
    assert.ok((await colours()).wrong > 20)
    await p.screenshot({ path: new URL('./out/wrong.png', import.meta.url).pathname })
    // A bar once more, after a wrong note
    await p.waitForTimeout(700)
    await play(...bars[3].slice(0, 2), 61)
    await p.waitForTimeout(700)
    await play(...bars[2])
    assert.equal(await play(...bars[3]), 3)
    await p.keyboard.press('k')
    await p.getByText('No longer following').waitFor()
    assert.equal(await play(...bars[4]), 3)
    await p.keyboard.press('k')
    assert.equal(await p.evaluate(() => localStorage.getItem('staveflow.listening')), 'true')
  },

  async 'MIDI keyboard: permission on use, hot plug, velocity, sustain'() {
    const p = await b.page()
    await p.addInitScript(fakeMidi)
    await start(p)
    await p.keyboard.press('f')
    assert.equal(await p.evaluate(() => window.asked), 0)
    await p.locator(id('midi')).click()
    await p.getByText('No MIDI keyboard').waitFor()
    await p.evaluate(() => window.plug('Piano One'))
    await p.getByText('MIDI connected: Piano One').waitFor()
    await p.evaluate(() => {
      window.midi('Piano One', 0x90, 60, 20)
      window.midi('Piano One', 0xb0, 64, 127)
    })
    await p.waitForFunction(() => window.staveflow.model.state.free.sustain)
    const soft = await loudness(p, 400)
    await p.evaluate(() => window.midi('Piano One', 0x90, 64, 120))
    const loud = await loudness(p, 400)
    assert.ok(soft > 0.0005 && loud > soft * 2, `soft ${soft}, loud ${loud}`)
    await p.evaluate(() => window.unplug('Piano One'))
    await p.getByText('MIDI device disconnected').waitFor()
    assert.ok(await p.evaluate(() => window.staveflow.model.core.keys().every((k) => k === 0)))
  },

  async 'usable with the Tab key, language is remembered, hidden pages are quiet'() {
    const p = await b.page({ viewport: { width: 390, height: 844 } })
    await start(p)
    await p.keyboard.press('Tab')
    await p.keyboard.press('Tab')
    await p.keyboard.press('Tab')
    await p.keyboard.press('Tab')
    await p.keyboard.press('Enter') // the language button
    assert.equal((await state(p)).chinese, true)
    await p.getByRole('button', { name: '自由演奏' }).waitFor()
    await p.reload()
    await p.getByRole('button', { name: '自由演奏' }).waitFor()
    await p.waitForFunction(() => window.staveflow)
    await p.keyboard.press('ArrowDown')
    await p.keyboard.press('ArrowDown')
    await p.keyboard.press('Enter')
    assert.equal((await state(p)).play.title, 'Minuet in G major, BWV Anh. 114')
    await p.keyboard.press('Space')
    await p.waitForFunction(() => window.staveflow.model.core.playState().pos > 0.3)
    await p.evaluate(() => {
      Object.defineProperty(document, 'hidden', { value: true, configurable: true })
      document.dispatchEvent(new Event('visibilitychange'))
    })
    assert.equal((await state(p)).play.playing, false)
    await p.waitForFunction(() => window.staveflow.model.audio.ctx.state === 'suspended')
    await p.evaluate(() => delete document.hidden)
    await p.keyboard.press('Space')
    const from = await pos(p)
    await p.waitForFunction((from) => window.staveflow.model.core.playState().pos > from + 0.3, from)
  },
}

let failed = 0
const only = process.argv[2]
const names = Object.keys(tests).filter((n) => !only || n.includes(only))
// Two at a time: enough to be quick, few enough for the sound to keep up on a busy machine
await Promise.all([0, 1].map(async () => {
  for (let n; (n = names.shift());) {
    const t = Date.now()
    try {
      await tests[n]()
      console.log(`ok    ${n} (${((Date.now() - t) / 1000).toFixed(1)} s)`)
    } catch (e) {
      failed++
      console.log(`FAIL  ${n}\n${e.stack}`)
    }
  }
}))
for (const p of b.problems) console.log(`error in the page: ${p}`)
for (const u of b.outside) console.log(`request to another server: ${u}`)
await b.close()
rmSync(temp, { recursive: true })
process.exitCode = failed || b.problems.length || b.outside.length ? 1 : 0
