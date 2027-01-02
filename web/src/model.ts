import { AudioOutput, now, type Sound } from './engine/audio'
import { download } from './download'
import { Core, type FreeState, type Item, type OfficialPiece, type PlayState } from './engine/core'
import { setLanguage, startLanguage, tr } from './lang'
import { MidiInput, type MidiState } from './midi'
import {
  chosenSound, deleteSound, downloadSound, listSounds, readSound, rememberSound, storeSound, type Sound as PianoSound,
} from './sounds'
import {
  deleteScore, loadIndex, loadNotes, loadScores, NOTES, recall, remember, saveIndex, saveNotes, saveScore,
} from './storage'

/** What the controls show while a score plays; only replaced when something changes. */
export interface PlayInfo {
  title: string
  playing: boolean
  measure: number
  measures: number
  bpm: number
  speed: number
  window: number
  muteRight: boolean
  muteLeft: boolean
  metronome: boolean
  loop: number
  loopStart: number
  loopEnd: number
  end: number
}

export interface FreeInfo {
  base: number
  bpm: number
  metronome: boolean
  sustain: boolean
  hasNotes: boolean
}

/** What the controls of the full screen score show. */
export interface ReadInfo {
  following: boolean
  page: number
  pages: number
}

export interface State {
  screen: 'library' | 'play' | 'free'
  pieces: Item[]
  folders: string[]
  /** The open folder. */
  folder: string | null
  query: string
  /** Index in `rows`. */
  selected: number
  /** The piece or folder being changed; a folder of -1 is a new one. */
  editing: Row | null
  play: PlayInfo
  /** The score fills the screen. */
  reading: boolean
  read: ReadInfo
  /** In pages, or as one long strip. */
  readPaged: boolean
  /** The cursor goes where the user plays. */
  listening: boolean
  /** Size of the music that was asked for, 1 being usual for the screen. */
  readZoom: number
  /** The size it has: whole pixels, and small enough for a line to fit. */
  readSize: number
  free: FreeInfo
  volume: number
  devices: string[]
  midi: MidiState
  sound: Sound
  toast: { text: string; bad: boolean } | null
  chinese: boolean
  /** About to be deleted, waiting for an answer. */
  confirmDelete: Row | null
  sounds: PianoSound[]
  /** File name, empty for the built-in one. */
  soundInUse: string
  /** A sound on its way: downloaded so far (0...1), or null while the engine reads it. */
  soundJob: { file: string; done: number | null } | null
  /** The window to choose a sound is open. */
  choosingSound: boolean
  confirmDeleteSound: string | null
  official: Browse
}

/** The window of the official library. */
export interface Browse {
  open: boolean
  list: OfficialPiece[]
  query: string
  /** Index in `foundOfficial`. */
  selected: number
  loading: boolean
  /** Why the list could not be updated. */
  problem: string | null
  /** On its way: downloaded so far (0...1). */
  job: { path: string; done: number } | null
}

/** A line of the library: indices of `folders` or `pieces`. */
export type Row = { folder: number } | { piece: number }

export type Key =
  | 'up' | 'down' | 'left' | 'right' | 'pageUp' | 'pageDown' | 'home' | 'end'
  | 'enter' | 'space' | 'tab' | 'escape' | 'backspace'
  | { char: string }

const same = <T extends object>(a: T, b: T) => (Object.keys(b) as (keyof T)[]).every((k) => a[k] === b[k])
const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), hi)

/** Owns the engine and connects it to sound, MIDI and the interface. */
export class Model {
  state: State
  readonly audio: AudioOutput
  /** Shows the file picker; set by the interface. */
  pickFiles = () => {}
  /** Puts the cursor into the search field; set by the library. */
  focusSearch = () => {}
  /** Redraws the stage; set by the stage while it is on screen. */
  wakeStage: (() => void) | null = null
  /** A computer keyboard is in use: its keys are printed on the piano. */
  hasKeyboard = matchMedia('(any-hover: hover) and (any-pointer: fine)').matches

  private listeners = new Set<() => void>()
  private posListeners = new Set<(pos: number) => void>()
  private shownPos = -1
  private midi = new MidiInput()
  private typing = new Map<string, number>()
  private toastTimer = 0
  private download?: AbortController
  private officialList?: AbortController
  private officialPiece?: AbortController
  private leaving = false
  private wakeLock?: Promise<WakeLockSentinel | undefined>

