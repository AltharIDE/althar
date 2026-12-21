import { useState, type ReactNode } from 'react'

import { Icon, TaskStatus } from '@althar/ui/foundations'
import { Button, Field, Model, Segmented, TaskGlyph } from '@althar/ui/primitives'
import { cx } from '../../../../packages/ui/src/lib/dom/cx'

import { useEffortNames, useModelNames } from '../../src/renderer/shared/models/modelNames'
import { act, type Sending, useActs } from './acts.ts'
import { type Child, type Lead, LANDING_ORDER, type Standing, titleOf, TRUNK, type Usage, USAGE } from './run.ts'
import type { Moment } from './state.ts'
import s from './Peek.module.css'

/*
 * What every direction draws a task of the run with: its mark and word, its
 * lead, its peek (what it last said, a message to it, its moves), the plans'
 * usage as the run sees it, what happens while the week is out, and what
 * lands next on the lead's branch.
 */

export const WORD: Record<Standing, string> = {
  asks: 'Asks you',
  failed: 'Stopped',
  conflict: 'Conflicts',
  held: 'Held',
  working: 'Working',
  waiting: 'Waits',
  ready: 'Ready to land',
  landing: 'Landing',
  landed: 'Landed',
}

/** How the run's strip counts them: 2 ready to land, 5 waiting. */
const COUNTED: Record<Standing, string> = {
  asks: 'asks you',
  failed: 'stopped',
  conflict: 'in conflict',
  held: 'held',
  working: 'working',
  waiting: 'waiting',
  ready: 'ready to land',
  landing: 'landing',
  landed: 'landed',
}

/** The order the person reads them in: what needs them, then what to land, then what runs, then the rest. */
export const ORDER: ReadonlyArray<Standing> = ['asks', 'failed', 'conflict', 'ready', 'landing', 'working', 'held', 'waiting', 'landed']

const TONE: Partial<Record<Standing, TaskStatus>> = {
  asks: TaskStatus.Yours,
  failed: TaskStatus.Yours,
  conflict: TaskStatus.Yours,
  held: TaskStatus.Paused,
  working: TaskStatus.Running,
  waiting: TaskStatus.Queued,
}

/** How a mark is coloured, by where it stands. */
const MARK: Record<Standing, string> = {
  asks: 'markYou',
  failed: 'markYou',
  conflict: 'markYou',
  held: 'markHeld',
  working: 'markLive',
  waiting: 'markWait',
  ready: 'markOk',
  landing: 'markOk',
  landed: 'markDone',
}

/** How a strip's part is filled, by where they stand. */
const FILL: Record<Standing, string> = {
  asks: 'fillYou',
  failed: 'fillYou',
  conflict: 'fillYou',
  held: 'fillHeld',
  working: 'fillLive',
  waiting: 'fillWait',
  ready: 'fillOk',
  landing: 'fillOk',
  landed: 'fillDone',
}

/** A task's mark: the board's glyph while it runs, a merge for what is ready or landing, a check once it landed. */
export function Mark({ standing, className }: { standing: Standing; className?: string }) {
  const tone = TONE[standing]
  return (
    <span className={cx(s.mark, s[MARK[standing]], className)} aria-hidden="true">
      {tone !== undefined ? <TaskGlyph status={tone} /> : <Icon name={standing === 'landed' ? 'check' : 'after'} size={12} />}
    </span>
  )
}

/** Its lead, as the app names it: the model, short, and how hard it thinks. */
export function LeadOf({ lead, short = true, className }: { lead: Lead; short?: boolean; className?: string }) {
  const named = useModelNames()
  const effort = useEffortNames()
  return (
    <span className={cx(s.lead, className)}>
      <Model model={named(lead.agent, lead.model)} short={short} />
      <span className={s.effort}>{effort(lead.agent, lead.model, lead.effort) ?? lead.effort}</span>
    </span>
  )
}

export const leadNow = (one: Child): Lead => one.moved?.to ?? one.lead

export const agoText = (minutes: number) =>
  minutes < 1
    ? 'now'
    : minutes < 60
      ? `${Math.round(minutes)}m`
      : minutes < 24 * 60
        ? `${Math.round(minutes / 60)}h`
        : `${Math.round(minutes / 1440)}d`

export const shareText = (one: Child) => (one.week === 0 ? '' : `${one.week.toFixed(1)}%`)

