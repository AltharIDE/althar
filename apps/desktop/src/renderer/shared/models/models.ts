import { useSyncExternalStore } from 'react'

import {
  type AgentModels,
  type AgentStatus,
  type ProjectWorker,
  agentDefaultName,
  isAgentDefault,
  knownModelName,
  modelName as namedAmongAgents,
  standsFor,
  workerAgentUnfit,
} from '@althar/contracts'
import { type RuntimeInfo } from '@althar/ui/composer'
import { Brand, Lab, labBrand } from '@althar/ui/foundations'
import { type ModelInfo } from '@althar/ui/primitives'
import { words } from '@althar/words'

import type { Client, Start } from '../../data/client'
import { device } from '../words/device'

/*
 * The models every agent offers, as the kit's pickers take them: one list,
 * whichever agent runs each (ADR-015: the model is what counts, the agent a
 * way to it, said on hover). A model is known by its agent and its own id
 * together, since two agents may name theirs alike, and named as people know
 * it. It carries its maker's mark, found from its name, or the agent's maker
 * where the name says nothing. An agent's own default isn't a model of its
 * own: it shows as the model it stands for. An agent whose models aren't
 * known yet is one entry: its own default. Models the person switched off
 * are left out, but where they are switched on again. Each model has effort levels of its own, and some none. A model's
 * default effort is the person's, kept by the runtime, which starts every
 * session on it there, or else the one it starts at by itself. Pins are only
 * how this window lists models, so they stay in its storage; until the
 * person pins one, each agent's current model is pinned.
 */

/** Who runs a conversation: an agent, its model, how hard it thinks. Null is the agent's own. */
export interface Choice {
  readonly agentId: string
  readonly model: string | null
  readonly effort: string | null
}

/** A model's id in the kit's lists: its agent's id, then its own; an agent's own default has none. */
export const keyOf = (agentId: string, model: string | null): string => `${agentId}:${model ?? ''}`

/** The agent and model a key names. Agent ids have no colon; a model's may. */
export const choiceOf = (key: string): { readonly agentId: string; readonly model: string | null } => {
  const at = key.indexOf(':')
  const model = key.slice(at + 1)
  return { agentId: key.slice(0, at), model: model === '' ? null : model }
}

/** A model's id without the provider an agent puts before it: `opencode-go/deepseek-v4.1-flash` is `deepseek-v4.1-flash`. */
const bareModel = (id: string): string => (id.includes('/') ? id.slice(id.indexOf('/') + 1) : id)

/** The provider an agent puts before a model's id, as it writes it: `opencode-go` for `opencode-go/deepseek-v4.1-flash`; null where it puts none. */
const providerIn = (id: string): string | null => (id.includes('/') ? id.slice(0, id.indexOf('/')) : null)

/**
 * Whether two ids name the same model: the same id, or the same bare id with
 * a provider on neither or only one side (an agent may list it either way).
 * Two different providers are two routes, not one model.
 */
const sameModel = (one: string, other: string): boolean => {
  if (one === other) return true
  if (bareModel(one) !== bareModel(other)) return false
  const oneProvider = providerIn(one)
  const otherProvider = providerIn(other)
  return oneProvider === null || otherProvider === null || oneProvider.toLowerCase() === otherProvider.toLowerCase()
}

/** Words a model's id doesn't say in lower case, for a name nothing else knows: DeepSeek, GPT, GLM. */
const SAID: Readonly<Record<string, string>> = {
  anthropic: 'Anthropic',
  claude: 'Claude',
  deepseek: 'DeepSeek',
  gemini: 'Gemini',
  glm: 'GLM',
  gpt: 'GPT',
  grok: 'Grok',
  kimi: 'Kimi',
  llama: 'Llama',
  minimax: 'MiniMax',
  mistral: 'Mistral',
  moonshot: 'Moonshot',
  openai: 'OpenAI',
  qwen: 'Qwen',
  xai: 'xAI',
}

