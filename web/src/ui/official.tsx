import { useEffect, useRef, type KeyboardEvent } from 'react'
import type { OfficialPiece } from '../engine/core'
import { tr } from '../lang'
import type { Model } from '../model'
import { Icon } from './icons'
import { count, Level } from './library'

/** Browses the official library and downloads from it. */
export const Official = ({ model }: { model: Model }) => {
  const { official: s, toast } = model.state
  const found = model.foundOfficial()
  const dialog = useRef<HTMLDialogElement>(null)
  const list = useRef<HTMLUListElement>(null)
  const field = useRef<HTMLInputElement>(null)
  useEffect(() => {
    dialog.current!.showModal()
    // On a touch screen the keyboard would cover the list
    if (model.hasKeyboard) field.current!.focus()
    else dialog.current!.focus()
  }, [model])
  useEffect(() => {
    list.current?.querySelector('.selected')?.scrollIntoView({ block: 'nearest' })
  }, [s.selected, s.query])

  const keyDown = (e: KeyboardEvent) => {
    if (e.nativeEvent.isComposing) return
    const last = Math.max(found.length - 1, 0), i = s.selected
    const to = { ArrowUp: i > 0 ? i - 1 : last, ArrowDown: i < last ? i + 1 : 0, PageUp: i - 10, PageDown: i + 10 }[e.key]
    if (to !== undefined) model.selectOfficial(Math.min(Math.max(to, 0), last))
    else if (e.key === 'Enter' && e.target === field.current && found[i]) model.takeOfficial(found[i])
    else return
    e.preventDefault()
  }

  const row = (p: OfficialPiece, i: number) => {
    const job = s.job?.path === p.path ? s.job : null
    const state = job ? `${Math.floor(job.done * 100)}%`
      : p.piece >= 0 ? tr('In your library', '已在曲库')
      : `${Math.ceil(p.bytes / 1000)} KB`
    const group = (x?: OfficialPiece) => x && `${x.composer} · ${x.collection}`
    return [
      group(p) !== group(found[i - 1]) && <li key={`g${p.path}`} className="group"><h3>{group(p)}</h3></li>,
      <li key={p.path} className={i === s.selected ? 'selected' : ''}>
        <button className="choose" data-id={p.path} disabled={!!s.job && !job} onClick={() => model.takeOfficial(p)}>
          <b>{p.title}</b><span className={p.piece >= 0 || job ? 'num' : 'num size'}>{state}</span>
          <small><Level n={p.level} /><span>{p.license} · {p.credit}</span></small>
          {job && <progress max={1} value={job.done} aria-label={p.title} />}
        </button>
        {job && (
          <button className="delete" aria-label={tr('Stop', '停止')} title={tr('Stop', '停止')}
            onClick={() => model.takeOfficial(p)}><Icon name="close" size={18} /></button>
        )}
      </li>,
    ]
  }

  return (
    <dialog ref={dialog} className="sounds official" aria-labelledby="official-title" tabIndex={-1}
      onClose={() => model.showOfficial(false)} onKeyDown={keyDown}
      onClick={(e) => e.target === e.currentTarget && e.currentTarget.close()}>
      <div className="inside">
        <header>
          <h2 id="official-title">{tr('Official library', '官方曲库')}</h2>
          <span className="faint">{s.list.length > 0 && count(s.list.length)}</span>
          <span className="space" />
          <button className="bordered" onClick={() => dialog.current!.close()}>{tr('Done', '完成')}</button>
        </header>
        <label className="search">
          <Icon name="search" size={18} />
          <input ref={field} type="search" value={s.query} data-id="official-search" enterKeyHint="search" autoComplete="off"
            spellCheck={false} aria-label={tr('Search the official library', '搜索官方曲库')}
            placeholder={tr('Title, composer, nickname or op9 no2', '曲名、作曲家、俗称或 op9 no2')}
            onChange={(e) => model.searchOfficial(e.target.value)} />
          {s.query && (
            <button aria-label={tr('Clear', '清空')} onClick={() => model.searchOfficial('')}><Icon name="close" size={16} /></button>
          )}
        </label>
        {s.problem && (
          <p className="bad" role="alert">
            {s.list.length ? tr('This is the list from last time: ', '这是上次的列表：') : tr('Could not load the list: ', '列表加载失败：')}{s.problem}
            <button className="bordered" onClick={() => model.loadOfficial()}>{tr('Try again', '重试')}</button>
          </p>
        )}
        <ul ref={list}>{found.flatMap(row)}</ul>
        {!found.length && !s.problem && (
          <p className="empty" role="status">{
            s.list.length ? tr('Nothing found', '没有找到')
            : s.loading ? tr('Loading the list…', '正在载入列表…')
            : tr('There are no pieces yet.', '还没有乐曲。')
          }</p>
        )}
        {/* Messages elsewhere on the page are behind this window */}
        {toast && <p className={toast.bad ? 'bad' : 'good'} role="status">{toast.text}</p>}
      </div>
    </dialog>
  )
}
