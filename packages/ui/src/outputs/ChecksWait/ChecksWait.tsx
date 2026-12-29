import { type Words, words } from '@althar/words'

import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import s from './ChecksWait.module.css'

export type ChecksWaitText = Words['kit']['outputs']['checksWait']

export const checksWaitText: ChecksWaitText = words.kit.outputs.checksWait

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
  /** Its checks are done, whatever the host counts: only its turn, or the merge, is left, so no wait on them is said. */
  passed?: boolean | undefined
  /** Don't merge: it stops at Ready instead. */
  onLeave: () => void
  text?: Partial<ChecksWaitText>
}

/** What a merge waits on, under Ship at its merge stop: its checks as ticks, how many to go, and Don't merge, quietly. */
export function ChecksWait({ checks, have, need, passed = false, onLeave, text }: ChecksWaitProps) {
  const t = { ...checksWaitText, ...text }
  const counts = have !== undefined && need !== undefined && need > 0
  const left = counts ? Math.max(0, need - have) : 0
  const done = passed || (counts && left === 0)
  return (
    <div className={s.line} role="status">
      {!done && counts && checks.length > 0 && (
        <span className={s.ticks} role="img" aria-label={t.passed(have, need)}>
          {checks.map((one, i) => (
            // oxlint-disable-next-line react/no-array-index-key -- Two runs can share a name, each a tick where every run counts; the list never reorders.
            <i key={`${i}-${one.name}`} data-state={one.state} title={t.tick(one.name, one.state)} />
          ))}
        </span>
      )}
      <span className={s.says}>{done ? t.next : left === 0 ? t.waiting : t.toGo(left)}</span>
      <LinkButton className={s.leave} onClick={onLeave}>
        {t.leave}
      </LinkButton>
    </div>
  )
}
