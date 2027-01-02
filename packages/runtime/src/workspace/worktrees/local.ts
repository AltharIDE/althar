import { existsSync, statSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'

import type { CheckoutAnswer, CheckoutAsk, OtherTask, WorksIn } from '@althar/contracts'
import type { ActorId, ProjectId } from '@althar/domain'
import { Effect, Option, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { bringBackFor, withFolder } from './bringBack'
import {
  type Checkout,
  giveBack,
  holdupOf,
  isClean,
  listed,
  type Midway,
  overwrittenBy,
  readCheckout,
  switched,
  switchRefused,
  takeCheckout,
  untrackedOf,
} from './checkouts'
import { RuntimeConfig } from '../../store/instance/config'
import { makeScratch } from './firstWrite'
import { there } from '../../kit/files/there'
import { makeKeyedLock } from '../../kit/background/keyedLock'
import {
  branchExists,
  changedFiles,
  commitOf,
  currentBranch,
  forgetGone,
  git,
  gitExactly,
  gitOutcome,
  gitWith,
  gitWithInput,
  madeByAlthar,
  uncommittedFiles,
  untrackedFiles,
} from '../../kit/git/git'
import { ALTHAR, committerIdentity } from '../../kit/git/commitIdentity'
import { commitsInSubmodules, uncommittedWhole } from '../../kit/git/submodules'
import { Instance } from '../../store/instance/instance'
import { branchName, prepareWorktree, startCommitOf, towardHere } from '../projects/projects'
import { startOf } from '../projects/startsFrom'
import { onRemote } from '../../kit/git/forks'
import { change, fact, timestamp } from '../../store/records/records'
import { addItem } from '../../store/threads/threads'
import { blockersOf } from '../tasks/waits'
import { whileItGoes } from '../launches/settingUp'
import { tearDown } from '../launches/teardowns'
import { removeWorktree } from './removal'

/*
 * Local tasks (ADR-091). A task works either in worktrees of its own, as
 * before, or Local, in each of its repositories' own checkouts here, where
 * the person works. A Local task's folder is the checkout itself
 * (`folders.kind = 'checkout'`): planned, it waits there, `preparing`,
 * until its plan starts; then it takes the checkout, which makes its branch
 * there and checks it out, and it holds it until it is settled, when the
 * checkout goes back to the branch it was on. One task holds a checkout at a
 * time. Althar never switches a checkout with changes not committed: it asks
 * the person (`checkout` calls), and never stashes, resets or cleans.
 *
 * Where it works can change until it starts: a plan's choice moves its
 * folder between a worktree and the checkout as its first step begins, so
 * nothing waits on git while the person decides, and a worktree made for a
 * draft that then starts Local goes, unused.
 *
 * A checkout is the folder it is, whatever names it (`checkoutKey`): two
 * projects may add the same one, and still only one task holds it. A settled
 * task holds it until everything of it has stopped (`atWork`), and the
 * person's answer holds for the one checkout they were asked about, as it was
 * then (`CheckoutConsent`).
 */

/** A task's folder in one of its repositories, as Local reads it. */
export interface Spot {
  readonly id: string
  readonly projectId: ProjectId
  readonly taskId: string
  readonly threadId: string
  readonly bindingId: string
  readonly name: string
  readonly bindingSlug: string
  readonly projectSlug: string
  readonly taskSlug: string
  readonly title: string
  readonly taskState: string
  /** Whether its project was removed: its task is over here, as a settled one is. */
  readonly removed: number
  /** The checkout, Local; null for a worktree. */
  /** Local, the person's checkout; `adopted`, a folder another tool made, which Althar never moves, rewinds or removes; else null. */
  readonly kind: 'checkout' | 'adopted' | null
  readonly state: string
  readonly path: string
  readonly branch: string
  /** Whether it has its branch already: a quick task's worktree has none until its lead first changes the repository. */
  readonly branched: number
  readonly baseCommit: string | null
  readonly returnsTo: string | null
  readonly returnedAt: string | null
  /** The repository's own checkout here. */
  readonly repository: string
  readonly base: string | null
  readonly changeTarget: string | null
  /** Where it started from, as git names it: origin/main, upstream/release/0.8.0. */
  readonly baseRef: string
  /** The branch its work goes into (ADR-093); null for the default branch. */
  readonly toward: string | null
  /** Where a running task is moving, while something holds the move: a worktree, or the checkout. */
  readonly movingTo: 'worktree' | 'checkout' | null
  /** The change it is, by name, where the task has several; null for its first. */
  readonly change: string | null
}

const SPOT = `
  SELECT w.id, w.project_id, w.task_id, h.id AS thread_id, w.binding_id, b.display_name AS name, b.slug AS binding_slug,
    p.slug AS project_slug, k.slug AS task_slug, k.title, k.state AS task_state, p.archived_at IS NOT NULL AS removed,
    -- A folder another tool made (Elsewhere.ts) is never moved, rewound or removed: none of what follows takes it for a worktree of Althar's.
    CASE WHEN w.made_by IS NULL THEN w.kind ELSE 'adopted' END AS kind, w.state, w.path, w.branch, w.branched_at IS NOT NULL AS branched,
    w.base_commit, w.returns_to, w.returned_at, l.path AS repository, b.default_base_ref AS base, b.change_target, w.base_ref, w.toward,
    w.moving_to, w.name AS change
  FROM folders w
  JOIN repository_bindings b ON b.id = w.binding_id
  JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = w.device_id
  JOIN tasks k ON k.id = w.task_id
  JOIN projects p ON p.id = w.project_id
  JOIN threads h ON h.task_id = w.task_id AND h.kind = 'task'`

/** A task's folders here that it writes in, in its project's order of repositories. */
export const spotsOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    return yield* sql<Spot>`${sql.unsafe(SPOT)}
      WHERE w.task_id = ${taskId} AND w.device_id = ${instance.deviceId} AND w.access = 'write'
      ORDER BY b.created_at, b.rowid`
  })

/** A folder as it stands now, by its id. */
const spotById = (id: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [spot] = yield* sql<Spot>`${sql.unsafe(SPOT)} WHERE w.id = ${id}`
    return spot ?? null
  })

/**
 * A checkout as the folder it is, whatever path names it: its device and
 * inode, so the same folder added to two projects, or by a link or in
 * another case, is one checkout; its resolved path where those can't be read.
 */
export const checkoutKey = (path: string) => {
  try {
    const { dev, ino } = statSync(path, { bigint: true })
    return ino === 0n ? resolve(path) : `${dev}:${ino}`
  } catch {
    return resolve(path)
  }
}

/**
 * One at a time for each checkout: taking it, and giving it back, read
 * again under the lock, so the loop that gives settled tasks' checkouts back
 * and a task that asks for one never both act on what they read before.
 */
const checkoutLocks = makeKeyedLock()
const lockingCheckouts = <A, E, R>(paths: ReadonlyArray<string>, effect: Effect.Effect<A, E, R>): Effect.Effect<A, E, R> =>
  [...new Set(paths.map(checkoutKey))]
    .toSorted()
    .reduceRight<Effect.Effect<A, E, R>>((inner, key) => checkoutLocks.withLock(key, inner), effect)

/**
 * The checkouts of a task's repositories here, held while something changes its folders in place (pointed at another
 * branch to work toward, workflow/changes/changePublishing.ts): as taking one and giving one back hold them, so a Local
 * task's checkout is never given back between a look at the branch it is on and git's work on it.
 */
