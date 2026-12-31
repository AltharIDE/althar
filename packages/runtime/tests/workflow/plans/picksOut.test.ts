import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { Accounts } from '../../../src/agents/accounts/accounts'
import { keepRanOut } from '../../../src/agents/accounts/quotaBlocks'
import { Models } from '../../../src/agents/models/models'
import * as Runtime from '../../../src/runtime'
import { onTheirWord, stepOf } from '../../../src/workflow/plans/stepPick'
import { Projects } from '../../../src/workspace/projects/projects'
import { repository, runtime, until } from '../../support/support'

/*
 * What an agent picks for a step (a lead, a reviewer, a helper) never goes to a quota that is out, however it names it, and
 * says so with what can be used. What the person named themselves does: their choice stands, and the step waits or asks as
 * their project's rule says.
 */

const workerId = `wrk_${'4'.repeat(32)}`

const ranOut = (agentId: string, on: string | null = null) =>
  Effect.gen(function* () {
    const [account] = yield* (yield* Accounts).of(agentId)
    const quota = { provider: null, pool: null, workerId: on, resetsAt: null, refused: true }
    yield* keepRanOut({ agentId, agentName: agentId, accountId: account?.id ?? '', quota })
  })

const opened = Effect.gen(function* () {
  yield* until((yield* Models).catalog, (all) => all.every((agent) => !agent.probing))
  const { projectId } = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  return projectId as ProjectId
})

describe('an agent’s pick whose quota is out', () => {
  it.live('is refused by the agent’s name, with its model or without, and goes another way by the model’s alone', () =>
    Effect.gen(function* () {
      const projectId = yield* opened
      yield* ranOut('opencode')
      for (const pick of [{ agent: 'opencode', model: 'large' }, { agent: 'opencode' }]) {
        const refused = yield* Effect.flip(stepOf(projectId, pick))
        assert.match(refused.message, /^Fake opencode is out of usage.*when it resets isn’t known: no new work goes to it\./)
        assert.include(refused.message, 'The models you can give work to now')
      }
      assert.notStrictEqual((yield* stepOf(projectId, { model: 'large' })).agentId, 'opencode')
      // For some other time, as an automation's, now says nothing of then.
      assert.strictEqual((yield* stepOf(projectId, { agent: 'opencode', model: 'large' }, undefined, { later: true })).agentId, 'opencode')
    }).pipe(Effect.provide(runtime(':memory:', {}))),
  )

  it.live('stands where the person named it, in the turn their own message began, and never on an agent’s word alone', () =>
    Effect.gen(function* () {
      const projectId = yield* opened
      for (const agentId of ['claude-code', 'codex', 'opencode']) yield* ranOut(agentId)
      const pick = { agent: 'opencode', model: 'large', person_asked: true }
      for (const access of [{ byPerson: false, turnId: 'turn' }, { byPerson: true, turnId: null }, {}])
        assert.include((yield* Effect.flip(stepOf(projectId, onTheirWord(access, pick)))).message, 'is out of usage')
      const theirs = { byPerson: true, turnId: 'turn' }
      assert.deepInclude(yield* stepOf(projectId, onTheirWord(theirs, pick)), { agentId: 'opencode', model: 'large' })
      assert.include((yield* Effect.flip(stepOf(projectId, onTheirWord(theirs, { agent: 'opencode' })))).message, 'is out of usage')
      // By the model's name alone too, though none of its ways is among those that can be used.
      assert.strictEqual((yield* stepOf(projectId, onTheirWord(theirs, { model: 'large', person_asked: true }))).model, 'large')
    }).pipe(Effect.provide(runtime(':memory:', {}))),
  )

  it.live('goes by the sign-in where it would run: a worker’s own, not this computer’s', () =>
    Effect.gen(function* () {
      const projectId = yield* opened
      yield* ranOut('opencode')
      yield* ranOut('codex', workerId)
      const there = { place: () => workerId }
      assert.strictEqual((yield* stepOf(projectId, { agent: 'opencode', model: 'large' }, undefined, there)).agentId, 'opencode')
      assert.include(
        (yield* Effect.flip(stepOf(projectId, { agent: 'codex', model: 'large' }, undefined, there))).message,
        'is out of usage',
      )
    }).pipe(Effect.provide(runtime(':memory:', {}))),
  )
})
