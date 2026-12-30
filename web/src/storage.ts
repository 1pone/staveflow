// Imported scores, kept in this browser (IndexedDB) under their file name.

let db: Promise<IDBDatabase> | undefined

const wait = <T>(r: IDBRequest<T>) =>
  new Promise<T>((ok, fail) => {
    r.onsuccess = () => ok(r.result)
    r.onerror = () => fail(r.error)
  })

function open(): Promise<IDBDatabase> {
  return (db ??= (() => {
    const r = indexedDB.open('staveflow', 1)
    r.onupgradeneeded = () => r.result.createObjectStore('scores')
    return wait(r)
  })())
}

async function change(f: (s: IDBObjectStore) => void) {
  const t = (await open()).transaction('scores', 'readwrite')
  f(t.objectStore('scores'))
  await new Promise<void>((ok, fail) => {
    t.oncomplete = () => ok()
    t.onabort = t.onerror = () => fail(t.error)
  })
}

/** All files in the order of their names. */
export async function loadScores(): Promise<[string, Uint8Array][]> {
  const s = (await open()).transaction('scores').objectStore('scores')
  const [names, files] = await Promise.all([wait(s.getAllKeys()), wait(s.getAll())])
  return names.map((n, i) => [String(n), new Uint8Array(files[i])])
}

export const saveScore = (name: string, data: Uint8Array) =>
  // Asks the browser not to clean up by itself
  Promise.all([change((s) => s.put(data, name)), navigator.storage?.persist?.().catch(() => false)])

export const deleteScore = (name: string) => change((s) => s.delete(name))
