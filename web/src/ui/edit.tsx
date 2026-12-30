import { useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react'
import { tr } from '../lang'
import type { Model, Row } from '../model'

/** Changes a piece, or names a folder. */
export const Edit = ({ model, row }: { model: Model; row: Row }) =>
  'piece' in row ? <Piece model={model} i={row.piece} /> : <Folder model={model} i={row.folder} />

const NEW = '\n'

const Piece = ({ model, i }: { model: Model; i: number }) => {
  const p = model.state.pieces[i]
  const [title, setTitle] = useState(p.title)
  const [composer, setComposer] = useState(p.composer)
  const [level, setLevel] = useState(p.level)
  const [folder, setFolder] = useState(p.folder)
  const [name, setName] = useState('')
  return (
    <Window title={tr('Edit', '编辑')} model={model} remove={() => model.askDelete({ piece: i })}
      save={() => model.savePiece(i, { title, composer, level, folder: folder === NEW ? name : folder })}>
      <label>{tr('Title', '曲名')}
        <input value={title} onChange={(e) => setTitle(e.target.value)} autoComplete="off" spellCheck={false}
          placeholder={tr('The title in the file', '用文件里的曲名')} />
      </label>
      <label>{tr('Composer', '作曲')}
        <input value={composer} onChange={(e) => setComposer(e.target.value)} autoComplete="off" spellCheck={false} />
      </label>
      <fieldset>
        <legend>{tr('Level', '难度')}</legend>
        {[0, 1, 2, 3, 4, 5].map((n) => (
          <label key={n}><input type="radio" name="level" checked={level === n} onChange={() => setLevel(n)} />
            {n || tr('None', '无')}</label>
        ))}
      </fieldset>
      <label>{tr('Folder', '文件夹')}
        <select value={folder} onChange={(e) => setFolder(e.target.value)}>
          <option value="">{tr('None', '无')}</option>
          {model.state.folders.map((f) => <option key={f}>{f}</option>)}
          <option value={NEW}>{tr('New folder…', '新建文件夹…')}</option>
        </select>
      </label>
      {folder === NEW && (
        <input autoFocus required value={name} onChange={(e) => setName(e.target.value)} autoComplete="off"
          aria-label={tr('Name of the new folder', '新文件夹的名称')} placeholder={tr('Name of the new folder', '新文件夹的名称')} />
      )}
    </Window>
  )
}

const Folder = ({ model, i }: { model: Model; i: number }) => {
  const [name, setName] = useState(model.state.folders[i] ?? '')
  return (
    <Window title={i < 0 ? tr('New folder', '新建文件夹') : tr('Rename the folder', '文件夹改名')} model={model}
      remove={i < 0 ? undefined : () => model.askDelete({ folder: i })} save={() => model.saveFolder(i, name)}>
      <input autoFocus required value={name} onChange={(e) => setName(e.target.value)} autoComplete="off"
        spellCheck={false} aria-label={tr('Name', '名称')} placeholder={tr('Name', '名称')} />
    </Window>
  )
}

/** `save` returns what is wrong, if anything. */
const Window = ({ title, model, children, save, remove }: {
  title: string; model: Model; children: ReactNode; save: () => string | null; remove?: () => void
}) => {
  const dialog = useRef<HTMLDialogElement>(null)
  const [why, setWhy] = useState<string | null>(null)
  useEffect(() => {
    dialog.current!.showModal()
  }, [])
  const submit = (e: FormEvent) => {
    e.preventDefault()
    setWhy(save())
  }
  return (
    <dialog ref={dialog} className="edit" aria-labelledby="edit-title" onCancel={() => model.edit(null)}>
      <form onSubmit={submit}>
        <h2 id="edit-title">{title}</h2>
        {children}
        {why && <p className="bad" role="alert">{why}</p>}
        <footer>
          {remove && <button type="button" className="destructive" onClick={remove}>{tr('Delete…', '删除…')}</button>}
          <span className="space" />
          <button type="button" className="bordered" onClick={() => model.edit(null)}>{tr('Cancel', '取消')}</button>
          <button className="bordered strong">{tr('Save', '保存')}</button>
        </footer>
      </form>
    </dialog>
  )
}
