import { BrandMark } from '@althar/ui/foundations'
import { Tooltip } from '@althar/ui/primitives'

import type { Maker } from '../state'
import { MODEL } from '../takes'
import a from './TwoTakes.module.css'

/** The rounds before this one, in Kiln: what was drawn, and whose was chosen over whose. */
export const ROUNDS: ReadonlyArray<{ readonly what: string; readonly won: Maker; readonly lost: Maker }> = [
  { what: 'Class calendar', won: 'opus', lost: 'sol' },
  { what: 'Studio map', won: 'sol', lost: 'opus' },
  { what: 'Glaze guide', won: 'opus', lost: 'sol' },
  { what: 'Booking page', won: 'opus', lost: 'sol' },
]

export const wins = (maker: Maker, winner: Maker) => ROUNDS.filter((one) => one.won === maker).length + (winner === maker ? 1 : 0)

/** Every round so far in the project, this one last: whose was chosen each time, as marks in a row, and how often this one's has been. */
export function Record({ winner, loser }: { winner: Maker; loser: Maker }) {
  const all = [...ROUNDS, { what: 'Gift a class', won: winner, lost: loser }]
  return (
    <div className={a.record}>
      <span className={a.marks}>
        {all.map((one, at) => (
          <Tooltip key={one.what} label={`${one.what}: ${MODEL[one.won].short} over ${MODEL[one.lost].short}`}>
            <span className={a.mark} data-now={at === all.length - 1 || undefined} tabIndex={0}>
              <BrandMark brand={MODEL[one.won].mark!} size={13} />
            </span>
          </Tooltip>
        ))}
      </span>
      <span>
        {MODEL[winner].short} chosen {wins(winner, winner)} times of {all.length} in kiln
      </span>
    </div>
  )
}