export const holdingCheckoutsOf = <A, E, R>(taskId: string, effect: Effect.Effect<A, E, R>) =>
  Effect.flatMap(spotsOf(taskId), (spots) =>
    lockingCheckouts(
      spots.map((spot) => spot.repository),
      effect,
    ),
  )

/**
 * The checkouts, then the task's folders, held while its folders move
 * between a worktree and its checkout: a worktree removed for the move,
 * before its row says the task is in the checkout, is never taken for one
 * deleted by hand and brought back meanwhile (bringBack.ts).
 */
const lockingFor = <A, E, R>(taskId: string, paths: ReadonlyArray<string>, effect: Effect.Effect<A, E, R>) =>
  lockingCheckouts(paths, withFolder(taskId, effect))

/**
 * The tasks with something of theirs still at work here: an agent, in a turn
 * or not, or a settling that hasn't finished stopping what they ran. A
 * settled task's checkout is its own until it has none (Runs passes it).
 */
export type AtWork = Effect.Effect<ReadonlySet<string>>
const nobodyAtWork: AtWork = Effect.succeed(new Set())

const settledState = (state: string) => state === 'done' || state === 'abandoned'
/** Whether a folder's task is over: settled, or its project removed. */
const overHere = (spot: Spot) => settledState(spot.taskState) || spot.removed === 1

/** Whether a task works Local: any of its folders here is its repository's checkout. */
export const worksLocal = (taskId: string) => Effect.map(spotsOf(taskId), (spots) => spots.some((spot) => spot.kind === 'checkout'))

/**
 * Checkouts here that tasks other than `taskId` hold, in any project, a
 * removed one too: taken and not given back, settled or not, oldest first.
 * A removed project's task holds its checkout until all of it has stopped,
 * as a settled one does; then it goes back, or is let go as it is.
 */
const holding = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    return yield* sql<Spot>`${sql.unsafe(SPOT)}
      WHERE w.device_id = ${instance.deviceId} AND w.kind = 'checkout' AND w.state = 'ready' AND w.returned_at IS NULL
        AND w.task_id <> ${taskId}
      ORDER BY w.created_at, w.rowid`
  })

/** The tasks of a project that have its repositories' checkouts here, or are to take them: what removing it stops first (Api's RemoveProject). */
export const localTasksIn = (projectId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    const rows = yield* sql<{ taskId: string }>`
      SELECT DISTINCT task_id FROM folders
      WHERE project_id = ${projectId} AND device_id = ${instance.deviceId} AND kind = 'checkout' AND returned_at IS NULL`
    return rows.map((row) => row.taskId)
  })

/**
 * The task that holds a repository's checkout here, other than `taskId`, in
 * whichever project added it: one that took it and hasn't given it back,
 * settled or not. A settled one whose checkout stays on its branch, for
 * changes the person hasn't committed, holds it until they are.
 */
export const holderOf = (repository: string, taskId: string) =>
  Effect.gen(function* () {
    const key = checkoutKey(repository)
    return (yield* holding(taskId)).find((one) => checkoutKey(one.repository) === key) ?? null
  })

/** Who works Local now in any of a task's repositories' checkouts, other than it, from any project: what it would wait for there. */
export const localTakenFor = (taskId: string) =>
  Effect.gen(function* () {
    const keys = new Set((yield* spotsOf(taskId)).map((spot) => checkoutKey(spot.repository)))
    if (keys.size === 0) return null
    const holder = (yield* holding(taskId)).find((one) => keys.has(checkoutKey(one.repository)))
    return holder === undefined ? null : ({ taskId: holder.taskId, title: holder.title } satisfies OtherTask)
  })

/* ---- Moving a task that hasn't started between a worktree and the checkout ---- */

/** Says a line across a task's thread about its checkout, as a folder's going and coming back is said (ADR-056). */
const say = (spot: Pick<Spot, 'projectId' | 'threadId'>, title: string, description: string | null = null) =>
  addItem({ projectId: spot.projectId, threadId: spot.threadId }, 'notice', {
    source: 'runtime',
    severity: 'info',
    title,
    description,
    role: 'folder',
  })

const record = (spot: Spot, set: Readonly<Record<string, unknown>>, type: string, payload?: unknown) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    yield* sql.withTransaction(
      Effect.gen(function* () {
        const revision = yield* change('folders', spot.id, set)
        yield* fact({
          projectId: spot.projectId,
          aggregateType: 'folder',
          aggregateId: spot.id,
          revision,
          type,
          ...(payload === undefined ? {} : { payload }),
          actorId: instance.systemId,
        })
      }),
    )
  })

/**
 * A task's own folder, its repositories' worktrees side by side in it: where
 * its first worktree here already is, so one made later sits beside it even
 * where the person has since chosen another place for task folders; else
 * under where task folders go now.
 */
const taskFolderOf = (spot: Spot) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    const config = yield* RuntimeConfig
    const [made] = yield* sql<{ path: string }>`
      SELECT path FROM folders
      WHERE task_id = ${spot.taskId} AND device_id = ${instance.deviceId} AND id <> ${spot.id}
        AND kind IS NULL AND made_by IS NULL AND state <> 'cleaned'
      ORDER BY created_at, rowid LIMIT 1`
    return made === undefined ? join(config.worktreeRoot, spot.projectSlug, spot.taskSlug) : dirname(made.path)
  })

/**
 * A planned Local folder becomes a worktree of its own, made now from
 * where the task starts, as one made with the task would be. Set up before
 * its lead's first turn, as any worktree is (Setups.ready).
 */
export const toWorktree = (spot: Spot) =>
  Effect.gen(function* () {
    const { remote, base } = yield* startOf(spot)
    const worktree = join(yield* taskFolderOf(spot), spot.bindingSlug)
    const made = yield* prepareWorktree(spot.repository, base, { worktree, branch: spot.branch }, remote, spot.branched === 0)
    if (spot.toward !== null) yield* towardHere(spot.repository, spot.toward, remote)
    yield* record(
      spot,
      {
        kind: null,
        state: 'ready',
        path: made.worktree,
        branch: made.branch,
        baseRef: made.baseRef,
        baseCommit: made.baseCommit,
        returnsTo: null,
        returnedAt: null,
        setup: null,
      },
      'folder.ready',
      { ...made, worksIn: 'worktree' },
    )
  })

/** What a worktree holds that would go with its folder, as its thread says it; null where nothing would. */
const heldIn = ({ path, baseCommit }: Pick<Spot, 'path' | 'baseCommit'>) =>
  Effect.gen(function* () {
    // Said outright, as a repository's config can have `status` leave new files and a submodule's changes out.
    const changed = yield* gitExactly(
      path,
      'status',
      '--porcelain',
      '-z',
      '--no-renames',
      '--untracked-files=normal',
      '--ignore-submodules=none',
    )
    const said = changed
      .split('\0')
      .filter((line) => line !== '')
      .map((line) => line.slice(3))
    // And what a submodule's own config, or its not being checked out, keeps git from saying.
    const files = said.length > 0 ? said : yield* uncommittedWhole(path)
    if (files.length > 0) return `${listed(files)} ${files.length === 1 ? 'has' : 'have'} uncommitted changes there`
    // `--all` would count this worktree's own HEAD.
    const commits = yield* git(path, 'rev-list', '--max-count=1', 'HEAD', '--not', '--glob=refs/*')
    if (commits !== '') return 'It has commits on no branch'
    // A worktree keeps its submodules' repositories for itself.
    return (yield* commitsInSubmodules(path, baseCommit)) === 0 ? null : 'A submodule in it has commits pushed nowhere'
  })

