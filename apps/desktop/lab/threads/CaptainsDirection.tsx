import { useNavigate } from '@tanstack/react-router'
import { type ReactNode, useState } from 'react'

import { BackCrumb } from '@althar/ui/chrome'
import { Icon, ProjectMark } from '@althar/ui/foundations'
import { Field, LiveDot } from '@althar/ui/primitives'

import { Conversation, MadeChips, startThread, useOpenThread, useThreads } from './ThreadParts.tsx'
import { agoOf, type LabThread } from './threads.ts'
import s from './CaptainsDirection.module.css'

/*
 * B: Captains, after Capy's. A captain is a long-lived agent for one area of
 * the project (marketing, hiring, the brand), with the coordinator's tools:
 * few of them, named by what they look after, never finished. Between turns
 * it sleeps; it wakes when you write, when its crew (the tasks it started)
 * finishes, or on its rhythm (an automation that wakes it). It keeps its own
 * notes, where it's at, what's next, what's decided and what's open, and
 * rewrites them after each turn. The coordinator is the first of them: the
 * one that leads the board, in Tasks. Open a captain and it takes the view
 * as the home does: its conversation, and its notes beside it.
 */

/** How a captain stands, in a word or two: asleep is the usual. */
const standingOf = (captain: LabThread): ReactNode =>
  captain.standing === 'yours' ? (
    <span className={s.standing} data-yours>
      <LiveDot signal /> Needs you
    </span>
  ) : captain.standing === 'working' ? (
    <span className={s.standing} data-working>
      <LiveDot /> At work
    </span>
  ) : (
    <span className={s.standing}>Asleep, {agoOf(captain.last).replace(' ago', '')}</span>
  )

export function CaptainsDirection({ projectId, onTask }: { projectId: string; onTask: (threadId: string) => void }) {
  const captains = useThreads()
  const [openId, setOpen] = useOpenThread('b')
  const open = captains.find((one) => one.id === openId)
  if (open !== undefined) return <Captain captain={open} onBack={() => setOpen(null)} onTask={onTask} />
  return <Roster projectId={projectId} captains={captains} onOpen={setOpen} />
}

function Roster({ projectId, captains, onOpen }: { projectId: string; captains: ReadonlyArray<LabThread>; onOpen: (id: string) => void }) {
  const navigate = useNavigate()
  return (
    <div className={s.view} data-direction="b">
      <div className={s.grid}>
        <button
          type="button"
          className={s.card}
          data-coordinator
          onClick={() => void navigate({ to: '/projects/$projectId', params: { projectId }, search: { room: 'both' as never } })}
        >
          <span className={s.head}>
            <span className={s.althar}>
              <Icon name="agents" size={16} />
            </span>
            <span className={s.names}>
              <span className={s.name}>Coordinator</span>
              <span className={s.mandate}>Leads the board, in Tasks</span>
            </span>
            <span className={s.standing} data-working>
              <LiveDot /> 3 tasks
            </span>
          </span>
          <span className={s.facts}>
            <span className={s.fact}>
              <span className={s.factName}>Now</span>
              <span className={s.factText}>SSH workers come back after sleep; a review’s findings at a glance; the landing page.</span>
            </span>
          </span>
        </button>
        {captains.map((captain) => (
          <button key={captain.id} type="button" className={s.card} data-standing={captain.standing} onClick={() => onOpen(captain.id)}>
            <span className={s.head}>
              <ProjectMark seed={captain.id} ink={captain.ink} size={28} />
              <span className={s.names}>
                <span className={s.name}>{captain.area}</span>
                <span className={s.mandate}>{captain.title}</span>
              </span>
              {standingOf(captain)}
            </span>
            <span className={s.facts}>
              <span className={s.fact}>
                <span className={s.factName}>Now</span>
                <span className={s.factText}>{captain.standing === 'working' && captain.doing !== null ? captain.doing : captain.at}</span>
              </span>
              {captain.yours !== null ? (
                <span className={s.fact} data-yours>
                  <span className={s.factName}>You</span>
                  <span className={s.factText}>{captain.yours}</span>
                </span>
              ) : (
                captain.next !== null && (
                  <span className={s.fact}>
                    <span className={s.factName}>Next</span>
                    <span className={s.factText}>{captain.next}</span>
                  </span>
                )
              )}
            </span>
            {(captain.wakes !== null || captain.made.some((one) => one.kind === 'task' && one.live === true)) && (
              <span className={s.foot}>
                {captain.made
                  .filter((one) => one.kind === 'task' && one.live === true)
                  .map((one) => (
                    <span key={one.title} className={s.footFact}>
                      <Icon name="work" size={12} /> {one.title}
                    </span>
                  ))}
                {captain.wakes !== null && (
                  <span className={s.footFact}>
                    <Icon name="clock" size={12} /> Wakes {captain.wakes}
                  </span>
                )}
              </span>
            )}
          </button>
        ))}
        <NewCaptain onStart={(area, words) => onOpen(startThread(words, area).id)} />
      </div>
    </div>
  )
}

