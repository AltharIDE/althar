import { Effect, Schema } from 'effect'

import type { AttentionState, IssueChangeState, IssueDraftState, PlanState, ReviewDraftState, RunState, TaskState } from './vocabulary'

/*
 * The lifecycles drawn in docs/architecture/03 (provider session) and 05 (node
 * attempt, plan, run, task and attention request), and the issue drafts,
 * issue changes and review drafts of 06, as data. A row is made in one of the states it starts in, and moves
 * only along an edge listed here; a state with no edges is terminal.
 */

export const NodeAttemptState = Schema.Literals([
  'ready',
  'admitted',
  'running',
  'waiting_attention',
  'verifying',
  'succeeded',
  'failed',
  'cancelling',
  'cancelled',
  'uncertain',
  'reconciling',
  'held',
  'superseded',
])
export type NodeAttemptState = typeof NodeAttemptState.Type

export const ProviderSessionState = Schema.Literals([
  'probing',
  'auth_required',
  'ready',
  'starting',
  'active',
  'waiting_approval',
  'completed',
  'cancelling',
  'cancelled',
  'lost',
  'reconciling',
  'uncertain',
  'failed',
  'superseded',
])
export type ProviderSessionState = typeof ProviderSessionState.Type

export interface Lifecycle<S extends string> {
  readonly name: string
  /** The states a row is made in. */
  readonly starts: ReadonlyArray<S>
  readonly edges: { readonly [From in S]: ReadonlyArray<S> }
}

/**
 * An attempt is made admitted, as Althar admits a step as it makes its
 * attempt; `ready`, for one queued before it is admitted, is drawn, and
 * nothing writes it yet. `held` waits without a person, for example for a
 * usage limit to reset, and goes back to running; one held before it
 * started, or once the person answered it, for a place, its checkout or a
 * reset, is admitted again once it may start. One that couldn't start, or
 * held and not handed on, asks the person. A stop, a skip or a Ship ends an
 * attempt `cancelled` at once, without `cancelling`: its agent is stopped
 * after, and what it still says finds its attempt ended. A step's report
 * kept while it waits on the person, or before it ran, ends it `succeeded`.
 * A lead's step handed to another agent goes on in the same attempt. A
 * review handed over, or publishing tried again, ends `failed`, as its node,
 * which has no `superseded`, and a new attempt takes over; where the
 * hand-over failed to carry on, the attempt it ended waits on the person
 * again. `superseded` is drawn for a switch, and nothing writes it yet.
 */
export const nodeAttemptLifecycle: Lifecycle<NodeAttemptState> = {
  name: 'node attempt',
  starts: ['ready', 'admitted'],
  edges: {
    ready: ['admitted'],
    admitted: ['running', 'held', 'waiting_attention', 'succeeded', 'failed', 'cancelled'],
    running: ['waiting_attention', 'held', 'verifying', 'succeeded', 'failed', 'cancelling', 'cancelled', 'uncertain', 'superseded'],
    waiting_attention: ['running', 'held', 'succeeded', 'failed', 'cancelling', 'cancelled', 'superseded'],
    verifying: ['succeeded', 'failed', 'uncertain'],
    cancelling: ['cancelled', 'uncertain'],
    held: ['running', 'admitted', 'waiting_attention', 'failed', 'cancelling', 'cancelled', 'superseded'],
    uncertain: ['reconciling'],
    reconciling: ['succeeded', 'failed', 'waiting_attention'],
    succeeded: [],
    failed: ['waiting_attention'],
    cancelled: [],
    superseded: [],
  },
}

/** A session replaced by a switch ends as `superseded`, and its controller is fenced. */
export const providerSessionLifecycle: Lifecycle<ProviderSessionState> = {
  name: 'provider session',
  starts: ['probing'],
  edges: {
    probing: ['auth_required', 'ready', 'failed'],
    auth_required: ['ready', 'failed'],
    ready: ['starting'],
    starting: ['active', 'failed'],
    active: ['waiting_approval', 'completed', 'cancelling', 'lost', 'superseded'],
    waiting_approval: ['active', 'cancelling', 'lost', 'superseded'],
    cancelling: ['cancelled', 'uncertain'],
    lost: ['reconciling'],
    reconciling: ['active', 'uncertain', 'failed'],
    completed: [],
    cancelled: [],
    uncertain: [],
    failed: [],
    superseded: [],
  },
}

/**
 * A task is drafted with its plan and opens when its run starts; one asked
 * for with no plan to wait for, a review, and a worktree another tool made,
 * brought in, is made open. It is done once its change is merged, and open
 * again while its lead works on it after that, as the person asked
 * (ADR-034): done once more when that is. Abandoned, it settles without its
 * change, and the person can reopen it: open again, or a draft again with
 * its plan held, where it was abandoned before its plan started. One whose
 * pull request merges on its host after all is done.
 */
export const taskLifecycle: Lifecycle<TaskState> = {
  name: 'task',
  starts: ['draft', 'open'],
  edges: {
    draft: ['open', 'abandoned'],
    open: ['done', 'abandoned'],
    abandoned: ['open', 'draft', 'done'],
    done: ['open'],
  },
}

