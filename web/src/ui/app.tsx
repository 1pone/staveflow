import { useEffect, useRef, useState, useSyncExternalStore } from 'react'
import { tr } from '../lang'
import type { Model, Row, State } from '../model'
import type { Stage } from '../render/stage'
import { Edit } from './edit'
import { Free } from './free'
import { Library } from './library'
import { Official } from './official'
import { Play } from './play'
import { Read } from './read'
import { Sounds } from './sounds'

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

  const sound = s.sounds.find((x) => x.file === s.confirmDeleteSound)
  return (
    <>
      {s.screen === 'library' && <Library model={model} width={width} />}
      {s.screen === 'play' && s.reading && <Read model={model} stage={stage} width={width} />}
      {s.screen === 'play' && !s.reading && <Play model={model} stage={stage} width={width} />}
      {s.screen === 'free' && <Free model={model} stage={stage} width={width} />}
      <input ref={picker} type="file" multiple hidden accept=".mid,.midi,.musicxml,.xml,.mxl,.sf2,audio/midi"
        onChange={(e) => {
          model.importFiles([...e.target.files!])
          e.target.value = ''
        }} />
      <div className={`corner ${s.screen}`}>
        <SoundStatus model={model} />
        <div role="status">{s.toast && <p className={`chip ${s.toast.bad ? 'bad' : 'good'}`}>{s.toast.text}</p>}</div>
      </div>
      {s.official.open && <Official model={model} />}
      {s.choosingSound && <Sounds model={model} />}
      {s.editing && <Edit model={model} row={s.editing} />}
      {s.confirmDelete && (
        <ConfirmDelete answer={(yes) => model.answerDelete(yes)} text={deleting(s, s.confirmDelete)} />
      )}
      {sound && (
        <ConfirmDelete answer={(yes) => model.answerDeleteSound(yes)}
          text={sound.kind === 'download'
            ? tr(`Delete “${sound.name}” from this browser? It can be downloaded again.`, `从浏览器里删除“${sound.name}”？以后可以重新下载。`)
            : tr(`Delete “${sound.name}”? Your original file is kept.`, `删除“${sound.name}”？原始文件不受影响。`)} />
      )}
      {dropping && <div className="drop">{tr('Drop to import', '松开即可导入')}</div>}
    </>
  )
}

function deleting(s: State, r: Row): string {
  if ('folder' in r) {
    const name = s.folders[r.folder]
    return tr(`Delete the folder “${name}”? Its pieces stay in the library.`, `删除文件夹“${name}”？里面的乐曲会回到首页。`)
  }
  const { title, imported } = s.pieces[r.piece]
  return imported
    ? tr(`Remove “${title}” from the library? Your original file is kept.`, `从曲库删除《${title}》？原始文件不受影响。`)
    : tr(`Remove “${title}” from the library? You can restore it at the end of the list.`, `从曲库删除《${title}》？以后可以在列表末尾恢复。`)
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

const ConfirmDelete = ({ text, answer }: { text: string; answer: (yes: boolean) => void }) => {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => dialog.current!.showModal(), [])
  return (
    <dialog ref={dialog} className="alert" aria-labelledby="delete-title" onCancel={() => answer(false)}>
      <h2 id="delete-title">{tr('Delete', '删除')}</h2>
      <p>{text}</p>
      <div>
        <button autoFocus onClick={() => answer(false)}>{tr('Cancel', '取消')}</button>
        <button className="destructive" onClick={() => answer(true)}>{tr('Delete', '删除')}</button>
      </div>
    </dialog>
  )
}
