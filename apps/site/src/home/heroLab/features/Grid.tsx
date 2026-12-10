import { Icon } from '@althar/ui/foundations'

import { FEATURES, type FeatureId } from './features'
import x from './Grid.module.css'
import { Head } from './Head'

/*
 * PROTOTYPE (heroLab), features, A, "Grid": twelve features, four to a row,
 * each its icon, its name and one short line, to read down or across at a
 * glance.
 */

const SHOWN: readonly FeatureId[] = [
  'together',
  'any',
  'plan',
  'review',
  'findings',
  'conflicts',
  'queue',
  'plans',
  'canvas',
  'browser',
  'automations',
  'home',
]

export function Grid() {
  return (
    <section className={x.section} aria-labelledby="grid-h">
      <Head id="grid-h" over="Features" title="Everything around the work," beat="looked after." />
      <ul className={x.grid}>
        {SHOWN.map((id) => {
          const f = FEATURES[id]
          return (
            <li key={id} className={x.cell}>
              <span className={x.icon}>
                <Icon name={f.icon} size={18} />
              </span>
              <h3 className={x.name}>{f.name}</h3>
              <p className={x.line}>{f.line}</p>
            </li>
          )
        })}
      </ul>
    </section>
  )
}
