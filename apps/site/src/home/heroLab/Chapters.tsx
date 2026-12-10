import type { CSSProperties } from 'react'

import p from './Pickers.module.css'

/*
 * PROTOTYPE (heroLab), a picker: chapters under the window, each its name and
 * a line, a hairline over each that fills as its chapter plays, and the next
 * comes by itself when it is full. Pressed, a chapter starts over.
 */

export interface Chapter<T extends string> {
  id: T
  name: string
  line: string
}

export function Chapters<T extends string>({
  items,
  on,
  turn,
  turning,
  length,
  onPick,
}: {
  items: readonly Chapter<T>[]
  on: T
  /** Which turn this is: the fill starts again with each. */
  turn: number
  /** Turning by itself: the fill runs; otherwise it stands full on the one shown. */
  turning: boolean
  /** How long the chapter shown stays, in ms. */
  length: number
  onPick: (id: T) => void
}) {
  return (
    <div className={p.chapters} role="group" aria-label="What the window shows">
      {items.map((x) => (
        <button key={x.id} type="button" className={p.chapter} aria-pressed={x.id === on} onClick={() => onPick(x.id)}>
          <span className={p.track} aria-hidden="true">
            {x.id === on && (
              <i key={`${turn}-${turning}`} data-turning={turning || undefined} style={{ '--length': `${length}ms` } as CSSProperties} />
            )}
          </span>
          <b>{x.name}</b>
          <span>{x.line}</span>
        </button>
      ))}
    </div>
  )
}