/**
 * Removes a task's worktree as the task works Local, where nothing in it
 * would go with it: a draft's is taken to be unused by its branch alone, and
 * one a running task moves from by what it held a moment before. One that
 * holds anything stays where it is, on the disk and in git's list, as does
 * one git won't remove: what its thread is told then, else null.
 */
const letGo = (spot: Spot) =>
  Effect.gen(function* () {
    if (!there(spot.path)) return null
    const unknown = 'Git couldn’t remove it'
    const held = yield* heldIn(spot).pipe(Effect.orElseSucceed(() => unknown))
    const why =
      held ??
      (yield* removeWorktree(spot.repository, spot.path).pipe(
        Effect.as(null),
        Effect.catch((failed) => Effect.as(Effect.logWarning('Could not remove a task’s worktree as it works Local', failed), unknown)),
      ))
    if (why === null) return null
    return { title: `${spot.name}: its worktree stays`, description: `${why}. It is at ${spot.path}, for you to look through and remove.` }
  })

/**
 * A worktree made with a draft that starts Local goes, unused: its folder,
 * and its branch where nothing was committed on it. The folder is the
 * checkout from now on, waiting to be taken. One that holds anything stays
 * as it is, with its branch, and the task's thread says where.
 */
export const toCheckout = (spot: Spot) => whileItGoes(spot.id, goesUnused(spot))

const goesUnused = (spot: Spot) =>
  Effect.gen(function* () {
    if (existsSync(spot.path)) yield* tearDown(spot.id)
    const stays = yield* letGo(spot)
    if (stays === null && spot.branched === 1 && spot.baseCommit !== null && (yield* branchExists(spot.repository, spot.branch))) {
      const tip = yield* commitOf(spot.repository, spot.branch).pipe(Effect.option)
      if (Option.isSome(tip) && tip.value === spot.baseCommit) yield* git(spot.repository, 'branch', '-D', spot.branch).pipe(Effect.ignore)
    }
    yield* record(spot, { kind: 'checkout', state: 'preparing', path: spot.repository, setup: null }, 'folder.planned', {
      worksIn: 'checkout',
    })
    if (stays !== null) yield* say(spot, stays.title, stays.description)
  })

/**
 * A worktree made with a draft whose branch to work toward changed on its
 * plan card (ADR-093): unused, it moves to where the task starts now, the
 * branch with it, keeping the files its setup made, which git ignores. One
 * whose task waited for other tasks (workspace/tasks/waits.ts) moves up to its base as it is
 * now, fetched, so it starts with what they merged meanwhile.
 */
export const retarget = (spot: Spot) =>
  Effect.gen(function* () {
    const { remote, base } = yield* startOf(spot)
    const moved = branchName(spot.baseRef, [remote]) !== base
    if (!moved && (yield* blockersOf(spot.taskId)).length === 0) return
    const { baseRef, baseCommit } = yield* startCommitOf(spot.repository, base, remote)
    if (!moved && baseCommit === spot.baseCommit) return
    yield* git(spot.path, 'reset', '-q', '--keep', baseCommit)
    if (spot.toward !== null) yield* towardHere(spot.repository, spot.toward, remote)
    yield* record(spot, { baseRef, baseCommit }, 'folder.retargeted', { baseRef, baseCommit, toward: spot.toward })
  })

/* ---- Taking a checkout, and giving it back ---- */

/** A repository's checkout as the person was asked about it: the folder, and what it was on and at. */
export interface CheckoutSeen {
  readonly spotId: string
  readonly branch: string | null
  readonly head: string
}

/**
 * The person's answer about one repository's checkout, as it was when they
 * were asked. It holds for that checkout only: waiting, while it still has
 * changes not committed; switching it, or starting from its branch, while it
 * is still on that branch at that commit. Anything else is asked again.
 */
export interface CheckoutConsent extends CheckoutSeen {
  readonly holdup: CheckoutAsk['holdup']
  readonly answer: Exclude<CheckoutAnswer, 'worktree'>
}

/** Where a task stands as its first step would begin: placed where it works, or waiting, and why. */
export type Placed =
  | { readonly kind: 'ready' }
  /** Another task works in the checkout. */
  | { readonly kind: 'taken'; readonly by: OtherTask }
  /** The person is asked first: the checkout has changes not committed, or is on a branch of their own; `seen` is what their answer holds for. */
  | { readonly kind: 'asks'; readonly ask: CheckoutAsk; readonly seen: CheckoutSeen }
  /** The person chose to wait until the checkout's changes are committed, or the step of git's it is in the middle of is finished. */
  | { readonly kind: 'changes'; readonly repository: string; readonly midway?: Midway }
  /** git won't switch the checkout to where the task starts over files it doesn't track there: the first it named (DEV-322). */
  | { readonly kind: 'overwrites'; readonly repository: string; readonly files: ReadonlyArray<string> }

/**
 * Gives a settled task's checkout back: to the branch it was on, where it is
 * clean and still on the task's branch. Not while anything of the task is
 * still at work (`held`): settling stops its agents and what they ran first.
 * With changes not committed it stays, said in the task's thread the first
 * time (`told`). One the person switched themselves is left where they put it.
 * A removed project's task gives its checkout back as a settled one does;
 * with changes, there is no thread left to say so in, so it is let go as it
 * is (`left`), and the next task that wants it asks the person about them.
 */
export const giveBackSpot = (spot: Spot, told: (spot: Spot) => boolean = () => false, atWork: AtWork = nobodyAtWork) =>
  lockingCheckouts([spot.repository], givingBack(spot, told, atWork))

const givingBack = (was: Spot, told: (spot: Spot) => boolean, atWork: AtWork) =>
  Effect.gen(function* () {
    const spot = yield* spotById(was.id)
    if (spot === null || spot.kind !== 'checkout' || spot.state !== 'ready' || spot.returnedAt !== null) return 'back' as const
    // Opened again, or still stopping: it is the task's yet. Read under the lock, as nothing starts a settled task's agent.
    if (!overHere(spot) || (yield* atWork).has(spot.taskId)) return 'held' as const
    const returnsTo = yield* returnsToOf(spot)
    const gave = yield* giveBack(spot.repository, spot.branch, returnsTo)
    if ((gave.kind === 'changes' || gave.kind === 'overwrites') && spot.removed === 1) {
      yield* record(spot, { returnedAt: yield* timestamp }, 'folder.returned', { to: returnsTo, moved: false, left: true })
      return 'left' as const
    }
    if (gave.kind === 'changes' || gave.kind === 'overwrites') {
      const one = gave.files.length === 1
      if (!told(spot))
        yield* say(
          spot,
          `${spot.name} stays on ${spot.branch}`,
          gave.kind === 'changes'
            ? `${listed(gave.files)} ${one ? 'has' : 'have'} uncommitted changes. It goes back to ${shortRef(returnsTo)} once they’re committed.`
            : `Going back to ${shortRef(returnsTo)} would overwrite ${listed(gave.files)}, which git doesn’t track. It goes back once ${one ? 'it’s' : 'they’re'} moved or removed.`,
        )
      return 'changes' as const
    }
    yield* record(spot, { returnedAt: yield* timestamp }, 'folder.returned', { to: returnsTo, moved: gave.kind === 'moved' })
    if (gave.kind === 'back') {
      // What the task made there and didn't commit stays, as files git doesn't track: named, so it isn't lost track of.
      const made = yield* madeHere(spot.id, spot.repository)
      yield* say(
        spot,
        `${spot.name} is back on ${shortRef(returnsTo)}`,
        made.length === 0
          ? null
          : `${listed(made)}, made while the task worked here and not committed, ${made.length === 1 ? 'stays' : 'stay'} in your checkout.`,
      )
    }
    return 'back' as const
  })

