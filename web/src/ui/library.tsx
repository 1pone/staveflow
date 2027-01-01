import { useEffect, useRef, type ReactNode } from 'react'
import type { Item } from '../engine/core'
import { mmss, tr } from '../lang'
import type { Model, Row } from '../model'
import { Icon, type IconName } from './icons'

const Action = ({ icon, label, text, onClick }: { icon: IconName; label: string; text: boolean; onClick: () => void }) => (
  <button className="action" aria-label={label} title={text ? undefined : label} onClick={onClick}>
    <Icon name={icon} size={19} />{text && label}
  </button>
)

export const Level = ({ n }: { n: number }) => n > 0
  ? <span className="level" role="img" aria-label={tr(`Level ${n} of 5`, `难度 ${n}，共 5 级`)}>
      {[1, 2, 3, 4, 5].map((i) => <i key={i} className={i <= n ? 'full' : ''} />)}
    </span>
  : <span className="level">—</span>

export const count = (n: number) => (n === 1 ? tr('1 piece', '1 首') : tr(`${n} pieces`, `${n} 首`))

export const Library = ({ model, width }: { model: Model; width: number }) => {
  const { pieces, folders, folder, query, selected } = model.state
  const wide = width >= 700, searching = !!query.trim(), rows = model.rows()
  const list = useRef<HTMLUListElement>(null)
  const field = useRef<HTMLInputElement>(null)
  useEffect(() => {
    const row = list.current?.children[selected]
    row?.scrollIntoView({ block: 'nearest' })
    // The arrow keys take the keyboard focus along
    if (list.current?.contains(document.activeElement)) row?.querySelector('button')?.focus()
  }, [selected])
  useEffect(() => {
    model.focusSearch = () => field.current?.focus()
    return () => { model.focusSearch = () => {} }
  }, [model])

  const line = (key: string, i: number, r: Row, id: string, name: string, cells: ReactNode) => (
    <li key={key} className={i === selected ? 'selected' : ''}>
      <button className="open" data-id={id} aria-current={i === selected || undefined}
        onFocus={(e) => e.target.matches(':focus-visible') && model.select(i)} onClick={() => model.openRow(r)}>
        {cells}
      </button>
      <button className="tool" aria-label={tr(`Edit “${name}”`, `编辑《${name}》`)} title={tr('Edit', '编辑')}
        onClick={() => model.edit(r)}><Icon name="pencil" size={18} /></button>
      {/* In narrow windows it is in the window to edit */}
      {wide && (
        <button className="tool" aria-label={tr(`Delete “${name}”`, `删除《${name}》`)} title={tr('Delete', '删除')}
          onClick={() => model.askDelete(r)}><Icon name="trash" size={18} /></button>
      )}
    </li>
  )

  const folderRow = (r: { folder: number }, i: number) => {
    const name = folders[r.folder], n = count(pieces.filter((p) => p.folder === name).length)
    return line(`f${name}`, i, r, `folder-${r.folder}`, name, wide
      ? <><b className="folder"><Icon name="folder" />{name}</b><span>{n}</span></>
      : <><b className="folder"><Icon name="folder" />{name}</b><span className="about">{n}</span></>)
  }

  const pieceRow = (r: { piece: number }, i: number) => {
    const p: Item = pieces[r.piece]
    const source = p.imported ? tr('Imported', '导入') : tr('Built-in', '内置')
    return line(`p${r.piece}`, i, r, `piece-${r.piece}`, p.title, wide
      ? <>
          <b>{p.title}</b><span>{p.composer}</span><Level n={p.level} />
          <span className="num right">{mmss(p.seconds)}</span><small className="right">{searching ? p.folder : source}</small>
        </>
      : <>
          <b>{p.title}</b>
          <span className="about">
            {p.composer && <span>{p.composer}</span>}<span className="num">{mmss(p.seconds)}</span><Level n={p.level} />
            {searching && p.folder && <span className="where"><Icon name="folder" size={14} />{p.folder}</span>}
          </span>
        </>)
  }

  const hidden = folder === null && !searching ? model.core.hidden() : 0
  return (
    <main className={`library${wide ? ' wide' : ''}`}>
      <header>
        <h1>Staveflow</h1>
        {wide && <span className="faint">{count(pieces.length)}</span>}
        <span className="space" />
        <Action icon="piano" label={tr('Free play', '自由演奏')} text={width >= 440} onClick={() => model.openFree()} />
        <Action icon="note" label={tr('Sound', '音色')} text={wide} onClick={() => model.showSounds(true)} />
        <Action icon="import" label={tr('Import', '导入')} text={wide} onClick={() => model.pickFiles()} />
        <Action icon="globe" label={tr('中文', 'English')} text={wide} onClick={() => model.toggleLanguage()} />
      </header>
      <div className="tools">
        <label className="search">
          <Icon name="search" size={18} />
          <input ref={field} type="search" value={query} data-id="search" enterKeyHint="search" autoComplete="off"
            spellCheck={false} aria-label={tr('Search the library', '搜索曲库')}
            placeholder={tr('Title, composer or folder', '曲名、作曲或文件夹')}
            onChange={(e) => model.search(e.target.value)} />
          {query && (
            <button aria-label={tr('Clear', '清空')} onClick={() => model.search('')}><Icon name="close" size={16} /></button>
          )}
        </label>
        <Action icon="books" label={tr('Official library', '官方曲库')} text={wide} onClick={() => model.showOfficial(true)} />
        <Action icon="newFolder" label={tr('New folder', '新建文件夹')} text={wide} onClick={() => model.newFolder()} />
      </div>
      {folder !== null && !searching && (
        <div className="path">
          <button className="back" data-id="up" onClick={() => model.openFolder(null)}>
            <Icon name="back" />{tr('Library', '曲库')}
          </button>
          <h2>{folder}</h2>
          <button className="tool" aria-label={tr('Rename the folder', '文件夹改名')} title={tr('Rename', '改名')}
            onClick={() => model.edit({ folder: folders.indexOf(folder) })}><Icon name="pencil" size={18} /></button>
        </div>
      )}
      {wide && (
        <div className="columns" aria-hidden="true">
          <span>{tr('Title', '曲名')}</span><span>{tr('Composer', '作曲')}</span><span>{tr('Level', '难度')}</span>
          <span className="right">{tr('Length', '时长')}</span>
          <span className="right">{searching ? tr('Folder', '文件夹') : tr('Source', '来源')}</span>
        </div>
      )}
      <div className="scroll">
        <ul ref={list}>{rows.map((r, i) => ('folder' in r ? folderRow(r, i) : pieceRow(r, i)))}</ul>
        {!rows.length && (
          <p className="empty" role="status">{
            searching ? tr('Nothing found', '没有找到')
            : folder !== null ? tr('This folder is empty. Import scores here, or edit a piece to move it.',
              '文件夹是空的。可以在这里导入乐谱，或编辑一首乐曲把它移进来。')
            : tr('The library is empty.', '曲库是空的。')
          }</p>
        )}
        {hidden > 0 && (
          <p className="hint"><button className="bordered" onClick={() => model.restoreBuiltins()}>
            {tr(`Restore built-in pieces (${hidden})`, `恢复内置乐曲（${hidden} 首）`)}
          </button></p>
        )}
        {!searching && <p className="hint">{tr(
          'Import .mid, .musicxml, .xml or .mxl files, or drop them on this page. They are kept in this browser.',
          '可导入 .mid、.musicxml、.xml、.mxl 文件，也可以直接拖到页面上。导入的乐谱保存在这个浏览器里。')}</p>}
      </div>
    </main>
  )
}
