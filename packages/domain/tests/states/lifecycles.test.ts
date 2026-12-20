import { vectors } from '@althar/testing/vectors'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Exit, Result } from 'effect'

import {
  attentionRequestLifecycle,
  canTransition,
  InvalidTransition,
  isTerminal,
  issueChangeLifecycle,
  issueDraftLifecycle,
  type Lifecycle,
  NodeAttemptState,
  nodeAttemptLifecycle,
  planLifecycle,
  ProviderSessionState,
  providerSessionLifecycle,
  reviewDraftLifecycle,
  runLifecycle,
  taskLifecycle,
  transition,
} from '../../src/states/lifecycles'
import {
  AttentionState,
  IssueChangeState,
  IssueDraftState,
  PlanState,
  ReviewDraftState,
  RunState,
  TaskState,
} from '../../src/states/vocabulary'

const lifecycles = [
  { lifecycle: nodeAttemptLifecycle as Lifecycle<string>, states: NodeAttemptState.literals as ReadonlyArray<string> },
  { lifecycle: providerSessionLifecycle as Lifecycle<string>, states: ProviderSessionState.literals as ReadonlyArray<string> },
  { lifecycle: taskLifecycle as Lifecycle<string>, states: TaskState.literals as ReadonlyArray<string> },
  { lifecycle: runLifecycle as Lifecycle<string>, states: RunState.literals as ReadonlyArray<string> },
  { lifecycle: issueChangeLifecycle as Lifecycle<string>, states: IssueChangeState.literals as ReadonlyArray<string> },
  { lifecycle: attentionRequestLifecycle as Lifecycle<string>, states: AttentionState.literals as ReadonlyArray<string> },
  { lifecycle: planLifecycle as Lifecycle<string>, states: PlanState.literals as ReadonlyArray<string> },
  { lifecycle: issueDraftLifecycle as Lifecycle<string>, states: IssueDraftState.literals as ReadonlyArray<string> },
  { lifecycle: reviewDraftLifecycle as Lifecycle<string>, states: ReviewDraftState.literals as ReadonlyArray<string> },
]

