import type { OpenTable } from '@althar/documents'
import { type ReactNode, type UIEvent, useEffect, useMemo, useRef, useState } from 'react'

import { columnsOf } from '../../thread/Table/columns'
import { Table } from '../../thread/Table/Table'
import { Bar } from '../FileViewer/Bar'
import type { FileViewerText } from '../text'
import s from './Rows.module.css'

/** How many rows are read at a time, and how many of the first lay out the columns, which keep those widths. */
const PAGE = 200
const LAID_OUT_BY = 100
/** How many cells the page holds at once: past them, the file's own app has the rest. */
const HELD = 150_000

const near = (el: HTMLElement) => el.scrollHeight - el.scrollTop - el.clientHeight < el.clientHeight

/** A CSV or TSV as a table, its next rows read as the person nears the end of those there. */
export function RowsView({ table, name, before, text: t }: { table: OpenTable; name: string; before?: ReactNode; text: FileViewerText }) {
  const [rows, setRows] = useState<ReadonlyArray<ReadonlyArray<string>>>([])
  const box = useRef<HTMLDivElement>(null)
  const most = Math.min(table.total, Math.max(PAGE, Math.floor(HELD / Math.max(1, table.head.length))))
  const more = rows.length < most
  // How many the person has come to: the next are read until there are as many.
  const [wanted, setWanted] = useState(PAGE)
  const reading = more && rows.length < wanted
  const has = rows.length
  useEffect(() => {
    if (!reading) return undefined
    let gone = false
    table.next(PAGE).then(
      (next) => {
        if (gone) return
        setRows((was) => [...was, ...next])
        const el = box.current
        if (el !== null && near(el)) setWanted((was) => was + PAGE)
      },
      () => {},
    )
    return () => {
      gone = true
    }
  }, [table, reading, has])
  const laid = useMemo(() => columnsOf(table.head, rows.slice(0, LAID_OUT_BY)), [table, rows])
  return (
    <>
      <Bar
        start={
          <>
            {before}
            <span className={s.count}>{t.rows(table.total)}</span>
          </>
        }
      />
      {table.head.length === 0 ? (
        <p className={s.empty}>{t.empty}</p>
      ) : (
        <Table
          ref={box}
          head={table.head}
          rows={rows}
          rowHeaders={false}
          widths={laid.widths}
          align={laid.align}
          fill
          className={s.table}
          text={{ label: name }}
          onScroll={(event: UIEvent<HTMLDivElement>) => {
            if (more && near(event.currentTarget)) setWanted(has + PAGE)
          }}
        />
      )}
    </>
  )
}
