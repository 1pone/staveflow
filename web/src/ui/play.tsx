import { useEffect, useRef, useState } from 'react'
import { mmss, tr } from '../lang'
import type { Model } from '../model'
import type { Stage } from '../render/stage'
import { BackButton, IconButton, Popover, Slider, StageView, Stepper, Volume } from './controls'
import { Icon } from './icons'

export const Play = ({ model, stage, width }: { model: Model; stage: Stage; width: number }) => {
  const p = model.state.play
  const wide = width >= 1000, roomy = width >= 600, tight = width < 440

  const hand = (left: boolean) => {
    const name = left ? tr('Left', '左手') : tr('Right', '右手')
    const muted = left ? p.muteLeft : p.muteRight
    return (
      <button className={`hand ${left ? 'left' : 'right'}${muted ? ' muted' : ''}`} aria-pressed={!muted}
        aria-label={muted ? name + tr(' muted', '静音') : name} onClick={() => model.toggleMute(left)}>
        <span>{!tight && <Icon name={muted ? 'silent' : 'sound'} size={15} />}<em>{name}</em></span>
      </button>
    )
  }
  const speed = (
    <Stepper name={tr('Speed', '速度')} value={`${p.speed}%`} reset={() => model.setSpeed(100)}
      change={(d) => model.setSpeed(p.speed + 5 * d)} />
  )
  // Fewer seconds on screen means larger notes, so "+" makes the range longer
  const zoom = (
    <Stepper name={tr('Waterfall', '瀑布范围')} value={`${p.window.toFixed(1)} s`} reset={() => model.setWindow(3)}
      change={(d) => model.setWindow(d > 0 ? p.window * 1.25 : p.window / 1.25)} />
  )

  return (
    <main className="screen">
      <header className={roomy ? 'roomy' : ''}>
        <BackButton model={model} />
        {roomy && <h1>{p.title}</h1>}
        <Popover label={tr('Go to measure', '跳到小节')} button={(open) => (
          <button className="measure num" data-id="measure" onClick={open}>
            {roomy ? tr('Measure ', '小节 ') : ''}{p.measure + 1}/{p.measures}
          </button>
        )}><Jump model={model} /></Popover>
        {roomy && <span className="num faint">♩=&#8202;{p.bpm}</span>}
        <span className="space" />
        {hand(true)}
        {hand(false)}
        <IconButton icon="expand" size={18} id="read" label={tr('Read the score full screen', '全屏读谱')} onClick={() => model.openReader()} />
      </header>
      <StageView stage={stage} label={tr(
        `Score, waterfall and piano for “${p.title}”. Tap to play or pause, drag to move.`,
        `《${p.title}》的乐谱、瀑布图和琴键。点一下播放或暂停，拖动可前后移动。`)} />
      <Progress model={model} />
      <footer className={roomy ? 'roomy' : ''}>
        <div className="transport">
          {roomy && <IconButton icon="start" label={tr('Back to start', '回到开头')} onClick={() => model.toStart()} />}
          <IconButton icon="previous" label={tr('Previous measure', '上一小节')} onClick={() => model.step(-1)} />
          <button className="play-button" data-id="play" aria-label={p.playing ? tr('Pause', '暂停') : tr('Play', '播放')}
            onClick={() => model.togglePlay()}><Icon name={p.playing ? 'pause' : 'play'} size={24} /></button>
          <IconButton icon="next" label={tr('Next measure', '下一小节')} onClick={() => model.step(1)} />
        </div>
        {!tight && speed}
        <span className="space" />
        <button className={`loop${p.loop ? ' on' : ''}`} data-id="loop" onClick={() => model.toggleLoop()}
          aria-label={[tr('Set loop start', '设循环起点'), tr('Set loop end', '设循环终点'), tr('Clear loop', '取消循环')][p.loop]}
          title={[tr('Set loop start', '设循环起点'), tr('Set loop end', '设循环终点'), tr('Clear loop', '取消循环')][p.loop]}>
          <Icon name="repeat" size={22} />
          {p.loop === 1 && (roomy ? tr('Set end', '定终点') : 'A–')}
          {p.loop === 2 && roomy && <span className="num">{mmss(p.loopStart)}–{mmss(p.loopEnd)}</span>}
        </button>
        <IconButton icon="metronome" size={22} label={tr('Metronome', '节拍器')} on={p.metronome} onClick={() => model.toggleMetronome()} />
        {wide ? <>{zoom}<Volume model={model} /></> : (
          <Popover label={tr('More', '更多')} button={(open) => (
            <IconButton icon="sliders" size={22} id="more" label={tr('More', '更多')} onClick={open} />
          )}>
            {tight && speed}
            {zoom}
            <Volume model={model} />
            {!roomy && <button className="plain" onClick={() => model.toStart()}>{tr('Back to start', '回到开头')}</button>}
          </Popover>
        )}
      </footer>
    </main>
  )
}

/** Go to any measure. */
export const Jump = ({ model }: { model: Model }) => {
  const last = Math.max(model.state.play.measures - 1, 0)
  const [m, setM] = useState(model.state.play.measure)
  const go = (v: number) => {
    const to = Math.min(Math.max(v, 0), last)
    setM(to)
    model.jump(to)
  }
  return (
    <div className="jump">
      <h2 className="num">{tr(`Go to measure ${m + 1}`, `跳到第 ${m + 1} 小节`)}</h2>
      <Slider label={tr('Measure', '小节')} value={m} text={String(m + 1)} max={Math.max(last, 1)} onChange={go} />
      <div className="steps">
        {[-8, -1, 1, 8].map((d) => (
          <button key={d} className="bordered num" onClick={() => go(m + d)}>{d > 0 ? `+${d}` : `−${-d}`}</button>
        ))}
      </div>
    </div>
  )
}

/** Time and progress; drag to move through the piece. The position is written straight to the
 *  page, because it changes many times a second. */
const Progress = ({ model }: { model: Model }) => {
  const { loop, loopStart, loopEnd, end: total } = model.state.play
  const end = Math.max(total, 0.001)
  const time = useRef<HTMLSpanElement>(null)
  const bar = useRef<HTMLDivElement>(null)
  const [dragging, setDragging] = useState(false)
  useEffect(() => model.onPosition((pos) => {
    time.current!.textContent = mmss(pos)
    bar.current!.style.setProperty('--at', String(Math.min(pos / end, 1)))
    bar.current!.setAttribute('aria-valuenow', String(Math.round(pos)))
    bar.current!.setAttribute('aria-valuetext', mmss(pos))
  }), [model, end])
  const scrub = (e: React.PointerEvent) => {
    const r = bar.current!.getBoundingClientRect()
    model.scrub(((e.clientX - r.left) / Math.max(r.width, 1)) * total)
  }
  const stop = () => {
    if (!dragging) return
    setDragging(false)
    model.endScrub()
  }
  return (
    <div className="progress num">
      <span ref={time} />
      <div ref={bar} className={`bar${dragging ? ' dragging' : ''}`} role="slider" tabIndex={0} data-id="progress"
        aria-label={tr('Position', '播放位置')} aria-valuemin={0} aria-valuemax={Math.round(total)}
        onPointerDown={(e) => {
          if (e.button !== 0) return
          e.currentTarget.setPointerCapture(e.pointerId)
          setDragging(true)
          model.beginScrub()
          scrub(e)
        }}
        onPointerMove={(e) => dragging && scrub(e)} onPointerUp={stop} onPointerCancel={stop} onLostPointerCapture={stop}>
        <i className="track" />
        {loop > 0 && <i className="range" style={{ left: `${(loopStart / end) * 100}%`, width: `${loop === 2 ? ((loopEnd - loopStart) / end) * 100 : 0}%` }} />}
        <i className="done" />
        <i className="knob" />
      </div>
      <span className="faint">{mmss(total)}</span>
    </div>
  )
}
