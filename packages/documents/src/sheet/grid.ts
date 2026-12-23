// Adapted from T3 Code (MIT): credits/t3code.txt.
import {
  cellAtPoint,
  extendTo,
  hyperlinkAtCell,
  normalizeRange,
  parseHyperlinkLocation,
  safeExternalHyperlink,
  selectionKeyReducer,
  type CellAddr,
  type CellRange,
  type Selection,
} from '@betteroffice/xlsx/headless'

import { externalUrl } from '../office/links'
import { SupersededError, WorkerClosedError } from '../worker/rpc'
import { columnName, contains, coverMerges, extendSelection, lastCell, selectCell, settleMerges, skipHidden } from './cells'
import { headerHeight, paintCells, paintHeaders, paintSelection, shiftGrid, type Painted } from './paint'
import type { SheetFrameRequest, SheetLayout } from './protocol'
import type { SheetWork } from './sheet'
import { bufferedViewport, cachedViewport, retainCachedViewport } from './viewport'

/*
 * One sheet's grid, on a canvas in a box that scrolls: its headers, its cells as the worker draws them, and what is
 * selected. It owns the box's scrolling, pointer and keys, and tells the viewer what it has to say of them.
 */

export interface GridParts {
  /** The box that scrolls. */
  readonly root: HTMLElement
  /** As large as the whole sheet, in it. */
  readonly space: HTMLElement
  readonly canvas: HTMLCanvasElement
}

/** The cell the person is on, as the viewer says it. */
export interface GridCell {
  /** Its name, or the range's: B4, or B4:D9. */
  readonly name: string
  readonly row: number
  readonly col: number
}

export interface GridEvents {
  readonly onCell: (cell: GridCell) => void
  /** The cells about the one it is on, for a screen reader. */
  readonly onNear: (cells: ReadonlyArray<{ readonly row: number; readonly col: number; readonly text: string }>) => void
  readonly onLink: (url: string) => void
  /** A link to another sheet of it, by its name. */
  readonly onSheet: (name: string, cell: CellAddr) => void
  /** Text to put on the clipboard. */
  readonly onCopy: (text: string) => void
  /** What was asked didn't happen. */
  readonly onTrouble: (trouble: 'undrawn' | 'uncopied' | 'too-many') => void
}

export interface Grid {
  readonly select: (cell: CellAddr) => void
  readonly zoom: (factor: number) => void
  readonly close: () => void
}

/** The most cells copied at once. */
const COPIED = 200_000

