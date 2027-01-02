// The Rust engine of the main thread: library, score, playback state and geometry. Thin
// wrappers around the C interface in web/core/src/lib.rs and ios/core.

type Fn = (...args: number[]) => number

/** Everything `web_play_state` returns, in its order. */
export interface PlayState {
  pos: number
  end: number
  tick: number
  scrollX: number
  measure: number
  measures: number
  bpm: number
  speed: number
  window: number
  loopStart: number
  loopEnd: number
  loop: number
  playing: boolean
  metronome: boolean
  muteRight: boolean
  muteLeft: boolean
}

export interface FreeState {
  base: number
  bpm: number
  metronome: boolean
  sustain: boolean
  notes: number
}

/** SFPrim: 48 bytes, SFBlock: 32 bytes; see ios/core/include/staveflow_core.h. */
export const PRIM = 48
export const BLOCK = 32

export interface Geometry {
  /** Copies, valid for good. */
  prims: Uint8Array<ArrayBuffer>
  blocks: Uint8Array<ArrayBuffer>
  bars: Float64Array
  maxWidth: number
  bassY: number
  top: number
  bottom: number
  whites: number
  maxSeconds: number
  lowKey: number
  highKey: number
}

export interface LiveGeometry {
  prims: Uint8Array<ArrayBuffer>
  blocks: Uint8Array<ArrayBuffer>
  bassY: number
  top: number
  bottom: number
}

/** The lines of the full screen score. */
export interface Sheet {
  prims: Uint8Array<ArrayBuffer>
  /** For every line its first primitive and their number. */
  systems: Uint32Array<ArrayBuffer>
}

/** What of it is in sight, in staff spaces from the top left. */
export interface Reading {
  /** The lines, and where their origins are. */
  places: { system: number; x: number; y: number }[]
  cursor: { x: number; top: number; bottom: number } | null
  page: number
  pages: number
  /** It keeps to the playing position. */
  following: boolean
  /** Where the next note to play is, while it follows the player. */
  ahead: { left: number; top: number; right: number; bottom: number } | null
  /** Wrong notes, from the top left. */
  slips: Uint8Array<ArrayBuffer>
}

export interface Item {
  title: string
  composer: string
  level: number
  imported: boolean
  seconds: number
  /** Name of its folder, empty if it is in none. */
  folder: string
}

/** A piece of the official library. */
export interface OfficialPiece {
  /** Identifies it, also in a newer list. */
  path: string
  url: string
  title: string
  composer: string
  collection: string
  license: string
  credit: string
  level: number
  bytes: number
  /** Index in the library of the user, or -1. */
  piece: number
}

const text = new TextDecoder()
const utf8 = new TextEncoder()

export class Core {
  private memory: WebAssembly.Memory
  private f: Record<string, Fn>
  private web: number
  private app: number

  private constructor(instance: WebAssembly.Instance) {
    this.memory = instance.exports.memory as WebAssembly.Memory
    this.f = instance.exports as unknown as Record<string, Fn>
    this.web = this.f.web_new()
    if (!this.web) throw new Error('The built-in pieces are damaged')
    this.app = this.f.web_app(this.web)
  }

  static async load(bytes: BufferSource): Promise<Core> {
    return new Core((await WebAssembly.instantiate(bytes, {})).instance)
  }

  // ---- Memory ----

  private give(b: Uint8Array): [number, number] {
    const p = this.f.web_alloc(b.length)
    new Uint8Array(this.memory.buffer, p, b.length).set(b)
    return [p, b.length]
  }

  private nums(p: number, n: number): Float64Array | null {
    return p ? new Float64Array(this.memory.buffer, p, n) : null
  }

  private copy(p: number, n: number): Uint8Array<ArrayBuffer> {
    return new Uint8Array(this.memory.buffer as ArrayBuffer, p, n).slice()
  }

  private text(): string {
    return text.decode(this.copy(this.f.web_text(this.web), this.f.web_text_len(this.web)))
  }

  // ---- Library ----

  /** A few notes to hear the new sound; only while the library is open. */
  preview() {
    this.f.web_preview(this.web)
  }