/**
 * The words of a model's id, with a version an id writes with dashes read as people write it: `claude-opus-5-5` has the
 * version 5.5, `claude-3-5-sonnet` 3.5. Only two short numbers make one; a date (`20250514`, `2025-01-31`) isn't.
 */
const wordsOf = (id: string): ReadonlyArray<string> => {
  const words = bareModel(id)
    .split(/[-_\s:]+/)
    .filter((word) => word !== '')
  const version = (word: string | undefined) => word !== undefined && /^(0|[1-9]\d?)$/.test(word)
  return words.reduce<string[]>((read, word) => {
    const last = read.at(-1)
    // A number after a number that is no part of a date: its decimals.
    if (version(word) && version(last) && !(read.length > 1 && /^\d{4}$/.test(read.at(-2) ?? ''))) read[read.length - 1] = `${last}.${word}`
    else read.push(word)
    return read
  }, [])
}

/** A model's id as people read it, where nothing else names it: `opencode-go/deepseek-v4.1-flash` is "DeepSeek V4.1 Flash", `claude-opus-5-5` "Claude Opus 5.5". */
const readableModelName = (id: string): string =>
  wordsOf(id)
    .map((word) => SAID[word.toLowerCase()] ?? capital(word))
    .join(' ')

/** A model as a catalog offers it, by its id as it was stored: the same id exactly, else the same model with or without the provider before it, where that is the only one. */
const offeredIn = (catalog: Catalog, agentId: string, model: string): ModelInfo | undefined => {
  const exact = catalog.models.find((info) => info.id === keyOf(agentId, model))
  if (exact !== undefined) return exact
  const same = catalog.models.filter((info) => {
    const choice = choiceOf(info.id)
    return choice.agentId === agentId && choice.model !== null && sameModel(model, choice.model)
  })
  return same.length === 1 ? same[0] : undefined
}

/** Who made a model, from the words in its id and name. */
const MAKERS: ReadonlyArray<readonly [RegExp, Lab]> = [
  [/claude|opus|sonnet|haiku|anthropic/, Lab.Anthropic],
  [/gpt|openai|codex|\bo[1-9]\b/, Lab.OpenAI],
  [/gemini|gemma|google/, Lab.Google],
  [/grok|\bx-?ai\b/, Lab.XAI],
  [/qwen|alibaba/, Lab.Alibaba],
  [/llama|\bmeta\b/, Lab.Meta],
  [/mistral|devstral|codestral|magistral/, Lab.Mistral],
  [/deepseek/, Lab.DeepSeek],
  [/kimi|moonshot/, Lab.Moonshot],
  [/glm|\bz-?ai\b|zhipu/, Lab.Zai],
  [/minimax/, Lab.MiniMax],
]

/** The maker of an agent's own models, where it has one. */
const AGENT_MAKERS: Readonly<Record<string, Lab>> = {
  'claude-code': Lab.Anthropic,
  codex: Lab.OpenAI,
  grok: Lab.XAI,
  kimi: Lab.Moonshot,
  'mistral-vibe': Lab.Mistral,
  antigravity: Lab.Google,
}

/** An agent's own mark, for the list of agents. */
const AGENT_BRANDS: Readonly<Record<string, Brand>> = {
  'claude-code': Brand.ClaudeCode,
  codex: Brand.Codex,
  copilot: Brand.GitHubCopilot,
  junie: Brand.Junie,
  antigravity: Brand.Antigravity,
}

const labOf = (agentId: string, words: string): Lab | undefined => {
  const said = words.toLowerCase()
  return MAKERS.find(([pattern]) => pattern.test(said))?.[1] ?? AGENT_MAKERS[agentId]
}

export const makerOf = (agentId: string, words: string): Brand | undefined => {
  const lab = labOf(agentId, words)
  return lab === undefined ? undefined : labBrand(lab)
}

