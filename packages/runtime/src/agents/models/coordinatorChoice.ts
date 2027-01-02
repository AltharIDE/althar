import { Effect, Option, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { Agents } from '../../store/instance/config'
import { NotFound } from '../../kit/errors/errors'
import { Instance } from '../../store/instance/instance'
import { agentsOff, blockedModelsOf } from './preferences'
import { SignIns } from '../accounts/signIns'
import { Installs, isInstalled } from '../installs/installs'

const LeadChoice = Schema.fromJsonString(
  Schema.Struct({
    choice: Schema.optional(
      Schema.NullOr(
        Schema.Struct({
          agentId: Schema.String,
          model: Schema.optional(Schema.NullOr(Schema.String)),
          effort: Schema.optional(Schema.NullOr(Schema.String)),
        }),
      ),
    ),
    resolved: Schema.optional(Schema.Boolean),
  }),
)

/**
 * What the person picked of a session it never took: one that ended in the middle of a turn, as Althar quit or crashed, ended
 * before its pick. None where the agent took it or wouldn't, or another session took the thread with it.
 */
const pickedOn = (session: {
  readonly id: string
  readonly agentId: string
  readonly model: string | null
  readonly effort: string | null
}) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const facts = yield* sql<{ payload: string }>`
      SELECT payload FROM record_events WHERE aggregate_type = 'provider_session' AND aggregate_id = ${session.id}
        AND type = 'provider_session.lead_choice_changed' ORDER BY sequence DESC`
    for (const { payload } of facts) {
      const said = Option.getOrUndefined(Schema.decodeUnknownOption(LeadChoice)(payload))
      if (said === undefined || said.resolved === true) return session
      if (said.choice == null) continue
      const { agentId, model, effort } = said.choice
      const own = agentId === session.agentId ? session : undefined
      return { agentId, model: model ?? own?.model ?? null, effort: effort ?? own?.effort ?? null }
    }
    return session
  })

/** The same coordinator for conversation and permission judgments: what was last picked or used here, else the last agent used, of those not turned off. */
export const suggestedCoordinator = (projectId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    const agents = yield* Agents
    const signIns = yield* SignIns
    const [thread] = yield* sql<{ id: string }>`
      SELECT id FROM threads WHERE project_id = ${projectId} AND kind = 'coordinator' AND owner_actor_id = ${instance.personId}`
    if (thread === undefined) return yield* new NotFound({ kind: 'project', id: projectId })
    const [here] = yield* sql<{ id: string; agentId: string; model: string | null; effort: string | null }>`
      SELECT id, agent_id, model, effort FROM provider_sessions WHERE thread_id = ${thread.id} ORDER BY started_at DESC, rowid DESC LIMIT 1`
    const [anywhere] = yield* sql<{ agentId: string; model: string | null; effort: string | null }>`
      SELECT agent_id, model, effort FROM provider_sessions ORDER BY started_at DESC, rowid DESC LIMIT 1`
    const last = here === undefined ? anywhere : yield* pickedOn(here)
    // Never one the person turned off. Where the last is off or gone, the first of the rest that can run here (installed, where
    // that is known, and not signed out), in the agents' order; where there is no last, the first installed, signed out or not,
    // as the person is asked to sign it in or pick another. With none, the first not off, which says it isn't available. One
    // the person left on is kept as it was, available or not, as the judge then asks the person rather than another model.
    const off = yield* agentsOff
    const installs = yield* Effect.serviceOption(Installs)
    const on = agents.list.filter((candidate) => !off.includes(candidate.definition.id))
    const runs = (candidate: (typeof on)[number]) =>
      Option.isNone(installs) || isInstalled(installs.value, candidate.definition)
        ? last === undefined
          ? Effect.succeed(true)
          : Effect.map(signIns.of(candidate.definition.id), (status) => status !== 'signed_out')
        : Effect.succeed(false)
    let entry = on.find((candidate) => candidate.definition.id === last?.agentId)
    // Where none of the rest can run, the one named is a fallback that failed those checks: never said to be available.
    let failed = false
    if (entry === undefined) {
      for (const candidate of on) {
        if (yield* runs(candidate)) {
          entry = candidate
          break
        }
      }
      failed = entry === undefined
    }
    entry ??= on[0]
    if (entry === undefined) return null
    const agentId = entry.definition.id
    const status = yield* signIns.of(agentId)
    const blocked = yield* blockedModelsOf(agentId)
    const again = last?.agentId === agentId && (last.model === null || !blocked.includes(last.model)) ? last : null
    return {
      threadId: thread.id,
      agentId,
      agentName: entry.definition.name,
      model: again?.model ?? null,
      effort: again?.effort ?? null,
      available: !failed && status !== 'signed_out',
    }
  })
