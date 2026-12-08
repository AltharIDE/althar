import type { ChangeTarget } from '@althar/domain'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../../connections/connections'
import { NotHome } from '../../kit/errors/errors'
import { branchRemoteIn, commitsOf, fetchedInto, git, gitOutcome, namedRemotes, PUSHED } from '../../kit/git/git'
import { RuntimeConfig } from '../../store/instance/config'
import { touchCard } from '../../store/threads/cards'
import { Instance } from '../../store/instance/instance'
import { taskWorker } from '../../store/plans/workerExecution'
import { workerCalled } from './workerRun'

/*
 * A task whose lead works on a worker has its work there: the worker's checkout is the task's own copy of it, and the home's
 * worktree follows its branch on the code host. Before the home ships, merges or pushes the task, or settles a conflict
 * round on it, the worker pushes its branch there itself, with its own git sign-in, and the home fetches what it pushed:
 * nothing of the work is copied home any other way (ADR-103, 8 Dec 2026).
 */

/**
 * Where the home fetches what a worker pushed into, before its worktree moves there: a remote's ref, as what is on the host
 * already is someone else's, so crediting never rewrites it (connections/codeHosts/credit.ts) into commits the host hasn't.
 */
const FROM_WORKER = 'refs/remotes/althar-worker/'
/** Where the home keeps what its own copy had that a worker's push moved past, so nothing of it is lost. */
const LEFT_HERE = 'refs/althar/left/'

interface TaskFolder {
  readonly worktree: string
  readonly branch: string
  readonly projectId: string
  readonly base: string
  readonly root: string
  readonly changeTarget: ChangeTarget | null
}

/** Why a task's latest push from its worker failed, by task, in the words its card says: until one goes. */
const failed = new Map<string, NotHome>()

/** Why the task's last push from its worker failed, where it did: what its card says, beside Try again. */
export const pushFailedOf = (taskId: string): NotHome | undefined => failed.get(taskId)

/**
 * Where a task's branch goes on its code host, as the home pushes it: the remote its work goes to in the project's clone,
 * at the address its connected host pushes to, signed in as the home is for what it fetches back; else that remote's own
 * address, as the person's git reaches it.
 */
const destinationOf = (folder: TaskFolder) =>
  Effect.gen(function* () {
    const connections = yield* Connections
    const remote = yield* branchRemoteIn(folder.root, folder.base, folder.changeTarget).pipe(Effect.orElseSucceed(() => null))
    const url =
      remote === null
        ? undefined
        : (yield* namedRemotes(folder.root).pipe(Effect.orElseSucceed(() => []))).find((one) => one.name === remote)?.url
    if (url === undefined) return undefined
    const found = yield* connections.hostOf([url]).pipe(Effect.orElseSucceed(() => null))
    const signed =
      found === null
        ? null
        : yield* Effect.flatMap(found.host.repository(found.path), (repository) => found.host.pushTarget(repository)).pipe(
            Effect.orElseSucceed(() => null),
          )
    return signed ?? { url, header: null }
  })

/**
 * The home's worktree moved to what its worker pushed: fetched from the host, then its branch and files set there. What the
 * home's copy had of its own that the push didn't (files changed here since, commits only here) is kept under
 * `refs/althar/left/`, never lost, and the home's copy follows the worker's.
 */
