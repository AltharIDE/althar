import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import s from './ChecksWait.module.css'

export interface ChecksWaitText {
  /** How many of its checks still run, while Ship waits at its merge stop. */
  toGo: (n: number) => string
  /** Where it can't say how many: its host doesn't say what merging requires. */
  waiting: string
  /** The ticks, as a screen reader hears the lot: as many done of as many required. */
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

/** A tick, one for each thing merging counts: its name, said on hover, and how it stands (`passed` once done). */
export interface ChecksWaitCheck {
  readonly name: string
  readonly state: 'queued' | 'running' | 'passed' | 'failed' | 'skipped' | 'cancelled' | 'neutral'
}

export interface ChecksWaitProps {
  /** A tick for each thing the requirement counts, in its own count: none where the host doesn't say. */
  checks: ReadonlyArray<ChecksWaitCheck>
  /** How many of them are done and how many merging needs, as the host's requirement counts them; absent where it doesn't say, said generally. */
  have?: number
  need?: number
  /** Don't merge: it stops at Ready instead. */
  onLeave: () => void
  text?: Partial<ChecksWaitText>
}

/** What a merge waits on, under Ship at its merge stop: its checks as ticks, how many to go, and Don't merge, quietly. */
export function ChecksWait({ checks, have, need, onLeave, text }: ChecksWaitProps) {
  const t = { ...checksWaitText, ...text }
  const counts = have !== undefined && need !== undefined && need > 0
  const left = counts ? Math.max(0, need - have) : 0
  return (
    <div className={s.line} role="status">
      {counts && checks.length > 0 && (
        <span className={s.ticks} role="img" aria-label={t.passed(have, need)}>
          {checks.map((one, i) => (
            // oxlint-disable-next-line react/no-array-index-key -- Two runs can share a name, each a tick where every run counts; the list never reorders.
            <i key={`${i}-${one.name}`} data-state={one.state} title={`${one.name}: ${one.state}`} />
          ))}
        </span>
      )}
      <span className={s.says}>{left === 0 ? t.waiting : t.toGo(left)}</span>
      <LinkButton className={s.leave} onClick={onLeave}>
        {t.leave}
      </LinkButton>
    </div>
  )
}