/** A model its own maker's agent runs: Claude through Claude Code, GPT through Codex. Through anyone else, it is another way to it. */
const isNative = (agentId: string, words: string) => AGENT_MAKERS[agentId] !== undefined && labOf(agentId, words) === AGENT_MAKERS[agentId]

export const text = {
  agentDefault: agentDefaultName,
  /** Effort levels the agents write as one word. */
  efforts: words.app.conversation.models.efforts,
  how: words.app.conversation.models.how(device.this) satisfies Record<AgentStatus['signIn'], string>,
}

export interface Catalog {
  /** Every model of every agent, in the agents' order, keyed by `keyOf`. */
  readonly models: ReadonlyArray<ModelInfo>
  readonly runtimes: ReadonlyArray<RuntimeInfo>
  /** What each agent offers, and what it is on, by agent id. */
  readonly agents: ReadonlyMap<string, AgentModels>
  /** The person's default effort for a model, by its key, as the agent names the effort. */
  readonly defaults: ReadonlyMap<string, string>
}

/** A provider as OpenCode writes it (opencode-go) in people's words (OpenCode Go), the agent's own name where it starts it. */
const providerWords = (provider: string, agentName: string): string => {
  const words = provider.split(/[-_\s]+/).filter((word) => word !== '')
  const joined = words.join('').toLowerCase()
  const own = agentName.replace(/\s+/g, '').toLowerCase()
  if (joined.startsWith(own)) {
    let used = 0
    let at = 0
    while (at < own.length && used < words.length) at += words[used++]!.length
    return [agentName, ...words.slice(used).map(capital)].join(' ')
  }
  return words.map(capital).join(' ')
}
const capital = (word: string) => `${word.charAt(0).toUpperCase()}${word.slice(1)}`

/** The way to a model in people's words: the provider that names the agent (OpenCode Go), or else the agent itself. */
const routeOf = (agentName: string, provider: string | null): string => {
  if (provider === null) return agentName
  return provider.toLowerCase().includes(agentName.toLowerCase()) ? providerWords(provider, agentName) : agentName
}

/** A model's name in a list of every agent's models (see `@althar/contracts`'s models). */
export const nameOf = namedAmongAgents

/** An effort level as the picker writes it: the agent's word, unless it runs two together. */
export const effortWord = (name: string): string => text.efforts[name.toLowerCase()] ?? name

/** How a model is reached, said on hover: the agent that runs it, and its account where known. */
export const viaOf = (agentName: string, account?: string | null): string =>
  account == null ? words.app.conversation.models.via(agentName) : words.app.conversation.models.viaAccount(agentName, account)

/**
 * The agents' models as one list, for the agents a picker offers, but those
 * the person turned off as a whole, which no picker offers; `withBlocked`
 * keeps the models switched off, for where they are switched on again;
 * `withOff` keeps the agents turned off too, where models are only named. `apart` is for a picker, where the way to a model is chosen: a name
 * two entries share (the same model on OpenCode Go and OpenCode Zen) gets a
 * `route`, in people's words, for the list and the hover; the chip keeps the
 * plain name. Where a model is only named, the hover says the way.
 */