/** Where it works, as a place: a worker by name, this Mac, or the lead's own worktree for a helper. */
export function Where({ one }: { one: Child }) {
  return (
    <span className={s.where} title={one.helper ? 'A helper in the lead’s worktree' : undefined}>
      <Icon name={one.helper ? 'agents' : one.where === 'This Mac' ? 'computer' : 'worker'} size={12} />
      <span className={s.whereName}>{one.helper ? 'Lead’s worktree' : one.where}</span>
    </span>
  )
}

/** What it is doing, in its last words, or what it waits for. */
export const lineOf = (one: Child) =>
  one.standing === 'waiting'
    ? `After ${one.waitsFor.map(titleOf).join(' and ')}`
    : one.moved !== undefined && one.standing === 'working'
      ? one.report.text
      : one.report.text

/** The thread between the lead, the task and the person, as the peek shows its end. */
function Said({ one }: { one: Child }) {
  const lines = one.said.slice(-4)
  if (lines.length === 0) return null
  return (
    <ol className={s.said}>
      {lines.map((line, index) => (
        <li key={index} className={s[`from${line.from[0]!.toUpperCase()}${line.from.slice(1)}`]}>
          <span className={s.who}>
            {line.from === 'task' ? 'It' : line.from === 'lead' ? 'Lead' : line.from === 'you' ? 'You' : 'Althar'}
          </span>
          <span className={s.saidText}>
            {line.text}
            {'sending' in line && line.sending !== undefined && (
              <span className={s.sending}>{line.sending === 'now' ? ' · Interrupting' : ' · After its turn'}</span>
            )}
          </span>
          <span className={s.saidAgo}>{agoText(line.ago)}</span>
        </li>
      ))}
    </ol>
  )
}

/** A message to a task's lead, from the person: after its turn by default, or at once. */
export function SayTo({ one, compact = false }: { one: Child; compact?: boolean }) {
  const [text, setText] = useState('')
  const [sending, setSending] = useState<Sending>('after')
  const send = () => {
    if (text.trim() === '') return
    act.say(one.slug, text.trim(), sending)
    setText('')
  }
  return (
    <form
      className={cx(s.say, compact && s.sayCompact)}
      onSubmit={(event) => {
        event.preventDefault()
        send()
      }}
    >
      <Field
        value={text}
        onChange={(event) => setText(event.target.value)}
        placeholder={`Message ${one.title}`}
        aria-label={`Message ${one.title}`}
      />
      <Segmented
        label="When it reads it"
        value={sending}
        onChange={setSending}
        options={[
          { value: 'after', label: 'After its turn' },
          { value: 'now', label: 'Now' },
        ]}
      />
    </form>
  )
}

/** What it asks, with its answers as buttons, and the lead's to decide. */
export function Asks({ one }: { one: Child }) {
  if (one.asks === undefined) return null
  return (
    <div className={s.asks}>
      <p className={s.question}>{one.asks.question}</p>
      <div className={s.answers}>
        {one.asks.options.map((option, index) => (
          <Button key={option} size="small" variant={index === 0 ? 'signal' : 'default'} onClick={() => act.answer(one.slug, option)}>
            {option}
          </Button>
        ))}
        <Button size="small" variant="quiet" onClick={() => act.answer(one.slug, 'Up to the lead.')}>
          Let the lead decide
        </Button>
      </div>
    </div>
  )
}

/** What a stopped task can do next, beside why it stopped. */
function Recover({ one }: { one: Child }) {
  if (one.standing === 'failed')
    return (
      <div className={s.recover}>
        <Button size="small" variant="signal" icon="worker" onClick={() => act.moveTo(one.slug, 'build-2')}>
          Move to build-2
        </Button>
        <Button size="small" icon="reload" onClick={() => act.moveTo(one.slug, one.where)}>
          Try again here
        </Button>
      </div>
    )
  if (one.standing === 'conflict')
    return (
      <div className={s.recover}>
        <Button size="small" variant="signal" icon="conflict" onClick={() => act.answer(one.slug, 'Merge rust-rewrite in and resolve it.')}>
          Resolve it
        </Button>
      </div>
    )
  return null
}

