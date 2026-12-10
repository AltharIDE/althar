import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import s from './ChecksWait.module.css'

export interface ChecksWaitText {
  /** How many of its checks still run, while Ship waits at its merge stop. */
  toGo: (n: number) => string
  /** Where it can't say how many: its host doesn't say what merging requires. */
  waiting: string
  /** Each check's tick, as a screen reader hears the lot. */
  passed: (passed: number, total: number) => string
  /** Takes it out of the merge, before it merges: it stops at Ready, the pull request open. */
  leave: string
}

export const checksWaitText: ChecksWaitText = {
  toGo: (n) => (n === 1 ? '1 check to go' : `${n} checks to go`),
  waiting: 'Merges once checks pass',
  passed: (passed, total) => `${passed} of ${total} passed`,
  leave: 'Don’t merge',
}

/** A check as the line draws it: its name, said on hover, and how it stands. */
export interface ChecksWaitCheck {
  readonly name: string
  readonly state: 'queued' | 'running' | 'passed' | 'failed' | 'skipped' | 'cancelled' | 'neutral'
}

export interface ChecksWaitProps {
  /** The checks merging requires, each once, as a tick: none where the host doesn't say. */
  checks: ReadonlyArray<ChecksWaitCheck>
  /** How many of them merging still waits on, as its host's requirement says; absent where it doesn't say, said generally. */
  left?: number
  /** Don't merge: it stops at Ready instead. */
  onLeave: () => void
  text?: Partial<ChecksWaitText>
}

/** What a merge waits on, under Ship at its merge stop: its checks as ticks, how many to go, and Don't merge, quietly. */
export function ChecksWait({ checks, left, onLeave, text }: ChecksWaitProps) {
  const t = { ...checksWaitText, ...text }
  const counted = checks.filter((one) => one.state !== 'skipped' && one.state !== 'neutral')
  const passed = counted.filter((one) => one.state === 'passed').length
  return (
    <div className={s.line} role="status">
      {counted.length > 0 && (
        <span className={s.ticks} role="img" aria-label={t.passed(passed, counted.length)}>
          {counted.map((one) => (
            <i key={one.name} data-state={one.state} title={`${one.name}: ${one.state}`} />
          ))}
        </span>
      )}
      <span className={s.says}>{left === undefined || left <= 0 ? t.waiting : t.toGo(left)}</span>
      <LinkButton className={s.leave} onClick={onLeave}>
        {t.leave}
      </LinkButton>
    </div>
  )
}