  constructor(readonly core: Core, wasm: ArrayBuffer) {
    const chinese = startLanguage()
    core.setLanguage(chinese)
    core.setNotes(loadNotes())
    this.audio = new AudioOutput(wasm)
    this.state = {
      screen: 'library',
      pieces: core.items(),
      folders: core.folders(),
      folder: null,
      query: '',
      selected: 0,
      editing: null,
      play: {
        title: '', playing: false, measure: 0, measures: 0, bpm: 0, speed: 100, window: 3, muteRight: false,
        muteLeft: false, metronome: false, loop: 0, loopStart: 0, loopEnd: 0, end: 0,
      },
      reading: false,
      read: { following: true, page: 0, pages: 0 },
      readPaged: recall('readPaged') !== 'false',
      listening: recall('listening') === 'true',
      readZoom: Number(recall('readZoom')) || 1,
      readSize: 1,
      free: { base: 48, bpm: 90, metronome: false, sustain: false, hasNotes: false },
      volume: core.volume(),
      devices: [],
      midi: this.midi.state,
      sound: this.audio.sound,
      toast: null,
      chinese,
      confirmDelete: null,
      sounds: [],
      soundInUse: chosenSound(),
      soundJob: null,
      choosingSound: false,
      confirmDeleteSound: null,
      official: { open: false, list: [], query: '', selected: 0, loading: false, problem: null, job: null },
    }
    this.audio.onHeard = (host, r) => core.heard(host, r)
    this.audio.onSound = (sound) => {
      // Whole percents are enough
      const old = this.state.sound
      if (old.state === 'loading' && sound.state === 'loading'
        && Math.floor(old.done * 100) === Math.floor(sound.done * 100)) return
      this.set({ sound })
    }
    this.audio.onInterrupt = () => this.setPlaying(false)
    this.audio.onError = (why) => this.say(tr('No sound: ', '无法发声：') + why, true)
    core.readListen(this.state.listening)
    this.midi.onMessage = (a, b, c) => {
      core.midi(a, b, c)
      this.changed()
    }
    this.midi.onState = () => this.set({ midi: this.midi.state })
    this.midi.onChange = (devices, lost) => {
      if (lost) core.releaseAll(now())
      this.set({ devices })
      this.say(devices.length
        ? tr('MIDI connected: ', '已连接 MIDI：') + devices.join(tr(', ', '、'))
        : tr('MIDI device disconnected', 'MIDI 设备已断开'))
      this.changed()
    }
    this.midi.resume()
    this.startSound()
    // Leaving the full screen of the browser, with Escape for example, leaves that of the score
    document.addEventListener('fullscreenchange', () => {
      if (!document.fullscreenElement) {
        // The news of our own leaving comes late: the score may be open again by then
        if (!this.leaving) this.closeReader()
        this.leaving = false
      } else if (!this.state.reading) this.leaveFullscreen()
    })
    // Arranged in another tab
    addEventListener('storage', (e) => {
      if (e.key !== NOTES) return
      core.setNotes(e.newValue ?? '')
      this.set({ editing: null, confirmDelete: null })
      this.listPieces()
    })
  }

  // ---- For React ----

  subscribe = (f: () => void) => {
    this.listeners.add(f)
    return () => { this.listeners.delete(f) }
  }

  /** The position, apart from the rest because it changes many times a second. */
  onPosition(f: (pos: number) => void) {
    this.posListeners.add(f)
    f(Math.max(this.shownPos, 0))
    return () => { this.posListeners.delete(f) }
  }

  private set(change: Partial<State>) {
    this.state = { ...this.state, ...change }
    this.listeners.forEach((f) => f())
  }

  say(text: string, bad = false) {
    this.set({ toast: { text, bad } })
    clearTimeout(this.toastTimer)
    this.toastTimer = window.setTimeout(() => this.set({ toast: null }), bad ? 8000 : 4000)
  }

  // ---- Coming and going ----

  /** After a tap or key press, the only moment when a browser allows sound to start. */
  activate() {
    if (!this.audio.running && !document.hidden) this.audio.start()
  }

  /** In the background nothing is visible, so nothing plays either. */
  deactivate() {
    this.setPlaying(false)
    this.releaseAll()
    this.audio.stop()
  }

  /** Back in the foreground: the browser has let go of the screen in the meantime. */
  shown() {
    if (this.state.reading) this.keepAwake(true)
  }

  // ---- Library ----

  /** Puts back what was imported on earlier visits. */
  async restore() {
    let files: [string, Uint8Array][] = []
    try {
      files = await loadScores()
    } catch {
      this.say(tr('This browser does not keep imported scores (private window?)',
        '浏览器不允许保存导入的乐谱（是否为无痕窗口？）'), true)
    }
    const broken = files.filter(([name, data]) => {
      try { return !this.core.restore(name, data) } catch { return true }
    })
    if (files.length) this.listPieces()
    if (broken.length) {
      this.say(tr('Could not read: ', '以下乐谱读取失败：') + broken.map((b) => b[0]).join(tr(', ', '、')), true)
    }
  }