/** A task, opened in place: why it needs the person, what it last said, a message to it, and its facts. */
export function Peek({ one, onOpen }: { one: Child; onOpen?: () => void }) {
  return (
    <div className={s.peek}>
      <div className={s.peekHead}>
        <Mark standing={one.standing} />
        <span className={s.peekTitle}>{one.title}</span>
        <span className={cx(s.word, MARK[one.standing] === 'markYou' && s.wordYou, MARK[one.standing] === 'markOk' && s.wordOk)}>
          {WORD[one.standing]}
        </span>
      </div>
      <Asks one={one} />
      {one.standing !== 'asks' && <p className={s.peekLine}>{lineOf(one)}</p>}
      <Recover one={one} />
      <dl className={s.facts}>
        <dt>Lead</dt>
        <dd>
          <LeadOf lead={leadNow(one)} />
          {one.moved !== undefined && <span className={s.factNote}>until {one.moved.until}</span>}
        </dd>
        <dt>Where</dt>
        <dd>
          <Where one={one} />
        </dd>
        <dt>Branch</dt>
        <dd className={s.mono}>{one.helper ? 'rust-rewrite' : `rust/${one.slug}`}</dd>
        {one.started !== null && (
          <>
            <dt>Work</dt>
            <dd>
              {one.commits > 0 ? `${one.commits} commits` : 'No commits yet'}
              {one.unpushed > 0 && <span className={s.factNote}> · {one.unpushed} not pushed</span>}
              {one.add > 0 && <span className={s.factNote}> · +{one.add.toLocaleString('en-GB')}</span>}
            </dd>
            <dt>Usage</dt>
            <dd>
              {one.week.toFixed(1)}% of {one.plan}’s week
              <span className={s.factNote}> · {one.tokens}M tokens</span>
            </dd>
          </>
        )}
      </dl>
      <Said one={one} />
      {one.standing !== 'landed' && <SayTo one={one} />}
      {onOpen !== undefined && (
        <div className={s.peekFoot}>
          <Button size="small" variant="quiet" icon="external" onClick={onOpen}>
            Open the task
          </Button>
          {one.standing === 'working' && (
            <Button size="small" variant="quiet" icon="stop" onClick={() => act.stop(one.slug)}>
              Stop
            </Button>
          )}
        </div>
      )}
    </div>
  )
}

/** A plan's week as a bar: what is used, what this run took of it, and, under way, where the pace runs it out. */
export function WeekBar({ used, run, label, className }: { used: number; run?: number; label: string; className?: string }) {
  return (
    <span
      className={cx(s.week, used >= 100 && s.weekOut, used >= 80 && used < 100 && s.weekLow, className)}
      role="img"
      aria-label={`${label}: ${used}% of the week used`}
    >
      <span className={s.weekUsed} style={{ width: `${Math.min(used, 100)}%` }} />
      {run !== undefined && <span className={s.weekRun} style={{ width: `${Math.min(run, used)}%` }} />}
    </span>
  )
}

/** The plans as the run sees them: Claude's week, the pace and when it runs out; Codex's week. */
export function UsageFacts({ moment, layout = 'row' }: { moment: Moment; layout?: 'row' | 'stack' }) {
  const u: Usage = USAGE[moment]
  return (
    <div className={cx(s.usage, layout === 'stack' && s.usageStack)}>
      <span className={s.plan}>
        <span className={s.planName}>Claude</span>
        <WeekBar used={u.claude.week} run={u.run.claude} label="Claude" />
        <span className={s.planFigure}>{u.claude.week}%</span>
        <span className={cx(s.planNote, u.claude.week >= 100 && s.planNoteOut)}>
          {u.claude.week >= 100
            ? `Out until ${u.claude.resets}`
            : u.claude.runsOutAt !== null
              ? `Runs out about ${u.claude.runsOutAt} at this pace`
              : `Back to 0 ${u.claude.resets}`}
        </span>
      </span>
      <span className={s.plan}>
        <span className={s.planName}>Codex</span>
        <WeekBar used={u.codex.week} run={u.run.codex} label="Codex" />
        <span className={s.planFigure}>{u.codex.week}%</span>
      </span>
    </div>
  )
}

