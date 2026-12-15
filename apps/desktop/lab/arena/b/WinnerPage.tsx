import { Button } from '@althar/ui/primitives'

import { Design } from '../Design'
import { chosenOf, lab, makerOf, other, useLab } from '../state'
import { pageOf } from '../takes'
import { Who } from '../Who'
import b from './WinnerPage.module.css'

/*
 * After the pick (B) the artifact is an ordinary one, its chat going on with
 * the model chosen. The other take stays on it, small, at the corner: pressed,
 * the two change places, and it can be taken up instead.
 */
export function WinnerPage({ version }: { version: number }) {
  const s = useLab()
  const won = chosenOf(s)
  const lost = other(won)
  const large = s.peek ? lost : won
  const small = s.peek ? won : lost
  const versionOf = (side: typeof won) => (side === won ? version : 2)
  return (
    <div className={b.ground}>
      <div className={b.page}>
        <Design key={large} src={pageOf(makerOf(s, large), versionOf(large))} title="Gift a class" />
      </div>
      <div className={b.aside}>
        {s.peek && (
          <Button size="small" onClick={() => lab.set({ m: 3, chosen: lost, peek: false })}>
            Go on with this one
          </Button>
        )}
        <button
          type="button"
          className={b.other}
          aria-label="Show the other take"
          aria-pressed={s.peek}
          onClick={() => lab.set({ peek: !s.peek })}
        >
          <span className={b.well}>
            <Design key={small} src={pageOf(makerOf(s, small), versionOf(small))} title="The other take" fit="screen" still />
          </span>
          <span className={b.name}>
            <Who s={s} side={small} />
          </span>
        </button>
      </div>
    </div>
  )
}
