import { useState } from 'react'

import { BackCrumb } from '@althar/ui/chrome'
import { Composer } from '@althar/ui/composer'
import { FieldArea, LiveDot, Segmented } from '@althar/ui/primitives'

import { Conversation, MadeChips, STANDING, useOpenThread, useThreads } from './ThreadParts.tsx'
import { agoOf, DAY, type LabThread, NOW } from './threads.ts'
import s from './WhereDirection.module.css'

/*
 * D: where things are, after Linear's project updates and Basecamp's
 * check-ins: state first, talk second. Each thread is a page its agent
 * keeps, rewritten after every turn: where it's at, what's next, what's
 * decided, what's open, and what it said before, so how it moved reads down
 * the page. The view is all of them as one document, what changed since you
 * last looked on top, those at rest a line each at its foot. Open one and
 * its page shows first; its conversation is its other face, a switch away,
 * and what you write under the page goes there. You can put the page right
 * yourself: its agent reads it as it stands.
 */

type Face = 'page' | 'talk'

/** The day the person last looked, as the catch-up names it. */
const LOOKED = new Date(NOW - 3 * DAY).toLocaleDateString('en-GB', { weekday: 'long' })

export function WhereDirection({ onTask }: { onTask: (threadId: string) => void }) {
  const threads = useThreads()
  const [openId, setOpen] = useOpenThread('d')
  const open = threads.find((one) => one.id === openId)
  if (open !== undefined) return <ThreadPage key={open.id} thread={open} onBack={() => setOpen(null)} onTask={onTask} />
  return <Overview threads={threads} onOpen={setOpen} onTask={onTask} />
}

function Standing({ thread }: { thread: LabThread }) {
  return (
    <span className={s.standing} data-standing={thread.standing}>
      {thread.standing === 'yours' ? <LiveDot signal /> : thread.standing === 'working' ? <LiveDot /> : null}
      {thread.standing === 'yours' || thread.standing === 'working' ? STANDING[thread.standing] : agoOf(thread.last)}
    </span>
  )
}

function Overview({
  threads,
  onOpen,
  onTask,
}: {
  threads: ReadonlyArray<LabThread>
  onOpen: (id: string) => void
  onTask: (threadId: string) => void
}) {
  const moving = threads.filter((one) => one.standing !== 'resting')
  const resting = threads.filter((one) => one.standing === 'resting')
  const changed = threads.filter((one) => one.news !== undefined)
  return (
    <div className={s.view} data-direction="d">
      <div className={s.page}>
        <h1 className={s.pageTitle}>Where things are</h1>
        {threads.length === 0 ? (
          <p className={s.none}>
            Each thread you keep gets a page here: where it’s at, what’s next, what’s decided. Its agent rewrites it after every turn. Tell
            the coordinator something worth keeping, or start one from a thread’s page.
          </p>
        ) : (
          <>
            {changed.length > 0 && (
              <section className={s.since} aria-label={`Since ${LOOKED}`}>
                <h2 className={s.sinceTitle}>Since {LOOKED}</h2>
                <ul className={s.sinceList}>
                  {changed.map((thread) => (
                    <li key={thread.id}>
                      <button type="button" className={s.sinceName} onClick={() => onOpen(thread.id)}>
                        {thread.title}
                      </button>{' '}
                      <span className={s.sinceText}>{thread.news}</span>
                    </li>
                  ))}
                </ul>
              </section>
            )}
            {moving.map((thread) => (
              <article key={thread.id} className={s.entry} data-standing={thread.standing}>
                <header className={s.entryHead}>
                  <h2 className={s.entryTitle}>
                    <button type="button" onClick={() => onOpen(thread.id)}>
                      {thread.title}
                    </button>
                  </h2>
                  <Standing thread={thread} />
                </header>
                <p className={s.at}>{thread.at}</p>
                <dl className={s.facts}>
                  {thread.yours !== null && (
                    <>
                      <dt>You</dt>
                      <dd className={s.yours}>{thread.yours}</dd>
                    </>
                  )}
                  {thread.next !== null && (
                    <>
                      <dt>Next</dt>
                      <dd>{thread.next}</dd>
                    </>
                  )}
                  {thread.open.length > 0 && (
                    <>
                      <dt>Open</dt>
                      <dd>{thread.open.join(' ')}</dd>
                    </>
                  )}
                </dl>
                {thread.made.length > 0 && (
                  <div className={s.entryMade}>
                    <MadeChips made={thread.made} onTask={onTask} />
                  </div>
                )}
              </article>
            ))}
            {resting.length > 0 && (
              <section className={s.resting} aria-label="Resting">
                <h2 className={s.restingTitle}>Resting</h2>
                <ul className={s.restingList}>
                  {resting.map((thread) => (
                    <li key={thread.id}>
                      <button type="button" className={s.restingName} onClick={() => onOpen(thread.id)}>
                        {thread.title}
                      </button>
                      <span className={s.restingAt}>{thread.at}</span>
                    </li>
                  ))}
                </ul>
              </section>
            )}
          </>
        )}
      </div>
    </div>
  )
}

