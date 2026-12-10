import { useEffect, useState } from 'react'

import { SCREENS } from '../../bodies/desktop/screens/list'
import x from './Desk.module.css'
import { Head } from './Head'
import { shot, type ShotId } from './screens'

/*
 * PROTOTYPE (heroLab), features, C, "The desk": six of the app's screens, the
 * real ones, as windows stacked neatly on a desk, the front one whole and the
 * rest behind it, each showing its top edge and its name. Press one behind
 * and it comes to the front, the others stepping back in turn; under the
 * stack, what the front one is. Left alone, the next comes forward after a
 * while, never where motion is turned down.
 */

/** The screens stacked, in the order a task goes and then what's around it; the graph is too wide to stack with them. */
const STACKED: readonly ShotId[] = ['project-home', 'review-code', 'browser', 'canvas', 'automations', 'home']
const WINDOWS = STACKED.map((id) => ({ ...SCREENS.find((s) => s.file === id)!, id }))
const STEP = 5500
/** How many stand behind the front one, showing their edges. */
const BEHIND = 4

export function Desk() {
  const [at, setAt] = useState(0)
  const [held, setHeld] = useState(false)
  const shown = WINDOWS[at]!

  // The next comes forward after a while, until one is pressed.
  useEffect(() => {
    if (held || window.matchMedia('(prefers-reduced-motion: reduce)').matches) return
    const t = window.setTimeout(() => setAt((i) => (i + 1) % WINDOWS.length), STEP)
    return () => window.clearTimeout(t)
  }, [at, held])

  const bring = (i: number) => {
    setHeld(true)
    setAt((i + WINDOWS.length) % WINDOWS.length)
  }

  return (
    <section className={x.section} aria-labelledby="desk-h">
      <Head
        id="desk-h"
        over="Every surface"
        title="The whole app,"
        beat="as it is."
        lead="Six of its screens, the real ones, stacked on the desk. Bring any one to the front."
      />
      <div className={x.desk}>
        {WINDOWS.map((w, i) => {
          const s = shot(w.id)
          // How far behind the front one it stands: 0 is the front.
          const back = (i - at + WINDOWS.length) % WINDOWS.length
          return (
            <button
              key={w.id}
              type="button"
              className={x.window}
              data-back={back}
              aria-label={back === 0 ? w.name : `Bring to the front: ${w.name}`}
              aria-pressed={back === 0}
              tabIndex={back > BEHIND ? -1 : 0}
              style={{ zIndex: WINDOWS.length - back, ['--back' as string]: back }}
              onClick={() => bring(i)}
            >
              <span className={x.tab} aria-hidden="true">
                {w.name}
              </span>
              <img
                src={s.one}
                srcSet={`${s.one} 1x, ${s.two} 2x`}
                alt={back === 0 ? w.alt : ''}
                width={s.width}
                height={s.height}
                decoding="async"
              />
            </button>
          )
        })}
      </div>
      <div className={x.caption}>
        <p className={x.count} aria-hidden="true">
          {String(at + 1).padStart(2, '0')} <span>/ {String(WINDOWS.length).padStart(2, '0')}</span>
        </p>
        <div className={x.words} aria-live="polite">
          <h3 className={x.name}>{shown.name}</h3>
          <p className={x.line}>{shown.line}</p>
        </div>
        <div className={x.steps}>
          <button type="button" className={x.step} aria-label="The one before" onClick={() => bring(at - 1)}>
            ←
          </button>
          <button type="button" className={x.step} aria-label="The next one" onClick={() => bring(at + 1)}>
            →
          </button>
        </div>
      </div>
    </section>
  )
}
