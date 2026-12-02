import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Agents } from '../../store/instance/config'
import { NotFound } from '../../kit/errors/errors'
import { Instance } from '../../store/instance/instance'
import { agentsOff, blockedModelsOf } from './preferences'
import { SignIns } from '../accounts/signIns'

/** The same coordinator for conversation and permission judgments: its last choice here, else the last agent used, of those not turned off. */
export const suggestedCoordinator = (projectId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    const agents = yield* Agents
    const signIns = yield* SignIns
    const [thread] = yield* sql<{ id: string }>`
      SELECT id FROM threads WHERE project_id = ${projectId} AND kind = 'coordinator' AND owner_actor_id = ${instance.personId}`
    if (thread === undefined) return yield* new NotFound({ kind: 'project', id: projectId })
    const [here] = yield* sql<{ agentId: string; model: string | null; effort: string | null }>`
      SELECT agent_id, model, effort FROM provider_sessions WHERE thread_id = ${thread.id} ORDER BY started_at DESC, rowid DESC LIMIT 1`
    const [anywhere] = yield* sql<{ agentId: string; model: string | null; effort: string | null }>`
      SELECT agent_id, model, effort FROM provider_sessions ORDER BY started_at DESC, rowid DESC LIMIT 1`
    const last = here ?? anywhere
    // Never one the person turned off: the first of the rest instead, as it starts anyway where its work can go (`route`).
    const off = yield* agentsOff
    const on = agents.list.filter((candidate) => !off.includes(candidate.definition.id))
    const entry = on.find((candidate) => candidate.definition.id === last?.agentId) ?? on[0]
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
      available: status !== 'signed_out',
    }
  })
