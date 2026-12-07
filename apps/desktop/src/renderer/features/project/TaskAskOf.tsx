import { useState } from 'react'

import { TaskAsk } from '@althar/ui/coordinator'
import { Problem } from '@althar/ui/primitives'

import { messageOf } from '../../data/client'
import { opens } from '../../data/intent'
import { useServices } from '../../data/Services'
import type { TaskAskContent } from '../../shared/thread/thread'
import s from './TaskAskOf.module.css'

/*
 * The coordinator's card asking the person to stop, hold, restart, settle or
 * accept a task, or answer its stuck step, as the runtime keeps it: its button does it as the task's own would,
 * Not now leaves it, and its title opens the task. What was pressed stays
 * pressed until the card comes back answered; what couldn't be done is said
 * under it.
 */

export const text = {
  failed: (why: string) => `That didn’t go through. ${why}`,
}

export function TaskAskOf({
  ask,
  itemId,
  onOpen,
}: {
  ask: TaskAskContent
  /** The card's item, which answering it names. */
  itemId: string
  /** Opens the task, by its thread. */
  onOpen: (threadId: string) => void
}) {
  const { client } = useServices()
  // Pressed, until the card comes back changed: by what it was then.
  const [busy, setBusy] = useState<TaskAskContent | null>(null)
  const [error, setError] = useState<string | null>(null)
  const answer = (yes: boolean) => {
    setError(null)
    setBusy(ask)
    client.answerTaskAsk({ itemId, yes }).then(
      () => undefined,
      (failure: unknown) => {
        setBusy(null)
        setError(messageOf(failure))
      },
    )
  }
  return (
    <>
      <TaskAsk
        title={ask.title}
        move={ask.move}
        {...(ask.to === undefined ? {} : { to: ask.to })}
        {...(ask.why === null ? {} : { why: ask.why })}
        state={ask.state}
        {...(ask.said === null ? {} : { said: ask.said })}
        busy={busy === ask}
        onAnswer={answer}
        {...opens(ask.threadId)}
        onOpen={() => onOpen(ask.threadId)}
      />
      {error !== null && <Problem className={s.failure}>{text.failed(error)}</Problem>}
    </>
  )
}
