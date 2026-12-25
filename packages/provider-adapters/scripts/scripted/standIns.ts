/*
 * How each agent is stood before the stand-in model: its pinned version, and what a person would have in their home
 * to use a provider of their own, written into a throwaway home. Nothing here changes how Althar starts the agent:
 * its launch, modes, held options and permission meanings are the registry's, and only the home it runs in differs.
 * An agent that can't be stood so says why, and is reported as not testable, never left out.
 */
import { mkdirSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

import type { AgentId } from '../../src/registry/registry'
import type { Pin } from './install'

/** The two models the stand-in says it has: the one a session starts on, and one to change to. */
export const MODELS = { first: 'scripted-one', second: 'scripted-two' } as const

/** The name the stand-in's provider has in an agent's settings. */
const PROVIDER = 'scripted'
/** A key no service knows: the stand-in checks none, and an agent may refuse to start with none set. */
const KEY = 'scripted-no-key'

export interface StandIn {
  readonly pin: Pin
  /** The protocol the agent speaks to a provider of the person's own, as the stand-in serves it. */
  readonly protocol: 'openai-chat-completions'
  /**
   * Writes the settings that name the stand-in as the agent's provider, at `url`, with both models, into the home; and
   * what its environment needs beside (never a key: Althar passes no provider key on).
   */
  readonly settle: (home: string, url: string) => Readonly<Record<string, string>>
  /**
   * Whether a session is put on its first model as it starts, though it says it is on it already. Copilot CLI 1.0.129,
   * with no GitHub sign-in, says a new session is on the provider's model, and ends every turn with "No GitHub OAuth
   * token or Copilot HMAC key provided" until the model option is set (seen 25 December 2026).
   */
  readonly choosesModel?: true
  /** A model as the agent's model option names it. */
  readonly model: (id: string) => string
}

const json = (path: string, value: unknown) => {
  mkdirSync(dirname(path), { recursive: true })
  writeFileSync(path, `${JSON.stringify(value, null, 2)}\n`)
}

/** Why an agent isn't run this round, for those the runner knows of and can't stand before the stand-in yet. */
export const notYet: Partial<Record<AgentId, string>> = {
  'claude-code': 'It speaks Anthropic’s Messages to its model, which the stand-in doesn’t serve yet.',
  codex: 'It speaks OpenAI’s Responses to its model, which the stand-in doesn’t serve yet.',
  'copilot-direct': 'Althar’s own agent loop with Copilot’s inference: it starts no program, and needs a stand-in of its own.',
  antigravity: 'No way to name another model endpoint was found: it runs only signed in to Google.',
  junie: 'Not tried yet: a provider of one’s own is documented, and it may still ask for a JetBrains sign-in.',
  grok: 'Not tried yet: an endpoint of one’s own can be set, and whether it runs signed out isn’t known.',
  kimi: 'Not tried yet: an endpoint of one’s own can be set, and whether it runs signed out isn’t known.',
  'mistral-vibe': 'Not tried yet: an endpoint of one’s own can be set, and whether it runs signed out isn’t known.',
}

export const standIns: Partial<Record<AgentId, StandIn>> = {
  /*
   * Its global config (`~/.config/opencode/opencode.json`), where a person adds a provider. Althar's own config comes
   * in `OPENCODE_CONFIG_CONTENT`, which OpenCode lays over this one, so its asking stays as Althar holds it.
   */
  opencode: {
    pin: { from: 'release', tag: 'v2.6.7' },
    protocol: 'openai-chat-completions',
    settle: (home, url) => {
      json(join(home, '.config', 'opencode', 'opencode.json'), {
        $schema: 'https://opencode.ai/config.json',
        provider: {
          [PROVIDER]: {
            npm: '@ai-sdk/openai-compatible',
            name: 'Scripted',
            options: { baseURL: `${url}/v1`, apiKey: KEY },
            models: Object.fromEntries(Object.values(MODELS).map((id) => [id, { name: id, tool_call: true }])),
          },
        },
        model: `${PROVIDER}/${MODELS.first}`,
        small_model: `${PROVIDER}/${MODELS.first}`,
        autoupdate: false,
        share: 'disabled',
      })
      return {}
    },
    model: (id) => `${PROVIDER}/${id}`,
  },
  /*
   * Its settings (`~/.qwen/settings.json`): `modelProviders.openai`, each model with its address and the name of the
   * variable its key is in, which the settings' own `env` gives.
   */
  'qwen-code': {
    pin: { from: 'npm', package: '@qwen-code/qwen-code', version: '0.31.1', bin: 'qwen' },
    protocol: 'openai-chat-completions',
    settle: (home, url) => {
      json(join(home, '.qwen', 'settings.json'), {
        env: { SCRIPTED_API_KEY: KEY },
        modelProviders: {
          openai: Object.values(MODELS).map((id) => ({ id, name: id, envKey: 'SCRIPTED_API_KEY', baseUrl: `${url}/v1` })),
        },
        security: { auth: { selectedType: 'openai' } },
        model: { name: MODELS.first },
        privacy: { usageStatisticsEnabled: false },
        general: { enableAutoUpdate: false, disableAutoUpdate: true },
      })
      return {}
    },
    model: (id) => id,
  },
  /* Its providers file (`~/.copilot/providers.json`): a provider of the person's own, and the models it has. */
  copilot: {
    pin: { from: 'release', tag: 'v1.0.129' },
    protocol: 'openai-chat-completions',
    settle: (home, url) => {
      json(join(home, '.copilot', 'providers.json'), {
        providers: [{ name: PROVIDER, type: 'openai', baseUrl: `${url}/v1`, apiKey: KEY }],
        models: Object.values(MODELS).map((id) => ({
          id,
          provider: PROVIDER,
          name: id,
          capabilities: { supports: { toolCalls: true, streaming: true, vision: false } },
        })),
      })
      return {}
    },
    choosesModel: true,
    model: (id) => `${PROVIDER}/${id}`,
  },
}
