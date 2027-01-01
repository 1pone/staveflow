// Starts the production build in the installed Chrome with a throw-away profile.
import { chromium } from 'playwright-core'
import { serve } from '../scripts/serve.mjs'

/** `known` is another server that the tests answer for. */
export async function launch({ headless = true, extra, known } = {}) {
  // Below the root, as on GitHub Pages
  const server = await serve(0, '/some/folder/', extra)
  const browser = await chromium.launch({
    channel: 'chrome', headless,
    // The real graphics chip instead of the software renderer; no sound from the speakers
    args: ['--use-angle=metal', '--enable-gpu', '--ignore-gpu-blocklist', '--mute-audio'],
  })
  const problems = []
  const outside = []
  return {
    browser, problems, outside, url: server.url,
    /** A page in a fresh profile, unless a context is given. */
    async page(options = {}, context) {
      const c = context ?? await browser.newContext({ locale: 'en-US', ...options })
      const p = await c.newPage()
      p.on('pageerror', (e) => problems.push(`${e}`))
      p.on('console', (m) => m.type() === 'error' && problems.push(m.text()))
      p.on('request', (r) => {
        if (known && r.url().startsWith(known)) return
        if (!r.url().startsWith(server.url) && !/^(blob|data):/.test(r.url())) outside.push(r.url())
      })
      return p
    },
    async close() {
      await browser.close()
      server.close()
    },
  }
}