  setLanguage(chinese: boolean) {
    this.f.sf_language_set(+chinese)
  }

  items(): Item[] {
    return Array.from({ length: this.f.sf_library_count(this.app) }, (_, i) => {
      const [level, imported, seconds] = this.nums(this.f.web_item(this.web, i), 3)!
      const [title, composer, folder] = this.text().split('\0')
      return { title, composer, level, imported: !!imported, seconds, folder }
    })
  }

  /** Puts back a file that was imported earlier; false if it cannot be read any more. */
  restore(name: string, data: Uint8Array): boolean {
    return !!this.f.web_restore(this.web, ...this.give(utf8.encode(name)), ...this.give(data))
  }

  /** `name` is the one to store the file under. Throws a message for the user. */
  import(name: string, data: Uint8Array): { index: number; isNew: boolean; name: string } {
    const r = this.f.web_import(this.web, ...this.give(utf8.encode(name)), ...this.give(data))
    if (r < 0) throw new Error(this.text())
    return { index: r & ~(1 << 30), isNew: !!(r & (1 << 30)), name: this.text() }
  }

  /** Returns the name the file was stored under, empty for a built-in piece. Throws a message for the user. */
  remove(index: number): string {
    if (!this.f.web_remove(this.web, index)) throw new Error(this.text())
    return this.text()
  }

  folders(): string[] {
    this.f.web_folders(this.web)
    const s = this.text()
    return s ? s.split('\0') : []
  }

  /** Number of built-in pieces that were removed. */
  hidden() { return this.f.sf_library_hidden(this.app) }

  /** For every piece whether it fits the words. */
  find(query: string): boolean[] {
    const p = this.f.web_find(this.web, ...this.give(utf8.encode(query)))
    return Array.from(new Uint8Array(this.memory.buffer, p, this.f.sf_library_count(this.app)), Boolean)
  }

  /** See web_arrange. Throws a message for the user. */
  private arrange(what: number, i: number, level: number, text: string): number {
    const r = this.f.web_arrange(this.web, what, i, level, ...this.give(utf8.encode(text)))
    if (r < 0) throw new Error(this.text())
    return r
  }

  /** An empty title brings back the one in the file; a folder that does not exist is made. */
  edit(i: number, e: { title: string; composer: string; level: number; folder: string }) {
    this.arrange(0, i, e.level, [e.title, e.composer, e.folder].map((s) => s.replaceAll('\0', '')).join('\0'))
  }
  addFolder(name: string) { return this.arrange(1, 0, 0, name) }
  renameFolder(i: number, name: string) { return this.arrange(2, i, 0, name) }
  removeFolder(i: number) { this.arrange(3, i, 0, '') }
  restoreBuiltins() { this.arrange(4, 0, 0, '') }

  /** Everything the user arranged, as text to keep and to put back. */
  notes(): string {
    this.f.web_notes(this.web)
    return this.text()
  }
  setNotes(notes: string) { this.arrange(5, 0, 0, notes) }

  // ---- Official library ----

  /** Address of the list. */
  officialUrl(): string {
    this.f.web_official_url(this.web)
    return this.text()
  }

  /** Takes a downloaded list. Throws a message for the user; then the old one stays. */
  receiveOfficial(data: Uint8Array) {
    if (this.f.web_official_receive(this.web, ...this.give(data)) < 0) throw new Error(this.text())
  }

  /** Sorted by composer, in the current language. */
  official(): OfficialPiece[] {
    const all: OfficialPiece[] = []
    for (let v; (v = this.nums(this.f.web_official_item(this.web, all.length), 3));) {
      const [level, bytes, piece] = v
      const [path, url, title, composer, collection, license, credit] = this.text().split('\0')
      all.push({ path, url, title, composer, collection, license, credit, level, bytes, piece })
    }
    return all
  }

  /** For each of the `n` official pieces whether it fits the words. */
  findOfficial(query: string, n: number): boolean[] {
    const p = this.f.web_official_find(this.web, ...this.give(utf8.encode(query)))
    return Array.from(new Uint8Array(this.memory.buffer, p, n), Boolean)
  }