/** Where a checkout goes back to: where it was, or its default branch where that branch was deleted meanwhile. */
const returnsToOf = (spot: Spot) =>
  Effect.gen(function* () {
    const was = spot.returnsTo ?? spot.base ?? 'main'
    const there = (yield* gitOutcome(spot.repository, 'rev-parse', '--verify', '-q', `${was}^{commit}`)).code === 0
    return there ? was : (spot.base ?? 'main')
  })

/** A commit, as a branch it went back to may be, short; a branch as it is. */
const shortRef = (ref: string) => (/^[0-9a-f]{40,64}$/.test(ref) ? ref.slice(0, 7) : ref)

/** What a checkout is on, in words: its branch, or the commit it is detached at. */
const onOf = (checkout: Checkout) => checkout.branch ?? checkout.head.slice(0, 7)

/**
 * Places a task where its plan says, as its first step begins (ADR-091).
 * A worktree: a planned Local folder becomes one now, and a checkout it took
 * already, moved to a worktree while it waited to start, is left for one, or
 * waited for where git won't switch it. Local: a worktree
 * made with its draft goes, and it takes each of its repositories' checkouts,
 * unless another task holds one (`taken`; a settled one only until all of it
 * has stopped, `atWork`), or one has changes not committed or is on a branch
 * of the person's own, which the person is asked about (`asks`), one
 * repository at a time, or answered for that checkout as it still is
 * (`consents`). Nothing is taken until every checkout can be: a task never
 * holds one while it waits for another.
 */
export const place = (
  taskId: string,
  worksIn: WorksIn,
  consents: ReadonlyArray<CheckoutConsent> = [],
  told?: (spot: Spot) => boolean,
  atWork: AtWork = nobodyAtWork,
) =>
  Effect.flatMap(spotsOf(taskId), (spots) =>
    lockingFor(
      taskId,
      spots.map((spot) => spot.repository),
      placing(taskId, worksIn, consents, told ?? (() => false), atWork),
    ),
  )

const placing = (
  taskId: string,
  worksIn: WorksIn,
  consents: ReadonlyArray<CheckoutConsent>,
  told: (spot: Spot) => boolean,
  atWork: AtWork,
) =>
  Effect.gen(function* () {
    if (worksIn === 'worktree') {
      const waits = yield* leaving(taskId)
      if (waits !== null) return waits
      for (const spot of yield* spotsOf(taskId))
        if (spot.kind === 'checkout' && spot.state === 'preparing') yield* toWorktree(spot)
        else if (spot.kind === null && spot.state === 'ready' && !(yield* begun(spot))) yield* retarget(spot)
      return { kind: 'ready' } as Placed
    }
    for (const spot of yield* spotsOf(taskId))
      if (spot.kind === null && spot.state === 'ready' && spot.returnedAt === null && !(yield* begun(spot))) yield* toCheckout(spot)
      else if (spot.kind === 'checkout' && spot.state === 'ready') yield* heldStill(spot)
    const waiting = (yield* spotsOf(taskId)).filter((spot) => spot.kind === 'checkout' && spot.state === 'preparing')
    // First, whether each can be taken, changing nothing.
    const taking: Array<{
      readonly spot: Spot
      readonly start: string
      readonly baseRef: string
      readonly remote: string
      readonly was: Checkout
    }> = []
    for (const spot of waiting) {
      const holder = yield* holderOf(spot.repository, taskId)
      // One settled, or of a removed project, all of it stopped: given back now where it can be, or let go as it is.
      const gave = holder !== null && overHere(holder) ? yield* givingBack(holder, told, atWork) : null
      const freed = gave === 'back' || gave === 'left'
      if (holder !== null && !freed) return { kind: 'taken', by: { taskId: holder.taskId, title: holder.title } } as Placed
      const was = yield* readCheckout(spot.repository)
      // Taken already, by this task, as Althar stopped before it said so: it is the task's.
      if (was.branch === spot.branch && (yield* branchExists(spot.repository, spot.branch))) {
        yield* record(spot, { state: 'ready', returnsTo: spot.base ?? 'main', branchedAt: yield* timestamp }, 'folder.taken')
        continue
      }
      const { remote, base } = yield* startOf(spot)
      const { baseRef, baseCommit } = yield* startCommitOf(spot.repository, base, remote)
      const holdup = holdupOf(was, base, baseCommit, spot.base === null ? [] : [spot.base])
      const seen: CheckoutSeen = { spotId: spot.id, branch: was.branch, head: was.head }
      // What the person answered about this checkout, while it is as it was when they were asked.
      const agreed = (about: CheckoutConsent['holdup']) =>
        consents.find(
          (one) =>
            one.spotId === spot.id && one.holdup === about && (about === 'changes' || (one.branch === was.branch && one.head === was.head)),
        )?.answer
      if (holdup?.kind === 'changes') {
        if (agreed('changes') === 'wait')
          return { kind: 'changes', repository: spot.name, ...(was.midway === null ? {} : { midway: was.midway }) } as Placed
        // Its files git tracks, by name; those it doesn't, which stay as they are, only counted (DEV-322).
        const ask: CheckoutAsk = {
          repository: spot.name,
          holdup: 'changes',
          files: holdup.files,
          branch: was.branch,
          base,
          ...(was.untracked.length === 0 ? {} : { untracked: untrackedOf(was.untracked) }),
          ...(was.midway === null ? {} : { midway: was.midway }),
        }
        return { kind: 'asks', ask, seen } as Placed
      }
      const onBranch = holdup?.kind === 'branch' ? agreed('branch') : undefined
      if (holdup?.kind === 'branch' && onBranch !== 'switch' && onBranch !== 'from_branch')
        return { kind: 'asks', ask: { repository: spot.name, holdup: 'branch', files: [], branch: holdup.branch, base }, seen } as Placed
      const start = onBranch === 'from_branch' ? was.head : baseCommit
      // Untracked files hold nothing back, but git won't switch over one where the task starts has: asked of git first, so it
      // waits until it's moved before anything is taken.
      const over = yield* switchRefused(spot.repository, start)
      if (over.length > 0) return { kind: 'overwrites', repository: spot.name, files: over } as Placed
      taking.push({ spot, start, baseRef, remote, was })
    }
    // Then each is taken: its branch made where the task starts, and checked out.
    for (const { spot, start, baseRef, remote, was } of taking) {
      const taken = yield* takeCheckout(spot.repository, spot.branch, start)
      if (spot.toward !== null) yield* towardHere(spot.repository, spot.toward, onRemote(baseRef, [remote])?.remote ?? 'origin')
      yield* record(
        spot,
        { state: 'ready', branch: taken.branch, baseRef, baseCommit: start, returnsTo: taken.returnsTo, branchedAt: yield* timestamp },
        'folder.taken',
        // What git didn't track there as it was taken: the person's, and what the task makes is told from them (`madeHere`).
        { branch: taken.branch, returnsTo: taken.returnsTo, untracked: was.untracked },
      )
      // A quick task's throwaway work goes where git ignores it, as in its own worktree.
      if (spot.branched === 0) yield* makeScratch(spot.repository)
      yield* say(spot, `${spot.name}: checked out ${taken.branch}`, `It was on ${onOf(was)}, and goes back when you settle this task.`)
    }
    return { kind: 'ready' } as Placed
  })

