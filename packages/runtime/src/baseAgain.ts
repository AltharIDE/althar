import type { ActorId, DeviceId, ProjectId } from '@althar/domain'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { gitOutcome } from './git'
import { change, fact } from './records'
import { there } from './standsOn'
import { addItem } from './threads'

/*
 * A task's worktree records the commit its branch started from, and what it
 * publishes, reviews and counts is read from there. A history rewrite (git
 * filter-repo, say, stripping build output or a leaked secret) gives every
 * commit a new id and prunes the old: the recorded commit is no longer in
 * the repository, and every `base..HEAD` git is asked for fails. Its base is
 * then found again, as the branch's merge base with the branch it works
 * toward, and the thread says so (DEV-312).
 */

/** A worktree whose recorded base is read. */
interface Recorded {
  readonly id: string
  readonly projectId: ProjectId
  readonly threadId: string | null
  readonly path: string
  readonly baseCommit: string
  readonly baseRef: string | null
  /** The branch its work goes into, by name (`main`). */
  readonly toward: string | null
  readonly name: string
  /** How many repositories the task works in here: among several, the notice names this one. */
  readonly repositories: number
}

/** The refs a worktree's branch toward is known by here: as Althar fetched it, as it started, the local branch, and each remote's. */
const towardRefs = (path: string, recorded: Pick<Recorded, 'baseRef' | 'toward'>) =>
  Effect.gen(function* () {
    const name = recorded.toward ?? (recorded.baseRef ?? '').replace(/^[^/]+\//, '')
    const named = name === '' ? [] : [`refs/althar/base/${name}`, `refs/heads/${name}`]
    const remotes =
      name === ''
        ? []
        : (yield* gitOutcome(path, 'for-each-ref', '--format=%(refname)', 'refs/remotes/')).stdout
            .split('\n')
            .filter((ref) => ref !== '' && ref.split('/').slice(3).join('/') === name)
    const all = [...new Set([...named, ...(recorded.baseRef === null ? [] : [recorded.baseRef]), ...remotes])]
    const found: Array<string> = []
    for (const ref of all) if ((yield* gitOutcome(path, 'rev-parse', '--verify', '-q', `${ref}^{commit}`)).code === 0) found.push(ref)
    return { name, refs: found }
  })

/**
 * Where a worktree's branch starts now, where its recorded base is gone:
 * its merge base with the branch it works toward, as any of its refs here
 * has it (the newest they meet at). Undefined where the base is still
 * there, or git can't say (it shares no history with it, or failed).
 */
export const baseFoundAgain = (path: string, recorded: Pick<Recorded, 'baseCommit' | 'baseRef' | 'toward'>) =>
  Effect.gen(function* () {
    // Gone says so by 1; more is git failing, which isn't taken for gone.
    if ((yield* gitOutcome(path, 'rev-parse', '--verify', '-q', `${recorded.baseCommit}^{commit}`)).code !== 1) return undefined
    const { name, refs } = yield* towardRefs(path, recorded)
    if (refs.length === 0) return undefined
    // With several, git's merge base of HEAD with them all merged: the newest commit HEAD shares with any.
    const met = yield* gitOutcome(path, 'merge-base', 'HEAD', ...refs)
    if (met.code !== 0 || !/^[0-9a-f]{40,64}$/.test(met.stdout)) return undefined
    return { base: met.stdout, toward: name }
  })

const short = (commit: string) => commit.slice(0, 7)

/**
 * Finds again the base of each of a task's worktrees here (or, with no
 * task, of every one on this device) whose recorded base is gone: records
 * it and says so in the task's thread. What a worktree's branch holds is
 * left as it is. The worktrees it moved.
 */
export const findBasesAgain = (where: { readonly deviceId: DeviceId; readonly taskId?: string }, actorId: ActorId) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<Recorded>`
      SELECT w.id, w.project_id, t.id AS thread_id, w.path, w.base_commit, w.base_ref, coalesce(w.toward, b.default_base_ref) AS toward,
        b.display_name AS name,
        (SELECT count(*) FROM workspaces o WHERE o.task_id = w.task_id AND o.device_id = w.device_id AND o.access = 'write') AS repositories
      FROM workspaces w JOIN repository_bindings b ON b.id = w.binding_id
      LEFT JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task'
      WHERE w.device_id = ${where.deviceId} AND w.access = 'write' AND w.state = 'ready' AND w.base_commit IS NOT NULL
        AND w.reviewing IS NULL AND (${where.taskId ?? null} IS NULL OR w.task_id = ${where.taskId ?? null})`
    const moved: Array<string> = []
    for (const row of rows) {
      if (!(yield* there(row.path))) continue
      const found = yield* baseFoundAgain(row.path, row)
      if (found === undefined) continue
      const revision = yield* change('workspaces', row.id, { baseCommit: found.base })
      yield* fact({
        projectId: row.projectId,
        aggregateType: 'workspace',
        aggregateId: row.id,
        revision,
        type: 'workspace.base_found_again',
        payload: { was: row.baseCommit, base: found.base, toward: found.toward },
        actorId,
      })
      if (row.threadId !== null)
        yield* addItem({ projectId: row.projectId, threadId: row.threadId }, 'notice', {
          source: 'runtime',
          severity: 'info',
          title: `${row.repositories > 1 ? `${row.name}: ` : ''}The commit this task started from, ${short(row.baseCommit)}, is gone from the repository, as after a history rewrite: it starts from ${short(found.base)} now, where its branch meets ${found.toward}.`,
        })
      moved.push(row.id)
    }
    return moved
  })