  /** Returns the index in the library, or null after telling the user what went wrong. */
  async importFile(file: File): Promise<number | null> {
    try {
      const data = new Uint8Array(await file.arrayBuffer())
      let r
      try {
        r = this.core.import(file.name, data)
      } catch (e) {
        throw e instanceof WebAssembly.RuntimeError ? new Error(tr('Internal error', '内部错误')) : e
      }
      this.listPieces()
      const p = this.state.pieces[r.index], folder = this.state.folder
      // Imported while a folder is open: it goes there
      if (r.isNew && folder !== null) this.arrange(() => this.core.edit(r.index, { ...p, folder }))
      this.reveal(r.index)
      const t = this.state.pieces[r.index].title
      this.say(r.isNew ? tr(`Imported “${t}”`, `已导入《${t}》`) : tr(`“${t}” is already in the library`, `《${t}》已在曲库中`))
      if (r.isNew) {
        await saveScore(r.name, data).catch(() =>
          this.say(tr('Imported, but this browser could not save it for the next visit',
            '已导入，但浏览器没能保存，关闭页面后会丢失'), true))
      }
      return r.index
    } catch (e) {
      this.say(tr('Import failed: ', '导入失败：') + (e as Error).message, true)
      return null
    }
  }

  async importFiles(files: File[]) {
    const sounds = files.filter((f) => /\.sf[23]$/i.test(f.name))
    if (sounds.length) await this.importSound(sounds[sounds.length - 1])
    files = files.filter((f) => !sounds.includes(f))
    // A single file dropped on another screen starts right away, or nothing would be seen
    const away = this.state.screen !== 'library'
    for (const f of files) {
      const i = await this.importFile(f)
      if (i !== null && away && files.length === 1) this.open(i)
    }
  }

  /** While searching everything that fits; otherwise the folders, then the pieces in none of
   *  them, or those in the open folder. */
  rows(): Row[] {
    const { pieces, folders, folder, query } = this.state
    if (query.trim()) return this.core.find(query).flatMap((fits, piece) => (fits ? [{ piece }] : []))
    const here = pieces.flatMap((p, piece) => (p.folder === (folder ?? '') ? [{ piece }] : []))
    return folder === null ? [...folders.map((_, i) => ({ folder: i })), ...here] : here
  }

  /** After a change of the library. */
  private listPieces() {
    const folders = this.core.folders(), { folder } = this.state
    this.set({ pieces: this.core.items(), folders, folder: folder !== null && folders.includes(folder) ? folder : null })
    this.select(Math.max(Math.min(this.state.selected, this.rows().length - 1), 0))
  }

  private rowOf(piece: number) {
    return this.rows().findIndex((r) => 'piece' in r && r.piece === piece)
  }

  /** Goes to where the piece is listed and selects it. */
  private reveal(piece: number) {
    if (this.rowOf(piece) < 0) this.set({ query: '', folder: this.state.pieces[piece].folder || null })
    this.select(Math.max(this.rowOf(piece), 0))
  }

  select(selected: number) {
    if (selected !== this.state.selected) this.set({ selected })
  }

  search(query: string) {
    this.set({ query, selected: 0 })
  }

  openFolder(folder: string | null) {
    const old = this.state.folder
    this.set({ folder, query: '', selected: folder === null && old ? Math.max(this.state.folders.indexOf(old), 0) : 0 })
  }

  openRow(r: Row | undefined) {
    if (!r) return
    if ('piece' in r) this.open(r.piece)
    else this.openFolder(this.state.folders[r.folder])
  }

  /** Changes the library and keeps the result. Returns what went wrong, for the user. */
  private arrange(f: () => void): string | null {
    try {
      f()
    } catch (e) {
      return (e as Error).message
    }
    this.listPieces()
    if (!saveNotes(this.core.notes())) {
      this.say(tr('This browser could not save the change for the next visit', '浏览器没能保存这次改动，关闭页面后会丢失'), true)
    }
    return null
  }

  edit(editing: Row | null) {
    this.set({ editing })
  }

  savePiece(i: number, e: { title: string; composer: string; level: number; folder: string }): string | null {
    const why = this.arrange(() => this.core.edit(i, e))
    if (why) return why
    this.set({ editing: null })
    // Follows the piece only if it is still in sight
    if (this.rowOf(i) >= 0) this.reveal(i)
    this.say(tr('Saved', '已保存'))
    return null
  }

  /** -1 makes a new folder. */
  saveFolder(i: number, name: string): string | null {
    let at = 0
    const inside = this.state.folder !== null
    const why = this.arrange(() => { at = i < 0 ? this.core.addFolder(name) : this.core.renameFolder(i, name) })
    if (why) return why
    this.set({ editing: null, query: '', ...(inside ? { folder: this.state.folders[at] } : { selected: at }) })
    this.say(tr('Saved', '已保存'))
    return null
  }

