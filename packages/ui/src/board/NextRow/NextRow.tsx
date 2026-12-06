import type { ReactNode } from 'react'

import { Icon, type IconName } from '../../foundations/Icon/Icon'
import { Wait, unreachable } from '../../foundations/vocabulary'
import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import b from '../Board/Board.module.css'
import { CardTitle } from '../Board/CardTitle'
import s from './NextRow.module.css'

/*
 * A task handed out but not started, in the order it will start. It has no
 * track yet: its steps are decided when it starts. What it can honestly say
 * is where it is in line and what it waits for: another task, a free worker,
 * or a call of yours, which is violet like every call. One already under way,
 * waiting to go on, says it continues, and with what: Continues · Review.
 *
 * One that can start now, such as a plan held for the person, turns its line
 * into Start where the person points at it or reaches it by keyboard, in the
 * line's place and colour; one that has not begun and isn't held, counting
 * down or waiting for a free agent, into Hold, which takes it out of the line
 * until it is started; and a menu of what else it can do sits at the line's
 * end, out of sight until then too, so the lane stays calm at rest.
 */

const glyph = (wait: Wait): IconName => {
  switch (wait) {
    case Wait.After:
      return 'after'
    case Wait.Workers:
      return 'clock'
    case Wait.You:
      return 'hold'
    default:
      return unreachable(wait)
  }
}

export interface NextRowText {
  place: (n: number) => string
  task: (task: string) => string
  /** Under way, it goes on: with the step it goes on with, where it has one. */
  continues: (step?: string) => string
  start: string
  hold: string
}

export const nextRowText: NextRowText = {
  place: (n) => `${n}.`,
  task: (task) => `Task ${task}`,
  continues: (step) => (step === undefined || step === '' ? 'Continues' : `Continues · ${step}`),
  start: 'Start',
  hold: 'Hold',
}

export type NextRowProps = RootProps<
  'article',
  {
    /** Its place in line, from 1. */
    place: number
    task: string
    /** What kind of work, in a word. */
    kind?: string
    /**
     * It is under way and goes on, rather than starts: the step it goes on
     * with (Review, Follow-up), or an empty string for none worth naming.
     */
    continues?: string
    title: string
    wait: Wait
    /** What it waits for, in a line: Starts when 419 merges. */
    reason: string
    current?: boolean
    /** One fact, at its foot, as on a card. */
    foot?: ReactNode
    onOpen?: () => void
    /** Starts it now: its line turns into Start while the row is pointed at or has focus. */
    onStart?: () => void
    /** Holds it, out of the line, until it is started: its line turns into Hold beside Start while the row is pointed at or has focus. */
    onHold?: () => void
    /** What else it can do, as a menu's trigger, at its line's end: shown while the row is pointed at, has focus, or the menu is open. */
    menu?: ReactNode
    text?: Partial<NextRowText>
  }
>

/** One row of the queue up next. Put it in a BoardList. */
export function NextRow({
  place,
  task,
  kind,
  continues,
  title,
  wait,
  reason,
  current,
  foot,
  onOpen,
  onStart,
  onHold,
  menu,
  text,
  className,
  ...rest
}: NextRowProps) {
  const t = { ...nextRowText, ...text }
  const ref = t.task(task)
  const titled = (
    <CardTitle className={s.title} onOpen={onOpen}>
      {title}
    </CardTitle>
  )
  return (
    <article className={cx(b.row, s.next, className)} aria-current={current || undefined} {...rest}>
      {/* Nothing to say over the title but its place: the place leads the title's line rather than stand alone above it. */}
      {ref === '' && !kind && continues === undefined ? (
        <div className={s.placed}>
          <span className={s.place}>{t.place(place)}</span>
          {titled}
        </div>
      ) : (
        <>
          <div className={b.top}>
            <span className={s.place}>{t.place(place)}</span>
            <span className={b.ref}>{ref}</span>
            {kind && <span>{kind}</span>}
            {continues !== undefined && <span className={s.continues}>{t.continues(continues)}</span>}
          </div>
          {titled}
        </>
      )}
      <span className={cx(s.wait, wait === Wait.You && s.you)}>
        <span className={cx(s.reason, (onStart || onHold) && s.rest)}>
          <Icon name={glyph(wait)} size={11} />
          <span className={s.words}>{reason}</span>
        </span>
        {onStart && (
          <button type="button" className={s.start} onClick={onStart}>
            <Icon name="play" size={11} />
            {t.start}
          </button>
        )}
        {onHold && (
          <button type="button" className={s.start} onClick={onHold}>
            <Icon name="hold" size={11} />
            {t.hold}
          </button>
        )}
        {menu !== undefined && menu !== null && <span className={s.menu}>{menu}</span>}
      </span>
      {foot !== undefined && foot !== null && <div className={b.foot}>{foot}</div>}
    </article>
  )
}
