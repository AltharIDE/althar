import { createContext, useContext, useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import { createPortal } from 'react-dom'

import { chord, keys, modKey } from '../../foundations/keys'
import { cx } from '../../lib/dom/cx'
import { IconButton } from '../../primitives/IconButton/IconButton'
import type { FileViewerText } from '../text'
import s from './Bar.module.css'

/** The place in the viewer's bar for what is shown: null until it is there, undefined where a view stands alone. */
const Place = createContext<HTMLElement | null | undefined>(undefined)

/**
 * The viewer's one bar, over whatever it shows: there before a file opens and as it is read again, so a press on what it
 * holds itself (`first`), or the focus there, isn't lost as that changes. With nothing in it, it takes no room.
 */
export function Barred({ first, children }: { first?: ReactNode; children: ReactNode }) {
  const [place, setPlace] = useState<HTMLElement | null>(null)
  return (
    <>
      <div className={s.bar}>
        {first}
        <div ref={setPlace} className={s.place} />
      </div>
      <Place value={place}>{children}</Place>
    </>
  )
}

/** What a view puts in the viewer's bar: where the person is in the file at its start, and how it shows at its end. */
export function Bar({ start, children }: { start?: ReactNode; children?: ReactNode }) {
  const place = useContext(Place)
  const parts = (
    <>
      <span className={s.start}>{start}</span>
      <span className={s.end}>{children}</span>
    </>
  )
  if (place === undefined) return <div className={s.bar}>{parts}</div>
  return place === null ? null : createPortal(parts, place)
}

/** The steps a zoom goes by, as a reader's own are. */
const STEPS = [0.25, 0.33, 0.5, 0.67, 0.75, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3, 4, 5]

export const zoomed = (scale: number, by: 1 | -1): number =>
  by === 1 ? (STEPS.find((step) => step > scale + 0.01) ?? scale) : (STEPS.findLast((step) => step < scale - 0.01) ?? scale)

/** How large it shows: nearer, further, and back to fitting the width. */
export function Zoom({
  scale,
  onZoom,
  onFit,
  fitted,
  text: t,
}: {
  scale: number
  onZoom: (scale: number) => void
  onFit?: () => void
  fitted?: boolean
  text: FileViewerText
}) {
  const percent = `${Math.round(scale * 100)}%`
  return (
    <span className={s.group}>
      <IconButton
        icon="zoomOut"
        size="small"
        label={t.zoomOut}
        tooltip="below"
        disabled={zoomed(scale, -1) === scale}
        onClick={() => onZoom(zoomed(scale, -1))}
      />
      {onFit === undefined ? (
        <span className={s.percent}>{percent}</span>
      ) : (
        <button
          type="button"
          className={cx(s.percent, s.fit)}
          aria-label={`${t.fit}, ${percent}`}
          aria-pressed={fitted === true}
          onClick={onFit}
        >
          {percent}
        </button>
      )}
      <IconButton
        icon="zoomIn"
        size="small"
        label={t.zoomIn}
        tooltip="below"
        disabled={zoomed(scale, 1) === scale}
        onClick={() => onZoom(zoomed(scale, 1))}
      />
    </span>
  )
}

/** What a search has found so far, as its bar says it. */
export interface Finding {
  readonly words: string
  /** Which match it is on, from 0. */
  readonly at: number
  readonly count: number
  /** It is still looking. */
  readonly looking: boolean
  /** There are more than it keeps. */
  readonly more: boolean
}

export const NOT_FINDING: Finding = { words: '', at: 0, count: 0, looking: false, more: false }

/** The bar's own find: a button that opens into a field, what it found, and the steps through it. */
export function Find({
  open,
  finding,
  onOpen,
  onWords,
  onStep,
  onClose,
  text: t,
}: {
  open: boolean
  finding: Finding
  onOpen: () => void
  onWords: (words: string) => void
  onStep: (by: 1 | -1) => void
  onClose: () => void
  text: FileViewerText
}) {
  const field = useRef<HTMLInputElement>(null)
  useEffect(() => {
    if (open) field.current?.select()
  }, [open])
  if (!open)
    return <IconButton icon="search" size="small" label={t.find} kbd={modKey('F')} tooltip="below" tooltipAlign="end" onClick={onOpen} />
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.nativeEvent.isComposing) return
    if (event.key === 'Escape') {
      event.preventDefault()
      onClose()
    } else if (event.key === 'Enter') {
      event.preventDefault()
      onStep(event.shiftKey ? -1 : 1)
    }
  }
  const { words, at, count, looking, more } = finding
  const said = words.trim() === '' ? '' : count > 0 ? t.found(at + 1, count, looking || more) : looking ? t.looking : t.none
  return (
    <span className={s.find} role="search" aria-label={t.findLabel}>
      <input
        ref={field}
        autoFocus
        className={s.field}
        value={words}
        placeholder={t.find}
        aria-label={t.findLabel}
        spellCheck={false}
        onChange={(event) => onWords(event.target.value)}
        onKeyDown={onKeyDown}
      />
      <span className={s.count} aria-live="polite">
        {said}
      </span>
      <IconButton
        icon="up"
        size="small"
        label={t.previous}
        kbd={chord(keys.shift, keys.enter)}
        tooltip="below"
        disabled={count === 0}
        onClick={() => onStep(-1)}
      />
      <IconButton
        icon="down"
        size="small"
        label={t.next}
        kbd={keys.enter}
        tooltip="below"
        disabled={count === 0}
        onClick={() => onStep(1)}
      />
      <IconButton icon="close" size="small" label={t.closeFind} kbd="Esc" tooltip="below" tooltipAlign="end" onClick={onClose} />
    </span>
  )
}
