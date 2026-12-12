import { useEffect, useRef, useState, useSyncExternalStore } from 'react'

import { useStill } from '../../lib/browser'
import { cx } from '../../lib/cx'
import { detectOs } from '../../shared/OsMark'
import { EdgeScreen } from '../bodies/kit/EdgeTour'
import e from '../bodies/kit/EdgeTour.module.css'
import { BrowserWindow } from '../bodies/kit/Mac'
import { useInView } from '../bodies/kit/seen'
import { IslandOpen } from '../bodies/kit/Tabs'
import { TALLY } from '../bodies/kit/world'
import { KM } from '../altitude/Altitude'
import st from '../Home.module.css'
import x from './Reach.module.css'
import { Tray, type TraySystem } from './Tray'

/*
 * Wherever you are, still in reach, as the system the page is read on has
 * it. On a Mac, round the notch over the browser: a pull request ready, said
 * beside the notch, and the island dropping open, as it does when you point
 * at it, round and round while it's in view. On Windows and Linux, where
 * the system keeps what runs in the background (Tray), beside the words:
 * Windows' system tray, the tray at the end of a Linux desktop's top bar.
 * The prerender, a phone and any system not known read it as a Mac's.
 */

type System = 'mac' | TraySystem

const WORDS: Record<System, { lead: string; tip?: string }> = {
  mac: { lead: 'Althar sits round your Mac’s notch, in whatever you’re doing: point at it to answer a permission or open a pull request.' },
  windows: {
    lead: 'Althar sits in the system tray, beside the clock. Click its mark and the list comes up: answer a permission, open a pull request.',
    tip: 'Tucked under the ^? Drag it onto the taskbar.',
  },
  linux: {
    lead: 'Althar sits in the tray at the end of the top bar. Click its mark and the list drops down: answer a permission, open a pull request.',
    tip: 'No tray on your desktop? It stays in its window.',
  },
}

/** The system never changes under the page: nothing to watch. */
const unwatched = () => () => {}

/** The system the page is read on: none in the prerender, so the page there is a Mac's, and the browser's own once it's in it. */
function useSystem(): System {
  return useSyncExternalStore(unwatched, detectOs, () => null) ?? 'mac'
}

/** How long the island says what came in, closed, and then stays open, while it's in view. */
const SAYS = 2600
const OPEN = 6400

/** The island over the browser: saying a pull request is ready, then dropping open, round and round while it's in view. */
function SaysThenOpens() {
  const spot = useRef<HTMLSpanElement>(null)
  const seen = useInView(spot, 0.5)
  const still = useStill()
  const [open, setOpen] = useState(false)
  useEffect(() => {
    if (!seen || still) return
    const timer = window.setTimeout(() => setOpen((was) => !was), open ? OPEN : SAYS)
    return () => window.clearTimeout(timer)
  }, [seen, still, open])
  return (
    <>
      <span ref={spot} className={e.spot} aria-hidden="true" />
      <IslandOpen open={still || open} saying={{ project: TALLY, kind: 'Ready to accept' }} />
    </>
  )
}

const Title = () => (
  <h2 id="edge-h" className={st.title}>
    Wherever you are, <b>still in reach.</b>
  </h2>
)

export function Reach() {
  const system = useSystem()
  const words = WORDS[system]
  return (
    <section id="edge" className={cx(st.scene, x.reach)} aria-labelledby="edge-h" data-km={KM.edge}>
      {system === 'mac' ? (
        <>
          <div className={st.wrap}>
            <div className={st.head}>
              <Title />
              <p className={st.lead}>{words.lead}</p>
            </div>
          </div>
          <div className={e.tour}>
            <div className={x.bezel}>
              <EdgeScreen
                label="A pull request ready for you, said round the notch over a browser, and the island dropping open"
                wallpaper="light"
                app="Chrome"
                island={<SaysThenOpens />}
                window={(style) => <BrowserWindow style={style} />}
                at={{ left: 90, top: 40, width: 1260, height: 800 }}
              />
            </div>
          </div>
        </>
      ) : (
        <div className={cx(st.wrap, x.beside)}>
          <div className={x.words}>
            <Title />
            <p className={st.lead}>{words.lead}</p>
            {words.tip && <p className={x.tip}>{words.tip}</p>}
          </div>
          <Tray system={system} />
        </div>
      )}
    </section>
  )
}
