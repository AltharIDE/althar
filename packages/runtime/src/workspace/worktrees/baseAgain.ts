import type { ActorId, ChangeTarget, DeviceId, ProjectId } from '@althar/domain'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { forkOf, parentRemote } from '../../kit/git/forks'
import { gitOutcome, namedRemotes } from '../../kit/git/git'
import { change, fact } from '../../store/records/records'
import { there } from '../../kit/git/standsOn'
import { addItem } from '../../store/threads/threads'

/*
 * A task's worktree records the commit its branch started from, and what it
 * publishes, reviews and counts is read from there. A history rewrite (git
 * filter-repo, say, stripping build output or a leaked secret) gives every
 * commit a new id and prunes the old: the recorded commit is no longer in
 * the repository, and every `base..HEAD` git is asked for fails. Its base is
 * then found again, as the branch's merge base with the branch it works
 * toward, and the thread says so (DEV-312). On the person's word it is found
 * again so even where the old commit is still here, kept by a reflog or
 * another ref; the branch is left as it is either way.
 */

/** A commit's full hash. */
const SHA = /^[0-9a-f]{40,64}$/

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
  /** For a fork: where its pull requests open, as publishing reads it (workflow/changes/changePublishing.ts). */
  readonly changeTarget: ChangeTarget | null
  readonly name: string
  /** How many repositories the task works in here: among several, the notice names this one. */
  readonly repositories: number
}

/**
 * The refs the branch a worktree works toward is known by here, on the
 * repository its next pull request opens on, as publishing chooses it:
 * a fork's parent, where the project sends a fork's work there, else the
 * remote it started from (`origin/main`, as its recorded base ref names
 * it); and as Althar last fetched it for a next pull request. The branch
 * here only where neither is. Never another remote's of the same name,
 * such as the fork's where its work goes upstream now, which may hold the
 * task's own commits already.
 */
const towardRefs = (path: string, recorded: Pick<Recorded, 'baseRef' | 'toward' | 'changeTarget'>) =>
  Effect.gen(function* () {
    const started = recorded.baseRef ?? ''
    const slash = started.indexOf('/')
    const name = recorded.toward ?? (slash === -1 ? started : started.slice(slash + 1))
    if (name === '') return { name, refs: [] }
    const named = yield* namedRemotes(path).pipe(Effect.orElseSucceed(() => []))
    const fork = forkOf(named)
    const upstream = recorded.changeTarget === 'upstream' || recorded.changeTarget === 'upstream_branch' ? parentRemote(fork) : null
    const remote = upstream ?? (slash === -1 ? null : started.slice(0, slash))
    const there = [...(remote === null ? [] : [`refs/remotes/${remote}/${name}`]), `refs/althar/base/${name}`]
    const found: Array<string> = []
    for (const ref of there) if ((yield* gitOutcome(path, 'rev-parse', '--verify', '-q', `${ref}^{commit}`)).code === 0) found.push(ref)
    if (found.length > 0) return { name, refs: found }
    const here = `refs/heads/${name}`
    return { name, refs: (yield* gitOutcome(path, 'rev-parse', '--verify', '-q', `${here}^{commit}`)).code === 0 ? [here] : [] }
  })

/**
 * Where a worktree's branch starts now: its merge base with the branch it
 * works toward (`towardRefs`), the oldest where its refs say otherwise, so
 * it is never past a commit any of them lacks: counting too much of the
 * branch as its own still opens its pull request, which the host reads
 * against its target, where counting too little would open none. Only
 * where its recorded base is gone, unless `always`. Undefined where it
 * needn't move, or git can't say (it shares no history with any, or failed).
 */
