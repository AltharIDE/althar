import { Icon } from '@althar/ui/foundations'
import { type KeyboardEvent, useId, useState } from 'react'

import { Crop } from './Crop'
import { FEATURES, GROUPS } from './features'
import { Head } from './Head'
import x from './Tabs.module.css'

/*
 * PROTOTYPE (heroLab), features, D, "Tabs": the features by area, one area at
 * a time: its tab, its few features down the left (an icon, a name, a line)
 * and a real screen of it on the right. The arrow keys move between tabs.
 */

export function Tabs() {
  const [on, setOn] = useState(0)
  const ids = useId()
  const group = GROUPS[on]!

  const move = (e: KeyboardEvent<HTMLButtonElement>) => {
    const by = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0
    if (!by) return
    e.preventDefault()
    const next = (on + by + GROUPS.length) % GROUPS.length
    setOn(next)
    document.getElementById(`${ids}-tab-${next}`)?.focus()
  }

  return (
    <section className={x.section} aria-labelledby="tabs-h">
      <Head id="tabs-h" over="Features" title="Everything around the work," beat="looked after." />
      <div className={x.tabs} role="tablist" aria-label="Areas">
        {GROUPS.map((g, i) => (
          <button
            key={g.name}
            id={`${ids}-tab-${i}`}
            type="button"
            role="tab"
            className={x.tab}
            aria-selected={i === on}
            aria-controls={`${ids}-panel`}
            tabIndex={i === on ? 0 : -1}
            onClick={() => setOn(i)}
            onKeyDown={move}
          >
            {g.name}
          </button>
        ))}
      </div>
      <div id={`${ids}-panel`} className={x.panel} role="tabpanel" aria-labelledby={`${ids}-tab-${on}`}>
        <ul className={x.items}>
          {group.items.map((id) => (
            <li key={id}>
              <span className={x.icon}>
                <Icon name={FEATURES[id].icon} size={17} />
              </span>
              <b>{FEATURES[id].name}</b>
              <span className={x.line}>{FEATURES[id].line}</span>
            </li>
          ))}
        </ul>
        <div className={x.picture} aria-hidden="true">
          <Crop key={group.name} id={group.shows.shot} region={group.shows.region} />
        </div>
      </div>
    </section>
  )
}
