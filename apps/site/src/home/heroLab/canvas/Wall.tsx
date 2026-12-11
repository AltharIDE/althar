import { type ReactNode, useRef } from 'react'

import { useSeen } from '../../bodies/kit/seen'
import light from '../light.webp'
import { Iso } from '../sections/Iso'
import { Board, Chip, Cursor, Floor, Note, Picture, Scrawl, Swatches, TypeTile } from './Board'
import payouts from './payouts.webp'
import signin from './signin.webp'
import w from './Wall.module.css'

/*
 * PROTOTYPE (heroLab): the design section, as picked (round twenty-four's
 * Wall), right after the hero: what a project's
 * canvases hold, laid out round the section's heading as a wall of boards
 * (the pages its agents drew, the type, the colours, the light, the review's
 * drawings), with what people said of them on it: chips in their colours, a
 * note, arrows drawn by hand from what was said to what it's about. Those
 * nearest the foot stand out of focus. The arrows draw themselves, and the
 * chips come, once it's in view; the boards drift.
 */

export function Wall({ head }: { head: ReactNode }) {
  const box = useRef<HTMLDivElement>(null)
  const seen = useSeen(box, 0.25)
  return (
    <div ref={box} className={w.stage} data-seen={seen || undefined}>
      <Floor className={w.floor} />
      <div className={w.head}>{head}</div>

      {/* Over the heading. */}
      <Board at={{ x: '0%', y: '7%', w: '12.5%', turn: -5, late: 1 }} className={w.edge}>
        <Picture src={signin} ratio="532 / 600" />
      </Board>
      <Board name="Payouts launch page · v2" selected at={{ x: '16%', y: '3%', w: '18%', turn: 2.5, late: 4 }} className={w.p1}>
        <Picture src={payouts} ratio="540 / 440" />
      </Board>
      <TypeTile at={{ x: '39%', y: '2%', w: '9.5%', turn: -3, late: 6 }} className={w.type} />
      <Swatches at={{ x: '53%', y: '4%', w: '14.5%', turn: 4, late: 2 }} className={w.sw} />
      <Board at={{ x: '72%', y: '2%', w: '15%', turn: -2.5, late: 7 }} className={w.lt}>
        <Picture src={light} ratio="4 / 3.4" />
      </Board>
      <Note by="@ana" at={{ x: '89%', y: '13%', w: 'clamp(120px, 11%, 160px)', turn: 6, late: 3 }} className={w.edge}>
        Pick B. It reads fastest.
      </Note>

      {/* Beside it. */}
      <Board at={{ x: '1%', y: '42%', w: '15%', turn: 4, late: 5 }} className={w.side}>
        <div className={w.drawing}>
          <Iso kind="review" />
        </div>
      </Board>
      <Board at={{ x: '84%', y: '44%', w: '15%', turn: -4, late: 8 }} className={w.side}>
        <div className={w.drawing}>
          <Iso kind="yours" />
        </div>
      </Board>

      {/* Under it, nearer, out of focus. */}
      <Board at={{ x: '7%', y: '76%', w: '17%', turn: -3, blur: 2, late: 2.5 }} className={w.n1}>
        <Picture src={payouts} ratio="540 / 400" />
      </Board>
      <Board at={{ x: '40%', y: '82%', w: '14%', turn: 3, blur: 5, late: 6.5 }} className={w.n2}>
        <Picture src={light} ratio="4 / 3" />
      </Board>
      <Board at={{ x: '68%', y: '77%', w: '13%', turn: 5, blur: 3, late: 4.5 }} className={w.n3}>
        <Picture src={signin} ratio="532 / 540" />
      </Board>

      {/* What was said, and to what. */}
      <Chip tone="lilac" at={{ x: '20%', y: '33%', turn: -2 }} className={w.c1}>
        More air above the heading?
      </Chip>
      <Scrawl w={60} h={70} d="M16 64 C10 44 16 22 40 6" at={{ x: '27%', y: '25.5%', w: '4%' }} className={w.a1} />
      <Chip tone="cobalt" at={{ x: '58%', y: '30%', turn: 2 }} className={w.c2}>
        Let’s try it in cobalt
      </Chip>
      <Scrawl w={70} h={60} d="M50 54 C58 36 50 18 30 6" at={{ x: '61%', y: '23%', w: '4.4%' }} className={w.a2} />
      <Chip tone="mint" at={{ x: '82%', y: '69%', turn: -3 }} className={w.c3}>
        Keep this one
      </Chip>
      <Scrawl w={60} h={50} d="M52 8 C40 10 30 20 20 40" at={{ x: '78.5%', y: '72%', w: '3.8%' }} className={w.a3} />
      <Scrawl w={110} h={70} d="M6 10 C40 6 70 26 92 58" at={{ x: '17%', y: '60%', w: '6.4%' }} className={w.a4} />

      <Cursor who="you" at={{ x: '33%', y: '24%' }} className={w.you} />
      <Cursor who="ana" at={{ x: '93%', y: '31%', late: 3 }} className={w.ana} />
      <Cursor who="agent" at={{ x: '79%', y: '35%', late: 5 }} className={w.agent} />
    </div>
  )
}
