import { knownModelName } from '@althar/contracts'

import type { ModelFact } from './ModelFacts'

/**
 * Which model it is, whichever agent offers it: Codex's `gpt-6.2-sol` and OpenCode Go's are one. The list's id where it
 * knows the model, else its name as people know it, without what sets the same name apart in spelling ("GPT-6.2-Sol").
 */
export const modelKey = (
  fact: ModelFact | null,
  agent: { readonly id: string; readonly name: string },
  model: { readonly id: string; readonly name: string },
): string =>
  fact?.slug ??
  knownModelName(agent, model)
    .toLowerCase()
    .replace(/[\s_-]+/g, '')

/** Makers by the first part of the list's ids. */
const MAKERS: Readonly<Record<string, string>> = {
  anthropic: 'Anthropic',
  openai: 'OpenAI',
  google: 'Google',
  'z-ai': 'Z.ai',
  deepseek: 'DeepSeek',
  'x-ai': 'xAI',
  moonshotai: 'Moonshot',
  qwen: 'Alibaba',
  mistralai: 'Mistral',
  minimax: 'MiniMax',
  'meta-llama': 'Meta',
}

/**
 * Who makes a model: the maker the list's id names, else, for a model the list doesn't know, its agent's own (`strategy.maker`,
 * where the agent runs one maker's models alone) or what its name says.
 */
export const makerOf = (
  fact: ModelFact | null,
  agent: { readonly strategy: { readonly maker?: string } } | undefined,
  model?: { readonly id: string; readonly name: string },
): string | null => {
  if (fact === null) {
    const own = agent?.strategy.maker
    if (own !== undefined) return own
    // Maker identity still matters when the score cache has no entry for a
    // newly offered model. Provider prefixes (opencode-go) aren't makers.
    const name = `${model?.id.split('/').at(-1) ?? ''} ${model?.name ?? ''}`.toLowerCase()
    if (/\bclaude[- ]/.test(name)) return 'Anthropic'
    if (/\b(gpt[- ]|codex\b|o[1-9]\b)/.test(name)) return 'OpenAI'
    if (/\bgemini[- ]/.test(name)) return 'Google'
    if (/\bdeepseek[- ]/.test(name)) return 'DeepSeek'
    if (/\bglm[- ]/.test(name)) return 'Z.ai'
    if (/\bkimi[- ]/.test(name)) return 'Moonshot'
    return null
  }
  const prefix = fact.slug.slice(0, fact.slug.indexOf('/'))
  return MAKERS[prefix] ?? (prefix === '' ? null : `${prefix.charAt(0).toUpperCase()}${prefix.slice(1)}`)
}
