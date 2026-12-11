import { type ReactNode, type RefObject, useEffect, useRef, useState } from 'react'

import { detectOs, type Os } from '../../shared/OsMark'
import { WindowChrome } from '../bodies/kit/Tabs'
import { Actions } from './Actions'
import { Foot } from './Foot'
import type { SystemsId } from './LabBar'
import { Roles } from './Roles'
import { ROUND, Screen, useChapters, type View } from './Screen'
import { Stage } from './Stage'
import { CHROME, MenuActions, Others, SystemsLine, Wear } from './sections/Systems'
import { COPY } from './Title'

/*
 * PROTOTYPE (heroLab): the redesign's first screen, as picked (round two's B,
 * "Roles"): the plain line at the top right; under the window a sentence,
 * "Built for designers, engineers and design engineers.", each a word you
 * press. Designers see a canvas drawn, engineers a task planned, built,
 * reviewed and merged, and design engineers both, one after the other. At its
 * foot, the agents drifting by (Foot). Where it says the systems it runs on
 * is the lab's bar's to pick (sections/Systems): its window in the reader's
 * system's frame, the download button's menu, a line under the buttons, or
 * the end of its line; the fifth is at the page's end.
 */

type Who = 'designers' | 'engineers' | 'both'

const ROLES = [
  { id: 'designers', name: 'designers', line: 'Ask for a page, and the lead draws it on a canvas, a new version for each comment.' },
  { id: 'engineers', name: 'engineers', line: 'Ask, and the coordinator plans it: one agent builds it, another reviews it, you merge.' },
  { id: 'both', name: 'design engineers', line: 'Draw it on a canvas, then build it, in the same window.' },
] as const

const SHOWS: Record<Who, readonly View[]> = { designers: ['canvas'], engineers: ['project'], both: ['canvas', 'project'] }

const length = (one: View) => ROUND[one]

/** The views a role's chapters turn through, started over each time the role is chosen. */
function Shown({ views, box }: { views: readonly View[]; box: RefObject<HTMLDivElement | null> }) {
  const { on, turn } = useChapters(box, views, length)
  return <Screen key={turn} view={on} />
}

export function HeroB({ nav, systems }: { nav?: ReactNode; systems: SystemsId }) {
  const box = useRef<HTMLDivElement>(null)
  const [who, setWho] = useState<Who>('engineers')
  // The reader's system, once the page is in a browser (the prerender has none); a Mac's where it can't be told.
  const [wear, setWear] = useState<Os>('mac')
  useEffect(() => {
    const os = detectOs()
    if (os) setWear(os)
  }, [])
  const wears = systems === '1'
  return (
    <div ref={box}>
      <WindowChrome.Provider value={wears ? CHROME[wear] : undefined}>
        <Stage
          nav={nav}
          line={systems === '4' ? <SystemsLine /> : COPY.line}
          actions={
            systems === '2' ? (
              <MenuActions />
            ) : systems === '3' ? (
              <>
                <Actions />
                <Others />
              </>
            ) : undefined
          }
          view={<Shown key={who} views={SHOWS[who]} box={box} />}
          onDesk={wears ? <Wear os={wear} onPick={setWear} /> : null}
          under={<Roles items={ROLES} on={who} onPick={setWho} />}
          foot={<Foot />}
        />
      </WindowChrome.Provider>
    </div>
  )
}
