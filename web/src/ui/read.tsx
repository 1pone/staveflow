import { tr } from '../lang'
import type { Model } from '../model'
import type { Stage } from '../render/stage'
import { IconButton, Popover, StageView, Stepper, Volume } from './controls'
import { Icon } from './icons'
import { Jump } from './play'

/** The score alone, for reading it at the piano. A narrow strip keeps what is needed at hand; the
 *  rest of the controls are one tap away. */
export const Read = ({ model, stage, width }: { model: Model; stage: Stage; width: number }) => {
  const { play: p, read, readPaged, readSize, listening, midi, devices } = model.state
  const roomy = width >= 600
  return (
    <main className="screen reading">
      <header className={roomy ? 'roomy' : ''}>
        <button className="play-button" data-id="play" aria-label={p.playing ? tr('Pause', '暂停') : tr('Play', '播放')}
          onClick={() => model.togglePlay()}><Icon name={p.playing ? 'pause' : 'play'} size={20} /></button>
        {roomy && <h1>{p.title}</h1>}
        <Popover label={tr('Go to measure', '跳到小节')} button={(open) => (
          <button className="measure num" data-id="measure" onClick={open}>
            {roomy ? tr('Measure ', '小节 ') : ''}{p.measure + 1}/{p.measures}
          </button>
        )}><Jump model={model} /></Popover>
        {roomy && readPaged && (
          <span className="num faint" data-id="page">
            {tr(`Page ${read.page + 1}/${read.pages}`, `第 ${read.page + 1}/${read.pages} 页`)}
          </span>
        )}
        <span className="space" />
        {!read.following && (
          <button className="follow" data-id="follow" aria-label={tr('Back to the cursor', '回到游标')} onClick={() => model.followCursor()}>
            <span><Icon name="locate" size={13} />{roomy && tr('Back to the cursor', '回到游标')}</span>
          </button>
        )}
        {/* Without a keyboard only to ask the browser for it, and to switch it off again */}
        {(devices.length > 0 || midi === 'off' || listening) && (
          <IconButton icon="keys" id="listen" label={tr('Follow my playing', '跟谱')} on={listening} onClick={() => model.toggleListening()} />
        )}
        <IconButton icon={readPaged ? 'book' : 'scroll'} id="paged" onClick={() => model.setPaged(!readPaged)}
          label={readPaged ? tr('Pages; change to scrolling', '翻页，点按改为滚动') : tr('Scrolling; change to pages', '滚动，点按改为翻页')} />
        <Popover label={tr('More', '更多')} button={(open) => (
          <IconButton icon="sliders" id="more" label={tr('More', '更多')} onClick={open} />
        )}>
          <Stepper name={tr('Size', '谱面大小')} value={`${Math.round(readSize * 100)}%`} reset={() => model.setZoom(1)}
            change={(d) => model.zoom(d)} />
          <Stepper name={tr('Speed', '速度')} value={`${p.speed}%`} reset={() => model.setSpeed(100)}
            change={(d) => model.setSpeed(p.speed + 5 * d)} />
          <Volume model={model} />
          <div className="row">
            <button className="plain" onClick={() => model.toStart()}>{tr('Back to start', '回到开头')}</button>
            <span className="space" />
            <IconButton icon="metronome" size={22} label={tr('Metronome', '节拍器')} on={p.metronome} onClick={() => model.toggleMetronome()} />
          </div>
        </Popover>
        {/* Where the button that opened the full screen was */}
        <IconButton icon="shrink" size={18} id="unread" label={tr('Leave full screen', '退出全屏')} onClick={() => model.closeReader()} />
      </header>
      <StageView stage={stage} label={readPaged
        ? tr(`Score of “${p.title}” in pages. Tap a note to go there, tap the sides or swipe to turn.`,
          `《${p.title}》的乐谱，分页显示。点音符从那里开始，点两侧或左右滑动翻页。`)
        : tr(`Score of “${p.title}”. Tap a note to go there, drag to look elsewhere.`,
          `《${p.title}》的乐谱。点音符从那里开始，上下拖动查看别处。`)} />
    </main>
  )
}
