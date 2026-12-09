import { type ComponentType, useEffect, useState } from 'react'

import { Icon } from '@althar/ui/foundations'
import type { AutomationStarter, AutomationsText, AutomationTile } from '@althar/ui/screens'

import { usePick } from '../state.ts'
import { AUTOMATIONS, NOW } from '../world.ts'
import s from './automations.module.css'

/*
 * 7 · Automations, with one or two. Today's is a small card adrift at the start of a wide page. Each direction keeps
 * the card as it is and gives the page around it a little life, never more than one band:
 *
 * A · Week: this week's days over the cards, each automation's runs where they fall, today's column lit, the next run
 *     a violet ring, one that paused itself struck through. Even one automation reads as a rhythm.
 * B · Ideas: while there's room in the row, the starters the empty page offers sit beside the cards, quiet and dashed,
 *     each one press from its form.
 * C · Wide: one or two get the page's width, as rows: the card's words in full, its schedule, and its last runs as a
 *     longer strip with their dates.
 * D · Ghost: beside the cards, one dashed tile where the next would go, writing out what one could ask, an idea at a
 *     time, as if typed. A press starts that one.
 * E · Posters: each card's top drawn as its week: seven columns, its days filled in the project's ink at its hour,
 *     today's column marked, its last runs as dots under their days.
 * F · Lately: the cards on the left, and the room on the right is what they did: their runs, newest first, a line each.
 */

interface Props {
  readonly automations: ReadonlyArray<AutomationTile>
  readonly onOpen: (id: string) => void
  readonly onNew?: ((starter?: string) => void) | undefined
  readonly starters: ReadonlyArray<AutomationStarter>
  readonly t: AutomationsText
  readonly Tile: ComponentType<{ one: AutomationTile; onOpen: (id: string) => void; t: AutomationsText }>
  readonly className: string
}

const DAYS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun']

/** A's week: Monday to Sunday of this week, each automation's day and hour on it. */
function Week({ automations }: { automations: ReadonlyArray<AutomationTile> }) {
  const now = new Date(NOW)
  const today = (now.getDay() + 6) % 7
  const known = AUTOMATIONS()
  return (
    <div className={s.week} aria-label="This week">
      {DAYS.map((day, index) => {
        const date = new Date(NOW + (index - today) * 86_400_000)
        return (
          <div key={day} className={s.day} data-today={index === today || undefined} data-past={index < today || undefined}>
            <span className={s.dayName}>
              {day} <span className={s.dayDate}>{date.getDate()}</span>
            </span>
            <span className={s.dayRuns}>
              {automations.map((one) => {
                const schedule = (known.find((each) => each.id === one.id) as { schedule?: { days?: number[]; at?: string } } | undefined)
                  ?.schedule
                const runsToday = schedule?.days?.includes((index + 1) % 7 === 0 ? 0 : index + 1) ?? false
                if (!runsToday) return null
                const next = !one.paused && index >= today
                return (
                  <span key={one.id} className={s.run} data-paused={one.paused || undefined} data-next={next || undefined} title={one.name}>
                    <i />
                    <span className={s.runAt}>{schedule?.at}</span>
                    <span className={s.runName}>{one.name}</span>
                  </span>
                )
              })}
            </span>
          </div>
        )
      })}
    </div>
  )
}

/** B's ideas: the starters, beside the cards while the row has room. */
function Ideas({ starters, onNew, room }: { starters: ReadonlyArray<AutomationStarter>; onNew: (starter?: string) => void; room: number }) {
  return (
    <>
      {starters.slice(0, room).map((one) => (
        <button key={one.id} type="button" className={s.idea} onClick={() => onNew(one.id)}>
          <span className={s.ideaTop}>
            <span className={s.ideaPlus} aria-hidden="true">
              <Icon name="plus" size={12} />
            </span>
            <span className={s.ideaName}>{one.name}</span>
          </span>
          <span className={s.ideaWhen}>
            <Icon name="clock" size={11} />
            {one.when}
          </span>
          <span className={s.ideaPrompt}>{one.prompt}</span>
        </button>
      ))}
    </>
  )
}

/* ---------- D · Ghost ---------- */

