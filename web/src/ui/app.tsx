import { useEffect, useRef, useState, useSyncExternalStore } from 'react'
import { tr } from '../lang'
import type { Model } from '../model'
import type { Stage } from '../render/stage'
import { Free } from './free'
import { Library } from './library'
import { Play } from './play'

export const App = ({ model, stage }: { model: Model; stage: Stage }) => {
  const s = useSyncExternalStore(model.subscribe, () => model.state)
  const width = useSyncExternalStore(onResize, () => innerWidth)
  const picker = useRef<HTMLInputElement>(null)
  const [dropping, setDropping] = useState(false)

  useEffect(() => {
    model.pickFiles = () => picker.current?.click()
    const files = (e: DragEvent) => !!e.dataTransfer?.types.includes('Files')
    const over = (e: DragEvent) => {
      if (!files(e)) return
      e.preventDefault()
      setDropping(true)
    }
    const leave = (e: DragEvent) => !e.relatedTarget && setDropping(false)
    const drop = (e: DragEvent) => {
      if (!files(e)) return
      e.preventDefault()
      setDropping(false)
      model.importFiles([...e.dataTransfer!.files])
    }
    addEventListener('dragover', over)
    addEventListener('dragleave', leave)
    addEventListener('drop', drop)
    return () => {
      removeEventListener('dragover', over)
      removeEventListener('dragleave', leave)
      removeEventListener('drop', drop)
    }
  }, [model])

  return (
    <>
      {s.screen === 'library' && <Library model={model} width={width} />}
      {s.screen === 'play' && <Play model={model} stage={stage} width={width} />}
      {s.screen === 'free' && <Free model={model} stage={stage} width={width} />}
      <input ref={picker} type="file" multiple hidden accept=".mid,.midi,.musicxml,.xml,.mxl,audio/midi"
        onChange={(e) => {
          model.importFiles([...e.target.files!])
          e.target.value = ''
        }} />
      <div className={`corner ${s.screen}`}>
        <SoundStatus model={model} />
        <div role="status">{s.toast && <p className={`chip ${s.toast.bad ? 'bad' : 'good'}`}>{s.toast.text}</p>}</div>
      </div>
      {s.confirmDelete !== null && <ConfirmDelete model={model} title={s.pieces[s.confirmDelete].title} />}
      {dropping && <div className="drop">{tr('Drop to import', '松开即可导入')}</div>}
    </>
  )
}

function onResize(f: () => void) {
  addEventListener('resize', f)
  return () => removeEventListener('resize', f)
}

/** Progress of the piano sounds, the only large download. */
const SoundStatus = ({ model }: { model: Model }) => {
  const s = model.state.sound
  if (s.state === 'ready') return null
  if (s.state === 'failed') {
    return (
      <p className="chip bad" role="alert">
        {tr('The piano sound did not load: ', '钢琴音色加载失败：')}{s.why}
        <button className="bordered" onClick={() => model.audio.load()}>{tr('Try again', '重试')}</button>
      </p>
    )
  }
  return (
    <p className="chip loading" data-id="loading">
      <span className="num">{tr('Loading the piano sound', '正在加载钢琴音色')} {Math.floor(s.done * 100)}%</span>
      <progress max={1} value={s.done} aria-label={tr('Loading the piano sound', '正在加载钢琴音色')} />
    </p>
  )
}

const ConfirmDelete = ({ model, title }: { model: Model; title: string }) => {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => dialog.current!.showModal(), [])
  return (
    <dialog ref={dialog} className="alert" aria-labelledby="delete-title" onCancel={() => model.answerDelete(false)}>
      <h2 id="delete-title">{tr('Delete', '删除')}</h2>
      <p>{tr(`Remove “${title}” from the library? Your original file is kept.`,
        `从曲库删除《${title}》？原始文件不受影响。`)}</p>
      <div>
        <button autoFocus onClick={() => model.answerDelete(false)}>{tr('Cancel', '取消')}</button>
        <button className="destructive" onClick={() => model.answerDelete(true)}>{tr('Delete', '删除')}</button>
      </div>
    </dialog>
  )
}