describe('lifecycles', () => {
  for (const { lifecycle, states } of lifecycles) {
    describe(lifecycle.name, () => {
      it('lists every state once, and moves only to states it knows', () => {
        assert.deepStrictEqual(Object.keys(lifecycle.edges).toSorted(), [...states].toSorted())
        for (const targets of Object.values(lifecycle.edges)) {
          for (const target of targets) assert.include(states, target)
          assert.strictEqual(new Set(targets).size, targets.length)
        }
      })

      it('starts in states it knows, and can reach every state from where it starts', () => {
        assert.isNotEmpty(lifecycle.starts)
        for (const start of lifecycle.starts) assert.include(states, start)
        const seen = new Set(lifecycle.starts)
        const queue = [...lifecycle.starts]
        while (queue.length > 0) {
          const state = queue.shift() as string
          for (const next of lifecycle.edges[state] ?? []) {
            if (!seen.has(next)) {
              seen.add(next)
              queue.push(next)
            }
          }
        }
        assert.deepStrictEqual(seen, new Set(states))
      })

      it('never leaves a terminal state', () => {
        for (const state of states) {
          if (isTerminal(lifecycle, state)) {
            for (const other of states) assert.isFalse(canTransition(lifecycle, state, other))
          }
        }
      })
    })
  }

  it('ends a node attempt that another agent takes over as superseded', () => {
    assert.isTrue(canTransition(nodeAttemptLifecycle, 'running', 'superseded'))
    assert.isTrue(isTerminal(nodeAttemptLifecycle, 'superseded'))
    assert.isTrue(canTransition(providerSessionLifecycle, 'active', 'superseded'))
  })

  it('holds an attempt without a person, and lets it run again or pass to another agent', () => {
    assert.isTrue(canTransition(nodeAttemptLifecycle, 'running', 'held'))
    assert.isTrue(canTransition(nodeAttemptLifecycle, 'held', 'running'))
    assert.isTrue(canTransition(nodeAttemptLifecycle, 'held', 'superseded'))
    assert.isFalse(canTransition(nodeAttemptLifecycle, 'held', 'succeeded'))
  })

  it('makes an attempt admitted, and holds one before it starts until it is given its place', () => {
    assert.include(nodeAttemptLifecycle.starts, 'admitted')
    assert.isTrue(canTransition(nodeAttemptLifecycle, 'admitted', 'held'))
    assert.isTrue(canTransition(nodeAttemptLifecycle, 'held', 'admitted'))
    // One that can't start asks the person, and one the person answered may wait for a place.
    assert.isTrue(canTransition(nodeAttemptLifecycle, 'admitted', 'waiting_attention'))
    assert.isTrue(canTransition(nodeAttemptLifecycle, 'waiting_attention', 'held'))
  })

  it('ends an attempt at once where its task stops, and failed where it is handed over, which may wait on the person again', () => {
    for (const from of ['running', 'waiting_attention', 'held'] as const)
      assert.isTrue(canTransition(nodeAttemptLifecycle, from, 'cancelled'))
    for (const from of ['admitted', 'waiting_attention', 'held'] as const)
      assert.isTrue(canTransition(nodeAttemptLifecycle, from, 'failed'))
    assert.deepStrictEqual(nodeAttemptLifecycle.edges.failed, ['waiting_attention'])
    // Nothing else leaves an end.
    for (const end of ['succeeded', 'cancelled', 'superseded'] as const) assert.isTrue(isTerminal(nodeAttemptLifecycle, end))
  })

  it('reopens an abandoned task, and a merged one only for more work, never as a draft', () => {
    assert.isTrue(canTransition(taskLifecycle, 'open', 'abandoned'))
    assert.isTrue(canTransition(taskLifecycle, 'abandoned', 'open'))
    // Its pull request merged on the host after all, it is done.
    assert.isTrue(canTransition(taskLifecycle, 'abandoned', 'done'))
    // A merged task goes back to work when its lead does (ADR-034), and is done again once that is.
    assert.isFalse(isTerminal(taskLifecycle, 'done'))
    assert.isTrue(canTransition(taskLifecycle, 'done', 'open'))
    assert.isTrue(canTransition(taskLifecycle, 'open', 'done'))
    assert.isFalse(canTransition(taskLifecycle, 'done', 'abandoned'))
    assert.isFalse(canTransition(taskLifecycle, 'done', 'draft'))
  })

  it('suspends a stopped run until it runs again or is cancelled', () => {
    assert.isTrue(canTransition(runLifecycle, 'running', 'suspended'))
    assert.isTrue(canTransition(runLifecycle, 'suspended', 'running'))
    assert.isFalse(canTransition(runLifecycle, 'suspended', 'succeeded'))
    assert.isFalse(canTransition(runLifecycle, 'cancelled', 'running'))
  })

  it('applies issue changes again only where they failed, and never once applied or discarded', () => {
    assert.isTrue(canTransition(issueChangeLifecycle, 'failed', 'applying'))
    assert.isFalse(canTransition(issueChangeLifecycle, 'pending', 'applied'))
    assert.isTrue(isTerminal(issueChangeLifecycle, 'applied'))
    assert.isTrue(isTerminal(issueChangeLifecycle, 'discarded'))
  })

  it('ends a call answered, expired or withdrawn, and opens again only one answered, whose answer failed to carry on', () => {
    for (const end of ['answered', 'expired', 'withdrawn'] as const) assert.isTrue(canTransition(attentionRequestLifecycle, 'open', end))
    assert.isTrue(isTerminal(attentionRequestLifecycle, 'expired'))
    assert.isTrue(isTerminal(attentionRequestLifecycle, 'withdrawn'))
    assert.deepStrictEqual(attentionRequestLifecycle.edges.answered, ['open'])
    assert.isFalse(canTransition(attentionRequestLifecycle, 'answered', 'withdrawn'))
  })

  it('makes a task a draft or open, and a run admitted or running', () => {
    assert.deepStrictEqual(taskLifecycle.starts, ['draft', 'open'])
    assert.deepStrictEqual(runLifecycle.starts, ['admitted', 'running'])
    assert.isFalse(canTransition(taskLifecycle, 'draft', 'done'))
  })

  it('proposes a plan again only from an acceptance, and never once it is replaced or declined', () => {
    assert.deepStrictEqual(planLifecycle.starts, ['proposed'])
    assert.isTrue(canTransition(planLifecycle, 'accepted', 'proposed'))
    assert.isTrue(canTransition(planLifecycle, 'accepted', 'declined'))
    assert.isFalse(canTransition(planLifecycle, 'accepted', 'replaced'))
    assert.isTrue(isTerminal(planLifecycle, 'replaced'))
    assert.isTrue(isTerminal(planLifecycle, 'declined'))
  })

  it('files a draft only after it waits its turn, and discards none being filed or sent', () => {
    assert.isFalse(canTransition(issueDraftLifecycle, 'pending', 'filing'))
    assert.isFalse(canTransition(issueDraftLifecycle, 'waiting', 'filed'))
    assert.isFalse(canTransition(issueDraftLifecycle, 'filing', 'discarded'))
    assert.isTrue(canTransition(issueDraftLifecycle, 'waiting', 'discarded'))
    // Only a draft the tracker was asked for may be on it.
    assert.isFalse(canTransition(issueDraftLifecycle, 'waiting', 'uncertain'))
    assert.isFalse(canTransition(reviewDraftLifecycle, 'pending', 'posted'))
    assert.isFalse(canTransition(reviewDraftLifecycle, 'posting', 'discarded'))
    // Drafted again, a review not posted waits on the person; one perhaps posted keeps its warning.
    assert.isTrue(canTransition(reviewDraftLifecycle, 'failed', 'pending'))
    assert.isFalse(canTransition(reviewDraftLifecycle, 'uncertain', 'pending'))
  })

  it('reconciles an uncertain attempt before deciding its outcome', () => {
    assert.isFalse(canTransition(nodeAttemptLifecycle, 'uncertain', 'succeeded'))
    assert.isTrue(canTransition(nodeAttemptLifecycle, 'uncertain', 'reconciling'))
    assert.isTrue(canTransition(nodeAttemptLifecycle, 'reconciling', 'succeeded'))
  })

  it.effect('transition succeeds along an edge', () =>
    Effect.gen(function* () {
      assert.strictEqual(yield* transition(nodeAttemptLifecycle, 'admitted', 'running'), 'running')
    }),
  )

  it.effect('transition fails with InvalidTransition off an edge', () =>
    Effect.gen(function* () {
      const exit = yield* Effect.exit(transition(nodeAttemptLifecycle, 'succeeded', 'running'))
      assert.isTrue(Exit.isFailure(exit))
      const error = yield* Effect.flip(transition(providerSessionLifecycle, 'completed', 'active'))
      assert.instanceOf(error, InvalidTransition)
      assert.deepStrictEqual([error.lifecycle, error.from, error.to], ['provider session', 'completed', 'active'])
    }),
  )
})