/**
 * A checkout a task took, looked at before its first step starts in it: it is the task's only while it is on the task's branch.
 * One given back, as a move out of it that was cut short did, or that the person switched, is taken again as any other, its
 * branch made anew where nothing is on it; with work on it, the task carries on in a worktree on that branch.
 */
const heldStill = (spot: Spot) =>
  Effect.gen(function* () {
    if ((yield* currentBranch(spot.repository)) === spot.branch) {
      if (spot.returnedAt !== null) yield* resettled(spot)
      return
    }
    const tip = yield* commitOf(spot.repository, spot.branch).pipe(Effect.option)
    if (Option.isSome(tip) && tip.value !== spot.baseCommit) return yield* ontoBranch(spot)
    if (Option.isSome(tip)) yield* git(spot.repository, 'branch', '-D', spot.branch).pipe(Effect.ignore)
    yield* record(spot, { state: 'preparing', returnsTo: null, returnedAt: null, movingTo: null, setup: null }, 'folder.planned', {
      worksIn: 'checkout',
    })
  })

/**
 * A task that took its checkouts and was moved to a worktree before its first step began leaves them, each back on what it was
 * on: what it waits for where one can't be left, as changes not committed there are the person's. Where nothing of the task has
 * run there, files git doesn't track are the person's too, and stay; what its lead made in an earlier turn goes with it.
 */
const leaving = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [worked] = yield* sql<{ one: number }>`
      SELECT 1 AS one FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
      WHERE t.task_id = ${taskId} AND t.kind = 'task' AND d.delivered_at IS NOT NULL LIMIT 1`
    for (const spot of yield* spotsOf(taskId)) if (givenBack(spot)) yield* resettled(spot)
    for (const spot of (yield* spotsOf(taskId)).filter(holdsCheckout)) {
      const { branch, midway, uncommitted } = yield* readCheckout(spot.repository)
      const made =
        worked !== undefined && branch === spot.branch && uncommitted.length === 0 ? yield* madeHere(spot.id, spot.repository) : []
      if (made.length > 0) yield* commitMade(spot, made)
      const stays = yield* outOfCheckout(spot, made)
      if (stays?.kind === 'overwrites') return { kind: 'overwrites', repository: spot.name, files: stays.files } as Placed
      if (stays !== null) return { kind: 'changes', repository: spot.name, ...(midway === null ? {} : { midway }) } as Placed
    }
    return null
  })

/**
 * The checkouts a task took and no longer wants, given back as its plan changes, while its first step still waits (`waits`,
 * read once they are held, as the step may begin meanwhile): one that can't be yet is looked at again, and as it starts.
 */
export const leaveCheckouts = <E, R>(taskId: string, waits: Effect.Effect<boolean, E, R>) =>
  Effect.flatMap(spotsOf(taskId), (spots) =>
    lockingFor(
      taskId,
      spots.map((spot) => spot.repository),
      Effect.gen(function* () {
        if (yield* waits) yield* leaving(taskId)
      }),
    ),
  )

/** The person's checkout, taken: the task's still, or given back. */
const wasCheckout = (spot: Spot) => spot.kind === 'checkout' && spot.state === 'ready'

/** The person's checkout, taken and not given back. */
const holdsCheckout = (spot: Spot) => wasCheckout(spot) && spot.returnedAt === null

/** The files git didn't track in a checkout as a task took it, as its take kept them; null where it kept none, as before DEV-322. */
const untrackedAtTake = (folderId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const takes = yield* sql<{ payload: string | null }>`
      SELECT payload FROM record_events
      WHERE aggregate_type = 'folder' AND aggregate_id = ${folderId} AND type IN ('folder.taken', 'folder.moved')
      ORDER BY rowid DESC`
    for (const take of takes) {
      const kept = Schema.decodeUnknownOption(Schema.fromJsonString(TakeKept))(take.payload ?? '')
      if (Option.isSome(kept)) return kept.value.untracked
    }
    return null
  })
const TakeKept = Schema.Struct({ untracked: Schema.Array(Schema.String) })

/**
 * What a Local task made in its checkout and didn't commit: files git doesn't track there now that it didn't as the task took
 * it. Untracked files never hold a task (DEV-322), but its own aren't lost track of: a move to a worktree takes them, and giving
 * the checkout back names those left.
 */
export const madeHere = (folderId: string, path: string) =>
  Effect.gen(function* () {
    const before = yield* untrackedAtTake(folderId)
    if (before === null) return []
    const had = new Set(before)
    return (yield* untrackedFiles(path)).filter((file) => !had.has(file))
  })

/**
 * What a task left in its folder that isn't committed: in a worktree of its own, all of it; in the person's checkout, Local,
 * what git tracks and what the task made there, never the files the person has there that git doesn't track (DEV-322).
 */
export const leftIn = (folderId: string, path: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ kind: string | null }>`SELECT kind FROM folders WHERE id = ${folderId}`
    if (row?.kind !== 'checkout') return yield* uncommittedFiles(path)
    return [...new Set([...(yield* changedFiles(path)), ...(yield* madeHere(folderId, path))])].toSorted()
  })

/** Whether a task's worktree has seen work: anything committed on its branch past where it started. */
const begun = (spot: Spot) =>
  Effect.gen(function* () {
    if (spot.branched === 0 || spot.baseCommit === null) return false
    const tip = yield* commitOf(spot.repository, spot.branch).pipe(Effect.option)
    return Option.isSome(tip) && tip.value !== spot.baseCommit
  })

/** Whether any task holds a checkout here, or is taking one: what the checkouts are looked at again for, every few seconds (Runs). */
export const checkoutsHeld = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const instance = yield* Instance
  const [one] = yield* sql<{ id: string }>`
    SELECT id FROM folders WHERE device_id = ${instance.deviceId} AND kind = 'checkout' AND returned_at IS NULL LIMIT 1`
  return one !== undefined
})

/** The tasks here that hold a checkout, taken and not given back. */
export const tasksHolding = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const instance = yield* Instance
  const rows = yield* sql<{ taskId: string }>`
    SELECT DISTINCT task_id FROM folders
    WHERE device_id = ${instance.deviceId} AND kind = 'checkout' AND state = 'ready' AND returned_at IS NULL`
  return rows.map((row) => row.taskId)
})

/** Checkouts settled tasks still hold, a removed project's tasks too, to give back: as they settle, or whose changes kept them on their task's branch. */
export const settledHolding = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const instance = yield* Instance
  return yield* sql<Spot>`${sql.unsafe(SPOT)}
    WHERE w.device_id = ${instance.deviceId} AND w.kind = 'checkout' AND w.state = 'ready' AND w.returned_at IS NULL
      AND (k.state IN ('done', 'abandoned') OR p.archived_at IS NOT NULL)`
})

/**
 * A settled Local task opened again whose checkout went back: it carries on
 * in a worktree of its own, on its branch, so nothing switches the person's
 * checkout under them again. One whose checkout never went back carries on
 * there. `when` says when it went back, as its thread is told.
 */
export const reopenedSpot = (spot: Spot, when = 'when it was settled') =>
  spot.kind !== 'checkout' || spot.returnedAt === null ? Effect.void : ontoBranch(spot, when)

