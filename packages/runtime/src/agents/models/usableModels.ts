import { isAgentDefault, knownModelName } from '@althar/contracts'
import type { AgentDefinition } from '@althar/provider-adapters'
import { Clock, Effect, Option } from 'effect'

import { Accounts } from '../accounts/accounts'
import { Agents } from '../../store/instance/config'
import { Installs, isInstalled } from '../installs/installs'
import { Limits, NEARLY_OUT, type Room, roomWords, whenWords } from '../accounts/limits'
import { type ModelFact, ModelFacts } from './modelFacts'
import { missedBy, missedReports, missedWords } from './missedReports'
import { Models, takesWork } from './models'
import { makerOf, modelKey } from './modelMaker'
import { PlanUsage } from '../accounts/planUsage'
import { SignIns } from '../accounts/signIns'

/*
 * The models the coordinator can give work to (ADR-015): every model of
 * every agent that is signed in and not out of usage, but the agents the
 * person turned off and the models they switched off, each once, however many agents offer it. An agent is
 * only a route to a model: a step names the model, and Althar takes it the
 * best way, on a plan with room before one nearly out, and a plan before a
 * key. A way whose quota ran out isn't one, though the agent's others are. Each way says how much room its plan has, as last read, so the
 * coordinator can pick with that in mind. An agent marked out is read again before it is left out, as the person may have reset it
 * since, and a fresh reading with room ends the out state (Limits).
 */

/** One way to a model: the agent that runs it, its id for it there, whether a plan pays, and how hard it can think there. */
export interface Route {
  readonly agentId: string
  readonly agentName: string
  readonly model: string
  readonly plan: boolean
  /** Its efforts there, in the agent's ids and names; empty where it has no such choice, or it isn't known. */
  readonly efforts: ReadonlyArray<{ readonly id: string; readonly name: string }>
  /** The effort it starts at by itself, the person's default aside; null where it isn't known. */
  readonly effort: string | null
  /** The person's default effort for it there; null where they set none. */
  readonly defaultEffort: string | null
  /** How much room the plan it runs on has for it, its tightest window as last read; null where none is read, or it is a key. */
  readonly room: Room | null
  /**
   * Where the agent reaches it through a provider whose sign-in refused work lately (OpenCode Go): that provider, as the agent names
   * it. The same model through another provider the person is signed in to is the way to take instead.
   */
  readonly refusedProvider?: string
  /** How many steps it ended without its report this way in the last week, once reminded (`missedReports`); none where it didn't. */
  readonly missed?: number
  /** Its quota was out when last tried, with no reset known, and that is long ago: the next step there is a try of it. */
  readonly unproven?: true
}

export interface UsableModel {
  /** As people know it: Claude Sonnet 5.5, GPT-6 Astra. */
  readonly name: string
  /** Who makes it, where known: Anthropic, OpenAI. */
  readonly maker: string | null
  readonly fact: ModelFact | null
  /** The ways to it, the best first. */
  readonly routes: ReadonlyArray<Route>
}

