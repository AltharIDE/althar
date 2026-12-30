import { randomUUID } from 'node:crypto'

import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { BranchNotFound } from '../../kit/errors/errors'
import { remoteBranches } from '../../kit/git/git'
import { Instance } from '../../store/instance/instance'
import { spotsOf } from '../worktrees/local'
import { hasBranch, towardIn } from './projects'
import { change, fact } from '../../store/records/records'
import { startOf } from './startsFrom'

/*
 * The branch a task works toward (ADR-093). Each of a task's folders has
 * one, `toward`, null for its repository's default branch: it starts from
 * it, its pull request goes into it, and keeping it current, its conflicts,
 * its checks, its diff and Run go by it. A project has a default for new
 * tasks in each repository, its Work toward (`repository_bindings.work_toward`),
 * null for the default branch as well.
 *
 * Until its first step starts, a task can be pointed at another: its
 * folders say so at once, and a worktree made with its draft moves to the
 * new start, unused, as the first step begins (`retarget`, workspace/worktrees/local.ts), as a
 * worktree goes when the task starts Local instead.
 */

/**
 * Where each of a task's folders here would work toward `toward`, or its
 * repository's default branch with null, asked of git before anything is
 * written: each repository must have the branch on the remote its work
 * starts from.
 */
export const pointedAt = (taskId: string, toward: string | null) =>
  Effect.gen(function* () {
    const spots = yield* spotsOf(taskId)
    const next = yield* Effect.forEach(spots, (spot) =>
      Effect.map(towardIn({ ...spot, workToward: null }, toward), (branch) => ({ spot, toward: branch })),
    )
    for (const { spot, toward: branch } of next) {
      if (branch === null || branch === spot.toward) continue
      const { remote } = yield* startOf({ ...spot, toward: branch })
      if (!(yield* hasBranch(spot.repository, branch, remote))) return yield* new BranchNotFound({ branch, repository: spot.name })
    }
    return next
  })

/** Points a task's folders there, as git was asked: the caller says whether the task may still be pointed elsewhere, where it writes. */
export const writeToward = (taskId: string, next: Effect.Success<ReturnType<typeof pointedAt>>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    // An ask still waiting to be moved to (workflow/runs/runCheckouts.ts) is a folder about to move: this word takes its
    // place in the same order, as a later ask of its own, even where it names what the task works toward now, so the
    // waiting one can never move it after. Any other is pointed at once.
    const asks = new Map(
      (yield* sql<{ id: string; towardAskedId: string | null }>`SELECT id, toward_asked_id FROM folders WHERE task_id = ${taskId}`).map(
        (row) => [row.id, row.towardAskedId] as const,
      ),
    )
    yield* sql.withTransaction(
      Effect.forEach(
        next.filter(({ spot, toward: branch }) => branch !== spot.toward || (asks.get(spot.id) ?? null) !== null),
        ({ spot, toward: branch }) =>
          Effect.gen(function* () {
            const waiting = (asks.get(spot.id) ?? null) !== null
            const ask = waiting ? randomUUID() : null
            const revision = yield* change(
              'folders',
              spot.id,
              ask === null ? { toward: branch } : { towardAsked: branch === null ? '' : `refs/heads/${branch}`, towardAskedId: ask },
            )
            yield* fact({
              projectId: spot.projectId,
              aggregateType: 'folder',
              aggregateId: spot.id,
              revision,
              type: ask === null ? 'folder.toward_set' : 'folder.toward_asked',
              payload: ask === null ? { toward: branch } : { toward: branch, ask },
              actorId: instance.systemId,
            })
          }),
        { discard: true },
      ),
    )
  })

/** Points a task at another branch to work toward, in each of its repositories here, or back at each one's default with null. */
export const setToward = (taskId: string, toward: string | null) =>
  Effect.flatMap(pointedAt(taskId, toward), (next) => writeToward(taskId, next))

/**
 * What a task's plan card offers to work toward: its first repository's
 * default branch, the branch it works toward where that isn't it, and the
 * remote's branches; and that repository, where a branch typed in the list
 * is made. Null for a task with no repository here.
 */
const towardChoicesOf = (taskId: string) =>
  Effect.gen(function* () {
    const [spot] = yield* spotsOf(taskId)
    if (spot === undefined) return null
    const { remote, base } = yield* startOf({ ...spot, toward: null })
    return {
      toward: spot.toward,
      defaultBranch: base,
      branches: yield* remoteBranches(spot.repository, remote, base),
      repositoryId: spot.bindingId,
    }
  }).pipe(Effect.orElseSucceed(() => null))

/**
 * Only a proposed plan can have a branch made for it. A waiting plan may
 * start while the host makes a branch, so it offers only existing branches.
 */
export const planTowardChoices = (taskId: string, proposed: boolean) =>
  Effect.map(towardChoicesOf(taskId), (choices) => {
    if (choices === null) return {}
    if (proposed) return choices
    const { repositoryId: _made, ...rest } = choices
    return rest
  })