/** A worktree on a task's branch, its checkout given back already: its folder from here on. */
const ontoBranch = (spot: Spot, when = 'when it moved') =>
  Effect.gen(function* () {
    const folder = yield* taskFolderOf(spot)
    let worktree = join(folder, spot.bindingSlug)
    for (let n = 2; existsSync(worktree); n += 1) worktree = `${join(folder, spot.bindingSlug)}-${n}`
    yield* forgetGone(spot.repository, worktree, spot.branch)
    yield* git(spot.repository, 'worktree', 'add', worktree, spot.branch)
    yield* record(spot, { kind: null, path: worktree, returnsTo: null, returnedAt: null, movingTo: null, setup: null }, 'folder.restored', {
      worksIn: 'worktree',
    })
    yield* say(spot, `${spot.name}: carries on in a worktree`, `On ${spot.branch}, as your checkout went back ${when}.`)
  })

/** The person's checkout, given back while its task goes on: as its project was removed, or as a move out of it was cut short. */
const givenBack = (spot: Spot) => wasCheckout(spot) && spot.returnedAt !== null && !overHere(spot)

/** A checkout given back while its task goes on: still on the task's branch, it is the task's again; else a worktree on it. Whether that. */
const resettled = (spot: Spot, when?: string) =>
  Effect.gen(function* () {
    if ((yield* currentBranch(spot.repository)) !== spot.branch) {
      yield* ontoBranch(spot, spot.movingTo === null ? when : undefined)
      return true
    }
    yield* record(spot, { returnedAt: null, movingTo: null }, 'folder.taken', { branch: spot.branch, broughtBack: true })
    return false
  })

/**
 * A Local task of a project brought back (DEV-108), whose checkout went back
 * as the project was removed, or was let go as it was, or one whose move out
 * of its checkout was cut short once that had gone back: placed again before
 * its lead starts, so it never starts in the checkout as it is now, on
 * another branch, or another task's. A checkout still on the task's branch,
 * as one let go with changes is, is the task's again; else the task carries
 * on in a worktree of its own on its branch, as one reopened does. A settled
 * task's is left as it is. Whether any moved to a worktree, to be set up.
 */
export const placeBroughtBack = (taskId: string) =>
  Effect.gen(function* () {
    const spots = (yield* spotsOf(taskId)).filter(givenBack)
    if (spots.length === 0) return false
    return yield* lockingFor(
      taskId,
      spots.map((spot) => spot.repository),
      Effect.gen(function* () {
        let moved = false
        for (const was of spots) {
          // Read again under the lock: placed meanwhile, by another lead starting at once, it is as it is now.
          const spot = yield* spotById(was.id)
          if (spot === null || !givenBack(spot)) continue
          if (yield* resettled(spot, 'when the project was removed')) moved = true
        }
        return moved
      }),
    )
  })

/**
 * The folders of the task a thread is on, as an agent is to start on it: those removed come back (`bringBackFor`), and a
 * Local task of a project brought back is placed again (`placeBroughtBack`). The task's id where any came back or was made, to
 * be set up; else null.
 */
export const foldersBackFor = (threadId: string, actorId: ActorId) =>
  Effect.gen(function* () {
    const back = yield* bringBackFor(threadId, actorId)
    const sql = yield* SqlClient.SqlClient
    const [thread] = yield* sql<{ taskId: string | null }>`SELECT task_id FROM threads WHERE id = ${threadId}`
    if (thread?.taskId == null) return back
    return (yield* placeBroughtBack(thread.taskId)) ? thread.taskId : back
  })

/* ---- Moving a running task between a worktree and Local ---- */

/*
 * A running task moves between a worktree and Local between its lead's turns,
 * with its branch and its conversation (a task is a conversation plus parts,
 * "Moving between a worktree and Local"; the Handoff ADR-091 left unbuilt).
 * One change at a time is Local: the one moved, the task's first unless said.
 * Every Local rule stays: Althar never switches a checkout with changes not
 * committed, never switches it off a branch of the person's own without
 * asking, and never stashes, resets or cleans it. What holds a move is kept
 * on the folder (`moving_to`), said once, and tried again as the task's
 * lead finishes each turn, until the person calls it off.
 */

/** What a move did: moved; waiting, and why, in words; or a question for the person about their checkout, as it is now. */
export type Moved =
  | { readonly kind: 'moved' }
  | { readonly kind: 'waits'; readonly why: string }
  | { readonly kind: 'asks'; readonly ask: CheckoutAsk; readonly seen: { readonly branch: string | null; readonly head: string } }

/** The person's word to switch their checkout off a branch of their own, for the checkout as it was when they were asked. */
export interface MoveConsent {
  readonly branch: string | null
  readonly head: string
}

/** The folders of one change of a task: the one named, else its first. */
const changeSpots = (taskId: string, change: string | null) =>
  Effect.map(spotsOf(taskId), (spots) =>
    spots.filter((spot) => spot.state !== 'away' && spot.state !== 'cleaned' && (spot.change ?? null) === change),
  )

/** Keeps where a change is moving while something holds it, or clears it, said once in its thread when it starts to wait. */
const holdMove = (spot: Spot, to: 'worktree' | 'checkout' | null, why?: string, seen?: MoveConsent) =>
  Effect.gen(function* () {
    if (spot.movingTo === to) {
      // Waiting as it was, for the same reason: nothing new to keep or say.
      if (to === null) return
      const sql = yield* SqlClient.SqlClient
      const [last] = yield* sql<{ why: string | null; head: string | null }>`
        SELECT json_extract(payload, '$.why') AS why, json_extract(payload, '$.seen.head') AS head FROM record_events
        WHERE aggregate_type = 'folder' AND aggregate_id = ${spot.id} AND type = 'folder.move_waits'
        ORDER BY rowid DESC LIMIT 1`
      if (last !== undefined && last.why === (why ?? null) && last.head === (seen?.head ?? null)) return
    }
    yield* record(
      spot,
      { movingTo: to, ...(to === null && spot.kind === null ? { returnsTo: null } : {}) },
      to === null ? 'folder.move_dropped' : 'folder.move_waits',
      to === null ? {} : { to, why, ...(seen === undefined ? {} : { seen }) },
    )
    if (to !== null && why !== undefined && seen === undefined) yield* say(spot, why)
  })

/** Commits what a worktree has that isn't committed, on the task's branch, before it moves: nothing is left behind. */
const commitLeft = (spot: Spot) =>
  Effect.gen(function* () {
    if ((yield* uncommittedFiles(spot.path)).length === 0) return
    yield* git(spot.path, 'add', '-A')
    // What a submodule hasn't committed isn't the project's to commit: it stays where it is, and the worktree with it.
    if ((yield* git(spot.path, 'diff', '--cached', '--name-only', '--ignore-submodules=dirty', 'HEAD')) === '') return
    const message = 'Work in progress, as the task moved to Local'
    const { as, warning } = yield* committerIdentity(spot.path)
    if (warning !== null) yield* say(spot, warning)
    yield* gitWith(as, spot.path, 'commit', '-q', '-m', message).pipe(
      Effect.catch(() => gitWith(ALTHAR, spot.path, 'commit', '-q', '-m', message)),
    )
    yield* madeByAlthar(spot.path)
  })

/** Commits the files a task made in its checkout on its branch, there, before it moves to a worktree: nothing of its is left behind. */
const commitMade = (spot: Spot, made: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    // By name, as they are: nothing of the person's, staged or not, goes with them, and no name is read as a pattern.
    yield* gitWithInput(
      spot.repository,
      made.map((file) => `${file}\0`).join(''),
      '--literal-pathspecs',
      'add',
      '--pathspec-from-file=-',
      '--pathspec-file-nul',
    )
    const message = 'Work in progress, as the task moved to a worktree'
    const { as, warning } = yield* committerIdentity(spot.repository)
    if (warning !== null) yield* say(spot, warning)
    yield* gitWith(as, spot.repository, 'commit', '-q', '-m', message).pipe(
      Effect.catch(() => gitWith(ALTHAR, spot.repository, 'commit', '-q', '-m', message)),
    )
    yield* madeByAlthar(spot.repository)
  })

