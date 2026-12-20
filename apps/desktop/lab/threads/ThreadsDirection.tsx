import { useState } from 'react'

import { BackCrumb } from '@althar/ui/chrome'
import { Composer } from '@althar/ui/composer'
import { Caret, IconButton } from '@althar/ui/primitives'

import { Conversation, Gist, MadeChips, StandingMark, startThread, useOpenThread, useThreads } from './ThreadParts.tsx'
import { ageOf, agoOf, type LabThread } from './threads.ts'
import s from './ThreadsDirection.module.css'

/*
 * A: Threads. The project's ongoing threads as a list, Claude's projects'
 * chats and T3 Code's inbox: what waits on you and what's at work on top,
 * then the rest by their last word, and those quiet for two weeks folded
 * under Resting, back on top as soon as something happens in one. Each is a
 * conversation of its own with the coordinator's tools (dispatch a task,
 * make an artifact, set up an automation), never on the board: it rests
 * between turns instead of settling. Start one by writing at the top; open
 * one and it takes the view, its line of where it's at over its
 * conversation.
 */

const GROUPS = [
  { key: 'yours', name: 'Needs you' },
  { key: 'working', name: 'Working' },
  { key: 'idle', name: 'Idle' },
] as const

export function ThreadsDirection({ onTask }: { onTask: (threadId: string) => void }) {
  const threads = useThreads()
  const [openId, setOpen] = useOpenThread('a')
  const open = threads.find((one) => one.id === openId)
  if (open !== undefined) return <OpenThread thread={open} onBack={() => setOpen(null)} onTask={onTask} />
  return <ThreadList threads={threads} onOpen={setOpen} onTask={onTask} />
}

function ThreadList({
  threads,
  onOpen,
  onTask,
}: {
  threads: ReadonlyArray<LabThread>
  onOpen: (id: string) => void
  onTask: (threadId: string) => void
}) {
  const [words, setWords] = useState('')
  const [restingOpen, setRestingOpen] = useState(false)
  const resting = threads.filter((one) => one.standing === 'resting')
  const start = (text: string) => {
    if (text.trim() === '') return
    setWords('')
    onOpen(startThread(text).id)
  }
  return (
    <div className={s.view} data-direction="a">
      <div className={s.column}>
        <div className={s.start}>
          <Composer value={words} onChange={setWords} onSubmit={start} placeholder="Start a thread about something you’ll come back to" />
        </div>
        {threads.length === 0 ? (
          <Empty onStart={start} />
        ) : (
          <>
            {GROUPS.map((group) => {
              const these = threads.filter((one) => one.standing === group.key)
              if (these.length === 0) return null
              return (
                <section key={group.key} className={s.group} aria-label={group.name}>
                  <h2 className={s.groupName}>{group.name}</h2>
                  <ul className={s.rows}>
                    {these.map((thread) => (
                      <Row key={thread.id} thread={thread} onOpen={() => onOpen(thread.id)} onTask={onTask} />
                    ))}
                  </ul>
                </section>
              )
            })}
            {resting.length > 0 && (
              <section className={s.group} aria-label="Resting">
                <button type="button" className={s.fold} aria-expanded={restingOpen} onClick={() => setRestingOpen(!restingOpen)}>
                  <Caret open={restingOpen} />
                  Resting
                  <span className={s.count}>{resting.length}</span>
                </button>
                {restingOpen && (
                  <ul className={s.rows}>
                    {resting.map((thread) => (
                      <Row key={thread.id} thread={thread} onOpen={() => onOpen(thread.id)} onTask={onTask} />
                    ))}
                  </ul>
                )}
              </section>
            )}
          </>
        )}
      </div>
    </div>
  )
}

function Row({ thread, onOpen, onTask }: { thread: LabThread; onOpen: () => void; onTask: (threadId: string) => void }) {
  return (
    <li className={s.row} data-standing={thread.standing}>
      <button type="button" className={s.rowButton} onClick={onOpen} aria-label={thread.title} />
      <StandingMark standing={thread.standing} />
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
      <span className={s.hover}>
        <IconButton icon="archive" size="small" label="Rest it" />
      </span>
    </li>
  )
}

function OpenThread({ thread, onBack, onTask }: { thread: LabThread; onBack: () => void; onTask: (threadId: string) => void }) {
  const [whereOpen, setWhereOpen] = useState(false)
  return (
    <div className={s.open} data-direction="a">
      <div className={s.bar}>
        <BackCrumb to="Threads" onBack={onBack} title={thread.title} onRename={() => undefined} />
        <span className={s.barGap} />
        <MadeChips made={thread.made} onTask={onTask} />
      </div>
      <button type="button" className={s.where} aria-expanded={whereOpen} onClick={() => setWhereOpen(!whereOpen)}>
        <span className={s.whereName}>Where it’s at</span>
        <span className={s.whereText} data-open={whereOpen || undefined}>
          {thread.at}
        </span>
        <span className={s.whereKept}>{agoOf(thread.kept)}</span>
        <Caret open={whereOpen} />
      </button>
      {whereOpen && (
        <div className={s.whereMore}>
          {thread.next !== null && (
            <p>
              <span className={s.whereLabel}>Next</span> {thread.next}
            </p>
          )}
          {thread.decided.length > 0 && (
            <p>
              <span className={s.whereLabel}>Decided</span> {thread.decided.join('; ')}
            </p>
          )}
          {thread.open.length > 0 && (
            <p>
              <span className={s.whereLabel}>Open</span> {thread.open.join(' ')}
            </p>
          )}
        </div>
      )}
      <Conversation thread={thread} onBack={onBack} />
    </div>
  )
}

const SEEDS = ['Plan the launch', 'Keep an eye on what people say', 'Find a designer', 'Pricing']

function Empty({ onStart }: { onStart: (text: string) => void }) {
  return (
    <div className={s.empty}>
      <p className={s.emptyTitle}>Keep what you come back to</p>
      <p className={s.emptyText}>
        A launch, the brand, hiring: each in a thread that remembers it, rests between turns, and starts a task when something should be
        built.
      </p>
      <div className={s.seeds}>
        {SEEDS.map((seed) => (
          <button key={seed} type="button" className={s.seed} onClick={() => onStart(seed)}>
            {seed}
          </button>
        ))}
      </div>
    </div>
  )
}
