import { byChange, changeKeyOf } from '@althar/contracts'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { placeOf, viaHost } from './coordinatorPullRequests'
import { ToolRefused } from '../../kit/errors/toolErrors'

/** A pull request's repository, as its address begins: what two of the same repository share. */
const repositoryIn = (url: string) => url.replace(/\/[^/]+\/\d+\/?$/, '').toLowerCase()

/**
 * A task's pull requests, read from their hosts now, in the order its card shows them (`byChange`): those it follows, and,
 * where it follows none of a repository any more, the last that merged there, so a step after the merge (a tag) still finds the
 * one that landed. Once an errand's merges name theirs, its later steps keep to those, and to what had landed already as they
 * were named, even if the task goes on; while one of its merges still names only the task, what that one has yet to merge is
 * counted too. None where the task has no pull request.
 */
export const errandTaskPulls = (projectId: string, reference: string, errand?: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [task] = yield* sql<{ id: string }>`SELECT id FROM tasks WHERE project_id = ${projectId}
      AND (id = ${reference} OR slug = ${reference})`
    if (task === undefined) return yield* new ToolRefused({ message: `This project has no task ${reference}. list_tasks shows them.` })
    const merges =
      errand === undefined
        ? []
        : yield* sql<{ target: string; stepKey: string }>`
      SELECT s.target, s.step_key FROM errand_steps s JOIN errands e ON e.id = s.errand_id
      WHERE e.project_id = ${projectId} AND e.id = ${errand} AND s.task_id = ${task.id}
        AND s.tool = 'merge_pull_request' ORDER BY s.position`
    const bound = merges.filter((one) => !one.target.startsWith('task:')).map((one) => one.target)
    const noted =
      bound.length === 0
        ? []
        : yield* sql<{ payload: string }>`SELECT payload FROM observations WHERE subject_type = 'merge_line' AND kind = 'bound'
            AND ${sql.in(
              'subject_id',
              merges.map((one) => `${errand ?? ''}/${one.stepKey}`),
            )} ORDER BY rowid`
    const landedThen = noted.flatMap((row) => (JSON.parse(row.payload) as { landed?: ReadonlyArray<string> }).landed ?? [])
    const urls = [...landedThen, ...bound]
    if (bound.length === merges.length && bound.length > 0) return yield* readPulls(projectId, urls)
    const opened = yield* sql<{
      url: string
      listening: number
      state: string | null
      changeId: string | null
      slug: string | null
    }>`
      SELECT l.url, l.listening, l.state, c.workspace_id AS change_id, b.slug FROM external_links l
      LEFT JOIN repository_changes c ON c.id = (SELECT o.id FROM repository_changes o WHERE o.pull_request_url = l.url
        ORDER BY o.updated_at DESC LIMIT 1)
      LEFT JOIN repository_bindings b ON b.id = c.binding_id
      WHERE l.project_id = ${projectId} AND l.task_id = ${task.id} AND l.kind = 'change' ORDER BY l.created_at, l.rowid`
    // In the order its card shows them, closed ones counted: one that replaces another stands in its place.
    const links = byChange(opened, (one) => changeKeyOf({ ...one, repository: repositoryIn(one.url) }))
      .flat()
      .filter((one) => one.listening === 1 || one.state === 'merged')
    const followed = links.filter((one) => one.listening === 1)
    const places = new Set([...followed.map((one) => one.url), ...bound].map(repositoryIn))
    const landed = new Map<string, string>()
    for (const one of links) if (one.listening !== 1 && !places.has(repositoryIn(one.url))) landed.set(repositoryIn(one.url), one.url)
    const kept = new Set([...followed.map((one) => one.url), ...landed.values()])
    for (const one of links) if (kept.has(one.url) && !urls.some((url) => url.toLowerCase() === one.url.toLowerCase())) urls.push(one.url)
    return yield* readPulls(projectId, urls)
  }).pipe(
    Effect.mapError((error) =>
      error instanceof ToolRefused
        ? error
        : new ToolRefused({
            message: `Could not read the task’s pull request: ${error instanceof Error ? error.message : 'unknown read failure'}`,
          }),
    ),
  )

const readPulls = (projectId: string, urls: ReadonlyArray<string>) =>
  Effect.forEach(urls, (url) =>
    Effect.gen(function* () {
      const place = yield* placeOf(projectId, url)
      return { ...place, url, change: yield* viaHost(place.host.change(place.repository, place.number, { queue: true })) }
    }),
  )
