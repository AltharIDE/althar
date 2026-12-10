import { useEffect, useState } from 'react'

import { CalmProject } from '../CalmProject'
import { Head } from './Head'
import x from './Explained.module.css'

/*
 * PROTOTYPE (heroLab), features, C, "Explained": the app once more, in its
 * light theme, as a drawing in a manual is: five numbered parts, and under it
 * what each does. Pointing at a part, or focusing it, lights it in the window
 * and pales the rest; until then the light walks the five on its own, slowly,
 * and stays still for those who'd rather nothing moved.
 */

interface Part {
  id: string
  name: string
  line: string
  /** Where it is in the window laid out at 1440 by 780, in hundredths of its width and height. */
  at: { x: number; y: number; w: number; h: number }
  /** Where its number sits: on a part's empty ground, never over its words. */
  pin: { x: number; y: number }
}

const PARTS: readonly Part[] = [
  {
    id: 'projects',
    name: 'Your projects',
    line: 'Each a tab of its own, and Home over them all.',
    at: { x: 7.5, y: 0.8, w: 28, h: 5.2 },
    pin: { x: 37.6, y: 3.4 },
  },
  {
    id: 'coordinator',
    name: 'The coordinator',
    line: 'Ask in plain words. It plans the work and puts an agent on each part.',
    at: { x: 0.4, y: 7.2, w: 37.6, h: 92 },
    pin: { x: 35.6, y: 11.2 },
  },
  {
    id: 'running',
    name: 'Running',
    line: 'Each task in a worktree of its own, so no two agents work in the same files.',
    at: { x: 42.8, y: 13.6, w: 19.2, h: 85.6 },
    pin: { x: 58.6, y: 16.9 },
  },
  {
    id: 'needs',
    name: 'Needs you',
    line: 'Only a question, or a change to look at, comes to you.',
    at: { x: 62.2, y: 13.6, w: 18.6, h: 85.6 },
    pin: { x: 73.4, y: 16.9 },
  },
  {
    id: 'settled',
    name: 'Settled',
    line: 'Reviewed by a model from another lab, then merged.',
    at: { x: 81, y: 13.6, w: 18.6, h: 85.6 },
    pin: { x: 92, y: 16.9 },
  },
]

const STEP = 4200

const pct = (n: number) => `${n}%`

export function Explained() {
  const [on, setOn] = useState<string | null>(PARTS[0]!.id)
  const [held, setHeld] = useState(false)

  // The light walks the parts until the person points at one, never where motion is turned down.
  useEffect(() => {
    if (held || window.matchMedia('(prefers-reduced-motion: reduce)').matches) return
    const t = window.setInterval(() => {
      setOn((was) => PARTS[(PARTS.findIndex((p) => p.id === was) + 1) % PARTS.length]!.id)
    }, STEP)
    return () => window.clearInterval(t)
  }, [held])

  const pick = (id: string) => {
    setHeld(true)
    setOn(id)
  }
  const lit = PARTS.find((p) => p.id === on)

  return (
    <section className={x.section} aria-labelledby="explained-h">
      <Head
        id="explained-h"
        over="The app, part by part"
        title="One window."
        beat="Everything in its place."
        lead="Five parts, the same in every project."
      />
      <div className={x.desk}>
        <div className={x.screen} data-fit-box="">
          <CalmProject />
          <div className={x.marks} aria-hidden="true">
            {lit && (
              <div className={x.spot} style={{ left: pct(lit.at.x), top: pct(lit.at.y), width: pct(lit.at.w), height: pct(lit.at.h) }} />
            )}
            {PARTS.map((p, i) => (
              <span key={p.id} className={x.pin} data-on={p.id === on || undefined} style={{ left: pct(p.pin.x), top: pct(p.pin.y) }}>
                {i + 1}
              </span>
            ))}
          </div>
        </div>
      </div>
      <ol className={x.parts}>
        {PARTS.map((p, i) => (
          <li key={p.id}>
            <button
              type="button"
              className={x.part}
              aria-pressed={p.id === on}
              onPointerEnter={() => pick(p.id)}
              onFocus={() => pick(p.id)}
              onClick={() => pick(p.id)}
            >
              <span className={x.num}>{i + 1}</span>
              <b>{p.name}</b>
              <span className={x.line}>{p.line}</span>
            </button>
          </li>
        ))}
      </ol>
    </section>
  )
}