/** The tile where the next one goes: ideas written out one after another, as if typed. */
function Ghost({ starters, onNew }: { starters: ReadonlyArray<AutomationStarter>; onNew: (starter?: string) => void }) {
  const [index, setIndex] = useState(0)
  const [shown, setShown] = useState(0)
  const still = new URLSearchParams(window.location.search).has('shot')
  const idea = starters[index % Math.max(starters.length, 1)]
  const words = idea?.prompt ?? ''
  useEffect(() => {
    if (still || idea === undefined) return
    if (shown < words.length) {
      const id = window.setTimeout(() => setShown((n) => n + 1), 24)
      return () => window.clearTimeout(id)
    }
    const id = window.setTimeout(() => {
      setIndex((n) => n + 1)
      setShown(0)
    }, 2600)
    return () => window.clearTimeout(id)
  }, [shown, words, still, idea])
  if (idea === undefined) return null
  return (
    <button type="button" className={s.ghost} onClick={() => onNew(idea.id)}>
      <span className={s.ghostTop}>
        <span className={s.ghostPlus} aria-hidden="true">
          <Icon name="plus" size={13} />
        </span>
        <span className={s.ghostName}>{idea.name}</span>
        <span className={s.ghostWhen}>{idea.when}</span>
      </span>
      <span className={s.ghostPrompt} aria-live="off">
        {still ? words : words.slice(0, shown)}
        <i className={s.caret} aria-hidden="true" />
      </span>
      <span className={s.ghostFoot}>
        <span className={s.ghostDots} aria-hidden="true">
          {starters.map((one, i) => (
            <i key={one.id} data-on={i === index % starters.length || undefined} />
          ))}
        </span>
        <span className={s.ghostUse}>Start from this</span>
      </span>
    </button>
  )
}

/* ---------- E · Posters ---------- */

const scheduleOf = (id: string) =>
  (AUTOMATIONS().find((one) => (one as { id: string }).id === id) as { schedule?: { days?: number[]; at?: string } } | undefined)?.schedule

/** A card's top: its week, its days filled at its hour, today's marked, its last runs as dots under their days. */
function Poster({ one }: { one: AutomationTile }) {
  const schedule = scheduleOf(one.id)
  const today = (new Date(NOW).getDay() + 6) % 7
  const hour = Number((schedule?.at ?? '9:00').split(':')[0])
  const days = new Set((schedule?.days ?? []).map((day) => (day + 6) % 7))
  return (
    <span className={s.poster} data-paused={one.paused || undefined} aria-hidden="true">
      <span className={s.posterWeek}>
        {DAYS.map((day, i) => (
          <span key={day} className={s.posterDay} data-today={i === today || undefined}>
            <span className={s.posterCol}>
              {days.has(i) && (
                <i
                  className={s.posterRun}
                  style={{ top: `${(hour / 24) * 100}%` }}
                  data-next={!one.paused && i >= today ? '' : undefined}
                />
              )}
            </span>
            <span className={s.posterName}>{day[0]}</span>
          </span>
        ))}
      </span>
      <span className={s.posterAt}>{schedule?.at}</span>
    </span>
  )
}

/* ---------- F · Lately ---------- */

/** What they did, newest first: each run in a line, its automation named. */
function Lately({ automations }: { automations: ReadonlyArray<AutomationTile> }) {
  const runs = automations
    .flatMap((one) => one.runs.map((run, i) => ({ one, run, order: i })))
    .sort((a, b) => a.order - b.order)
    .slice(0, 8)
  return (
    <aside className={s.lately} aria-label="Lately">
      <h3 className={s.latelyHead}>Lately</h3>
      {runs.length === 0 ? (
        <p className={s.latelyNone}>Nothing has run yet.</p>
      ) : (
        <ol className={s.latelyList}>
          {runs.map(({ one, run }) => (
            <li key={`${one.id}-${run.id}`} className={s.latelyRun} data-state={run.state}>
              <i aria-hidden="true" />
              <span className={s.latelyAt}>{run.at}</span>
              <span className={s.latelyWords}>
                {automations.length > 1 && <b>{one.name} · </b>}
                {run.words}
              </span>
            </li>
          ))}
        </ol>
      )}
    </aside>
  )
}

export function LabAutomationCards({ automations, onOpen, onNew, starters, t, Tile, className }: Props) {
  const pick = usePick('automations')
  const few = automations.length <= 2
  const cards = (extra?: React.ReactNode, modifier?: string) => (
    <div className={`${className} ${modifier ?? ''}`}>
      {automations.map((one) => (
        <Tile key={one.id} one={one} onOpen={onOpen} t={t} />
      ))}
      {extra}
    </div>
  )
  if (pick === 'a' && few)
    return (
      <>
        <Week automations={automations} />
        {cards()}
      </>
    )
  if (pick === 'b' && few && onNew !== undefined)
    return cards(
      <>
        <Ideas starters={starters} onNew={onNew} room={3 - automations.length} />
      </>,
    )
  if (pick === 'c' && few) return cards(undefined, s.wide)
  if (pick === 'd' && few && onNew !== undefined) return cards(<Ghost starters={starters} onNew={onNew} />)
  if (pick === 'e' && few)
    return (
      <div className={`${className} ${s.posters}`}>
        {automations.map((one) => (
          <div key={one.id} className={s.posterCard}>
            <Poster one={one} />
            <Tile one={one} onOpen={onOpen} t={t} />
          </div>
        ))}
      </div>
    )
  if (pick === 'f' && few)
    return (
      <div className={s.withLately}>
        {cards(undefined, s.stack)}
        <Lately automations={automations} />
      </div>
    )
  return cards()
}
