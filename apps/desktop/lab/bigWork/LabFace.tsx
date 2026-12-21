import type { ReactNode } from 'react'

import type { ThreadSnapshot } from '@althar/contracts'

import { CrewDock } from './CrewDock.tsx'
import { PlanFace } from './PlanFace.tsx'
import { RUN } from './run.ts'
import { lab, useLab } from './state.ts'
import { TasksFace } from './TasksFace.tsx'

/*
 * What the seams in the task's screen reach (vite.config.ts): the lead's task
 * gets a face of the lab's after its own (A's Tasks, C's Plan), and in B its
 * crew sits over its composer. Every other task is as the app draws it.
 */

const isRun = (taskId: string | undefined) => taskId === RUN.taskId

/** Whether the lead's task has the lab's face in this direction. */
export const labHasFace = (taskId: string | undefined) => isRun(taskId) && lab.get().direction !== 'b'

/** The task's faces, with the lab's after its own on the lead's task. */
export const labFaces = (taskId: string, own: ReadonlyArray<string>): ReadonlyArray<string> => (labHasFace(taskId) ? [...own, 'run'] : own)

/** The lab's face's name, as the direction calls it. */
export const labFaceName = (face: string): string | undefined =>
  face === 'run' ? (lab.get().direction === 'c' ? 'Plan' : 'Tasks') : undefined

/** The lab's face, as the direction draws it. */
export function LabFace({ snapshot }: { snapshot: ThreadSnapshot }) {
  const { direction, moment } = useLab()
  if (!isRun(snapshot.task.id)) return null
  return direction === 'c' ? <PlanFace moment={moment} /> : <TasksFace moment={moment} />
}

function LabComposer({ snapshot, composer }: { snapshot: ThreadSnapshot; composer: ReactNode }) {
  const { direction, moment } = useLab()
  if (direction !== 'b' || !isRun(snapshot.task.id)) return <>{composer}</>
  return (
    <>
      <CrewDock moment={moment} />
      {composer}
    </>
  )
}

/** The composer, with B's crew over it on the lead's task. */
export const labComposer = (snapshot: ThreadSnapshot, composer: ReactNode) => <LabComposer snapshot={snapshot} composer={composer} />
