import { type ReactNode, type RefObject, useRef, useState } from 'react'

import { Foot } from './Foot'
import type { MenuId } from './LabBar'
import { Roles } from './Roles'
import { ROUND, Screen, useChapters, type View } from './Screen'
import { Stage } from './Stage'
import { DownloadMenu } from './sections/DownloadMenu'
import { COPY } from './Title'

/*
 * PROTOTYPE (heroLab): the redesign's first screen, as picked (round two's B,
 * "Roles"): the plain line at the top right; under the window a sentence,
 * "Built for designers, engineers and design engineers.", each a word you
 * press. Designers see a canvas drawn, engineers a task planned, built,
 * reviewed and merged, and design engineers both, one after the other. At its
 * foot, the agents drifting by (Foot). Its download names the reader's
 * system, a chevron beside it opening every system's build, in the look the
 * lab's bar has on (sections/DownloadMenu).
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

export function HeroB({ nav, menu }: { nav?: ReactNode; menu: MenuId }) {
  const box = useRef<HTMLDivElement>(null)
  const [who, setWho] = useState<Who>('engineers')
  return (
    <div ref={box}>
      <Stage
        nav={nav}
        line={COPY.line}
        actions={<DownloadMenu look={menu} />}
        view={<Shown key={who} views={SHOWS[who]} box={box} />}
        under={<Roles items={ROLES} on={who} onPick={setWho} />}
        foot={<Foot />}
      />
    </div>
  )
}
