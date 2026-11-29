import type { CSSProperties } from 'react'

import { HEADLINES, type Way, WAYS } from '../data'
import s from './Frames.module.css'

/*
 * What the artifact draws: the phone app's store screenshots, a direction a
 * page, five frames each at iPhone 6.9″, built from the app's screens. Made
 * up for the lab, in CSS, so one drawing serves a thumbnail in the thread
 * and the canvas in the room: everything inside a frame is in em, and a
 * frame's font size is a tenth of its width.
 */

const SCREENS = ['Needs you', 'Ask', 'Tasks', 'Change', 'Coordinator'] as const

/** One row of the app's screen: what it is, by its dot. */
type Row = 'you' | 'live' | 'done' | 'quiet'
const ROWS: ReadonlyArray<ReadonlyArray<Row>> = [
  ['you', 'you', 'live', 'quiet'],
  ['you', 'quiet', 'quiet', 'quiet'],
  ['live', 'live', 'done', 'quiet'],
  ['done', 'live', 'quiet', 'quiet'],
  ['quiet', 'live', 'quiet', 'you'],
]

function Screen({ index, dark }: { index: number; dark: boolean }) {
  return (
    <span className={s.screen} data-dark={dark || undefined}>
      <span className={s.status} />
      <span className={s.screenTitle}>{SCREENS[index]}</span>
      {index === 1 ? (
        <span className={s.ask}>
          <span className={s.askLine} />
          <span className={s.askLine} data-short />
          <span className={s.askOptions}>
            <span className={s.askOption} data-on />
            <span className={s.askOption} />
          </span>
        </span>
      ) : null}
      {(ROWS[index] ?? []).map((row, i) => (
        <span key={i} className={s.row} data-row={row}>
          <span className={s.dot} />
          <span className={s.rowLines}>
            <span className={s.rowLine} />
            <span className={s.rowLine} data-short />
          </span>
        </span>
      ))}
    </span>
  )
}

export interface FrameProps {
  readonly way: Way['key']
  readonly index: number
  /** v2 on: the headline is written; before, a placeholder. */
  readonly written: boolean
  /** Its width, in px. */
  readonly width: number
  readonly className?: string
}

export function Frame({ way, index, written, width, className }: FrameProps) {
  const style = { '--w': `${width}px`, '--i': index } as CSSProperties
  return (
    <span className={[s.frame, className].filter(Boolean).join(' ')} data-way={way} style={style} aria-hidden="true">
      {way === 'd' && <span className={s.glow} />}
      <span className={s.head}>
        {written ? (
          <span className={s.headline}>{HEADLINES[index]}</span>
        ) : (
          <>
            <span className={s.placeholder} />
            <span className={s.placeholder} data-short />
          </>
        )}
      </span>
      <span className={s.device}>
        <Screen index={index} dark={way === 'd'} />
      </span>
    </span>
  )
}

/** A direction's five frames in a row, as a page of boards shows them. */
export function Strip({
  way,
  written,
  width,
  gap,
  count = 5,
}: {
  readonly way: Way['key']
  readonly written: boolean
  readonly width: number
  readonly gap: number
  readonly count?: number
}) {
  return (
    <span className={s.strip} style={{ gap }}>
      {Array.from({ length: count }, (_, i) => (
        <Frame key={i} way={way} index={i} written={written} width={width} />
      ))}
    </span>
  )
}

/** The artifact's boards whole, a row a direction, named: the canvas in the room and beside a conversation. */
export function Boards({
  written,
  pick,
  focus,
}: {
  readonly written: boolean
  readonly pick: Way['key'] | null
  readonly focus?: number | null
}) {
  return (
    <div className={s.boards}>
      {WAYS.map((way, i) => (
        <section key={way.key} className={s.page} data-focus={focus === i || undefined}>
          <h3 className={s.pageName}>
            <span className={s.pageKey}>{way.key.toUpperCase()}</span>
            {way.name}
            {pick === way.key && <span className={s.pick}>Its pick</span>}
          </h3>
          <Strip way={way.key} written={written} width={128} gap={14} />
        </section>
      ))}
    </div>
  )
}