/** A thread open: its page first, its conversation a switch away. */
function ThreadPage({ thread, onBack, onTask }: { thread: LabThread; onBack: () => void; onTask: (threadId: string) => void }) {
  const [face, setFace] = useState<Face>(thread.standing === 'yours' ? 'talk' : 'page')
  const [at, setAt] = useState(thread.at)
  const [editing, setEditing] = useState(false)
  const [words, setWords] = useState('')
  return (
    <div className={s.open} data-direction="d">
      <div className={s.bar}>
        <BackCrumb to="Where things are" onBack={onBack} title={thread.title} onRename={() => undefined} />
        <Segmented<Face>
          label="Its face"
          value={face}
          onChange={setFace}
          options={[
            { value: 'page', label: 'Page' },
            {
              value: 'talk',
              label: 'Conversation',
              ...(thread.standing === 'yours'
                ? { dot: 'yours' as const, dotLabel: 'needs you' }
                : thread.standing === 'working'
                  ? { dot: 'live' as const, dotLabel: 'at work' }
                  : {}),
            },
          ]}
        />
        <span className={s.barGap} />
        <Standing thread={thread} />
      </div>
      {face === 'talk' ? (
        <Conversation thread={thread} onBack={onBack} />
      ) : (
        <div className={s.pageFace}>
          <div className={s.pageScroll}>
            <div className={s.page}>
              <p className={s.kept}>Kept by the thread {agoOf(thread.kept)}</p>
              <section className={s.part}>
                <h2 className={s.partName}>Where it’s at</h2>
                {editing ? (
                  <FieldArea
                    rows={3}
                    value={at}
                    autoFocus
                    onChange={(event) => setAt(event.target.value)}
                    onBlur={() => setEditing(false)}
                    aria-label="Where it’s at"
                  />
                ) : (
                  <button type="button" className={s.editable} onClick={() => setEditing(true)} title="Put it right">
                    {at}
                  </button>
                )}
              </section>
              {thread.next !== null && (
                <section className={s.part}>
                  <h2 className={s.partName}>Next</h2>
                  <p className={s.partText}>{thread.next}</p>
                </section>
              )}
              {thread.decided.length > 0 && (
                <section className={s.part}>
                  <h2 className={s.partName}>Decided</h2>
                  <ul className={s.partList}>
                    {thread.decided.map((one) => (
                      <li key={one}>{one}</li>
                    ))}
                  </ul>
                </section>
              )}
              {thread.open.length > 0 && (
                <section className={s.part}>
                  <h2 className={s.partName}>Open</h2>
                  <ul className={s.partList}>
                    {thread.open.map((one) => (
                      <li key={one}>{one}</li>
                    ))}
                  </ul>
                </section>
              )}
              {thread.made.length > 0 && (
                <section className={s.part}>
                  <h2 className={s.partName}>What it started</h2>
                  <MadeChips made={thread.made} onTask={onTask} />
                </section>
              )}
              {thread.was !== undefined && thread.was.length > 0 && (
                <section className={s.part}>
                  <h2 className={s.partName}>Before</h2>
                  <ol className={s.was}>
                    {thread.was.map(([minutes, text]) => (
                      <li key={minutes}>
                        <span className={s.wasWhen}>{agoOf(minutes)}</span>
                        <span className={s.wasText}>{text}</span>
                      </li>
                    ))}
                  </ol>
                </section>
              )}
            </div>
          </div>
          <div className={s.dock}>
            <Composer
              value={words}
              onChange={setWords}
              onSubmit={() => {
                setWords('')
                setFace('talk')
              }}
              placeholder={`Tell ${thread.title} something`}
            />
          </div>
        </div>
      )}
    </div>
  )
}
