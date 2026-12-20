import { BoardColumn, BoardEmpty, BoardList, Board } from '@althar/ui/board'
import { BackCrumb } from '@althar/ui/chrome'
import { BoardLane } from '@althar/ui/foundations'

import { Conversation, Gist, MadeChips, useOpenThread, useThreads } from './ThreadParts.tsx'
import { ageOf, type LabThread, type Standing } from './threads.ts'
import s from './CoordinatorDirection.module.css'

/*
 * C: the coordinator's threads, after Claude's projects as redesigned: one
 * conversation that leads, and the threads it keeps. The view is the
 * project's home, the coordinator's conversation as it is in Tasks, with
 * the board of its threads where the board of tasks is, their lanes as the
 * task board's: Idle where Up next is, Working, Needs you, and Resting
 * where Settled is. You talk to the coordinator: what is worth keeping it
 * puts in a thread, new or one already about it, and it hears what the
 * threads report, not their every step, so "what's new?" is answered from
 * all of them. Open one and it takes the board's place, to look in or talk
 * to it directly; the coordinator's conversation stays beside it.
 */

/** The task board's lanes, as the threads stand in them. */
const LANES: ReadonlyArray<{ readonly lane: BoardLane; readonly standing: Standing; readonly name: string; readonly empty: string }> = [
  { lane: BoardLane.Next, standing: 'idle', name: 'Idle', empty: 'Threads rest here between turns.' },
  { lane: BoardLane.Running, standing: 'working', name: 'Working', empty: 'A thread whose agent is at it.' },
  { lane: BoardLane.Yours, standing: 'yours', name: 'Needs you', empty: 'A pick or a question a thread waits on.' },
  { lane: BoardLane.Settled, standing: 'resting', name: 'Resting', empty: 'Quiet for two weeks; back as anything happens.' },
]

const NAMES = Object.fromEntries(LANES.map((one) => [one.lane, one.name])) as Record<BoardLane, string>

export function CoordinatorDirection({ onTask }: { onTask: (threadId: string) => void }) {
  const threads = useThreads()
  const [openId, setOpen] = useOpenThread('c')
  const open = threads.find((one) => one.id === openId)
  if (open !== undefined)
    return (
      <div className={s.open} data-direction="c">
        <div className={s.bar}>
          <BackCrumb to="Threads" onBack={() => setOpen(null)} title={open.title} onRename={() => undefined} />
        </div>
        <Conversation thread={open} onBack={() => setOpen(null)} />
      </div>
    )
  return (
    <div className={s.pane} data-direction="c">
      <Board label="Threads" defaultFolds={{ collapsed: [BoardLane.Settled], opened: [] }} version={threads}>
        {LANES.map(({ lane, standing, empty }) => {
          const these = threads.filter((one) => one.standing === standing)
          return (
            <BoardColumn key={lane} lane={lane} count={these.length} text={{ lane: NAMES }} empty={<BoardEmpty title={empty} />}>
              {these.length > 0 && (
                <BoardList>
                  {these.map((thread) => (
                    <ThreadCard key={thread.id} thread={thread} onOpen={() => setOpen(thread.id)} onTask={onTask} />
                  ))}
                </BoardList>
              )}
            </BoardColumn>
          )
        })}
      </Board>
    </div>
  )
}

function ThreadCard({ thread, onOpen, onTask }: { thread: LabThread; onOpen: () => void; onTask: (threadId: string) => void }) {
  return (
    <article className={s.card} data-move={thread.id} data-standing={thread.standing}>
      <button type="button" className={s.cardButton} onClick={onOpen} aria-label={thread.title} />
      <span className={s.title}>{thread.title}</span>
      <span className={s.age}>{thread.standing === 'working' ? 'now' : ageOf(thread.last)}</span>
      <span className={s.gist}>
        <Gist thread={thread} />
      </span>
      {thread.made.some((one) => one.live === true) && (
        <span className={s.chips}>
          <MadeChips made={thread.made} live onTask={onTask} />
        </span>
      )}
    </article>
  )
}
