import { copyFile } from 'node:fs/promises'
import { dirname } from 'node:path'

import { cleanUp } from '@althar/provider-adapters'
import { validRemoteUrl } from '@althar/worker-protocol/agent-runs'
import { Clock, Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { makeKeyedLock } from '../../kit/background/keyedLock'
import { GitFailed, NotInWorkspace } from '../../kit/errors/errors'
import { committerIdentity } from '../../kit/git/commitIdentity'
import { commitsOf, git, gitOutcome, gitSignInFor, gitWith, PUSHED, pushTo } from '../../kit/git/git'
import { madeAgainOn, sameTree, sameWorkOn } from '../../kit/git/sameContent'
import { RuntimeConfig } from '../../store/instance/config'
import { touchCard } from '../../store/threads/cards'
import { pushFailureOf } from '../../store/words/pushFailure'
import { Instance } from '../../store/instance/instance'
import { taskWorker } from '../../store/plans/workerExecution'
import { workerCalled } from './workerRun'

/*
 * A task whose lead works on a worker has its work there: the worker's checkout is the task's own copy of it. Before the workspace
 * ships, merges or pushes the task, settles a conflict round on it, moves it, or pushes its lead's commits as a turn ends,
 * the worker sends its commits the workspace doesn't have, as a git bundle over its own connection, and the workspace fetches them
 * into its worktree: nothing of the work is copied workspace any other way, and nothing goes to the code host on the way
 * (ADR-103, 8 Dec 2026). The branch the pull request follows goes up after what holds it (Held for Ship, the person's word,
 * the pull request's own source) from the computer that owns the work: the folder its worker keeps for the task, with the
 * sign-in the workspace lends (`pushTaskTo`), or the workspace's copy where the worker keeps none.
 */

/**
 * Where the workspace fetches what a worker sent into, before its worktree moves there: a remote's ref, as what is on the host
 * already is someone else's, so crediting never rewrites it (connections/codeHosts/credit.ts) into commits the host hasn't.
 */
const FROM_WORKER = 'refs/remotes/althar-worker/'
/** Where the workspace keeps what its own copy had that the worker's work moved past, so nothing of it is lost. */
const LEFT_HERE = 'refs/althar/left/'

interface TaskFolder {
  readonly id: string
  readonly worktree: string
  readonly branch: string
  readonly projectId: string
  readonly base: string
  readonly baseCommit: string | null
}

/** Where a send from its worker moved the workspace's copy of a folder: from the head it had to the one it has now. */
export interface Brought {
  readonly from: string | null
  readonly to: string
}

/** Why a task's latest send from its worker failed, by task, in the words its card says: until one goes. */
const failed = new Map<string, NotInWorkspace>()

/** Why the task's last send from its worker failed, where it did: what its card says, beside Try again. */
export const pushFailedOf = (taskId: string): NotInWorkspace | undefined => failed.get(taskId)

/** Since when each task's worker has been away, as its sends last found it, until one finds it back or goes. */
const away = new Map<string, string>()

/**
 * Since when the task's worker has been away, as its sends have found it since one last didn't: an outage of its own, so
 * what the person put aside of one says nothing of the next.
 */
export const awaySinceOf = (taskId: string): string | undefined => away.get(taskId)

/** The tasks whose last send failed as their worker wasn't connected: each is tried again once it is (`Changes.workComesBack`). */
export const awayTasks = (): ReadonlyArray<string> => [...failed].flatMap(([taskId, why]) => (why.why === 'kept' ? [taskId] : []))

/**
 * What a task's card says where its worker isn't connected: nothing for the person to try, as its work comes back by
 * itself once it is, and the card says nothing of it then.
 */
export const awayWords = (name: string) => `${name} isn’t connected. The lead’s work there comes in once it’s back.`

/** The commits the workspace has of a task's repository that the worker may share, so only what it hasn't comes. */
const knownIn = (folder: TaskFolder) =>
  Effect.map(
    commitsOf(folder.worktree, [
      'HEAD',
      `${FROM_WORKER}${folder.branch}`,
      `refs/heads/${folder.base}`,
      `refs/remotes/origin/${folder.base}`,
      folder.baseCommit ?? '',
    ]),
    (commits) => [...new Set(commits.flatMap((commit) => (commit === null ? [] : [commit])))],
  )

/**
 * What the workspace has of what a task's folder on its worker may be at, by the workspace's worktree: its own head, the last it took
 * from there, and what it pushed of the branch. Its worker brings a folder at one of them, or at one the send builds on, in
 * place, and sets aside anything else it has first.
 */
export const keptFolderKnown = (worktree: string) =>
  Effect.gen(function* () {
    const branch = yield* gitOutcome(worktree, 'symbolic-ref', '--quiet', '--short', 'HEAD')
    const named = branch.code === 0 && branch.stdout !== '' ? [`${FROM_WORKER}${branch.stdout}`, `${PUSHED}${branch.stdout}`] : []
    const commits = yield* commitsOf(worktree, ['HEAD', ...named])
    return [...new Set(commits.flatMap((commit) => (commit === null ? [] : [commit])))]
  })

/**
 * A commit, on the home copy's head, of the tree `fill` makes in an index of its own (the real one left as it is), or null
 * where it is the head's own tree: what the copy has in it, kept before the copy moves.
 */
const keptAs = (
  worktree: string,
  kept: { readonly name: string; readonly what: string },
  fill: (env: Readonly<Record<string, string>>) => Effect.Effect<unknown, GitFailed>,
) =>
  Effect.gen(function* () {
    const index = yield* git(worktree, 'rev-parse', '--path-format=absolute', '--git-path', `althar-left-${kept.name}`)
    const env = { GIT_INDEX_FILE: index }
    return yield* Effect.gen(function* () {
      yield* fill(env)
      const tree = yield* gitWith(env, worktree, 'write-tree')
      if (tree === (yield* git(worktree, 'rev-parse', 'HEAD^{tree}'))) return null
      const { as } = yield* committerIdentity(worktree)
      return yield* gitWith(
        as,
        worktree,
        'commit-tree',
        tree,
        '-p',
        'HEAD',
        '-m',
        `What this copy had ${kept.what}, that its worker didn’t`,
      )
    }).pipe(Effect.ensuring(cleanUp(index, 'the index a worker task’s copy was kept with')))
  })

/**
 * What the workspace's copy has that isn't committed, kept as two commits on its head: what is staged, as its own index has it,
 * and what is in its files, tracked or not (what git ignores aside). Fails where git can't make either, so the copy isn't
 * moved over what couldn't be kept.
 */
const keptFiles = (worktree: string) =>
  Effect.gen(function* () {
    const index = yield* git(worktree, 'rev-parse', '--path-format=absolute', '--git-path', 'index')
    const staged = yield* keptAs(worktree, { name: 'staged', what: 'staged' }, (env) =>
      // A copy of its own index: what is staged, read as it is, not as the files have it since.
      Effect.tryPromise({
        try: () => copyFile(index, env.GIT_INDEX_FILE ?? ''),
        catch: (error) => new GitFailed({ args: ['index'], cwd: worktree, stderr: String(error) }),
      }),
    )
    const files = yield* keptAs(worktree, { name: 'files', what: 'in its files' }, (env) =>
      Effect.andThen(gitWith(env, worktree, 'read-tree', 'HEAD'), gitWith(env, worktree, 'add', '-A', '--', '.')),
    )
    return { staged, files }
  })

/**
 * A task's branch made again as another, as the branch of its next pull request after one merged is (`rebranch`): what
 * the workspace last took of its worker for the one is where the worker's later work goes on from on the other, as the workspace's
 * new branch holds it, made again (`takenIn`). Nothing where it took nothing.
 */
export const carriedTo = (worktree: string, from: string, to: string) =>
  Effect.gen(function* () {
    const [took = null] = yield* commitsOf(worktree, [`${FROM_WORKER}${from}`])
    if (took !== null && from !== to) yield* git(worktree, 'update-ref', `${FROM_WORKER}${to}`, took)
  }).pipe(Effect.ignore)

/**
 * The worker's commits since what the workspace last took of it (`took`), made again on the home's branch, where that branch
 * holds what it took on a history of its own, as a branch made again after a squash-merge (`carriedTo`) or credited does:
 * the commit they make, `unchanged` where there are none, `refused` where one doesn't go on cleanly. Where nothing says
 * what it took, only where the branch's files were the worker's at some commit, and its commits since make the worker's
 * files exactly. Null where neither holds: the workspace's own work isn't the worker's.
 */
const madeAgainHere = (
  worktree: string,
  took: string | null,
  at: string,
  here: string,
  tips: ReadonlyArray<string>,
): Effect.Effect<string | null, GitFailed> =>
  Effect.gen(function* () {
    const on = (commit: string, tip: string) =>
      Effect.map(gitOutcome(worktree, 'merge-base', '--is-ancestor', commit, tip), ({ code }) => code === 0)
    if (took !== null && (yield* on(took, at)) && !(yield* on(took, here))) {
      // Along its first parents: a merge it made there, of the default branch say, goes as what it brought.
      const since = (yield* git(worktree, 'rev-list', '--reverse', '--first-parent', `${took}..${at}`))
        .split('\n')
        .filter((commit) => commit !== '')
      const made = yield* madeAgainOn(worktree, here, since)
      return made === null ? 'refused' : made === here ? 'unchanged' : made
    }
    const same = yield* sameWorkOn(worktree, here, at, tips)
    if (same === null) return null
    const made = yield* madeAgainOn(worktree, here, same.after)
    if (made === null || !(yield* sameTree(worktree, made, at))) return null
    return made === here ? 'unchanged' : made
  })

/**
 * The workspace's worktree moved to what its worker sent: its commits fetched from the bundle it sent (or there already), then
 * its branch and files set there. What the workspace's copy had of its own that the worker's didn't (commits only here, what is
 * staged here, and what its files have, tracked or not) is kept under `refs/althar/left/` first, never lost; where it can't
 * be kept, nothing moves. Where the workspace's branch holds the worker's work already on a history of its own, as the branch
 * for a pull request after a squash-merge holds it (`rebranch`), the branch stays on it and takes only the worker's commits
 * since, made again there (`madeAgainHere`): never back onto the history it left. Where those don't go on cleanly, nothing
 * moves, and it says so. Nothing is published by it: the branch goes up from the workspace's copy, as a task's that works here
 * does. Where the copy moved, from where to where; null where it stayed.
 */
const takenIn = (folder: TaskFolder, sent: { readonly commit: string; readonly bundle: string | null }) =>
  Effect.gen(function* () {
    const into = `${FROM_WORKER}${folder.branch}`
    // What the workspace last took of the worker for this branch, before this send moves it.
    const [took = null] = yield* commitsOf(folder.worktree, [into])
    if (sent.bundle === null) yield* git(folder.worktree, 'update-ref', into, sent.commit)
    else
      yield* git(folder.worktree, 'fetch', '--quiet', '--no-tags', '--no-write-fetch-head', sent.bundle, `+HEAD:${into}`).pipe(
        Effect.ensuring(cleanUp(dirname(sent.bundle), 'the bundle a worker sent')),
      )
    // What the workspace took counts as taken once its branch has moved to it: where anything after the fetch fails, the send is
    // taken in again next time from where the workspace was, and what it sent is kept by its own ref meanwhile.
    return yield* Effect.gen(function* () {
      const [at = null, here = null, ...tips] = yield* commitsOf(folder.worktree, [
        into,
        'HEAD',
        `refs/heads/${folder.base}`,
        `refs/remotes/origin/${folder.base}`,
      ])
      if (at !== sent.commit) return yield* new GitFailed({ args: ['fetch'], cwd: folder.worktree, stderr: 'what it sent wasn’t its head' })
      if (here === at) return null
      let to = at
      let behind = here === null ? true : (yield* gitOutcome(folder.worktree, 'merge-base', '--is-ancestor', here, at)).code === 0
      if (!behind && here !== null) {
        const made = yield* madeAgainHere(
          folder.worktree,
          took,
          at,
          here,
          tips.filter((tip) => tip !== null),
        )
        if (made === 'unchanged') return null
        if (made === 'refused')
          return yield* new GitFailed({
            args: ['merge-tree'],
            cwd: folder.worktree,
            stderr: 'conflict',
            reason: 'its newer commits don’t go cleanly onto the branch here, so the branch stayed where it was.',
          })
        if (made !== null) {
          to = made
          behind = true
        }
      }
      const kept = yield* keptFiles(folder.worktree).pipe(
        Effect.mapError(
          (failed) =>
            new GitFailed({
              args: failed.args,
              cwd: failed.cwd,
              stderr: failed.stderr,
              reason: `what this computer’s copy has that isn’t committed couldn’t be kept, so it wasn’t moved (${failed.stderr.trim() || 'git failed'}).`,
            }),
        ),
      )
      if (kept.staged !== null) yield* git(folder.worktree, 'update-ref', `${LEFT_HERE}${folder.branch}/staged`, kept.staged)
      if (kept.files !== null) yield* git(folder.worktree, 'update-ref', `${LEFT_HERE}${folder.branch}/files`, kept.files)
      if (!behind && here !== null) yield* git(folder.worktree, 'update-ref', `${LEFT_HERE}${folder.branch}/commits`, here)
      yield* git(folder.worktree, 'reset', '--hard', '--quiet', to)
      return { from: here, to } satisfies Brought
    }).pipe(
      Effect.tapError(() =>
        Effect.gen(function* () {
          yield* git(folder.worktree, 'update-ref', `${LEFT_HERE}${folder.branch}/sent`, sent.commit)
          yield* git(folder.worktree, 'update-ref', ...(took === null ? ['-d', into] : [into, took]))
        }).pipe(Effect.ignore),
      ),
    )
  })

/** One send of a task's work back at a time: two would fetch and move the same worktree at once. */
const sending = makeKeyedLock()

/**
 * A task's work on its worker sent from there and taken into the workspace's worktree: null where it came, or the task works
 * here; else why not, said on its card until one comes (`pushFailedOf`). One at a time for a task, whoever asks. `brought`
 * is told, by folder, where each copy it moved is now.
 */
export const fromWorker = (taskId: string, brought?: Map<string, Brought>) =>
  sending.withLock(
    taskId,
    Effect.gen(function* () {
      const workerId = yield* taskWorker(taskId)
      if (workerId === null) return null
      const workers = (yield* RuntimeConfig).workers
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      const folders = yield* sql<TaskFolder>`
      SELECT w.id, w.path AS worktree, w.branch, w.project_id, coalesce(w.toward, b.default_base_ref, w.base_ref) AS base,
        w.base_commit
      FROM folders w
      JOIN repository_bindings b ON b.id = w.binding_id
      WHERE w.task_id = ${taskId} AND w.device_id = ${instance.deviceId} AND w.access = 'write' AND w.state <> 'cleaned'
      ORDER BY b.created_at, b.rowid`
      const said = (projectId: string, why: NotInWorkspace['why'], words = '') =>
        Effect.gen(function* () {
          const refused = new NotInWorkspace({
            taskId,
            name: workerCalled(workers, projectId, workerId),
            why,
            ...(words === '' ? {} : { said: words }),
          })
          const was = failed.get(taskId)
          failed.set(taskId, refused)
          if (why !== 'kept') away.delete(taskId)
          else if (!away.has(taskId)) away.set(taskId, new Date(yield* Clock.currentTimeMillis).toISOString())
          // Its card says why, beside Try again, from now: worked out again where it says something new.
          if (was?.why !== refused.why || was.said !== refused.said) yield* Effect.ignore(touchCard(taskId))
          return refused
        })
      for (const folder of folders) {
        if (workers?.pushFrom === undefined) return yield* said(folder.projectId, 'old')
        const sent = yield* Effect.result(
          workers.pushFrom({ workerId, projectId: folder.projectId, worktree: folder.worktree, known: yield* knownIn(folder) }),
        )
        if (sent._tag === 'Failure')
          return yield* said(
            folder.projectId,
            sent.failure.why === 'away' ? 'kept' : sent.failure.why === 'refused' ? 'push' : sent.failure.why,
            sent.failure.said,
          )
        if (sent.success === 'here') continue
        const taken = yield* Effect.result(takenIn(folder, sent.success))
        if (taken._tag === 'Failure')
          return yield* said(
            folder.projectId,
            'push',
            `It came from there, but this computer couldn’t take it in: ${taken.failure.reason ?? taken.failure.stderr}`,
          )
        if (taken.success !== null) brought?.set(folder.id, taken.success)
      }
      // Come back: what its card said of the last send that didn't is past.
      away.delete(taskId)
      if (failed.delete(taskId)) yield* Effect.ignore(touchCard(taskId))
      return null
    }),
  )

/** Refused where a task's worker couldn't send its work (`fromWorker`): nothing goes out of the workspace's copy behind it. */
export const backFirst = (taskId: string) =>
  Effect.flatMap(fromWorker(taskId), (refused) => (refused === null ? Effect.void : Effect.fail(refused)))

/**
 * A worker's push refused for how it reached the host, not for what it pushed: its network, or, with nothing lent, its own
 * sign-in there. The workspace's git, which reaches it as the person's own, pushes the same commits instead.
 */
const unreachedFrom = (failed: GitFailed, lent: boolean) => {
  const why = pushFailureOf(failed)?.why
  if (why === 'unreachable' || /host key verification failed/i.test(failed.stderr)) return true
  return !lent && (why === 'denied' || why === 'forbidden' || /repository not found|returned error: 404/i.test(failed.stderr))
}

/**
 * Pushes a task's branch to its code host from the computer that owns its work (ADR-103): from its folder on its worker,
 * where the worker keeps one, with the sign-in the workspace lends (the connection's, or the workspace git's own), the commit brought
 * there first where the workspace made it; with nothing to lend, as the worker's own git signs in there. Else, from the workspace's
 * copy, as `pushTo` does: where the worker keeps no folder, can't be reached, or can't reach the host. The workspace's copy has
 * all of the work by now (`backFirst`), so what goes up from here is the same commits. Refused there for what it pushed, it
 * fails as git's push here would, with git's words.
 */
export const pushTaskTo = (
  taskId: string,
  cwd: string,
  target: { readonly url: string; readonly header: string | null },
  branch: string,
  commit = 'HEAD',
  lease?: string,
  onto = branch,
) =>
  Effect.gen(function* () {
    const here = pushTo(cwd, target, branch, commit, lease, onto)
    const push = (yield* RuntimeConfig).workers?.pushBranch
    const workerId = yield* taskWorker(taskId).pipe(Effect.orElseSucceed(() => null))
    if (push === undefined || workerId === null || !validRemoteUrl(target.url)) return yield* here
    const sql = yield* SqlClient.SqlClient
    const [task] = yield* sql<{ projectId: string }>`SELECT project_id FROM tasks WHERE id = ${taskId}`.pipe(Effect.orDie)
    if (task === undefined) return yield* here
    // Lent for this push alone, never kept there.
    const lent = target.header ?? (yield* gitSignInFor(cwd, target.url))
    const resolved = yield* git(cwd, 'rev-parse', '--verify', `${commit}^{commit}`)
    const went = yield* Effect.result(
      push({
        workerId,
        projectId: task.projectId,
        worktree: cwd,
        url: target.url,
        ...(lent === null ? {} : { header: lent }),
        commit: resolved,
        branch: onto,
        ...(lease === undefined ? {} : { lease }),
      }),
    )
    if (went._tag === 'Success') {
      if (went.success === 'here') return yield* here
      // Pushed by URL from there: Althar keeps its own ref of what it pushed, here, as `pushTo` does.
      return yield* Effect.ignore(git(cwd, 'update-ref', `${PUSHED}${branch}`, resolved))
    }
    if (went.failure.why === 'refused') {
      const failed = new GitFailed({ args: ['push', target.url, `${resolved}:refs/heads/${onto}`], cwd, stderr: went.failure.said })
      if (!unreachedFrom(failed, lent !== null)) return yield* failed
    }
    yield* Effect.logWarning('A task’s branch goes up from the workspace: its worker couldn’t push it', went.failure.said)
    return yield* here
  })
