import type { ProjectPulse } from '@althar/contracts'
import { Clock, Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { NotFound } from '../../kit/errors/errors'
import type { QueriesKit } from './kit'
import type { Queries } from './queries'

/** How many days back a project's pulse reads, from the start of the day that many days ago: 26 weeks, and today. */
export const PULSE_DAYS = 26 * 7

/** A day as the workspace's clock has it, `YYYY-MM-DD`. */
const dayOf = (at: Date) => `${at.getFullYear()}-${String(at.getMonth() + 1).padStart(2, '0')}-${String(at.getDate()).padStart(2, '0')}`

/** What a project's settings show of it that isn't a setting. */
export const projectSettingsReads = ({ run, onReaders }: QueriesKit) => {
  /**
   * When the project was made, and how many of its tasks merged each day since the start of the day `PULSE_DAYS` ago. A task
   * merged is one done (its `settled_at`, which the merge it was waiting for sets) with a pull request whose link's kept state
   * is merged; one done by hand without one isn't. Days are counted here, not in SQL: the workspace's day is the runtime's own
   * time zone, which SQLite's `localtime` may not read the same.
   */
  const pulse = (projectId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [project] = yield* sql<{ createdAt: string }>`SELECT created_at FROM projects WHERE id = ${projectId}`
      if (project === undefined) return yield* new NotFound({ kind: 'project', id: projectId })
      const from = new Date(yield* Clock.currentTimeMillis)
      from.setHours(0, 0, 0, 0)
      from.setDate(from.getDate() - PULSE_DAYS)
      const merged = yield* sql<{ settledAt: string }>`
        SELECT k.settled_at FROM tasks k
        WHERE k.project_id = ${projectId} AND k.state = 'done' AND k.settled_at >= ${from.toISOString()}
          AND EXISTS (SELECT 1 FROM external_links l WHERE l.task_id = k.id AND l.kind = 'change' AND l.state = 'merged')`
      const days = new Map<string, number>()
      for (const { settledAt } of merged) {
        const day = dayOf(new Date(settledAt))
        days.set(day, (days.get(day) ?? 0) + 1)
      }
      return {
        since: project.createdAt,
        days: [...days].sort(([a], [b]) => (a < b ? -1 : 1)).map(([day, count]) => ({ day, merged: count })),
      } satisfies ProjectPulse
    })

  return {
    pulse: (projectId) => run(onReaders(pulse(projectId))),
  } satisfies Partial<Queries['Service']>
}