/** Switches a checkout back to what it was on: its branch, or the commit it was detached at. */
const switchTo = (path: string, was: Checkout) => (was.branch !== null ? switched(path, was.branch) : switched(path, '--detach', was.head))

/** A worktree that moves, and the checkout it moves to, as it is. */
interface Taking {
  readonly spot: Spot
  readonly was: Checkout
}

/** The branch a task's checkout goes back to where none is kept: the one its work goes into. */
const baseOf = (spot: Spot) => spot.toward ?? spot.base ?? 'main'

/**
 * What a checkout goes back to once the task it moves to is done with it: what it is on; or, on the task's branch already, as
 * a move cut short left it, what it was on then.
 */
const goesBackTo = ({ spot, was }: Taking) => (was.branch === spot.branch ? (spot.returnsTo ?? baseOf(spot)) : (was.branch ?? was.head))

/** Whether each checkout can be taken, changing nothing: a task never takes one while it waits for another. Else what holds the move. */
const takeable = (moving: ReadonlyArray<Spot>, taskId: string, consent: MoveConsent | undefined) =>
  Effect.gen(function* () {
    const taking: Array<Taking> = []
    for (const spot of moving) {
      const waits = (why: string) => Effect.as(holdMove(spot, 'checkout', why), { kind: 'waits', why } as const)
      const holder = yield* holderOf(spot.repository, taskId)
      if (holder !== null) return yield* waits(`Moves to Local once “${holder.title}” is done with ${spot.name}’s checkout.`)
      const was = yield* readCheckout(spot.repository)
      if (!isClean(was))
        return yield* waits(
          `Moves to Local once ${listed(was.uncommitted)} ${was.uncommitted.length === 1 ? 'is' : 'are'} committed in ${spot.name}’s checkout.`,
        )
      const base = baseOf(spot)
      const own = was.branch !== null && was.branch !== base && was.branch !== spot.base && was.branch !== spot.branch
      if (own && !(consent !== undefined && consent.branch === was.branch && consent.head === was.head)) {
        // Kept, so the task's header asks too: switch it, or stay in the worktree.
        const seen = { branch: was.branch, head: was.head }
        yield* holdMove(
          spot,
          'checkout',
          `${spot.name}’s checkout is on ${was.branch ?? ''}, a branch of yours: switch it to ${spot.branch}, or stay in the worktree?`,
          seen,
        )
        const ask: CheckoutAsk = { repository: spot.name, holdup: 'branch', files: [], branch: was.branch ?? '', base }
        return { kind: 'asks', ask, seen } as const
      }
      taking.push({ spot, was })
    }
    return taking
  })

/** Why a move waits over files git doesn't track in a checkout, which it won't switch over. */
const overWords = (spot: Spot, over: ReadonlyArray<string>) =>
  `Moves to Local once ${listed(over)}, which git doesn’t track in ${spot.name}’s checkout, ${over.length === 1 ? 'is' : 'are'} moved or removed.`

/**
 * Keeps on a worktree's folder that it moves, and what its checkout goes back to, before anything of either changes: cut
 * short, as Althar quits, the move is carried on by the next launch, from where it was.
 */
const keepMoving = (one: Taking) => {
  const { spot } = one
  const why = `Moves to Local as ${spot.name}’s checkout switches to ${spot.branch}.`
  return record(spot, { movingTo: 'checkout', returnsTo: goesBackTo(one) }, 'folder.move_waits', { to: 'checkout', why })
}

/**
 * Puts a worktree a move cut short left detached back on its branch, unless its checkout has the branch already: its lead
 * works on there until it moves. One detached at another commit is as its lead left it.
 */
const backOnBranch = (spot: Spot) =>
  Effect.gen(function* () {
    if (spot.movingTo !== 'checkout' || (yield* currentBranch(spot.path)) !== undefined) return
    if ((yield* currentBranch(spot.repository)) === spot.branch) return
    if ((yield* commitOf(spot.path, 'HEAD')) === (yield* commitOf(spot.path, spot.branch))) yield* switched(spot.path, spot.branch)
  })

/**
 * Switches each checkout to its task's branch, which its worktree lets go of first, detached where it is. Untracked files
 * hold nothing back, but git won't switch over one the branch has: refused, each goes back as it was, the move waits, and no
 * worktree has gone. What holds it, else null.
 */
const switchAll = (taking: ReadonlyArray<Taking>) =>
  Effect.gen(function* () {
    const taken: Array<Taking> = []
    for (const one of taking) {
      yield* switched(one.spot.path, '--detach')
      const tried = yield* Effect.result(switched(one.spot.repository, one.spot.branch))
      if (tried._tag === 'Success') {
        taken.push(one)
        continue
      }
      for (const back of [one, ...taken.toReversed()]) {
        if (back !== one) yield* switchTo(back.spot.repository, back.was)
        yield* switched(back.spot.path, back.spot.branch)
      }
      const over = overwrittenBy(tried.failure)
      if (over.length === 0) return yield* tried.failure
      const why = overWords(one.spot, over)
      yield* holdMove(one.spot, 'checkout', why)
      return { kind: 'waits', why } as const
    }
    return null
  })

/**
 * Moves a running change from its worktree to Local: what the worktree hasn't
 * committed is committed first; then, once the person's checkout is free and
 * clean, it switches to the task's branch, remembering where it was, and the
 * worktree folder goes. On a branch of the person's own, it asks first, and
 * their word holds while the checkout is as it was when they were asked.
 *
 * What takes long, undoing what the worktree's setup started, comes before the
 * checkout switches, and what the folder is now is kept as soon as it has: a
 * launch after one that quit meanwhile finds the checkout as it was, or
 * the task's, with what it goes back to.
 */
