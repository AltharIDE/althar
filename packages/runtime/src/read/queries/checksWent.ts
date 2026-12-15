import type { ChangeSummary } from '@althar/contracts'
import { Option, Schema } from 'effect'

import { contentOf } from '../../store/threads/itemContent'

/*
 * How a pull request went, for its Change card on a task's Outputs (DEV-200): its checks passed on the push that opened
 * it, on every push since, or after so many fixes. Worked out from what Althar heard of it at each head (the observations
 * of its link: pushed, its checks running and finished, workflow/changes/listening.ts and changeHost.ts; a review on its
 * host) and when its lead was asked for changes once it was open, and never stored itself.
 *
 * A push is a head Althar saw, from the one that opened it. A fix is a push after a head that was sent back: its checks
 * failed there and never passed, a reviewer on its host asked for changes there and didn't approve it there after, or its
 * lead was asked for changes while it stood, by the person (Ask for changes, or anything they said to it) or by a review
 * step's findings. A failure that passed when run again was the checks', not the change's; and one push that answered
 * several is one fix, as the lead's fixes count it. It is said only while its checks pass on its head, so it never stands
 * beside a failure; and only for one Althar opened, which saw its first push.
 */

/** What was heard of a pull request, each at its head then: the head itself (pushed, or its checks running), its checks finished, a review on its host. */
export type Heard =
  | { readonly kind: 'seen'; readonly sha: string; readonly at: string }
  | {
      readonly kind: 'checks'
      readonly sha: string
      readonly at: string
      readonly outcome: 'passed' | 'failed'
      /** How many of those that count failed: none where only cancelled ones did. */
      readonly failed: number
    }
  | { readonly kind: 'review'; readonly sha: string; readonly at: string; readonly author: string; readonly verdict: string }

/** What a `checks` observation keeps that this reads; one kept before it counted its failures counts as failed. */
const Checks = Schema.Struct({ sha: Schema.String, outcome: Schema.String, failed: Schema.optional(Schema.Number) })
/** What `pushed` and `checks_running` keep: the head. */
const Seen = Schema.Struct({ sha: Schema.String })
/** What a `review` keeps: who, how, and the head it was heard at, where there was one. */
const Review = Schema.Struct({ author: Schema.String, verdict: Schema.String, sha: Schema.NullOr(Schema.String) })
const decodeChecks = Schema.decodeUnknownOption(Schema.fromJsonString(Checks))
const decodeSeen = Schema.decodeUnknownOption(Schema.fromJsonString(Seen))
const decodeReview = Schema.decodeUnknownOption(Schema.fromJsonString(Review))

/** One observation of a pull request's link, as heard; nothing where it says nothing of its heads. */
export const heardOf = (kind: string, payload: string, at: string): Heard | undefined => {
  switch (kind) {
    case 'checks':
      return Option.match(decodeChecks(payload), {
        onNone: () => undefined,
        onSome: ({ sha, outcome, failed }) =>
          outcome === 'passed' || outcome === 'failed'
            ? { kind: 'checks', sha, at, outcome, failed: failed ?? 1 }
            : { kind: 'seen', sha, at },
      })
    case 'pushed':
    case 'checks_running':
      return Option.match(decodeSeen(payload), { onNone: () => undefined, onSome: ({ sha }) => ({ kind: 'seen', sha, at }) })
    case 'review':
      return Option.match(decodeReview(payload), {
        onNone: () => undefined,
        onSome: ({ author, verdict, sha }) => (sha === null ? undefined : { kind: 'review', sha, at, author, verdict }),
      })
    default:
      return undefined
  }
}

/** Whether a review step's report sent the change back to its lead: changes asked, with findings, before any merge. */
export const reviewAsked = (content: string): boolean => {
  const report = contentOf('step_result', content)
  return report?.verdict === 'changes_requested' && (report.findings?.length ?? 0) > 0 && report.afterMerge === undefined
}

/** A head, from when Althar first saw it: whether its checks failed or passed there, and each reviewer's last word on it. */
interface Head {
  readonly since: string
  failed: boolean
  passed: boolean
  readonly reviewers: Map<string, 'approved' | 'changes_requested'>
  asked: boolean
}

/**
 * How it went, from what was heard of it in order and when its lead was asked for changes, at `head`: nothing where its
 * checks don't pass there now.
 */
export const checksWentOf = (
  heard: ReadonlyArray<Heard>,
  asked: ReadonlyArray<string>,
  head: string | null,
): ChangeSummary['checksWent'] => {
  const finished = heard.flatMap((one) => (one.kind === 'checks' ? [one] : []))
  if (head === null || finished.findLast((one) => one.sha === head)?.outcome !== 'passed') return undefined
  // Each head in the order Althar first saw it.
  const heads = new Map<string, Head>()
  for (const one of heard) {
    const its = heads.get(one.sha) ?? { since: one.at, failed: false, passed: false, reviewers: new Map(), asked: false }
    heads.set(one.sha, its)
    if (one.kind === 'checks') {
      its.failed ||= one.outcome === 'failed' && one.failed > 0
      its.passed ||= one.outcome === 'passed'
    }
    // A comment alone asks nothing; an approval after an ask for changes on the same head answers it without a push.
    if (one.kind === 'review' && (one.verdict === 'approved' || one.verdict === 'changes_requested'))
      its.reviewers.set(one.author, one.verdict)
  }
  const order = [...heads.values()]
  // An ask goes to the head that stood when it was made: the first, made before Althar saw any.
  for (const at of asked) {
    const stood = order.findLast((one) => one.since <= at) ?? order[0]
    if (stood !== undefined) stood.asked = true
  }
  const sentBack = [...heads].filter(
    ([sha, its]) => sha !== head && ((its.failed && !its.passed) || its.asked || [...its.reviewers.values()].includes('changes_requested')),
  )
  return { pushes: heads.size, fixes: sentBack.length }
}