  /** Folders are not nested: a new one belongs to the first page. */
  newFolder() {
    if (this.state.folder !== null) this.openFolder(null)
    this.edit({ folder: -1 })
  }

  restoreBuiltins() {
    const why = this.arrange(() => this.core.restoreBuiltins())
    this.say(why ?? tr('The built-in pieces are back', '已恢复内置乐曲'), !!why)
  }

  askDelete(r: Row | undefined) {
    if (r) this.set({ editing: null, confirmDelete: r })
  }

  async answerDelete(yes: boolean) {
    const r = this.state.confirmDelete
    this.set({ confirmDelete: null })
    if (!yes || !r) return
    let name = ''
    let why = this.arrange(() => {
      if ('folder' in r) this.core.removeFolder(r.folder)
      else name = this.core.remove(r.piece)
    })
    if (name) await deleteScore(name).catch((e) => { why = e instanceof Error ? e.message : String(e) })
    if (why) this.say(tr('Could not delete: ', '删除失败：') + why, true)
    else this.say('folder' in r ? tr('Folder deleted', '已删除文件夹') : tr('Removed from the library', '已从曲库删除'))
  }

  toggleLanguage() {
    const chinese = !this.state.chinese
    const saved = setLanguage(chinese)
    this.core.setLanguage(chinese)
    this.set({ chinese })
    this.listSounds()
    if (saved) this.say(tr('Language: English', '界面语言：中文'))
    else this.say(tr('Could not save the language setting', '语言设置保存失败'), true)
  }

  // ---- Official library ----

  private browse(change: Partial<Browse>) {
    this.set({ official: { ...this.state.official, ...change } })
  }

  /** Closing stops what is still on its way. */
  showOfficial(open: boolean) {
    if (open === this.state.official.open) return
    this.browse({ open })
    if (open) {
      this.listOfficial()
      this.loadOfficial()
    } else {
      this.officialList?.abort()
      this.officialPiece?.abort()
    }
  }

  /** Reads the list again; the same piece stays selected. */
  private listOfficial() {
    const path = this.foundOfficial()[this.state.official.selected]?.path
    this.browse({ list: this.core.official() })
    this.browse({ selected: Math.max(this.foundOfficial().findIndex((p) => p.path === path), 0) })
  }

  /** Shows the list of the last time until the new one is there. */
  async loadOfficial() {
    const stop = this.officialList = new AbortController()
    this.browse({ loading: true, problem: null })
    try {
      if (!this.state.official.list.length) {
        const old = await loadIndex()
        try {
          if (old) this.core.receiveOfficial(old)
          this.listOfficial()
        } catch { /* the new one will do */ }
      }
      const blob = await download(this.core.officialUrl(), stop.signal, { cache: 'no-cache' })
      const data = new Uint8Array(await blob.arrayBuffer())
      this.core.receiveOfficial(data)
      this.listOfficial()
      saveIndex(data)
    } catch (e) {
      if (!stop.signal.aborted) this.browse({ problem: (e as Error).message })
    }
    if (this.officialList === stop) this.browse({ loading: false })
  }

  foundOfficial(): OfficialPiece[] {
    const { list, query } = this.state.official
    if (!query.trim()) return list
    const fits = this.core.findOfficial(query, list.length)
    return list.filter((_, i) => fits[i])
  }

  searchOfficial(query: string) {
    this.browse({ query, selected: 0 })
  }

  selectOfficial(selected: number) {
    this.browse({ selected })
  }

  /** Opens it if it is in the library, otherwise downloads it, or stops doing so. */
  async takeOfficial(p: OfficialPiece) {
    if (p.piece >= 0) {
      this.showOfficial(false)
      this.reveal(p.piece)
      return this.open(p.piece)
    }
    const { path } = p, { job } = this.state.official
    if (job?.path === path) return this.officialPiece?.abort()
    if (job) return this.say(tr('Another piece is still downloading', '另一首还在下载，请稍候'), true)
    const stop = this.officialPiece = new AbortController()
    this.browse({ job: { path, done: 0 } })
    try {
      const blob = await download(p.url, stop.signal, {
        bytes: p.bytes, cache: 'no-cache', progress: (done) => this.browse({ job: { path, done } }),
      })
      const data = new Uint8Array(await blob.arrayBuffer())
      if (stop.signal.aborted) throw new Error()
      // The list may have changed meanwhile
      const i = this.state.official.list.findIndex((x) => x.path === path)
      let r = { index: 0, name: '' }
      const why = this.arrange(() => { r = this.core.addOfficial(i, data) })
      if (why) throw new Error(why)
      this.reveal(r.index)
      const t = this.state.pieces[r.index].title
      this.say(tr(`Downloaded “${t}”. Choose it again to play`, `已下载《${t}》，再选一次开始演奏`))
      await saveScore(r.name, data).catch(() => this.say(tr('Downloaded, but this browser could not save it for the next visit',
        '已下载，但浏览器没能保存，关闭页面后会丢失'), true))
    } catch (e) {
      if (stop.signal.aborted) this.say(tr('Download stopped', '已停止下载'))
      else this.say(tr('Download failed: ', '下载失败：') + (e as Error).message, true)
    }
    this.browse({ job: null })
    this.listOfficial()
  }

