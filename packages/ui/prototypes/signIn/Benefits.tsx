import type { ReactNode } from 'react'

import { Icon } from '../../src/foundations/Icon/Icon'
import { cx } from '../../src/lib/dom/cx'
import { RoadmapPicture } from '../../src/screens/ComingNext/RoadmapPicture'
import { CloudHomePicture } from './CloudHomePicture'
import s from './lab.module.css'
import { SandboxPicture } from './SandboxPicture'
import { TeamPicture } from './TeamPicture'

/*
 * Why sign in: what an account brings now, and what it will, each drawn as it works. The relay is here, free; cloud
 * homes, cloud sandboxes and teams are coming. The phone is Coming next's own picture, the team its picture with this prototype's
 * names in it; the other two are drawn of the kit's parts the same way.
 */

interface Benefit {
  readonly key: string
  readonly title: string
  readonly line: string
  /** Here now, with what it takes; or coming. */
  readonly now?: string
  readonly picture: ReactNode
}

export const BENEFITS: readonly Benefit[] = [
  {
    key: 'anywhere',
    title: 'This computer, from anywhere',
    line: 'Your phone and other computers reach it through Althar’s relay, encrypted end to end.',
    now: 'Now, free',
    picture: <RoadmapPicture picture="phone" className={s.benefitFrame} />,
  },
  {
    key: 'homes',
    title: 'Cloud homes',
    line: 'Your projects in a home Althar runs for you, always on, with your laptop shut.',
    picture: <CloudHomePicture />,
  },
  {
    key: 'sandboxes',
    title: 'Cloud sandboxes',
    line: 'Tasks run in sandboxes of their own in Althar Cloud, while this computer sleeps.',
    picture: <SandboxPicture />,
  },
  {
    key: 'teams',
    title: 'Teams and multiplayer',
    line: 'One project for your whole team: one board, everyone’s agents. On team plans.',
    picture: <TeamPicture />,
  },
]

/** The benefits, as tiles: four across where there is room, or two by two. */
export function Benefits({ layout = 'row', className }: { layout?: 'row' | 'grid'; className?: string }) {
  return (
    <ul className={cx(s.benefits, layout === 'grid' && s.benefitsGrid, className)} aria-label="What an account brings">
      {BENEFITS.map((one) => (
        <li key={one.key} className={s.benefit}>
          <div className={s.benefitPicture}>{one.picture}</div>
          <div className={s.benefitWords}>
            <span className={cx(s.benefitStage, one.now !== undefined && s.benefitNow)}>
              {one.now !== undefined && <Icon name="check" size={11} />}
              {one.now ?? 'Soon'}
            </span>
            <span className={s.benefitTitle}>{one.title}</span>
            <span className={s.benefitLine}>{one.line}</span>
          </div>
        </li>
      ))}
    </ul>
  )
}