export const moveToLocal = (taskId: string, change: string | null = null, consent?: MoveConsent) =>
  Effect.flatMap(changeSpots(taskId, change), (before) =>
    lockingFor(
      taskId,
      before.map((spot) => spot.repository),
      Effect.gen(function* () {
        // One given back as a move out of it was cut short is in the checkout still, or in the worktree it was to have.
        for (const spot of yield* changeSpots(taskId, change)) if (givenBack(spot)) yield* resettled(spot)
        // Read again once the checkouts are held: a move that waited may have gone through since, from the loop that retries it.
        const spots = yield* changeSpots(taskId, change)
        const others = (yield* spotsOf(taskId)).filter((one) => one.kind === 'checkout' && (one.change ?? null) !== change)
        if (others.length > 0) return { kind: 'waits', why: 'Another change of this task works Local: one change at a time can.' } as Moved
        const moving = spots.filter((spot) => spot.kind === null && spot.state === 'ready')
        if (moving.length === 0) return { kind: 'moved' } as Moved
        for (const spot of moving) yield* backOnBranch(spot)
        for (const spot of moving) yield* commitLeft(spot)
        const first = yield* takeable(moving, taskId, consent)
        if (!Array.isArray(first)) return first as Moved
        // Asked of git before anything is torn down for nothing; asked again as each switches.
        for (const { spot } of first) {
          const over = yield* switchRefused(spot.repository, spot.branch)
          if (over.length === 0) continue
          const why = overWords(spot, over)
          yield* holdMove(spot, 'checkout', why)
          return { kind: 'waits', why } as Moved
        }
        const moves = Effect.gen(function* () {
          for (const one of first) yield* keepMoving(one)
          let taking = first
          // What each worktree's setup started outside it is undone, in it, before it goes. That has minutes: the person may
          // have used their checkout since, or called the move off.
          const torn = yield* Effect.forEach(first, ({ spot }) => tearDown(spot.id))
          if (torn.includes(true)) {
            const now = (yield* changeSpots(taskId, change)).filter((spot) => first.some((one) => one.spot.id === spot.id))
            if (now.some((spot) => spot.movingTo !== 'checkout')) return { kind: 'waits', why: 'Stays in its worktree.' } as Moved
            const again = yield* takeable(now, taskId, consent)
            if (!Array.isArray(again)) return again as Moved
            taking = again
            for (const one of taking) if (goesBackTo(one) !== one.spot.returnsTo) yield* keepMoving(one)
          }
          const waits = yield* switchAll(taking)
          if (waits !== null) return waits as Moved
          for (const one of taking) {
            const { spot, was } = one
            const returnsTo = goesBackTo(one)
            yield* record(
              spot,
              { kind: 'checkout', path: spot.repository, returnsTo, returnedAt: null, movingTo: null, setup: null },
              'folder.moved',
              // What git didn't track there as it was taken: the person's (`madeHere`).
              { to: 'checkout', from: spot.path, returnsTo, untracked: was.untracked },
            )
            yield* say(
              spot,
              `${spot.name}: checked out ${spot.branch}`,
              `It was on ${shortRef(returnsTo)}, and goes back when you settle this task.`,
            )
          }
          // Then each worktree goes, its branch in the checkout now.
          for (const { spot } of taking) {
            const stays = yield* letGo(spot)
            if (stays !== null) yield* say(spot, stays.title, stays.description)
          }
          return { kind: 'moved' } as Moved
        })
        // Each one's setup is stopped first, so nothing it starts comes up once it is torn down.
        return yield* first.reduce((inner, { spot }) => whileItGoes(spot.id, inner), moves)
      }),
    ),
  )

/**
 * Moves a running change from Local to a worktree of its own. The checkout
 * lets go of the task's branch first, since git lets one folder have it:
 * clean and still on it, it goes back to where it was; already on another,
 * the branch is free. With changes not committed, which are the person's,
 * the move waits and the task carries on in Local.
 */
export const moveToWorktree = (taskId: string, change: string | null = null) =>
  Effect.flatMap(changeSpots(taskId, change), (before) =>
    lockingFor(
      taskId,
      before.map((spot) => spot.repository),
      Effect.gen(function* () {
        // Read again once the checkouts are held, as a move to Local is.
        const spots = yield* changeSpots(taskId, change)
        // One cut short as its checkout had gone back already: the worktree it was to have.
        for (const spot of spots) if (givenBack(spot)) yield* resettled(spot)
        const moving = spots.filter(holdsCheckout)
        const onIt = new Set<string>()
        for (const spot of moving) {
          const now = yield* readCheckout(spot.repository)
          if (now.branch === spot.branch) onIt.add(spot.id)
          if (now.branch === spot.branch && !isClean(now)) {
            const why = `Moves to a worktree once ${listed(now.uncommitted)} ${now.uncommitted.length === 1 ? 'is' : 'are'} committed.`
            yield* holdMove(spot, 'worktree', why)
            return { kind: 'waits', why } as Moved
          }
        }
        for (const spot of moving) {
          // What the task made in the checkout and didn't commit goes with it, committed on its branch, as a move to Local
          // commits what its worktree left: untracked files never hold a move, and the task's own aren't left behind.
          const made = onIt.has(spot.id) ? yield* madeHere(spot.id, spot.repository) : []
          if (made.length > 0) yield* commitMade(spot, made)
          const stays = yield* outOfCheckout(spot, made, 'worktree')
          if (stays === null) continue
          const why =
            stays.kind === 'changes'
              ? 'Moves to a worktree once the checkout’s changes are committed.'
              : `Moves to a worktree once ${listed(stays.files)}, which git doesn’t track, ${stays.files.length === 1 ? 'is' : 'are'} moved or removed.`
          yield* holdMove(spot, 'worktree', why)
          return { kind: 'waits', why } as Moved
        }
        return { kind: 'moved' } as Moved
      }),
    ),
  )

/**
 * Moves one folder out of its checkout, which goes back to what it was on, to a worktree on the task's branch, with what it
 * `made`, committed there by now; or what keeps it in the checkout, nothing changed.
 */
const outOfCheckout = (spot: Spot, made: ReadonlyArray<string>, movingTo: 'worktree' | null = null) =>
  Effect.gen(function* () {
    const returnsTo = yield* returnsToOf(spot)
    // Changed since it was read, as by an agent still writing there: git refuses the switch, and the move waits.
    const gave = yield* giveBack(spot.repository, spot.branch, returnsTo).pipe(
      Effect.catchTag('GitFailed', () => Effect.succeed({ kind: 'changes', files: [] } as const)),
    )
    if (gave.kind === 'changes' || gave.kind === 'overwrites') return gave
    // Kept before the worktree is made: cut short here, the checkout is the person's, never taken for the task's still.
    yield* record(spot, { returnedAt: yield* timestamp, movingTo }, 'folder.returned', { to: returnsTo, moved: gave.kind === 'moved' })
    const root = join(yield* taskFolderOf(spot), spot.bindingSlug)
    let worktree = spot.change === null ? root : `${root}-${spot.branch.replaceAll('/', '-')}`
    for (let n = 2; existsSync(worktree); n += 1) worktree = `${root}-${n}`
    yield* forgetGone(spot.repository, worktree, spot.branch)
    yield* git(spot.repository, 'worktree', 'add', worktree, spot.branch)
    yield* record(spot, { kind: null, path: worktree, returnsTo: null, returnedAt: null, movingTo: null, setup: null }, 'folder.moved', {
      to: 'worktree',
      path: worktree,
      gave: gave.kind,
    })
    const came =
      made.length === 0
        ? ''
        : ` ${listed(made)}, which it made in your checkout and hadn’t committed, ${made.length === 1 ? 'is' : 'are'} committed on ${spot.branch} and came with it.`
    yield* say(
      spot,
      `${spot.name}: carries on in a worktree`,
      `${gave.kind === 'back' ? `On ${spot.branch}; your checkout is back on ${shortRef(returnsTo)}.` : `On ${spot.branch}.`}${came}`,
    )
    return null
  })

/** Keeps a move that waits for something other than the checkout, such as the lead's turn, said once. */
export const waitMove = (taskId: string, change: string | null, to: 'worktree' | 'checkout', why: string) =>
  Effect.gen(function* () {
    for (const spot of yield* changeSpots(taskId, change)) yield* holdMove(spot, to, why)
  })

/** Calls off a move that waits: the change stays where it is. */
export const dropMove = (taskId: string) =>
  Effect.gen(function* () {
    for (const spot of yield* spotsOf(taskId)) if (spot.movingTo !== null) yield* holdMove(spot, null)
  })

/** The tasks here with a move that waits, and where to: tried again as their leads finish each turn. */
export const movesWaiting = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const instance = yield* Instance
  return yield* sql<{ taskId: string; movingTo: 'worktree' | 'checkout'; change: string | null }>`
    SELECT DISTINCT w.task_id, w.moving_to, w.name AS change FROM folders w JOIN tasks k ON k.id = w.task_id
    WHERE w.device_id = ${instance.deviceId} AND w.moving_to IS NOT NULL AND k.state IN ('open', 'done')`
})
