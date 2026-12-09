import type { ComponentType } from 'react'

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
  return cards()
}
