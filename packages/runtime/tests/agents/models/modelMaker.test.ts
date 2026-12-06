import { agents } from '@althar/provider-adapters'

import type { ModelFact } from '../../../src/agents/models/modelFacts'
import { makerOf } from '../../../src/agents/models/modelMaker'
import { assert, describe, it } from '@effect/vitest'

const fact = (slug: string): ModelFact => ({ slug }) as ModelFact

describe('who makes a model', () => {
  it('knows an agent’s own maker, a model’s name, and the list’s prefixes, known or not', () => {
    // The agent's own maker, for a model the list doesn't know, as its strategy says.
    assert.strictEqual(makerOf(null, agents['claude-code']), 'Anthropic')
    assert.strictEqual(makerOf(null, agents.codex), 'OpenAI')
    // An agent with no maker of its own and no model to name has none, nor has one the runtime doesn't know.
    assert.strictEqual(makerOf(null, agents.opencode), null)
    assert.strictEqual(makerOf(null, undefined), null)
    // A model's name, where its agent has no maker of its own.
    for (const [id, maker] of [
      ['claude-sonnet-5', 'Anthropic'],
      ['gpt-6.1', 'OpenAI'],
      ['codex-mini', 'OpenAI'],
      ['o3', 'OpenAI'],
      ['gemini-3', 'Google'],
      ['deepseek-v4', 'DeepSeek'],
      ['glm-5', 'Z.ai'],
      ['kimi-k3', 'Moonshot'],
      ['qwen3', null],
    ] as const)
      assert.strictEqual(makerOf(null, agents.opencode, { id, name: id }), maker, id)
    // The list's prefix, known or not, and its empty case.
    assert.strictEqual(makerOf(fact('anthropic/claude-sonnet-5'), agents.opencode), 'Anthropic')
    assert.strictEqual(makerOf(fact('acme/rocket-1'), agents.opencode), 'Acme')
    assert.strictEqual(makerOf(fact('/no-prefix'), agents.opencode), null)
  })
})
