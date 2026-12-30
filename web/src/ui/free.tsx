import { tr } from '../lang'
import type { Model } from '../model'
import type { Stage } from '../render/stage'
import { BackButton, IconButton, Popover, StageView, Stepper, Volume } from './controls'
import { Icon } from './icons'

export const Free = ({ model, stage, width }: { model: Model; stage: Stage; width: number }) => {
  const f = model.state.free
  const wide = width >= 900, roomy = width >= 600
  const tempo = (
    <Stepper name={tr('Tempo', '拍速')} value={`♩=\u200a${f.bpm}`} width={58} reset={() => model.setTempo(90)}
      change={(d) => model.setTempo(f.bpm + 5 * d)} />
  )
  const clear = <IconButton icon="eraser" size={22} label={tr('Clear', '清空')} disabled={!f.hasNotes} onClick={() => model.clearNotes()} />
  return (
    <main className="screen">
      <header className="roomy">
        <BackButton model={model} />
        {roomy && <h1>{tr('Free play', '自由演奏')}</h1>}
        <span className="space" />
        <MidiStatus model={model} />
      </header>
      <StageView stage={stage} label={tr('Piano. Play with your fingers, the mouse or the keyboard.', '钢琴。可用手指、鼠标或键盘弹奏。')} />
      <footer className={`free${roomy ? ' roomy' : ''}`}>
        <Stepper name={tr('Octave', '八度')} value={`C${f.base / 12 - 1}`} width={40} change={(d) => model.octave(d)} />
        <button className={`sustain${f.sustain ? ' on' : ''}`} aria-pressed={f.sustain} onClick={() => model.toggleSustain()}>
          {tr('Sustain', '延音')}
        </button>
        <span className="space" />
        <IconButton icon="metronome" size={22} label={tr('Metronome', '节拍器')} on={f.metronome} onClick={() => model.toggleFreeMetronome()} />
        {roomy && tempo}
        {roomy && clear}
        {wide ? <Volume model={model} /> : (
          <Popover label={tr('More', '更多')} button={(open) => (
            <IconButton icon="sliders" size={22} id="more" label={tr('More', '更多')} onClick={open} />
          )}>
            {!roomy && <div className="row">{tempo}<span className="space" />{clear}</div>}
            <Volume model={model} />
          </Popover>
        )}
      </footer>
    </main>
  )
}

const MidiStatus = ({ model }: { model: Model }) => {
  const { midi, devices } = model.state
  if (midi === 'off' || midi === 'refused') {
    return (
      <button className="midi ask" data-id="midi" onClick={() => model.connectMidi()}>
        <Icon name="piano" size={18} /><span>{tr('Connect MIDI keyboard', '连接 MIDI 键盘')}</span>
      </button>
    )
  }
  const text = midi === 'unsupported' ? tr('MIDI keyboards work in Chrome and Edge', 'MIDI 键盘需用 Chrome 或 Edge')
    : devices.length ? devices.join(tr(', ', '、')) : tr('No MIDI keyboard', '未连接 MIDI 键盘')
  return (
    <span className={`midi${devices.length ? ' good' : ''}`} data-id="midi">
      <Icon name="piano" size={18} /><span>{text}</span>
    </span>
  )
}