/** While Claude's week is out: what stopped and what carries on, and the choice of what the held ones do. */
export function WhileOut({ run, moment, className }: { run: ReadonlyArray<Child>; moment: Moment; className?: string }) {
  const { whileOut } = useActs()
  if (moment !== 'out') return null
  const held = run.filter((one) => one.standing === 'held')
  const moved = run.filter((one) => one.moved !== undefined && one.standing === 'working')
  const done = whileOut !== null
  return (
    <section className={cx(s.out, className)} aria-label="Claude’s week is out">
      <div className={s.outHead}>
        <Icon name="pause" size={14} className={s.outMark} />
        <span className={s.outTitle}>Claude’s week ran out at 15:38. It’s back Thursday at 09:00.</span>
      </div>
      <ul className={s.outFacts}>
        {held.length > 0 && (
          <li>
            <b>{held.length} held</b>, each with its work committed and pushed. They carry on where they stopped.
          </li>
        )}
        {moved.length > 0 && (
          <li>
            <b>{moved.length} moved to GPT-6.2 Sol</b> until Thursday, as the project says, and carry on there.
          </li>
        )}
        <li>The lead moved to GPT-6.2 Sol too, so the run keeps its lead. Codex is at {USAGE.out.codex.week}% of its week.</li>
      </ul>
      <div className={s.outActs}>
        {done ? (
          <span className={s.outDone}>
            <Icon name="check" size={12} />
            {whileOut === 'codex'
              ? 'The held ones carry on on GPT-6.2 Sol until Thursday.'
              : 'The held ones carry on Thursday at 09:00, where they stopped.'}
          </span>
        ) : (
          <>
            <Button size="small" variant="signal" onClick={() => act.whileOut('wait')}>
              Wait for Thursday
            </Button>
            <Button size="small" onClick={() => act.whileOut('codex')}>
              Move the held ones to GPT-6.2 Sol
            </Button>
          </>
        )}
      </div>
    </section>
  )
}

/** What lands next on rust-rewrite, in the lead's order, and Land them, which the lead then does one by one. */
export function LandingLine({
  run,
  moment,
  compact = false,
  className,
  children,
}: {
  run: ReadonlyArray<Child>
  moment: Moment
  /** In a narrow column: short names, and each note under its name. */
  compact?: boolean
  className?: string
  children?: ReactNode
}) {
  const order = LANDING_ORDER[moment].map((slug) => run.find((one) => one.slug === slug)!).filter(Boolean)
  const { landing } = useActs()
  const trunk = TRUNK[moment]
  const ready = order.filter((one) => one.standing === 'ready')
  return (
    <section className={cx(s.landing, className)} aria-label="Landing on rust-rewrite">
      <div className={s.landingHead}>
        <Icon name="branch" size={13} />
        <span className={s.mono}>rust-rewrite</span>
        {trunk.pr !== null && <span className={s.pr}>#{trunk.pr} to main, a draft</span>}
      </div>
      <p className={cx(s.build, trunk.build === 'failed' && s.buildFailed)}>{trunk.note}</p>
      <ol className={s.order}>
        {order.map((one, index) => (
          <li key={one.slug} className={cx(s.orderItem, compact && s.orderCompact)}>
            <span className={s.orderNumber}>{index + 1}</span>
            <Mark standing={one.standing} />
            <span className={s.orderTitle} title={one.title}>
              {compact ? one.short : one.title}
            </span>
            <span className={s.orderNote}>
              {one.standing === 'conflict'
                ? 'Conflicts in kit/src/thread/composer.rs'
                : one.standing === 'landing'
                  ? 'Landing'
                  : one.checks === 'running'
                    ? 'Checks running'
                    : `${one.commits} commits · checks pass`}
            </span>
          </li>
        ))}
      </ol>
      {children}
      {ready.length > 0 && (
        <div className={s.landingActs}>
          {landing ? (
            <span className={s.outDone}>
              <Icon name="check" size={12} />
              The lead lands them in this order, building rust-rewrite after each.
            </span>
          ) : (
            <Button size="small" variant="signal" icon="after" onClick={act.land}>
              {order.some((one) => one.standing === 'landing')
                ? `Land the next ${ready.length === 1 ? 'one' : ready.length} after it`
                : `Land ${ready.length === 1 ? 'it' : `these ${ready.length}`} in order`}
            </Button>
          )}
        </div>
      )}
    </section>
  )
}

/** How many of the run stand where, as a strip of the run's width, coloured as their marks are. */
export function RunStrip({ run, className }: { run: ReadonlyArray<Child>; className?: string }) {
  const counts = ORDER.map((standing) => ({ standing, count: run.filter((one) => one.standing === standing).length })).filter(
    (one) => one.count > 0,
  )
  return (
    <div className={cx(s.strip, className)}>
      <span className={s.stripBar} role="img" aria-label={counts.map((one) => `${one.count} ${COUNTED[one.standing]}`).join(', ')}>
        {counts.map((one) => (
          <span key={one.standing} className={cx(s.stripPart, s[FILL[one.standing]])} style={{ flexGrow: one.count }} />
        ))}
      </span>
      <span className={s.stripWords}>
        {counts.map((one) => (
          <span key={one.standing} className={s.stripWord}>
            <Mark standing={one.standing} />
            {one.count} {COUNTED[one.standing]}
          </span>
        ))}
      </span>
    </div>
  )
}