export const catalogOf = (
  known: ReadonlyArray<AgentModels>,
  agents: ReadonlyArray<AgentStatus>,
  {
    withBlocked = false,
    withOff = false,
    apart = true,
  }: { readonly withBlocked?: boolean; readonly withOff?: boolean; readonly apart?: boolean } = {},
): Catalog => {
  const byId = new Map(known.map((offered) => [offered.agentId, offered]))
  // Turned off as a whole, an agent is none of a picker's: its models, and itself.
  const offering = withOff ? agents : agents.filter((agent) => byId.get(agent.id)?.off !== true)
  const entries = offering.flatMap((agent) => {
    const offered = byId.get(agent.id)
    const all = offered?.models ?? []
    // Its own default goes where it stands for another of its models, which is listed instead.
    const models = all.filter(
      (model) => !(isAgentDefault(model) && standsFor(all, model.id) !== null) && (withBlocked || !offered?.blocked.includes(model.id)),
    )
    // Every model switched off, it offers none: its own default would be one of them.
    if (models.length === 0 && all.length > 0) return []
    if (models.length === 0) {
      const mark = makerOf(agent.id, '')
      const name = text.agentDefault(agent.name)
      const info: ModelInfo = {
        id: keyOf(agent.id, null),
        name,
        short: name,
        runtime: agent.id,
        efforts: [],
        via: viaOf(agent.name),
        ...(mark ? { mark } : {}),
      }
      return [{ info, by: agent.name, route: agent.name, native: true }]
    }
    return models.map((model) => {
      const mark = makerOf(agent.id, `${model.id} ${model.name}`)
      const { provider } = nameOf(agent.name, model)
      const name = knownModelName(agent, model)
      // The way it goes: the agent, or its provider where that names the agent (OpenCode Go).
      const route = routeOf(agent.name, provider ?? null)
      const info: ModelInfo = {
        id: keyOf(agent.id, model.id),
        name,
        short: name,
        runtime: agent.id,
        via: viaOf(route),
        efforts: model.efforts.map((effort) => effortWord(effort.name)),
        ...(mark ? { mark } : {}),
        ...(model.description === null ? {} : { note: model.description }),
      }
      const named = provider === undefined ? undefined : providerWords(provider, agent.name)
      return { info, by: named ?? agent.name, route, native: isNative(agent.id, `${model.id} ${model.name}`) }
    })
  })
  // A name is plain; where two entries share it, each says where it runs: its route, or else its provider or agent.
  const same = (name: string) => entries.filter((entry) => entry.info.name === name).length > 1
  const routeClash = (entry: (typeof entries)[number]) =>
    entries.filter((other) => other.info.name === entry.info.name && other.route === entry.route).length > 1
  return {
    models: entries.map((entry) => {
      if (!apart || !same(entry.info.name)) return entry.info
      const route = routeClash(entry) ? entry.by : entry.route
      return { ...entry.info, route, via: viaOf(route) }
    }),
    runtimes: offering.map((agent) => {
      const brand = AGENT_BRANDS[agent.id]
      // Signed in is the normal state, so only the others are said.
      return {
        id: agent.id,
        name: agent.name,
        ...(agent.signIn === 'signed_in' ? {} : { how: text.how[agent.signIn] }),
        ...(brand ? { brand } : {}),
      }
    }),
    agents: byId,
    defaults: new Map(
      known.flatMap((offered) => offered.defaults.map((chosen) => [keyOf(offered.agentId, chosen.model), chosen.effort] as const)),
    ),
  }
}

/** What a choice shows as: its model, or what the agent is on where it names none (its own default, as the model that stands for), or the agent itself. */
export const infoOf = (catalog: Catalog, choice: { readonly agentId: string; readonly model: string | null }): ModelInfo => {
  const offered = catalog.agents.get(choice.agentId)
  const asked = choice.model ?? offered?.model ?? null
  const model = offered === undefined ? asked : (standsFor(offered.models, asked) ?? asked)
  const agentName = catalog.runtimes.find((runtime) => runtime.id === choice.agentId)?.name ?? choice.agentId
  const found =
    model === null ? catalog.models.find((info) => info.id === keyOf(choice.agentId, null)) : offeredIn(catalog, choice.agentId, model)
  if (found !== undefined) {
    // The stored id's provider is the route this choice goes by, even where the listed name leaves it out.
    const provider = model === null ? null : providerIn(model)
    const via = viaOf(routeOf(agentName, provider))
    return provider === null || found.via === via ? found : { ...found, via }
  }
  // A model the agent no longer lists, or an agent this picker doesn't offer: its name as people read it, or the agent's own.
  const name = model === null ? agentName : readableModelName(model)
  const mark = makerOf(choice.agentId, name)
  return {
    id: keyOf(choice.agentId, model),
    name,
    short: name,
    runtime: choice.agentId,
    efforts: [],
    via: viaOf(routeOf(agentName, model === null ? null : providerIn(model))),
    ...(mark ? { mark } : {}),
  }
}

