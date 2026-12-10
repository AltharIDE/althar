import { Icon } from '@althar/ui/foundations'

import { FEATURES, type FeatureId } from './features'
import { Head } from './Head'
import x from './Swaps.module.css'

/*
 * PROTOTYPE (heroLab), features, G, "Swaps": each feature by what it takes
 * off your hands: what you did before, quiet at the left, and what Althar
 * does, at the right, one short line each, for those coming from an agent in
 * a terminal.
 */

const SWAPS: readonly { was: string; is: FeatureId }[] = [
  { was: 'A terminal for each agent', is: 'together' },
  { was: 'Reading every diff yourself', is: 'review' },
  { was: 'Untangling conflicts by hand', is: 'conflicts' },
  { was: 'Waiting for your plan to reset', is: 'plans' },
  { was: 'Describing the page in words', is: 'browser' },
  { was: 'Setting each agent up again', is: 'setup' },
  { was: 'Remembering the chores', is: 'automations' },
  { was: 'Checking every project for questions', is: 'home' },
]

export function Swaps() {
  return (
    <section className={x.section} aria-labelledby="swaps-h">
      <Head id="swaps-h" over="What changes" title="Less of the busywork," beat="more of the work." />
      <ul className={x.swaps}>
        {SWAPS.map((s) => (
          <li key={s.is} className={x.swap}>
            <span className={x.was}>{s.was}</span>
            <span className={x.arrow} aria-hidden="true">
              →
            </span>
            <span className={x.is}>
              <Icon name={FEATURES[s.is].icon} size={16} className={x.icon} />
              {FEATURES[s.is].name}
            </span>
          </li>
        ))}
      </ul>
    </section>
  )
}
