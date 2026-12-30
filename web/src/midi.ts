import { tr } from './lang'

/** `off` until the user asks: the browser shows a permission question. */
export type MidiState = 'unsupported' | 'off' | 'refused' | 'on'

/** Every connected MIDI keyboard, with hot plugging. */
export class MidiInput {
  onMessage: (a: number, b: number, c: number) => void = () => {}
  /** Names of the keyboards; `lost` if one was unplugged. */
  onChange: (names: string[], lost: boolean) => void = () => {}
  onState: () => void = () => {}
  state: MidiState = 'requestMIDIAccess' in navigator ? 'off' : 'unsupported'

  private inputs = new Map<string, string>()

  /** Connects without a question if permission was given on an earlier visit. */
  async resume() {
    if (this.state !== 'off') return
    try {
      const p = await navigator.permissions.query({ name: 'midi' as PermissionName })
      if (p.state === 'granted') await this.connect()
    } catch { /* the browser does not tell */ }
  }

  async connect() {
    if (this.state === 'unsupported' || this.state === 'on') return
    try {
      const access = await navigator.requestMIDIAccess()
      this.state = 'on'
      access.onstatechange = () => this.scan(access)
      this.scan(access)
    } catch {
      this.state = 'refused'
    }
    this.onState()
  }

  private scan(access: MIDIAccess) {
    const found = new Map<string, string>()
    for (const p of access.inputs.values()) {
      if (p.state !== 'connected') continue
      found.set(p.id, p.name || tr('MIDI keyboard', 'MIDI 键盘'))
      // Setting the handler also opens the port
      p.onmidimessage = (e) => {
        const d = e.data
        if (d && d.length >= 2) this.onMessage(d[0], d[1], d[2] ?? 0)
      }
    }
    const lost = [...this.inputs.keys()].some((id) => !found.has(id))
    const added = [...found.keys()].some((id) => !this.inputs.has(id))
    this.inputs = found
    if (lost || added) this.onChange([...found.values()].sort(), lost)
  }
}
