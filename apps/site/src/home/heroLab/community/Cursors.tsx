import { useEffect, useRef, type CSSProperties } from 'react'

import { LINKS } from '../../../content/facts'
import { Head, Join, More } from './Community'
import c from './Cursors.module.css'

/*
 * PROTOTYPE (heroLab): the community as the people in it (D): their cursors
 * on a canvas round the heading, as the design wall's are, drifting, a few
 * of them saying something as a cursor chats, and yours with them where a
 * mouse moves over it. Who and what they say are placeholders.
 */

interface Person {
  name: string
  tint: string
  /** Where it rests, in the canvas's own measure. */
  x: string
  y: string
  /** How far it drifts, and how long a round takes. */
  dx: number
  dy: number
  s: number
  said?: string
  /** One of the people who make it. */
  team?: boolean
  /** Shown on a phone too. */
  small?: boolean
}

const PEOPLE: Person[] = [
  { name: 'mika', tint: '#7a3ff0', x: '9%', y: '18%', dx: 26, dy: 14, s: 11, said: 'does it use my own Claude plan?', small: true },
  {
    name: 'Niko',
    tint: '#3442ff',
    x: '5%',
    y: '70%',
    dx: -18,
    dy: 12,
    s: 13,
    said: 'yes, your own sign-in, nothing in between',
    team: true,
  },
  { name: 'ines.k', tint: '#1f3a5f', x: '83%', y: '22%', dx: -22, dy: 18, s: 12, small: true },
  { name: 'tomasz', tint: '#e0592f', x: '77%', y: '70%', dx: 20, dy: -16, s: 10, said: 'the canvas made my week', small: true },
  { name: 'rae', tint: '#2f7460', x: '91%', y: '50%', dx: -14, dy: -20, s: 14 },
  { name: 'okabe', tint: '#b5892c', x: '37%', y: '84%', dx: 24, dy: -10, s: 12 },
]

function Arrow() {
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <path d="M4.6 3.3 19.6 11l-6.7 2.1-3.5 6.5Z" />
    </svg>
  )
}

/** Your cursor, following the pointer over the canvas, as the design wall's does. */
function useFollow(box: React.RefObject<HTMLDivElement | null>, you: React.RefObject<HTMLSpanElement | null>) {
  useEffect(() => {
    const stage = box.current
    const cursor = you.current
    if (!stage || !cursor || !matchMedia('(hover: hover) and (pointer: fine)').matches) return
    const move = (e: PointerEvent) => {
      if (e.pointerType !== 'mouse') return
      const r = stage.getBoundingClientRect()
      cursor.dataset.on = ''
      cursor.style.transform = `translate(${e.clientX - r.left}px, ${e.clientY - r.top}px)`
    }
    const leave = () => {
      delete cursor.dataset.on
    }
    stage.addEventListener('pointermove', move)
    stage.addEventListener('pointerleave', leave)
    return () => {
      stage.removeEventListener('pointermove', move)
      stage.removeEventListener('pointerleave', leave)
    }
  }, [box, you])
}

export function Cursors() {
  const box = useRef<HTMLDivElement>(null)
  const you = useRef<HTMLSpanElement>(null)
  useFollow(box, you)
  return (
    <div ref={box} className={c.canvas}>
      <div className={c.middle}>
        <Head
          title={
            <>
              Built in the open, <em>with you.</em>
            </>
          }
          line="The people who use Althar and the people who make it, in one Discord. Ask how anything works, hear what ships first, say what should come next."
        >
          <Join />
          <More href={LINKS.officeHours}>Office hours</More>
        </Head>
      </div>
      {PEOPLE.map((p) => (
        <span
          key={p.name}
          className={c.cursor}
          data-small={p.small || undefined}
          style={{ '--who': p.tint, left: p.x, top: p.y, '--dx': `${p.dx}px`, '--dy': `${p.dy}px`, '--s': `${p.s}s` } as CSSProperties}
          aria-hidden="true"
        >
          <Arrow />
          <span className={c.tag} data-said={p.said ? '' : undefined}>
            <b>
              {p.name}
              {p.team && <i>team</i>}
            </b>
            {p.said && <span>{p.said}</span>}
          </span>
        </span>
      ))}
      <span ref={you} className={c.you} aria-hidden="true">
        <Arrow />
        <span className={c.tag}>
          <b>You</b>
        </span>
      </span>
    </div>
  )
}
