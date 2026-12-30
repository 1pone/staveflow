// Keeps the app working without a network. vite.config.ts fills in the version and the files.
const NAME = 'staveflow-__VERSION__'
const FILES = __FILES__

self.addEventListener('install', (e) => {
  e.waitUntil(caches.open(NAME).then((c) => c.addAll(FILES)).then(() => self.skipWaiting()))
})

self.addEventListener('activate', (e) => {
  e.waitUntil((async () => {
    for (const k of await caches.keys()) {
      // The soundfont has its own cache, looked after by the app
      if (k.startsWith('staveflow-') && k !== NAME && k !== 'staveflow-soundfont') await caches.delete(k)
    }
    await self.clients.claim()
  })())
})

self.addEventListener('fetch', (e) => {
  const url = new URL(e.request.url)
  if (e.request.method !== 'GET' || url.origin !== location.origin) return
  if (e.request.mode === 'navigate') {
    // The page itself is fetched first, so that a new version arrives at the next visit
    e.respondWith(fetch(e.request).catch(() => caches.match('./', { ignoreSearch: true })))
  } else {
    e.respondWith(caches.match(e.request).then((r) => r ?? fetch(e.request)))
  }
})