/** The models usable now, by maker, the highest scoring first in each. */
export const usableModels = (projectId?: string) =>
  Effect.gen(function* () {
    const agents = yield* Agents
    const models = yield* Models
    const facts = yield* ModelFacts
    const signIns = yield* SignIns
    const installs = yield* Installs
    const limits = yield* Limits
    const accounts = yield* Accounts
    const planUsage = yield* PlanUsage
    const catalog = yield* models.catalog
    const missed = yield* missedReports.pipe(Effect.orElseSucceed(() => []))
    const byKey = new Map<string, { name: string; maker: string | null; fact: ModelFact | null; routes: Route[] }>()
    // Per account, the providers within its agent that refused work lately, by id: read once for all its models.
    const refusing = new Map<string, ReadonlyMap<string, string>>()
    for (const entry of agents.list) {
      const agent = { id: entry.definition.id, name: entry.definition.name }
      // Turned off as a whole, it is no way to any model: not asked whether it is signed in or has room either.
      if (catalog.find((one) => one.agentId === agent.id)?.off === true) continue
      if (!isInstalled(installs, entry.definition) || (yield* signIns.of(agent.id)) === 'signed_out') continue
      // A healthy sibling keeps the agent usable, but must not hide an account reset since it ran out.
      // Ask only marked accounts again; healthy accounts keep their last reading.
      const marked: string[] = []
      for (const account of yield* accounts.of(agent.id).pipe(Effect.orElseSucceed(() => []))) {
        if ((yield* limits.blocks(account.id).pipe(Effect.orElseSucceed(() => []))).length > 0) marked.push(account.id)
      }
      if (marked.length > 0) yield* planUsage.refresh(marked).pipe(Effect.ignore)
      const offered = catalog.find((one) => one.agentId === agent.id)
      if (offered === undefined || offered.off) continue
      for (const model of offered.models) {
        if (isAgentDefault(model) || !takesWork(offered, model.id)) continue
        const name = knownModelName(agent, model)
        // A model's own window (Opus's weekly) counts beside the plan's, by its id or its name.
        const named = `${model.id} ${name}`
        // The account work on it would start on, of those the project allows: none signed in, and the agent is no way to it there.
        const starts = yield* limits
          .pick({ agentId: agent.id, model: named, ...(projectId === undefined ? {} : { projectId }) })
          .pipe(Effect.option)
        if (Option.isNone(starts)) continue
        const account = yield* signIns.account(starts.value)
        if (account.status === 'signed_out') continue
        // An agent with a sign-in for each provider it reaches (OpenCode): this model may go through one that refused it lately.
        const through = entry.definition.signIn.providers?.of(model.id)
        // A plan pays where that account is on one, not just any signed in, or where the model goes through a provider that is one (OpenCode Go).
        const plan = account.paidBy === 'plan' || onPlanProvider(entry.definition, through)
        const room = plan ? Option.getOrNull(yield* limits.room(starts.value.id, named)) : null
        // Its quota ran out, or its plan has nothing left for it: no way to it until that is over, in any project.
        if (room !== null && room.leftPercent <= 0) continue
        if (marked.includes(starts.value.id)) {
          const out = yield* limits.exhaustedAccount(starts.value.id, { model: named }).pipe(Effect.orElseSucceed(() => Option.none()))
          if (Option.isSome(out)) continue
        }
        const unproven =
          marked.includes(starts.value.id) &&
          Option.isSome(yield* limits.blockedAccount(starts.value.id, { model: named }).pipe(Effect.orElseSucceed(() => Option.none())))
        if (through !== undefined && !refusing.has(starts.value.id)) {
          const rows = (yield* signIns.providers(starts.value, account)) ?? []
          refusing.set(starts.value.id, new Map(rows.flatMap((row) => (row.refusedAt === null ? [] : [[row.id, row.name] as const]))))
        }
        const refusedProvider = through === undefined ? undefined : refusing.get(starts.value.id)?.get(through)
        const fact = facts.of(agent, model)
        const key = modelKey(fact, agent, model)
        const misses = missedBy(missed, agent.id, model.id)
        const route: Route = {
          agentId: agent.id,
          agentName: agent.name,
          model: model.id,
          plan,
          efforts: model.efforts,
          effort: model.effort,
          defaultEffort: offered.defaults.find((chosen) => chosen.model === model.id)?.effort ?? null,
          room,
          ...(refusedProvider === undefined ? {} : { refusedProvider }),
          ...(misses === 0 ? {} : { missed: misses }),
          ...(unproven ? { unproven: true } : {}),
        }
        const found = byKey.get(key)
        if (found === undefined) byKey.set(key, { name, maker: makerOf(fact, entry.definition, model), fact, routes: [route] })
        else found.routes.push(route)
      }
    }
    const usable: UsableModel[] = [...byKey.values()].map((model) => ({
      ...model,
      routes: bestFirst(model.routes),
    }))
    return usable.toSorted(
      (a, b) =>
        (a.maker ?? '~').localeCompare(b.maker ?? '~') ||
        (b.fact?.intelligence ?? -1) - (a.fact?.intelligence ?? -1) ||
        a.name.localeCompare(b.name),
    )
  })

