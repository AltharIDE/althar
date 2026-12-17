import type { ReactNode } from 'react'

import { Icon } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { Rhythm } from '../../lib/dom/rhythm'
import { Disclosure, DisclosureTrigger, Fold } from '../../primitives/Fold/Fold'
import { Shimmer } from '../WorkedFor/WorkedFor'
import s from './SystemLine.module.css'

/*
 * What Althar did between two messages, as one quiet line at the messages'
 * own left edge: no icon, no name, no rule. Where there is more to it, a
 * chevron after its words opens it, to the whole of the one thing it says or
 * to a row for each. Only what went as it should goes in one: what needs the
 * person, or failed, stands on its own (Problem, AltharLine).
 */

export type SystemLineProps = RootProps<
  'div',
  {
    /** What happened, in a few words: "Queued #1571 and #1572, compacted the context". Empty while there is only what goes on now. */
    words: string
    /** What goes on now, after them, with the light of work under way over it. */
    now?: string
    /** In place of `words`, where the line doesn't open: the same, with its links. */
    said?: ReactNode
    /** What it opens to. Without it, the line says all there is. */
    children?: ReactNode
    defaultOpen?: boolean
  }
>

export function SystemLine({ words, now, said, children, defaultOpen = false, className, ...rest }: SystemLineProps) {
  const going = now !== undefined && (
    <>
      {words !== '' && <span aria-hidden="true">·</span>}
      <Shimmer key={now} className={s.now}>
        {now}
      </Shimmer>
    </>
  )
  if (children === undefined || children === null)
    return (
      <div className={cx(s.line, className)} data-rhythm={Rhythm.Line} {...rest}>
        <div className={s.plain}>
          {words !== '' && <span>{said ?? words}</span>}
          {going}
        </div>
      </div>
    )
  return (
    <Disclosure rhythm={Rhythm.Line} defaultOpen={defaultOpen} className={cx(s.line, className)} {...rest}>
      <DisclosureTrigger>
        <button type="button" className={s.head} title={[words, now].filter((one) => one !== undefined && one !== '').join(' · ')}>
          {words !== '' && <span className={s.words}>{words}</span>}
          {going}
          <Icon name="chevron" size={10} className={s.chevron} />
        </button>
      </DisclosureTrigger>
      <Fold bleed={false}>{children}</Fold>
    </Disclosure>
  )
}

/** The whole of the one thing a line says, under it. */
export const SystemLineDetail = ({ children }: { children: ReactNode }) => <div className={s.detail}>{children}</div>

/** What a line of several things opens to: a row for each, in order, in one list. */
export const SystemLineRows = ({ children }: { children: ReactNode }) => <ul className={s.rows}>{children}</ul>

export interface SystemLineRowProps {
  /** The one thing, in a few words. */
  words: ReactNode
  /** When it happened, as a clock says it, and as the instant it was. */
  when?: { readonly at: string; readonly iso: string }
  /** The whole of it. Without it, its words say all there is. */
  children?: ReactNode
  'data-item'?: string
}

export function SystemLineRow({ words, when, children, 'data-item': item }: SystemLineRowProps) {
  const opens = children !== undefined && children !== null
  const line = (
    <>
      <span className={s.words}>{words}</span>
      {opens && <Icon name="chevron" size={10} className={s.chevron} />}
      {when !== undefined && (
        <>
          {/* Parts the words from the time where the row is read as one name. */}{' '}
          <time className={s.when} dateTime={when.iso}>
            {when.at}
          </time>
        </>
      )}
    </>
  )
  return (
    <li data-item={item}>
      {opens ? (
        <Disclosure>
          <DisclosureTrigger>
            <button type="button" className={cx(s.row, s.opens)}>
              {line}
            </button>
          </DisclosureTrigger>
          <Fold bleed={false}>
            <div className={s.body}>{children}</div>
          </Fold>
        </Disclosure>
      ) : (
        <div className={s.row}>{line}</div>
      )}
    </li>
  )
}
