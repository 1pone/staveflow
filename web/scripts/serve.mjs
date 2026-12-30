// Serves dist/ as a plain static web server would: npm run preview [port] [folder on the server]
import { createReadStream, existsSync, statSync } from 'node:fs'
import { createServer } from 'node:http'
import { dirname, extname, join, normalize } from 'node:path'
import { fileURLToPath } from 'node:url'

const dist = join(dirname(dirname(fileURLToPath(import.meta.url))), 'dist')
const types = {
  '.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm',
  '.png': 'image/png', '.svg': 'image/svg+xml', '.webmanifest': 'application/manifest+json',
}

/** Resolves to the address; `close` on the result stops the server. `extra` adds files from
 *  elsewhere: path on the server to path on the disk. */
export function serve(port = 0, base = '/', extra = {}) {
  const server = createServer((req, res) => {
    const path = decodeURIComponent(new URL(req.url, 'http://x').pathname)
    const name = path.startsWith(base) ? path.slice(base.length) || 'index.html' : '_'
    const file = extra[name] ?? join(dist, normalize(name))
    if (!(extra[name] || file.startsWith(dist)) || !existsSync(file) || !statSync(file).isFile()) return res.writeHead(404).end()
    res.writeHead(200, {
      'content-type': types[extname(file)] ?? 'application/octet-stream',
      'content-length': statSync(file).size,
      'cache-control': 'no-cache',
    })
    createReadStream(file).pipe(res)
  })
  return new Promise((ok) => server.listen(port, '127.0.0.1', () =>
    ok({ url: `http://127.0.0.1:${server.address().port}${base}`, close: () => server.close() })))
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const { url } = await serve(Number(process.argv[2] ?? 4173), process.argv[3])
  console.log(`${url}   (Ctrl+C stops it)`)
}
