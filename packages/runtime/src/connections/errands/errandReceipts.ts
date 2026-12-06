import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

/**
 * A step's own action as its receipts have it: under way (`intended`), asked for with its answer lost (`uncertain`), or
 * confirmed and its line not said yet (`unsaid`, as when Althar stopped between the host's answer and the step's close).
 * Only the step's own call settles it: it reads the host back and finishes the step, with its line, doing nothing twice.
 * Undefined where nothing of it is open. The sweeps never close such a step themselves.
 */
export const stepReceipt = (projectId: string, step: { readonly tool: string; readonly target: string }) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [open] = yield* sql<{ id: string; state: string; saidAt: string | null }>`
      SELECT id, state, said_at FROM mutation_receipts WHERE project_id = ${projectId} AND operation = ${step.tool}
        AND target = ${step.target} AND (state NOT IN ('confirmed', 'failed') OR (state = 'confirmed' AND said_at IS NULL))
      ORDER BY created_at DESC, rowid DESC LIMIT 1`
    if (open === undefined) return undefined
    return {
      id: open.id,
      state: open.state === 'confirmed' ? ('unsaid' as const) : open.state === 'intended' ? ('intended' as const) : ('uncertain' as const),
    }
  })