/** A model's name as its agent gives it, for a line that already names the agent; null for the agent's own default. */
export const modelName = (catalog: Catalog, agentId: string, model: string | null): string | null => {
  if (model === null) return null
  const offered = catalog.agents.get(agentId)?.models ?? []
  const exact = offered.find((candidate) => candidate.id === model)
  const same = offered.filter((candidate) => sameModel(model, candidate.id))
  const chosen = exact ?? (same.length === 1 ? same[0] : undefined)
  if (chosen === undefined) return readableModelName(model)
  return /^default\b/i.test(chosen.name) ? null : nameOf('', chosen).name
}

/** A model as its agent offers it, by its key: the agent's own default is the model it is on. */
const offeredOf = (catalog: Catalog, key: string) => {
  const { agentId, model } = choiceOf(key)
  const agent = catalog.agents.get(agentId)
  const id = model ?? agent?.model ?? null
  return { agent, model: agent?.models.find((offered) => offered.id === id) }
}

/** Whether a model, by its key, offers an effort, by its id. */
export const offersEffort = (catalog: Catalog, key: string, effort: string | null): boolean =>
  offeredOf(catalog, key).model?.efforts.some((offered) => offered.id === effort) ?? false

/** An effort's name, as the agent says it, from its id, among a model's, by its key. */
export const effortName = (catalog: Catalog, key: string, effort: string | null): string | null => {
  const name = offeredOf(catalog, key).model?.efforts.find((offered) => offered.id === effort)?.name
  return name === undefined ? null : effortWord(name)
}

/** An effort's id, from the name the kit shows, among a model's, by its key. */
export const effortId = (catalog: Catalog, key: string, name: string): string =>
  offeredOf(catalog, key).model?.efforts.find((offered) => effortWord(offered.name) === name)?.id ?? name

/**
 * The effort a session on a model starts at with none asked, in the words the
 * picker shows: the person's default, or else the model's own; null until
 * that is known. One the model doesn't offer is passed over, as the runtime
 * passes over it. What its agent is on now is no part of it: that may be an
 * effort asked of its latest session.
 */
export const startEffortOf = (catalog: Catalog, info: ModelInfo): string | null =>
  effortName(catalog, info.id, catalog.defaults.get(info.id) ?? null) ??
  effortName(catalog, info.id, offeredOf(catalog, info.id).model?.effort ?? null)

/**
 * A model's default effort, as a picker shows it: the one a session starts at;
 * until that is known, what its agent is on, for the model it is on.
 */
export const defaultEffortOf = (catalog: Catalog, info: ModelInfo): string | null => {
  const { agent, model } = offeredOf(catalog, info.id)
  const on = model !== undefined && model.id === agent?.model ? agent.effort : null
  return startEffortOf(catalog, info) ?? effortName(catalog, info.id, on)
}

/** Until the person pins a model: each agent's current one. */
export const defaultPins = (catalog: Catalog): ReadonlyArray<string> =>
  catalog.runtimes.map((runtime) => infoOf(catalog, { agentId: runtime.id, model: null }).id)

/** The models of a catalog but one, by key: the one that failed a step isn't offered it again. */
export const withoutModel = (catalog: Catalog, key: string | null): Catalog =>
  key === null ? catalog : { ...catalog, models: catalog.models.filter((info) => info.id !== key) }

/**
 * The models a stuck step is offered to at once: the best bet first, the
 * first of those pinned, then of every other, that another maker made than
 * the one that failed and that isn't of the agent that couldn't start; then
 * the other models pinned, that agent's last.
 */
