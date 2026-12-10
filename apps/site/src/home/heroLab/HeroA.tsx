import { type ReactNode, useRef } from 'react'

import { AtWork, BOARD_STILL, BOARD_STORY } from '../bodies/desktop/AtWork'
import { useClock } from '../bodies/kit/loop'
import { Actions } from './Actions'
import { COPY, Title } from './Title'
import { KM } from '../story/Altitude'
import s from './HeroA.module.css'

/*
 * PROTOTYPE (heroLab), direction A, "Window": the words centred, quiet, and
 * under them the app itself at work, drawn by its own components (the kit's
 * project home, AtWork): you ask the coordinator, it plans, you start it, the
 * board takes the task and carries it through. The window is the first
 * screen's picture and runs on past its foot, so the page goes on into it.
 */

function Live() {
  const box = useRef<HTMLDivElement>(null)
  const clock = useClock(box, BOARD_STORY, BOARD_STILL, true)
  return (
    <div ref={box} className={s.live}>
      <AtWork clock={clock} active />
    </div>
  )
}

export function HeroA({ nav }: { nav?: ReactNode }) {
  return (
    <header className={s.hero} data-km={KM.hero}>
      {nav}
      <div className={s.copy}>
        <Title className={s.title} />
        <p className={s.line}>{COPY.line}</p>
        <Actions className={s.actions} />
      </div>
      <div className={s.stage}>
        {/* A tablet fills a box of its own shape (Shot's fill); a phone shows the whole window as a desktop lays it out, scaled down: the look is the point, a lane alone loses it. */}
        <div className={s.window} data-fit-box="">
          <Live />
        </div>
      </div>
    </header>
  )
}
