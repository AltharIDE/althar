import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { timestamp } from '../../store/records/records'

/*
 * The person's preferences for the models agents offer, kept for the
 * profile (docs/architecture/03): the agents they turned off as a whole and the models they switched off, and a
 * model's default effort, which a session on it starts at unless the plan or
 * the person picks another.
 */

/** The models of an agent the person switched off (ADR-015), by the agent's ids for them. */
export const blockedModelsOf = (agentId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ model: string }>`SELECT model FROM model_blocks WHERE agent_id = ${agentId} ORDER BY model`
    return rows.map((row) => row.model)
  })

/** Switches one of an agent's models off, or on again. */
export const setModelBlocked = (agentId: string, model: string, blocked: boolean) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    if (!blocked) return yield* sql`DELETE FROM model_blocks WHERE agent_id = ${agentId} AND model = ${model}`.pipe(Effect.asVoid)
    const at = yield* timestamp
    yield* sql`INSERT INTO model_blocks ${sql.insert({ agentId, model, updatedAt: at })} ON CONFLICT (agent_id, model) DO NOTHING`
  })

/**
 * The agents the person turned off as a whole: no plan, fallback, hand-on, review or aside goes to one, and no picker
 * offers its models. Its models switched off one by one stay as they were, for when it is turned on again.
 */
export const agentsOff = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const rows = yield* sql<{ agentId: string }>`SELECT agent_id FROM agent_blocks ORDER BY agent_id`
  return rows.map((row) => row.agentId)
})

/**
 * The agents whose every account the person paused (DEV-327): they take no new work, as when turned off, though their switch
 * stays on, their accounts stay signed in and their usage is still read. The person is never asked to sign in to one.
 */
export const agentsPaused = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  // This device's accounts, as `Accounts.of` reads them.
  const rows = yield* sql<{ agentId: string }>`
    SELECT agent_id FROM agent_accounts
    WHERE removed_at IS NULL AND device_id = (SELECT device_id FROM runtime_workspaces WHERE singleton = 1)
    GROUP BY agent_id HAVING min(paused) = 1 ORDER BY agent_id`
  return rows.map((row) => row.agentId)
})

/** The agents that take no new work: turned off (`agentsOff`), or with every account paused (`agentsPaused`). */
export const agentsTakingNoWork = Effect.gen(function* () {
  const off = yield* agentsOff
  const paused = yield* agentsPaused
  return [...new Set([...off, ...paused])].toSorted()
})

/** Whether the person turned the agent off with its switch (`agentsOff`), whatever its accounts are. */
export const isAgentSwitchedOff = (agentId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ one: number }>`SELECT 1 AS one FROM agent_blocks WHERE agent_id = ${agentId}`
    return row !== undefined
  })

/** Whether every account of the agent is paused (`agentsPaused`). */
export const isAgentPaused = (agentId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ one: number }>`
      SELECT 1 AS one FROM agent_accounts
      WHERE agent_id = ${agentId} AND removed_at IS NULL AND device_id = (SELECT device_id FROM runtime_workspaces WHERE singleton = 1)
      GROUP BY agent_id HAVING min(paused) = 1`
    return row !== undefined
  })

/** Whether the agent takes no new work as a whole: the person turned it off, or paused its every account. */
export const isAgentOff = (agentId: string) =>
  Effect.gen(function* () {
    return (yield* isAgentSwitchedOff(agentId)) || (yield* isAgentPaused(agentId))
  })

/** Turns an agent off as a whole, or on again. */
export const setAgentOff = (agentId: string, off: boolean) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    if (!off) return yield* sql`DELETE FROM agent_blocks WHERE agent_id = ${agentId}`.pipe(Effect.asVoid)
    const at = yield* timestamp
    yield* sql`INSERT INTO agent_blocks ${sql.insert({ agentId, updatedAt: at })} ON CONFLICT (agent_id) DO NOTHING`
  })

/** The person's default effort for an agent's model; null where they set none. */
export const defaultEffortOf = (agentId: string, model: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ effort: string }>`SELECT effort FROM model_preferences WHERE agent_id = ${agentId} AND model = ${model}`
    return row?.effort ?? null
  })

/** Every default effort the person set for an agent's models. */
export const defaultEffortsOf = (agentId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ model: string; effort: string }>`
      SELECT model, effort FROM model_preferences WHERE agent_id = ${agentId} ORDER BY model`
  })

/** Takes the person's default effort for an agent's model away, so a session on it starts at the agent's own. */
export const clearDefaultEffort = (agentId: string, model: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`DELETE FROM model_preferences WHERE agent_id = ${agentId} AND model = ${model}`
  })

export const setDefaultEffort = (agentId: string, model: string, effort: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const at = yield* timestamp
    yield* sql`
      INSERT INTO model_preferences ${sql.insert({ agentId, model, effort, updatedAt: at })}
      ON CONFLICT (agent_id, model) DO UPDATE SET effort = excluded.effort, updated_at = excluded.updated_at`
  })
