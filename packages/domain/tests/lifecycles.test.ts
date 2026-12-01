import { assert, describe, it } from '@effect/vitest'
import { Effect, Exit } from 'effect'

import {
  attentionRequestLifecycle,
  canTransition,
  InvalidTransition,
  isTerminal,
  issueChangeLifecycle,
  type Lifecycle,
  NodeAttemptState,
  nodeAttemptLifecycle,
  ProviderSessionState,
  providerSessionLifecycle,
  runLifecycle,
  taskLifecycle,
  transition,
} from '../src/lifecycles'
import { AttentionState, IssueChangeState, RunState, TaskState } from '../src/vocabulary'

const lifecycles = [
  { lifecycle: nodeAttemptLifecycle as Lifecycle<string>, states: NodeAttemptState.literals as ReadonlyArray<string> },
  { lifecycle: providerSessionLifecycle as Lifecycle<string>, states: ProviderSessionState.literals as ReadonlyArray<string> },
  { lifecycle: taskLifecycle as Lifecycle<string>, states: TaskState.literals as ReadonlyArray<string> },
  { lifecycle: runLifecycle as Lifecycle<string>, states: RunState.literals as ReadonlyArray<string> },
  { lifecycle: issueChangeLifecycle as Lifecycle<string>, states: IssueChangeState.literals as ReadonlyArray<string> },
  { lifecycle: attentionRequestLifecycle as Lifecycle<string>, states: AttentionState.literals as ReadonlyArray<string> },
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

      it('can reach every state from its first', () => {
        const [first] = states
        const seen = new Set([first])
        const queue = [first]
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

  it('ends a call answered, expired or withdrawn, and never opens it again', () => {
    for (const end of ['answered', 'expired', 'withdrawn'] as const) {
      assert.isTrue(canTransition(attentionRequestLifecycle, 'open', end))
      assert.isTrue(isTerminal(attentionRequestLifecycle, end))
    }
    assert.isFalse(canTransition(attentionRequestLifecycle, 'answered', 'open'))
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