export const baseFoundAgain = (
  path: string,
  recorded: Pick<Recorded, 'baseCommit' | 'baseRef' | 'toward' | 'changeTarget'>,
  always = false,
) =>
  Effect.gen(function* () {
    // Gone says so by 1; more is git failing, which isn't taken for gone.
    const found = (yield* gitOutcome(path, 'rev-parse', '--verify', '-q', `${recorded.baseCommit}^{commit}`)).code
    if (found !== 1 && !(always && found === 0)) return undefined
    const { name, refs } = yield* towardRefs(path, recorded)
    const met: Array<string> = []
    for (const ref of refs) {
      const one = yield* gitOutcome(path, 'merge-base', 'HEAD', ref)
      if (one.code === 0 && SHA.test(one.stdout) && !met.includes(one.stdout)) met.push(one.stdout)
    }
    if (met.length === 0) return undefined
    // Where they meet the branch at different commits, where those meet: the oldest, as one is behind the other.
    const oldest = met.length === 1 ? { code: 0, stdout: met[0] ?? '' } : yield* gitOutcome(path, 'merge-base', '--octopus', ...met)
    if (oldest.code !== 0 || !SHA.test(oldest.stdout)) return undefined
    return oldest.stdout === recorded.baseCommit ? undefined : { base: oldest.stdout, toward: name, gone: found === 1 }
  })

const short = (commit: string) => commit.slice(0, 7)

/** What finding a worktree's base again did: its repository's name, where it was and is now, toward what. */
export interface FoundAgain {
  readonly workspaceId: string
  readonly name: string
  readonly was: string
  readonly base: string
  readonly toward: string
}

/**
 * Finds again the base of each of a task's worktrees here (or, with no
 * task, of every one on this device) whose recorded base is gone, or with
 * `always`, on the person's word, wherever its branch meets the branch it
 * works toward elsewhere: records it and says so in the task's thread. What
 * a worktree's branch holds is left as it is. The worktrees it moved.
 */
export const findBasesAgain = (
  where: { readonly deviceId: DeviceId; readonly taskId?: string },
  actorId: ActorId,
  options: { readonly always?: boolean } = {},
) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<Recorded>`
      SELECT w.id, w.project_id, t.id AS thread_id, w.path, w.base_commit, w.base_ref, coalesce(w.toward, b.default_base_ref) AS toward,
        b.change_target,
        b.display_name AS name,
        (SELECT count(*) FROM workspaces o WHERE o.task_id = w.task_id AND o.device_id = w.device_id AND o.access = 'write') AS repositories
      FROM workspaces w JOIN repository_bindings b ON b.id = w.binding_id
      LEFT JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task'
      WHERE w.device_id = ${where.deviceId} AND w.access = 'write' AND w.state = 'ready' AND w.base_commit IS NOT NULL
        AND w.branched_at IS NOT NULL AND w.reviewing IS NULL AND (${where.taskId ?? null} IS NULL OR w.task_id = ${where.taskId ?? null})`
    const moved: Array<FoundAgain> = []
    for (const row of rows) {
      if (!(yield* there(row.path))) continue
      const found = yield* baseFoundAgain(row.path, row, options.always === true)
      if (found === undefined) continue
      const revision = yield* change('workspaces', row.id, { baseCommit: found.base })
      yield* fact({
        projectId: row.projectId,
        aggregateType: 'workspace',
        aggregateId: row.id,
        revision,
        type: 'workspace.base_found_again',
        payload: { was: row.baseCommit, base: found.base, toward: found.toward, gone: found.gone },
        actorId,
      })
      const which = row.repositories > 1 ? `${row.name}: ` : ''
      if (row.threadId !== null)
        yield* addItem({ projectId: row.projectId, threadId: row.threadId }, 'notice', {
          source: 'runtime',
          severity: 'info',
          title: found.gone
            ? `${which}The commit this task started from, ${short(row.baseCommit)}, is gone from the repository, as after a history rewrite: it starts from ${short(found.base)} now, where its branch meets ${found.toward}.`
            : `${which}This task starts from ${short(found.base)} now, where its branch meets ${found.toward}, in place of ${short(row.baseCommit)}; its branch is as it was.`,
        })
      moved.push({ workspaceId: row.id, name: row.name, was: row.baseCommit, base: found.base, toward: found.toward })
    }
    return moved
  })
