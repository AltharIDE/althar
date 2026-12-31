import { isAgentDefault, knownModelName } from '@althar/contracts'
import { Clock, Effect, Option, Schema } from 'effect'

import { Agents } from '../../store/instance/config'
import { Limits, whenWords } from '../../agents/accounts/limits'
import { SignIns } from '../../agents/accounts/signIns'
import { Models, takesWork } from '../../agents/models/models'
import { blockedModelsOf, isAgentOff } from '../../agents/models/preferences'
import { ToolRefused } from '../../kit/errors/toolErrors'
import { modelsNow, type Route, routeTo, usableModels } from '../../agents/models/usableModels'

/*
 * A step's model, as list_models names it; or, as plans once did, an agent and its own id for the model. And how hard it
 * thinks, where named: one of the model's efforts as list_models writes them. Every tool that names an agent or a model
 * resolves it here, so each takes a name as list_models writes it or the agent's own id, and refuses one that doesn't
 * resolve at the call, with what the agent offers.
 */
export const StepPick = Schema.Struct({
  model: Schema.optional(Schema.String),
  agent: Schema.optional(Schema.String),
  effort: Schema.optional(Schema.NullOr(Schema.String)),
  person_asked: Schema.optional(Schema.Boolean),
})

/** A pick as it is resolved: `byPerson` where it is their own choice, which goes though its quota is out, as the window's does. */
export type Pick = typeof StepPick.Type & { readonly byPerson?: true }

/**
 * A pick an agent makes for the person: theirs where the agent says they named it, in a turn their own message began. Never on
 * the agent's word alone, as nothing of its own is placed on a quota that is out.
 */
export const onTheirWord = <P extends typeof StepPick.Type>(
  access: { readonly byPerson?: boolean | undefined; readonly turnId?: string | null | undefined },
  pick: P,
): P & { readonly byPerson?: true } =>
  pick.person_asked === true && access.byPerson === true && access.turnId != null ? { ...pick, byPerson: true } : pick

/** What a tool says of `person_asked`, beside a pick's model. */
export const personAsked = {
  type: 'boolean',
  description:
    'Only where the person named this model themselves, in the message you are answering: it is picked though it is out of usage.',
} as const

/** What else a pick is resolved by. */
interface PickedFor {
  /** The agent is the one asked for, never another that offers the same model. */
  readonly keepAgent?: boolean
  /** It starts some other time, as an automation or a preset does: whether it is out now says nothing of then. */
  readonly later?: boolean
  /** The worker it would run on, whose own sign-in it uses; null, or left out, for this computer. */
  readonly place?: (choice: { readonly agentId: string; readonly model: string | null }) => string | null
}

/** Refuses work for an agent's model, null for its default, whose quota is out where it would run; with what can be used. */
export const refuseOut = (
  projectId: string,
  on: { readonly agentId: string; readonly model: string | null },
  use?: string,
  place?: PickedFor['place'],
) =>
  Effect.gen(function* () {
    const offered = (yield* (yield* Models).catalog).find((one) => one.agentId === on.agentId)
    const id = on.model ?? offered?.model ?? null
    const known = offered?.models.find((one) => one.id === id)
    const definition = (yield* Agents).list.find((one) => one.definition.id === on.agentId)?.definition
    const name = known === undefined || definition === undefined || isAgentDefault(known) ? id : knownModelName(definition, known)
    // A pool of models with a limit of its own is told by its id or its name.
    const model = id === null || name === null ? id : `${id} ${name}`
    const out = yield* (yield* Limits).exhausted(on.agentId, projectId, { model, workerId: place?.(on) ?? null })
    if (Option.isNone(out)) return
    const { resetsAt } = out.value
    const until = resetsAt === null ? 'and when it resets isn’t known' : `until ${whenWords(resetsAt, yield* Clock.currentTimeMillis)}`
    return yield* new ToolRefused({
      message: `${definition?.name ?? on.agentId} is out of usage${name === null ? '' : ` for ${name}`}, ${until}: no new work goes to it. Pick another, or, only where the person named it themselves in the message you are answering, say so with person_asked. ${yield* modelsNow(yield* usableModels(projectId), use)}`,
    })
  })

