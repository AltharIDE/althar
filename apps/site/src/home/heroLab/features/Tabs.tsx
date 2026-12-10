import { type KeyboardEvent, useId, useState } from 'react'

import { Anim } from './Anim'
import { ANIMS, AREAS } from './anims'
import { Head } from './Head'
import x from './Tabs.module.css'

/*
 * PROTOTYPE (heroLab), features, C, "Tabs": an area at a time, its drawings
 * side by side, a name and a line under each. Every area's drawings are
 * there from the start, the others hidden, so only those shown move. The
 * arrow keys move between tabs.
 */

export function Tabs() {
  const [on, setOn] = useState(0)
  const ids = useId()

  const move = (e: KeyboardEvent<HTMLButtonElement>) => {
    const by = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0
    if (!by) return
    e.preventDefault()
    const next = (on + by + AREAS.length) % AREAS.length
    setOn(next)
    document.getElementById(`${ids}-tab-${next}`)?.focus()
  }

  return (
    <section className={x.section} aria-labelledby="tabs-h">
      <Head id="tabs-h" over="Features" title="Everything around the work," beat="looked after." />
      <div className={x.tabs} role="tablist" aria-label="Areas">
        {AREAS.map((a, i) => (
          <button
            key={a.name}
            id={`${ids}-tab-${i}`}
            type="button"
            role="tab"
            className={x.tab}
            aria-selected={i === on}
            aria-controls={`${ids}-panel-${i}`}
            tabIndex={i === on ? 0 : -1}
            onClick={() => setOn(i)}
            onKeyDown={move}
          >
            {a.name}
          </button>
        ))}
      </div>
      {AREAS.map((a, i) => (
        <ul
          key={a.name}
          id={`${ids}-panel-${i}`}
          className={x.panel}
          role="tabpanel"
          aria-labelledby={`${ids}-tab-${i}`}
          hidden={i !== on}
          data-count={a.items.length}
        >
          {a.items.map((id) => (
            <li key={id}>
              <Anim id={id} />
              <h3 className={x.name}>{ANIMS[id].name}</h3>
              <p className={x.line}>{ANIMS[id].line}</p>
            </li>
          ))}
        </ul>
      ))}
    </section>
  )
}
