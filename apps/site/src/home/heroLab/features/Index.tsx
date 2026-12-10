import { useEffect, useState } from 'react'

import { Anim } from './Anim'
import { ALL, ANIMS } from './anims'
import { Head } from './Head'
import x from './Index.module.css'

/*
 * PROTOTYPE (heroLab), features, D, "Index": the twelve names down the left,
 * the pressed one with its line, and its drawing large at the right. A name pressed shows its drawing.
 * Until the person presses one, it moves to the next every few seconds, a
 * thin line under the name filling as it waits; never with reduced motion.
 * Every drawing is there from the start, the others hidden, so only the one
 * shown moves.
 */

const WAIT = 6000

export function Index() {
  const [on, setOn] = useState(0)
  const [held, setHeld] = useState(false)

  useEffect(() => {
    if (held || matchMedia('(prefers-reduced-motion: reduce)').matches) return
    const t = setTimeout(() => setOn((i) => (i + 1) % ALL.length), WAIT)
    return () => clearTimeout(t)
  }, [on, held])

  const pick = (i: number) => {
    setHeld(true)
    setOn(i)
  }

  return (
    <section className={x.section} aria-labelledby="index-h">
      <Head id="index-h" over="Features" title="Everything around the work," beat="looked after." />
      <div className={x.split}>
        <ul className={x.list}>
          {ALL.map((id, i) => (
            <li key={id}>
              <button type="button" className={x.item} aria-pressed={i === on} onClick={() => pick(i)}>
                <span className={x.name}>{ANIMS[id].name}</span>
                <span className={x.line}>{ANIMS[id].line}</span>
                {i === on && !held ? <span key={on} className={x.wait} style={{ animationDuration: `${WAIT}ms` }} /> : null}
              </button>
            </li>
          ))}
        </ul>
        <div className={x.stage}>
          {ALL.map((id, i) => (
            <div key={id} hidden={i !== on} className={x.shown}>
              <Anim id={id} />
            </div>
          ))}
        </div>
      </div>
    </section>
  )
}
