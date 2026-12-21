import { useNavigate } from '@tanstack/react-router'
import { useState } from 'react'

import { Icon } from '@althar/ui/foundations'
import { Button, Popover } from '@althar/ui/primitives'
import { cx } from '../../../../packages/ui/src/lib/dom/cx'

import { act, useActs, useRun } from './acts.ts'
import { Mark, ORDER, Peek, WeekBar, WORD } from './Peek.tsx'
import { type Child, LANDING_ORDER, USAGE } from './run.ts'
import { type Moment, OPEN_AT_LOAD } from './state.ts'
import s from './CrewDock.module.css'

/*
 * B: the lead's conversation stays the main thing. Its crew is docked over
 * its composer: a chip for each task that needs the person, lands or runs,
 * most urgent first, and the rest folded into a count; Claude's week and its
 * pace at the end. A chip opens the task's peek above it, where the person
 * reads what it last said, answers it or messages it, after its turn or now.
 * In the thread, what a task tells its lead is a report line, not "From the
 * coordinator". Out of usage, and landing, the dock's first line is the
 * decision of the moment.
 */

const SHOWN = new Set(['asks', 'failed', 'conflict', 'ready', 'landing', 'working', 'held'])

function Chip({ one }: { one: Child }) {
  const navigate = useNavigate()
  const [open, setOpen] = useState(OPEN_AT_LOAD === one.slug)
  return (
    <Popover
      label={one.title}
      placement="above"
      align="start"
      width={440}
      open={open}
      onOpenChange={setOpen}
      trigger={
        <button
          type="button"
          className={cx(
            s.chip,
            s[`chip${one.standing === 'asks' || one.standing === 'failed' || one.standing === 'conflict' ? 'You' : ''}`],
          )}
          title={`${one.title}: ${WORD[one.standing]}`}
        >
          <Mark standing={one.standing} />
          <span className={s.chipName}>{one.short}</span>
          {one.moved !== undefined && (
            <span className={s.chipNote} title={`On GPT-6.2 Sol until ${one.moved.until}`}>
              Sol
            </span>
          )}
        </button>
      }
    >
      <Peek
        one={one}
        {...(one.helper ? {} : { onOpen: () => void navigate({ to: '/threads/$threadId', params: { threadId: `th_${one.slug}` } }) })}
      />
    </Popover>
  )
}

/** The rest, folded: how many wait and how many landed, which opens into their chips. */
function Rest({ rest }: { rest: ReadonlyArray<Child> }) {
  const [open, setOpen] = useState(false)
  if (rest.length === 0) return null
  const waiting = rest.filter((one) => one.standing === 'waiting').length
  const landed = rest.filter((one) => one.standing === 'landed').length
  if (open)
    return (
      <>
        {rest.map((one) => (
          <Chip key={one.slug} one={one} />
        ))}
      </>
    )
  return (
    <button type="button" className={s.rest} onClick={() => setOpen(true)}>
      {[waiting > 0 ? `${waiting} waiting` : null, landed > 0 ? `${landed} landed` : null].filter(Boolean).join(' · ')}
    </button>
  )
}

function Decision({ run, moment }: { run: ReadonlyArray<Child>; moment: Moment }) {
  const { whileOut, landing } = useActs()
  if (moment === 'out') {
    const held = run.filter((one) => one.standing === 'held').length
    return (
      <div className={cx(s.decision, s.decisionOut)}>
        <Icon name="pause" size={13} className={s.outMark} />
        <span className={s.decisionText}>
          {whileOut === null
            ? `Claude’s week is out until Thursday 09:00. ${held} held, their work pushed.`
            : whileOut === 'codex'
              ? 'The held ones carry on on GPT-6.2 Sol until Thursday.'
              : 'The held ones carry on Thursday at 09:00.'}
        </span>
        {whileOut === null && (
          <span className={s.decisionActs}>
            <Button size="small" variant="signal" onClick={() => act.whileOut('wait')}>
              Wait for Thursday
            </Button>
            <Button size="small" onClick={() => act.whileOut('codex')}>
              Move them to Sol
            </Button>
          </span>
        )}
      </div>
    )
  }
  const order = LANDING_ORDER[moment]
    .map((slug) => run.find((one) => one.slug === slug)!)
    .filter((one) => one.standing === 'ready' || one.standing === 'landing')
  if (order.length === 0) return null
  return (
    <div className={s.decision}>
      <Icon name="after" size={13} className={s.landMark} />
      <span className={s.decisionText}>
        {landing ? 'Landing on rust-rewrite: ' : 'Ready for rust-rewrite: '}
        {order.map((one) => one.short).join(', then ')}
      </span>
      {!landing && (
        <span className={s.decisionActs}>
          <Button size="small" variant="signal" onClick={act.land}>
            Land in order
          </Button>
        </span>
      )}
    </div>
  )
}

export function CrewDock({ moment }: { moment: Moment }) {
  const run = useRun(moment)
  const sorted = [...run].sort((a, b) => ORDER.indexOf(a.standing) - ORDER.indexOf(b.standing))
  const shown = sorted.filter((one) => SHOWN.has(one.standing))
  const rest = sorted.filter((one) => !SHOWN.has(one.standing))
  const usage = USAGE[moment]
  return (
    <div className={s.dock} data-direction="b" aria-label="The tasks this lead started">
      <Decision run={run} moment={moment} />
      <div className={s.crew}>
        {shown.map((one) => (
          <Chip key={one.slug} one={one} />
        ))}
        <Rest rest={rest} />
        {usage.claude.week < 100 && (
          <span className={s.week} title="Claude’s week: what this run took of it, darker">
            <WeekBar used={usage.claude.week} run={usage.run.claude} label="Claude" className={s.weekBar} />
            <span className={cx(s.weekText, usage.claude.week >= 100 && s.weekOut)}>
              {usage.claude.week >= 100
                ? 'Out'
                : usage.claude.runsOutAt !== null
                  ? `${usage.claude.week}% · out ~${usage.claude.runsOutAt}`
                  : `${usage.claude.week}%`}
            </span>
          </span>
        )}
      </div>
    </div>
  )
}
