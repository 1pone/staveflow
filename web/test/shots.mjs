// Screenshots of every screen at several sizes, into test/out/shots.
import { mkdirSync } from 'node:fs'
import { launch } from './browser.mjs'

const sizes = {
  portrait: { viewport: { width: 834, height: 1210 }, deviceScaleFactor: 2, hasTouch: true, isMobile: true },
  landscape: { viewport: { width: 1210, height: 834 }, deviceScaleFactor: 2, hasTouch: true, isMobile: true },
  desktop: { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2 },
  small: { viewport: { width: 320, height: 568 }, deviceScaleFactor: 2, hasTouch: true, isMobile: true },
  phone: { viewport: { width: 390, height: 844 }, deviceScaleFactor: 3, hasTouch: true, isMobile: true },
}
const only = process.argv.slice(2)
const dir = new URL('./out/shots/', import.meta.url).pathname
mkdirSync(dir, { recursive: true })
const b = await launch()
await Promise.all(Object.entries(sizes).filter(([n]) => !only.length || only.includes(n)).map(async ([name, size]) => {
  const p = await b.page(size)
  const go = async (query, shot, f) => {
    await p.goto(`${b.url}?debug&${query}`)
    await p.waitForFunction(() => window.staveflow?.model.state.sound.state === 'ready')
    if (f) await f()
    await p.waitForTimeout(400)
    await p.screenshot({ path: `${dir}${name}-${shot}.png` })
  }
  await go('', 'library')
  await go('lang=zh', 'library-zh')
  await go('lang=zh', 'folders', () => p.evaluate(() => {
    const { model } = window.staveflow, all = model.state.pieces
    model.savePiece(4, { ...all[4], folder: '肖邦' })
    model.savePiece(2, { ...all[2], folder: '巴洛克时期的小步舞曲和其他舞曲' })
    model.state.pieces.length === 5 && (model.askDelete({ piece: 0 }), model.answerDelete(true))
  }))
  await go('lang=zh', 'folder', () => p.locator('[data-id="folder-1"]').click())
  await go('lang=zh', 'search', () => p.locator('[data-id="search"]').fill('c'))
  await go('lang=zh', 'edit', () => p.evaluate(() => window.staveflow.model.edit({ piece: 0 })))
  await p.evaluate(() => localStorage.clear())
  await go('lang=en', 'sounds', () => p.evaluate(() => window.staveflow.model.showSounds(true)))
  // Moments of the iPad pictures
  await go('lang=en&open=3&seek=7.3', 'entertainer')
  await go('open=4&seek=268', 'nocturne')
  await go('free', 'free', () => p.evaluate(async () => {
    const { model } = window.staveflow
    model.toggleSustain()
    for (const k of [55, 59, 64, 69, 71, 72, 74, 76, 77, 79, 81]) {
      model.press(k, 80)
      await new Promise((r) => setTimeout(r, 90))
      model.release(k)
    }
    model.press(66, 80)
  }))
}))
console.log(b.problems, b.outside)
await b.close()
