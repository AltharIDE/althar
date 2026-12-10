import { FEATURES, type FeatureId } from './catalog'
import { Head, Name } from './Head'
import x from './Spreads.module.css'

/*
 * PROTOTYPE (heroLab), features, B, "Spreads": four features given room, one
 * to a row like the spreads of a printed book, the words on one side and the
 * drawing on the other, turning sides down the page. Under them the rest,
 * only in words, three to a line.
 */

const LARGE: readonly FeatureId[] = ['worktrees', 'accounts', 'conflicts', 'automations']
const SMALL: readonly FeatureId[] = ['canvas', 'workspaces', 'skills', 'servers', 'queue', 'voice', 'load', 'storage']

export function Spreads() {
  return (
    <section className={x.section} aria-labelledby="spreads-h">
      <Head
        id="spreads-h"
        over="Inside Althar"
        title="Everything around the work,"
        beat="looked after."
        lead="Plans that run out, conflicts, worktrees, merge queues, skills and servers: the things you used to keep in your head, handled where you can see them."
      />
      <ol className={x.spreads}>
        {LARGE.map((id, i) => (
          <li key={id} className={x.spread}>
            <div className={x.words}>
              <span className={x.num}>{String(i + 1).padStart(2, '0')}</span>
              <h3 className={x.name}>
                <Name id={id} />
              </h3>
              <p className={x.line}>{FEATURES[id].line}</p>
            </div>
            <div className={x.picture} aria-hidden="true">
              {FEATURES[id].picture()}
            </div>
          </li>
        ))}
      </ol>
      <div className={x.more}>
        <h3 className={x.moreHead}>And the rest of it</h3>
        <ul className={x.small}>
          {SMALL.map((id) => (
            <li key={id}>
              <b>
                <Name id={id} />
              </b>
              <span>{FEATURES[id].line}</span>
            </li>
          ))}
        </ul>
      </div>
    </section>
  )
}
