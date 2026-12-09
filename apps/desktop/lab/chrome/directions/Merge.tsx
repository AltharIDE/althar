import type { ChangeSummary } from '@althar/contracts'
import { ShipFar, ShipStop, TaskStatus } from '@althar/ui/foundations'
import { ShipRouteLine } from '@althar/ui/outputs'
import { Button, HoverCard, LiveDot, StepTrack, trackOf } from '@althar/ui/primitives'
import { isValidElement, type ReactNode } from 'react'

import { usePick } from '../state.ts'
import m from './merge.module.css'

/*
 * 2 · Merges after checks. Today a Ship under way at its merge stop says it greyed ("Merges once checks pass", its route
 * under it), and under that a lavender pill says it again ("Merges after checks") beside Don't merge: three lines for one
 * fact, the pill looking like a button that isn't one. Each direction says it once, with what it waits on and the one
 * thing to do about it.
 *
 * A · One control: one control the size of Ship: where it is, and Don't merge in the chevron's place (the one change of
 *     route left at its last stop).
 * B · Checks line: Ship sunk into the card while it waits (no lift, no paper, quiet words, only its chevron live); under it, a quiet line instead of the pill: the checks as ticks, how many to go,
 *     Don't merge as a link.
 * C · Route lit: no button where nothing can be pressed: its route as the task's own step bars, Merge lit, its
 *     words and Don't merge over them.
 */

const text = {
  merges: 'Merges once checks pass',
  leave: 'Don’t merge',
  leaveNote: 'Stops at Ready: the pull request stays open for you to merge.',
  short: (n: number) => `${n} to go`,
  toGo: (n: number) => (n === 1 ? '1 check to go' : `${n} checks to go`),
  lastOnes: (n: number) => (n === 1 ? 'Merges once its last check passes' : `Merges once its last ${n} checks pass`),
  route: ['Review', 'Push', 'Ready', 'Merge'],
  passed: (passed: number, total: number) => `${passed} of ${total} passed`,
}

/** The keys Outputs gives Ship under way and Merges after checks, which a direction stands in for. */
const OURS = new Set(['ship', 'green'])

export function LabMerge({
  today,
  leave,
  change,
}: {
  /** The actions Outputs made, today's. */
  readonly today: ReadonlyArray<ReactNode>
  /** Don't merge, where it waits on its checks. */
  readonly leave: (() => void) | null
  readonly change: ChangeSummary
}) {
  const pick = usePick('merge')
  if (pick === 'today' || leave === null) return <>{today}</>
  const ship = today.find((one) => isValidElement(one) && one.key === 'ship')
  const rest = today.filter((one) => !(isValidElement(one) && OURS.has(String(one.key))))
  const checks = change.checks
  const left = checks === null || checks === undefined ? 0 : checks.total - checks.passed
  return (
    <>
      {pick === 'a' && <OneControl leave={leave} left={left} />}
      {pick === 'b' && (
        <>
          {/* Ship sunk into the card while it waits: nothing to press but its chevron */}
          <div className={m.waiting}>{ship}</div>
          <ChecksLine leave={leave} change={change} left={left} />
        </>
      )}
      {pick === 'c' && <RouteLit leave={leave} left={left} />}
      {rest}
    </>
  )
}

/** A: where it is, and Don't merge, as one control. */
function OneControl({ leave, left }: { leave: () => void; left: number }) {
  return (
    <div className={m.one} role="group" aria-label={text.merges}>
      <span className={m.oneSays} role="status">
        <span className={m.oneTop}>
          <LiveDot pulse className={m.dot} />
          {text.merges}
        </span>
        <span className={m.oneRoute}>
          <ShipRouteLine route={{ review: true, far: ShipFar.Merge }} readyAlready at={ShipStop.Merge} />
          <span className={m.oneLeft}>· {text.short(left)}</span>
        </span>
      </span>
      <HoverCard card={text.leaveNote} placement="above" align="end" width={240}>
        <button type="button" className={m.oneLeave} onClick={leave}>
          {text.leave}
        </button>
      </HoverCard>
    </div>
  )
}

/** B: Ship stays; under it, its checks as ticks and Don't merge, no pill. */
function ChecksLine({ leave, change, left }: { leave: () => void; change: ChangeSummary; left: number }) {
  const list = change.checks?.list ?? []
  return (
    <div className={m.line} role="status">
      <span className={m.ticks} aria-label={text.passed(change.checks?.passed ?? 0, change.checks?.total ?? 0)}>
        {list.map((one) => (
          <i key={one.name} data-state={one.state} title={`${one.name}: ${one.state}`} />
        ))}
      </span>
      <span className={m.lineSays}>{text.toGo(left)}</span>
      <button type="button" className={m.link} onClick={leave}>
        {text.leave}
      </button>
    </div>
  )
}

/** C: no button where nothing is pressed: its route as step bars, Merge lit. */
function RouteLit({ leave, left }: { leave: () => void; left: number }) {
  return (
    <div className={m.lit} role="status">
      <div className={m.litHead}>
        <span className={m.litSays}>{text.lastOnes(left)}</span>
        <Button size="small" variant="quiet" onClick={leave}>
          {text.leave}
        </Button>
      </div>
      <StepTrack steps={trackOf(text.route, 3)} status={TaskStatus.Running} labels />
    </div>
  )
}
