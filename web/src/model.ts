import { AudioOutput, now, type Sound } from './engine/audio'
import { Core, type FreeState, type Item, type PlayState } from './engine/core'
import { setLanguage, startLanguage, tr } from './lang'
import { MidiInput, type MidiState } from './midi'
import { deleteScore, loadScores, saveScore } from './storage'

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

export interface State {
  screen: 'library' | 'play' | 'free'
  pieces: Item[]
  selected: number
  play: PlayInfo
  free: FreeInfo
  volume: number
  devices: string[]
  midi: MidiState
  sound: Sound
  toast: { text: string; bad: boolean } | null
  chinese: boolean
  /** The piece about to be deleted, waiting for an answer. */
  confirmDelete: number | null
}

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
  private wakeLock?: Promise<WakeLockSentinel | undefined>

  constructor(readonly core: Core, wasm: ArrayBuffer) {
    const chinese = startLanguage()
    core.setLanguage(chinese)
    this.audio = new AudioOutput(wasm)
    this.state = {
      screen: 'library',
      pieces: core.items(),
      selected: 0,
      play: {
        title: '', playing: false, measure: 0, measures: 0, bpm: 0, speed: 100, window: 3, muteRight: false,
        muteLeft: false, metronome: false, loop: 0, loopStart: 0, loopEnd: 0, end: 0,
      },
      free: { base: 48, bpm: 90, metronome: false, sustain: false, hasNotes: false },
      volume: core.volume(),
      devices: [],
      midi: this.midi.state,
      sound: this.audio.sound,
      toast: null,
      chinese,
      confirmDelete: null,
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
    if (files.length) this.set({ pieces: this.core.items() })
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
      this.set({ pieces: this.core.items(), selected: r.index })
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
    // A single file dropped on another screen starts right away, or nothing would be seen
    const away = this.state.screen !== 'library'
    for (const f of files) {
      const i = await this.importFile(f)
      if (i !== null && away && files.length === 1) this.open(i)
    }
  }

  select(selected: number) {
    if (selected !== this.state.selected) this.set({ selected })
  }

  askDelete(i: number) {
    if (this.state.pieces[i]?.imported) this.set({ confirmDelete: i })
    else this.say(tr('Built-in pieces cannot be deleted', '内置乐曲不能删除'), true)
  }

  async answerDelete(yes: boolean) {
    const i = this.state.confirmDelete
    this.set({ confirmDelete: null })
    if (!yes || i === null) return
    try {
      const name = this.core.remove(i)
      const pieces = this.core.items()
      this.set({ pieces, selected: Math.min(this.state.selected, pieces.length - 1) })
      await deleteScore(name)
      this.say(tr('Removed from the library', '已从曲库删除'))
    } catch (e) {
      this.say(tr('Could not delete: ', '删除失败：') + (e instanceof Error ? e.message : e), true)
    }
  }

  toggleLanguage() {
    const chinese = !this.state.chinese
    const saved = setLanguage(chinese)
    this.core.setLanguage(chinese)
    this.set({ chinese })
    if (saved) this.say(tr('Language: English', '界面语言：中文'))
    else this.say(tr('Could not save the language setting', '语言设置保存失败'), true)
  }

  // ---- Screens ----

  open(i: number) {
    if (!this.core.open(i)) return
    this.typing.clear()
    this.shownPos = -1
    this.set({ selected: i, screen: 'play', play: { ...this.state.play, title: this.state.pieces[i].title } })
    this.changed()
  }

  openFree() {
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
      if (p.playing !== this.state.play.playing) this.keepAwake(p.playing)
      if (!same(this.state.play, p)) this.set({ play: p })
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

  /** Keeps the screen on while a piece plays. */
  private keepAwake(on: boolean) {
    this.wakeLock?.then((l) => l?.release()).catch(() => {})
    this.wakeLock = on ? navigator.wakeLock?.request('screen').catch(() => undefined) : undefined
  }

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
      case 'play': return this.playKey(ch ?? k)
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
    const { selected: i, pieces: { length: n } } = this.state
    switch (k) {
      case 'up': case 'k': this.select((i + n - 1) % n); break
      case 'down': case 'j': this.select((i + 1) % n); break
      case 'pageUp': this.select(Math.max(i - 10, 0)); break
      case 'pageDown': this.select(Math.min(i + 10, n - 1)); break
      case 'home': this.select(0); break
      case 'end': this.select(n - 1); break
      case 'enter': this.open(i); break
      case 'f': this.openFree(); break
      case 'i': this.pickFiles(); break
      case 'd': case 'backspace': this.askDelete(i); break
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
      case '-': this.setVolume(this.state.volume - 10); break
      case '=': this.setVolume(this.state.volume + 10); break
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
