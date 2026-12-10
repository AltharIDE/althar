import { Icon } from '@althar/ui/foundations'

import { FEATURES, GROUPS } from './features'
import { Head } from './Head'
import x from './Rows.module.css'

/*
 * PROTOTYPE (heroLab), features, E, "Rows": the features as a spec sheet
 * lists them, as the hero's foot was once: a row for each area between
 * hairlines, its name at the left, its features across it.
 */

export function Rows() {
  return (
    <section className={x.section} aria-labelledby="rows-h">
      <Head id="rows-h" start over="Features" title="Everything around the work," beat="looked after." />
      <div className={x.rows}>
        {GROUPS.map((g) => (
          <div key={g.name} className={x.row}>
            <h3 className={x.area}>{g.name}</h3>
            <ul className={x.items}>
              {g.items.map((id) => (
                <li key={id}>
                  <Icon name={FEATURES[id].icon} size={18} className={x.icon} />
                  <b>{FEATURES[id].name}</b>
                  <span>{FEATURES[id].line}</span>
                </li>
              ))}
            </ul>
          </div>
        ))}
      </div>
    </section>
  )
}
