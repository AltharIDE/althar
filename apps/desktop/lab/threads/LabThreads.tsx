import type { Room } from '@althar/ui/foundations'

import { CaptainsDirection } from './CaptainsDirection.tsx'
import { CoordinatorDirection } from './CoordinatorDirection.tsx'
import { useLab } from './state.ts'
import { ThreadsDirection } from './ThreadsDirection.tsx'
import { WhereDirection } from './WhereDirection.tsx'
import s from './LabThreads.module.css'

/*
 * A project's Threads view, as the lab draws it (vite.config.ts's seams put it
 * beside Tasks): each direction's. Direction C keeps the project's home on
 * the view, the coordinator's conversation beside its threads, so the
 * project's screen draws the home and asks for the pane alone.
 */

/** The view the seams add to the kit's Room, which its type doesn't know. */
const THREADS = 'threads' as Room

export function LabThreads({ projectId, onTask }: { projectId: string; onTask: (threadId: string) => void }) {
  const { direction } = useLab()
  return (
    <div className={s.view}>
      {direction === 'a' ? (
        <ThreadsDirection onTask={onTask} />
      ) : direction === 'b' ? (
        <CaptainsDirection projectId={projectId} onTask={onTask} />
      ) : (
        <WhereDirection onTask={onTask} />
      )}
    </div>
  )
}

/** Direction C's threads, where the board is beside the coordinator's conversation. */
export function LabThreadsPane({ onTask }: { projectId: string; onTask: (threadId: string) => void }) {
  return <CoordinatorDirection onTask={onTask} />
}

/** Whether the view is the home, with the threads where the board is: direction C's. */
export const useLabHome = (room: Room): boolean => {
  const { direction } = useLab()
  return room === THREADS && direction === 'c'
}
