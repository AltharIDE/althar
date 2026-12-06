import type { PlanStep } from '../../../src/store/plans/parameters'
import { teamChanges, teamLine } from '../../../src/workflow/plans/teamWords'
import { assert, describe, it } from '@effect/vitest'

const step = (over: Partial<PlanStep> = {}): PlanStep => ({
  key: 'implement',
  agentId: 'claude-code',
  model: 'large',
  effort: null,
  skipped: false,
  ...over,
})
const named = (choice: PlanStep) => `${choice.agentId}/${choice.model ?? 'own'}`

describe('what a change of a task’s team says', () => {
  it('names an effort-only move, a lead from its next turn, a review removed, and one from the next round', () => {
    const effort = teamChanges({ lead: { step: step({ effort: 'high' }), was: step({ effort: null }), when: 'now' } }, named)
    assert.deepStrictEqual(effort, [{ verb: 'changed', thing: 'the lead’s effort to high' }])
    assert.strictEqual(teamLine(effort[0]!), 'changed the lead’s effort to high')

    const defaultEffort = teamChanges(
      { lead: { step: step({ model: 'small', effort: null }), was: step({ model: 'large', effort: 'high' }), when: 'next_turn' } },
      named,
    )
    assert.deepStrictEqual(defaultEffort, [
      { verb: 'changed', thing: 'the lead to claude-code/small', note: 'It takes over from its next turn.' },
    ])
    assert.strictEqual(teamLine(defaultEffort[0]!), 'changed the lead to claude-code/small. It takes over from its next turn.')

    // Another agent's model is the lead changed, not only its effort.
    assert.deepStrictEqual(
      teamChanges(
        {
          lead: {
            step: step({ agentId: 'codex', model: 'large' }),
            was: step({ agentId: 'claude-code', model: 'large' }),
            when: 'now',
          },
        },
        named,
      ),
      [{ verb: 'changed', thing: 'the lead to codex/large' }],
    )
    // The effort it had, taken away: its own default.
    assert.deepStrictEqual(teamChanges({ lead: { step: step({ effort: null }), was: step({ effort: 'high' }), when: 'now' } }, named), [
      { verb: 'changed', thing: 'the lead’s effort to its default' },
    ])
    // A model the agent chooses, where one side had none.
    assert.deepStrictEqual(teamChanges({ lead: { step: step({ model: null }), was: step({ model: 'large' }), when: 'now' } }, named), [
      { verb: 'changed', thing: 'the lead to claude-code/own' },
    ])
    assert.deepStrictEqual(teamChanges({ lead: { step: step({ model: 'large' }), was: step({ model: null }), when: 'now' } }, named), [
      { verb: 'changed', thing: 'the lead to claude-code/large' },
    ])
    assert.deepStrictEqual(teamChanges({ review: { step: null, was: step({ key: 'review' }), when: 'now' } }, named), [
      { verb: 'removed', thing: 'the review' },
    ])
    // A review changed now, with no next round to wait for.
    assert.deepStrictEqual(
      teamChanges(
        {
          review: {
            step: step({ key: 'review', model: 'small' }),
            was: step({ key: 'review', model: 'large' }),
            when: 'now',
          },
        },
        named,
      ),
      [{ verb: 'changed', thing: 'the review to claude-code/small' }],
    )

    const nextRound = teamChanges(
      { review: { step: step({ key: 'review', model: 'small' }), was: step({ key: 'review' }), when: 'next_round' } },
      named,
    )
    assert.deepStrictEqual(nextRound, [
      { verb: 'changed', thing: 'the review to claude-code/small', note: 'It starts from the next round.' },
    ])
    assert.strictEqual(teamLine(nextRound[0]!), 'changed the review to claude-code/small. It starts from the next round.')
  })
})
