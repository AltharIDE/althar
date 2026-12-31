import { Effect } from 'effect'

import { isAgentOff } from '../models/preferences'
import { Limits, type ModelChoice, routeWords } from './limits'

/*
 * Work routed away from an agent that can't take it, because the person turned it off or it has no account left: what its
 * thread says of where it went, or, where nothing could take it, of why it doesn't start, which is never to sign in to it.
 */

/** The way on, said after why a start on an agent turned off didn't happen. */
export const OFF_WAITS = 'Try again once another agent has room, or hand it to one.'

type Way = Effect.Success<ReturnType<Limits['Service']['route']>>

/** What a thread says of a route (`Limits.route`) away from the agent `from` names: where it went, or why it can't start. */
export const routedWords = (limits: Limits['Service'], from: { readonly agent: string; readonly model: string | null }, way: Way) =>
  Effect.gen(function* () {
    if (way.kind === 'off') return { refused: `${routeWords({ from, agentOff: way.why === 'off' ? true : way.why })} ${OFF_WAITS}` }
    if (way.kind !== 'elsewhere') return {}
    const to = yield* limits.named(way.to.agentId, way.to.model)
    const agentOff = way.off === undefined ? undefined : way.off === 'off' ? true : way.off
    return {
      said: routeWords({
        from,
        to: { ...to, ...(way.to.otherModel === true ? { otherModel: true } : {}) },
        ...(agentOff === undefined ? {} : { agentOff }),
      }),
    }
  })

/**
 * Where a session started afresh (a lost one handed over) goes: nowhere new where its agent is on; where the person turned
 * it off, where its work goes now, with what the thread says; refused, saying why, where nothing can take it.
 */
export const freshRoute = (
  agentId: string,
  model: string | undefined,
  projectId: string,
  /** What the task's worker can start, where it runs on one. */
  accepts?: (choice: ModelChoice) => boolean,
  /** Whether it only reads, as a review's lead does (Limits' `route`). */
  reads = false,
) =>
  Effect.gen(function* () {
    if (!(yield* isAgentOff(agentId))) return undefined
    const limits = yield* Limits
    const way = yield* limits.route({ agentId, model: model ?? null, projectId, reads, ...(accepts === undefined ? {} : { accepts }) })
    const words = yield* routedWords(limits, yield* limits.named(agentId, model ?? null), way)
    if (way.kind !== 'elsewhere') return { refused: words.refused ?? OFF_WAITS }
    return { agentId: way.to.agentId, accountId: way.to.accountId, model: way.to.model ?? undefined, said: words.said }
  })
