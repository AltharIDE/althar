import { asksNotToBeTracked } from '@althar/provider-adapters'
import { Context, Effect, Layer } from 'effect'
import { SqlClient, type SqlError } from 'effect/sql'

import { timestamp } from '../records/records'

/** The settings key that says the person turned the agents' telemetry on; no row is its default, off. */
const AGENT_TELEMETRY = 'agent_telemetry'

/**
 * Whether the agents Althar starts may send their makers telemetry, error
 * reports and surveys (docs/decisions/agents.md, "Agents' telemetry"): off
 * until the person turns it on, for every agent at once. It is kept in
 * memory beside its row, as an agent's launch is put together in one go, and
 * read at each start, so a change counts from each agent's next one.
 */
export class AgentTelemetry extends Context.Service<
  AgentTelemetry,
  {
    /** Whether an agent started now may send it: the person turned it on, and nothing where Althar started asks not to be tracked. */
    readonly sends: () => boolean
    /** Whether the person turned it on, whatever holds it off. */
    readonly on: () => boolean
    /** `DO_NOT_TRACK`, set where Althar started, keeps it off whatever the switch says. */
    readonly held: boolean
    set(on: boolean): Effect.Effect<void, SqlError.SqlError>
  }
>()('@althar/runtime/AgentTelemetry') {
  static readonly layer = Layer.effect(
    AgentTelemetry,
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [row] = yield* sql<{ value: string }>`SELECT value FROM settings WHERE key = ${AGENT_TELEMETRY}`
      const held = asksNotToBeTracked()
      let on = row?.value === 'on'
      return AgentTelemetry.of({
        sends: () => on && !held,
        on: () => on,
        held,
        set: Effect.fnUntraced(function* (to) {
          if (to) {
            const at = yield* timestamp
            yield* sql`
              INSERT INTO settings ${sql.insert({ key: AGENT_TELEMETRY, value: 'on', updatedAt: at })}
              ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at`
          } else yield* sql`DELETE FROM settings WHERE key = ${AGENT_TELEMETRY}`
          on = to
        }),
      })
    }),
  )
}