  // ---- Piano sound ----

  private async listSounds() {
    this.set({ sounds: await listSounds() })
  }

  /** The sound of the last visit, or the built-in one. */
  private async startSound() {
    const file = this.state.soundInUse
    if (!file) this.audio.load()
    await this.listSounds()
    if (!file) return
    const s = this.state.sounds.find((x) => x.file === file)
    try {
      const data = s?.ready ? await readSound(file) : undefined
      if (!data) throw new Error(tr('it is no longer stored in this browser', '浏览器里已经没有这个文件'))
      await this.audio.use(data)
    } catch (e) {
      this.audio.load()
      this.used('')
      this.say(tr(`Using the built-in sound instead of ${s?.name ?? file}: `, `已改用内置音色，“${s?.name ?? file}”用不了：`)
        + (e as Error).message, true)
    }
  }

  private used(file: string) {
    rememberSound(file)
    this.set({ soundInUse: file })
  }

  showSounds(choosingSound: boolean) {
    this.set({ choosingSound })
  }

  /** Downloads the sound if necessary, changes to it and plays a few notes. */
  async useSound(file: string) {
    const s = this.state.sounds.find((x) => x.file === file)
    if (!s || this.state.soundJob) return
    this.set({ soundJob: { file, done: s.ready ? null : 0 } })
    try {
      let data: ArrayBuffer | undefined
      if (!s.ready) {
        this.download = new AbortController()
        const blob = await downloadSound(s, this.download.signal, (done) => {
          // Whole percents are enough
          if (Math.floor(done * 100) !== Math.floor((this.state.soundJob?.done ?? 0) * 100)) {
            this.set({ soundJob: { file, done } })
          }
        })
        this.set({ soundJob: { file, done: null } })
        await storeSound(file, blob).catch(() => this.notStored())
        data = await blob.arrayBuffer()
      } else if (s.kind !== 'builtin') {
        data = await readSound(file)
        if (!data) throw new Error(tr('it is no longer stored in this browser', '浏览器里已经没有这个文件'))
      }
      if (data) await this.audio.use(data)
      else await this.audio.load()
      this.changedSound(file, s.name)
    } catch (e) {
      if ((e as Error).name === 'AbortError') this.say(tr('Download stopped', '已停止下载'))
      else this.failedSound(e)
    } finally {
      this.download = undefined
      this.set({ soundJob: null })
      await this.listSounds()
    }
  }

  stopDownload() {
    this.download?.abort()
  }

  async importSound(file: File) {
    if (this.state.soundJob) return
    this.set({ soundJob: { file: file.name, done: null } })
    try {
      if (file.size > 512 << 20) throw new Error(tr('The file is larger than 512 MB', '文件超过 512MB'))
      await this.audio.use(await file.arrayBuffer())
      const name = await storeSound(file.name, file).catch(() => (this.notStored(), file.name))
      this.changedSound(name, name.replace(/\.sf2$/i, ''))
    } catch (e) {
      this.failedSound(e)
    } finally {
      this.set({ soundJob: null })
      await this.listSounds()
    }
  }

  private changedSound(file: string, name: string) {
    this.used(file)
    this.core.preview()
    this.flush()
    this.say(tr('Sound: ', '音色：') + name)
  }

  private failedSound(e: unknown) {
    this.say(tr('Cannot use this sound: ', '这套音色用不了：') + (e instanceof Error ? e.message : e), true)
    // Nothing to play with yet: the first sound was interrupted by this one
    if (this.audio.sound.state !== 'ready') this.audio.load()
  }

  private notStored() {
    this.say(tr('This browser could not save the sound for the next visit', '浏览器没能保存这个音色，下次需要重新获取'), true)
  }

  askDeleteSound(file: string) {
    this.set({ confirmDeleteSound: file })
  }