export const mountGrid = (
  parts: GridParts,
  work: SheetWork,
  layout: SheetLayout,
  events: GridEvents,
  start?: CellAddr,
  scale = 1,
): Grid => {
  const { root, space, canvas } = parts
  const closed = new AbortController()
  const { info } = layout
  const sheet = info.activeSheet
  const frozen = { rows: info.frozenRows, cols: info.frozenCols }
  // Wide enough for the last row's number.
  const headers = { width: 52, height: headerHeight }
  const context = canvas.getContext('2d')
  let zoom = scale
  let painted: Painted | undefined
  let grid: ReturnType<typeof shiftGrid> | undefined
  let raf = 0
  let requested = ''
  let sent = 0
  let received = 0
  let drag = false
  let header: 'row' | 'column' | 'all' | undefined
  let pressed: CellAddr | undefined
  let end: { readonly x: number; readonly y: number } | undefined
  let left = info.initialScrollX
  let top = info.initialScrollY
  let drawn = { x: left, y: top }
  let reachX = 0
  let reachY = 0
  let revealed = 0
  let near = 0

  const at = (cell: CellAddr) => selectCell(cell, layout.merges, layout.hidden)
  let selection: Selection = at(start ?? { row: 0, col: 0 })
  const range = (): CellRange => coverMerges(normalizeRange(selection), layout.merges)
  const extend = (from: Selection, cell: CellAddr) => extendSelection(from, cell, layout.merges)
  const visible = () => ({ width: root.clientWidth / zoom, height: root.clientHeight / zoom })

  const schedule = () => {
    if (raf !== 0 || closed.signal.aborted) return
    raf = requestAnimationFrame(() => {
      raf = 0
      paint()
    })
  }

  // As large as what is in it and a screen more, and as the person has been, never past the last cell.
  const resizeArea = () => {
    const box = visible()
    const width = Math.min(
      (end?.x ?? Infinity) + (painted?.frame.frozen.width ?? 0),
      Math.max(info.contentWidth, layout.chartWidth, reachX, left + box.width) + box.width,
    )
    const height = Math.min(
      (end?.y ?? Infinity) + (painted?.frame.frozen.height ?? 0),
      Math.max(info.contentHeight, layout.chartHeight, reachY, top + box.height) + box.height,
    )
    space.style.width = `${(headers.width + width) * zoom}px`
    space.style.height = `${(headers.height + height) * zoom}px`
  }

  const ask = (input: SheetFrameRequest) => {
    const key = JSON.stringify(input)
    if (key === requested) return
    requested = key
    sent += 1
    const order = sent
    work.frame(input).then(
      (reply) => {
        if (order < received || closed.signal.aborted) return reply?.bitmap.close()
        received = order
        if (reply === undefined) {
          if (requested === key) requested = ''
          return events.onTrouble('undrawn')
        }
        const box = visible()
        const current = {
          x: root.scrollLeft / zoom,
          y: root.scrollTop / zoom,
          width: box.width - headers.width,
          height: box.height - headers.height,
        }
        // The one drawn covers the screen and the one that came doesn't: the person has scrolled back since.
        if (
          painted !== undefined &&
          painted.request.ratio === input.ratio &&
          retainCachedViewport(painted.frame.viewport, reply.viewport, current)
        ) {
          reply.bitmap.close()
          if (requested === key) requested = JSON.stringify(painted.request)
          return
        }
        painted?.frame.bitmap.close()
        painted = { request: input, frame: reply }
        end = reply.end
        schedule()
      },
      (error: unknown) => {
        if (error instanceof SupersededError || error instanceof WorkerClosedError || closed.signal.aborted) return
        if (requested === key) requested = ''
        events.onTrouble('undrawn')
      },
    )
  }

  const paint = () => {
    if (context === null) return
    const screen = window.devicePixelRatio || 1
    const ratio = screen * zoom
    const { width, height } = visible()
    const size = { width: width - headers.width, height: height - headers.height }
    if (size.width <= 0 || size.height <= 0) return
    left = root.scrollLeft / zoom
    top = root.scrollTop / zoom
    resizeArea()
    const viewport = { x: left, y: top, ...size }
    drawn = painted === undefined ? viewport : cachedViewport(painted.frame.viewport, viewport)
    const stale =
      painted === undefined ||
      requested === '' ||
      drawn.x !== left ||
      drawn.y !== top ||
      painted.request.width !== size.width ||
      painted.request.height !== size.height ||
      painted.request.ratio !== ratio
    if (stale) ask({ sheet, x: left, y: top, ...size, ratio, offset: { x: 0, y: 0 }, wider: bufferedViewport(viewport) })
    const across = Math.round(root.clientWidth * screen)
    const down = Math.round(root.clientHeight * screen)
    if (canvas.width !== across || canvas.height !== down) {
      canvas.width = across
      canvas.height = down
      canvas.style.width = `${root.clientWidth}px`
      canvas.style.height = `${root.clientHeight}px`
    }
    if (painted === undefined) {
      context.fillStyle = '#fff'
      context.fillRect(0, 0, canvas.width, canvas.height)
      return
    }
    paintCells(context, painted, { ratio, headers, ...drawn, ...size })
    grid =
      painted.frame.grid &&
      shiftGrid(painted.frame.grid, frozen, painted.frame.frozen, {
        x: painted.frame.viewport.x - drawn.x,
        y: painted.frame.viewport.y - drawn.y,
      })
    if (grid === undefined) return
    const { anchor } = selection
    paintSelection(context, {
      grid,
      ratio,
      headers,
      ...size,
      range: range(),
      active: coverMerges({ top: anchor.row, left: anchor.col, bottom: anchor.row, right: anchor.col }, layout.merges),
    })
    paintHeaders(context, { grid, ratio, headers, width, height, selected: range() })
  }

  const nameOf = (cell: CellAddr) => `${columnName(cell.col)}${cell.row + 1}`
  const say = () => {
    const { focus } = selection
    const chosen = range()
    const first = nameOf({ row: chosen.top, col: chosen.left })
    const merged = layout.merges.some(
      (one) => one.top === chosen.top && one.left === chosen.left && one.bottom === chosen.bottom && one.right === chosen.right,
    )
    const single = merged || (chosen.top === chosen.bottom && chosen.left === chosen.right)
    events.onCell({
      name: single ? first : `${first}:${nameOf({ row: chosen.bottom, col: chosen.right })}`,
      row: focus.row,
      col: focus.col,
    })
    const from = { row: Math.max(0, focus.row - 5), col: Math.max(0, focus.col - 3) }
    const about = {
      top: from.row,
      left: from.col,
      bottom: Math.min(lastCell.row, from.row + 10),
      right: Math.min(lastCell.col, from.col + 6),
    }
    near += 1
    const asked = near
    work.cells(sheet, about).then(
      (rows) => {
        if (asked !== near || closed.signal.aborted) return
        events.onNear(rows.flatMap((row, down) => row.map((text, across) => ({ row: from.row + down, col: from.col + across, text }))))
      },
      () => {},
    )
  }
  const select = (next: Selection) => {
    // A newer choice takes the place of a jump still waiting to know where its cell is.
    revealed += 1
    selection = next
    say()
    schedule()
  }

  /** Scrolls the cell it is on into sight. */
  const reveal = () => {
    const cell = selection.focus
    revealed += 1
    const asked = revealed
    work.position(sheet, cell).then(
      (position) => {
        if (position === undefined || asked !== revealed || closed.signal.aborted) return
        const panes = painted?.frame.frozen ?? { width: 0, height: 0 }
        const box = visible()
        const place = (from: number, to: number, current: number, room: number) =>
          from < current ? from : to > current + room ? to - room : current
        const x =
          cell.col < info.frozenCols ? left : place(position.start.x, position.next.x, left, box.width - headers.width - panes.width)
        const y =
          cell.row < info.frozenRows ? top : place(position.start.y, position.next.y, top, box.height - headers.height - panes.height)
        reachX = Math.max(reachX, x + box.width)
        reachY = Math.max(reachY, y + box.height)
        resizeArea()
        root.scrollTo({ left: Math.max(0, x) * zoom, top: Math.max(0, y) * zoom })
        schedule()
      },
      () => {},
    )
  }

  const hit = (event: PointerEvent) => {
    if (grid === undefined) return undefined
    const rect = root.getBoundingClientRect()
    const x = (event.clientX - rect.left) / zoom - headers.width
    const y = (event.clientY - rect.top) / zoom - headers.height
    const box = visible()
    const cell = cellAtPoint(
      grid,
      Math.max(0, Math.min(x, box.width - headers.width - 1)),
      Math.max(0, Math.min(y, box.height - headers.height - 1)),
    )
    return cell ? { cell, x, y } : undefined
  }

  const follow = (cell: CellAddr) => {
    const merge = layout.merges.find((one) => contains(one, cell))
    const on = merge === undefined ? cell : { row: merge.top, col: merge.left }
    const links = painted?.frame.hyperlinks ?? []
    const link = hyperlinkAtCell({ width: 0, height: 0, commands: [], hyperlinks: [...links] }, on.row, on.col)
    if (!link) return
    const url = safeExternalHyperlink(link)
    const safe = url ? externalUrl(url) : undefined
    if (safe !== undefined) return events.onLink(safe)
    const here = info.sheetNames[sheet] ?? ''
    const inside = link.location ? parseHyperlinkLocation(link.location, here) : undefined
    if (!inside) return
    if (inside.sheetName.toLowerCase() !== here.toLowerCase()) return events.onSheet(inside.sheetName, { row: inside.row, col: inside.col })
    select(at({ row: inside.row, col: inside.col }))
    reveal()
  }

  const down = (event: PointerEvent) => {
    if (event.button !== 0) return
    const rect = root.getBoundingClientRect()
    // A press on a scroll bar is the scroll bar's.
    if (event.clientX >= rect.left + root.clientWidth || event.clientY >= rect.top + root.clientHeight) return
    const found = hit(event)
    if (found === undefined) return
    root.focus({ preventScroll: true })
    root.setPointerCapture(event.pointerId)
    drag = true
    header = found.x < 0 ? (found.y < 0 ? 'all' : 'row') : found.y < 0 ? 'column' : undefined
    pressed = header !== undefined || event.shiftKey ? undefined : found.cell
    if (header === 'all') select({ anchor: { row: lastCell.row, col: lastCell.col }, focus: { row: 0, col: 0 } })
    else if (header === 'row') select({ anchor: { row: found.cell.row, col: lastCell.col }, focus: { row: found.cell.row, col: 0 } })
    else if (header === 'column') select({ anchor: { row: lastCell.row, col: found.cell.col }, focus: { row: 0, col: found.cell.col } })
    else select(event.shiftKey ? extend(selection, found.cell) : at(found.cell))
  }
  const move = (event: PointerEvent) => {
    if (!drag || header === 'all') return
    const found = hit(event)
    if (found === undefined) return
    const cell = { row: header === 'column' ? 0 : found.cell.row, col: header === 'row' ? 0 : found.cell.col }
    select((header === undefined ? extend : extendTo)(selection, cell))
  }
  const up = (event: PointerEvent) => {
    drag = false
    const from = pressed
    pressed = undefined
    const found = hit(event)
    if (found === undefined || from === undefined || found.cell.row !== from.row || found.cell.col !== from.col) return
    follow(found.cell)
  }
  const cancel = () => {
    drag = false
    pressed = undefined
  }

  const copy = () => {
    const chosen = range()
    // Whole rows and columns are copied as far as anything is in them.
    const clipped = {
      ...chosen,
      bottom: Math.min(chosen.bottom, Math.max(chosen.top, layout.used?.bottom ?? 0)),
      right: Math.min(chosen.right, Math.max(chosen.left, layout.used?.right ?? 0)),
    }
    if ((clipped.bottom - clipped.top + 1) * (clipped.right - clipped.left + 1) > COPIED) return events.onTrouble('too-many')
    work.copy(sheet, clipped).then(
      (text) => (text === undefined ? events.onTrouble('uncopied') : events.onCopy(text)),
      () => {
        if (!closed.signal.aborted) events.onTrouble('uncopied')
      },
    )
  }
  const key = (event: KeyboardEvent) => {
    if (event.key === 'Tab' || event.altKey || event.isComposing) return
    const command = event.ctrlKey || event.metaKey
    if (command && !event.shiftKey && event.key.toLowerCase() === 'c') {
      event.preventDefault()
      return copy()
    }
    const action = selectionKeyReducer(selection, event, {
      rows: Math.max((layout.used?.bottom ?? 0) + 1, selection.focus.row + 1),
      cols: Math.max((layout.used?.right ?? 0) + 1, selection.focus.col + 1),
      rowsPerPage: Math.max(1, Math.floor((visible().height - headerHeight) / 20)),
    })
    if (action.type !== 'move') return
    event.preventDefault()
    select(
      skipHidden(
        selection.focus,
        settleMerges(selection, action.selection, layout.merges, layout.hidden, !command),
        layout.hidden,
        layout.merges,
      ),
    )
    reveal()
  }

  const heard = { signal: closed.signal }
  root.addEventListener('scroll', schedule, heard)
  root.addEventListener('keydown', key, heard)
  root.addEventListener('pointerdown', down, heard)
  root.addEventListener('pointermove', move, heard)
  root.addEventListener('pointerup', up, heard)
  root.addEventListener('pointercancel', cancel, heard)
  root.addEventListener('lostpointercapture', cancel, heard)
  window.addEventListener('resize', schedule, heard)
  const sized = new ResizeObserver(schedule)
  sized.observe(root)
  resizeArea()
  root.scrollTo({ left: left * zoom, top: top * zoom })
  if (start !== undefined) reveal()
  say()
  schedule()

  return {
    select: (cell) => {
      select(at(cell))
      reveal()
    },
    zoom: (factor) => {
      if (factor === zoom) return
      const from = { x: root.scrollLeft / zoom, y: root.scrollTop / zoom }
      zoom = factor
      resizeArea()
      root.scrollTo({ left: from.x * zoom, top: from.y * zoom })
      schedule()
    },
    close: () => {
      closed.abort()
      cancelAnimationFrame(raf)
      sized.disconnect()
      painted?.frame.bitmap.close()
    },
  }
}
