import { createRoot } from 'react-dom/client'
import { Core } from './engine/core'
import wasmUrl from './engine/staveflow.wasm?url'
import { listenToKeyboard } from './keyboard'
import { Model } from './model'
import { Stage } from './render/stage'
import './style.css'
import { App } from './ui/app'

async function start() {
  const r = await fetch(wasmUrl)
  if (!r.ok) throw new Error(`HTTP ${r.status}`)
  const wasm = await r.arrayBuffer()
  const model = new Model(await Core.load(wasm), wasm)
  const stage = new Stage(model)
  createRoot(document.getElementById('root')!).render(<App model={model} stage={stage} />)

  // Which of these counts as permission to make sound differs between browsers
  for (const type of ['pointerdown', 'pointerup', 'touchend', 'click']) {
    addEventListener(type, () => model.activate(), { capture: true, passive: true })
  }
  listenToKeyboard(model)
  document.addEventListener('visibilitychange', () => (document.hidden ? model.deactivate() : model.shown()))
  addEventListener('blur', () => model.releaseAll())
  // Safari would zoom the page
  addEventListener('gesturestart', (e) => e.preventDefault())

  await model.restore()
  options(model, stage)
}

/** For tests and measurements: ?open=<n>&seek=<s>&read=page|scroll&zoom=<n>, ?free, ?lang=en|zh, ?debug. */
function options(model: Model, stage: Stage) {
  const q = new URLSearchParams(location.search)
  if (q.has('debug')) Object.assign(window, { staveflow: { model, stage } })
  const lang = q.get('lang')
  if (lang && (lang === 'zh') !== model.state.chinese) model.toggleLanguage()
  if (q.has('free')) model.openFree()
  if (q.has('open')) {
    model.open(Number(q.get('open')))
    if (q.has('seek')) model.scrub(Number(q.get('seek')))
    if (q.has('read')) {
      model.setPaged(q.get('read') === 'page')
      model.setZoom(Number(q.get('zoom') ?? 1))
      model.openReader()
    }
  }
}

start().catch((e) => {
  const p = document.createElement('p')
  p.className = 'fatal'
  p.textContent = `Staveflow could not start. / 无法启动。 ${e instanceof Error ? e.message : e}`
  document.getElementById('root')!.replaceChildren(p)
})

if (import.meta.env.PROD && 'serviceWorker' in navigator) {
  addEventListener('load', () => navigator.serviceWorker.register('./sw.js').catch(() => {}))
}