  async answerDeleteSound(yes: boolean) {
    const file = this.state.confirmDeleteSound
    this.set({ confirmDeleteSound: null })
    if (!yes || !file) return
    try {
      await deleteSound(file)
      if (file === this.state.soundInUse) {
        this.used('')
        this.audio.load()
      }
      this.say(tr('Sound deleted', '已删除音色'))
    } catch (e) {
      this.say(tr('Could not delete: ', '删除失败：') + (e instanceof Error ? e.message : e), true)
    }
    await this.listSounds()
  }

  // ---- Screens ----

  open(i: number) {
    if (!this.core.open(i)) return
    this.typing.clear()
    this.shownPos = -1
    const selected = Math.max(this.rowOf(i), 0)
    if (this.state.reading) this.closeReader()
    this.set({ selected, screen: 'play', play: { ...this.state.play, title: this.state.pieces[i].title } })
    this.changed()
  }

  openFree() {
    if (this.state.reading) this.closeReader()
    this.core.openFree()
    this.typing.clear()
    this.set({ screen: 'free' })
    this.midi.resume()
    this.changed()
  }

  close() {
    this.core.close()
    this.typing.clear()
    this.set({ screen: 'library', play: { ...this.state.play, playing: false } })
    this.flush()
    this.keepAwake(false)
  }

  // ---- Time ----

  /** Something happened outside the frame loop. */
  changed() {
    if (this.wakeStage) this.wakeStage()
    else this.core.update(now(), 0)
    // Right away, not with the next frame: two quick taps must both count
    this.publish()
  }

  /** Advances to the moment the next frame is seen. Returns whether more frames are needed. */
  advance(host: number): boolean {
    this.audio.track()
    this.core.update(host, this.audio.latency)
    this.publish()
    return this.core.busy()
  }

  private flush() {
    const c = this.core.commands()
    if (c) this.audio.send(c)
  }

  private publish() {
    this.flush()
    const s = this.core.playState()
    if (s) {
      const p: PlayInfo = {
        title: this.state.play.title, playing: s.playing, measure: s.measure, measures: s.measures,
        bpm: Math.round(s.bpm), speed: Math.round(s.speed * 100), window: s.window, muteRight: s.muteRight,
        muteLeft: s.muteLeft, metronome: s.metronome, loop: s.loop, loopStart: s.loopStart, loopEnd: s.loopEnd,
        end: s.end,
      }
      if (p.playing !== this.state.play.playing) this.keepAwake(p.playing || this.state.reading)
      if (!same(this.state.play, p)) this.set({ play: p })
      const r = this.state.reading && this.core.reading()
      if (r) {
        const read: ReadInfo = { following: r.following, page: r.page, pages: r.pages }
        if (!same(this.state.read, read)) this.set({ read })
      }
      this.publishPosition(s)
    }
    const f = this.core.freeState()
    if (f) this.publishFree(f)
  }

  private publishPosition(s: PlayState) {
    // The bar moves a few points per second at most; ten updates are plenty
    if (Math.abs(s.pos - this.shownPos) < 0.1 && (s.playing || s.pos === this.shownPos)) return
    this.shownPos = s.pos
    this.posListeners.forEach((l) => l(s.pos))
  }

  private publishFree(s: FreeState) {
    const f: FreeInfo = {
      base: s.base, bpm: Math.round(s.bpm), metronome: s.metronome, sustain: s.sustain, hasNotes: s.notes > 0,
    }
    if (!same(this.state.free, f)) this.set({ free: f })
  }

  /** Keeps the screen on while a piece plays or a score is on the music stand. */
  private keepAwake(on: boolean) {
    this.wakeLock?.then((l) => l?.release()).catch(() => {})
    this.wakeLock = on ? navigator.wakeLock?.request('screen').catch(() => undefined) : undefined
  }

  // ---- Reading ----

  openReader() {
    if (this.state.screen !== 'play' || this.state.reading) return
    this.set({ reading: true, read: { following: true, page: 0, pages: 0 } })
    this.keepAwake(true)
    // Not on tablets: there a finger that scrolls down would end it
    if (matchMedia('(pointer: fine)').matches) document.documentElement.requestFullscreen?.().catch(() => {})
  }

  closeReader() {
    if (!this.state.reading) return
    this.core.readClose()
    this.set({ reading: false })
    this.keepAwake(this.state.play.playing)
    if (document.fullscreenElement) this.leaveFullscreen()
    this.changed()
  }

  private leaveFullscreen() {
    this.leaving = true
    // Not when it is done: that can be before the event
    document.exitFullscreen().catch(() => { this.leaving = false })
  }

  /** Breaks the piece into lines for a view of this size in pixels. Returns the pixels per staff space. */
  layoutReading(width: number, height: number, scale: number): number {
    const usual = Math.round(this.core.readSpace(width / scale) * scale)
    const space = this.core.readLayout(width, height, usual * this.state.readZoom, this.state.readPaged)
    if (space / usual !== this.state.readSize) this.set({ readSize: space / usual })
    return space
  }

