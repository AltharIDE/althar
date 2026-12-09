import { useEffect, useMemo, useRef, type KeyboardEvent, type UIEvent } from 'react'

import { useControlled } from '../../lib/dom/controlled'
import { ActionButton } from '../../primitives/ActionButton/ActionButton'
import { CopyButton, type CopyButtonText } from '../../primitives/CopyButton/CopyButton'
import { Problem } from '../../primitives/Problem/Problem'
import { Segmented } from '../../primitives/Segmented/Segmented'
import { SidePanel, SidePanelBody, SidePanelTitle, sidePanelText, type SidePanelText } from '../../primitives/SidePanel/SidePanel'
import { Skeleton } from '../../primitives/Skeleton/Skeleton'
import type { CodeRead } from '../Code/code'
import { CodeLines } from '../Code/CodeLines'
import type { TableRef } from '../Shell/Shell'
import { columnsOf } from '../Table/columns'
import { Table } from '../Table/Table'
import s from './TablePanel.module.css'

/** A CSV or TSV in the side panel: as a table, its rows read as the person nears their end, or its source. */
export interface TablePanelText extends SidePanelText {
  open: string
  /** Its ways to show: as a table, or its source as written. */
  show: string
  table: string
  tableTip: string
  source: string
  sourceTip: string
  /** The key through them. */
  showKey: string
  /** How many rows it has past its head. */
  rows: (n: number) => string
  /** The rows it shows of more than it holds: the first so many of all of them. */
  held: (shown: number, total: number) => string
  /** A table with nothing in it. */
  empty: string
  /** Its source can't be read: too large to show as written, or gone. */
  unsourced: string
  copy?: Partial<CopyButtonText>
}

export const tablePanelText: TablePanelText = {
  ...sidePanelText,
  open: 'Open in editor',
  show: 'Show',
  table: 'Table',
  tableTip: 'As a table',
  source: 'Source',
  sourceTip: 'The file, as written',
  showKey: 'm',
  rows: (n) => (n === 1 ? '1 row' : `${n.toLocaleString('en')} rows`),
  held: (shown, total) => `The first ${shown.toLocaleString('en')} of ${total.toLocaleString('en')} rows show here.`,
  empty: 'Nothing in this file.',
  unsourced: 'This file can’t be shown as written here. Open it in your editor.',
}

export type TableWay = 'table' | 'source'

export interface TablePanelProps {
  /** Where it is, as the person reads it. */
  path: string
  /** Its rows as far as they are read; undefined while its first ones are. */
  table?: TableRef
  /** More rows than those read: with `onMore`, read as the person nears their end. */
  more?: boolean
  /** Reads the next rows: called as the rows read near their end, as long as there are more. */
  onMore?: () => void
  /** It couldn't be read as a table, in words: said in its place, over its source where that reads. */
  error?: string
  /** Its source, as written: undefined while it is read, null where it can't be (too large to show as written, or gone). */
  source?: CodeRead | null
  /** How it shows: as a table, or its source. Uncontrolled from `defaultWay` without it. */
  way?: TableWay
  defaultWay?: TableWay
  onWayChange?: (way: TableWay) => void
  onClose: () => void
  /** Open it in the editor. Without it, there is no such button. */
  onOpen?: () => void
  text?: Partial<TablePanelText>
}

/** How many of the first rows lay out its columns, which keep those widths as the rest come. */
const LAID_OUT_BY = 100

