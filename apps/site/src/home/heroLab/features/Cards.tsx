import { Icon } from '@althar/ui/foundations'

import x from './Cards.module.css'
import { Crop } from './Crop'
import { FEATURES, type FeatureId } from './features'
import { Head } from './Head'

/*
 * PROTOTYPE (heroLab), features, B, "Cards": six features, three to a row,
 * each the same card: a part of a real screen that shows it, its name and a
 * short line. Under them the rest, each its icon and its name in a chip.
 */

const CARDS = ['plan', 'together', 'review', 'browser', 'automations', 'home'] as const satisfies readonly FeatureId[]
const MORE: readonly FeatureId[] = ['any', 'findings', 'conflicts', 'queue', 'plans', 'canvas', 'voice', 'setup', 'workers']

export function Cards() {
  return (
    <section className={x.section} aria-labelledby="cards-h">
      <Head id="cards-h" over="Features" title="Everything around the work," beat="looked after." />
      <ul className={x.cards}>
        {CARDS.map((id) => {
          const f = FEATURES[id]
          return (
            <li key={id} className={x.card}>
              <Crop id={f.shows.shot} region={f.shows.region} className={x.picture} />
              <div className={x.words}>
                <h3 className={x.name}>{f.name}</h3>
                <p className={x.line}>{f.line}</p>
              </div>
            </li>
          )
        })}
      </ul>
      <ul className={x.more} aria-label="And more">
        {MORE.map((id) => (
          <li key={id} className={x.chip}>
            <Icon name={FEATURES[id].icon} size={15} />
            {FEATURES[id].name}
          </li>
        ))}
      </ul>
    </section>
  )
}