  setZoom(z: number) {
    const readZoom = clamp(z, 0.5, 3)
    remember('readZoom', readZoom)
    this.set({ readZoom })
    this.changed()
  }
  /** One step larger or smaller than it is now. */
  zoom(d: number) { this.setZoom(this.state.readSize * 1.12 ** d) }
  setPaged(readPaged: boolean) {
    remember('readPaged', readPaged)
    this.set({ readPaged })
    this.core.readPaged(readPaged)
    this.changed()
  }
  /** A page or a screenful; `line` only moves the strip by one line. */
  turn(d: number, line = false) { this.core.readTurn(d, line); this.changed() }
  async toggleListening() {
    const listening = !this.state.listening
    remember('listening', listening)
    this.set({ listening })
    this.core.readListen(listening)
    this.changed()
    if (listening) await this.connectMidi()
    if (this.state.midi === 'refused') return
    this.say(!listening ? tr('No longer following your playing', '已关闭跟谱')
      : this.state.devices.length ? tr('Following your playing: start at the cursor, or click where you start', '已打开跟谱：从游标处弹起，或点一下要弹的地方')
      : tr('Will follow your playing once a MIDI keyboard is connected', '已打开跟谱，接上 MIDI 键盘就能用'))
  }
  followCursor() { this.core.readFollow(); this.changed() }
  /** In staff spaces, down is positive. */
  dragSheet(dy: number) { this.core.readDrag(dy); this.changed() }
  releaseSheet(speed: number) { this.core.readRelease(speed); this.changed() }
  /** In staff spaces from the top left. */
  tapSheet(x: number, y: number) { if (this.core.readTap(x, y)) this.changed() }

  // ---- Playback ----

  setPlaying(on: boolean) {
    if (on) this.activate()
    this.core.play(on)
    this.changed()
  }
  togglePlay() { this.setPlaying(!this.state.play.playing) }
  step(measures: number) { this.core.stepMeasure(measures); this.changed() }
  toStart() { this.core.seek(0); this.changed() }
  jump(measure: number) { this.core.seekMeasure(measure); this.changed() }
  setSpeed(percent: number) { this.core.setSpeed(percent / 100); this.changed() }
  toggleMute(left: boolean) {
    const p = this.state.play
    this.core.setMute(left, !(left ? p.muteLeft : p.muteRight))
    this.changed()
  }
  toggleLoop() { this.core.toggleLoop(); this.changed() }
  toggleMetronome() { this.core.setMetronome(!this.state.play.metronome); this.changed() }
  setWindow(s: number) { this.core.setWindow(s); this.changed() }
  setVolume(v: number) {
    this.core.setVolume(Math.round(v))
    this.flush()
    this.set({ volume: this.core.volume() })
  }
  beginScrub() { this.core.scrubBegin(); this.changed() }
  scrub(seconds: number) { this.core.scrubTo(seconds); this.changed() }
  scrubToX(x: number) { this.core.scrubToX(x); this.changed() }
  endScrub() { this.core.scrubEnd(); this.changed() }

  // ---- Playing by hand ----

  press(midi: number, velocity: number) { this.core.press(midi, Math.round(velocity), now()); this.changed() }
  release(midi: number) { this.core.release(midi, now()); this.changed() }
  releaseAll() {
    this.typing.clear()
    this.core.releaseAll(now())
    this.changed()
  }
  octave(d: number) { this.core.octave(d); this.changed() }
  toggleSustain() { this.core.setSustain(!this.state.free.sustain); this.changed() }
  toggleFreeMetronome() { this.setFreeMetronome(!this.state.free.metronome, this.state.free.bpm) }
  setTempo(bpm: number) { this.setFreeMetronome(this.state.free.metronome, bpm) }
  private setFreeMetronome(on: boolean, bpm: number) { this.core.setFreeMetronome(on, bpm); this.changed() }
  clearNotes() { this.core.clearNotes(); this.changed() }

  async connectMidi() {
    await this.midi.connect()
    if (this.midi.state === 'refused') {
      this.say(tr('MIDI was not allowed. You can change this in the site settings of the browser.',
        '未获得 MIDI 权限，可以在浏览器的网站设置里更改。'), true)
    }
  }

  // ---- Computer keyboard ----

