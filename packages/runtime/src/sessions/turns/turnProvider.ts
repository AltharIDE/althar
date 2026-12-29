import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import type { Running } from '../state'

/** The provider whose model the session's last turn ran on, for an agent that reaches several: a limit the turn meets is that one's. */
export const providerOfTurn = (running: Running) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [on] = yield* sql<{ model: string | null }>`
      SELECT coalesce((SELECT d.model FROM turn_deliveries d WHERE d.provider_session_id = s.id
        ORDER BY d.requested_at DESC, d.rowid DESC LIMIT 1), s.model) AS model
      FROM provider_sessions s WHERE s.id = ${running.sessionId}`
    return on?.model == null ? undefined : running.entry.definition.signIn.providers?.of(on.model)
  })
