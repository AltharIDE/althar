import type { ChangeTarget } from '@althar/domain'
import { cleanUp } from '@althar/provider-adapters'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../../connections/connections'
import { GitFailed, NotHome } from '../../kit/errors/errors'
import { committerIdentity } from '../../kit/git/commitIdentity'
import { branchRemoteIn, commitOf, commitsOf, fetchedRefs, git, gitOutcome, gitWith, namedRemotes } from '../../kit/git/git'
import { RuntimeConfig } from '../../store/instance/config'
import { touchCard } from '../../store/threads/cards'
import { Instance } from '../../store/instance/instance'
import { taskWorker, WORK_REF } from '../../store/plans/workerExecution'
import { workerCalled } from './workerRun'

/*
 * A task whose lead works on a worker has its work there: the worker's checkout is the task's own copy of it. Before the home
 * ships, merges or pushes the task, settles a conflict round on it, or moves it, the worker pushes its branch to the code
 * host itself, with its own git sign-in, to a ref of Althar's own there (`WORK_REF`), and the home fetches that into its
 * worktree: nothing of the work is copied home any other way (ADR-103, 8 Dec 2026). Reading the worker's work is apart from
 * publishing it: the branch the pull request follows goes up from the home's copy, after what holds it, as a task's that
 * works here does.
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
 * What the home's copy has that isn't committed, tracked or not (what git ignores aside), as a commit on its head, made in
 * an index of its own so its real one stays as it was: null where there is nothing. Fails where git can't make it, so the
 * copy isn't moved over what couldn't be kept.
 */
const keptFiles = (worktree: string) =>
  Effect.gen(function* () {
    if ((yield* git(worktree, 'status', '--porcelain', '--untracked-files=all')).trim() === '') return null
    const index = yield* git(worktree, 'rev-parse', '--path-format=absolute', '--git-path', 'althar-left-index')
    const env = { GIT_INDEX_FILE: index }
    return yield* Effect.gen(function* () {
      yield* gitWith(env, worktree, 'read-tree', 'HEAD')
      yield* gitWith(env, worktree, 'add', '-A', '--', '.')
      const tree = yield* gitWith(env, worktree, 'write-tree')
      const { as } = yield* committerIdentity(worktree)
      return yield* gitWith(as, worktree, 'commit-tree', tree, '-p', 'HEAD', '-m', 'What this copy had that its worker didn’t')
    }).pipe(Effect.ensuring(cleanUp(index, 'the index a worker task’s copy was kept with')))
  })

/**
 * The home's worktree moved to what its worker pushed: fetched from the host's ref of Althar's own (`WORK_REF`), then its
 * branch and files set there. What the home's copy had of its own that the worker's didn't (files changed or added here
 * since, commits only here) is kept under `refs/althar/left/` first, never lost; where it can't be kept, nothing moves.
 * Nothing is published by it: the branch goes up from the home's copy, as a task's that works here does.
 */
const takenIn = (folder: TaskFolder, target: { readonly url: string; readonly header: string | null }) =>
  Effect.gen(function* () {
    const into = `${FROM_WORKER}${folder.branch}`
    yield* fetchedRefs(folder.worktree, target, [{ from: `${WORK_REF}${folder.branch}`, into }])
    const at = yield* commitOf(folder.worktree, into)
    const [here = null] = yield* commitsOf(folder.worktree, ['HEAD'])
    if (here === at) return
    const behind = here === null ? true : (yield* gitOutcome(folder.worktree, 'merge-base', '--is-ancestor', here, at)).code === 0
    const files = yield* keptFiles(folder.worktree).pipe(
      Effect.mapError(
        (failed) =>
          new GitFailed({
            ...failed,
            reason: `what this computer’s copy has that isn’t committed couldn’t be kept, so it wasn’t moved (${failed.stderr.trim() || 'git failed'}).`,
          }),
      ),
    )
    if (files !== null) yield* git(folder.worktree, 'update-ref', `${LEFT_HERE}${folder.branch}/files`, files)
    if (!behind && here !== null) yield* git(folder.worktree, 'update-ref', `${LEFT_HERE}${folder.branch}/commits`, here)
    yield* git(folder.worktree, 'reset', '--hard', '--quiet', at)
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
      const taken = yield* Effect.result(takenIn(folder, target))
      if (taken._tag === 'Failure')
        return yield* said(
          folder.projectId,
          'push',
          `It went up from there, but this computer couldn’t take it in: ${taken.failure.reason ?? 'git failed.'}`,
        )
    }
    // Gone up: what its card said of the last push that didn't is past.
    if (failed.delete(taskId)) yield* Effect.ignore(touchCard(taskId))
    return null
  })

/** Refused where a task's worker couldn't push its work (`fromWorker`): nothing goes out of the home's copy behind it. */
export const homeFirst = (taskId: string) =>
  Effect.flatMap(fromWorker(taskId), (refused) => (refused === null ? Effect.void : Effect.fail(refused)))
