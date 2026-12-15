import type { ComponentPropsWithRef, ReactNode } from 'react'

import { type Words, words } from '@althar/words'

import { Icon } from '../../foundations/Icon/Icon'
import { CheckState } from '../../foundations/vocabulary'
import { cx } from '../../lib/dom/cx'
import { Checks, skippedLast, type ChangeCheck } from '../../primitives/Checks/Checks'
import { Caret, Disclosure, DisclosureTrigger, Fold } from '../../primitives/Fold/Fold'
import { LiveDot } from '../../primitives/LiveDot/LiveDot'
import { VisuallyHidden } from '../../primitives/VisuallyHidden/VisuallyHidden'
import s from './ChangeSet.module.css'
import m from './MergeNeeds.module.css'

/*
 * What merging a change needs on its host, each ticked, crossed or waiting
 * (DEV-204), as a card's lines: what is crossed first, each saying what to
 * do, then what waits on someone, then what the host doesn't say, never
 * ticked; its checks always, opening to them, the required ones first and
 * the optional ones apart, and, passed, how they went; and what is met,
 * folded to one line that opens to it.
 */

export type MergeNeedState = 'met' | 'unmet' | 'waiting' | 'unknown'

export type MergeNeedKind =
  | 'checks'
  | 'approvals'
  | 'code_owners'
  | 'changes_requested'
  | 'conversations'
  | 'up_to_date'
  | 'conflicts'
  | 'draft'
  | 'pushed'
  | 'signatures'
  | 'linear_history'
  | 'merge_queue'
  | 'other'

/**
 * One thing merging needs, as it stands. Its numbers and names by its kind:
 * checks, `have` of `need` required ones passed, `who` those failed or still
 * to finish, `required` their names where the host says (else every check
 * counts), `apart` the optional ones; approvals, `have` of `need`, `who`
 * approved or, waiting, who is asked; code owners, who it waits on; changes,
 * who asked for them; conversations, `have` of `need` resolved; up to date,
 * `have` commits behind; pushed, `have` commits left, and `said` where they
 * wait for something other than a push; signatures, `have` unsigned; other,
 * the host's words in `said`.
 */
export interface MergeNeed {
  kind: MergeNeedKind
  state: MergeNeedState
  have?: number
  need?: number
  who?: readonly string[]
  said?: string
  required?: readonly string[]
  apart?: { readonly passed: number; readonly failed: readonly string[]; readonly running: number }
}

/**
 * How it went, as Althar saw it (DEV-200): `pushes`, its heads; `fixes`, the pushes after a head was sent back, as its
 * checks failed there, a reviewer asked for changes there, or its lead was asked for changes while it stood.
 */
export interface ChecksWent {
  readonly pushes: number
  readonly fixes: number
}

export type MergeNeedsText = Words['kit']['outputs']['mergeNeeds']

export const mergeNeedsText: MergeNeedsText = words.kit.outputs.mergeNeeds

export interface MergeNeedsProps {
  needs: readonly MergeNeed[]
  /** Its host, by name: GitHub. */
  host: string
  /** The branch it merges into: main. */
  target?: string
  /** Its checks, which its checks' line opens to; without them, the line doesn't open. */
  checks?: readonly ChangeCheck[]
  /** How its checks went, said on their line once it is met; without it, nothing. */
  went?: ChecksWent
  /** What puts a crossed line right, pressed on it, in place of its words of what to do: one a line, by its kind. */
  actions?: Partial<Record<MergeNeedKind, ReactNode>>
  className?: string
  text?: Partial<MergeNeedsText>
}

/** Crossed first, then waiting, then not known; in the order the host's list has them within each. */
const URGENCY: Readonly<Record<MergeNeedState, number>> = { unmet: 0, waiting: 1, unknown: 2, met: 3 }

export function MergeNeeds({ needs, host, target = 'main', checks, went, actions, className, text }: MergeNeedsProps) {
  const t = { ...mergeNeedsText, ...text, state: { ...mergeNeedsText.state, ...text?.state } }
  const open = needs
    .map((need, at) => ({ need, at }))
    .filter(({ need }) => need.state !== 'met' || need.kind === 'checks')
    .sort((a, b) => URGENCY[a.need.state] - URGENCY[b.need.state] || a.at - b.at)
    .map(({ need }) => need)
  const met = needs.filter((need) => need.state === 'met' && need.kind !== 'checks')
  // How its checks went, on their line once it says they passed: never beside a failure, nor where none are required.
  const wentOn = (need: MergeNeed) => (need.kind === 'checks' && need.state === 'met' && (need.need ?? 1) > 0 ? went : undefined)
  // Keyed by kind and place: two of a kind (a host's other rules) may say the same.
  const line = (need: MergeNeed, at: number) =>
    need.kind === 'checks' && checks !== undefined && checks.length > 0 ? (
      <ChecksNeed key={need.kind} need={need} checks={checks} host={host} target={target} went={wentOn(need)} t={t} />
    ) : (
      <li key={`${need.kind}-${at}`}>
        <Said
          need={need}
          host={host}
          target={target}
          went={wentOn(need)}
          action={need.state === 'unmet' ? actions?.[need.kind] : undefined}
          t={t}
        />
      </li>
    )
  const everything = open.every((need) => need.state === 'met')
  return (
    <ul className={cx(s.lines, m.needs, className)} aria-label={t.label}>
      {open.map(line)}
      {met.length > 0 && (
        <li>
          <Disclosure>
            <DisclosureTrigger>
              <button type="button" className={cx(s.line, s.opens, s.good)}>
                <span className={s.mark}>
                  <Icon name="check" size={12} />
                </span>
                <span className={s.said}>{everything ? t.all(host) : t.more(met.length)}</span>
                <Caret />
              </button>
            </DisclosureTrigger>
            <Fold bleed={false}>
              <ul className={m.met}>
                {met.map((need, at) => (
                  <li key={`${need.kind}-${at}`}>
                    <Said need={need} host={host} target={target} t={t} />
                  </li>
                ))}
              </ul>
            </Fold>
          </Disclosure>
        </li>
      )}
    </ul>
  )
}

