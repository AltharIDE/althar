import { randomUUID } from 'node:crypto'
import { existsSync } from 'node:fs'
import { type Account, ChangeRequest, type CodeHost, ConnectorFailed, type Product, type Repository } from '@althar/connectors'
import { type ActorId, type ChangeTarget, Ids, type ProjectId, newId } from '@althar/domain'
import type { CommandIdReused, Ledger, RevisionConflict, RowNotFound } from '@althar/persistence-sqlite'
import { Cause, Clock, Effect, Option, Schema } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient, type SqlError } from 'effect/sql'
import { findBasesAgain } from '../../workspace/worktrees/baseAgain'
import { withFolder } from '../../workspace/worktrees/bringBack'
import { holdingCheckoutsOf, leftIn } from '../../workspace/worktrees/local'
import { offScratch, touchCard } from '../../store/threads/cards'
import { withContributorGit } from './changeHost'
import { broughtIn, madeAside, makeBranchMoves, pickOnto, settledByHand } from './branchMoves'
import { onItsBranch } from './itsBranch'
import {
  type AttachInput,
  type Attached,
  type Host,
  type IssueLinkRow,
  type LinkRow,
  type LookAgain,
  type PublishInput,
  type PublishRow,
  type Published,
  type PublishedOne,
  type Snapshot,
  type Store,
  type Unshipped,
  filesWord,
  samePath,
  severalFailed,
  snapshotOf,
  sourceOf,
  type PushingTo,
  othersBuildOn,
} from './changeRecords'
import { type Connections, NotConnected } from '../../connections/connections'
import { conventionsAt, ruleOf, titleFor } from '../../policy/conventions'
import { committerIdentity } from '../../kit/git/commitIdentity'
import { forHost } from '../../connections/codeHosts/credit'
import { envelope } from '../../store/records/envelope'
import { type Carried, saidOf } from '../../kit/errors/errorCodes'
import { type ChangeClosed, FollowUps, type Owed } from '../../store/records/followUps'
import {
  AttachRefused,
  BranchNotFound,
  type ChangedSinceSeen,
  type GitFailed,
  type NoRoom,
  NoChangeToOpen,
  NotFound,
  type OutwardUncertain,
  PushRefused,
  type SessionFailed,
  type SessionRunning,
  ShipRefused,
  type TaskRefused,
  type UnknownAgent,
} from '../../kit/errors/errors'
import { evidencePaths } from '../../store/artifacts/evidence'
import { type Answers, answersOf, followUpBody, followUpWords } from './followUpWords'
import { baseBranch, forkOf, fromParent, tellOf, workRemotes } from '../../kit/git/forks'
import {
  branchExists,
  commitOf,
  commitsAhead,
  fetchInto,
  fetchedInto,
  git,
  gitOutcomeWith,
  gitWith,
  gitOutcome,
  currentBranch,
  IN_TARGET,
  LEFT_OUT,
  inBranchOrItsRemote,
  isUnder,
  madeByAlthar,
  namedRemotes,
  onHead,
  patchIdsOf,
  remoteTip,
  uncommittedFiles,
  namesOf,
} from '../../kit/git/git'
import { commitsInSubmodules, uncommittedInSubmodules } from '../../kit/git/submodules'
import { there } from '../../kit/git/standsOn'
import type { Instance, InstanceInfo } from '../../store/instance/instance'
import { outward } from '../../store/records/outward'
import { Policies, linksIssues } from '../../policy/policies'
import { branchName, hasBranch, startCommitOf, towardIn } from '../../workspace/projects/projects'
import { type PullRequestIssue, commitsWord, nameOf, sameDescription, withIssues } from '../../connections/codeHosts/pullRequestWords'
import { pushDetailOf, pushFailureOf } from '../../store/words/pushFailure'
import { refreshRemotes } from '../../connections/codeHosts/recordedRemotes'
import { keepSnapshot, snapshotColumns } from '../../store/records/linkSnapshots'
import { change, fact, timestamp } from '../../store/records/records'
import { guardPush } from '../../policy/rules/repositoryGuard'
import { indexTask } from '../../store/threads/searchRows'
import type { Sessions } from '../../sessions/sessions'
import { ShipBranchMove } from '../../store/plans/shipBranchMove'
import { startOf } from '../../workspace/projects/startsFrom'
import { TITLE_LENGTH } from '../../store/threads/taskTitle'
import { addItem } from '../../store/threads/threads'
import { ToolRefused } from '../../kit/errors/toolErrors'
import { whileItGoes } from '../../workspace/launches/settingUp'
import { tearDown } from '../../workspace/launches/teardowns'
import { midwayOf, overwrittenBy } from '../../workspace/worktrees/checkouts'
import { removeWorktree } from '../../workspace/worktrees/removal'
import { pushTaskTo } from '../../workspace/workers/workerPush'

export interface ChangePublishingDependencies {
  readonly acceptedHead: (taskId: string, path: string, pinned: string) => Effect.Effect<string, ChangedSinceSeen, never>
  readonly agentNames: string[]
  readonly bodyFor: (
    threadId: string,
    issue: ReadonlyArray<PullRequestIssue>,
    repository: { readonly slug: string; readonly template: string | null },
    since?: string | null,
    review?: { readonly seal: string | null; readonly details: string | null; readonly note?: string | null } | null,
    fallback?: { readonly text: string; readonly answers: boolean } | null,
  ) => Effect.Effect<string, SqlError.SqlError, SqlClient.SqlClient>
  readonly branchRepositoryOf: (
    taskId: string,
    host: CodeHost,
    repository: Repository,
    path: string,
    pull: { readonly number: number; readonly source: string; readonly head?: ReadonlyArray<string> | null | undefined },
  ) => Effect.Effect<Repository, ConnectorFailed | PushRefused, never>
  readonly connections: Connections['Service']
  readonly credited: (
    taskId: string,
    cwd: string,
    branch: string,
    head: string,
    known: ReadonlyArray<string | null>,
  ) => Effect.Effect<{ head: string; settle: Effect.Effect<void> }, SqlError.SqlError | GitFailed, SqlClient.SqlClient>
  readonly current: (
    taskId: string,
    url?: string,
  ) => Effect.Effect<
    {
      readonly link: LinkRow
      readonly snapshot: Snapshot
      readonly host: CodeHost
      readonly repository: Repository
      readonly account: Account
    },
    unknown,
    SqlClient.SqlClient
  >
  readonly decodeSnapshot: (input: unknown) => Effect.Effect<Snapshot, Schema.SchemaError>
  readonly editOnHost: (
    link: LinkRow,
    on: { readonly snapshot: Snapshot; readonly host: CodeHost; readonly repository: Repository; readonly now: ChangeRequest },
    edit: { readonly title?: string; readonly body?: string },
  ) => Effect.Effect<
    ChangeRequest,
    ConnectorFailed | SqlError.SqlError | Schema.SchemaError | RowNotFound | RevisionConflict | OutwardUncertain,
    SqlClient.SqlClient | Instance | Ledger | SecureRandom.SecureRandom
  >
  readonly follow: (
    taskId: string,
    event: 'opened' | 'merged',
    change: Parameters<typeof nameOf>[0] & { readonly url: string },
  ) => Effect.Effect<void>
  readonly holdBeforePush: (taskId: string) => Effect.Effect<void, unknown, Store>
  readonly notOntoTheirs: (taskId: string, to: PushingTo) => Effect.Effect<void, unknown, Store>
  readonly hostOfRemotes: (remotes: ReadonlyArray<string>) => Effect.Effect<Host | null, never, Store>
  readonly instance: InstanceInfo
  readonly issueKeyOf: (taskId: string) => Effect.Effect<string | null, SqlError.SqlError, SqlClient.SqlClient>
  readonly lastSetBody: (link: LinkRow, url: string) => Effect.Effect<string | null, SqlError.SqlError, SqlClient.SqlClient>
  readonly linksOf: (taskId: string) => Effect.Effect<readonly LinkRow[], SqlError.SqlError, SqlClient.SqlClient>
  readonly news: (taskId: string) => Effect.Effect<undefined>
  readonly refusal: (taskId: string, remote: string, failed: GitFailed, host?: string) => Effect.Effect<never, PushRefused>
  /** Takes the task's open pull requests out of their merge queue before Ship pushes to their branch (`ChangeHost.outOfQueue`). */
  readonly outOfQueue: (taskId: string, only?: { readonly folderId?: string; readonly url?: string }) => Effect.Effect<void, unknown, Store>
  readonly reviewFor: (input: {
    readonly runId: string
    readonly folderId: string
    readonly cwd: string
    readonly end: string
    /** The host draws the seal: a description's `<picture>` with a source for the dark theme. */
    readonly seal: boolean
  }) => Effect.Effect<
    { seal: null; details: null; note: string } | { seal: string | null; details: string; note: string | null } | null,
    never,
    SqlClient.SqlClient
  >
  readonly sentTo: (projectId: string, url: string) => Effect.Effect<string | null, SqlError.SqlError, SqlClient.SqlClient>
  readonly sessions: Sessions['Service']
  readonly signInLostAt: (remotes: ReadonlyArray<string>) => Effect.Effect<string | null, never, Store>
  readonly tellLead: (
    link: LinkRow,
    parts: ReadonlyArray<string>,
    wake?: boolean,
    how?: 'turn' | 'note',
  ) => Effect.Effect<
    boolean,
    | UnknownAgent
    | GitFailed
    | NoRoom
    | NotFound
    | SessionRunning
    | SessionFailed
    | TaskRefused
    | SqlError.SqlError
    | Schema.SchemaError
    | CommandIdReused
    | RowNotFound
    | RevisionConflict,
    SqlClient.SqlClient | Instance | Ledger | SecureRandom.SecureRandom
  >
  readonly tipBeforePush: (
    taskId: string,
    snapshot: Snapshot,
    path: string,
    target: { readonly url: string; readonly header: string | null },
    onto: string,
    destination: { readonly host: CodeHost; readonly repository: Repository; readonly own: Repository },
  ) => Effect.Effect<string | null, ChangedSinceSeen | ConnectorFailed | PushRefused>
  readonly unfollowed: (id: string) => Effect.Effect<void, unknown, Store>
  readonly unshippedOf: (taskId: string, kept?: boolean) => Effect.Effect<Unshipped[], unknown, Store>
  readonly wakeNow: (taskId: string | null) => void
}

