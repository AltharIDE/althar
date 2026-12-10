import { CopyButton } from '@althar/ui/primitives'
import type { ReactNode } from 'react'

import { INSTALL } from '../../content/facts'
import { OsMark } from '../../shared/OsMark'
import { KM } from '../story/Altitude'
import { Actions } from './Actions'
import light from './light.webp'
import s from './Stage.module.css'
import { Title } from './Title'

/*
 * PROTOTYPE (heroLab): the first screen the three variants share, as picked
 * from the first round. C's layout: the headline on the left, the line and
 * the buttons on the right, their feet on one line. Then B's facts over a
 * hairline, where it runs and how to install it. Then A's live app, the
 * window standing in Aurora, the light the app opens in. Each variant gives
 * what differs: what is over the headline, the line, what shows in the
 * window, and how you choose it (under the window, or on its light).
 */

const SYSTEMS = [
  { id: 'mac', name: 'macOS' },
  { id: 'linux', name: 'Linux' },
  { id: 'windows', name: 'Windows' },
] as const

export function Stage({
  nav,
  kicker,
  line,
  view,
  onLight,
  under,
  facts,
}: {
  nav?: ReactNode
  /** A quiet line over the headline. */
  kicker?: ReactNode
  line: ReactNode
  /** What the window shows: one of the app's screens, live. */
  view: ReactNode
  /** On the light, under the window. */
  onLight?: ReactNode
  /** Under the light. */
  under?: ReactNode
  /** More facts, at the end of the facts' row. */
  facts?: ReactNode
}) {
  return (
    <header className={s.hero} data-km={KM.hero}>
      {nav}
      <div className={s.inner}>
        <div className={s.top}>
          <div className={s.head}>
            {kicker && <p className={s.kicker}>{kicker}</p>}
            <Title className={s.title} />
          </div>
          <div className={s.side}>
            <p className={s.line}>{line}</p>
            <Actions />
            {/* B's facts, kept to this column so the window starts higher: where it runs, more where a variant has it, how to install. */}
            <div className={s.facts}>
              <p className={s.fact}>
                <span className={s.label}>Runs on</span>
                <span className={s.value}>
                  {SYSTEMS.map((x) => (
                    <span key={x.id} className={s.system}>
                      <OsMark id={x.id} size={14} />
                      {x.name}
                    </span>
                  ))}
                </span>
              </p>
              {facts}
              <div className={s.fact}>
                <span className={s.label}>Install</span>
                <span className={s.value}>
                  <code>
                    <span aria-hidden="true">$ </span>
                    {INSTALL.brew}
                  </code>
                  <span className="ch-root">
                    <CopyButton value={INSTALL.brew} ghost />
                  </span>
                </span>
              </div>
            </div>
          </div>
        </div>
        <div className={s.desk} style={{ backgroundImage: `url(${light})` }} data-on-light={onLight ? '' : undefined}>
          <div className={s.screen} data-fit-box="">
            {view}
          </div>
          {onLight}
        </div>
        {under}
      </div>
    </header>
  )
}