/**
 * A run is made running, as its plan starts, as a round of work after it
 * opens and as a Ship; `admitted`, for one that waits to be let in first, is
 * drawn, and nothing writes it yet. A run is suspended when the person stops
 * its task, or abandons it, and runs again when they resume it. Nothing ends
 * a suspended run but being resumed or cancelled.
 */
export const runLifecycle: Lifecycle<RunState> = {
  name: 'run',
  starts: ['admitted', 'running'],
  edges: {
    admitted: ['running', 'cancelled'],
    running: ['suspended', 'succeeded', 'failed', 'cancelled'],
    suspended: ['running', 'cancelled'],
    succeeded: [],
    failed: [],
    cancelled: [],
  },
}

/**
 * A call waits on the person while it is open (docs/architecture/01, "Core
 * lifetimes"), and ends answered, by the person or by the rules, expired, or
 * withdrawn: taken back, or with nothing left to answer it for. Ended, it
 * stays ended, and what is asked again is a new call, but for a stuck step's
 * call whose answer failed to carry on: it is open again, to answer anew.
 */
export const attentionRequestLifecycle: Lifecycle<AttentionState> = {
  name: 'attention request',
  starts: ['open'],
  edges: {
    open: ['answered', 'expired', 'withdrawn'],
    answered: ['open'],
    expired: [],
    withdrawn: [],
  },
}

/**
 * Changes to issues wait on the person, who applies them or discards them
 * (docs/architecture/06, "Changing issues"). Applying ends applied, or
 * failed where not every issue changed, and a failed card is applied again
 * or discarded; one being applied as Althar closed is failed on its next
 * start.
 */
export const issueChangeLifecycle: Lifecycle<IssueChangeState> = {
  name: 'issue change',
  starts: ['pending'],
  edges: {
    pending: ['applying', 'discarded'],
    applying: ['applied', 'failed'],
    failed: ['applying', 'discarded'],
    applied: [],
    discarded: [],
  },
}

/**
 * A plan is proposed, and waits on the person, counting down or held, as
 * their changes keep it: a new proposal for its task replaces it, a start
 * accepts it, and its task let go or its project removed declines it. An
 * acceptance that made no run, as Althar stopped between them, or one held
 * while its first step waited for a place, is proposed again, held. A plan
 * declined stays so: a task reopened before its plan started proposes it
 * anew.
 */
export const planLifecycle: Lifecycle<PlanState> = {
  name: 'plan',
  starts: ['proposed'],
  edges: {
    proposed: ['accepted', 'replaced', 'declined'],
    accepted: ['proposed', 'declined'],
    replaced: [],
    declined: [],
  },
}

/**
 * An issue the coordinator or a lead drafted waits on the person
 * (docs/architecture/06, "Drafting issues"). Filed, it waits its turn on its
 * tracker's account, is being filed as the tracker is asked, and waits again
 * where the tracker asks it to; it ends filed, failed where the tracker
 * refused it or it was never sent, or uncertain where its answer was lost.
 * Failed or uncertain, the person files it again or discards it; one being
 * filed can't be discarded, and one waiting can, which sends nothing.
 */
export const issueDraftLifecycle: Lifecycle<IssueDraftState> = {
  name: 'issue draft',
  starts: ['pending'],
  edges: {
    pending: ['waiting', 'discarded'],
    waiting: ['filing', 'failed', 'discarded'],
    filing: ['waiting', 'filed', 'failed', 'uncertain'],
    failed: ['waiting', 'discarded'],
    uncertain: ['waiting', 'discarded'],
    filed: [],
    discarded: [],
  },
}

/**
 * A review a lead drafted of someone else's pull request waits on the
 * person (docs/architecture/06, "Reviewing someone else's pull request"),
 * who posts it or discards it. Posting ends posted, failed where the host
 * refused it, or uncertain where its answer was lost; failed or uncertain,
 * it is posted again or discarded, and a failed one the lead drafts again
 * waits on the person again.
 */
export const reviewDraftLifecycle: Lifecycle<ReviewDraftState> = {
  name: 'review draft',
  starts: ['pending'],
  edges: {
    pending: ['posting', 'discarded'],
    posting: ['posted', 'failed', 'uncertain'],
    failed: ['pending', 'posting', 'discarded'],
    uncertain: ['posting', 'discarded'],
    posted: [],
    discarded: [],
  },
}

export const canTransition = <S extends string>(lifecycle: Lifecycle<S>, from: S, to: S): boolean => lifecycle.edges[from].includes(to)

export const isTerminal = <S extends string>(lifecycle: Lifecycle<S>, state: S): boolean => lifecycle.edges[state].length === 0

export class InvalidTransition extends Schema.TaggedError<InvalidTransition>()('InvalidTransition', {
  lifecycle: Schema.String,
  from: Schema.String,
  to: Schema.String,
}) {}

/** Succeeds with the new state when the lifecycle allows the move, and fails with `InvalidTransition` otherwise. */
export const transition = <S extends string>(lifecycle: Lifecycle<S>, from: S, to: S): Effect.Effect<S, InvalidTransition> =>
  canTransition(lifecycle, from, to) ? Effect.succeed(to) : Effect.fail(new InvalidTransition({ lifecycle: lifecycle.name, from, to }))
