import { isAgentDefault, knownModelName, modelName } from '@althar/contracts'
import { agents } from '@althar/provider-adapters'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from 'vitest'

import { missedWords } from '../../../src/agents/models/missedReports'
import { factFor, factsIn } from '../../../src/agents/models/modelFacts'
import { makerOf, modelKey } from '../../../src/agents/models/modelMaker'
import { lighterOf, usedPercent } from '../../../src/agents/models/modelMoves'

/*
 * How a model is named where several agents' meet, who makes it, what the list knows of it and which is the lighter, for the
 * Rust to say the same (apps/runtime/crates/place/tests/agents/model_names.rs).
 */

const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/place/tests/vectors/model-names.json', import.meta.url))
afterAll(kept)

const scored = (id: unknown, scores?: object, more: object = {}) => ({
  id,
  ...(scores === undefined ? {} : { benchmarks: { artificial_analysis: scores } }),
  ...more,
})
const LISTS: Readonly<Record<string, unknown>> = {
  'no list': null,
  'a list of nothing': { data: 'x' },
  'a list': {
    data: [
      scored(7),
      null,
      scored('openai/gpt-6-luna:free', { intelligence_index: 1 }),
      scored('reseller/gpt-6-luna', undefined, { context_length: '128000' }),
      scored('openai/gpt-6-luna', { intelligence_index: 48.5, coding_index: '45', agentic_index: null }),
      scored('other/gpt-6-luna', { intelligence_index: 99 }),
      scored(
        'anthropic/claude-sonnet-5.5',
        { intelligence_index: 57 },
        { pricing: { prompt: '0.000003', completion: '0.000015', input_cache_read: '0.0000003' } },
      ),
      scored('Free/One', {}, { pricing: { prompt: '0', completion: 0 } }),
      scored('half/priced', {}, { pricing: { prompt: '0.000001' } }),
      scored(
        'odd/numbers',
        { intelligence_index: '', coding_index: ' 12 ', agentic_index: '1x' },
        { context_length: '1e5', pricing: { prompt: 'free', completion: '1' } },
      ),
      scored('odder/numbers-2', { intelligence_index: true, coding_index: 'NaN', agentic_index: 'Infinity' }, { context_length: -1 }),
      scored('xiaomi/mimo-v2.6-flash', { intelligence_index: 40 }),
      scored('noslash', { intelligence_index: 3 }),
      scored('/leading', { intelligence_index: 2 }),
    ],
  },
}

const MODELS: ReadonlyArray<readonly [string, string]> = [
  ['gpt-6-luna', '6 Luna'],
  ['openai/gpt-6-luna', 'GPT-6 Luna'],
  ['sonnet', 'Sonnet 5.5'],
  ['claude-sonnet-5.5', 'claude sonnet'],
  ['default', 'Default (recommended)'],
  ['defaulted', 'Defaulted'],
  ['x', 'default_model'],
  ['opencode/mimo-v2.6-flash-free', 'OpenCode Zen/MiMo-V2.6-Flash Free'],
  ['opencode-go/glm-5.3', 'OpenCode Go/GLM-5.3 (New)'],
  ['mistral-4-large', '4 Large'],
  ['ab1-4', '4'],
  ['-4', '4'],
  ['gemini-4-pro', '  Gemini 4 Pro  '],
  ['o4-mini', 'o4 Mini'],
  ['codex', 'Codex'],
  ['deep/seek', 'DeepSeek V4'],
  ['noslash', 'Noslash'],
  ['leading', 'Leading'],
  ['one', 'One'],
  ['k', 'Kimi K3'],
  ['', ''],
  ['é', 'Émile 2'],
]

describe('models’ names, kept for the Rust', () => {
  it('reads the list', () => {
    for (const [name, list] of Object.entries(LISTS))
      vector(`list: ${name}`, list, Object.fromEntries([...factsIn(list)].toSorted(([a], [b]) => (a < b ? -1 : 1))))
  })

  it('names each model, and finds it in the list', () => {
    const facts = factsIn(LISTS['a list'])
    for (const agent of ['claude-code', 'codex', 'opencode'].map((id) => Object.values(agents).find((one) => one.id === id)!))
      for (const [id, name] of MODELS) {
        const model = { id, name }
        const fact = factFor(facts, agent, model)
        vector(
          `model: ${agent.id} ${id} ${name}`,
          { agentId: agent.id, ...model },
          {
            name: modelName(agent.name, model).name,
            known: knownModelName(agent, model),
            default: isAgentDefault(model),
            fact: fact?.slug ?? null,
            key: modelKey(fact, agent, model),
            maker: makerOf(fact, agent, model),
            said: makerOf(null, undefined, model),
          },
        )
      }
  })

  it('finds the lighter model', () => {
    const one = (id: string, intelligence: number | null, blocked = false) => ({ id, intelligence, blocked })
    const all = [one('a', 62), one('b', 48), one('c', 57, true), one('d', 55), one('e', 55), one('f', null)]
    for (const current of [null, 10, 48, 55, 60, 70])
      vector(`lighter than ${current}`, { current, models: all }, lighterOf({ intelligence: current }, all as never)?.id ?? null)
    for (const left of [0, 2.5, 7.6, 99.99, 100, -3, 104]) vector(`used: ${left} left`, left, usedPercent(left))
    for (const count of [1, 2, 11]) vector(`missed: ${count}`, count, missedWords(count))
  })
})
