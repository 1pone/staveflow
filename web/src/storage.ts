// Files kept in this browser (IndexedDB) under their name.

const wait = <T>(r: IDBRequest<T>) =>
  new Promise<T>((ok, fail) => {
    r.onsuccess = () => ok(r.result)
    r.onerror = () => fail(r.error)
  })

/** One database with a single store. */
export class Files<T> {
  private db?: Promise<IDBDatabase>

  constructor(private name: string, private store: string) {}

  private open(): Promise<IDBDatabase> {
    return (this.db ??= (() => {
      const r = indexedDB.open(this.name, 1)
      r.onupgradeneeded = () => r.result.createObjectStore(this.store)
      return wait(r)
    })())
  }

  private async read() {
    return (await this.open()).transaction(this.store).objectStore(this.store)
  }

  private async change(f: (s: IDBObjectStore) => void) {
    const t = (await this.open()).transaction(this.store, 'readwrite')
    f(t.objectStore(this.store))
    await new Promise<void>((ok, fail) => {
      t.oncomplete = () => ok()
      t.onabort = t.onerror = () => fail(t.error)
    })
  }

  /** All files in the order of their names. */
  async all(): Promise<[string, T][]> {
    const s = await this.read()
    const [names, files] = await Promise.all([wait(s.getAllKeys()), wait(s.getAll())])
    return names.map((n, i) => [String(n), files[i]])
  }

  async get(name: string): Promise<T | undefined> {
    return wait((await this.read()).get(name))
  }

  put = (name: string, data: T) =>
    // Asks the browser not to clean up by itself
    Promise.all([this.change((s) => s.put(data, name)), navigator.storage?.persist?.().catch(() => false)])

  delete = (name: string) => this.change((s) => s.delete(name))
}

const scores = new Files<Uint8Array>('staveflow', 'scores')

export const loadScores = async (): Promise<[string, Uint8Array][]> =>
  (await scores.all()).map(([n, d]) => [n, new Uint8Array(d)])
export const saveScore = scores.put
export const deleteScore = scores.delete

/** The list of the official library, to browse it without a network. */
const official = new Files<Uint8Array>('staveflow-official', 'index')
export const loadIndex = () => official.get('index').catch(() => undefined)
export const saveIndex = (data: Uint8Array) => official.put('index', data).catch(() => {})

/** Small choices, kept as text. */
export function recall(key: string): string | null {
  try { return localStorage.getItem(`staveflow.${key}`) } catch { return null }
}
export function remember(key: string, value: unknown) {
  try { localStorage.setItem(`staveflow.${key}`, String(value)) } catch { /* storage is blocked */ }
}

/** Titles, folders and so on that the user changed; the scores themselves stay as they are. */
export const NOTES = 'staveflow.library'
export function loadNotes(): string {
  try { return localStorage.getItem(NOTES) ?? '' } catch { return '' }
}
/** Returns whether it could be saved. */
export function saveNotes(notes: string): boolean {
  try {
    localStorage.setItem(NOTES, notes)
    return true
  } catch {
    return false
  }
}