  /** Puts a downloaded piece into the library. `name` is the one to store it under. Throws a message for the user. */
  addOfficial(i: number, data: Uint8Array): { index: number; name: string } {
    const index = this.f.web_official_add(this.web, i, ...this.give(data))
    if (index < 0) throw new Error(this.text())
    return { index, name: this.text() }
  }

  // ---- Screens ----

  open(i: number) { return !!this.f.sf_open(this.app, i) }
  openFree() { this.f.sf_open_free_play(this.app) }
  close() { this.f.sf_close(this.app) }
  update(host: number, latency: number) { this.f.sf_update(this.app, host, latency) }
  busy() { return !!this.f.sf_busy(this.app) }

  /** Colours of the 128 keys; valid until the next call. */
  keys(): Uint8Array {
    return new Uint8Array(this.memory.buffer, this.f.web_keys(this.web), 128)
  }

  playState(): PlayState | null {
    const v = this.nums(this.f.web_play_state(this.web), 16)
    return v && {
      pos: v[0], end: v[1], tick: v[2], scrollX: v[3], measure: v[4], measures: v[5], bpm: v[6], speed: v[7],
      window: v[8], loopStart: v[9], loopEnd: v[10], loop: v[11],
      playing: !!v[12], metronome: !!v[13], muteRight: !!v[14], muteLeft: !!v[15],
    }
  }

  freeState(): FreeState | null {
    const v = this.nums(this.f.web_free_state(this.web), 5)
    return v && { base: v[0], bpm: v[1], metronome: !!v[2], sustain: !!v[3], notes: v[4] }
  }

  geometry(): Geometry | null {
    const v = this.nums(this.f.web_geometry(this.web), 14)
    return v && {
      prims: this.copy(v[0], v[1] * PRIM), maxWidth: v[2], bassY: v[3], top: v[4], bottom: v[5],
      blocks: this.copy(v[6], v[7] * BLOCK), whites: v[8], maxSeconds: v[9],
      bars: new Float64Array(this.memory.buffer, v[10], v[11]).slice(), lowKey: v[12], highKey: v[13],
    }
  }

  liveGeometry(host: number, staffSeconds: number, fallSeconds: number): LiveGeometry | null {
    const v = this.nums(this.f.web_live_geometry(this.web, host, staffSeconds, fallSeconds), 7)
    return v && {
      prims: this.copy(v[0], v[1] * PRIM), blocks: this.copy(v[2], v[3] * BLOCK),
      bassY: v[4], top: v[5], bottom: v[6],
    }
  }

  /** Clefs, key and time signature that stay at the left. */
  header(measure: number): { prims: Uint8Array<ArrayBuffer>; width: number } {
    const [p, n, width] = this.nums(this.f.web_header(this.web, measure), 3)!
    return { prims: this.copy(p, n * PRIM), width }
  }

  // ---- Reading the score full screen; see ios/core/include/staveflow_core.h ----

  /** A comfortable staff space for this width. */
  readSpace(width: number) { return this.f.sf_read_space(width) }
  /** Starts reading, or lays out again. Returns the staff space used. */
  readLayout(width: number, height: number, space: number, paged: boolean) {
    return this.f.sf_read_layout(this.app, width, height, space, +paged)
  }
  readClose() { this.f.sf_read_close(this.app) }
  readPaged(on: boolean) { this.f.sf_read_paged(this.app, +on) }
  readTurn(d: number, line: boolean) { this.f.sf_read_turn(this.app, d, +line) }
  readDrag(dy: number) { this.f.sf_read_drag(this.app, dy) }
  readRelease(speed: number) { this.f.sf_read_release(this.app, speed) }
  /** Whether the cursor goes where the user plays. */
  readListen(on: boolean) { this.f.sf_read_listen(this.app, +on) }
  readFollow() { this.f.sf_read_follow(this.app) }
  readTap(x: number, y: number) { return !!this.f.sf_read_tap(this.app, x, y) }

  sheet(): Sheet | null {
    const v = this.nums(this.f.web_sheet(this.web), 4)
    return v && { prims: this.copy(v[0], v[1] * PRIM), systems: new Uint32Array(this.copy(v[2], v[3] * 8).buffer) }
  }