  /** The same keys as in the terminal version. `code` identifies the physical key. Returns
   *  false for keys that mean nothing here. */
  keyDown(k: Key, code: string, repeat: boolean): boolean {
    if (!this.hasKeyboard) {
      this.hasKeyboard = true
      this.changed()
    }
    const ch = typeof k === 'object' ? k.char : null
    if (this.state.screen === 'free' && ch) {
      const off = this.core.typingOffset(ch)
      if (off < 0) return false
      if (repeat || this.typing.has(code)) return true
      const m = Math.min(this.state.free.base + off, 108)
      this.typing.set(code, m)
      this.press(m, 88)
      return true
    }
    // Keys that move or adjust something repeat while held, the others do not
    if (repeat && (ch || k === 'space' || k === 'enter' || k === 'tab' || k === 'escape' || k === 'backspace')) {
      return true
    }
    switch (this.state.screen) {
      case 'library': return this.libraryKey(ch ?? k)
      case 'play': return (this.state.reading && this.readKey(ch ?? k)) || this.playKey(ch ?? k)
      case 'free': return this.freeKey(k)
    }
  }

  keyUp(code: string) {
    const m = this.typing.get(code)
    if (m === undefined) return
    this.typing.delete(code)
    this.release(m)
  }

  private libraryKey(k: unknown): boolean {
    const rows = this.rows(), n = rows.length, { selected: i, query, folder } = this.state
    switch (k) {
      case 'up': case 'k': if (n) this.select((i + n - 1) % n); break
      case 'down': case 'j': if (n) this.select((i + 1) % n); break
      case 'pageUp': this.select(Math.max(i - 10, 0)); break
      case 'pageDown': this.select(Math.max(Math.min(i + 10, n - 1), 0)); break
      case 'home': this.select(0); break
      case 'end': this.select(Math.max(n - 1, 0)); break
      case 'enter': this.openRow(rows[i]); break
      case 'escape': case 'left':
        if (query) this.search('')
        else if (folder !== null) this.openFolder(null)
        else return false
        break
      case '/': this.focusSearch(); break
      case 'e': if (rows[i]) this.edit(rows[i]); break
      case 'n': this.newFolder(); break
      case 'f': this.openFree(); break
      case 'o': this.showOfficial(true); break
      case 'i': this.pickFiles(); break
      case 'd': case 'backspace': this.askDelete(rows[i]); break
      case 's': this.showSounds(true); break
      case 'l': this.toggleLanguage(); break
      default: return false
    }
    return true
  }

  private playKey(k: unknown): boolean {
    const p = this.state.play
    switch (k) {
      case 'escape': case 'q': this.close(); break
      case 'space': this.togglePlay(); break
      case 'left': this.step(-1); break
      case 'right': this.step(1); break
      case 'pageUp': this.step(-8); break
      case 'pageDown': this.step(8); break
      case 'home': this.toStart(); break
      case 'up': this.setSpeed(p.speed + 5); break
      case 'down': this.setSpeed(p.speed - 5); break
      case '1': this.toggleMute(false); break
      case '2': this.toggleMute(true); break
      case 'l': this.toggleLoop(); break
      case 'm': this.toggleMetronome(); break
      case '[': this.setWindow(p.window * 1.25); break
      case ']': this.setWindow(p.window / 1.25); break
      case 'f': this.openReader(); break
      case '-': this.setVolume(this.state.volume - 10); break
      case '=': this.setVolume(this.state.volume + 10); break
      default: return false
    }
    return true
  }

  /** What differs while reading: pedals that turn pages send arrows or page keys. */
  private readKey(k: unknown): boolean {
    const { speed } = this.state.play
    switch (k) {
      case 'escape': case 'q': case 'f': this.closeReader(); break
      case 'left': case 'pageUp': this.turn(-1); break
      case 'right': case 'pageDown': this.turn(1); break
      case 'up': this.turn(-1, true); break
      case 'down': this.turn(1, true); break
      case 'enter': this.followCursor(); break
      case 'v': this.setPaged(!this.state.readPaged); break
      case 'k': this.toggleListening(); break
      case '[': this.zoom(-1); break
      case ']': this.zoom(1); break
      case ',': this.step(-1); break
      case '.': this.step(1); break
      case '<': this.setSpeed(speed - 5); break
      case '>': this.setSpeed(speed + 5); break
      default: return false
    }
    return true
  }

  private freeKey(k: Key): boolean {
    const f = this.state.free
    switch (k) {
      case 'escape': this.close(); break
      case 'left': this.octave(-1); break
      case 'right': this.octave(1); break
      case 'space': this.toggleSustain(); break
      case 'tab': this.toggleFreeMetronome(); break
      case 'pageUp': this.setTempo(f.bpm + 5); break
      case 'pageDown': this.setTempo(f.bpm - 5); break
      case 'backspace': this.clearNotes(); break
      case 'up': this.setVolume(clamp(this.state.volume + 10, 0, 150)); break
      case 'down': this.setVolume(clamp(this.state.volume - 10, 0, 150)); break
      default: return false
    }
    return true
  }
}
