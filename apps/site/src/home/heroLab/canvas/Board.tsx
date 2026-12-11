import { BrandMark } from '@althar/ui/foundations'
import { type CSSProperties, type ReactNode, type Ref, useId } from 'react'

import { cx } from '../../../lib/cx'
import { OPUS } from '../../bodies/kit/world'
import b from './Board.module.css'

/*
 * PROTOTYPE (heroLab): the pieces of a canvas, as the design section's wall
 * lays them out (Wall.tsx): a board (a piece of work, tilted a little as if
 * laid down by hand, its name over it once selected; pointed at, it
 * straightens, comes forward into focus and, where it has one, shows its
 * other way), a named cursor (you, a teammate, the agent), a sticky note, a
 * comment's chip, an arrow drawn by hand and the floor of rounded diamonds
 * it all stands on, fading at its edges.
 */

/** Who points: you, a teammate, or the agent, each in a colour of their own. */
export type Who = 'you' | 'ana' | 'agent'
const NAMES: Record<Who, string> = { you: 'You', ana: 'Ana', agent: OPUS.short }

/** Where a piece stands on its stage, in shares of it, and how far it's turned. */
export interface Place {
  x: string
  y: string
  w?: string
  turn?: number
  /** How out of focus, in px, for what stands nearer or farther than the canvas. */
  blur?: number
  /** Its float's start in the loop, in seconds before it starts. */
  late?: number
}
const placed = (at?: Place, style?: CSSProperties): CSSProperties | undefined =>
  at
    ? ({
        left: at.x,
        top: at.y,
        width: at.w,
        '--turn': `${at.turn ?? 0}deg`,
        '--blur': at.blur ? `${at.blur}px` : undefined,
        animationDelay: at.late === undefined ? undefined : `${-at.late}s`,
        ...style,
      } as CSSProperties)
    : style

export interface BoardProps {
  children: ReactNode
  /** Its other way, shown while it's pointed at. */
  then?: ReactNode
  name?: string
  selected?: boolean
  at?: Place
  className?: string
  style?: CSSProperties
}

export function Board({ children, then, name, selected = false, at, className, style }: BoardProps) {
  return (
    <figure className={cx(b.board, className)} data-selected={selected || undefined} style={placed(at, style)}>
      {name && <figcaption className={b.label}>{name}</figcaption>}
      <div className={b.sheet}>
        {children}
        {then && (
          <div className={b.then} aria-hidden="true">
            {then}
          </div>
        )}
      </div>
      {selected && (
        <span className={b.handles} aria-hidden="true">
          <i />
          <i />
          <i />
          <i />
        </span>
      )}
    </figure>
  )
}

/** A picture on a board: a page an agent drew, the light. */
export function Picture({ src, ratio }: { src: string; ratio: string }) {
  return <img className={b.picture} src={src} alt="" style={{ aspectRatio: ratio }} loading="lazy" />
}

export function Cursor({
  who,
  at,
  className,
  style,
  ref,
}: {
  who: Who
  at?: Place
  className?: string
  style?: CSSProperties
  ref?: Ref<HTMLSpanElement>
}) {
  return (
    <span ref={ref} className={cx(b.cursor, className)} data-who={who} style={placed(at, style)} aria-hidden="true">
      <svg viewBox="0 0 24 24">
        <path d="M4.6 3.3 19.6 11l-6.7 2.1-3.5 6.5Z" />
      </svg>
      <span className={b.name}>
        {who === 'agent' && OPUS.mark && <BrandMark brand={OPUS.mark} size={12} />}
        {NAMES[who]}
      </span>
    </span>
  )
}

/** A sticky note: what a teammate thought, signed. */
export function Note({ children, by, at, className }: { children: ReactNode; by: string; at?: Place; className?: string }) {
  return (
    <figure className={cx(b.note, className)} style={placed(at)} aria-hidden="true">
      <p>{children}</p>
      <figcaption>{by}</figcaption>
    </figure>
  )
}

export type ChipTone = 'cobalt' | 'lilac' | 'sand' | 'mint'

/** A comment on the canvas, as a chip in its author's colour. */
export function Chip({ children, tone, at, className }: { children: ReactNode; tone: ChipTone; at?: Place; className?: string }) {
  return (
    <span className={cx(b.chip, className)} data-tone={tone} style={placed(at)} aria-hidden="true">
      {children}
    </span>
  )
}

/** An arrow drawn by hand: its line `d` in a box `w` by `h`, its head at the line's end. */
export function Scrawl({ d, w, h, at, className }: { d: string; w: number; h: number; at?: Place; className?: string }) {
  const id = useId().replace(/:/g, '')
  return (
    <svg className={cx(b.scrawl, className)} viewBox={`0 0 ${w} ${h}`} style={placed(at)} aria-hidden="true">
      <defs>
        <marker id={`${id}-head`} viewBox="0 0 12 12" refX="8" refY="6" markerWidth="5" markerHeight="5" orient="auto-start-reverse">
          <path d="M2 1.5 8.5 6 2 10.5" />
        </marker>
      </defs>
      <path d={d} pathLength={1} markerEnd={`url(#${id}-head)`} />
    </svg>
  )
}

/** The floor the canvas stands on: rounded diamonds, fading out at its edges. */
export function Floor({ className }: { className?: string }) {
  return <span className={cx(b.floor, className)} aria-hidden="true" />
}

/** The type the work is set in, as a tile. */
export function TypeTile({ at, className }: { at?: Place; className?: string }) {
  return (
    <Board at={at} className={className}>
      <div className={b.type}>
        <b>Aa</b>
        <span>Instrument Serif</span>
      </div>
    </Board>
  )
}

/** The colours the work keeps, taken from the wave, as swatches. */
export function Swatches({ at, className }: { at?: Place; className?: string }) {
  return (
    <Board at={at} className={className}>
      <div className={b.swatches}>
        {[
          ['Prussian', '#1F3A5F'],
          ['Foam', '#EFE6D2'],
          ['Persimmon', '#E0592F'],
        ].map(([name, hex]) => (
          <span key={name} style={{ '--sw': hex } as CSSProperties}>
            <i />
            <b>{name}</b>
            <code>{hex}</code>
          </span>
        ))}
      </div>
    </Board>
  )
}