  reading(): Reading | null {
    const v = this.nums(this.f.web_reading(this.web), 16)
    if (!v) return null
    const b = this.copy(v[0], v[1] * 12).buffer, system = new Uint32Array(b), at = new Float32Array(b)
    return {
      places: Array.from({ length: v[1] }, (_, i) => ({ system: system[i * 3], x: at[i * 3 + 1], y: at[i * 3 + 2] })),
      cursor: v[7] ? { x: v[2], top: v[3], bottom: v[4] } : null, page: v[5], pages: v[6], following: !!v[8],
      ahead: v[9] ? { left: v[10], top: v[11], right: v[12], bottom: v[13] } : null, slips: this.copy(v[14], v[15] * PRIM),
    }
  }

  // ---- Playback ----

  play(on: boolean) { this.f.sf_play(this.app, +on) }
  seek(s: number) { this.f.sf_seek(this.app, s) }
  seekMeasure(m: number) {
    (this.f.sf_seek_measure as unknown as (a: number, m: bigint) => void)(this.app, BigInt(m))
  }
  stepMeasure(d: number) { this.f.sf_step_measure(this.app, d) }
  scrubBegin() { this.f.sf_scrub_begin(this.app) }
  scrubTo(s: number) { this.f.sf_scrub_to(this.app, s) }
  scrubToX(x: number) { this.f.sf_scrub_to_x(this.app, x) }
  scrubEnd() { this.f.sf_scrub_end(this.app) }
  setSpeed(s: number) { this.f.sf_set_speed(this.app, s) }
  setWindow(s: number) { this.f.sf_set_window(this.app, s) }
  setMute(left: boolean, mute: boolean) { this.f.sf_set_mute(this.app, +left, +mute) }
  toggleLoop() { this.f.sf_toggle_loop(this.app) }
  setMetronome(on: boolean) { this.f.sf_set_metronome(this.app, +on) }
  setVolume(percent: number) { this.f.sf_set_volume(this.app, percent) }
  volume() { return this.f.sf_volume(this.app) }

  // ---- Playing by hand ----

  press(midi: number, velocity: number, host: number) { this.f.sf_press(this.app, midi, velocity, host) }
  release(midi: number, host: number) { this.f.sf_release(this.app, midi, host) }
  releaseAll(host: number) { this.f.sf_release_all(this.app, host) }
  midi(a: number, b: number, c: number) { this.f.web_midi(this.web, a, b, c) }
  octave(d: number) { this.f.sf_free_octave(this.app, d) }
  setSustain(on: boolean) { this.f.sf_free_sustain(this.app, +on) }
  setFreeMetronome(on: boolean, bpm: number) { this.f.sf_free_metronome(this.app, +on, bpm) }
  clearNotes() { this.f.sf_free_clear(this.app) }

  /** Semitones above the lowest C for a key of the computer keyboard, or -1. */
  typingOffset(ch: string) { return this.f.sf_typing_offset(ch.charCodeAt(0)) }
  typingLabel(offset: number): string | null {
    const c = this.f.sf_typing_label(offset)
    return c ? String.fromCharCode(c) : null
  }

  // ---- Static data ----

  keySpan(midi: number): { x: number; width: number; black: boolean } {
    const [x, width, black] = this.nums(this.f.web_key_span(this.web, midi), 3)!
    return { x, width, black: !!black }
  }

  /** Outlines of the music glyphs; the format is described in web/core/build.rs. */
  glyphs(): DataView {
    return new DataView(this.copy(this.f.web_glyphs(), this.f.web_glyphs_len()).buffer)
  }

  // ---- To and from the audio engine ----

  /** Commands given since the last call, for the worklet. */
  commands(): Uint8Array<ArrayBuffer> | null {
    const n = this.f.web_commands(this.web)
    return n ? this.copy(this.f.web_commands_data(this.web), n) : null
  }

  /** What the worklet reported: from when to when which part of the piece is audible. */
  heard(host: number, r: Float64Array) {
    this.f.web_heard(this.web, host, r[1], r[2], r[3], r[4], r[5])
  }
}
