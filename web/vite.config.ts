import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { defineConfig, type Plugin } from 'vite'

/** Writes sw.js with the list of files that make the app work offline. */
const offline = (): Plugin => ({
  name: 'offline',
  apply: 'build',
  generateBundle(_, bundle) {
    // The app itself stores the soundfont, because it shows the progress
    const files = Object.keys(bundle).filter((f) => !f.endsWith('.sf2') && f !== 'index.html')
    const all = ['./', ...files.map((f) => `./${f}`), './manifest.webmanifest', './icon-192.png', './favicon.svg']
    const hash = createHash('sha256').update(all.join())
    hash.update(readFileSync('index.html')).update(readFileSync('sw.js'))
    // The glyph outlines inside the engine come from these fonts
    this.emitFile({ type: 'asset', fileName: 'Bravura-OFL.txt', source: readFileSync('../assets/font/OFL.txt') })
    this.emitFile({ type: 'asset', fileName: 'Edwin-OFL.txt', source: readFileSync('../assets/font/Edwin-OFL.txt') })
    this.emitFile({
      type: 'asset',
      fileName: 'sw.js',
      source: readFileSync('sw.js', 'utf8')
        .replace('__VERSION__', hash.digest('hex').slice(0, 12))
        .replace('__FILES__', JSON.stringify(all)),
    })
  },
})

export default defineConfig({
  // Relative addresses: the folder works at any place of a web server
  base: './',
  plugins: [offline()],
  build: { target: ['safari15.4', 'chrome94', 'firefox100'], assetsInlineLimit: 0 },
  assetsInclude: ['**/*.sf2'],
  server: { fs: { allow: ['..'] } },
})
