import type { ReactNode } from 'react'

import { Icon } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import { AskCard } from '../../primitives/Ask/Ask'
import { Code } from '../../primitives/Code/Code'
import { CopyButton } from '../../primitives/CopyButton/CopyButton'
import { Problem } from '../../primitives/Problem/Problem'
import { Spinner } from '../../primitives/Spinner/Spinner'
import s from './SetupWalk.module.css'

/*
 * A setup walk's steps, as Althar runs them on another computer: a step a line, ticked as each is done, a spinner on the
 * one it's at (a lock where it waits on the person), what each did under it, and under the one it's at what it asks or
 * where it stopped and what to do. Numbered, they are steps for the person to take, each with the line that does it.
 */

export type SetupStepState = 'later' | 'now' | 'done' | 'failed'

export interface SetupStep {
  label: ReactNode
  state: SetupStepState
  /** It waits on the person: a lock in its tick, not a spinner. */
  asks?: boolean | undefined
  /** What it did, or what it's doing, in a line under it. */
  detail?: ReactNode
  /** Something coming, how far: 0 to 1; `paused` while it can't go on. */
  progress?: { fraction: number; paused?: boolean | undefined } | undefined
  /** Under it: what it asks, or where it stopped and what to do. */
  children?: ReactNode
}

export interface SetupStepsProps {
  /** What the steps set up, for whoever reads it out: Setting up build-box. */
  label: string
  steps: readonly SetupStep[]
  /** Steps for the person to take: each ticked with its number, and none dimmed as to come. */
  numbered?: boolean | undefined
  className?: string | undefined
}

export function SetupSteps({ label, steps, numbered = false, className }: SetupStepsProps) {
  return (
    <ol
      className={cx(s.steps, className)}
      aria-live={numbered ? undefined : 'polite'}
      aria-label={label}
      data-numbered={numbered || undefined}
    >
      {steps.map((step, index) => (
        <li key={index} data-state={step.state}>
          <span className={s.tick}>
            {step.state === 'done' ? (
              <Icon name="check" size={10} />
            ) : step.state === 'failed' ? (
              <Icon name="close" size={10} />
            ) : step.state === 'now' && step.asks === true ? (
              <Icon name="lock" size={10} />
            ) : step.state === 'now' ? (
              <Spinner size="small" />
            ) : numbered ? (
              index + 1
            ) : null}
          </span>
          <span className={s.stepWords}>
            <span className={s.stepLabel}>{step.label}</span>
            {step.detail !== undefined && step.detail !== null && <span className={s.stepDetail}>{step.detail}</span>}
            {step.progress !== undefined && (
              <span className={s.bar} data-paused={step.progress.paused || undefined}>
                <span style={{ transform: `scaleX(${step.progress.fraction})` }} />
              </span>
            )}
            {step.children}
          </span>
        </li>
      ))}
    </ol>
  )
}

/** A line to run, as code, with Copy beside it: on the machine, or in a terminal here. */
export function SetupCommand({ command, className }: { command: string; className?: string | undefined }) {
  return (
    <span className={cx(s.command, className)}>
      <Code className={s.commandText}>{command}</Code>
      <CopyButton value={command} ghost />
    </span>
  )
}

/** Where a step stopped, under it: what happened, what to do, and the line that does it. */
export function SetupFailed({ title, body, command }: { title: ReactNode; body?: ReactNode; command?: string | undefined }) {
  return (
    <span className={s.failed}>
      <Problem as="span" size="small">
        {title}
      </Problem>
      {body !== undefined && <span className={s.note}>{body}</span>}
      {command !== undefined && <SetupCommand command={command} />}
    </span>
  )
}

/** A machine's SSH host key, seen the first time, under the step that met it: the person's to trust, and where to read it there. */
export function SetupHostKey({
  kicker,
  what,
  fingerprint,
  children,
}: {
  kicker: string
  what: string
  fingerprint: string
  /** Where the machine prints it, to compare. */
  children?: ReactNode
}) {
  return (
    <AskCard icon="lock" kicker={kicker} what={what} className={s.ask}>
      <span className={s.fingerprint}>
        <code>{fingerprint}</code>
        <CopyButton value={fingerprint} ghost />
      </span>
      {children !== undefined && <span className={s.note}>{children}</span>}
    </AskCard>
  )
}
