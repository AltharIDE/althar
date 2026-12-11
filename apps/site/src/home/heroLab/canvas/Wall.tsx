import { type ReactNode, type RefObject, useEffect, useRef } from 'react'

import { useSeen } from '../../bodies/kit/seen'
import cafe from './art/cafe.webp'
import card from './art/card.webp'
import chair from './art/chair.webp'
import dream from './art/dream.webp'
import heron from './art/heron.webp'
import { Board, Chip, Cursor, Floor, Note, Picture, Scrawl, Swatches } from './Board'
import { Piece } from './Piece'
import { usePush } from './push'
import w from './Wall.module.css'

/*
 * PROTOTYPE (heroLab): the design section, as picked (round twenty-four's
 * Wall), right after the hero: a wall of work round the section's heading
 * (lunch beside a parked car, a glass card, a chair and a lamp, a heron
 * watering the office's plants, sent by the person; a poster, an app's
 * screen and the colours they keep, drawn here, Piece.tsx; nearer, out of
 * focus, a record's sleeve, a bakery's mark and a dreamscape in felt), with
 * what people said of it on it: chips
 * in their colours, a note, arrows drawn by hand from what was said to what
 * it's about. Those nearest the foot stand out of focus. The arrows draw
 * themselves, and the chips come, once it's in view; the boards drift. A
 * board pointed at comes into focus and shows its other way, and the
 * pointer sliding over it pushes it as a card on a desk (push.ts); your
 * cursor follows the pointer over the wall, where a mouse has one, and goes
 * back to rest once it leaves, the boards back to their places with it.
 */

export function Wall({ head }: { head: ReactNode }) {
  const box = useRef<HTMLDivElement>(null)
  const you = useRef<HTMLSpanElement>(null)
  const seen = useSeen(box, 0.25)
  useFollow(box, you)
  usePush(box)
  return (
    <div ref={box} className={w.stage} data-seen={seen || undefined}>
      <Floor className={w.floor} />
      <div className={w.head}>{head}</div>

      {/* Over the heading. */}
      <Board at={{ x: '0%', y: '5%', w: '12.5%', turn: -5, late: 1 }} className={w.edge}>
        <Picture src={cafe} ratio="735 / 980" />
      </Board>
      <Piece
        kind="poster"
        name="Surf Club poster · v2"
        selected
        at={{ x: '16%', y: '3%', w: '15.5%', turn: 2.5, late: 4 }}
        className={w.p1}
      />
      <Board at={{ x: '35.5%', y: '3%', w: '12%', turn: -3, late: 6 }} className={w.type}>
        <Picture src={card} ratio="1 / 1" />
      </Board>
      <Swatches at={{ x: '50.5%', y: '5%', w: '17%', turn: 4, late: 2 }} className={w.sw} />
      <Board at={{ x: '70.5%', y: '3%', w: '16%', turn: -2.5, late: 7 }} className={w.rec}>
        <Picture src={chair} ratio="4 / 3" />
      </Board>
      <Note by="@ana" at={{ x: '89%', y: '14%', w: 'clamp(120px, 10.5%, 150px)', turn: 6, late: 3 }} className={w.edge}>
        The blue lamp, though.
      </Note>

      {/* Beside it. */}
      <Piece kind="app" at={{ x: '0%', y: '40.5%', w: '22.5%', turn: 3, late: 5 }} className={w.app} />
      <Board at={{ x: '85%', y: '39%', w: '13%', turn: -4, late: 8 }} className={w.side}>
        <Picture src={heron} ratio="2 / 3" />
      </Board>

      {/* Under it, nearer, out of focus. */}
      <Piece kind="record" at={{ x: '8%', y: '76%', w: '14%', turn: -3, blur: 2, late: 2.5 }} className={w.n1} />
      <Board at={{ x: '41%', y: '79%', w: '11%', turn: 3, blur: 4, late: 6.5 }} className={w.n2}>
        <Picture src={dream} ratio="3 / 4" />
      </Board>
      <Piece kind="mark" at={{ x: '67%', y: '77%', w: '11.5%', turn: 4, blur: 2.5, late: 4.5 }} className={w.n3} />

      {/* What was said, and to what. */}
      <Chip tone="lilac" at={{ x: '20%', y: '37%', turn: -2 }} className={w.c1}>
        Bigger title?
      </Chip>
      <Scrawl w={60} h={70} d="M16 64 C10 44 16 22 40 6" at={{ x: '24.5%', y: '30%', w: '3.6%' }} className={w.a1} />
      <Chip tone="cobalt" at={{ x: '56%', y: '30%', turn: 2 }} className={w.c2}>
        Try it in persimmon
      </Chip>
      <Scrawl w={70} h={60} d="M50 54 C58 36 50 18 30 6" at={{ x: '60%', y: '22.5%', w: '4.4%' }} className={w.a2} />
      <Chip tone="mint" at={{ x: '82%', y: '76%', turn: -3 }} className={w.c3}>
        Keep this one
      </Chip>
      <Scrawl w={40} h={50} d="M12 46 C6 32 10 18 24 6" at={{ x: '84.5%', y: '70.5%', w: '2.6%' }} className={w.a3} />

      <Cursor ref={you} who="you" at={{ x: '31%', y: '26%' }} className={w.you} />
      <Cursor who="ana" at={{ x: '94%', y: '33%', late: 3 }} className={w.ana} />
      <Cursor who="agent" at={{ x: '88%', y: '55%', late: 5 }} className={w.agent} />
    </div>
  )
}

/** Your cursor follows the pointer over the wall, where a mouse has one, standing in for it, and goes back once it leaves. */
function useFollow(box: RefObject<HTMLDivElement | null>, you: RefObject<HTMLSpanElement | null>) {
  useEffect(() => {
    const stage = box.current
    const cursor = you.current
    if (!stage || !cursor || !matchMedia('(hover: hover) and (pointer: fine)').matches) return
    const move = (e: PointerEvent) => {
      if (e.pointerType !== 'mouse') return
      const r = stage.getBoundingClientRect()
      stage.dataset.follow = ''
      cursor.dataset.follow = ''
      cursor.style.transform = `translate(${e.clientX - r.left - cursor.offsetLeft}px, ${e.clientY - r.top - cursor.offsetTop}px)`
    }
    const leave = () => {
      delete stage.dataset.follow
      delete cursor.dataset.follow
      cursor.style.transform = ''
    }
    stage.addEventListener('pointermove', move)
    stage.addEventListener('pointerleave', leave)
    return () => {
      stage.removeEventListener('pointermove', move)
      stage.removeEventListener('pointerleave', leave)
    }
  }, [box, you])
}