export function TablePanel({
  path,
  table,
  more = false,
  onMore,
  error,
  source,
  way: wayProp,
  defaultWay = 'table',
  onWayChange,
  onClose,
  onOpen,
  text,
}: TablePanelProps) {
  const t = { ...tablePanelText, ...text }
  const [chosen, setWay] = useControlled(wayProp, defaultWay, onWayChange)
  // One that doesn't read as a table is its source alone.
  const way = error === undefined ? chosen : 'source'
  const name = path.split('/').pop() ?? path
  const keys = (event: KeyboardEvent<HTMLElement>) => {
    if (error !== undefined || event.key !== t.showKey || event.metaKey || event.ctrlKey || event.altKey || event.defaultPrevented) return
    const target = event.target as HTMLElement
    if (target.isContentEditable || target.closest('input, textarea, select') !== null) return
    event.preventDefault()
    setWay(way === 'table' ? 'source' : 'table')
  }
  const shown = table !== undefined && table.head.length > 0 ? table : undefined
  const whole = source !== undefined && source !== null && !source.cut ? source.text : undefined
  return (
    <SidePanel
      label={name}
      onClose={onClose}
      onKeyDown={keys}
      text={t}
      headClassName={s.head}
      head={
        <>
          <SidePanelTitle>{name}</SidePanelTitle>
          <span className={s.path}>{path}</span>
          {error === undefined && shown?.total !== undefined && <span className={s.count}>{t.rows(shown.total)}</span>}
        </>
      }
      actions={
        <>
          {error === undefined && shown !== undefined && (
            <Segmented<TableWay>
              label={t.show}
              value={way}
              onChange={setWay}
              options={(['table', 'source'] as const).map((one) => ({
                value: one,
                label: t[one],
                tooltip: { label: one === 'table' ? t.tableTip : t.sourceTip, kbd: t.showKey },
              }))}
            />
          )}
          {way === 'source' && whole !== undefined && <CopyButton value={whole} text={t.copy} />}
          {onOpen && (
            <ActionButton icon="external" onClick={onOpen}>
              {t.open}
            </ActionButton>
          )}
        </>
      }
    >
      {way === 'source' ? (
        <SidePanelBody>
          {error !== undefined && (
            <Problem banner className={s.problem}>
              {error}
            </Problem>
          )}
          {source === undefined ? (
            <Reading />
          ) : source !== null ? (
            <CodeLines path={path} read={source} />
          ) : error === undefined ? (
            <p className={s.said}>{t.unsourced}</p>
          ) : null}
        </SidePanelBody>
      ) : shown === undefined ? (
        <SidePanelBody>{table === undefined ? <Reading /> : <p className={s.said}>{t.empty}</p>}</SidePanelBody>
      ) : (
        <SidePanelBody className={s.tableBody}>
          <Rows table={shown} more={more} onMore={onMore} label={name} />
          {!more && shown.total !== undefined && shown.rows.length < shown.total && (
            <p className={s.held}>{t.held(shown.rows.length, shown.total)}</p>
          )}
        </SidePanelBody>
      )}
    </SidePanel>
  )
}

/** Its lines' places, while they are read. */
function Reading() {
  return (
    <div className={s.reading} aria-busy="true">
      <Skeleton width="54%" height={14} />
      <Skeleton width="96%" />
      <Skeleton width="91%" />
      <Skeleton width="72%" />
    </div>
  )
}

/**
 * The table, scrolled both ways in the panel's body: its columns laid out by its first rows, so they keep their widths
 * as the rest come; the next rows read as the person comes within a screen of the end, or at once where the rows read
 * don't fill it.
 */
function Rows({ table, more, onMore, label }: { table: TableRef; more: boolean; onMore: (() => void) | undefined; label: string }) {
  const box = useRef<HTMLDivElement>(null)
  // The same widths while the rows read add none, so the rows already drawn aren't drawn again (the kit's Table's rows).
  const laid = columnsOf(table.head, table.rows.slice(0, LAID_OUT_BY))
  const widthsKey = laid.widths.join(',')
  const alignKey = laid.align.join(',')
  const widths = useMemo(() => widthsKey.split(',').map(Number), [widthsKey])
  const align = useMemo(() => alignKey.split(',').map((one) => (one === 'right' ? one : null)), [alignKey])
  const near = (el: HTMLElement) => el.scrollHeight - el.scrollTop - el.clientHeight < el.clientHeight
  useEffect(() => {
    const el = box.current
    if (el !== null && more && near(el)) onMore?.()
  }, [table.rows.length, more, onMore])
  const scrolled = (event: UIEvent<HTMLDivElement>) => {
    if (more && near(event.currentTarget)) onMore?.()
  }
  return (
    <Table
      ref={box}
      head={table.head}
      rows={table.rows}
      rowHeaders={false}
      widths={widths}
      align={align}
      fill
      onScroll={scrolled}
      className={s.table}
      text={{ label }}
    />
  )
}