/** A way work isn't given to now, as its quota ran out. */
export interface OutWay {
  readonly agentName: string
  /** Its account, where the agent has several. */
  readonly accountName: string | null
  /** The provider within the agent whose quota it is, as people know it; null for all the agent offers. */
  readonly provider: string | null
  /** The models it stops, as the plan names them; null for all. */
  readonly pool: string | null
  readonly resetsAt: string | null
}

/** The ways out of usage now, of the agents work could go to: said beside the models, so whoever picks knows why one is missing. */
export const waysOut = Effect.gen(function* () {
  const agents = yield* Agents
  const limits = yield* Limits
  const accounts = yield* Accounts
  const catalog = yield* (yield* Models).catalog
  const now = yield* Clock.currentTimeMillis
  const found: OutWay[] = []
  for (const { definition } of agents.list) {
    if (catalog.find((one) => one.agentId === definition.id)?.off === true) continue
    const list = yield* accounts.of(definition.id)
    for (const account of list)
      for (const block of yield* limits.blocks(account.id))
        // One due a try is among the models, which say so.
        if (block.workerId === null && (block.trying || Date.parse(block.tryAt) > now))
          found.push({
            agentName: definition.name,
            accountName: list.length > 1 ? account.name : null,
            provider: block.provider === null ? null : (definition.signIn.providers?.name?.(block.provider) ?? block.provider),
            pool: block.pool,
            resetsAt: block.resetsAt,
          })
  }
  return found
}).pipe(Effect.orElseSucceed((): ReadonlyArray<OutWay> => []))

const outLine = (way: OutWay, now: number) =>
  `- ${way.provider ?? way.agentName}${way.provider === null ? '' : ` in ${way.agentName}`}${way.accountName === null ? '' : ` (${way.accountName})`}${
    way.pool === null ? '' : `, its ${way.pool} models`
  }: ${way.resetsAt === null ? 'when it resets isn’t known' : `until ${whenWords(way.resetsAt, now)}`}`

/** Those lines, after the models; nothing where no way is out. */
const outLines = (out: ReadonlyArray<OutWay>, now: number): ReadonlyArray<string> =>
  out.length === 0
    ? []
    : [
        '',
        'Out of usage, so left out above, in every project. Give their models no new work until they are back, unless the person asks for one by name, which person_asked then says:',
        ...out.map((way) => outLine(way, now)),
      ]

/** What can be used now, as `describeModels` says it, with the ways out of usage. */
export const modelsNow = (usable: ReadonlyArray<UsableModel>, use?: string) =>
  Effect.gen(function* () {
    return describeModels(usable, yield* Clock.currentTimeMillis, use, yield* waysOut)
  })

/** Whether a model goes through a provider of the agent's that is a plan with limits of its own (OpenCode Go), whatever pays for the rest. */
export const onPlanProvider = (definition: AgentDefinition, through: string | undefined): boolean =>
  through !== undefined && (definition.signIn.providers?.plans ?? []).includes(through)

/** The ways to a model, the best first: a provider that refused its sign-in last, one not seen to be back before it, then a plan with room before one nearly out, a plan before a key; else in the agents' order. */
export const bestFirst = (routes: ReadonlyArray<Route>): ReadonlyArray<Route> =>
  routes.toSorted(
    (a, b) =>
      Number(a.refusedProvider !== undefined) - Number(b.refusedProvider !== undefined) ||
      Number(a.unproven === true) - Number(b.unproven === true) ||
      Number(b.plan) - Number(a.plan) ||
      Number(nearlyOut(a)) - Number(nearlyOut(b)),
  )

const nearlyOut = (route: Route) => route.room !== null && route.room.leftPercent < NEARLY_OUT

const score = (value: number | null) => (value === null ? 'unknown' : String(value))

/**
 * A model's efforts the way it goes, as the coordinator reads them: the ids
 * a step's effort takes, the one it starts at by itself, and the person's
 * default where they set one it offers.
 */
const effortWords = (route: Route | undefined): string => {
  if (route === undefined || route.efforts.length === 0) return 'no effort to set'
  const preferred = route.efforts.some((level) => level.id === route.defaultEffort) ? route.defaultEffort : null
  const starts = [
    ...(route.effort === null ? [] : [`its own: ${route.effort}`]),
    ...(preferred === null ? [] : [`the person's default: ${preferred}`]),
  ]
  return `effort ${route.efforts.map((level) => level.id).join(', ')}${starts.length === 0 ? '' : ` (${starts.join('; ')})`}`
}