/** How a line is marked: crossed, waited on (its checks running live), not known, or ticked. */
function Mark({ need }: { need: MergeNeed }) {
  switch (need.state) {
    case 'unmet':
      return <Icon name="close" size={12} />
    case 'waiting':
      return need.kind === 'checks' ? <LiveDot ping /> : <span className={m.ring} aria-hidden="true" />
    case 'unknown':
      return (
        <span className={m.unknown} aria-hidden="true">
          ?
        </span>
      )
    case 'met':
      return <Icon name="check" size={12} />
  }
}

const toneOf = (need: MergeNeed) =>
  need.state === 'unmet' ? s.bad : need.state === 'met' ? s.good : need.state === 'waiting' && need.kind === 'checks' ? s.running : m.quiet

type Text = MergeNeedsText

/**
 * One line: its mark, what it says, and, crossed, what to do about it, or what does it (`action`). Where it `opens`, a
 * button, taking what a trigger around it gives it (its press, its state, its ref).
 */
function Said({
  need,
  host,
  target,
  went,
  action,
  t,
  opens,
  ...button
}: {
  need: MergeNeed
  host: string
  target: string
  went?: ChecksWent | undefined
  action?: ReactNode
  t: Text
  opens?: ReactNode
} & Omit<ComponentPropsWithRef<'button'>, 'children'>) {
  const said = t.said(need, host, target)
  const todo = t.todo(need, host)
  const apart = need.apart === undefined ? null : t.apart(need.apart)
  const words = (
    <>
      <span className={s.mark}>
        <Mark need={need} />
      </span>
      <span className={m.words}>
        <VisuallyHidden>{t.stateRead(t.state[need.state])}</VisuallyHidden>
        <span className={m.said}>{said}</span>
        {went !== undefined && <span className={m.todo}>{t.went(went)}</span>}
        {apart !== null && <span className={m.todo}>{apart}</span>}
        {action !== undefined && action !== null ? (
          <span className={m.act}>{action}</span>
        ) : (
          todo !== null && <span className={m.todo}>{todo}</span>
        )}
      </span>
    </>
  )
  return opens === undefined ? (
    <p className={cx(s.line, m.line, toneOf(need))}>{words}</p>
  ) : (
    <button type="button" {...button} className={cx(s.line, s.opens, m.line, toneOf(need), button.className)}>
      {words}
      {opens}
    </button>
  )
}

/** Its checks' line, opening to them: the required ones first, the optional ones apart under them. */
function ChecksNeed({
  need,
  checks,
  host,
  target,
  went,
  t,
}: {
  need: MergeNeed
  checks: readonly ChangeCheck[]
  host: string
  target: string
  went: ChecksWent | undefined
  t: Text
}) {
  const required = need.required
  const counted = required === undefined ? checks : checks.filter((check) => required.includes(check.name))
  // A required check that hasn't started is listed all the same, as one to come.
  const missing = (required ?? [])
    .filter((name) => !checks.some((check) => check.name === name))
    .map((name): ChangeCheck => ({ id: `missing:${name}`, name, state: CheckState.Queued }))
  const optional = required === undefined ? [] : checks.filter((check) => !required.includes(check.name))
  return (
    <li>
      <Disclosure>
        <DisclosureTrigger>
          <Said need={need} host={host} target={target} went={went} t={t} opens={<Caret />} />
        </DisclosureTrigger>
        <Fold bleed={false}>
          <div className={s.list}>
            {counted.length + missing.length > 0 && <Checks checks={skippedLast([...counted, ...missing])} />}
            {optional.length > 0 && (
              <>
                <p className={m.heading}>{t.optional}</p>
                <Checks checks={skippedLast(optional)} />
              </>
            )}
          </div>
        </Fold>
      </Disclosure>
    </li>
  )
}
