import type { ChangeSummary } from '@althar/contracts'
import { CheckState } from '@althar/ui/foundations'
import { type ChangeCheck } from '@althar/ui/primitives'

/** A check as the kit lists it: one that said nothing counts as passed, with what it said. */
export const checkOf = (check: NonNullable<ChangeSummary['checks']>['list'][number], index: number): ChangeCheck => {
  const state = ((): CheckState => {
    switch (check.state) {
      case 'queued':
        return CheckState.Queued
      case 'running':
        return CheckState.Running
      case 'failed':
        return CheckState.Failed
      case 'skipped':
        return CheckState.Skipped
      default:
        return CheckState.Passed
    }
  })()
  const said = check.state === 'neutral' || check.state === 'cancelled' ? check.state : check.summary
  return { id: `${index}-${check.name}`, name: check.name, state, ...(said === null ? {} : { detail: said }) }
}