/**
 * The models as the coordinator reads them: by maker, each with its scores,
 * how it is paid for, and its efforts. `use` says what names one, for a
 * task's lead making its task a change.
 */
export const describeModels = (
  usable: ReadonlyArray<UsableModel>,
  /** The time they are read at, which says whether a reset is today. */
  now: number,
  use = "propose_plan's lead and review and start_task's lead",
  /** The ways out of usage now (`waysOut`). */
  out: ReadonlyArray<OutWay> = [],
): string => {
  if (usable.length === 0)
    return [
      'No model can be used now: no agent is signed in, every one is out of usage, or the person turned them all off.',
      ...outLines(out, now),
    ].join('\n')
  const lines: string[] = [
    `The models you can give work to now, by who makes them. Name one as it is written here, for ${use}, and, where you set one, an effort it lists. Without an effort, a step starts at the person's default for its model, or else at the model's own. The scores are Artificial Analysis's indices, higher is better: intelligence, coding, agentic.`,
    `Where a plan's usage is read, each says how much of its tightest limit is left and until when. A step on a plan with under ${NEARLY_OUT}% left goes elsewhere or waits, as the project's rule for usage limits says, so give work to one with room where you can.`,
    ...(usable.some((model) => model.routes.some((route) => (route.missed ?? 0) > 0))
      ? [
          'Where a model ended steps without their report this week, even once reminded, it says how many: Althar handed each to another model, or it needed the person. Give work to another where one fits as well.',
        ]
      : []),
  ]
  let maker: string | null | undefined
  for (const model of usable) {
    if (model.maker !== maker) {
      maker = model.maker
      lines.push('', model.maker ?? 'Others')
    }
    const fact = model.fact
    const scores =
      fact === null
        ? 'no scores known'
        : `intelligence ${score(fact.intelligence)}, coding ${score(fact.coding)}, agentic ${score(fact.agentic)}`
    const best = model.routes[0]
    const paid =
      best?.plan === true
        ? best.room === null
          ? 'on a plan'
          : `on a plan, ${nearlyOut(best) ? 'nearly out, ' : ''}${roomWords(best.room, now)}`
        : fact?.price == null
          ? 'per use'
          : `per use, $${fact.price.input.toFixed(2)} in and $${fact.price.output.toFixed(2)} out per million tokens`
    // Only through a provider that refused its sign-in: the person has to sign in to it again before work on this goes through.
    const signIn = best?.refusedProvider === undefined ? '' : `; needs ${best.refusedProvider} signed in again first`
    const unproven = best?.unproven === true ? '; out of usage when last tried, which may be over: its next step is a try of it' : ''
    // A way to it that keeps ending steps without their report is one to give work to only where nothing else does.
    const missing = model.routes
      .filter((route) => (route.missed ?? 0) > 0)
      .map((route) => `; ${model.routes.length > 1 ? `through ${route.agentName}, ` : ''}${missedWords(route.missed ?? 0)}`)
      .join('')
    lines.push(`- ${model.name}: ${scores}; ${paid}; ${effortWords(best)}${signIn}${unproven}${missing}`)
  }
  return [...lines, ...outLines(out, now)].join('\n')
}

/**
 * The way to the model a plan names: as list_models writes it, or by an
 * agent's own id for it; on the agent named, where it is one of the ways.
 * Null where no usable model goes by that name.
 */
export const routeTo = (usable: ReadonlyArray<UsableModel>, asked: string, agentId?: string): Route | null => {
  const wanted = asked.trim().toLowerCase()
  const model = usable.find(
    (one) =>
      one.name.toLowerCase() === wanted ||
      one.fact?.slug.toLowerCase() === wanted ||
      one.routes.some((route) => route.model.toLowerCase() === wanted && (agentId === undefined || route.agentId === agentId)),
  )
  if (model === undefined) return null
  return model.routes.find((route) => route.agentId === agentId) ?? model.routes[0] ?? null
}
