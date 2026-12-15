import type { ComponentProps, ReactNode } from 'react'

import type { ThreadSnapshot } from '@althar/contracts'

import { TaskView } from './TaskView'
import { useTask } from './useTask'

/*
 * A task shown inside another screen, by its thread (TaskView's aside form): its conversation alone, with the composer every
 * task has, and no header, faces or keys of its own. An aside over its project's coordinator, an artifact's own chat in its
 * room, a chat open on the home: each screen says what goes over its composer, from the task as read (`bar`).
 */

type Aside = NonNullable<ComponentProps<typeof TaskView>['aside']>

export function TaskAside({
  threadId,
  onBack,
  onOpenTask,
  bar,
  notice,
  artifact,
  own,
}: {
  threadId: string
  onBack: () => void
  /** Opens another task, by its thread: one its lead started, from its thread's line. */
  onOpenTask?: (threadId: string) => void
  /** Its moves, over its composer, from the task as read; nothing while it isn't. */
  bar?: (snapshot: ThreadSnapshot) => ReactNode
  /** Why a move on it didn't go through, over its composer. */
  notice?: ReactNode
  artifact?: Aside['artifact']
  /** A chat of its own, on no project: its lead speaks as itself, not as the coordinator. */
  own?: boolean
}) {
  const model = useTask(threadId)
  const snapshot = model.snapshot
  return (
    <TaskView
      model={model}
      onBack={onBack}
      {...(onOpenTask === undefined ? {} : { onOpenTask })}
      aside={{
        bar: bar === undefined || snapshot === null ? null : bar(snapshot),
        ...(notice === undefined ? {} : { notice }),
        ...(artifact === undefined ? {} : { artifact }),
        ...(own === true ? { own } : {}),
      }}
    />
  )
}
