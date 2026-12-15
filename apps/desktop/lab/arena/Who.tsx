import { Model } from '@althar/ui/primitives'

import { hidden, type LabState, makerOf, type Side } from './state'
import { MODEL } from './takes'
import w from './Who.module.css'

/** A take's number, as it is called while the names are hidden, and always as its key: 1 on the left, 2 on the right. */
export const numberOf = (side: Side) => (side === 'one' ? '1' : '2')

/** Whose a take is: its number while the names are hidden, then its model. The name comes up as it is let out. */
export function Who({ s, side, strong = false }: { s: LabState; side: Side; strong?: boolean }) {
  const masked = hidden(s)
  return (
    <span className={w.who} data-masked={masked || undefined}>
      <span className={w.number} aria-hidden={!masked}>
        {numberOf(side)}
      </span>
      <span className={w.name} aria-hidden={masked}>
        <Model model={MODEL[makerOf(s, side)]} strong={strong} />
      </span>
    </span>
  )
}

/** How a take is said in a sentence or on a button: “1”, or “Opus 5.5”. */
export const said = (s: LabState, side: Side) => (hidden(s) ? numberOf(side) : MODEL[makerOf(s, side)].short)
