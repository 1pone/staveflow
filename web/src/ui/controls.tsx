import { useEffect, useRef, useState, type ReactNode } from 'react'
import { tr } from '../lang'
import type { Model } from '../model'
import { Icon, type IconName } from './icons'

/** A square symbol button, large enough for a finger. */
export const IconButton = ({ icon, label, on, size, disabled, id, onClick }: {
  icon: IconName; label: string; on?: boolean; size?: number; disabled?: boolean; id?: string; onClick: () => void
}) => (
  <button className={`icon${on ? ' on' : ''}`} aria-label={label} title={label} aria-pressed={on} disabled={disabled}
    data-id={id} onClick={onClick}><Icon name={icon} size={size} /></button>
)

/** − value +, with an optional action for the value. */
export const Stepper = ({ name, value, width = 52, reset, change }: {
  name: string; value: string; width?: number; reset?: () => void; change: (d: 1 | -1) => void
}) => {
  const inside = <><b className="num">{value}</b><small>{name}</small></>
  return (
    <div className="stepper" role="group" aria-label={name}>
      <IconButton icon="minus" size={15} label={tr('Less: ', '减小') + name} onClick={() => change(-1)} />
      {reset
        ? <button className="value" style={{ minWidth: width }} title={tr('Reset', '恢复默认')} onClick={reset}>{inside}</button>
        : <div className="value" style={{ minWidth: width }}>{inside}</div>}
      <IconButton icon="plus" size={15} label={tr('More: ', '增大') + name} onClick={() => change(1)} />
    </div>
  )
}

/** A slider whose left part is filled. */
export const Slider = ({ label, value, text, min = 0, max, onChange }: {
  label: string; value: number; text?: string; min?: number; max: number; onChange: (v: number) => void
}) => (
  <input type="range" aria-label={label} aria-valuetext={text} min={min} max={max} step={1} value={value}
    style={{ '--fill': (value - min) / Math.max(max - min, 1) } as React.CSSProperties}
    onChange={(e) => onChange(Number(e.target.value))} />
)

export const Volume = ({ model }: { model: Model }) => {
  const v = model.state.volume
  return (
    <div className="volume">
      <Icon name={v === 0 ? 'silent' : 'sound'} size={17} />
      <Slider label={tr('Volume', '音量')} value={v} text={`${v}%`} max={150} onChange={(x) => model.setVolume(x)} />
      <span className="num">{v}%</span>
    </div>
  )
}

export const BackButton = ({ model }: { model: Model }) => (
  <button className="back" data-id="back" onClick={() => model.close()}>
    <Icon name="back" size={20} />{tr('Library', '曲库')}
  </button>
)

/** A small panel next to its button, or at the bottom edge on narrow screens. */
export const Popover = ({ button, label, children }: {
  button: (open: () => void) => ReactNode; label: string; children: ReactNode
}) => {
  const [open, setOpen] = useState(false)
  const holder = useRef<HTMLSpanElement>(null)
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const d = dialog.current
    if (!open || !d) return
    const place = () => {
      if (innerWidth < 600) {
        d.style.left = d.style.top = ''
        return
      }
      const b = holder.current!.getBoundingClientRect()
      const { offsetWidth: w, offsetHeight: h } = d
      d.style.left = `${Math.min(Math.max(b.left + b.width / 2 - w / 2, 12), innerWidth - w - 12)}px`
      d.style.top = `${b.top > innerHeight / 2 ? b.top - h - 8 : b.bottom + 8}px`
    }
    d.showModal()
    place()
    addEventListener('resize', place)
    return () => removeEventListener('resize', place)
  }, [open])
  return (
    <span ref={holder} className="holder">
      {button(() => setOpen(true))}
      {open && (
        <dialog ref={dialog} className="popover" aria-label={label} onClose={() => setOpen(false)}
          onClick={(e) => e.target === e.currentTarget && e.currentTarget.close()}>
          <div className="inside">{children}</div>
        </dialog>
      )}
    </span>
  )
}

/** The canvas is one object for the whole visit; this only gives it a place on the page. */
export const StageView = ({ stage, label }: { stage: import('../render/stage').Stage; label: string }) => {
  const box = useRef<HTMLDivElement>(null)
  useEffect(() => {
    stage.attach(box.current!)
    return () => stage.detach()
  }, [stage])
  useEffect(() => stage.canvas.setAttribute('aria-label', label), [stage, label])
  return (
    <div className="stage-box" ref={box}>
      {!stage.supported && <p>{tr('This browser cannot draw the score (WebGL 2 is missing).', '浏览器不支持 WebGL 2，无法显示乐谱。')}</p>}
    </div>
  )
}
