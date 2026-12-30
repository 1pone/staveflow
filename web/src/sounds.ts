// The piano sounds: one is part of the app, others are downloaded when chosen or imported by the
// user. They are kept in this browser (IndexedDB) under their file name.

import catalogue from '../../assets/sounds.tsv?raw'
import { tr } from './lang'
import { Files } from './storage'

export interface Sound {
  /** File name, also what identifies the sound; empty for the built-in one. */
  file: string
  kind: 'builtin' | 'download' | 'imported'
  bytes: number
  /** Stored in this browser. */
  ready: boolean
  name: string
  about: string
}

const KEY = 'staveflow.sound'
const files = new Files<Blob>('staveflow-sounds', 'sounds')

const known = catalogue.split('\n').filter((l) => l && !l.startsWith('#')).map((l) => {
  const [file, bytes, en, zh, about, aboutZh] = l.split('\t')
  return { file, bytes: Number(bytes), names: [en, zh] as const, abouts: [about, aboutZh] as const }
})

/** All sounds in the current language. */
export async function listSounds(): Promise<Sound[]> {
  // Without storage everything still works, only not until the next visit
  const stored = new Map((await files.all().catch(() => [])).map(([n, b]) => [n, b.size]))
  const imported = [...stored].filter(([n]) => !known.some((k) => k.file === n))
  return [
    {
      file: '', kind: 'builtin', bytes: 0, ready: true, name: tr('Upright piano', '立式钢琴'),
      about: tr('Kawai upright, always available', 'Kawai，随应用自带'),
    },
    ...known.map((k): Sound => ({
      file: k.file, kind: 'download', bytes: k.bytes,
      // Another size is an older version
      ready: stored.get(k.file) === k.bytes, name: tr(...k.names), about: tr(...k.abouts),
    })),
    ...imported.map(([file, bytes]): Sound => ({
      file, kind: 'imported', bytes, ready: true, name: file.replace(/\.sf2$/i, ''), about: tr('Imported', '导入'),
    })),
  ]
}

export function chosenSound(): string {
  try { return localStorage.getItem(KEY) ?? '' } catch { return '' }
}

export function rememberSound(file: string) {
  try {
    if (file) localStorage.setItem(KEY, file)
    else localStorage.removeItem(KEY)
  } catch { /* storage is blocked */ }
}

export const readSound = async (file: string) => (await files.get(file))?.arrayBuffer()
export const deleteSound = (file: string) => files.delete(file)

/** Stores the data and returns the name it got: another file of the same name is kept. */
export async function storeSound(file: string, data: Blob): Promise<string> {
  if (known.some((k) => k.file === file && k.bytes === data.size)) {
    await files.put(file, data)
    return file
  }
  const stem = file.replace(/\.sf2$/i, '')
  for (let n = 1; ; n++) {
    const name = n === 1 ? `${stem}.sf2` : `${stem}-${n}.sf2`
    if (known.some((k) => k.file === name)) continue
    const old = await files.get(name)
    if (old && !(await equal(old, data))) continue
    if (!old) await files.put(name, data)
    return name
  }
}

async function equal(a: Blob, b: Blob): Promise<boolean> {
  if (a.size !== b.size) return false
  const [x, y] = await Promise.all([a, b].map(async (f) => new Uint8Array(await f.arrayBuffer())))
  return x.every((v, i) => v === y[i])
}

/** `progress` gets 0...1. */
export async function downloadSound(s: Sound, stop: AbortSignal, progress: (done: number) => void): Promise<Blob> {
  const r = await fetch(new URL(`sounds/${s.file}`, document.baseURI), { signal: stop })
  if (!r.ok) throw new Error(`HTTP ${r.status}`)
  const parts: Uint8Array<ArrayBuffer>[] = []
  let n = 0
  for (const reader = r.body!.getReader(); ;) {
    const { done, value } = await reader.read()
    if (done) break
    parts.push(value as Uint8Array<ArrayBuffer>)
    n += value.length
    progress(Math.min(n / s.bytes, 1))
  }
  if (n !== s.bytes) {
    throw new Error(tr(`the download is damaged (${n} of ${s.bytes} bytes)`, `下载的文件不完整（${n} / ${s.bytes} 字节）`))
  }
  return new Blob(parts)
}

export const megabytes = (n: number) => `${Math.max(Math.round(n / 1e6), 1)} MB`
