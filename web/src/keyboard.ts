import type { Key, Model } from './model'

const special: Record<string, Key> = {
  ArrowUp: 'up', ArrowDown: 'down', ArrowLeft: 'left', ArrowRight: 'right', PageUp: 'pageUp', PageDown: 'pageDown',
  Home: 'home', End: 'end', Enter: 'enter', NumpadEnter: 'enter', Space: 'space', Tab: 'tab', Escape: 'escape',
  Backspace: 'backspace', Delete: 'backspace',
  Minus: { char: '-' }, Equal: { char: '=' }, NumpadSubtract: { char: '-' }, NumpadAdd: { char: '=' },
  BracketLeft: { char: '[' }, BracketRight: { char: ']' }, Semicolon: { char: ';' }, Comma: { char: ',' },
  Period: { char: '.' }, Slash: { char: '/' },
}

/** Physical keys rather than characters, so that the input method does not matter. */
function key(code: string, shift: boolean): Key | null {
  if (shift && code === 'Comma') return { char: '<' }
  if (shift && code === 'Period') return { char: '>' }
  const m = /^(?:Key([A-Z])|Digit(\d))$/.exec(code)
  if (m) return { char: (m[1] ?? m[2]).toLowerCase() }
  return special[code] ?? null
}

/** Keys that the focused control needs for itself. */
function belongsTo(k: Key): boolean {
  const el = document.activeElement as HTMLElement | null
  if (!el || el === document.body) return false
  // Shift+Tab always moves the focus; Tab does once something has it
  if (k === 'tab') return true
  // Up, down, Enter and Escape act on the results
  if (el.matches('input[type=search]')) return !['up', 'down', 'pageUp', 'pageDown', 'enter', 'escape'].includes(k as string)
  if (el.matches('input[type=range]')) return typeof k === 'string' && k !== 'space' && k !== 'escape'
  if (el.matches('button')) return k === 'enter' || k === 'space'
  return false
}

export function listenToKeyboard(model: Model) {
  addEventListener('keydown', (e) => {
    model.activate()
    if (e.ctrlKey || e.metaKey || e.altKey || e.isComposing) return
    const k = key(e.code, e.shiftKey)
    // An open dialog keeps the keyboard to itself
    if (!k || document.querySelector('dialog[open]')) return
    if (k === 'tab' && (e.shiftKey || model.state.screen !== 'free')) return
    if (belongsTo(k)) return
    if (model.keyDown(k, e.code, e.repeat)) e.preventDefault()
  })
  addEventListener('keyup', (e) => model.keyUp(e.code))
  // A button that was clicked must not take the space bar away from playing. Before the click is
  // handled, because a dialog gives the focus back to what had it when it opened.
  addEventListener('click', (e) => {
    const el = document.activeElement as HTMLElement | null
    if (e.detail > 0 && el?.matches('button, input[type=range]') && !el.closest('dialog')) el.blur()
  }, { capture: true })
}