export const handOnModels = (
  catalog: Catalog,
  pins: ReadonlyArray<string>,
  step: { readonly failed: ModelInfo | null; readonly avoidAgent: string | null },
): ReadonlyArray<ModelInfo> => {
  const pinned = pins.flatMap((key) => catalog.models.filter((info) => info.id === key))
  const candidates = [...pinned, ...catalog.models.filter((info) => !pinned.includes(info))]
  const away = (info: ModelInfo) => info.runtime === step.avoidAgent
  const another = (info: ModelInfo) => step.failed?.mark !== undefined && info.mark !== undefined && info.mark !== step.failed.mark
  const best = candidates.find((info) => !away(info) && another(info)) ?? candidates.find((info) => !away(info)) ?? candidates[0]
  if (best === undefined) return []
  const rest = pinned.filter((info) => info !== best)
  return [best, ...rest.filter((info) => !away(info)), ...rest.filter(away)]
}

/** A stuck step handed to a model: on the step's effort where the same agent offers it, else the person's default for it. */
export const handOnChoice = (
  catalog: Catalog,
  key: string,
  step: { readonly agentId: string | null; readonly effort: string | null },
): Choice => {
  const { agentId, model } = choiceOf(key)
  const kept = agentId === step.agentId && offersEffort(catalog, key, step.effort) ? step.effort : null
  return { agentId, model, effort: kept ?? catalog.defaults.get(key) ?? null }
}

/** The person's pins, by key; null until they pin one. */
export interface ModelPrefs {
  readonly pins: ReadonlyArray<string> | null
}

const STORED = 'althar.models'
const NONE: ModelPrefs = { pins: null }
const listeners = new Set<() => void>()
let last: { readonly raw: string | null; readonly prefs: ModelPrefs } = { raw: null, prefs: NONE }

const isStrings = (value: unknown): value is ReadonlyArray<string> =>
  Array.isArray(value) && value.every((item) => typeof item === 'string')

/** What storage holds, read again only when it changed. Storage that can't be read keeps nothing. */
const readPrefs = (): ModelPrefs => {
  let raw: string | null = null
  try {
    raw = window.localStorage.getItem(STORED)
  } catch {
    return last.prefs
  }
  if (raw === last.raw) return last.prefs
  let prefs = NONE
  try {
    const parsed: unknown = raw === null ? null : JSON.parse(raw)
    if (typeof parsed === 'object' && parsed !== null) {
      const { pins } = parsed as { pins?: unknown }
      prefs = { pins: isStrings(pins) ? pins : null }
    }
  } catch {
    prefs = NONE
  }
  last = { raw, prefs }
  return prefs
}

const writePrefs = (prefs: ModelPrefs) => {
  const raw = JSON.stringify(prefs)
  last = { raw, prefs }
  try {
    window.localStorage.setItem(STORED, raw)
  } catch {
    // Kept for this window only.
  }
  listeners.forEach((listener) => listener())
}

const subscribe = (listener: () => void) => {
  listeners.add(listener)
  return () => void listeners.delete(listener)
}

export const useModelPrefs = (): ModelPrefs => useSyncExternalStore(subscribe, readPrefs)

/** Pins a model, or unpins it; the first pin starts from the pins shown until then. */
export const togglePin = (key: string, shown: ReadonlyArray<string>) => {
  const pins = readPrefs().pins ?? shown
  writePrefs({ pins: pins.includes(key) ? pins.filter((pin) => pin !== key) : [...pins, key] })
}

/** What starts an agent on a thread as chosen; without a model or effort, the agent's own. */
export const startOf = (threadId: string, choice: Choice): Start => ({
  threadId,
  agentId: choice.agentId,
  ...(choice.model === null ? {} : { model: choice.model }),
  ...(choice.effort === null ? {} : { effort: choice.effort }),
})

/** The choice a running thread is on. */
export const runningOn = (session: {
  readonly agentId: string
  readonly model: string | null
  readonly effort: string | null
}): Choice => ({
  agentId: session.agentId,
  model: session.model,
  effort: session.effort,
})

/**
 * Who a held session leads as from its next turn, where its lead was changed and the agent isn't set to it yet: a model or
 * effort the person just picked, or another agent a tool chose. Null where nothing waits.
 */
