import { Icon } from '@althar/ui/foundations'

import { FEATURES, type FeatureId } from './features'
import { Head } from './Head'
import x from './Tiers.module.css'

/*
 * PROTOTYPE (heroLab), features, F, "Tiers": three features first, large,
 * the ones people come for; then the rest small, each an icon and a name,
 * five to a row.
 */

const FIRST = ['together', 'review', 'any'] as const satisfies readonly FeatureId[]
const REST: readonly FeatureId[] = [
  'plan',
  'findings',
  'conflicts',
  'queue',
  'plans',
  'canvas',
  'browser',
  'automations',
  'home',
  'voice',
  'setup',
  'workers',
]

export function Tiers() {
  return (
    <section className={x.section} aria-labelledby="tiers-h">
      <Head id="tiers-h" over="Features" title="Everything around the work," beat="looked after." />
      <ul className={x.first}>
        {FIRST.map((id) => (
          <li key={id}>
            <span className={x.tile}>
              <Icon name={FEATURES[id].icon} size={24} />
            </span>
            <h3 className={x.big}>{FEATURES[id].name}</h3>
            <p className={x.line}>{FEATURES[id].line}</p>
          </li>
        ))}
      </ul>
      <ul className={x.rest} aria-label="And">
        {REST.map((id) => (
          <li key={id}>
            <Icon name={FEATURES[id].icon} size={16} className={x.small} />
            {FEATURES[id].name}
          </li>
        ))}
      </ul>
    </section>
  )
}
