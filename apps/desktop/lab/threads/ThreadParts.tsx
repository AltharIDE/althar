import { type ReactNode, useState, useSyncExternalStore } from 'react'

import { Icon, type IconName } from '@althar/ui/foundations'
import { LiveDot } from '@althar/ui/primitives'

import { TaskAside } from '../../src/renderer/features/task/TaskAside'
import { startedThreads } from './started.ts'
import { useLab } from './state.ts'
import { type LabThread, type Made, ordered, type Standing } from './threads.ts'
import { threadsNow } from './world.ts'
import s from './ThreadParts.module.css'

/*
 * What the directions share: the project's threads as the bar's crowd has
 * them, with those started on the page; which one is open, kept per
 * direction across reloads; a thread's conversation, the app's own (a task's
 * in its aside form, with the composer every task has); and the small marks
 * a thread's standing and what it started are said with.
 */

export { startThread } from './started.ts'

/** The project's threads, as the lab has them now, in a list's order. */
export const useThreads = (): ReadonlyArray<LabThread> => {
  const { crowd } = useLab()
  const made = useSyncExternalStore(startedThreads.subscribe, startedThreads.get)
  void crowd
  return ordered([...made, ...threadsNow()])
}

/** The thread open in a direction, kept across reloads; null for the list. */
export const useOpenThread = (direction: string) => {
  const key = `threads-lab:open:${direction}`
  const [open, setOpen] = useState<string | null>(() => {
    const asked = new URLSearchParams(window.location.search).get('open')
    return asked === null ? window.localStorage.getItem(key) : asked === '' ? null : asked
  })
  const set = (id: string | null) => {
    setOpen(id)
    if (id === null) window.localStorage.removeItem(key)
    else window.localStorage.setItem(key, id)
  }
  return [open, set] as const
}

/** A thread's conversation: the app's own, as an aside's is, with what the direction puts over its composer. */
export function Conversation({ thread, onBack, bar }: { thread: LabThread; onBack: () => void; bar?: ReactNode }) {
  return (
    <div className={s.conversation}>
      <TaskAside key={thread.id} threadId={thread.id} onBack={onBack} bar={() => bar ?? null} />
    </div>
  )
}

/** A thread's standing as a mark: violet where it waits on you, live while its agent works, nothing at rest. */
export function StandingMark({ standing }: { standing: Standing }) {
  return (
    <span className={s.mark} aria-hidden>
      {standing === 'yours' ? <LiveDot signal /> : standing === 'working' ? <LiveDot /> : null}
    </span>
  )
}

/** The words for a standing, said beside its mark. */
export const STANDING: Record<Standing, string> = { yours: 'Needs you', working: 'Working', idle: 'Idle', resting: 'Resting' }

const MADE_ICON: Record<Made['kind'], IconName> = { task: 'work', artifact: 'canvas', automation: 'automation' }

/**
 * What a thread started, one quiet chip each: its icon, its name, how it stands. `live` keeps only what is under way beneath
 * it, as a list says it: a task at work by its name, an automation by when it wakes the thread.
 */
export function MadeChips({
  made,
  live = false,
  onTask,
}: {
  made: ReadonlyArray<Made>
  live?: boolean
  /** Opens a task it started, by its thread. */
  onTask?: (threadId: string) => void
}) {
  const shown = live ? made.filter((one) => one.live === true) : made
  if (shown.length === 0) return null
  return (
    <span className={s.made}>
      {shown.map((one) => {
        const inside = (
          <>
            <Icon name={MADE_ICON[one.kind]} size={12} />
            <span className={s.chipName}>{live && one.kind === 'automation' ? one.now : one.title}</span>
            {!live && <span className={s.chipNow}>{one.now}</span>}
          </>
        )
        const opens = one.threadId
        return onTask !== undefined && opens !== undefined ? (
          <button
            key={one.title}
            type="button"
            className={s.chip}
            data-live={one.live || undefined}
            title={`${one.title}: ${one.now}`}
            onClick={(event) => {
              event.stopPropagation()
              onTask(opens)
            }}
          >
            {inside}
          </button>
        ) : (
          <span key={one.title} className={s.chip} data-live={one.live || undefined} title={`${one.title}: ${one.now}`}>
            {inside}
          </span>
        )
      })}
    </span>
  )
}

/** A thread's line under its name: what waits on you, what it's doing, or where it's at. */
export function Gist({ thread }: { thread: LabThread }) {
  if (thread.standing === 'yours' && thread.yours !== null) return <span className={s.yours}>{thread.yours}</span>
  if (thread.standing === 'working' && thread.doing !== null) return <span className={s.doing}>{thread.doing}</span>
  return <span className={s.at}>{thread.at}</span>
}