export const upcomingOn = (session: {
  readonly agentId: string
  readonly model: string | null
  readonly effort: string | null
  readonly nextLead?: { readonly agentId: string; readonly model: string | null; readonly effort: string | null } | null
}): Choice | null => {
  const next = session.nextLead
  if (next == null) return null
  const same = next.agentId === session.agentId
  return {
    agentId: next.agentId,
    model: next.model ?? (same ? session.model : null),
    effort: next.effort ?? (same ? session.effort : null),
  }
}

/**
 * Puts a running thread on what the person chose: its model and effort, or another agent taking over with them. `holding` is
 * what the thread is with, or going to with a switch already asked for: the same agent again keeps its session and moves it
 * to the model and effort picked, never starting it afresh, even where another agent waits to take its next turn. Each pick
 * names its agent, so the runtime never sets one agent's model on another taking the thread over meanwhile.
 */
export const moveTo = async (client: Client, threadId: string, current: Choice, next: Choice, holding: Choice = current): Promise<void> => {
  const { agentId } = next
  if (agentId !== current.agentId && agentId !== holding.agentId) {
    await client.switchAgent(startOf(threadId, next))
    return
  }
  // Back from another agent waiting to take over: what is picked now takes its place, all of it, and where it leaves the
  // model or effort to the agent, as the agent holds it, so the runtime still hears it is back.
  const back = agentId !== current.agentId
  const model = next.model ?? (back ? holding.model : null)
  const effort = next.effort ?? (back ? holding.effort : null)
  // An agent that tells neither is picked back as itself.
  if (back && model === null && effort === null) await client.setAgent({ threadId, agentId })
  if (model !== null && (back || model !== current.model)) await client.setModel({ threadId, agentId, model })
  if (effort !== null && (back || effort !== current.effort)) await client.setEffort({ threadId, agentId, effort })
}

/** The worker a pick is for: the agents it has and has signed in, and the models each offers there, as its check found. */
export type PickOn = Pick<ProjectWorker, 'providers' | 'signedIn' | 'readiness'>

/**
 * What a worker offers (ADR-103), from what its own check said: of the workspace's agents, those it has, signed in there where it
 * says, each with the models it offers there, in its order, with what the workspace knows of the same model (its efforts, its
 * description) where it knows it. An agent whose models the worker hasn't said offers only its own default, which is what
 * a run there starts on: never the home's list, which the worker may not have.
 */
export const onWorker = (
  known: ReadonlyArray<AgentModels>,
  agents: ReadonlyArray<AgentStatus>,
  worker: PickOn,
): { readonly known: ReadonlyArray<AgentModels>; readonly agents: ReadonlyArray<AgentStatus> } => {
  const there = new Map((worker.readiness?.models ?? []).map((entry) => [entry.providerId, entry.models]))
  const offering = agents.filter((agent) => workerAgentUnfit(worker, agent.id) === undefined)
  return {
    agents: offering,
    known: offering.map((agent): AgentModels => {
      const home = known.find((offered) => offered.agentId === agent.id)
      const said = there.get(agent.id) ?? []
      const models = said.map(
        (model) =>
          home?.models.find((one) => one.id === model.id) ?? {
            id: model.id,
            name: model.name,
            description: null,
            efforts: [],
            effort: null,
          },
      )
      const on = home?.model != null && said.some((model) => model.id === home.model) ? home.model : (said[0]?.id ?? null)
      return {
        agentId: agent.id,
        models,
        model: on,
        effort: on !== null && on === home?.model ? home.effort : null,
        defaults: home?.defaults ?? [],
        blocked: home?.blocked ?? [],
        // Turned off on the home, it is off on every worker too: the picker leaves it out (`catalogOf`).
        ...(home?.off === true ? { off: true } : {}),
        probing: false,
        images: home?.images ?? null,
      }
    }),
  }
}
