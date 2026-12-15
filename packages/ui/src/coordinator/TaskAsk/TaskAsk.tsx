import { useState } from 'react'

import { type Words, words } from '@althar/words'

import { inOrder } from '../../lib/dom/inOrder'
import { device } from '../../foundations/device'
import type { IconName } from '../../foundations/Icon/Icon'
import { Rhythm } from '../../lib/dom/rhythm'
import type { RootProps } from '../../lib/dom/props'
import { AskAnswered, AskCard, AskFoot, AskNote } from '../../primitives/Ask/Ask'
import { Button } from '../../primitives/Button/Button'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import s from './TaskAsk.module.css'

/*
 * The coordinator asking the person to move a task on, in its conversation,
 * where nothing they said in that turn asked it to: news, a lead or a pull
 * request made it think so. Stop it, or only its lead's turn; hold its plan;
 * restart it; mark it done, keep it for later, or discard it; accept it by
 * merging it here, or push what merged; or answer its stuck step. One button
 * does it, as the task's own would; Not now leaves it. Once answered, one
 * line: what was done, not now, or that there was nothing to do any more.
 */

/** What the coordinator asks to do to a task. */
export type TaskMove =
  | 'stop'
  | 'stop_turn'
  | 'hold'
  | 'restart'
  | 'done'
  | 'keep'
  | 'discard'
  | 'merge_here'
  | 'push_here'
  | 'as_is'
  | 'skip_review'
  | 'again'
  | 'hand_on'

export type TaskAskText = Words['kit']['coordinator']['taskAsk']

export const taskAskText: TaskAskText = words.kit.coordinator.taskAsk

const ICONS: Readonly<Record<TaskMove, IconName>> = {
  stop: 'stop',
  stop_turn: 'stop',
  hold: 'hold',
  restart: 'play',
  done: 'check',
  keep: 'pin',
  discard: 'remove',
  merge_here: 'branch',
  push_here: 'up',
  as_is: 'check',
  skip_review: 'check',
  again: 'play',
  hand_on: 'agents',
}

export type TaskAskProps = RootProps<
  'div',
  {
    /** The task's title. */
    title: string
    move: TaskMove
    /** Where it goes, where the move names it: the branch a merge here goes into, or the model a stuck step is handed to. */
    to?: string
    /** Why the coordinator asks, in a line. */
    why?: string
    state?: 'open' | 'done' | 'declined' | 'moot'
    /** Where there was nothing to do, why: it was stopped already. */
    said?: string
    /** Yes does it; no leaves the task as it is. Without it, no buttons. */
    onAnswer?: (yes: boolean) => void
    /** The answer is on its way. */
    busy?: boolean
    /** Opens the task. Without it, its title is plain text. */
    onOpen?: () => void
    text?: Partial<TaskAskText>
  }
>

/** The coordinator asking the person to move a task on: one button and Not now; once answered, one line. */
export function TaskAsk({
  title,
  move,
  to,
  why,
  state = 'open',
  said,
  onAnswer,
  busy = false,
  onOpen,
  text,
  className,
  ...rest
}: TaskAskProps) {
  const t = { ...taskAskText, ...text }
  // Answered here, focus goes on to the line it folds to.
  const [answered, setAnswered] = useState(false)
  const named = onOpen ? (
    <LinkButton className={s.title} aria-label={t.openLabel(title)} onClick={onOpen}>
      {title}
    </LinkButton>
  ) : (
    <b>{title}</b>
  )
  if (state !== 'open')
    return (
      <AskAnswered
        className={className}
        data-rhythm={Rhythm.Fold}
        denied={state === 'declined'}
        said={state === 'done' ? t.did[move] : state === 'declined' ? t.declined : t.moot}
        wrap={state === 'moot'}
        focusOnMount={answered}
        {...rest}
      >
        <AskNote>{state === 'moot' && said !== undefined ? said : title}</AskNote>
      </AskAnswered>
    )
  const answer = (yes: boolean) => {
    setAnswered(true)
    onAnswer?.(yes)
  }
  return (
    <AskCard
      icon={ICONS[move]}
      kicker={t.kicker}
      what={inOrder(t.ask[move](named, to, device.this))}
      className={className}
      data-rhythm={Rhythm.Card}
      {...rest}
    >
      {why !== undefined && <p className={s.why}>{why}</p>}
      {onAnswer !== undefined && (
        <AskFoot>
          <Button variant="quiet" disabled={busy} onClick={() => answer(false)}>
            {t.notNow}
          </Button>
          <Button variant={move === 'discard' ? 'danger' : 'signal'} busy={busy} onClick={() => answer(true)}>
            {t.button[move]}
          </Button>
        </AskFoot>
      )}
    </AskCard>
  )
}