const takenIn = (folder: TaskFolder, target: { readonly url: string; readonly header: string | null }, commit: string) =>
  Effect.gen(function* () {
    const into = `${FROM_WORKER}${folder.branch}`
    const fetched = yield* fetchedInto(folder.worktree, target, folder.branch, into)
    // Pushed again since, by the worker or anyone: what the host has now, which holds what this push sent.
    const at = fetched === commit ? commit : fetched
    const [here = null] = yield* commitsOf(folder.worktree, ['HEAD'])
    if (here === at) return
    const behind = here === null ? true : (yield* gitOutcome(folder.worktree, 'merge-base', '--is-ancestor', here, at)).code === 0
    const edits = (yield* git(folder.worktree, 'stash', 'create').pipe(Effect.orElseSucceed(() => ''))).trim()
    if (edits !== '') yield* git(folder.worktree, 'update-ref', `${LEFT_HERE}${folder.branch}/files`, edits)
    if (!behind && here !== null) yield* git(folder.worktree, 'update-ref', `${LEFT_HERE}${folder.branch}/commits`, here)
    yield* git(folder.worktree, 'reset', '--hard', '--quiet', at)
    yield* git(folder.worktree, 'update-ref', `${PUSHED}${folder.branch}`, at)
  })

/**
 * A task's work on its worker pushed from there to its code host, and taken into the home's worktree: null where it went,
 * or the task works here; else why not, said on its card until a push goes (`pushFailedOf`).
 */
export const fromWorker = (taskId: string) =>
  Effect.gen(function* () {
    const workerId = yield* taskWorker(taskId)
    if (workerId === null) return null
    const workers = (yield* RuntimeConfig).workers
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    const folders = yield* sql<TaskFolder>`
      SELECT w.path AS worktree, w.branch, w.project_id, coalesce(w.toward, b.default_base_ref, w.base_ref) AS base,
        l.path AS root, b.change_target
      FROM workspaces w
      JOIN repository_bindings b ON b.id = w.binding_id
      JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ${instance.deviceId}
      WHERE w.task_id = ${taskId} AND w.device_id = ${instance.deviceId} AND w.access = 'write' AND w.state <> 'cleaned'
      ORDER BY b.created_at, b.rowid`
    const said = (projectId: string, why: NotHome['why'], words = '') =>
      Effect.gen(function* () {
        const refused = new NotHome({
          taskId,
          name: workerCalled(workers, projectId, workerId),
          why,
          ...(words === '' ? {} : { said: words }),
        })
        const was = failed.get(taskId)
        failed.set(taskId, refused)
        // Its card says why, beside Try again, from now: worked out again where it says something new.
        if (was?.why !== refused.why || was.said !== refused.said) yield* Effect.ignore(touchCard(taskId))
        return refused
      })
    for (const folder of folders) {
      if (workers?.pushFrom === undefined) return yield* said(folder.projectId, 'old')
      const target = yield* destinationOf(folder)
      if (target === undefined) {
        // Nowhere for it to go: where its worker has nothing of it, as things stand, the home's copy is all of its work.
        const away = workers.away?.(folder.worktree)
        if (away === undefined || (away.why !== 'open' && away.why !== 'kept')) continue
        return yield* said(folder.projectId, 'push', `The project’s repository has no remote here for ${folder.branch} to go to.`)
      }
      const pushed = yield* Effect.result(
        workers.pushFrom({ workerId, projectId: folder.projectId, worktree: folder.worktree, url: target.url, branch: folder.branch }),
      )
      if (pushed._tag === 'Failure')
        return yield* said(
          folder.projectId,
          pushed.failure.why === 'away' ? 'kept' : pushed.failure.why === 'refused' ? 'push' : pushed.failure.why,
          pushed.failure.said,
        )
      if (pushed.success === 'here') continue
      const taken = yield* Effect.result(takenIn(folder, target, pushed.success.commit))
      if (taken._tag === 'Failure')
        return yield* said(
          folder.projectId,
          'push',
          `It went up, but this computer couldn’t fetch it back: ${taken.failure.reason ?? 'git failed.'}`,
        )
    }
    // Gone up: what its card said of the last push that didn't is past.
    if (failed.delete(taskId)) yield* Effect.ignore(touchCard(taskId))
    return null
  })

/** Refused where a task's worker couldn't push its work (`fromWorker`): nothing goes out of the home's copy behind it. */
export const homeFirst = (taskId: string) =>
  Effect.flatMap(fromWorker(taskId), (refused) => (refused === null ? Effect.void : Effect.fail(refused)))
