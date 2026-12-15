import type { Grid, GridCell, SheetLayout, Workbook } from '@althar/documents'
import { type KeyboardEvent, type ReactNode, useCallback, useEffect, useRef, useState } from 'react'

import { VisuallyHidden } from '../../primitives/VisuallyHidden/VisuallyHidden'
import { Bar, Find, type Finding, NOT_FINDING, Zoom } from '../FileViewer/Bar'
import { useFindKey } from '../FileViewer/findKey'
import type { FileViewerText } from '../text'
import s from './Sheet.module.css'

type Found = Awaited<ReturnType<Workbook['find']>>
type CellAt = { readonly row: number; readonly col: number }
type Near = ReadonlyArray<CellAt & { readonly text: string }>

interface Shown {
  readonly sheet: number
  readonly layout: SheetLayout
  readonly start?: CellAt | undefined
}

const SEARCH_PAUSE = 200

/** A workbook: a tab for each sheet under its grid, and the cell the person is on, whole, in its bar. */
export function SheetView({
  workbook,
  onLink,
  before,
  text: t,
}: {
  workbook: Workbook
  onLink: (url: string) => void
  before?: ReactNode
  text: FileViewerText
}) {
  const root = useRef<HTMLDivElement>(null)
  const space = useRef<HTMLDivElement>(null)
  const canvas = useRef<HTMLCanvasElement>(null)
  const grid = useRef<Grid | null>(null)
  // The tab pressed shows as chosen at once, and its cells follow as they are laid out.
  const [chosen, setChosen] = useState(workbook.first?.sheet ?? 0)
  const [shown, setShown] = useState<Shown | null>(workbook.first)
  const [zoom, setZoom] = useState(1)
  const [cell, setCell] = useState<GridCell | null>(null)
  const [near, setNear] = useState<Near>([])
  const [trouble, setTrouble] = useState<string | null>(null)
  const size = useRef(zoom)
  const asked = useRef(0)

  const go = useCallback(
    (sheet: number, start?: CellAt) => {
      setChosen(sheet)
      setTrouble(null)
      asked.current += 1
      const order = asked.current
      workbook.show(sheet).then(
        (layout) => {
          if (order === asked.current) setShown({ sheet, layout, start })
        },
        () => {
          if (order === asked.current) setTrouble(t.trouble.damaged)
        },
      )
    },
    [workbook, t],
  )

  useEffect(() => {
    if (root.current === null || space.current === null || canvas.current === null || shown === null) return undefined
    const mounted = workbook.mount(
      { root: root.current, space: space.current, canvas: canvas.current },
      shown.layout,
      {
        onCell: (at) => {
          setCell(at)
          setTrouble(null)
        },
        onNear: setNear,
        onLink,
        onSheet: (name, at) => {
          const tab = workbook.tabs.find((one) => one.name.toLowerCase() === name.toLowerCase())
          if (tab !== undefined) go(tab.index, at)
        },
        onCopy: (copied) => void navigator.clipboard.writeText(copied).catch(() => setTrouble(t.uncopied)),
        onTrouble: (what) => setTrouble(what === 'too-many' ? t.tooMany : what === 'uncopied' ? t.uncopied : t.undrawn),
      },
      shown.start,
      size.current,
    )
    grid.current = mounted
    return () => {
      grid.current = null
      mounted.close()
    }
  }, [workbook, shown, go, onLink, t])
  useEffect(() => {
    size.current = zoom
    grid.current?.zoom(zoom)
  }, [zoom])

  const [finding, setFinding] = useState(false)
  const [words, setWords] = useState('')
  const [found, setFound] = useState<(Found & { readonly at: number }) | null>(null)
  const open = useCallback(() => setFinding(true), [])
  useFindKey(root, open)
  const onSheet = shown?.sheet
  const reach = useCallback(
    (one: Found['found'][number] | undefined) => {
      if (one === undefined) return
      if (one.sheet === onSheet) grid.current?.select(one.cell)
      else go(one.sheet, one.cell)
    },
    [onSheet, go],
  )
  const reached = useRef(reach)
  useEffect(() => {
    reached.current = reach
  })
  useEffect(() => {
    if (words.trim() === '') return undefined
    let gone = false
    const wait = setTimeout(() => {
      workbook.find(words).then(
        (result) => {
          if (gone) return
          setFound({ ...result, at: 0 })
          reached.current(result.found[0])
        },
        () => {
          if (!gone) setFound({ found: [], more: false, at: 0 })
        },
      )
    }, SEARCH_PAUSE)
    return () => {
      gone = true
      clearTimeout(wait)
    }
  }, [workbook, words])
  const said: Finding =
    words.trim() === ''
      ? { ...NOT_FINDING, words }
      : { words, at: found?.at ?? 0, count: found?.found.length ?? 0, looking: found === null, more: found?.more ?? false }
  const step = (by: 1 | -1) => {
    if (found === null || found.found.length === 0) return
    const at = (found.at + by + found.found.length) % found.found.length
    setFound({ ...found, at })
    reach(found.found[at])
  }

  const onTabs = (event: KeyboardEvent<HTMLDivElement>) => {
    const tabs = workbook.tabs
    const at = tabs.findIndex((tab) => tab.index === chosen)
    const next =
      event.key === 'ArrowRight'
        ? (at + 1) % tabs.length
        : event.key === 'ArrowLeft'
          ? (at + tabs.length - 1) % tabs.length
          : event.key === 'Home'
            ? 0
            : event.key === 'End'
              ? tabs.length - 1
              : -1
    const tab = tabs[next]
    if (tab === undefined) return
    event.preventDefault()
    go(tab.index)
    event.currentTarget.querySelectorAll<HTMLButtonElement>('[role="tab"]')[next]?.focus()
  }

  const on = cell === null ? undefined : near.find((one) => one.row === cell.row && one.col === cell.col)
  const rows = [...new Set(near.map((one) => one.row))]
  return (
    <>
      <Bar
        start={
          <>
            {before}
            <span className={s.name} aria-label={t.cell}>
              {cell?.name ?? ''}
            </span>
            <span className={s.value} title={on?.text}>
              {on?.text ?? ''}
            </span>
          </>
        }
      >
        <Zoom scale={zoom} onZoom={setZoom} onFit={() => setZoom(1)} fitted={zoom === 1} text={t} />
        <Find
          open={finding}
          finding={said}
          onOpen={open}
          onWords={(next) => {
            setWords(next)
            setFound(null)
          }}
          onStep={step}
          onClose={() => {
            setFinding(false)
            root.current?.focus({ preventScroll: true })
          }}
          text={t}
        />
      </Bar>
      {workbook.first === null ? (
        <p className={s.none}>{t.noSheets}</p>
      ) : (
        <div className={s.sheet}>
          <div
            ref={root}
            className={s.grid}
            dir="ltr"
            tabIndex={0}
            role="grid"
            aria-label={workbook.tabs.find((tab) => tab.index === chosen)?.name}
            aria-readonly="true"
            aria-multiselectable="true"
            aria-activedescendant={cell === null ? undefined : `cell-${cell.row}-${cell.col}`}
          >
            <div ref={space} className={s.space} aria-hidden="true" />
            <div className={s.pinned} aria-hidden="true">
              <canvas ref={canvas} className={s.cells} />
            </div>
            <VisuallyHidden>
              {rows.map((row) => (
                <span key={row} role="row" aria-rowindex={row + 1}>
                  {near
                    .filter((one) => one.row === row)
                    .map((one) => (
                      <span key={one.col} role="gridcell" id={`cell-${one.row}-${one.col}`} aria-colindex={one.col + 1}>
                        {one.text}
                      </span>
                    ))}
                </span>
              ))}
            </VisuallyHidden>
          </div>
          {trouble !== null && (
            <p className={s.trouble} role="status">
              {trouble}
            </p>
          )}
        </div>
      )}
      {workbook.tabs.length > 0 && (
        <div className={s.tabs} role="tablist" aria-label={t.sheets} onKeyDown={onTabs}>
          {workbook.tabs.map((tab) => (
            <button
              key={tab.index}
              type="button"
              role="tab"
              className={s.tab}
              aria-selected={tab.index === chosen}
              tabIndex={tab.index === chosen ? 0 : -1}
              onClick={() => go(tab.index)}
            >
              {tab.name}
            </button>
          ))}
        </div>
      )}
    </>
  )
}
