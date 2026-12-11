import { Composer } from '@althar/ui/composer'
import { Model } from '@althar/ui/primitives'
import { useRef } from 'react'

import { useLoop } from '../../bodies/kit/loop'
import { typed, typing } from '../../bodies/kit/Typing'
import { OPUS } from '../../bodies/kit/world'
import light from '../light.webp'
import { Board, Cursor, Floor, Note, Picture, Swatches, TypeTile } from './Board'
import f from './Float.module.css'
import payouts from './payouts.webp'
import signin from './signin.webp'

/*
 * PROTOTYPE (heroLab): the design section, A, Canvas: a canvas on its floor,
 * the app's own composer in its middle with what you'd ask typed into it,
 * and round it, laid down by hand, what the project's canvases hold: the
 * pages its agents drew (Tally's sign-in, the Payouts launch, selected, its
 * name over it), a teammate's note, the type and the colours a direction
 * keeps, the light. Three cursors on it: yours, a teammate's, the agent's.
 */

const none = () => {}
const ASK = 'Three directions for the Payouts launch page. Lead with how fast the money lands, and keep our cobalt.'
const FROM = 500
const LENGTH = FROM + typing(ASK, 38) + 3200

export function Float() {
  const box = useRef<HTMLDivElement>(null)
  const ms = useLoop(box, LENGTH, LENGTH, true, 50)
  return (
    <div ref={box} className={f.stage}>
      <Floor className={f.floor} />
      <div className={f.plate} />
      <Note by="@ana" at={{ x: '6%', y: '12%', w: 'clamp(150px, 16%, 210px)', turn: -7, late: 2 }} className={f.note}>
        Love where this is going. More air above the heading?
      </Note>
      <Board at={{ x: '8.5%', y: '50%', w: '15%', turn: 3.5, late: 5 }} className={f.signin}>
        <Picture src={signin} ratio="532 / 560" />
      </Board>
      <Board name="Payouts launch page · v2" selected at={{ x: '75%', y: '9%', w: '19%', turn: 0, late: 1 }} className={f.payouts}>
        <Picture src={payouts} ratio="540 / 430" />
      </Board>
      <TypeTile at={{ x: '16%', y: '74%', w: '10%', turn: -4, late: 3.5 }} className={f.type} />
      <Swatches at={{ x: '78.5%', y: '52%', w: '15%', turn: 4, late: 6 }} className={f.swatches} />
      <Board at={{ x: '74%', y: '76%', w: '12%', turn: -3, late: 7.5 }} className={f.light}>
        <Picture src={light} ratio="4 / 3" />
      </Board>
      <div className={f.composer} data-fade="">
        <Composer
          value={typed(ASK, ms, FROM, 38)}
          onChange={none}
          onSubmit={none}
          placeholder="Tell the lead"
          picker={<Model model={OPUS} short />}
        />
      </div>
      <Cursor who="you" at={{ x: '34%', y: '19%' }} className={f.you} />
      <Cursor who="ana" at={{ x: '22%', y: '42%', late: 3 }} className={f.ana} />
      <Cursor who="agent" at={{ x: '63%', y: '41%', late: 5 }} className={f.agent} />
    </div>
  )
}
