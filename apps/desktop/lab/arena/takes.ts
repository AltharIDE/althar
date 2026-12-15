import { Brand } from '@althar/ui/foundations'
import type { ModelInfo } from '@althar/ui/primitives'

import type { Choice } from '../../src/renderer/shared/models/models'
import type { Maker } from './state'

/*
 * The two entries, as the two models made them (entries/): Claude Opus 5.5
 * and GPT-6.2 Sol, from the same words, neither seeing the other's. What
 * each said of its own work is its own sentence (idea.txt).
 */

export const BRIEF =
  'Kiln is a pottery studio in Margate that runs Saturday classes. Design the page where someone gives a class to a friend: pick the class (wheel throwing, hand-building or glazing, £48 each), say who it’s for, write them a few words, pay. It should feel like giving a present, not like a checkout.'

/** What the person wrote to both, after the first versions. */
export const NOTE = 'How does Priya get it? Let me send it on a day I pick, or print it to hand over myself.'

/** What the person said of the part they pointed at on the booking page (D). */
export const FLAT = 'This bit’s flat. I can’t say why.'

export const CHOICE: Readonly<Record<Maker, Choice>> = {
  opus: { agentId: 'claude-code', model: 'opus-5.5', effort: 'high' },
  sol: { agentId: 'codex', model: 'gpt-6.2-sol', effort: 'high' },
}

export const MODEL: Readonly<Record<Maker, ModelInfo>> = {
  opus: {
    id: 'opus-5.5',
    name: 'Claude Opus 5.5',
    short: 'Opus 5.5',
    mark: Brand.Anthropic,
    runtime: 'claude-code',
    efforts: ['Low', 'Medium', 'High', 'Extra high'],
  },
  sol: {
    id: 'gpt-6.2-sol',
    name: 'GPT-6.2 Sol',
    short: 'GPT-6.2 Sol',
    mark: Brand.OpenAI,
    runtime: 'codex',
    efforts: ['Low', 'Medium', 'High', 'Extra high'],
  },
}

/** An entry's page, at a version. */
export const pageOf = (maker: Maker, version: number) => `/entries/${maker}/v${version}.html`

/** The booking page (D): as it is, or with the part as each model redid it. */
export const bookingOf = (who: Maker | 'now') => `/entries/booking/${who}.html`
