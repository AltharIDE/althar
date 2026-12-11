import type { ReactNode } from 'react'

import { KM } from '../story/Altitude'
import { Actions } from './Actions'
import light from './light.webp'
import s from './Stage.module.css'
import { Title } from './Title'

/*
 * PROTOTYPE (heroLab): the first screen, as picked: the headline on the left,
 * the line and the buttons on the right, their feet on one line, and nothing
 * else there. Then the live app, the window standing in Aurora, the light the
 * app opens in. Under it, how you choose what it shows (B's roles), and at
 * the foot where it runs, the agents it runs and how to install it, in one
 * of the directions the lab compares (Foot.tsx).
 */

export function Stage({
  nav,
  line,
  view,
  under,
  foot,
  actions,
  onDesk,
}: {
  nav?: ReactNode
  line: ReactNode
  /** What the window shows: one of the app's screens, live. */
  view: ReactNode
  /** Under the light: how you choose what the window shows. */
  under?: ReactNode
  /** The hero's last word: the agents it runs. */
  foot?: ReactNode
  /** In place of the two buttons, where a direction changes them. */
  actions?: ReactNode
  /** On the light, beside the window. */
  onDesk?: ReactNode
}) {
  return (
    <header className={s.hero} data-km={KM.hero}>
      {nav}
      <div className={s.inner}>
        <div className={s.top}>
          <Title className={s.title} />
          <div className={s.side}>
            <p className={s.line}>{line}</p>
            {actions ?? <Actions />}
          </div>
        </div>
        <div className={s.desk} style={{ backgroundImage: `url(${light})` }}>
          <div className={s.screen} data-fit-box="">
            {view}
          </div>
          {onDesk}
        </div>
        {under}
        {foot}
      </div>
    </header>
  )
}