/*
 * What the lifecycles answer, kept for the domain's crate in Rust to answer the same
 * (apps/runtime/crates/domain/tests/lifecycles.rs; docs/plans/native/runtime.md, 4c): each lifecycle's starts and
 * edges, and for every state, and a state none of them knows (one a newer release wrote), whether it is terminal and
 * whether a row may be made in it; for every pair of them, `canTransition`, `transition` and what the runtime's `move`
 * says of the edge. `canTransition`, `isTerminal` and `transition` take only states their lifecycle knows.
 */

/** A state no lifecycle knows, as one a newer release wrote. */
const NEWER = 'written_by_a_newer_release'
/** Whose move or make the refusals name, and the row they move. */
const BY = 'Runs.started'
const ID = 'task_0192f0b3c4d57e8f9a0b1c2d3e4f5a6b'

/*
 * The edge checks of the runtime's `move` and `make` (packages/runtime/src/store/records/records.ts), which this
 * package can't import, as it sits below the runtime: the same rule, `drawn`, and the same words, `an` and the
 * refusals `move` and `make` give `forbidden`.
 */
const an = (lifecycle: Lifecycle<string>) => `${/^[aeiou]/.test(lifecycle.name) ? 'An' : 'A'} ${lifecycle.name}`
const drawn = (lifecycle: Lifecycle<string>, from: string, to: string) =>
  from === to || (Object.hasOwn(lifecycle.edges, from) && canTransition(lifecycle, from, to))
const moved = (lifecycle: Lifecycle<string>, from: string, to: string) =>
  drawn(lifecycle, from, to)
    ? null
    : `${an(lifecycle)} may not move from ${from} to ${to}, which its lifecycle doesn't draw: by ${BY} (${ID})`
const made = (lifecycle: Lifecycle<string>, state: string) =>
  lifecycle.starts.includes(state) ? null : `${an(lifecycle)} may not be made ${state}, where its lifecycle doesn't start: by ${BY}`

const transitioned = (lifecycle: Lifecycle<string>, from: string, to: string) =>
  Result.match(Effect.runSync(Effect.result(transition(lifecycle, from, to))), {
    onSuccess: (state) => ({ ok: state }),
    onFailure: (error) => ({ error: { tag: error._tag, lifecycle: error.lifecycle, from: error.from, to: error.to } }),
  })

describe('lifecycle vectors', () => {
  it('keeps what each lifecycle answers, for the crate in Rust', () => {
    const kept = vectors(new URL('../../../../apps/runtime/crates/domain/tests/vectors/lifecycles.json', import.meta.url))
    for (const { lifecycle } of lifecycles) {
      const states = Object.keys(lifecycle.edges)
      const known = (state: string) => states.includes(state)
      kept.vector(lifecycle.name, { lifecycle: lifecycle.name }, { starts: lifecycle.starts, edges: Object.entries(lifecycle.edges) })
      for (const state of [...states, NEWER])
        kept.vector(
          `${lifecycle.name}: ${state}`,
          { lifecycle: lifecycle.name, state },
          { ...(known(state) ? { isTerminal: isTerminal(lifecycle, state) } : {}), make: made(lifecycle, state) },
        )
      for (const from of [...states, NEWER])
        for (const to of [...states, NEWER])
          kept.vector(
            `${lifecycle.name}: ${from} to ${to}`,
            { lifecycle: lifecycle.name, from, to },
            {
              ...(known(from) ? { canTransition: canTransition(lifecycle, from, to), transition: transitioned(lifecycle, from, to) } : {}),
              move: moved(lifecycle, from, to),
            },
          )
    }
    kept.kept()
  })

  it('refuses a move to a state no lifecycle knows, but staying where a row stands', () => {
    assert.strictEqual(moved(taskLifecycle as Lifecycle<string>, NEWER, NEWER), null)
    assert.strictEqual(
      moved(taskLifecycle as Lifecycle<string>, NEWER, 'open'),
      `A task may not move from ${NEWER} to open, which its lifecycle doesn't draw: by ${BY} (${ID})`,
    )
    assert.strictEqual(
      made(issueDraftLifecycle as Lifecycle<string>, 'filed'),
      `An issue draft may not be made filed, where its lifecycle doesn't start: by ${BY}`,
    )
  })
})
