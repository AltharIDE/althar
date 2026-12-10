import { Fragment } from 'react'

import p from './Pickers.module.css'

/*
 * PROTOTYPE (heroLab), a picker: no control at all, a sentence. "Built for
 * designers, engineers and design engineers.", each of the three a word you
 * can press, the one chosen in ink, and a line under it saying what the
 * window shows for them.
 */

export interface Role<T extends string> {
  id: T
  /** As the sentence says it. */
  name: string
  line: string
}

export function Roles<T extends string>({ items, on, onPick }: { items: readonly Role<T>[]; on: T; onPick: (id: T) => void }) {
  const shown = items.find((x) => x.id === on)
  return (
    <div className={p.roles}>
      <p className={p.sentence}>
        Built for{' '}
        {items.map((x, i) => (
          <Fragment key={x.id}>
            <button type="button" className={p.role} aria-pressed={x.id === on} onClick={() => onPick(x.id)}>
              {x.name}
            </button>
            {i < items.length - 2 ? ', ' : i === items.length - 2 ? ' and ' : '.'}
          </Fragment>
        ))}
      </p>
      <p className={p.roleLine} aria-live="polite">
        {shown?.line}
      </p>
    </div>
  )
}