function NewCaptain({ onStart }: { onStart: (area: string, words: string) => void }) {
  const [area, setArea] = useState('')
  return (
    <form
      className={s.new}
      onSubmit={(event) => {
        event.preventDefault()
        if (area.trim() !== '')
          onStart(area.trim(), `You look after ${area.trim().toLowerCase()} for althar. Start by asking me what matters.`)
      }}
    >
      <span className={s.newTitle}>
        <Icon name="plus" size={14} /> A captain for…
      </span>
      <Field
        value={area}
        onChange={(event) => setArea(event.target.value)}
        placeholder="Marketing, hiring, the brand"
        aria-label="Its area"
      />
    </form>
  )
}

/** A captain open: its conversation, and its notes beside it. */
function Captain({ captain, onBack, onTask }: { captain: LabThread; onBack: () => void; onTask: (threadId: string) => void }) {
  const crew = captain.made.filter((one) => one.kind === 'task')
  const rhythm = captain.made.filter((one) => one.kind === 'automation')
  const made = captain.made.filter((one) => one.kind === 'artifact')
  return (
    <div className={s.open} data-direction="b">
      <div className={s.bar}>
        <BackCrumb to="Captains" onBack={onBack} title={captain.area} onRename={() => undefined} />
        <ProjectMark seed={captain.id} ink={captain.ink} size={18} />
        <span className={s.barGap} />
        {standingOf(captain)}
      </div>
      <div className={s.panes}>
        <Conversation thread={captain} onBack={onBack} />
        <aside className={s.notes} aria-label="Its notes">
          <p className={s.notesKept}>Its notes, kept {agoOf(captain.kept)}</p>
          <Note name="Where it’s at">{captain.at}</Note>
          {captain.next !== null && <Note name="Next">{captain.next}</Note>}
          {captain.decided.length > 0 && (
            <Note name="Decided">
              <ul>
                {captain.decided.map((one) => (
                  <li key={one}>{one}</li>
                ))}
              </ul>
            </Note>
          )}
          {captain.open.length > 0 && (
            <Note name="Open">
              <ul>
                {captain.open.map((one) => (
                  <li key={one}>{one}</li>
                ))}
              </ul>
            </Note>
          )}
          {crew.length > 0 && (
            <Note name="Its crew">
              <MadeChips made={crew} onTask={onTask} />
            </Note>
          )}
          {rhythm.length > 0 && (
            <Note name="Its rhythm">
              <MadeChips made={rhythm} />
            </Note>
          )}
          {made.length > 0 && (
            <Note name="It made">
              <MadeChips made={made} />
            </Note>
          )}
        </aside>
      </div>
    </div>
  )
}

function Note({ name, children }: { name: string; children: ReactNode }) {
  return (
    <section className={s.note}>
      <h3 className={s.noteName}>{name}</h3>
      <div className={s.noteText}>{children}</div>
    </section>
  )
}
