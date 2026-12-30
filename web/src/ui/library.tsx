import { useEffect, useRef } from 'react'
import type { Item } from '../engine/core'
import { mmss, tr } from '../lang'
import type { Model } from '../model'
import { Icon, type IconName } from './icons'

const Action = ({ icon, label, text, onClick }: { icon: IconName; label: string; text: boolean; onClick: () => void }) => (
  <button className="action" aria-label={label} title={text ? undefined : label} onClick={onClick}>
    <Icon name={icon} size={19} />{text && label}
  </button>
)

const Level = ({ n }: { n: number }) => n > 0
  ? <span className="level" role="img" aria-label={tr(`Level ${n} of 5`, `难度 ${n}，共 5 级`)}>
      {[1, 2, 3, 4, 5].map((i) => <i key={i} className={i <= n ? 'full' : ''} />)}
    </span>
  : <span className="level">—</span>

export const Library = ({ model, width }: { model: Model; width: number }) => {
  const { pieces, selected } = model.state
  const wide = width >= 700
  const list = useRef<HTMLUListElement>(null)
  useEffect(() => {
    const row = list.current?.children[selected]
    row?.scrollIntoView({ block: 'nearest' })
    // The arrow keys take the keyboard focus along
    if (list.current?.contains(document.activeElement)) row?.querySelector('button')?.focus()
  }, [selected])

  const row = (p: Item, i: number) => {
    const source = p.imported ? tr('Imported', '导入') : tr('Built-in', '内置')
    return (
      <li key={i} className={i === selected ? 'selected' : ''}>
        <button className="open" data-id={`piece-${i}`} aria-current={i === selected || undefined}
          onFocus={(e) => e.target.matches(':focus-visible') && model.select(i)} onClick={() => model.open(i)}>
          {wide
            ? <>
                <b>{p.title}</b><span>{p.composer}</span><Level n={p.level} />
                <span className="num right">{mmss(p.seconds)}</span><small className="right">{source}</small>
              </>
            : <>
                <b>{p.title}</b>
                <span className="about">
                  {p.composer && <span>{p.composer}</span>}<span className="num">{mmss(p.seconds)}</span><Level n={p.level} />
                </span>
              </>}
        </button>
        {p.imported && (
          <button className="delete" aria-label={tr(`Delete “${p.title}”`, `删除《${p.title}》`)} title={tr('Delete', '删除')}
            onClick={() => model.askDelete(i)}><Icon name="trash" size={18} /></button>
        )}
      </li>
    )
  }

  return (
    <main className={`library${wide ? ' wide' : ''}`}>
      <header>
        <h1>Staveflow</h1>
        {wide && <span className="faint">{tr(`${pieces.length} pieces`, `${pieces.length} 首`)}</span>}
        <span className="space" />
        <Action icon="piano" label={tr('Free play', '自由演奏')} text={width >= 440} onClick={() => model.openFree()} />
        <Action icon="note" label={tr('Sound', '音色')} text={wide} onClick={() => model.showSounds(true)} />
        <Action icon="import" label={tr('Import', '导入')} text={wide} onClick={() => model.pickFiles()} />
        <Action icon="globe" label={tr('中文', 'English')} text={wide} onClick={() => model.toggleLanguage()} />
      </header>
      {wide && (
        <div className="columns" aria-hidden="true">
          <span>{tr('Title', '曲名')}</span><span>{tr('Composer', '作曲')}</span><span>{tr('Level', '难度')}</span>
          <span className="right">{tr('Length', '时长')}</span><span className="right">{tr('Source', '来源')}</span>
        </div>
      )}
      <div className="scroll">
        <ul ref={list}>{pieces.map(row)}</ul>
        <p className="hint">{tr(
          'Import .mid, .musicxml, .xml or .mxl files, or drop them on this page. They are kept in this browser.',
          '可导入 .mid、.musicxml、.xml、.mxl 文件，也可以直接拖到页面上。导入的乐谱保存在这个浏览器里。')}</p>
      </div>
    </main>
  )
}
