import { useId, useState } from 'react'

import { FEATURES, type FeatureId } from './catalog'
import { Head } from './Head'
import x from './Questions.module.css'

/*
 * PROTOTYPE (heroLab), features, A, "Questions": what people ask in their
 * first hour with agents, or on moving from another tool, down the left, one
 * open at a time; its answer under it, and its drawing beside them on the
 * paper. Every drawing is mounted once and the others hidden, so only the one
 * shown moves (a hidden drawing rests until it is seen).
 */

const ASKED: readonly FeatureId[] = [
  'worktrees',
  'accounts',
  'conflicts',
  'canvas',
  'automations',
  'workspaces',
  'skills',
  'load',
  'storage',
]

export function Questions() {
  const [open, setOpen] = useState<FeatureId>(ASKED[0]!)
  const ids = useId()
  return (
    <section className={x.section} aria-labelledby="questions-h">
      <div className={x.wrap}>
        <Head
          id="questions-h"
          start
          over="Asked in the first hour"
          title="Questions you’ll have."
          beat="Answered."
          lead="Whether this is your first agent or your fifth tool, these come up early. Each answer is something Althar does for you."
        />
        <div className={x.body}>
          <ul className={x.asks}>
            {ASKED.map((id) => {
              const on = id === open
              return (
                <li key={id} className={x.ask} data-on={on || undefined}>
                  <button type="button" className={x.q} aria-expanded={on} aria-controls={`${ids}-${id}`} onClick={() => setOpen(id)}>
                    {FEATURES[id].ask}
                  </button>
                  <div id={`${ids}-${id}`} className={x.a} hidden={!on}>
                    <p>{FEATURES[id].line}</p>
                    {/* Narrow, the drawing comes under its answer rather than beside the list. */}
                    <div className={x.inline} aria-hidden="true">
                      {FEATURES[id].picture()}
                    </div>
                  </div>
                </li>
              )
            })}
          </ul>
          <div className={x.picture} aria-hidden="true">
            {ASKED.map((id) => (
              <div key={id} className={x.frame} hidden={id !== open}>
                {FEATURES[id].picture()}
              </div>
            ))}
          </div>
        </div>
      </div>
    </section>
  )
}
