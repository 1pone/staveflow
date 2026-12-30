import { useEffect, useRef } from 'react'
import { tr } from '../lang'
import type { Model } from '../model'
import { megabytes, type Sound } from '../sounds'
import { Icon } from './icons'

/** Chooses the piano sound: downloads, imports and deletes. */
export const Sounds = ({ model }: { model: Model }) => {
  const { sounds, soundInUse, soundJob: job, toast } = model.state
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => dialog.current!.showModal(), [])

  const row = (s: Sound) => {
    const used = s.file === soundInUse
    const busy = job?.file === s.file ? job : null
    const state = busy
      ? busy.done === null ? tr('Loading…', '正在载入…') : `${Math.floor(busy.done * 100)}%`
      : used ? tr('In use', '正在使用')
      : s.ready ? '' : tr(`Download ${megabytes(s.bytes)}`, `下载 ${megabytes(s.bytes)}`)
    return (
      <li key={s.file} className={used ? 'selected' : ''}>
        <button className="choose" data-id={`sound-${s.file || 'builtin'}`} aria-pressed={used}
          disabled={!!job && !busy} onClick={() => (busy ? model.stopDownload() : model.useSound(s.file))}>
          <b>{s.name}</b><span className="num">{state}</span><small>{s.about}</small>
          {busy?.done != null && <progress max={1} value={busy.done} aria-label={s.name} />}
        </button>
        {busy?.done != null
          ? <button className="delete" aria-label={tr('Stop', '停止')} title={tr('Stop', '停止')}
              onClick={() => model.stopDownload()}><Icon name="close" size={18} /></button>
          : s.kind !== 'builtin' && s.ready && !busy && (
            <button className="delete" aria-label={tr(`Delete “${s.name}”`, `删除“${s.name}”`)} title={tr('Delete', '删除')}
              onClick={() => model.askDeleteSound(s.file)}><Icon name="trash" size={18} /></button>
          )}
      </li>
    )
  }

  return (
    <dialog ref={dialog} className="sounds" aria-labelledby="sounds-title" onClose={() => model.showSounds(false)}
      onClick={(e) => e.target === e.currentTarget && e.currentTarget.close()}>
      <div className="inside">
        <h2 id="sounds-title">{tr('Piano sound', '钢琴音色')}</h2>
        <ul>{sounds.map(row)}</ul>
        {/* Messages elsewhere on the page are behind this window */}
        {toast && <p className={toast.bad ? 'bad' : 'good'}>{toast.text}</p>}
        <footer>
          <button className="bordered" onClick={() => model.pickFiles()}>{tr('Import .sf2', '导入 .sf2')}</button>
          <button className="bordered" onClick={() => dialog.current!.close()}>{tr('Done', '完成')}</button>
        </footer>
      </div>
    </dialog>
  )
}