/** An agent, by its id or its name ("claude-code", "Claude Code"); its id. */
export const agentIdOf = (asked: string): Effect.Effect<string, ToolRefused, Agents> =>
  Effect.gen(function* () {
    const agents = yield* Agents
    const wanted = asked.trim().toLowerCase()
    const found = agents.list.find(
      (entry) => entry.definition.id.toLowerCase() === wanted || entry.definition.name.toLowerCase() === wanted,
    )
    if (found !== undefined) return found.definition.id
    return yield* new ToolRefused({
      message: `Althar has no agent ${asked}. It has: ${agents.list.map((entry) => `${entry.definition.name} (${entry.definition.id})`).join(', ')}.`,
    })
  })

/**
 * A step's effort, where the plan names one: one of the levels its model
 * takes the way it goes, by its id or its name, kept as its id. Any other
 * is refused, with the ones it takes. Left out, the step starts at the
 * person's default for the model, or else at the model's own.
 */
export const effortOf = (
  named: string,
  levels: ReadonlyArray<{ readonly id: string; readonly name: string }>,
  asked: string | null | undefined,
): Effect.Effect<string | null, ToolRefused> => {
  if (asked == null) return Effect.succeed(null)
  const wanted = asked.trim().toLowerCase()
  const level = levels.find((one) => one.id.toLowerCase() === wanted || one.name.toLowerCase() === wanted)
  if (level !== undefined) return Effect.succeed(level.id)
  return Effect.fail(
    new ToolRefused({
      message:
        levels.length === 0
          ? `${named} has no effort to set. Leave effort out.`
          : `${named} has no effort ${asked}. Name one of its efforts, as list_models writes them: ${levels.map((one) => one.id).join(', ')}; or leave effort out.`,
    }),
  )
}

/** The first agent signed in here that offers a model by this name, or its id there, that the person left on. */
const offering = (asked: string) =>
  Effect.gen(function* () {
    const wanted = asked.trim().toLowerCase()
    const catalog = yield* (yield* Models).catalog
    for (const { definition } of (yield* Agents).list) {
      const offered = catalog.find((one) => one.agentId === definition.id)
      if (offered === undefined || offered.off || (yield* (yield* SignIns).of(definition.id)) === 'signed_out') continue
      const names = (one: (typeof offered.models)[number]) => [one.id.toLowerCase(), knownModelName(definition, one).toLowerCase()]
      if (offered.models.some((one) => !isAgentDefault(one) && takesWork(offered, one.id) && names(one).includes(wanted)))
        return definition.id
    }
    return undefined
  })

/**
 * A step's agent, model and effort, from what the plan names (ADR-015):
 * a model as list_models writes it, taken the best way there is; or an
 * agent, on its own id for a model or on its own default. An agent may be
 * named by its id or its name, and its model by its name or its id there.
 * One whose quota is out is refused, unless it is the person's own pick (`byPerson`) or for some other time (`later`).
 */
