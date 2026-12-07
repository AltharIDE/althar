import type { ChangeSummary } from '@althar/contracts'
import { Option, Schema } from 'effect'

/*
 * How a pull request's checks went, for its Change card on a task's Outputs (DEV-200): passed on the push that opened it,
 * on every push since, or after so many fixes. Worked out from what Althar heard of its checks each time they finished on a
 * head (the `checks` observations of its link, workflow/changes/listening.ts), and never stored itself.
 *
 * A push is a head whose checks finished, passed or failed, as the checks that count had it: a head pushed over while they
 * ran says nothing of the code, nor does one whose only failures were cancelled checks. A fix is a push after a head whose
 * checks failed and never passed there: a failure that passed when run again, by Althar, its lead or the person, was the
 * checks', not the change's, so the commit counts once, as the lead's fixes count it. It is said only while its checks
 * pass on its head, so it never stands beside a failure; and only for one Althar opened, which heard its first push.
 */

/** Checks finished on a head, as heard: how they ended, and how many of those that count failed (none where only cancelled ones did). */
export interface ChecksHeard {
  readonly sha: string
  readonly outcome: 'passed' | 'failed'
  readonly failed: number
}

/** What a `checks` observation keeps that this reads; one kept before it counted its failures counts as failed. */
const Heard = Schema.Struct({ sha: Schema.String, outcome: Schema.String, failed: Schema.optional(Schema.Number) })
const decodeHeard = Schema.decodeUnknownOption(Schema.fromJsonString(Heard))

/** One `checks` observation's payload, as heard; nothing where it isn't one of finished checks. */
export const heardOf = (payload: string): ChecksHeard | undefined =>
  Option.match(decodeHeard(payload), {
    onNone: () => undefined,
    onSome: ({ sha, outcome, failed }) =>
      outcome === 'passed' || outcome === 'failed' ? { sha, outcome, failed: failed ?? 1 } : undefined,
  })

/** How its checks went, from what was heard of them in order, at `head`: nothing where they don't pass there now. */
export const checksWentOf = (heard: ReadonlyArray<ChecksHeard>, head: string | null): ChangeSummary['checksWent'] => {
  if (head === null || heard.findLast((one) => one.sha === head)?.outcome !== 'passed') return undefined
  const heads = new Map<string, { readonly failed: boolean; readonly passed: boolean }>()
  for (const one of heard) {
    const was = heads.get(one.sha) ?? { failed: false, passed: false }
    heads.set(one.sha, {
      failed: was.failed || (one.outcome === 'failed' && one.failed > 0),
      passed: was.passed || one.outcome === 'passed',
    })
  }
  const pushes = [...heads.values()].filter((one) => one.failed || one.passed)
  return { pushes: pushes.length, fixes: pushes.filter((one) => one.failed && !one.passed).length }
}
