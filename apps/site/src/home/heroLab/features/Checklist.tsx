import { Icon } from '@althar/ui/foundations'

import x from './Checklist.module.css'
import { FEATURES, type FeatureId } from './features'
import { Head } from './Head'

/*
 * PROTOTYPE (heroLab), features, C, "Checklist": every feature by its name
 * alone, ticked, in four groups side by side, as a spec sheet's list is: the
 * quickest of the three to run an eye down.
 */

const GROUPS: readonly { name: string; items: readonly FeatureId[] }[] = [
  { name: 'Agents', items: ['any', 'together', 'plans', 'workers'] },
  { name: 'Review', items: ['plan', 'review', 'findings', 'conflicts'] },
  { name: 'See it', items: ['canvas', 'browser', 'voice', 'home'] },
  { name: 'Ship it', items: ['queue', 'automations', 'setup'] },
]

export function Checklist() {
  return (
    <section className={x.section} aria-labelledby="checklist-h">
      <Head id="checklist-h" over="Features" title="All of it," beat="in one app." />
      <div className={x.groups}>
        {GROUPS.map((g) => (
          <div key={g.name} className={x.group}>
            <h3 className={x.head}>{g.name}</h3>
            <ul className={x.items}>
              {g.items.map((id) => (
                <li key={id} title={FEATURES[id].line}>
                  <Icon name="check" size={16} className={x.tick} />
                  {FEATURES[id].name}
                </li>
              ))}
            </ul>
          </div>
        ))}
      </div>
    </section>
  )
}