export const stepOf = (projectId: string, pick: Pick, use?: string, { keepAgent = false, later = false, place }: PickedFor = {}) =>
  Effect.gen(function* () {
    const agents = yield* Agents
    const checked = <T extends { readonly agentId: string; readonly model: string | null }>(step: T) =>
      pick.byPerson === true || later ? Effect.succeed(step) : Effect.as(refuseOut(projectId, step, use, place), step)
    // On the way it goes, at an effort that model takes there; named as the plan names it.
    const on = (route: Route, named: string) =>
      Effect.flatMap(effortOf(named, route.efforts, pick.effort), (effort) =>
        checked({ agentId: route.agentId, model: route.model, ...(effort === null ? {} : { effort }) }),
      )
    let agentId = pick.agent === undefined ? undefined : yield* agentIdOf(pick.agent)
    // An agent the person turned off takes no step, on any model: the model named goes another way, where one has it and
    // the agent isn't the one asked for (a step handed on); else it is refused, with what can be used.
    if (agentId !== undefined && (yield* isAgentOff(agentId))) {
      const usable = yield* usableModels(projectId)
      const elsewhere = pick.model === undefined || keepAgent ? null : routeTo(usable, pick.model)
      if (elsewhere !== null && pick.model !== undefined) return yield* on(elsewhere, pick.model)
      const name = agents.list.find((one) => one.definition.id === agentId)?.definition.name ?? agentId
      return yield* new ToolRefused({
        message: `The person turned ${name} off: no work goes to it. ${yield* modelsNow(usable, use)}`,
      })
    }
    if (pick.model !== undefined) {
      const route = routeTo(yield* usableModels(projectId), pick.model, agentId)
      // On the agent named, the model must go that way: another agent's route to it is not the one asked for.
      if (route !== null && (agentId === undefined || route.agentId === agentId)) return yield* on(route, pick.model)
      // The person's own, by its name alone, is found though it is out: on the first agent that offers it.
      if (agentId === undefined && (pick.byPerson === true || later)) agentId = yield* offering(pick.model)
      if (agentId === undefined)
        return yield* new ToolRefused({
          message: `No model called ${pick.model} can be used now. ${yield* modelsNow(yield* usableModels(projectId), use)}`,
        })
    }
    if (agentId === undefined)
      return yield* new ToolRefused({
        message: use === undefined ? 'Name the model, as list_models writes it.' : `Name the model, for ${use}.`,
      })
    const entry = agents.list.find((one) => one.definition.id === agentId)
    const agent = { id: agentId, name: entry?.definition.name ?? agentId }
    const offered = (yield* (yield* Models).catalog).find((one) => one.agentId === agentId)
    // The model must be one the agent has actually offered, even while its catalog is still loading.
    let model = pick.model
    let known = pick.model === undefined ? undefined : offered?.models.find((one) => one.id === pick.model)
    // A model the person switched off is off, whether or not the agent offers it: said so before what it offers.
    if (
      pick.model !== undefined &&
      (yield* blockedModelsOf(agentId)).includes(pick.model) &&
      !offered?.models.some((one) => one.id === pick.model)
    )
      return yield* new ToolRefused({
        message: `The person switched ${pick.model} off${keepAgent ? ` for ${agent.name}` : ''}. ${yield* modelsNow(yield* usableModels(projectId), use)}`,
      })
    if (pick.model !== undefined && (offered === undefined || offered.models.length === 0))
      return yield* new ToolRefused({
        message: `${agent.name}'s available models aren't known yet. Call list_models again before naming a model, or leave model out to use its own default.`,
      })
    if (pick.model !== undefined && offered !== undefined && offered.models.length > 0) {
      const wanted = pick.model.trim().toLowerCase()
      known =
        offered.models.find((one) => one.id.toLowerCase() === wanted) ??
        offered.models.find((one) => !isAgentDefault(one) && knownModelName(agent, one).toLowerCase() === wanted)
      if (known === undefined) {
        const names = offered.models.filter((one) => !isAgentDefault(one)).map((one) => `${knownModelName(agent, one)} (${one.id})`)
        return yield* new ToolRefused({
          message: `${agent.name} doesn't offer ${pick.model}.${names.length === 0 ? '' : ` It offers: ${names.join(', ')}.`} Name one as list_models writes it, or its id.`,
        })
      }
      model = known.id
    }
    // Named the old way, by agent, a model the person switched off is still off: the same model another way, by the name people know it by, or none.
    if (model !== undefined && (yield* blockedModelsOf(agentId)).includes(model)) {
      // Where the agent is the one asked for (a step handed on), the model isn't taken to another.
      const elsewhere = known === undefined || keepAgent ? null : routeTo(yield* usableModels(projectId), knownModelName(agent, known))
      if (elsewhere !== null) return yield* on(elsewhere, model)
      return yield* new ToolRefused({
        message: `The person switched ${model} off${keepAgent ? ` for ${agent.name}` : ''}. ${yield* modelsNow(yield* usableModels(projectId), use)}`,
      })
    }
    // Its efforts as the agent offers that model; on its own default, they aren't known, so none is taken.
    const levels = pick.effort == null || known === undefined ? [] : known.efforts
    const effort = yield* effortOf(pick.model ?? `${agent.name}'s default model`, levels, pick.effort)
    return yield* checked({ agentId, model: model ?? null, ...(effort === null ? {} : { effort }) })
  })