export const makeChangePublishing = (dependencies: ChangePublishingDependencies) => {
  const {
    acceptedHead,
    agentNames,
    bodyFor,
    connections,
    credited,
    current,
    decodeSnapshot,
    follow,
    hostOfRemotes,
    instance,
    linksOf,
    news,
    reviewFor,
    sessions,
    signInLostAt,
  } = dependencies

  /** Has a pull request it opened asked about at once; a run's own, once the run says it opened. */
  const asksAbout = (input: PublishInput) => (input.upTo === undefined ? dependencies.wakeNow(input.taskId) : input.upTo.opened())

  /** A crash can leave the live worktree on a branch made before its database transaction committed. */
  const recoverShipBranches = (input: PublishInput) =>
    Effect.gen(function* () {
      if (input.heads === undefined) return
      const sql = yield* SqlClient.SqlClient
      const [stored] = yield* sql<{
        rebranching: string | null
      }>`SELECT json_extract(parameters, '$.ships.rebranching') AS rebranching FROM runs WHERE id = ${input.runId}`
      if (stored?.rebranching == null) return
      const intents = yield* Schema.decodeUnknownEffect(Schema.fromJsonString(Schema.Record(Schema.String, ShipBranchMove)))(
        stored.rebranching,
      )
      for (const [id, intent] of Object.entries(intents)) {
        const [folder] = yield* sql<{
          path: string
          branch: string
        }>`SELECT path, branch FROM folders WHERE id = ${id} AND task_id = ${input.taskId}`
        if (folder === undefined) continue
        const on = yield* git(folder.path, 'symbolic-ref', '--short', 'HEAD')
        if (folder.branch === intent.fromBranch) {
          let recoveryBranch = intent.recoveryBranch
          const carried = intent.carry ?? []
          const lastCarried = carried.at(-1)
          if (lastCarried !== undefined) {
            if (
              recoveryBranch === undefined ||
              (yield* gitOutcome(folder.path, 'merge-base', '--is-ancestor', lastCarried, recoveryBranch)).code !== 0
            ) {
              // An older replacement intent may name a branch whose checkout never happened. Find the existing complete
              // source before creating that destination; otherwise failure could "restore" the partial branch just made.
              const complete = (yield* git(
                folder.path,
                'for-each-ref',
                '--format=%(refname:short)',
                `--contains=${lastCarried}`,
                'refs/heads',
              ))
                .split('\n')
                .filter((branch) => branch !== '' && branch !== intent.fromBranch)
              recoveryBranch = complete.includes(on) ? on : complete[0]
            }
            if (recoveryBranch === undefined) return yield* new NoChangeToOpen({ taskId: input.taskId, why: 'working' })
            yield* sql`UPDATE runs SET parameters = json_set(parameters, ${`$.ships.rebranching."${id}".recoveryBranch`}, ${recoveryBranch}), revision = revision + 1 WHERE id = ${input.runId}`
          }
          // Nothing uncommitted, conflicted or deliberately moved elsewhere is discarded to return to the source branch.
          if ((on !== intent.branch && on !== intent.fromBranch && on !== recoveryBranch) || (yield* leftIn(id, folder.path)).length > 0)
            return yield* new NoChangeToOpen({ taskId: input.taskId, why: 'working' })
          for (const under of ['CHERRY_PICK_HEAD', 'MERGE_HEAD', 'REVERT_HEAD'])
            if ((yield* gitOutcome(folder.path, 'rev-parse', '--verify', '-q', under)).code === 0)
              return yield* new NoChangeToOpen({ taskId: input.taskId, why: 'working' })
          if ((yield* gitOutcome(folder.path, 'rev-parse', '--verify', `refs/heads/${intent.branch}`)).code === 0) {
            // Older journals did not save the new base. The creation entry is exact, unlike a common ancestor that
            // might include the host's squash or unrelated main commits. Without proof, keep the current work in place.
            const creation =
              intent.onto === undefined
                ? (yield* git(folder.path, 'reflog', 'show', '--format=%H%x00%gs', intent.branch)).split('\n').at(-1)
                : undefined
            const onto =
              intent.onto ?? (creation?.slice(41).startsWith('branch: Created from ') === true ? creation.slice(0, 40) : undefined)
            if (
              onto === undefined ||
              (yield* gitOutcome(folder.path, 'merge-base', '--is-ancestor', onto, intent.branch)).code !== 0 ||
              (yield* git(folder.path, 'rev-list', '--merges', `${onto}..${intent.branch}`)) !== ''
            )
              return yield* new NoChangeToOpen({ taskId: input.taskId, why: 'working' })
            const copied = (yield* git(folder.path, 'rev-list', '--reverse', `${onto}..${intent.branch}`))
              .split('\n')
              .filter((line) => line !== '')
            const last = carried.at(-1) ?? intent.fromHead
            const patches = yield* patchIdsOf(folder.path, [...(intent.copies ?? [last]), ...copied])
            let more: ReadonlyArray<string>
            if (intent.copies !== undefined) {
              const expected = intent.copies.filter((commit) => patches.has(commit))
              const later: string[] = []
              let at = 0
              for (const commit of copied) {
                if (at < expected.length && patches.get(commit) === patches.get(expected[at]!)) at += 1
                else later.push(commit)
              }
              more = later
            } else if ((yield* gitOutcome(folder.path, 'merge-base', '--is-ancestor', last, intent.branch)).code === 0)
              more = (yield* git(folder.path, 'rev-list', '--reverse', `${last}..${intent.branch}`))
                .split('\n')
                .filter((line) => line !== '')
            else {
              // Legacy journals can locate the copied source tip, then retain every following commit in order. A later
              // reapplication of an old patch is still work: set subtraction by patch identity would silently drop it.
              const boundary = patches.get(last)
              const at = boundary === undefined ? -1 : copied.findIndex((commit) => patches.get(commit) === boundary)
              if (at < 0) return yield* new NoChangeToOpen({ taskId: input.taskId, why: 'working' })
              more = copied.slice(at + 1)
            }
            // Persist before checkout: another interruption must not strand work solely on an abandoned recovery ref.
            yield* sql`UPDATE runs SET parameters = json_set(parameters, ${`$.ships.rebranching."${id}"`}, json(${JSON.stringify({ ...intent, onto, recoveryBranch: more.length > 0 ? intent.branch : recoveryBranch, carry: [...new Set([...carried, ...more])] })})), revision = revision + 1 WHERE id = ${input.runId}`
          }
          if (on !== intent.fromBranch) yield* git(folder.path, 'checkout', '-q', intent.fromBranch)
          // Retain the journal until the replacement branch and its accepted endpoint commit together below.
          continue
        }
        yield* sql`UPDATE runs SET parameters = json_remove(parameters, ${`$.ships.rebranching."${id}"`}), revision = revision + 1 WHERE id = ${input.runId}`
      }
    })

  const publish = (input: PublishInput): Effect.Effect<Published, unknown, Store> =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* recoverShipBranches(input)
      yield* takeUpIn(input.taskId)
      // A base a history rewrite pruned is found again before anything counts from it: Open pull request and Try again too.
      yield* findBasesAgain({ deviceId: instance.deviceId, taskId: input.taskId }, instance.systemId)
      // Its repositories' remotes as their clones have them now: one added since the repository was, too.
      yield* refreshRemotes(instance.deviceId, { taskId: input.taskId })
      // What the person's turns committed since the run ended waits for Ship, the one under way included.
      if (input.ships !== true) yield* dependencies.holdBeforePush(input.taskId)
      const folders = yield* sql<PublishRow & { readonly state: string }>`
            SELECT k.title, b.display_name AS name, b.slug, t.id AS thread_id, w.id AS folder_id, w.path, w.branch, w.base_commit, w.base_ref, b.id AS binding_id,
              w.branched_at IS NOT NULL AS branched, b.remote_fingerprints AS remotes, coalesce(w.toward, b.default_base_ref) AS default_base, b.change_target,
              w.toward, w.held_at, w.state
            FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
            JOIN folders w ON w.task_id = k.id AND w.device_id = ${instance.deviceId} AND w.access = 'write'
            JOIN repository_bindings b ON b.id = w.binding_id
            WHERE k.id = ${input.taskId} ORDER BY b.created_at, b.rowid`
      if (folders.length === 0) return yield* new NotFound({ kind: 'task', id: input.taskId })
      // One whose folder was switched to another change's branch is where that one is: it has nothing to send of its own.
      const tasks = folders.filter((folder) => folder.state === 'ready')
      if (tasks.length === 0) return yield* new NoChangeToOpen({ taskId: input.taskId, why: 'nothing' })
      // Held for Ship, a worktree goes up only with Ship, after its review: nothing else publishes past the person's commits.
      // A change stacked on one held is held too, where it carries what waits there.
      if (input.ships !== true)
        for (const task of tasks)
          if (task.heldAt !== null || (yield* heldBelow(input.taskId, { id: task.folderId, path: task.path })) !== null)
            return yield* new ShipRefused({ taskId: input.taskId, why: 'held' })
      const [bound] = yield* sql<{ n: number }>`
            SELECT count(*) AS n FROM repository_bindings WHERE project_id = ${input.projectId} AND detached_at IS NULL`
      // Its next pull request goes only where the last one merged or closed with commits after it; the rest stand as they are.
      const after = input.again === true ? yield* dependencies.unshippedOf(input.taskId) : []
      if (input.again === true && after.length === 0) return yield* new NoChangeToOpen({ taskId: input.taskId, why: 'nothing' })
      // Each repository on its own: one whose host isn't connected is said once the rest are done, for the person to connect and try again.
      const done: Array<PublishedOne> = []
      let unconnected: NotConnected | undefined
      for (const task of tasks) {
        if (input.only !== undefined && !input.only.includes(task.folderId)) continue
        if (input.heads !== undefined && input.heads[task.folderId] === undefined) continue
        const next = after.find((one) => one.folderId === task.folderId)
        if (input.again === true && next === undefined) continue
        const one = yield* Effect.exit(publishOne(input, task, { several: tasks.length > 1, ofSeveral: (bound?.n ?? 0) > 1 }, next))
        if (one._tag === 'Success') done.push({ ...one.value, repository: task.name })
        else {
          const error = Cause.findErrorOption(one.cause)
          if (Option.isSome(error) && error.value instanceof NotConnected) unconnected ??= error.value
          // A host's no to one of several, after others opened theirs: which repository it was, and where the rest are.
          else if (Option.isSome(error) && error.value instanceof ConnectorFailed && tasks.length > 1)
            return yield* severalFailed(task.name, error.value, done)
          else return yield* Effect.failCause(one.cause)
        }
      }
      if (unconnected !== undefined) return yield* unconnected
      // A chat on Scratch with a pull request now moves to the board.
      if (done.length > 0) yield* offScratch(input.taskId)
      return done
    })

  /** The commit a repository's branch was on as publishing it began, whatever its folder is on. */
  const headOf = (task: PublishRow) =>
    task.head === undefined ? commitOf(task.path, `refs/heads/${task.branch}`) : Effect.succeed(task.head)

  /** The commit a repository goes up to: Ship's accepted one, or its step's, else its branch's. */
  const endOf = (task: PublishRow) => (task.acceptedHead === undefined ? headOf(task) : Effect.succeed(task.acceptedHead))

  /** The name a repository's next pull request's branch takes: the task's first branch's, with `-2` (`-3` and on), the first free here and on the host. */
  const nextBranch = (task: PublishRow, pushTarget: { readonly url: string; readonly header: string | null }) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [first] = yield* sql<{ branch: string; n: number }>`
            SELECT (SELECT branch FROM repository_changes WHERE folder_id = ${task.folderId} ORDER BY created_at, rowid LIMIT 1) AS branch,
              (SELECT count(DISTINCT branch) FROM repository_changes WHERE folder_id = ${task.folderId}) AS n`
      const named = first?.branch ?? task.branch
      for (let n = Math.max(2, (first?.n ?? 1) + 1); ; n += 1) {
        const candidate = `${named}-${n}`
        if (!(yield* branchExists(task.path, candidate)) && (yield* remoteTip(task.path, pushTarget, candidate)) === null) return candidate
      }
    })

  /**
   * The environment a commit Althar makes is written with: the person, as their own git commits, or Althar for a role
   * git would write as no one or a test (kit/git/commitIdentity.ts), which is said in the task's thread, naming the key, the
   * value and the file it came from.
   */
  const committerIn = (path: string, to?: Pick<ChangeRow, 'projectId' | 'threadId'>) =>
    Effect.gen(function* () {
      const { as, warning } = yield* committerIdentity(path)
      if (warning !== null && to !== undefined && to.threadId !== null)
        yield* addItem({ projectId: to.projectId, threadId: to.threadId }, 'notice', {
          source: 'runtime',
          severity: 'warning',
          title: warning,
          description: null,
        })
      return as
    })

  const { moveOnto, onItsBranches, stillMoving, takeUpAtStart, takeUpIn } = makeBranchMoves(instance)

  /**
   * Moves a repository's worktree onto a new branch for its next pull
   * request, the last one merged or closed with commits after it
   * (ADR-034). After a merge, the branch starts from the default branch as
   * the host has it now, and takes the commits after the merged head,
   * cherry-picked, merges left out; where the lead merged that default
   * branch in since, with what merged, it is the task's branch as it is.
   * After a pull request closed unmerged, nothing of it is in, so it is
   * the task's branch as it is. The merged or closed branch isn't touched,
   * here or on the host. What the lead changed and didn't commit would go
   * with neither, so it refuses; and where the commits conflict with the
   * default branch, or a merge left out settled something by hand, the
   * worktree stays as it is, and it says which files. Where the person left out commits after it, the new
   * branch never has them: it starts from the default branch after a
   * merge, else from that pull request's head, and takes only the commits
   * after where they left them out, cherry-picked.
   */
  const rebranch = (
    projectId: ProjectId,
    taskId: string,
    task: PublishRow,
    /** After its last pull request, or, where it has had none, what the person left out of its first. */
    next: Unshipped,
    /** Where the branch goes: the fork, for a pull request from one. */
    pushTarget: { readonly url: string; readonly header: string | null },
    /** Where the pull request opens, whose default branch it starts from: the repository a fork came from, for one into it. */
    baseTarget: { readonly url: string; readonly header: string | null },
    target: string,
    runId: string,
    /** The attempt whose step's commits go, not a Ship's: what became of them is kept with it. */
    stepAttempt?: string,
  ) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      let accepted = task.acceptedHead
      const source = yield* headOf(task)
      const [saved] = yield* sql<{ intent: string | null }>`
            SELECT json_extract(parameters, ${`$.ships.rebranching."${task.folderId}"`}) AS intent FROM runs WHERE id = ${runId}`
      const recovery =
        saved?.intent == null ? undefined : yield* Schema.decodeUnknownEffect(Schema.fromJsonString(ShipBranchMove))(saved.intent)
      const carry = recovery?.carry ?? []
      // Carried work that conflicts with a newer base keeps the task on the complete interrupted branch: its later work must
      // remain visible while the person settles that; retaining a ref alone is not enough.
      const keptWhole = Effect.gen(function* () {
        const back = recovery !== undefined && carry.length > 0 ? (recovery.recoveryBranch ?? recovery.branch) : task.branch
        if (back === task.branch) return
        yield* git(task.path, 'checkout', '-q', back)
        yield* sql`UPDATE runs SET parameters = json_set(parameters, ${`$.ships.rebranching."${task.folderId}"`}, json(${JSON.stringify({ fromBranch: recovery!.fromBranch, fromHead: recovery!.fromHead, branch: back, recoveryBranch: back, carry })})), revision = revision + 1 WHERE id = ${runId}`
      })
      // What the person left out goes in none: a branch that has it isn't the one, nor is the task's branch as it is.
      const leftOut = next.head !== next.shipped
      // Made for it already, by a try that didn't open it, the branch is the one.
      if (next.moved && !leftOut) return task
      const changed = (yield* git(task.path, '-c', 'core.quotePath=false', 'diff', '--name-only', 'HEAD'))
        .split('\n')
        .filter((file) => file !== '')
      if (changed.length > 0) return yield* new NoChangeToOpen({ taskId, why: 'uncommitted', detail: filesWord(changed), files: changed })
      const fresh = yield* nextBranch(task, pushTarget)
      let base = task.baseCommit
      // Where the new branch starts, the commits after `head` cherry-picked onto it; null where it is the task's branch as it is.
      let start: string | null = leftOut ? next.shipped : null
      if (next.change?.state === 'merged') {
        // The default branch as its host has it now, with what merged: as this Mac last saw it, it may not have that yet.
        // Where it can't be fetched, git's own words say why.
        const tip = yield* fetchedInto(task.path, baseTarget, target, `refs/althar/base/${target}`)
        const brought = leftOut ? null : yield* broughtIn(task.path, source, tip, next.shipped)
        base = brought ?? tip
        start = brought === null ? tip : null
      }
      // What the default branch has already goes on nothing: a merge of an older one brings some.
      const commits = (through: string, after: string) =>
        Effect.map(git(task.path, 'rev-list', '--reverse', '--no-merges', `${after}..${through}`, `^${start ?? after}`), (listed) =>
          listed.split('\n').filter((line) => line !== ''),
        )
      // What a merge left out settled by hand would be left behind without a word: the lead merges the default branch in first.
      const settled = start === null ? null : yield* settledByHand(task.path, [`${next.head}..${source}`, `^${start}`])
      if (settled !== null) return yield* new NoChangeToOpen({ taskId, why: 'conflicts', detail: filesWord(settled), files: settled })
      const prefix = start === null ? [] : yield* commits(accepted ?? source, next.head)
      const tail = start === null || accepted === undefined ? [] : yield* commits(source, accepted)
      if (task.acceptedHead !== undefined && stepAttempt === undefined)
        yield* sql`UPDATE runs SET parameters = json_set(parameters, ${`$.ships.rebranching."${task.folderId}"`}, json(${JSON.stringify({ fromBranch: task.branch, fromHead: source, branch: fresh, recoveryBranch: recovery?.recoveryBranch, onto: start ?? source, copies: [...prefix, ...tail, ...carry], carry })})), revision = revision + 1 WHERE id = ${runId}`
      const picks = [...prefix, ...tail, ...carry]
      let made = source
      if (picks.length > 0 || start !== null) {
        // Who the picked commits are written as, resolved, and said, once for the switch.
        const as = picks.length === 0 ? {} : yield* committerIn(task.path, { projectId, threadId: task.threadId })
        // Later local commits stay on the task's new branch, but the accepted prefix is mapped before that tail is carried on.
        const conflicted = yield* madeAside(task, start ?? source, (at) =>
          Effect.gen(function* () {
            let files = yield* pickOnto(at, prefix, as)
            if (accepted !== undefined && start !== null && files === null) accepted = yield* commitOf(at, 'HEAD')
            files ??= yield* pickOnto(at, [...tail, ...carry], as)
            made = yield* commitOf(at, 'HEAD')
            return files
          }),
        )
        if (conflicted !== null) {
          yield* keptWhole
          return yield* new NoChangeToOpen({ taskId, why: 'conflicts', detail: filesWord(conflicted), files: conflicted })
        }
      }
      // Save the remapped prefix with the branch: a retry or restart uses exactly the same accepted code.
      const remapped =
        accepted === undefined
          ? Effect.void
          : stepAttempt !== undefined
            ? Effect.asVoid(
                sql`UPDATE node_attempts SET input = json_set(input, ${`$.heads."${task.folderId}"`}, ${accepted}), revision = revision + 1 WHERE id = ${stepAttempt}`,
              )
            : Effect.asVoid(
                sql`UPDATE runs SET parameters = json_remove(json_set(parameters, ${`$.ships.heads."${task.folderId}"`}, ${accepted}), ${`$.ships.rebranching."${task.folderId}"`}), revision = revision + 1 WHERE id = ${runId}`,
              )
      const moving = { projectId, taskId, folderId: task.folderId, path: task.path, branch: task.branch }
      const move = { source, made, base, follows: next.change?.url ?? null, commits: next.commits.length }
      yield* moveOnto(moving, fresh, move, remapped)
      return { ...task, branch: fresh, baseCommit: base, head: made, ...(accepted === undefined ? {} : { acceptedHead: accepted }) }
    })

  /**
   * What a next pull request says of itself, after the one it follows (ADR-034): the words of its title (the lead's, given with its
   * fix; for a fix of what a review found, else its first commit's subject, else the finding it answers; none for other work, which
   * keeps the task's own title), and a description for where the lead wrote none: the
   * finding a review after the merge made, and the commits since. The finding is the one the person had the lead fix, if it was
   * asked for one; none otherwise.
   */
  const followUpOf = (
    taskId: string,
    threadId: string,
    path: string,
    next: Unshipped & { readonly change: NonNullable<Unshipped['change']> },
  ) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [review] = yield* sql<{ findings: string | null }>`
            SELECT json_extract(content, '$.fixing.findings') AS findings FROM thread_items
            WHERE thread_id = ${threadId} AND kind = 'notice' AND json_extract(content, '$.fixing.url') = ${next.change.url}
              AND (${next.openedAt} IS NULL OR created_at > ${next.openedAt})
            ORDER BY sequence DESC LIMIT 1`
      const findings: ReadonlyArray<Answers> = answersOf(review?.findings)
      const [titled] = yield* sql<{ text: string | null }>`
            SELECT json_extract(content, '$.title') AS text FROM thread_items WHERE thread_id = ${threadId} AND kind = 'step_result'
              AND json_extract(content, '$.title') IS NOT NULL AND (${next.openedAt} IS NULL OR created_at > ${next.openedAt})
            ORDER BY sequence DESC LIMIT 1`
      const listed =
        next.commits.length === 0
          ? ''
          : yield* git(path, 'log', '--no-walk=unsorted', '--format=%s%x1f%b%x1e', ...next.commits).pipe(Effect.orElseSucceed(() => ''))
      const commits = listed
        .split('\x1e')
        .map((entry) => entry.trim())
        .filter((entry) => entry !== '')
        .map((entry) => {
          const at = entry.indexOf('\x1f')
          return { subject: at === -1 ? entry : entry.slice(0, at), body: at === -1 ? '' : entry.slice(at + 1) }
        })
      return {
        words: followUpWords(
          {
            written: titled?.text === undefined ? null : forHost(titled.text ?? '', agentNames),
            // A fix of what a review found is named for its commit or its finding; other work after a merge keeps the task's own title.
            commits: findings.length === 0 ? [] : commits,
            findings,
          },
          agentNames,
          yield* dependencies.issueKeyOf(taskId),
          TITLE_LENGTH - `After ${next.change.words.prefix}${next.change.number}: `.length,
        ),
        body: {
          text: followUpBody({
            follows: `${next.change.words.prefix}${next.change.number}`,
            state: next.change.state === 'closed' ? 'closed' : 'merged',
            findings,
            commits,
          }),
          answers: findings.length > 0,
        },
      }
    })

  /** See `keptOpen`: the task's plan says so, as changing its ending to its branch from a pull request marks it. */
  const keptOpenOf = (taskId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [plan] = yield* sql<{ kept: number | null }>`
            SELECT json_extract(parameters, '$.keptOpen') AS kept FROM task_plans
            WHERE task_id = ${taskId} AND state IN ('proposed', 'accepted') ORDER BY proposed_at DESC LIMIT 1`
      return plan?.kept === 1
    })

  /**
   * A push with a connection's sign-in that the host refused: where git says the sign-in wasn't taken, or was but may not
   * write there, said as whose sign-in it was, for which repository, so the card says what puts it right, never git's own
   * line (kept for Details). Any other failure stands as git's.
   */
  const refusedWith = (taskId: string, failed: GitFailed, connectionId: string, repository: Repository, branch: string) =>
    Effect.gen(function* () {
      const known = pushFailureOf(failed)
      if (known === null || (known.why !== 'forbidden' && known.why !== 'denied')) return yield* Effect.fail(failed)
      const info = (yield* connections.list.pipe(Effect.orElseSucceed(() => []))).find((one) => one.id === connectionId)
      // Asked again, for this repository alone: whether the host says it was the account's role or the sign-in.
      const cause = known.why === 'forbidden' ? yield* connections.pushCause(connectionId, repository.path) : null
      return yield* new PushRefused({
        taskId,
        why: known.why,
        remote: `${repository.path.join('/')}/${branch}`,
        // The host's own line, where it gave one: what says why, where a bare status doesn't.
        ...(known.said === undefined ? {} : { said: known.said }),
        ...(info === undefined ? {} : { host: info.name }),
        detail: pushDetailOf(failed),
        ...(info === undefined
          ? {}
          : {
              signIn: {
                account: info.account.login,
                kind: info.auth === 'device_flow' ? ('app' as const) : ('token' as const),
                product: info.product,
                repository: repository.path.join('/'),
                ...(cause === null ? {} : { cause }),
              },
            }),
      })
    })

  /** Whether the person left out commits a worktree still has before its first pull request, which goes without them. */
  const leavesOut = (task: PublishRow) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const base = task.baseCommit ?? task.baseRef
      const left = yield* gitOutcome(task.path, 'rev-parse', '--verify', '-q', `${LEFT_OUT}${task.folderId}^{commit}`)
      if (base === null || left.code !== 0 || !(yield* onHead(task.path, left.stdout)) || (yield* isUnder(task.path, left.stdout, base)))
        return false
      const had = yield* sql`SELECT 1 FROM repository_changes WHERE folder_id = ${task.folderId} AND pull_request_url IS NOT NULL LIMIT 1`
      return had.length === 0
    })

  /**
   * Publishes one of the task's repositories: pushes its branch, and opens or adopts its pull request where the ending says to.
   * With `after`, its next pull request, after its last merged or closed: on a new branch, described from what came since.
   */
  const publishOne = (
    input: PublishInput,
    given: PublishRow,
    /** Whether the task changes several repositories, and whether its project has several. */
    { several, ofSeveral }: { readonly several: boolean; readonly ofSeveral: boolean },
    after?: Unshipped,
  ) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      let next = after
      // A plain task's worktree with no branch yet holds nothing of its own: there is no branch to push (DEV-96).
      if (given.branched === 0) return { kind: 'nothing', left: [] } as const
      if (input.heads !== undefined && input.heads[given.folderId] === undefined) return { kind: 'nothing', left: [] } as const
      const pinned = input.heads?.[given.folderId]
      const upTo = pinned ?? input.upTo?.heads[given.folderId]
      if (input.upTo !== undefined && upTo === undefined) return { kind: 'nothing', left: [] } as const
      // In the middle of a rebase, a merge or a cherry-pick, its head is neither what it was nor what it is to be.
      if (pinned === undefined && (yield* there(given.path)) && (yield* midwayOf(given.path)) !== null)
        return yield* new NoChangeToOpen({ taskId: input.taskId, why: 'working' })
      if (pinned === undefined) yield* onItsBranch(input.taskId, given)
      // One commit for all of it, read by the branch's name: its folder switched to another, or committed in, as it goes sends nothing of that.
      const read = (yield* there(given.path)) ? { ...given, head: yield* headOf(given) } : given
      let task = upTo === undefined ? read : { ...read, acceptedHead: yield* acceptedHead(input.taskId, given.path, upTo) }
      // A fork's branch goes to the fork, whatever else its clone's remotes name, unless the project sends it to the repository
      // it was forked from; its pull request, where the project says.
      const named = yield* namedRemotes(task.path).pipe(Effect.orElseSucceed(() => []))
      const told = forkOf(named)
      const remotes =
        told === null
          ? workRemotes(named, Schema.decodeUnknownSync(Schema.fromJsonString(Schema.Array(Schema.String)))(task.remotes))
          : [told.fork.url]
      // A connection there that needs signing in again, made with gh's or glab's sign-in, takes the tool's again where it can:
      // publishing, and trying again after it couldn't, need no more of the person than that.
      const found = yield* connections.hostOf(remotes, { fromCli: true })
      // In a project of several, one on no host Althar knows ends on its branch. A project of one needs its host, which may be
      // one Althar can't tell by its address until it's connected; so does one on a host it knows but isn't connected to.
      if (found === null) {
        const known = yield* hostOfRemotes(remotes)
        if (known === null && ofSeveral) return { kind: 'branch', left: [] } as const
        // Connected there, but the sign-in stopped working (or the keychain lost it): that is signing in again, not connecting.
        const lost = yield* signInLostAt(remotes)
        if (lost !== null)
          return yield* new ConnectorFailed({ product: lost, reason: 'unauthorized', message: 'The sign-in needs signing in again' })
        return yield* new NotConnected({ product: known?.product ?? 'github', what: remotes[0] ?? 'the repository' })
      }
      const { host } = found
      const forked = yield* host.repository(found.path)
      // What the host says of it now, whether it is a fork and of what, is kept, and goes for where its work goes from now: only
      // where that host is origin's, reached through its address, as another remote's (a mirror's at the same path) says
      // nothing of origin.
      const origin = named.find((remote) => remote.name === 'origin')
      if (origin !== undefined && found.remote === origin.url) tellOf(origin.url, forked, yield* Clock.currentTimeMillis, host.product)
      const fork = forkOf(named)
      const upstream =
        fork !== null && (task.changeTarget === 'upstream' || task.changeTarget === 'upstream_branch')
          ? yield* host.repository(fork.upstream.path)
          : null
      // Into the repository it was forked from, on the same host: from the fork's branch, or, where the project sends its
      // branches there too and its host says the person can push there, from a branch of its own.
      let repository = upstream ?? forked
      let own = upstream !== null && task.changeTarget === 'upstream_branch' && upstream.canPush ? upstream : forked
      // A pull request already open from the branch stays where it is, its commits going where its branch is, whatever the
      // project says now: switching where a fork's work goes moves only its next ones (ADR-085). So does one opened from a
      // fork before its clone's remotes were renamed for the repository it came from.
      const standing = next === undefined ? yield* openFrom(input.taskId, task.folderId, task.branch) : undefined
      // Ending with its branch while its pull request stands open (a change stepped back to prototyping): pushing the branch
      // would send its work to that pull request, so nothing goes up; the work waits on its branch here until it ends in one again.
      if (input.end === 'none' && standing !== undefined && standing.state === 'open' && (yield* keptOpenOf(input.taskId)))
        return { kind: 'kept', pullRequest: `${standing.words.short} ${standing.words.prefix}${standing.number}`, left: [] } as const
      if (standing !== undefined) {
        repository = samePath(standing.repository, repository.path) ? repository : yield* host.repository(standing.repository)
        own = yield* dependencies.branchRepositoryOf(input.taskId, host, repository, task.path, {
          ...standing,
          source: sourceOf(standing, task.branch),
        })
      }
      const from = samePath(repository.path, own.path) ? undefined : own
      // The repository as its host names it, not as the remote spells it: Bitbucket Data Center's has `scm/` in front.
      const path = repository.path
      const pushTarget = yield* host.pushTarget(own)
      // The branch it works toward (ADR-093), else the branch it started from, on the repository it opens on; into the one a
      // fork came from, from a task made before it was chosen, that repository's default.
      const target =
        task.toward ??
        (fork === null || !samePath(repository.path, fork.upstream.path)
          ? baseBranch(
              task.baseRef ?? '',
              task.baseRef != null && (yield* branchExists(task.path, task.baseRef)),
              named.map((remote) => remote.name),
            ) ||
            task.defaultBase ||
            repository.defaultBranch
          : (fromParent(task.baseRef ?? null, fork) ?? repository.defaultBranch))
      // Never onto a default branch, wherever the branch goes (ADR-071): a task's branch is its own.
      if (task.branch === own.defaultBranch || (from === undefined && task.branch === target))
        return yield* new PushRefused({ taskId: input.taskId, why: 'protected', remote: `${own.path.join('/')}/${task.branch}` })
      // Attached to an open pull request it didn't open, its branch goes there, and nothing else opens (ADR-052).
      const attached = next === undefined ? yield* attachedOf(input.taskId, task.folderId) : undefined
      if (attached !== undefined) return yield* publishAttached(input, task, attached, pushTarget, { host, repository, own })
      if (next === undefined && (yield* leavesOut(task))) {
        next = (yield* dependencies.unshippedOf(input.taskId)).find((one) => one.folderId === task.folderId)
        if (next === undefined) return { kind: 'nothing', left: [] } as const
      }
      // The next pull request describes only what goes, before a rebranch gives it new identities.
      const going = yield* endOf(task)
      const described =
        next === undefined ? next : { ...next, commits: yield* Effect.filter(next.commits, (commit) => isUnder(task.path, commit, going)) }
      // Its next pull request goes on a branch of its own, the merged or closed one left as it is: from the default branch of the
      // repository it opens on, which for one from a fork into the repository it came from isn't the fork's, behind what merged.
      // So does a first one whose task has commits the person left out: it starts from where the task did.
      if (next !== undefined && (next.change !== null || next.head !== next.shipped))
        task = yield* rebranch(
          input.projectId,
          input.taskId,
          task,
          next,
          pushTarget,
          from === undefined ? pushTarget : yield* host.pushTarget(repository),
          target,
          input.runId,
          input.upTo?.attemptId,
        )
      // Althar pushes what the lead committed, never what it left lying in the worktree; a screenshot it handed as evidence isn't left.
      // Local, the files the person has in their checkout that git doesn't track were never the lead's to commit (DEV-322).
      const pictures = yield* evidencePaths(input.taskId)
      const left = (yield* leftIn(task.folderId, task.path)).filter((file) => !pictures(task.path, file))
      const base = task.baseCommit ?? task.baseRef ?? own.defaultBranch
      // Nothing of its own to propose: not ahead of where it started, or wholly in the branch it goes into already (a branch
      // that took main in without a commit of its own is behind it, not ahead of it). In this Mac's own copy of that branch, or
      // as the repository the pull request would open on has it now, fetched: the own copy may be behind what the lead took in,
      // and a tip only named isn't here to walk; the host refuses a pull request with no commits of its own (DEV-328). Where it
      // can't be fetched, as this repository's remote was last fetched, only where that repository is the one it opens on: a
      // fork's copy of the branch isn't the upstream's.
      const headNow = yield* endOf(task).pipe(Effect.orElseSucceed(() => ''))
      const inTarget = Effect.gen(function* () {
        if (headNow === '') return false
        if (yield* isUnder(task.path, headNow, `refs/heads/${target}`)) return true
        const into = from === undefined ? pushTarget : yield* host.pushTarget(repository)
        const tip = yield* fetchInto(task.path, into, target, `refs/althar/base/${target}`)
        if (tip !== null) return yield* isUnder(task.path, headNow, tip)
        return from === undefined && (yield* inBranchOrItsRemote(task.path, headNow, target))
      }).pipe(Effect.orElseSucceed(() => false))
      if ((yield* commitsAhead(task.path, base, headNow)) === 0) return { kind: 'nothing', left } as const
      if (yield* inTarget) {
        // Kept by branch, so Done reads this head as having nothing to merge (Changes.nothingBuilt); a commit after it has.
        yield* gitOutcome(task.path, 'update-ref', `${IN_TARGET}${task.branch}`, headNow).pipe(Effect.ignore)
        return { kind: 'nothing', left } as const
      }
      const [sent] = yield* sql<{ head: string | null }>`
            SELECT head_commit AS head FROM repository_changes WHERE folder_id = ${task.folderId} ORDER BY updated_at DESC LIMIT 1`
      const end = yield* endOf(task)
      const { head, settle } = yield* credited(input.taskId, task.path, task.branch, end, [
        task.baseCommit,
        sent?.head ?? null,
        yield* remoteTip(task.path, pushTarget, task.branch),
      ])
      yield* guardPush({
        projectId: input.projectId,
        taskId: input.taskId,
        remote: task.branch,
        cwd: task.path,
        base: task.baseCommit,
        ref: task.baseRef ?? own.defaultBranch,
        head,
      })
      // Ship's push onto a branch whose pull request waits in its merge queue, which locks it: taken out first.
      if (input.ships === true) yield* dependencies.outOfQueue(input.taskId, { folderId: task.folderId })
      yield* pushTaskTo(input.taskId, task.path, pushTarget, task.branch, head).pipe(
        Effect.catchTag('GitFailed', (failed) => refusedWith(input.taskId, failed, found.connectionId, own, task.branch)),
      )
      yield* settle
      yield* sessions.hostMoved(input.projectId)
      if (input.end === 'none') return { kind: 'pushed', branch: task.branch, left } as const
      const draft = input.end === 'draft' && host.capabilities.drafts
      const issueLinks = yield* issueLinksOf(input.taskId)
      const sameHostOf = sameHostAs(host.product, path)
      // Its title carries the first one's key, as its branch does; its description names each.
      const [issueLink] = issueLinks
      const sameHost = issueLink !== undefined && sameHostOf(issueLink)
      // The team's conventions, as the task's worktree has them now, under the person's own rule for titles.
      const conventions = yield* conventionsAt(task.path, end)
      const rule = ruleOf('title', (yield* (yield* Policies).current(input.projectId)).rules.titlePattern)
      // A task's next pull request, after its last merged or closed, says which it follows (ADR-034), and then what it does:
      // its own words, not the task's, which say what the first one did.
      const following =
        described?.change == null
          ? null
          : yield* followUpOf(input.taskId, task.threadId, task.path, { ...described, change: described.change })
      const title = titleFor(rule ?? conventions.title?.pattern ?? null, {
        title:
          next?.change == null ? task.title : `After ${next.change.words.prefix}${next.change.number}: ${following?.words ?? task.title}`,
        issue: issueLink === undefined ? null : { key: issueLink.key, sameHost },
      })
      const body = yield* bodyFor(
        task.threadId,
        issueLinks.map((link) => ({ key: link.key, url: link.url, sameHost: sameHostOf(link), partOf: link.partOf === 1 })),
        { slug: task.slug, template: conventions.template?.text ?? null },
        next?.openedAt ?? null,
        yield* reviewFor({ runId: input.runId, folderId: task.folderId, cwd: task.path, end, seal: host.hosting.themedPictures }),
        following?.body ?? null,
      )
      const opened = yield* outward({
        projectId: input.projectId,
        subject: { type: 'task', id: input.taskId },
        target: `${host.product}:${path.join('/')}`,
        operation: 'open_change',
        // One per repository: in a task of several, each opens its own; alone, the key it always had.
        key: `open_change:${input.taskId}:${task.branch}${several ? `:${task.bindingId}` : ''}`,
        request: { title, source: task.branch, target, draft },
        retryable: true,
        perform: host.openChange(repository, {
          title,
          body,
          source: task.branch,
          target,
          draft,
          ...(from === undefined ? {} : { from }),
        }),
        encode: (answer) => answer,
        decode: (kept) => Option.getOrUndefined(Schema.decodeUnknownOption(ChangeRequest)(kept)),
      })
      const snapshot = snapshotOf(opened, path, host.words, null)
      const linkId = yield* sql.withTransaction(
        Effect.gen(function* () {
          const at = yield* timestamp
          // The run's record of this repository's pull request, on this branch: adopted again, as publishing again does. A
          // next pull request, on a branch of its own, is another, in a change set of the run's without this repository's, else a new one.
          const [repositoryChange] = yield* sql<{ id: string; changeSetId: string }>`
                SELECT c.id, c.change_set_id FROM repository_changes c JOIN change_sets s ON s.id = c.change_set_id
                WHERE s.run_id = ${input.runId} AND c.binding_id = ${task.bindingId} AND c.branch = ${task.branch}`
          const [set] =
            repositoryChange === undefined
              ? yield* sql<{ id: string }>`
                      SELECT s.id FROM change_sets s WHERE s.run_id = ${input.runId}
                        AND NOT EXISTS (SELECT 1 FROM repository_changes c WHERE c.change_set_id = s.id AND c.binding_id = ${task.bindingId})
                      ORDER BY s.created_at LIMIT 1`
              : [{ id: repositoryChange.changeSetId }]
          const changeSetId = set?.id ?? (yield* newId(Ids.changeSet))
          if (set === undefined) {
            yield* sql`INSERT INTO change_sets ${sql.insert({ id: changeSetId, projectId: input.projectId, taskId: input.taskId, runId: input.runId, state: 'published', createdAt: at })}`
            yield* fact({
              projectId: input.projectId,
              aggregateType: 'change_set',
              aggregateId: changeSetId,
              revision: 1,
              type: 'change_set.published',
              actorId: instance.systemId,
            })
          }
          const pullRequestState = opened.state === 'open' ? (opened.draft ? 'draft' : 'ready') : opened.state
          if (repositoryChange === undefined)
            yield* sql`INSERT INTO repository_changes ${sql.insert({
              id: yield* newId(Ids.repositoryChange),
              projectId: input.projectId,
              changeSetId,
              bindingId: task.bindingId,
              folderId: task.folderId,
              baseCommit: task.baseCommit,
              headCommit: head,
              branch: task.branch,
              pullRequestUrl: opened.url,
              pullRequestState,
              createdAt: at,
              updatedAt: at,
            })}`
          else
            yield* change('repository_changes', repositoryChange.id, {
              headCommit: head,
              pullRequestUrl: opened.url,
              pullRequestState,
              updatedAt: at,
            })
          const [existing] = yield* sql<{ id: string }>`
                SELECT id FROM external_links WHERE task_id = ${input.taskId} AND kind = 'change' AND product = ${host.product} AND external_id = ${opened.id}`
          const id = existing?.id ?? (yield* newId(Ids.externalLink))
          if (existing === undefined)
            yield* sql`INSERT INTO external_links ${sql.insert({
              id,
              projectId: input.projectId,
              taskId: input.taskId,
              connectionId: found.connectionId,
              product: host.product,
              kind: 'change',
              externalId: opened.id,
              ref: `${path.join('/')}${host.words.prefix}${opened.number}`,
              key: `${host.words.prefix}${opened.number}`,
              url: opened.url,
              ...snapshotColumns(snapshot),
              listening: 1,
              createdAt: at,
              updatedAt: at,
            })}`
          else yield* keepSnapshot(id, { snapshot, set: { listening: 1, updatedAt: at }, by: 'changePublishing.publishOne' })
          yield* fact({
            projectId: input.projectId,
            aggregateType: 'external_link',
            aggregateId: id,
            revision: 1,
            type: 'external_link.change_opened',
            payload: { url: opened.url, number: opened.number, draft: opened.draft },
            actorId: instance.systemId,
          })
          yield* indexTask(input.taskId)
          return id
        }),
      )
      yield* linkIssues(input.projectId, issueLinks, sameHostOf, { url: opened.url, title: `${nameOf(snapshot)}: ${opened.title}` })
      // Its issues, moved on to review.
      if (issueLinks.length > 0) yield* follow(input.taskId, 'opened', snapshot)
      yield* touchCard(input.taskId)
      yield* news(input.taskId)
      asksAbout(input)
      // This pull request's own link: the task's first is an earlier one's, merged or closed, where this is a next.
      const row = (yield* linksOf(input.taskId)).find((one) => one.id === linkId)
      return {
        kind: 'opened',
        change: { ...snapshot, linkId, product: host.product, listening: row?.listening === 1 },
        left,
      } as const
    })

  /**
   * Each issue a task came from gets a link to its pull request, where
   * its tracker has links: one on the pull request's own host links
   * itself. Each once, by this or its lead's link_pull_request, which
   * shares its key; one tracker that can't leaves the others linked.
   */
  const linkIssues = (
    projectId: ProjectId,
    issueLinks: ReadonlyArray<IssueLinkRow>,
    sameHostOf: (link: IssueLinkRow) => boolean,
    change: { readonly url: string; readonly title: string },
  ) =>
    Effect.gen(function* () {
      // Not where the project's rules say not to link issues (on unless the person turned it off).
      if (!linksIssues((yield* (yield* Policies).current(projectId)).rules)) return
      yield* linkEach(issueLinks, sameHostOf, change, projectId)
    })

  const linkEach = (
    issueLinks: ReadonlyArray<IssueLinkRow>,
    sameHostOf: (link: IssueLinkRow) => boolean,
    change: { readonly url: string; readonly title: string },
    projectId: ProjectId,
  ) =>
    Effect.forEach(
      issueLinks.filter((linked) => linked.connectionId !== null && !sameHostOf(linked)),
      (linked) =>
        Effect.gen(function* () {
          const adapters = yield* connections.adapters(linked.connectionId ?? '')
          const tracker = adapters.tracker
          if (tracker === undefined || !tracker.capabilities.links) return
          const issue = yield* tracker.issue(linked.ref)
          yield* outward({
            projectId,
            subject: { type: 'external_link', id: linked.id },
            target: `${tracker.product}:${linked.key}`,
            operation: 'link_issue',
            key: `link_issue:${linked.id}:${change.url}`,
            request: { url: change.url },
            retryable: true,
            perform: Effect.as(tracker.link(issue, change), true),
            encode: () => true,
            // Linked once, by this or its lead's link_pull_request, which shares its key: its receipt answers.
            decode: () => true,
          })
        }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not link the pull request to its issue', cause))),
      { discard: true },
    )

  /** Each issue a task came from, as a pull request names and links it, in the order they were tied to it. */
  const issueLinksOf = (taskId: string) =>
    Effect.flatMap(
      SqlClient.SqlClient,
      (sql) => sql<IssueLinkRow>`
            SELECT id, product, key, url, ref, connection_id, part_of FROM external_links WHERE task_id = ${taskId} AND kind = 'issue'
            ORDER BY created_at, rowid`,
    )

  /** Whether an issue lives on a pull request's own host and repository, which links its key by itself; case aside, as hosts don't mind it. */
  const sameHostAs = (product: Product, repository: ReadonlyArray<string>) => (link: { readonly product: Product; readonly ref: string }) =>
    link.product === product && link.ref.toLowerCase().startsWith(`${repository.join('/').toLowerCase()}#`)

  const issuesChanged = (taskId: string) =>
    Effect.gen(function* () {
      const issueLinks = yield* issueLinksOf(taskId)
      for (const link of yield* linksOf(taskId)) {
        if (link.connectionId === null) continue
        const seen = Option.getOrUndefined(yield* Effect.option(decodeSnapshot(link.snapshot)))
        if (seen === undefined || seen.state !== 'open') continue
        yield* Effect.gen(function* () {
          const host = (yield* connections.adapters(link.connectionId ?? '')).host
          if (host === undefined) return
          const repository = yield* host.repository(seen.repository)
          const now = yield* host.change(repository, seen.number)
          if (now.state !== 'open') return
          const sameHostOf = sameHostAs(link.product, seen.repository)
          // Only a description Althar wrote: someone's own, on one the task was attached to, stays theirs.
          if ((yield* dependencies.lastSetBody(link, seen.url)) !== null) {
            const body = withIssues(
              now.body,
              issueLinks.map((one) => ({ key: one.key, url: one.url, sameHost: sameHostOf(one), partOf: one.partOf === 1 })),
            )
            if (!sameDescription(body, now.body)) yield* dependencies.editOnHost(link, { snapshot: seen, host, repository, now }, { body })
          }
          yield* linkIssues(link.projectId, issueLinks, sameHostOf, { url: seen.url, title: `${nameOf(seen)}: ${now.title}` })
        }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not bring a pull request in line with its issues', cause)))
      }
    })

  /** The open pull request a repository of the task was attached to, as its record and link keep it: the one its work goes to now. */
  const attachedOf = (taskId: string, folderId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [latest] = yield* sql<{ id: string; head: string | null; link: string }>`
            SELECT c.id, c.head_commit AS head, l.id AS link FROM repository_changes c
            JOIN external_links l ON l.task_id = ${taskId} AND l.kind = 'change' AND l.url = c.pull_request_url
            WHERE c.folder_id = ${folderId} ORDER BY c.created_at DESC, c.rowid DESC LIMIT 1`
      if (latest === undefined) return undefined
      const [link] = (yield* linksOf(taskId)).filter((one) => one.id === latest.link)
      if (link === undefined) return undefined
      const snapshot = yield* decodeSnapshot(link.snapshot)
      return snapshot.attached === true && snapshot.state === 'open' ? { record: latest.id, sent: latest.head, link, snapshot } : undefined
    })

  /** The pull request open from a repository's branch in the task, as last seen, if there is one. */
  const openFrom = (taskId: string, folderId: string, branch: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [open] = yield* sql<{ snapshot: string }>`
            SELECT l.snapshot FROM repository_changes c
            JOIN external_links l ON l.task_id = ${taskId} AND l.kind = 'change' AND l.url = c.pull_request_url
            WHERE c.folder_id = ${folderId} AND c.branch = ${branch} AND l.state = 'open'
            ORDER BY c.created_at DESC, c.rowid DESC LIMIT 1`
      return open === undefined ? undefined : yield* decodeSnapshot(open.snapshot)
    })

  /**
   * Publishes a repository of the task to the open pull request it was
   * attached to (ADR-052): its branch goes onto that pull request's own
   * branch, whatever each is called, as a plain push, so only where it
   * adds to what is there; where it wouldn't, it says so, and nothing is
   * forced. That pull request is read again, and is what the task shows.
   */
  const publishAttached = (
    input: PublishInput,
    task: PublishRow,
    attached: { readonly record: string; readonly sent: string | null; readonly link: LinkRow; readonly snapshot: Snapshot },
    pushTarget: { readonly url: string; readonly header: string | null },
    destination: { readonly host: CodeHost; readonly repository: Repository; readonly own: Repository },
  ) =>
    Effect.gen(function* () {
      const { link, snapshot } = attached
      const pictures = yield* evidencePaths(input.taskId)
      const left = (yield* leftIn(task.folderId, task.path)).filter((file) => !pictures(task.path, file))
      const onto = sourceOf(snapshot, task.branch)
      const tip = yield* dependencies.tipBeforePush(input.taskId, snapshot, task.path, pushTarget, onto, destination)
      const { head, settle } = yield* credited(input.taskId, task.path, task.branch, yield* endOf(task), [
        task.baseCommit,
        attached.sent,
        snapshot.headSha,
        tip,
      ])
      // Already there, nothing goes up; else only as a fast-forward, in a sentence where it isn't one.
      if (tip !== head) {
        yield* dependencies.notOntoTheirs(input.taskId, { link, snapshot, folder: { ...task, id: task.folderId }, destination })
        if (input.ships === true) yield* dependencies.outOfQueue(input.taskId, { url: snapshot.url })
        yield* withContributorGit(snapshot.maintainerEdit === true, pushTarget, (target) =>
          pushTaskTo(input.taskId, task.path, target, task.branch, head, undefined, onto),
        ).pipe(Effect.catchTag('GitFailed', (failed) => dependencies.refusal(input.taskId, nameOf(snapshot), failed)))
        yield* sessions.hostMoved(input.projectId)
      }
      yield* settle
      const { host, repository } = yield* current(input.taskId, snapshot.url)
      const read = yield* host.change(repository, snapshot.number)
      const seen: Snapshot = {
        ...snapshotOf(read, snapshot.repository, snapshot.words, snapshot.checks, snapshot),
        headSha: head,
        attached: true,
      }
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE repository_changes SET head_commit = ${head}, updated_at = ${yield* timestamp}, revision = revision + 1
            WHERE id = ${attached.record}`
      yield* saveSnapshot(link, seen, 'changePublishing.publishAttached', { listening: read.state === 'open' ? 1 : 0 })
      yield* news(input.taskId)
      asksAbout(input)
      const change = { ...seen, linkId: link.id, product: link.product, listening: read.state === 'open' }
      return { kind: 'opened', change, attached: true, left } as const
    })

  /** Where the branch a pull request goes into is fetched, as one is attached. */
  const BESIDE = 'refs/althar/beside'

  /** Keeps where a folder's branch was before it started from a pull request's head, by its name: beside what an earlier start kept. */
  const keepBefore = (path: string, branch: string, commit: string) =>
    Effect.gen(function* () {
      for (let n = 1; ; n++) {
        const ref = `refs/althar/before-attach/${branch}${n === 1 ? '' : `-${n}`}`
        const kept = yield* gitOutcome(path, 'rev-parse', '--verify', '--quiet', ref)
        if (kept.code === 0 && kept.stdout !== commit) continue
        yield* git(path, 'update-ref', ref, commit)
        return
      }
    })

  /**
   * What of a folder's branch goes on top of a pull request's head: the task's own commits, oldest first, merges left out, that
   * aren't in it nor from before it started. Not what the person left out; nor what any other branch of its remotes has, as what
   * its lead merged in from the one the pull request goes into, which `target` fetches as it is now. With the files its merges
   * settled by hand, which picking the commits would leave behind (`settledByHand`). Null where that branch can't be fetched,
   * as whose the commits are can't be told then.
   */
  const ownBeside = (
    row: { readonly folderId: string; readonly path: string; readonly branch: string; readonly baseCommit: string | null },
    tip: string,
    target: Effect.Effect<string | null, unknown, Store>,
  ) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sent = yield* sql<{ branch: string; head: string | null }>`
            SELECT branch, head_commit AS head FROM repository_changes WHERE folder_id = ${row.folderId} AND pull_request_url IS NOT NULL
            ORDER BY created_at DESC, rowid DESC`
      const kept = (commit: string) =>
        Effect.map(gitOutcome(row.path, 'rev-parse', '--verify', '-q', `${commit}^{commit}`), ({ stdout }) => stdout)
      // What was left out is what came after the last that was sent, up to there, while the branch still has it.
      const left = yield* kept(`${LEFT_OUT}${row.folderId}`)
      let ranges: ReadonlyArray<ReadonlyArray<string>> = [['HEAD']]
      if (left !== '' && (yield* onHead(row.path, left))) {
        const last = sent[0]?.head == null ? '' : yield* kept(sent[0].head)
        ranges = [...(last !== '' && (yield* isUnder(row.path, last, left)) ? [[last]] : []), ['HEAD', `^${left}`]]
      }
      const branches = [...new Set([row.branch, ...sent.map((one) => one.branch)])]
      const without = (also: ReadonlyArray<string>) => [
        `^${tip}`,
        ...(row.baseCommit === null ? [] : [`^${row.baseCommit}`]),
        ...also.map((one) => `^${one}`),
        '--not',
        ...branches.map((branch) => `--exclude=*/${branch}`),
        '--remotes',
      ]
      const listed = (flags: ReadonlyArray<string>, but: ReadonlyArray<string>) =>
        Effect.map(
          Effect.forEach(ranges, (range) => git(row.path, 'rev-list', '--reverse', ...flags, ...range, ...but)),
          (lists) => lists.flatMap((list) => list.split('\n').filter((line) => line !== '')),
        )
      let but = without([])
      if ((yield* listed([], but)).length > 0) {
        const into = yield* target
        if (into === null) return null
        but = without([into])
      }
      const settled = Effect.map(
        Effect.forEach(ranges, (range) => settledByHand(row.path, [...range, ...but])),
        (each) => (each.every((files) => files === null) ? null : [...new Set(each.flatMap((files) => files ?? []))]),
      )
      return { commits: yield* listed(['--no-merges'], but), settled }
    })

  /**
   * Attaches one of the task's repositories to an open pull request it
   * didn't open, by its link or its number (ADR-052): one opened by hand,
   * or from a fork into the repository it came from. A contributor's
   * fork requires maintainer edits. Another task following it keeps it. The task's branch, where it
   * isn't based on that pull request's head, starts from it only with
   * `start`, the person's word: its own commits that aren't in the head
   * go on top, one by one, and where they conflict, or the worktree has
   * what isn't committed, or its lead is at work in it, it stays as it
   * was. Then the task follows it, as one Althar opened: its reviews,
   * comments, checks and conflicts are heard, the lead's tools act on it,
   * and publishing pushes there. Any it followed before in that
   * repository isn't listened to any more.
   */
  const attach = (input: AttachInput) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const refuse = (refusal: Omit<Carried<'AttachRefused'>, '_tag'>) => {
        const code: Carried<'AttachRefused'> = { _tag: 'AttachRefused', ...refusal }
        return new AttachRefused({ taskId: input.taskId, code, message: saidOf(code) })
      }
      const [task] = yield* sql<{ projectId: ProjectId; state: string; slug: string; threadId: string }>`
            SELECT k.project_id, k.state, k.slug, t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
            WHERE k.id = ${input.taskId}`
      if (task === undefined) return yield* new NotFound({ kind: 'task', id: input.taskId })
      if (task.state !== 'open' && task.state !== 'draft') return yield* refuse({ why: 'task_closed', state: task.state })
      const rows = yield* sql<{
        folderId: string
        path: string
        branch: string
        baseCommit: string | null
        branched: number
        heldAt: string | null
        bindingId: string
        name: string
        remotes: string
        changeTarget: ChangeTarget | null
      }>`
            SELECT w.id AS folder_id, w.path, w.branch, w.base_commit, w.branched_at IS NOT NULL AS branched, w.held_at, b.id AS binding_id,
              b.display_name AS name, b.remote_fingerprints AS remotes, b.change_target
            FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
            WHERE w.task_id = ${input.taskId} AND w.device_id = ${instance.deviceId} AND w.access = 'write' AND w.state = 'ready'
              AND w.reviewing IS NULL
            ORDER BY b.created_at, b.rowid, w.created_at, w.rowid`
      // Each repository, where its pull requests are: its own on its host, and the one a fork came from.
      const places = (yield* Effect.forEach(rows, (row) =>
        Effect.gen(function* () {
          if (!existsSync(row.path)) return []
          const named = yield* namedRemotes(row.path).pipe(Effect.orElseSucceed(() => []))
          const fork = forkOf(named)
          const remotes =
            fork === null
              ? workRemotes(named, Schema.decodeUnknownSync(Schema.fromJsonString(Schema.Array(Schema.String)))(row.remotes))
              : [fork.fork.url]
          const found = yield* connections.hostOf(remotes, { fromCli: true })
          return found === null ? [] : [{ row, fork, found }]
        }),
      )).flat()
      const same = (a: ReadonlyArray<string>, b: ReadonlyArray<string>) => a.join('/').toLowerCase() === b.join('/').toLowerCase()
      // A repository's first change stands for it; which change takes the pull request is worked out once it is read.
      const repositories = places.filter((one, index) => places.findIndex((other) => other.row.bindingId === one.row.bindingId) === index)
      const asked = input.pullRequest.trim()
      const chosen = yield* Effect.gen(function* () {
        if (/^https?:\/\//i.test(asked)) {
          const resolved = yield* connections.resolve(asked)
          if (resolved === null) return yield* refuse({ why: 'link_unconnected' })
          if (resolved.ref.kind !== 'change') return yield* refuse({ why: 'not_a_pull_request' })
          const ref = resolved.ref
          // On the host the repository is on, not one of the same path on another host Althar is connected to.
          const place = repositories.find(
            (one) =>
              one.found.connectionId === resolved.connectionId &&
              (same(one.found.path, ref.path) || (one.fork !== null && same(one.fork.upstream.path, ref.path))),
          )
          if (place === undefined) return yield* refuse({ why: 'other_repository', path: ref.path.join('/') })
          return { ...place, path: ref.path, number: ref.number }
        }
        const number = /^#?(\d+)$/.exec(asked)?.[1]
        if (number === undefined) return yield* refuse({ why: 'no_number' })
        const [only] = repositories
        if (only === undefined) return yield* refuse({ why: 'repository_unconnected' })
        if (repositories.length > 1) return yield* refuse({ why: 'several', repositories: repositories.map((one) => one.row.name) })
        // By its number, where the repository's pull requests open: the one a fork came from, where the project sends them there.
        const path =
          only.fork !== null && (only.row.changeTarget === 'upstream' || only.row.changeTarget === 'upstream_branch')
            ? only.fork.upstream.path
            : only.found.path
        return { ...only, path, number: Number(number) }
      })
      const { fork, found } = chosen
      let row = chosen.row
      const { host } = found
      const said = (error: ConnectorFailed) =>
        refuse(error.reason === 'not_found' ? { why: 'not_there' } : { why: 'host_said', said: error.message })
      const fromHost = <A>(effect: Effect.Effect<A, ConnectorFailed>) => Effect.mapError(effect, said)
      const repository = yield* fromHost(host.repository(chosen.path))
      const pull = yield* fromHost(host.change(repository, chosen.number))
      const path = repository.path
      const name = `${host.words.short} ${host.words.prefix}${pull.number}`
      if (pull.state !== 'open') return yield* refuse({ why: 'closed', name, state: pull.state })
      // One whose branch is a change's own is that change's: recorded on it, in place of any open one it had, and the task
      // follows the rest as before (a task is a conversation plus parts).
      row = rows.find((one) => one.bindingId === row.bindingId && one.branch === pull.source && existsSync(one.path)) ?? row
      // Its branch is on the repository this clone pushes to, or on a contributor's fork that lets maintainers edit.
      // Where the project sends branches upstream (ADR-085), the upstream repository can have its own branches too.
      // Where the host doesn't say which repository it is on, a branch of the same name here may be another's: none is pushed to.
      const pushes = fork?.fork.path ?? found.path
      const headOn = pull.headRepository
      if (headOn === undefined) return yield* refuse({ why: 'unplaced', name })
      if (headOn !== null && headOn.length === 0) return yield* refuse({ why: 'fork_gone', name })
      const headPath = headOn ?? path
      const upstreamBranches = fork !== null && row.changeTarget === 'upstream_branch' && same(headPath, fork.upstream.path)
      const outside = !same(headPath, pushes) && !(upstreamBranches && repository.canPush)
      const maintainerEdit = outside && !same(headPath, path)
      if (maintainerEdit) {
        if (pull.maintainerEdits !== true) return yield* refuse({ why: 'edits_disabled', name, path: headPath.join('/') })
        if (!repository.canPush) return yield* refuse({ why: 'cant_push', name, path: path.join('/') })
      } else if (outside) {
        return yield* refuse({ why: 'elsewhere', name, branch: pull.source, path: headPath.join('/'), pushes: pushes.join('/') })
      }
      const own = same(headPath, pushes) ? pushes : headPath
      const [other] = yield* sql<{ slug: string }>`
            SELECT k.slug FROM external_links x JOIN tasks k ON k.id = x.task_id
            WHERE x.project_id = ${task.projectId} AND x.kind = 'change' AND x.url = ${pull.url} AND x.listening = 1
              AND x.task_id <> ${input.taskId} AND k.state IN ('open', 'draft') LIMIT 1`
      if (other !== undefined) return yield* refuse({ why: 'followed', name, task: other.slug })
      // One another open task's work still goes to, listened to or not: its pushes would land on the same branch. One it
      // was attached to goes there only while it last saw it open; closed since, it publishes elsewhere, reopened or not.
      const [sending] = yield* sql<{ slug: string }>`
            SELECT k.slug FROM repository_changes c JOIN folders w ON w.id = c.folder_id JOIN tasks k ON k.id = w.task_id
            WHERE c.project_id = ${task.projectId} AND c.pull_request_url = ${pull.url} AND w.task_id <> ${input.taskId}
              AND k.state IN ('open', 'draft')
              AND c.id = (SELECT l.id FROM repository_changes l WHERE l.folder_id = c.folder_id ORDER BY l.created_at DESC, l.rowid DESC LIMIT 1)
              AND NOT EXISTS (SELECT 1 FROM external_links x WHERE x.task_id = w.task_id AND x.kind = 'change' AND x.url = c.pull_request_url
                AND json_extract(x.snapshot, '$.attached') = 1 AND x.state <> 'open')
            LIMIT 1`
      if (sending !== undefined) return yield* refuse({ why: 'sent_to', name, task: sending.slug })
      const itsOwn = same(own, path) ? repository : yield* fromHost(host.repository(own))
      const pushTarget = yield* fromHost(host.pushTarget(itsOwn))
      // Its branch others build on: attached all the same, what goes there is the person's to push (`guarded`).
      const guarded = yield* fromHost(othersBuildOn(host, path, itsOwn, pull.source))
      // Its head as its branch has it now, fetched here: what the task's branch must be on for its pushes to add to it.
      const ref = `refs/althar/pull-request/${pull.source}`
      const tip = yield* maintainerEdit
        ? withContributorGit(true, pushTarget, (target) => fetchedInto(row.path, target, pull.source, ref)).pipe(
            Effect.orElseSucceed(() => null),
          )
        : fetchInto(row.path, pushTarget, pull.source, ref)
      if (tip === null) return yield* refuse({ why: 'unfetched', name, branch: pull.source, path: own.join('/') })
      let base = row.baseCommit
      let started = false
      // One with a branch of its own is on it: what is on another is that one's, and nothing of either is lost.
      if (row.branched === 1) yield* onItsBranch(input.taskId, row)
      // A worktree with no branch yet gets the task's; one of that name left from before isn't taken over, nor moved.
      const leftover =
        row.branched === 0 && (yield* gitOutcome(row.path, 'rev-parse', '--verify', '--quiet', `refs/heads/${row.branch}`)).code === 0
      const refuseLeftover = () => refuse({ why: 'branch_taken', name, branch: row.branch })
      if (!(yield* onHead(row.path, tip))) {
        const target = fromHost(host.pushTarget(repository))
        const mine = yield* ownBeside(
          row,
          tip,
          Effect.flatMap(target, (from) => fetchInto(row.path, from, pull.target, BESIDE)),
        )
        if (mine === null) return yield* refuse({ why: 'unfetched', name, branch: pull.target, path: path.join('/') })
        if (input.start !== true)
          return { kind: 'start', name, source: pull.source, head: tip, own: mine.commits.length } satisfies Attached
        if (leftover) return yield* refuseLeftover()
        const working = Effect.map(sessions.running(task.threadId), Option.isSome)
        const allCommitted = Effect.gen(function* () {
          const left = yield* leftIn(row.folderId, row.path)
          if (left.length > 0) return yield* refuse({ why: 'uncommitted', name, files: left })
        })
        if (yield* working) return yield* refuse({ why: 'lead_working', name })
        yield* allCommitted
        // What a merge settled by hand would be left behind without a word.
        const settled = yield* mine.settled
        if (settled !== null) return yield* refuse({ why: 'conflicts', name, files: settled })
        const before = yield* commitOf(row.path, 'HEAD')
        // Made off to the side first, so a conflict, or a stop, leaves the folder and its branch as they were.
        let made = tip
        if (mine.commits.length > 0) {
          const as = yield* committerIn(row.path, task)
          const conflicted = yield* madeAside(row, tip, (at) =>
            Effect.gen(function* () {
              const files = yield* pickOnto(at, mine.commits, as)
              made = yield* commitOf(at, 'HEAD')
              return files
            }),
          )
          if (conflicted !== null) return yield* refuse({ why: 'conflicts', name, files: conflicted })
        }
        // What was committed, or changed, as they were picked would be on neither.
        if ((yield* commitOf(row.path, 'HEAD')) !== before || (yield* working)) return yield* refuse({ why: 'lead_working', name })
        yield* allCommitted
        yield* keepBefore(row.path, row.branch, before)
        // A file git ignores here that the head has is the person's, such as an .env, and nothing else has it.
        yield* git(row.path, 'checkout', '-q', '--no-overwrite-ignore', '-B', row.branch, made).pipe(
          Effect.catchTag('GitFailed', (failed) => {
            const files = overwrittenBy(failed)
            return Effect.fail(files.length === 0 ? failed : refuse({ why: 'uncommitted', name, files }))
          }),
        )
        // Where its change starts: where what it started from meets the head.
        const met = yield* gitOutcome(row.path, 'merge-base', base ?? tip, tip)
        base = met.code === 0 ? met.stdout : tip
        started = true
      } else if (row.branched === 0) {
        if (leftover) return yield* refuseLeftover()
        yield* git(row.path, 'checkout', '-q', '-b', row.branch)
      }
      const kept = yield* commitsAhead(row.path, tip, 'HEAD').pipe(Effect.orElseSucceed(() => 0))
      const snapshot: Snapshot = {
        ...snapshotOf(pull, path, host.words, null),
        headSha: tip,
        attached: true,
        ...(maintainerEdit ? { maintainerEdit: true } : {}),
        ...(guarded ? { guarded: true } : {}),
      }
      const followed = yield* sql<{ id: string; projectId: ProjectId; taskId: string }>`
            SELECT DISTINCT l.id, l.project_id, l.task_id FROM external_links l JOIN repository_changes c ON c.pull_request_url = l.url
            WHERE l.task_id = ${input.taskId} AND l.kind = 'change' AND l.listening = 1 AND l.url <> ${pull.url}
              AND c.folder_id = ${row.folderId}`
      const where = places.length > 1 ? ` in ${row.name}` : ''
      // Found where its pull request on the fork closed: the line says where this one is, and why it is this one.
      const wentTo = input.upstream === true ? ` on ${path.join('/')}, from the same branch` : ''
      const linkId = yield* sql.withTransaction(
        Effect.gen(function* () {
          const at = yield* timestamp
          const changeSetId = yield* newId(Ids.changeSet)
          // From no run: the person, or the coordinator, attached it.
          yield* sql`INSERT INTO change_sets ${sql.insert({ id: changeSetId, projectId: task.projectId, taskId: input.taskId, runId: null, state: 'published', createdAt: at })}`
          yield* fact({
            projectId: task.projectId,
            aggregateType: 'change_set',
            aggregateId: changeSetId,
            revision: 1,
            type: 'change_set.attached',
            payload: { url: pull.url },
            actorId: input.actorId,
          })
          yield* sql`INSERT INTO repository_changes ${sql.insert({
            id: yield* newId(Ids.repositoryChange),
            projectId: task.projectId,
            changeSetId,
            bindingId: row.bindingId,
            folderId: row.folderId,
            baseCommit: base,
            headCommit: tip,
            branch: row.branch,
            pullRequestUrl: pull.url,
            pullRequestState: pull.draft ? 'draft' : 'ready',
            createdAt: at,
            updatedAt: at,
          })}`
          const [existing] = yield* sql<{ id: string }>`
                SELECT id FROM external_links WHERE task_id = ${input.taskId} AND kind = 'change' AND product = ${host.product} AND external_id = ${pull.id}`
          const id = existing?.id ?? (yield* newId(Ids.externalLink))
          const revision =
            existing === undefined
              ? 1
              : yield* keepSnapshot(id, {
                  snapshot,
                  set: { connectionId: found.connectionId, listening: 1, cursor: null, updatedAt: at },
                  by: 'changePublishing.attach',
                })
          if (existing === undefined)
            yield* sql`INSERT INTO external_links ${sql.insert({
              id,
              projectId: task.projectId,
              taskId: input.taskId,
              connectionId: found.connectionId,
              product: host.product,
              kind: 'change',
              externalId: pull.id,
              ref: `${path.join('/')}${host.words.prefix}${pull.number}`,
              key: `${host.words.prefix}${pull.number}`,
              url: pull.url,
              ...snapshotColumns(snapshot),
              listening: 1,
              createdAt: at,
              updatedAt: at,
            })}`
          yield* fact({
            projectId: task.projectId,
            aggregateType: 'external_link',
            aggregateId: id,
            revision,
            type: 'external_link.change_attached',
            payload: { url: pull.url, number: pull.number, source: pull.source, branch: row.branch, started },
            actorId: input.actorId,
          })
          // It follows this one in that repository now: what it followed before there isn't listened to.
          for (const one of followed) {
            const stopped = yield* change('external_links', one.id, { listening: 0, updatedAt: at })
            yield* fact({
              projectId: one.projectId,
              aggregateType: 'external_link',
              aggregateId: one.id,
              revision: stopped,
              type: 'external_link.stopped_listening',
              payload: { attached: pull.url },
              actorId: input.actorId,
            })
          }
          // Nothing of it goes by a Ship, so nothing is held for one.
          if (guarded && row.heldAt !== null) {
            const freed = yield* change('folders', row.folderId, { heldAt: null })
            yield* fact({
              projectId: task.projectId,
              aggregateType: 'folder',
              aggregateId: row.folderId,
              revision: freed,
              type: 'folder.hold_left',
              actorId: input.actorId,
            })
          }
          if (started || row.branched === 0) {
            const branched = yield* change('folders', row.folderId, {
              baseCommit: base,
              ...(row.branched === 0 ? { branchedAt: at } : {}),
            })
            yield* fact({
              projectId: task.projectId,
              aggregateType: 'folder',
              aggregateId: row.folderId,
              revision: branched,
              type: 'folder.branched',
              payload: { from: row.branch, to: row.branch, base, onto: tip, attached: pull.url },
              actorId: input.actorId,
            })
          }
          yield* indexTask(input.taskId)
          // Said as it is kept: one whose line failed would be refused to the person, and attached all the same.
          yield* addItem({ projectId: task.projectId, threadId: task.threadId }, 'notice', {
            source: 'runtime',
            severity: 'info',
            title: `Following ${name}${where}${wentTo}: ${pull.title}`,
          })
          // A chat on Scratch that follows a pull request now moves to the board.
          yield* offScratch(input.taskId)
          yield* touchCard(input.taskId)
          return id
        }),
      )
      const [link] = (yield* linksOf(input.taskId)).filter((one) => one.id === linkId)
      // News for its lead, read with its next turn: it needs nothing done now. It is attached whether or not that is told.
      if (link !== undefined)
        yield* dependencies
          .tellLead(
            link,
            [
              `This task follows ${name} on ${path.join('/')} now, "${pull.title}": ${pull.url}. ${started ? `Your branch ${row.branch} starts from its head now, with your own commits on top. ` : ''}read_pull_request reads it, reply_on_pull_request answers on it, and push_to_pull_request pushes your commits to its branch, or asks the person to, ${pull.source}.`,
            ],
            false,
            'note',
          )
          .pipe(Effect.catchCause((cause) => Effect.logWarning('Could not tell a lead which pull request its task follows now', cause)))
      yield* news(input.taskId)
      dependencies.wakeNow(input.taskId)
      return {
        kind: 'attached',
        change: { ...snapshot, linkId, product: host.product, listening: true },
        started,
        kept,
      } satisfies Attached
    })

  /**
   * Where a task's pull request on its fork closed, and its work went on
   * from the same branch into the repository the fork came from, by hand or
   * after the project said to send it there: the one pull request open
   * there from that branch is followed as if attached, which says so in the
   * thread. None, or several, and nothing changes: the person attaches one.
   * Nor where the task's branch has moved off its head: attaching it starts
   * from that head only on the person's word. What follows from listening
   * hearing it close (`saveClosed`), so given again after a restart: one the
   * task follows already is left as it is. Where its host couldn't say, it
   * is to look again (`LookAgain`).
   */
  const followUpstream = (closed: ChangeClosed): Effect.Effect<LookAgain | undefined, unknown, Store> =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      // A task done, or abandoned, follows nothing more: its host isn't asked.
      const [task] = yield* sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${closed.taskId}`
      if (task?.state !== 'open' && task?.state !== 'draft') return undefined
      const link = (yield* linksOf(closed.taskId)).find((one) => one.id === closed.linkId)
      if (link?.connectionId == null) return undefined
      const seen = yield* decodeSnapshot(link.snapshot)
      // Reopened since, and followed again.
      if (seen.state !== 'closed') return undefined
      const [worktree] = yield* sql<{ path: string; branch: string }>`
            SELECT w.path, w.branch FROM repository_changes c JOIN folders w ON w.id = c.folder_id
            WHERE c.pull_request_url = ${seen.url} AND w.task_id = ${closed.taskId} AND w.device_id = ${instance.deviceId}
            ORDER BY c.created_at DESC, c.rowid DESC LIMIT 1`
      if (worktree === undefined || !existsSync(worktree.path)) return undefined
      const fork = forkOf(yield* namedRemotes(worktree.path).pipe(Effect.orElseSucceed(() => [])))
      // On the fork, from a branch of the fork's own: one into the repository it came from already went where it goes.
      if (fork === null || !samePath(seen.repository, fork.fork.path)) return undefined
      if (seen.head != null && !samePath(seen.head, fork.fork.path)) return undefined
      const { host } = yield* connections.adapters(link.connectionId)
      if (host === undefined) return undefined
      const upstream = yield* host.repository(fork.upstream.path)
      const open = yield* host.findChanges(upstream, sourceOf(seen, worktree.branch), yield* host.repository(seen.repository))
      const [only] = open
      if (only === undefined || open.length > 1) return undefined
      // Followed already: by the person, or by a look given before a restart that stopped before it was done.
      const [followed] = yield* sql<{ id: string }>`
            SELECT id FROM external_links WHERE task_id = ${closed.taskId} AND kind = 'change' AND url = ${only.url} LIMIT 1`
      if (followed !== undefined) return undefined
      yield* attach({ taskId: closed.taskId, pullRequest: only.url, actorId: instance.systemId, upstream: true })
      return undefined
    }).pipe(
      Effect.catch((error) => {
        if (error instanceof ConnectorFailed && (error.reason === 'unreachable' || error.reason === 'rate_limited'))
          return Effect.as(
            Effect.logInfo('Could not look for the pull request a fork’s branch went to: it is looked for again').pipe(
              Effect.annotateLogs({ task: closed.taskId, reason: error.reason }),
            ),
            { retryAt: error.retryAt },
          )
        if (!(error instanceof AttachRefused)) return Effect.fail(error)
        const { why } = error.code
        // Another task's, or this one over: nothing is said in the thread, and the log says why. The rest are said as a
        // warning, as something to look into; what the host or git couldn't do now is tried again.
        const theirs = why === 'followed' || why === 'sent_to' || why === 'task_closed'
        const again = why === 'unfetched' || why === 'host_said' || why === 'not_there'
        return Effect.as(
          (theirs ? Effect.logInfo : Effect.logWarning)(`Not following the pull request a fork’s branch went to: ${error.message}`).pipe(
            Effect.annotateLogs({ task: closed.taskId, refused: why }),
          ),
          again ? {} : undefined,
        )
      }),
    )

  const stopListening = (taskId: string, url: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      for (const link of yield* linksOf(taskId)) {
        if (link.listening !== 1 || (yield* decodeSnapshot(link.snapshot)).url !== url) continue
        yield* sql.withTransaction(
          Effect.gen(function* () {
            const revision = yield* change('external_links', link.id, { listening: 0, updatedAt: yield* timestamp })
            yield* fact({
              projectId: link.projectId,
              aggregateType: 'external_link',
              aggregateId: link.id,
              revision,
              type: 'external_link.stopped_listening',
              actorId: instance.personId,
            })
          }),
        )
        yield* touchCard(taskId)
      }
      const under = yield* sql<{ id: string }>`
            SELECT id FROM conflict_resolutions WHERE task_id = ${taskId} AND pull_request_url = ${url} AND state IN ('resolving', 'checking')`
      for (const one of under) yield* dependencies.unfollowed(one.id)
    })

  /** A pull request as its host has it now, kept, in the caller's transaction. */
  const keepSeen = (link: LinkRow, snapshot: Snapshot, by: string, set: Readonly<Record<string, unknown>>) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const at = yield* timestamp
      const revision = yield* keepSnapshot(link.id, { snapshot, set: { updatedAt: at, ...set }, by })
      yield* fact({
        projectId: link.projectId,
        aggregateType: 'external_link',
        aggregateId: link.id,
        revision,
        type: 'external_link.seen',
        payload: { state: snapshot.state, draft: snapshot.draft, checks: snapshot.checks?.outcome ?? null },
        actorId: instance.systemId,
      })
      const pullRequestState = snapshot.state === 'open' ? (snapshot.draft ? 'draft' : 'ready') : snapshot.state
      yield* sql`UPDATE repository_changes SET pull_request_state = ${pullRequestState}, updated_at = ${at}, revision = revision + 1
            WHERE pull_request_url = ${snapshot.url} AND project_id = ${link.projectId}`
    })

  /** Saves what was seen of a change, and tells the card. */
  const saveSnapshot = (link: LinkRow, snapshot: Snapshot, by: string, set: Readonly<Record<string, unknown>> = {}) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* sql.withTransaction(keepSeen(link, snapshot, by, set))
      yield* touchCard(link.taskId)
    })

  /**
   * As `saveSnapshot`, for a pull request listening heard close on its host:
   * what follows is owed in the same transaction (`followUpstream`), so a
   * restart, or a look its host couldn't answer, doesn't lose it.
   */
  const saveClosed = (
    link: LinkRow,
    snapshot: Snapshot,
    by: string,
    set: Readonly<Record<string, unknown>> = {},
    beside: Effect.Effect<void, SqlError.SqlError | Schema.SchemaError | RowNotFound | RevisionConflict, Store> = Effect.void,
  ) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const followUps = yield* FollowUps
      let owed: Owed | undefined
      yield* Effect.gen(function* () {
        yield* sql.withTransaction(
          Effect.gen(function* () {
            yield* beside
            yield* keepSeen(link, snapshot, by, set)
            const [thread] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${link.taskId} AND kind = 'task'`
            if (thread !== undefined)
              owed = yield* followUps.owe(link.projectId, {
                _tag: 'ChangeClosed',
                threadId: thread.id,
                taskId: link.taskId,
                linkId: link.id,
              })
          }),
        )
        if (owed !== undefined) yield* followUps.release(owed)
      }).pipe(Effect.ensuring(Effect.suspend(() => (owed === undefined ? Effect.void : followUps.drop(owed)))))
      yield* touchCard(link.taskId)
    })

  /**
   * Whether a change is held by the one it is stacked on (a task is a
   * conversation plus parts, "A hold reaches up a stack"): a push sends a
   * branch's whole history, so one whose branch carries commits that wait
   * for Ship on a change below it is held as if they were its own. Worked
   * out from git each time, rather than kept: what the change below has
   * that its pull request doesn't, as far as this branch has taken it in.
   * When the one below was held, or null.
   */
  const heldBelow = (
    taskId: string,
    above: { readonly id: string; readonly path: string },
    depth = 0,
  ): Effect.Effect<string | null, unknown, Store> =>
    Effect.gen(function* () {
      if (depth > 8) return null
      const sql = yield* SqlClient.SqlClient
      const [below] = yield* sql<{ id: string; path: string; branch: string; heldAt: string | null; projectId: string }>`
            SELECT w.id, w.path, w.branch, w.held_at, w.project_id FROM folders w JOIN folders a ON a.id = ${above.id}
            WHERE w.task_id = ${taskId} AND w.binding_id = a.binding_id AND w.branch = a.toward AND w.id <> a.id
              AND w.reviewing IS NULL AND w.state <> 'cleaned'
            LIMIT 1`
      if (below === undefined) return null
      const held = below.heldAt ?? (yield* heldBelow(taskId, below, depth + 1))
      if (held === null || !existsSync(above.path)) return null
      const [open] = yield* sql<{ url: string; head: string | null }>`
            SELECT l.url, json_extract(l.snapshot, '$.headSha') AS head FROM repository_changes c
            JOIN external_links l ON l.url = c.pull_request_url AND l.kind = 'change' AND l.task_id = (SELECT task_id FROM folders WHERE id = c.folder_id)
            WHERE c.folder_id = ${below.id} ORDER BY l.created_at DESC LIMIT 1`
      // Never sent, all the branch below has waits with it.
      if (open === undefined) return held
      const sent = (yield* dependencies.sentTo(below.projectId, open.url)) ?? open.head
      if (sent === null) return held
      const met = yield* git(above.path, 'merge-base', 'HEAD', `refs/heads/${below.branch}`).pipe(Effect.orElseSucceed(() => ''))
      if (met === '') return null
      return (yield* commitsAhead(above.path, sent, met).pipe(Effect.orElseSucceed(() => 0))) > 0 ? held : null
    })

  /*
   * Changes the lead split, put back together or dropped (a task is a conversation plus parts, "Starting and splitting"),
   * and a task's only worktree moved down to a copy. Nothing is lost: what a folder hadn't committed is committed before it
   * goes, and every branch stays.
   */
  interface ChangeRow {
    readonly id: string
    readonly projectId: ProjectId
    readonly threadId: string | null
    readonly bindingId: string
    readonly name: string | null
    readonly path: string
    readonly branch: string
    /** 0 where it has no branch yet: its folder is a copy, detached where its work starts. */
    readonly branched: number
    readonly baseCommit: string | null
    /** The branch it works toward. */
    readonly base: string | null
    readonly toward: string | null
    readonly state: string
    readonly kind: string | null
    /** The tool that made its folder, where Althar didn't (workflow/tasks/elsewhere.ts): never removed, committed in or switched by Althar. */
    readonly madeBy: string | null
  }

  const changesOf = (taskId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      return yield* sql<ChangeRow>`
            SELECT w.id, w.project_id, (SELECT t.id FROM threads t WHERE t.task_id = w.task_id AND t.kind = 'task') AS thread_id,
              w.binding_id, w.name, w.path, w.branch, w.branched_at IS NOT NULL AS branched, w.base_commit, w.toward, w.state, w.kind,
              w.made_by, coalesce(w.toward, (SELECT b.default_base_ref FROM repository_bindings b WHERE b.id = w.binding_id), w.base_ref) AS base
            FROM folders w WHERE w.task_id = ${taskId} AND w.device_id = ${instance.deviceId} AND w.access = 'write'
              AND w.reviewing IS NULL AND w.state IN ('ready', 'away')
            ORDER BY w.created_at, w.rowid`
    })

  const findChange = (all: ReadonlyArray<ChangeRow>, asked: string) => {
    const wanted = asked.trim().toLowerCase()
    return all.find((one) => (one.name ?? '').toLowerCase() === wanted || one.branch.toLowerCase() === wanted)
  }

  const changeWords = (one: Pick<ChangeRow, 'name' | 'branch'>) => (one.name === null ? 'the task’s first change' : `“${one.name}”`)

  const madeElsewhere = (one: Pick<ChangeRow, 'name' | 'branch'>) =>
    new ToolRefused({
      message: `${changeWords(one)} is in a folder another tool made, which Althar leaves where it is: its branch stays the task's, and the folder is that tool's to remove.`,
    })

  /** Refuses where a submodule in a change's folder holds what is nowhere else: its repository would go with the folder. */
  const submodulesDone = (row: Pick<ChangeRow, 'path' | 'baseCommit' | 'name' | 'branch'>) =>
    Effect.gen(function* () {
      const left = yield* uncommittedInSubmodules(row.path)
      if (left.length > 0)
        return yield* new ToolRefused({
          message: `Commit and push what's changed in the submodules of ${changeWords(row)} first (${filesWord(left)}): they go with its folder.`,
        })
      if ((yield* commitsInSubmodules(row.path, row.baseCommit)) > 0)
        return yield* new ToolRefused({
          message: `A submodule in ${changeWords(row)} has commits pushed nowhere, which would go with its folder: push them first.`,
        })
    })

  /**
   * Refuses where a change's folder isn't on its branch: what is committed there isn't on the branch that stays, and would go
   * with the folder. A copy with no branch yet may go only with nothing in it, as no branch would keep that.
   */
  const onItsOwn = (row: Pick<ChangeRow, 'path' | 'name' | 'branch' | 'branched' | 'baseCommit'>) =>
    Effect.gen(function* () {
      const on = yield* currentBranch(row.path)
      // One that isn't there any more is on no branch too: git says so, as nothing in it can be put back.
      if (on === undefined) yield* commitOf(row.path, 'HEAD')
      if (row.branched === 0) {
        const isEmpty = (yield* uncommittedFiles(row.path)).length === 0 && (yield* commitOf(row.path, 'HEAD')) === row.baseCommit
        if (on === undefined && isEmpty) return
        return yield* new ToolRefused({
          message: `${changeWords(row)} has work of its own and no branch for it yet: it takes one as its lead’s turn ends, and then it goes.`,
        })
      }
      if (on !== row.branch)
        return yield* new ToolRefused({
          message: `${changeWords(row)}'s folder is on ${on ?? 'no branch'}, not on its branch, ${row.branch}: put it back there first.`,
        })
    })

  const commitLeftIn = (row: Pick<ChangeRow, 'path' | 'projectId' | 'threadId'>, message: string) =>
    Effect.gen(function* () {
      if ((yield* uncommittedFiles(row.path)).length === 0) return false
      yield* git(row.path, 'add', '-A')
      yield* gitWith(yield* committerIn(row.path, row), row.path, 'commit', '-q', '-m', message)
      yield* madeByAlthar(row.path)
      return true
    })

  const lineIn = (row: Pick<ChangeRow, 'projectId' | 'threadId'>, title: string, step?: Record<string, unknown>) =>
    row.threadId === null
      ? Effect.void
      : addItem({ projectId: row.projectId, threadId: row.threadId }, 'notice', {
          source: 'runtime',
          severity: 'info',
          title,
          description: null,
          ...(step === undefined ? {} : { step }),
        })

  // What became of a change of its task, which needs nothing of the lead now: read with its next turn, never starting one.
  const leadHears = (row: Pick<ChangeRow, 'threadId'>, body: string) =>
    Effect.gen(function* () {
      if (row.threadId === null) return
      yield* sessions
        .send({
          envelope: yield* envelope('thread.send', { threadId: row.threadId }),
          threadId: row.threadId,
          body,
          origin: 'system',
          quiet: true,
          note: true,
        })
        .pipe(Effect.ignore)
    })

  const pulledOf = (folderId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      return yield* sql<{ url: string; state: string | null }>`
            SELECT c.pull_request_url AS url, l.state AS state FROM repository_changes c
            LEFT JOIN external_links l ON l.url = c.pull_request_url AND l.kind = 'change' AND l.task_id = (SELECT task_id FROM folders WHERE id = c.folder_id)
            WHERE c.folder_id = ${folderId} AND c.pull_request_url IS NOT NULL`
    })

  const goneRow = (row: ChangeRow, type: string, payload: Readonly<Record<string, unknown>>, actorId: ActorId) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* sql.withTransaction(
        Effect.gen(function* () {
          const revision = yield* change('folders', row.id, { state: 'cleaned', cleanedAt: yield* timestamp, waitsFor: null })
          yield* fact({ projectId: row.projectId, aggregateType: 'folder', aggregateId: row.id, revision, type, payload, actorId })
        }),
      )
    })

  /**
   * Keep them together: one change's commits carried onto another of the task's, before either ships, cherry-picked onto
   * its branch in its folder; then the joined one's folder goes, and its branch stays. Refused where either has a pull
   * request, where either folder has what it hasn't committed, where a merge in the one joined was settled by hand, which its
   * commits alone don't have, or where the commits conflict, saying which files.
   */
  const joinChanges = (taskId: string, asked: string, intoAsked: string | null, actorId: ActorId) =>
    Effect.gen(function* () {
      const all = yield* changesOf(taskId)
      const from = findChange(all, asked)
      if (from === undefined || from.state !== 'ready')
        return yield* new ToolRefused({ message: `The task has no change “${asked}” here to keep together with another.` })
      // Into the change named; else the task's first, or, where that one has shipped, another that hasn't.
      const candidates = all.filter((one) => one.id !== from.id && one.bindingId === from.bindingId && one.state === 'ready')
      let into = intoAsked === null ? undefined : findChange(all, intoAsked)
      if (intoAsked === null)
        for (const one of [...candidates.filter((c) => c.name === null), ...candidates.filter((c) => c.name !== null)])
          if ((yield* pulledOf(one.id)).length === 0) {
            into = one
            break
          }
      if (into === undefined || into.id === from.id || into.bindingId !== from.bindingId || into.state !== 'ready')
        return yield* new ToolRefused({
          message: `Name the change of the task's to keep ${changeWords(from)} together with: one in the same repository.`,
        })
      // Joining takes the folder of the change joined away: never the person's own checkout, which is refused before its commits go.
      if (from.kind === 'checkout')
        return yield* new ToolRefused({ message: `${changeWords(from)} works Local: move it to a worktree first.` })
      if (from.madeBy !== null) return yield* madeElsewhere(from)
      for (const one of [from, into])
        if ((yield* pulledOf(one.id)).length > 0)
          return yield* new ToolRefused({
            message: `${changeWords(one)} has a pull request already: changes go together only before either ships.`,
          })
      for (const one of [from, into]) {
        // One that stays, with no branch yet, takes one for what it is given as its lead's turn ends.
        if (one === from || one.branched !== 0) yield* onItsOwn(one)
        const left = yield* leftIn(one.id, one.path)
        if (left.length > 0)
          return yield* new ToolRefused({ message: `Commit what's changed in ${changeWords(one)} first (${filesWord(left)}).` })
      }
      yield* submodulesDone(from)
      const head = yield* commitOf(from.path, 'HEAD')
      const start = from.baseCommit ?? (yield* git(from.path, 'merge-base', 'HEAD', into.branch))
      const before = yield* commitOf(into.path, 'HEAD')
      // Not what the other has, nor the commits of the branch it works toward, merged in since it started: they aren't its own.
      const toward = [`refs/heads/${from.base}`, `refs/remotes/${from.base}`, `refs/remotes/*/${from.base}`]
      const theirs = from.base === null ? '' : yield* git(from.path, 'for-each-ref', '--format=^%(objectname)', ...toward)
      const range = [`${start}..${head}`, `^${before}`, ...theirs.split('\n').filter((line) => line !== '')]
      const settled = yield* settledByHand(from.path, range)
      if (settled !== null)
        return yield* new ToolRefused({
          message: `A merge in ${changeWords(from)} was settled by hand${settled.length === 0 ? '' : ` in ${filesWord(settled)}`}, which its commits alone don't have: both stay as they were.`,
        })
      const own = (yield* git(from.path, 'rev-list', '--reverse', '--no-merges', ...range)).split('\n').filter((line) => line !== '')
      const back = git(into.path, 'reset', '-q', '--keep', before)
      const conflicted = yield* pickOnto(into.path, own, yield* committerIn(into.path, into)).pipe(
        Effect.onError(() => Effect.ignore(back)),
      )
      if (conflicted !== null) {
        yield* back
        return yield* new ToolRefused({
          message: `${changeWords(from)}'s commits conflict with ${changeWords(into)} in ${filesWord(conflicted)}: both stay as they were.`,
        })
      }
      // Its folder goes and its row says so with nothing bringing the folder back between (`withFolder`).
      yield* withFolder(
        taskId,
        whileItGoes(
          from.id,
          Effect.gen(function* () {
            if (from.path !== into.path) {
              const root = (yield* git(from.path, 'rev-parse', '--git-common-dir').pipe(Effect.orElseSucceed(() => ''))).replace(
                /\/\.git$/,
                '',
              )
              // What its setup started outside it is undone first, in it, as its repository's teardown says.
              // What it writes there meanwhile is committed: its branch stays.
              if (yield* tearDown(from.id)) yield* commitLeftIn(from, 'Work in progress, as its folder was torn down')
              yield* removeWorktree(root === '' ? into.path : root, from.path)
            }
            yield* goneRow(from, 'folder.joined', { into: into.id, commits: own.length }, actorId)
          }),
        ),
      )
      const named = from.name ?? from.branch
      yield* lineIn(
        from,
        `Kept together: ${named}'s ${commitsWord(own.length)} ${own.length === 1 ? 'is' : 'are'} on ${into.branch} now.`,
        {
          kind: 'joined',
          name: named,
          branch: into.branch,
          toward: null,
        },
      )
      yield* leadHears(
        from,
        `${changeWords(from)} is kept together with ${changeWords(into)}: its ${commitsWord(own.length)} ${own.length === 1 ? 'is' : 'are'} on ${into.branch}, in ${into.path}. Its folder went; its branch, ${from.branch}, stays. Work on it there from now on.`,
      )
      yield* touchCard(taskId)
    })

  /**
   * Drop it: a change's folder goes, what it hadn't committed committed first; its branch, and any pull request, stay, the
   * pull request followed no more. A branch the lead made in another change's folder gives that folder back to that change.
   */
  const dropChange = (taskId: string, asked: string, actorId: ActorId) =>
    Effect.gen(function* () {
      const all = yield* changesOf(taskId)
      const row = findChange(all, asked)
      if (row === undefined || row.state !== 'ready') return yield* new ToolRefused({ message: `The task has no change “${asked}” here.` })
      if (row.kind === 'checkout')
        return yield* new ToolRefused({ message: `${changeWords(row)} works Local: move it to a worktree first.` })
      if (row.madeBy !== null) return yield* madeElsewhere(row)
      const others = all.filter((one) => one.id !== row.id && one.state === 'ready')
      // The folder another change left, as the lead made this branch there: it goes back to that change, clean or not at all.
      const left = all.find((one) => one.id !== row.id && one.state === 'away' && one.path === row.path)
      if (others.length === 0 && left === undefined)
        return yield* new ToolRefused({
          message: `${changeWords(row)} is the task's only change: its lead needs a folder. Remove the task's worktree instead, which keeps its branch.`,
        })
      yield* onItsOwn(row)
      if (left === undefined) yield* submodulesDone(row)
      const committed = yield* commitLeftIn(row, 'Work in progress, as its change was dropped')
      // Its folder goes, or back to the change that left it, and its row says so with nothing bringing the folder back
      // between (`withFolder`).
      yield* withFolder(
        taskId,
        whileItGoes(
          row.id,
          Effect.gen(function* () {
            if (left !== undefined) {
              yield* git(row.path, 'switch', '--quiet', left.branch)
              const sql = yield* SqlClient.SqlClient
              yield* sql.withTransaction(
                Effect.gen(function* () {
                  const revision = yield* change('folders', left.id, { state: 'ready' })
                  yield* fact({
                    projectId: left.projectId,
                    aggregateType: 'folder',
                    aggregateId: left.id,
                    revision,
                    type: 'folder.back',
                    payload: { from: row.id },
                    actorId,
                  })
                }),
              )
            } else {
              const root = (yield* git(row.path, 'rev-parse', '--git-common-dir').pipe(Effect.orElseSucceed(() => ''))).replace(
                /\/\.git$/,
                '',
              )
              if (yield* tearDown(row.id)) yield* commitLeftIn(row, 'Work in progress, as its folder was torn down')
              yield* removeWorktree(root, row.path)
            }
            yield* goneRow(row, 'folder.dropped', { committed }, actorId)
          }),
        ),
      )
      for (const pulled of yield* pulledOf(row.id))
        if (pulled.state === 'open') yield* stopListening(taskId, pulled.url).pipe(Effect.ignore)
      const named = row.name ?? row.branch
      const stays = row.branched !== 0
      yield* lineIn(row, `Dropped ${named}: its folder went${stays ? `, ${row.branch} stays` : ''}.`, {
        kind: 'dropped',
        name: named,
        branch: row.branch,
        toward: null,
      })
      yield* leadHears(
        row,
        `${changeWords(row)} was dropped: its folder went${committed ? ', what it hadn’t committed committed first' : ''}${stays ? `, and its branch, ${row.branch}, stays` : ''}. Its work isn't the task's any more; start it again with start_change if it is needed.`,
      )
      yield* touchCard(taskId)
    })

  /**
   * A task's only worktree removed, as its folder part's Remove says while it runs: it moves down to a copy, detached
   * where its work starts from, what it hadn't committed committed on its branch first, which stays. Its lead carries on in
   * the same folder, told so, and takes a branch again where it writes.
   */
  const leaveWorktree = (taskId: string, actorId: ActorId) =>
    Effect.gen(function* () {
      const all = (yield* changesOf(taskId)).filter((one) => one.state === 'ready')
      const [row] = all
      if (row === undefined) return yield* new ToolRefused({ message: 'The task has no worktree here to remove.' })
      if (all.length > 1) return yield* new ToolRefused({ message: 'The task has several changes: name the one to drop.' })
      if (row.kind === 'checkout') return yield* new ToolRefused({ message: 'The task works Local: move it to a worktree first.' })
      if (row.madeBy !== null) return yield* madeElsewhere(row)
      if (row.branched === 0) return yield* new ToolRefused({ message: 'The task has no worktree here to remove.' })
      yield* onItsOwn(row)
      const committed = yield* commitLeftIn(row, 'Work in progress, as the task’s worktree was removed')
      const base = row.baseCommit ?? (yield* commitOf(row.path, 'HEAD'))
      yield* git(row.path, 'switch', '--quiet', '--detach', base)
      const sql = yield* SqlClient.SqlClient
      yield* sql.withTransaction(
        Effect.gen(function* () {
          const revision = yield* change('folders', row.id, { branchedAt: null })
          yield* fact({
            projectId: row.projectId,
            aggregateType: 'folder',
            aggregateId: row.id,
            revision,
            type: 'folder.to_copy',
            payload: { branch: row.branch, committed },
            actorId,
          })
        }),
      )
      yield* lineIn(row, `The worktree is a copy now: ${row.branch} stays, with all its work.`)
      yield* leadHears(
        row,
        `The task's worktree was removed: ${row.path} is a copy now, detached where the work started, and ${row.branch} keeps all of it${committed ? ', what you hadn’t committed committed first' : ''}. Where you write again, Althar makes the task a branch where it stands.`,
      )
      yield* touchCard(taskId)
    })

  /**
   * A task's change here that a branch to work toward moves, in each repository it writes in: made and at work, a copy
   * with no branch yet (a quick task's, a prototype's), or a worktree still to be made, as a drafted or planned task's.
   * Never the person's checkout once a Local task has given it back. Its first with no name.
   */
  const towardRows = (taskId: string, changeName: string | null) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      return yield* sql<{
        id: string
        projectId: ProjectId
        threadId: string
        path: string
        branch: string
        state: string
        branched: number
        toward: string | null
        towardAsked: string | null
        towardAskedId: string | null
        baseCommit: string | null
        heldAt: string | null
        repository: string
        base: string | null
        changeTarget: string | null
        name: string
      }>`
            SELECT w.id, w.project_id, (SELECT t.id FROM threads t WHERE t.task_id = w.task_id AND t.kind = 'task') AS thread_id,
              w.path, w.branch, w.state, w.branched_at IS NOT NULL AS branched, w.toward, w.toward_asked, w.toward_asked_id,
              w.base_commit, w.held_at, l.path AS repository, b.default_base_ref AS base, b.change_target, b.display_name AS name
            FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
            JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = w.device_id
            WHERE w.task_id = ${taskId} AND w.device_id = ${instance.deviceId} AND w.access = 'write' AND w.reviewing IS NULL
              AND w.state IN ('ready', 'preparing') AND w.returned_at IS NULL AND w.name IS ${changeName}
            ORDER BY b.created_at, b.rowid`
    })

  /**
   * A task's change pointed at another branch, asked and nothing more: its folders keep the branch asked for
   * (`toward_asked`, as `refs/heads/<name>`, so a branch named `origin/topic` stays that one; empty for the default) and
   * the ask's own id, which Runs moves them by behind the call (workflow/runs/runCheckouts.ts): once its lead's turn ends,
   * or at once where its lead asked (`atOnce`). Nothing of the remote is read here, so it answers at once: only that the
   * task has the change, and that git takes the name. Null where it works toward that already, with nothing else asked;
   * else the ask's id and the branch as it is said.
   */
  const askToward = (taskId: string, asked: string | null, changeName: string | null, actorId: ActorId) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const rows = yield* towardRows(taskId, changeName)
      const [first] = rows
      if (first === undefined)
        return yield* new ToolRefused({
          message:
            changeName === null
              ? 'The task has no repository here to work toward a branch in.'
              : `The task has no change “${changeName}” here: list_tasks names its changes.`,
        })
      const named = branchName(asked ?? '')
      if (named !== '' && (yield* gitOutcome(first.repository, 'check-ref-format', '--branch', named)).code !== 0)
        return yield* new ToolRefused({ message: `“${named}” isn’t a name git takes for a branch: nothing changed.` })
      const moving = rows.filter((row) => row.towardAskedId !== null || row.toward !== (named === '' ? null : named))
      if (moving.length === 0) return null
      const id = randomUUID()
      yield* sql.withTransaction(
        Effect.forEach(
          moving,
          (row) =>
            Effect.gen(function* () {
              const revision = yield* change('folders', row.id, {
                towardAsked: named === '' ? '' : `refs/heads/${named}`,
                towardAskedId: id,
              })
              yield* fact({
                projectId: row.projectId,
                aggregateType: 'folder',
                aggregateId: row.id,
                revision,
                type: 'folder.toward_asked',
                payload: { toward: named === '' ? null : named, ask: id },
                actorId,
              })
            }),
          { discard: true },
        ),
      )
      return { id, branch: named === '' ? branchName(first.base ?? '') || 'its default branch' : named }
    })

  /**
   * Whether each branch an ask names is there to work toward, fetched now: what Runs looks at as soon as it is asked, while
   * its lead's turn may still run, so a branch the host hasn't got is said at once. Nothing where the ask was let go.
   */
  const checkToward = (taskId: string, changeName: string | null, ask: string) =>
    Effect.gen(function* () {
      for (const row of yield* towardRows(taskId, changeName)) {
        if (row.towardAskedId !== ask) continue
        const toward = yield* towardIn({ ...row, workToward: null }, row.towardAsked ?? '')
        if (toward === row.toward) continue
        const { remote, base } = yield* startOf({ ...row, toward })
        if (!(yield* hasBranch(row.repository, base, remote))) return yield* new BranchNotFound({ branch: base, repository: row.name })
      }
    })

  /** An ask to work toward a branch let go, done or given up: in one statement, only where no later ask took its place. */
  const towardSettled = (taskId: string, changeName: string | null, ask: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* sql`
        UPDATE folders SET toward_asked = NULL, toward_asked_id = NULL, revision = revision + 1
        WHERE task_id = ${taskId} AND device_id = ${instance.deviceId} AND name IS ${changeName} AND toward_asked_id = ${ask}`
    })

  /** Where a change works toward now, as its lines say it. */
  const towardWords = (row: { readonly toward: string | null; readonly base: string | null }) =>
    row.toward ?? row.base ?? 'its default branch'

  /** The ask let go of one folder as it moves, in the move's own transaction: only where no later ask took its place. */
  const askDone = (folderId: string, ask: string) =>
    Effect.flatMap(
      SqlClient.SqlClient,
      (sql) => sql`
        UPDATE folders SET toward_asked = NULL, toward_asked_id = NULL
        WHERE id = ${folderId} AND toward_asked_id = ${ask}`,
    )

  /*
   * A task's change moved to the branch an ask names (`askToward`), at whatever stage: a worktree still to be made is
   * made from it; a copy with no branch yet moves there; a branch is rebased, or, pushed, its own commits picked onto a
   * fresh one, whose pull request is marked to open (`toward_opening`) in the same transaction. Its own commits are what
   * it has past where it started; each it rewrites is kept beside its copy (`rewritten`), so the mark of what its last
   * review read moves with it, and the next review reads only what came since. An ask a later one took the place of
   * moves nothing (`superseded`): the later one is moved in its turn. Where the branch was fetched just now (`fetched`),
   * nothing is fetched again, so a hold on its lead's turns lasts only as long as git here takes.
   */
  const retarget = (
    taskId: string,
    changeName: string | null,
    request: { readonly ask: string; readonly commitLeft: boolean; readonly fetched: boolean },
  ) =>
    // Its checkouts held, as giving one back holds them, from the look at where each folder is until git is done with it.
    holdingCheckoutsOf(taskId, retargetHeld(taskId, changeName, request))

  const retargetHeld = (
    taskId: string,
    changeName: string | null,
    request: { readonly ask: string; readonly commitLeft: boolean; readonly fetched: boolean },
  ) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const rows = (yield* towardRows(taskId, changeName)).filter((row) => row.towardAskedId === request.ask)
      const said: Array<string> = []
      const conflicts: Array<string> = []
      const opens: Array<string> = []
      if (rows.length === 0) {
        // Its ask still kept, by a folder that is no longer the task's to move (gone, given back): said so, never waited on.
        const [kept] = yield* sql<{ id: string }>`
            SELECT id FROM folders WHERE task_id = ${taskId} AND device_id = ${instance.deviceId} AND name IS ${changeName}
              AND toward_asked_id = ${request.ask} LIMIT 1`
        if (kept !== undefined)
          return yield* new ToolRefused({ message: `${changeName ?? 'The task’s change'} has no folder here to move any more.` })
        return { said, opens, conflicts, superseded: true }
      }
      let moved = 0
      /** A line in the task's thread, said of what moved. */
      const noticed = (row: (typeof rows)[number], title: string) =>
        row.threadId === null
          ? Effect.void
          : addItem({ projectId: row.projectId, threadId: row.threadId }, 'notice', { source: 'runtime', severity: 'info', title })
      /** Where a change works toward, and starts from, now: with the fact of it, and its ask let go. */
      const pointed = (row: (typeof rows)[number], toward: string | null, set: Readonly<Record<string, unknown>>) =>
        sql.withTransaction(
          Effect.gen(function* () {
            const revision = yield* change('folders', row.id, { toward, ...set })
            yield* fact({
              projectId: row.projectId,
              aggregateType: 'folder',
              aggregateId: row.id,
              revision,
              type: 'folder.toward_set',
              payload: { toward },
              actorId: instance.systemId,
            })
            yield* askDone(row.id, request.ask)
          }),
        )
      for (const row of rows) {
        const toward = yield* towardIn({ ...row, workToward: null }, row.towardAsked ?? '')
        if (toward === row.toward) continue
        const { remote, base } = yield* startOf({ ...row, toward })
        if (!(yield* hasBranch(row.repository, base, remote, !request.fetched)))
          return yield* new BranchNotFound({ branch: base, repository: row.name })
        // Its worktree not made yet, as a drafted or planned task's: it is made from the new branch, as its plan's would be.
        if (row.state !== 'ready') {
          yield* pointed(row, toward, {})
          moved += 1
          said.push(`${row.name} works toward ${base} now: its worktree starts from it.`)
          yield* noticed(row, said.at(-1) ?? '')
          continue
        }
        // Only the folder as the task left it: on its branch, or, with none yet, detached. Anything else (a rebase stopped
        // halfway, a branch switched to by hand) stays as it is, said so, with nothing staged, committed or moved.
        const on = yield* currentBranch(row.path)
        if (on !== (row.branched === 0 ? undefined : row.branch))
          return yield* new ToolRefused({
            message: `${row.name}’s folder is ${on === undefined ? 'on no branch' : `on ${on}`}, not ${row.branched === 0 ? 'detached where it started' : `on its branch, ${row.branch}`}: it stays as it is until it is back there.`,
          })
        // A copy with no branch yet keeps what it hasn't committed as it moves, where git can carry it; a branch has it
        // committed first, where whoever asked isn't its lead, which can commit it itself.
        const left = row.branched === 0 ? [] : yield* leftIn(row.id, row.path)
        if (left.length > 0 && !request.commitLeft)
          return yield* new ToolRefused({ message: `Commit what's changed in ${row.name} first (${filesWord(left)}): then it moves.` })
        if (left.length > 0) {
          yield* git(row.path, 'add', '-A', '--', ...left)
          yield* gitWith(
            yield* committerIn(row.path, row),
            row.path,
            'commit',
            '-q',
            '-m',
            `Work in progress, as the task moved to work toward ${base}`,
          )
          yield* madeByAlthar(row.path)
        }
        const { baseRef, baseCommit } = yield* startCommitOf(row.repository, base, remote, !request.fetched)
        const head = yield* commitOf(row.path, 'HEAD')
        // A copy with no branch yet (a quick task's, a prototype's), nothing of it committed: it moves to where the new
        // branch is, what git ignores (its scratch folder, its setup's files) staying as it is.
        if (row.branched === 0) {
          if (row.baseCommit !== null && head !== row.baseCommit)
            return yield* new ToolRefused({
              message: `${row.name} has commits of its own and no branch for them yet: it takes one as its lead’s turn ends, and then it moves.`,
            })
          // Never over a file git ignores here that the new branch tracks, a setup's or the scratch folder's: refused, said so.
          yield* git(row.path, 'switch', '--quiet', '--no-overwrite-ignore', '--detach', baseCommit)
          yield* pointed(row, toward, { baseRef, baseCommit })
          moved += 1
          said.push(`${row.name} works toward ${base} now: its copy starts from it.`)
          yield* noticed(row, said.at(-1) ?? '')
          continue
        }
        const from = row.baseCommit ?? head
        const own = (yield* git(row.path, 'rev-list', '--reverse', '--no-merges', `${from}..${head}`))
          .split('\n')
          .filter((line) => line !== '')
        const [open] = yield* sql<{ id: string; url: string; number: number }>`
              SELECT l.id, l.url, json_extract(l.snapshot, '$.number') AS number FROM external_links l
              JOIN repository_changes c ON c.pull_request_url = l.url
              WHERE c.folder_id = ${row.id} AND l.kind = 'change' AND l.listening = 1
                AND l.state = 'open'
                AND coalesce(json_extract(l.snapshot, '$.source'), ${row.branch}) = ${row.branch}
              ORDER BY l.created_at DESC LIMIT 1`
        let branch = row.branch
        let stopped: Array<string> = []
        if (open === undefined) {
          // Nothing pushed: the branch is rebased onto the new one, its commits written as the person's or Althar's. A conflict
          // stops it there, for the lead to finish; anything else puts it back as it was.
          const rebased = yield* gitOutcomeWith(yield* committerIn(row.path, row), row.path, 'rebase', '--onto', baseCommit, from)
          if (rebased.code !== 0) {
            stopped = namesOf((yield* gitOutcome(row.path, 'diff', '--name-only', '--diff-filter=U', '-z')).stdout)
            if (stopped.length === 0) {
              yield* gitOutcome(row.path, 'rebase', '--abort')
              return yield* new ToolRefused({
                message: `${row.name} couldn’t be rebased onto ${base}, so it still works toward ${towardWords(row)}, as it was.`,
              })
            }
            conflicts.push(...stopped)
          }
        } else {
          // Pushed: its pull request can't change its history, so its own commits go onto a fresh branch from the new one.
          let fresh = `${row.branch}-2`
          for (let n = 3; yield* branchExists(row.path, fresh); n += 1) fresh = `${row.branch}-${n}`
          yield* git(row.path, 'checkout', '-q', '-b', fresh, baseCommit)
          const back = Effect.andThen(
            Effect.ignore(git(row.path, 'checkout', '-q', row.branch)),
            Effect.ignore(git(row.path, 'branch', '-D', fresh)),
          )
          const conflicted = yield* pickOnto(row.path, own, yield* committerIn(row.path, row)).pipe(Effect.onError(() => back))
          if (conflicted !== null) {
            yield* back
            // Put back as it was: nothing is left for its lead to resolve, which `conflicts` is for, and `said` says why.
            said.push(
              `${row.name} still works toward ${row.toward ?? row.base ?? 'its default branch'}: its commits conflict with ${base} in ${filesWord(conflicted)}.`,
            )
            continue
          }
          branch = fresh
        }
        moved += 1
        const now = yield* commitOf(row.path, 'HEAD')
        const copies =
          stopped.length > 0
            ? []
            : (yield* git(row.path, 'rev-list', '--reverse', '--no-merges', `${baseCommit}..${now}`))
                .split('\n')
                .filter((line) => line !== '')
        const rewritten = copies.length === own.length ? Object.fromEntries(own.map((old, index) => [old, copies[index] ?? ''])) : {}
        yield* sql.withTransaction(
          Effect.gen(function* () {
            const revision = yield* change('folders', row.id, { toward, baseRef, baseCommit, branch })
            yield* fact({
              projectId: row.projectId,
              aggregateType: 'folder',
              aggregateId: row.id,
              revision,
              type: 'folder.toward_set',
              payload: { toward, from: row.branch, branch, rewritten, ...(open === undefined ? {} : { left: open.url }) },
              actorId: instance.systemId,
            })
            // The old pull request stays open on its host, for the person to close: Althar follows it no more. The new one is
            // marked to open, with the move, so a restart before it has opens it all the same.
            if (open !== undefined) {
              yield* change('external_links', open.id, { listening: 0, updatedAt: yield* timestamp })
              if (row.heldAt === null) yield* sql`UPDATE folders SET toward_opening = 1 WHERE id = ${row.id}`
            }
            yield* askDone(row.id, request.ask)
          }),
        )
        if (open !== undefined) {
          if (row.heldAt === null) opens.push(row.id)
          said.push(
            `${row.name} works toward ${base} now, on ${branch}: its ${commitsWord(own.length)} cherry-picked from ${row.branch}. PR #${open.number} still goes into ${row.toward ?? row.base ?? 'its default branch'}: close it once the new one is open.`,
          )
        } else
          said.push(
            stopped.length === 0
              ? `${row.name} works toward ${base} now: its ${commitsWord(own.length)} rebased onto it.`
              : `${row.name} works toward ${base} now, but rebasing onto it stopped on conflicts in ${filesWord(stopped)}.`,
          )
        if (left.length > 0) said.push(`${said.pop() ?? ''} What it hadn’t committed went in first, as a work in progress.`)
        if (row.threadId !== null)
          yield* addItem({ projectId: row.projectId, threadId: row.threadId }, 'notice', {
            source: 'runtime',
            severity: stopped.length === 0 ? 'info' : 'warning',
            title: said.at(-1) ?? '',
          })
      }
      // Nothing moved, each kept where it was for its conflicts: refused, so whoever asked keeps the branch they named, and why.
      if (moved === 0 && said.length > 0) return yield* new ToolRefused({ message: said.join(' ') })
      yield* touchCard(taskId)
      return { said, opens, conflicts, superseded: false }
    })

  return {
    attach,
    dropChange,
    followUpstream,
    heldBelow,
    issuesChanged,
    joinChanges,
    keptOpenOf,
    leaveWorktree,
    lineIn,
    publish,
    takeUpAtStart,
    takeUpIn,
    onItsBranches,
    retarget,
    stillMoving,
    askToward,
    checkToward,
    towardSettled,
    saveClosed,
    saveSnapshot,
    stopListening,
  }
}
