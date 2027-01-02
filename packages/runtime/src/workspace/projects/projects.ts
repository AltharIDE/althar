import { existsSync, readdirSync, realpathSync } from 'node:fs'
import { basename, dirname, join, relative, sep } from 'node:path'

import { inkFor, type ProjectInk, workerRepositoryProblem } from '@althar/contracts'
import {
  type ActorId,
  ChangeTarget,
  type CommandEnvelope,
  type CommandId,
  Ids,
  newId,
  type ProjectId,
  RepositoryRole,
  type TaskId,
  type ThreadId,
  type WorksIn,
} from '@althar/domain'
import {
  bumpRevision,
  Commands,
  type CommandIdReused,
  type Ledger,
  type RevisionConflict,
  type RowNotFound,
} from '@althar/persistence-sqlite'
import { Context, Effect, Layer, Option, Schema } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient, type SqlError } from 'effect/sql'

import { moveAttention } from '../../store/records/attentionRequests'
import { postCard } from '../../store/threads/cards'
import { addItem } from '../../store/threads/threads'
import { RuntimeConfig } from '../../store/instance/config'
import { branchFor, conventionsOnBase, ruleOf } from '../../policy/conventions'
import {
  BranchNotFound,
  ChangeRefused,
  FolderRefused,
  type GitFailed,
  type NoRoom,
  NotARepository,
  NotFound,
  ProjectRefused,
  RepositoriesNeeded,
  TaskRefused,
} from '../../kit/errors/errors'
import type { ToolRefused } from '../../kit/errors/toolErrors'
import { forkOf, onRemote } from '../../kit/git/forks'
import { makeKeyedLock } from '../../kit/background/keyedLock'
import { makeScratch } from '../worktrees/firstWrite'
import { roomFor } from '../worktrees/room'
import {
  addDetachedWorktree,
  addWorktree,
  branchExists,
  commitOf,
  currentBranch,
  defaultBranch,
  fetchBranch,
  fetchRemote,
  git,
  gitOutcome,
  namedRemotes,
  redactUrl,
  remoteBranches,
  remoteUrls,
  topLevel,
} from '../../kit/git/git'
import { Instance } from '../../store/instance/instance'
import { seedRules } from '../../policy/policies'
import { linkTask } from '../tasks/automated'
import { moveAttempt } from '../../store/records/nodeAttempts'
import { movePlanFrom } from '../../store/records/planStates'
import { change, fact, timestamp } from '../../store/records/records'
import { moveRun } from '../../store/records/runStates'
import { indexTask } from '../../store/threads/searchRows'
import { setupOf, Setups } from '../launches/setups'
import { recordedOf } from '../launches/recordedSetup'
import { forkAt, startOf } from './startsFrom'
import { newTask } from '../../store/records/taskStates'

/*
 * Projects and tasks (docs/architecture/01). Opening a folder makes it a
 * project: of the repository it is, of a folder inside one (one package of a
 * monorepo, say), or of the repositories directly inside it, as many as the
 * person keeps. A task gets its own thread, and a worktree of its own on a
 * branch of its own (ADR-006); a plain one, started with no plan, a worktree
 * with no branch until its lead changes the repository (`workspace/worktrees/firstWrite.ts`).
 *
 * Git runs outside the store's transactions: the facts are read first, and a
 * task's worktree is added after the task is committed, its folder marked
 * ready or failed once git has finished. Once they are all there, Althar
 * starts setting them up, before the task's lead starts (`workspace/launches/setups.ts`).
 */

/** A repository found where a folder was opened: its root, the folder inside it the project is about, if any, and what it is. */
export interface Found {
  readonly path: string
  readonly folder: string | null
  readonly name: string
  readonly branch: string | null
  readonly remote: string | null
  /** Whether it has a commit yet. */
  readonly commits: boolean
}

/** What opening a folder would make, read before anything is. */
export interface Reading {
  readonly kind: 'repository' | 'inside' | 'folder'
  readonly name: string
  readonly repositories: ReadonlyArray<Found>
  readonly project: { readonly id: string; readonly name: string } | null
  /** A project removed from Althar there, where no other has it now: what opening it brings back (`open`). */
  readonly removed?: { readonly id: string; readonly name: string }
  /** A folder that isn't a repository: whether it has nothing in it but what is hidden. */
  readonly empty?: boolean
  /** A folder that isn't a repository: where it is. */
  readonly path?: string
}

/**
 * The path as the file system has it, without symbolic links, as git names a
 * repository's root: on Windows by the native call, the one that expands a
 * short name (`RUNNER~1`) to the whole one git gives.
 */
/** A repository's recorded setup as its settings show it: its files, its commands and its teardown; null for none. */
const setupShown = (json: string | null) => {
  const recorded = recordedOf(json)
  return recorded === null
    ? null
    : {
        copy: recorded.copy,
        commands: recorded.commands,
        teardown: recorded.teardown ?? [],
        by: recorded.taskId === null ? ('person' as const) : ('agent' as const),
      }
}

const real = (path: string) => {
  try {
    return process.platform === 'win32' ? realpathSync.native(path) : realpathSync(path)
  } catch {
    return path
  }
}

/** A repository's root, as read: its name, the branch checked out, and its first remote, without a password. */
const describe = (root: string, folder: string | null) =>
  Effect.gen(function* () {
    const remotes = yield* remoteUrls(root).pipe(Effect.orElseSucceed(() => [] as ReadonlyArray<string>))
    const first = remotes[0]
    return {
      path: root,
      folder,
      name: basename(root),
      branch: (yield* currentBranch(root)) ?? null,
      remote: first === undefined ? null : redactUrl(first),
      commits: (yield* commitOf(root, 'HEAD').pipe(Effect.option)).pipe(Option.isSome),
    } satisfies Found
  })

/** The repository `path` is the root of, or none. */
const rootAt = (path: string) =>
  topLevel(path).pipe(
    Effect.map((root) => (real(root) === real(path) ? real(root) : null)),
    Effect.orElseSucceed(() => null),
  )

/**
 * What a folder is, read without changing it: a repository, a folder inside
 * one, or a folder whose git repositories are directly inside it, one level
 * down and no further. Hidden folders aren't looked in.
 */
export const readFolder = (opened: string) =>
  Effect.gen(function* () {
    const path = real(opened)
    const root = yield* topLevel(path).pipe(
      Effect.map(real),
      Effect.orElseSucceed(() => null),
    )
    if (root !== null)
      return root === path
        ? { kind: 'repository' as const, name: basename(path), repositories: [yield* describe(root, null)] }
        : // The folder in it, with `/` as git writes it, on Windows too.
          {
            kind: 'inside' as const,
            name: basename(path),
            repositories: [yield* describe(root, relative(root, path).split(sep).join('/'))],
          }
    // A folder that can't be read is said to be, not taken for one with nothing in it.
    const listed = yield* Effect.try({
      try: () => readdirSync(path, { withFileTypes: true }),
      catch: () => new FolderRefused({ reason: 'unreadable', path }),
    })
    const shown = listed.filter((entry) => !entry.name.startsWith('.'))
    const entries = shown
      .filter((entry) => entry.isDirectory())
      .map((entry) => entry.name)
      .toSorted()
    const repositories: Array<Found> = []
    for (const entry of entries) {
      const found = yield* rootAt(join(path, entry))
      if (found !== null) repositories.push(yield* describe(found, null))
    }
    return { kind: 'folder' as const, name: basename(path), repositories, empty: shown.length === 0, path }
  })

export const OpenedProject = Schema.Struct({
  projectId: Schema.String,
  slug: Schema.String,
  name: Schema.String,
  repository: Schema.String,
  coordinatorThreadId: Schema.String,
})
export type OpenedProject = typeof OpenedProject.Type

export const CreatedTask = Schema.Struct({
  taskId: Schema.String,
  slug: Schema.String,
  threadId: Schema.String,
  folderId: Schema.String,
  worktree: Schema.String,
  branch: Schema.String,
})
export type CreatedTask = typeof CreatedTask.Type

/**
 * The role a repository plays, as its name suggests it, for the person to
 * change: `meridian-web` a frontend, `infra` infrastructure. Anything the
 * name doesn't say is other.
 */
export const roleFor = (name: string): RepositoryRole => {
  const words = name.toLowerCase().split(/[^a-z0-9]+/)
  const says = (...some: ReadonlyArray<string>) => words.some((word) => some.includes(word))
  if (says('docs', 'doc', 'documentation', 'handbook', 'guide')) return 'docs'
  if (says('infra', 'infrastructure', 'terraform', 'deploy', 'ops', 'devops', 'k8s', 'helm', 'ansible')) return 'infrastructure'
  if (says('web', 'frontend', 'ui', 'app', 'client', 'www', 'site', 'dashboard')) return 'frontend'
  if (says('lib', 'library', 'sdk', 'core', 'shared', 'common', 'utils', 'kit')) return 'library'
  if (says('api', 'service', 'server', 'backend', 'worker', 'svc')) return 'service'
  return 'other'
}

/** A project's repository, as its Repositories screen shows it: where it is here, and what the project makes of it. */
export interface ProjectRepository {
  readonly id: string
  readonly name: string
  /** Its root on this device; null where this device has none. */
  readonly path: string | null
  /** The folder inside it the project is about, if any. */
  readonly folder: string | null
  readonly branch: string | null
  /** Where its work goes: its `origin`, else its first remote, without credentials, as its clone here has them, or as it was added. */
  readonly remote: string | null
  readonly role: RepositoryRole
  /**
   * The fork its remotes make it, with where its tasks' work goes: as before, on the fork, until the person says; the address
   * of the repository it was forked from, to ask its host who can push there; and whether the offer to push there was answered.
   */
  readonly fork: {
    readonly fork: string
    readonly upstream: string
    readonly upstreamUrl: string
    /** The clone's remote the repository it was forked from is on, by whatever name; null where none is, which can be added. */
    readonly upstreamRemote: string | null
    /** Who said it is a fork: its host, or its remotes' names alone. */
    readonly by: 'host' | 'names'
    readonly target: ChangeTarget
    readonly offered: boolean
  } | null
  /** Tasks under way that change it, which keep it if it is left out. */
  readonly tasks: number
  /** How each new task's folder of it gets ready (ADR-080); null until a lead records it. */
  readonly setup: {
    readonly copy: ReadonlyArray<string>
    readonly commands: ReadonlyArray<string>
    /** What undoes what it started, run in a task's folder just before it goes; none for nothing to undo. */
    readonly teardown: ReadonlyArray<string>
    /** Who has it as it is: the lead that recorded it, or the person who edited it. */
    readonly by: 'agent' | 'person'
  } | null
  /** Its default branch, as its remote said when it was added. */
  readonly defaultBranch: string
  /** The branch new tasks work toward there, where it isn't the default (ADR-093); null for the default. */
  readonly workToward: string | null
  /** Its remote's branches, as this Mac last fetched them, its default first. */
  readonly branches: ReadonlyArray<string>
}

/** A slug from a name: lowercase letters, digits and dashes. */
export const slugify = (name: string, fallback: string) => {
  const slug = name
    .normalize('NFKD')
    .replace(/\p{M}/gu, '')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 48)
    .replace(/-+$/, '')
  return slug === '' ? fallback : slug
}

/** The first of `slug`, `slug-2`, `slug-3`… that isn't taken. */
export const freeSlug = (slug: string, taken: ReadonlyArray<string>) => {
  if (!taken.includes(slug)) return slug
  for (let n = 2; ; n += 1) if (!taken.includes(`${slug}-${n}`)) return `${slug}-${n}`
}

/**
 * A branch as it is named, without `refs/heads/` or the remote it was spelled with: `origin`, `upstream`, or one of
 * `remotes`. One named whole, `refs/heads/origin/topic`, is that branch on the host, word for word, never `topic`.
 */
export const branchName = (named: string, remotes: ReadonlyArray<string> = []) => {
  const trimmed = named.trim()
  if (trimmed.startsWith('refs/heads/')) return trimmed.slice('refs/heads/'.length)
  const plain = trimmed.replace(/^refs\/remotes\/[^/]+\//, '')
  return onRemote(plain, remotes)?.branch ?? plain
}

/**
 * The branch a task's work goes into in a repository (ADR-093): the one asked
 * for, else, where none was, the project's Work toward there; null for the
 * default branch of the remote its work starts from (a fork's upstream's,
 * where its work goes there, needn't be the fork's own), as every task made
 * before is.
 */
export const towardIn = (
  binding: {
    readonly repository: string
    readonly base: string | null
    readonly changeTarget: string | null
    readonly workToward: string | null
  },
  asked?: string | null,
) =>
  Effect.gen(function* () {
    const branch = branchName((asked === undefined ? binding.workToward : asked) ?? '')
    if (branch === '') return null
    const { base } = yield* startOf({ ...binding, toward: null }).pipe(Effect.orElseSucceed(() => ({ base: binding.base ?? 'main' })))
    return branch === base ? null : branch
  })

/**
 * Whether a repository has a branch to work toward: on the remote a task
 * there starts from, fetched now, else here, else on that remote as last
 * fetched, as when it can't be reached or was fetched just before (`fetch`
 * false).
 */
export const hasBranch = (repository: string, branch: string, remote = 'origin', fetch = true) =>
  Effect.gen(function* () {
    if (!(yield* gitOutcome(repository, 'check-ref-format', '--branch', branch).pipe(Effect.map((one) => one.code === 0)))) return false
    if (fetch && (yield* fetchBranch(repository, branch, remote))) {
      const there = yield* commitOf(repository, `refs/remotes/${remote}/${branch}`).pipe(Effect.option)
      if (Option.isSome(there)) return true
      return yield* branchExists(repository, branch)
    }
    if (yield* branchExists(repository, branch)) return true
    return Option.isSome(yield* commitOf(repository, `refs/remotes/${remote}/${branch}`).pipe(Effect.option))
  }).pipe(Effect.orElseSucceed(() => false))

/**
 * The branch a task works toward, here as a branch of its own, made from the
 * remote's where the clone has none, following it as `git switch` would: what
 * merging here, and looking for conflicts here, go by, as they go by the
 * default branch. Nothing is checked out, and a branch the clone has stays
 * as it is.
 */
export const towardHere = (repository: string, branch: string, remote = 'origin') =>
  Effect.gen(function* () {
    if (yield* branchExists(repository, branch)) return
    yield* git(repository, 'branch', '--track', branch, `${remote}/${branch}`)
  }).pipe(Effect.ignore)

/**
 * The commit a task starts from in a repository: its base as the remote has
 * it now, fetched first, falling back to the local branch when the remote
 * can't be reached.
 */
export const startCommitOf = (repository: string, base: string, from = 'origin', fetch = true) =>
  Effect.gen(function* () {
    const fetched = fetch ? yield* fetchBranch(repository, base, from) : false
    const remote = `${from}/${base}`
    // Not fetched now, the remote's as last fetched, else the branch here.
    const fromRemote = fetched || !fetch ? yield* commitOf(repository, remote).pipe(Effect.option) : Option.none()
    const baseRef = Option.isSome(fromRemote) ? remote : base
    const baseCommit = Option.isSome(fromRemote)
      ? fromRemote.value
      : yield* commitOf(repository, base).pipe(Effect.catch(() => commitOf(repository, remote)))
    return { baseRef, baseCommit, fetched }
  })

/** Refuses a branch for new tasks to work toward that a repository of a project doesn't have, where they start. */
export const towardThere = (
  binding: { readonly name: string; readonly path: string | null; readonly base: string | null; readonly changeTarget: string | null },
  branch: string,
) =>
  Effect.gen(function* () {
    const { name, path, base, changeTarget } = binding
    const { remote } = yield* startOf({ repository: path ?? '', base, changeTarget, toward: branch })
    if (path === null || !(yield* hasBranch(path, branch, remote))) return yield* new BranchNotFound({ branch, repository: name })
  })

/**
 * Adds a task's worktree. The base is the default branch as origin has it now:
 * fetched first, so the task doesn't start from a stale commit (and its pull
 * request doesn't conflict for that reason), falling back to the local branch
 * when origin can't be reached. A branch or folder that already exists, from
 * another project on the same repository or an earlier profile, gets the next
 * free name instead of failing. A plain task's has no branch: it is detached
 * at that commit, with a scratch folder git ignores, and its branch's name
 * is kept for when its lead first changes the repository. A disk without the
 * room for it refuses it first (`NoRoom`, workspace/worktrees/room.ts).
 */
export const prepareWorktree = (
  repository: string,
  base: string,
  planned: { readonly worktree: string; readonly branch: string },
  from = 'origin',
  plain = false,
  /** Fetched first; an aside's copy is made from the remote as last fetched, which the coordinator's copies fetch after each turn. */
  fetch = true,
) =>
  Effect.gen(function* () {
    const { baseRef, baseCommit, fetched } = yield* startCommitOf(repository, base, from, fetch)
    let branch = planned.branch
    let worktree = planned.worktree
    for (let n = 2; (yield* branchExists(repository, branch)) || existsSync(worktree); n += 1) {
      branch = `${planned.branch}-${n}`
      worktree = `${planned.worktree}-${n}`
    }
    // Said before git starts, where the disk hasn't the room: never git's own words from halfway through.
    yield* roomFor(worktree, repository, baseCommit)
    if (plain) {
      yield* addDetachedWorktree(repository, worktree, baseCommit)
      yield* makeScratch(worktree)
    } else yield* addWorktree(repository, worktree, branch, baseCommit)
    return { worktree, branch, baseRef, baseCommit, fetched, ...(plain ? { plain } : {}) }
  })

type Store = SqlClient.SqlClient | Ledger | Commands | SecureRandom.SecureRandom | Instance | RuntimeConfig | Setups

/** A change started in a task: its name, branch, worktree, and what it works toward. */
export interface StartedChange {
  readonly folderId: string
  readonly name: string
  readonly branch: string
  readonly path: string
  readonly toward: string
  /** Another change of the task's it stacks on, by its name, where it does. */
  readonly on: string | null
  /** It works toward something other than what the task's first change does: stacked, or toward a branch of its own. */
  readonly elsewhere: boolean
}
type Failure = SqlError.SqlError | Schema.SchemaError | CommandIdReused | RowNotFound | RevisionConflict

/** What a project's conversation says as it comes back, its folder added again after it was removed from Althar (DEV-108). */
export const broughtBackWords = 'Back in Althar: you added its folder again.'

/** A repository's own way to run, last in its project's list of what it runs (ADR-044), as the repository is bound. */
const ownRunnable = (projectId: string, bindingId: string, createdAt: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [last] = yield* sql<{ position: number | null }>`SELECT max(position) AS position FROM runnables WHERE project_id = ${projectId}`
    yield* sql`INSERT INTO runnables ${sql.insert({
      id: yield* newId(Ids.runnable),
      projectId,
      bindingId,
      position: (last?.position ?? -1) + 1,
      createdAt,
    })}`
  })

export class Projects extends Context.Service<
  Projects,
  {
    /** What opening a folder would make, and the project it already is, read without changing anything. */
    read(path: string): Effect.Effect<Reading, FolderRefused | GitFailed | Failure>
    /**
     * Opens a folder as a project, or finds the project it already is: the
     * repository it is or is in, or the repositories directly inside it, all
     * of them unless `repositories` names the roots the person kept (which
     * may include ones they added from elsewhere). A folder that was a
     * project removed from Althar, and is no other's now, brings that project
     * back as it was, whatever the person named or chose for it, and its
     * conversation says so; one made on purpose, only with `bringBack`.
     */
    open(input: {
      readonly envelope: CommandEnvelope
      readonly path: string
      readonly name?: string
      readonly repositories?: ReadonlyArray<string>
      /**
       * The id the window made for a project made on purpose, so the mark it
       * drew is the mark it gets: refused where it is taken. Such a project is
       * made even where its folder is another project's already; one removed
       * there comes back under its own id instead, with `bringBack`.
       */
      readonly projectId?: string
      /**
       * With `projectId`, that a project removed from Althar at the folder
       * comes back instead, under its own id: as a window that follows one
       * says. Without it, as an older window's, the project is made, as it
       * always was, so the window never gets another id than the one it gave.
       */
      readonly bringBack?: boolean
      /** The ink the person chose; without it, the runtime's pick. */
      readonly ink?: ProjectInk
      /**
       * Not a project of the person's but this computer's place for their chats with no project, in the repository Althar made
       * for it: one for this device, found again where it is made already, kept out of what lists their projects, and with
       * everything allowed in its rules, as the person works on their own computer.
       */
      readonly place?: 'computer'
    }): Effect.Effect<OpenedProject, NotARepository | FolderRefused | GitFailed | ProjectRefused | Failure>
    /**
     * Creates a task, its thread, and its worktree. A draft is a task the
     * coordinator planned, which starts when its plan does; its worktree is
     * made now, so it is ready by then.
     */
    createTask(input: {
      readonly envelope: CommandEnvelope
      readonly projectId: string
      readonly title: string
      readonly description?: string
      readonly draft?: boolean
      /**
       * A draft whose card shows in the coordinator's thread from the transaction that makes it, as the coordinator's own
       * drafts do there: posted once, with the task, so nothing between the two loses it. A task that isn't a draft has its
       * card so anyway.
       */
      readonly card?: boolean
      /** The key of the issue it comes from, which its branch carries, so the tracker's own Git integration finds it. */
      readonly issueKey?: string
      /**
       * Where it works (ADR-091): Local, its repositories' own checkouts here,
       * taken as its plan starts, so none is made now; else a worktree of its
       * own, as before.
       */
      readonly worksIn?: WorksIn
      /**
       * The branch it works toward (ADR-093), in each of its repositories: it starts from it, and its pull request goes into it.
       * Without it, the project's Work toward there; null, the default branch.
       */
      readonly toward?: string | null
      /** The project's repositories it changes, by name; needed only where it has several. */
      readonly repositories?: ReadonlyArray<string>
      /** The requested execution location currently accepts a single repository. */
      readonly workerRepositoryLimit?: number
      /** What the person asked for, in their own words: what its thread starts with, so it is never lost behind the title. */
      readonly request?: string
      /** The person's messages to the coordinator the request was made from: the images and files they sent with them are the task's too. */
      readonly requestInputs?: ReadonlyArray<string>
      /** A plain task's, started with no plan: its worktrees have no branch until its lead changes the repository. */
      readonly plain?: boolean
      /** The automation's occurrence it is the run of, named in the transaction that makes it, so a restart never makes a second. */
      readonly occurrence?: string
      /** The id the window made for it (an aside's, keyed by it from the moment + is pressed); refused where it is taken. */
      readonly taskId?: string
      /**
       * Made on Scratch, an aside, in the transaction that makes it: never on the board, even for a moment. In this computer's
       * place for chats, the only kind there is: one for the board is refused.
       */
      readonly shelf?: 'scratch'
      /** With `shelf`, an artifact's own chat rather than an aside: about the canvas by its id, or one it draws first with null. */
      readonly artifact?: { readonly canvasId: string | null }
      /**
       * What else must hold of it as it is made, and what is said of it, in the transaction that makes it: refused, nothing is
       * made. A lead's counts what it started already here, so tasks asked for side by side can't pass its most.
       */
      readonly also?: (made: {
        readonly taskId: string
        readonly slug: string
      }) => Effect.Effect<void, ToolRefused | Failure, SqlClient.SqlClient | Ledger | SecureRandom.SecureRandom>
    }): Effect.Effect<
      CreatedTask,
      ToolRefused | NotFound | RepositoriesNeeded | BranchNotFound | GitFailed | NoRoom | Failure | ChangeRefused | TaskRefused
    >
    /**
     * Starts another change in a task (a task is a conversation plus parts,
     * "A task holds as many changes as it needs"): a branch of its own, in a
     * worktree of its own beside the task's others, set up as they were. It
     * branches from what the task works toward, or another of its changes'
     * branch where it stacks on that one (`on`), and its pull request goes
     * there; or toward a branch of its own (`toward`). The thread marks it as
     * a step in the work. Refused where a change of the task has that name
     * or branch already.
     */
    startChange(input: {
      readonly taskId: string
      readonly name: string
      readonly branch?: string
      readonly on?: string
      readonly toward?: string
      readonly repository?: string
      /** Another change of the task's this one waits for to merge, without building on its code: both go into the same branch. */
      readonly waitsFor?: string
      readonly actorId: ActorId
    }): Effect.Effect<StartedChange, NotFound | ChangeRefused | BranchNotFound | GitFailed | NoRoom | Failure>
    /** A project's repositories, as this device has them: each one's branch, remote, role, and the fork it is. */
    repositories(projectId: string): Effect.Effect<ReadonlyArray<ProjectRepository>, NotFound | Failure>
    /** Renames a project. Its slug, and so its worktrees' folders, stay as they were made; its mark stays too. */
    rename(projectId: string, name: string, commandId?: CommandId): Effect.Effect<void, NotFound | ProjectRefused | Failure>
    /** Draws a project's mark in another ink, as the person picked. Another project may have the same one. */
    setInk(projectId: string, ink: ProjectInk, commandId?: CommandId): Effect.Effect<void, NotFound | Failure>
    /**
     * Binds a project to one of the connected trackers, and where its issues
     * are filed there, or leaves it unbound, null, for where its issues go to
     * be learned from those it has (ADR-059).
     */
    setTracker(
      projectId: string,
      tracker: {
        readonly connectionId: string
        readonly container: { readonly id: string; readonly name: string } | null
      } | null,
      commandId?: CommandId,
    ): Effect.Effect<void, NotFound | Failure>
    /**
     * Adds the repositories at a folder to a project, as opening it would find
     * them: the repository it is or is in, whole, or those directly inside it.
     * One it has already stays as it is; one left out before comes back as it
     * was.
     */
    addRepositories(
      projectId: string,
      path: string,
      commandId?: CommandId,
    ): Effect.Effect<void, NotFound | NotARepository | FolderRefused | GitFailed | Failure>
    /**
     * Leaves a repository out: new tasks can't change it, and the coordinator
     * no longer reads it. Tasks made with it keep it, and nothing in its
     * folder changes. The last one stays.
     */
    leaveOut(projectId: string, repositoryId: string, commandId?: CommandId): Effect.Effect<void, NotFound | ProjectRefused | Failure>
    /**
     * Sets a repository's role; for a fork, where its tasks' work goes, which answers the offer to push its branches upstream, as
     * `notNow` does alone (whether the person can push there is the caller's to ask its host); or how each new task's folder of it
     * gets ready (ADR-080); or the branch new tasks work toward there (ADR-093), which its remote must have, null for its default.
     */
    setRepository(input: {
      readonly projectId: string
      readonly repositoryId: string
      readonly role?: string
      readonly changeTarget?: string
      readonly notNow?: boolean
      readonly setup?: {
        readonly copy: ReadonlyArray<string>
        readonly commands: ReadonlyArray<string>
        readonly teardown?: ReadonlyArray<string> | undefined
      } | null
      readonly workToward?: string | null
      readonly commandId?: CommandId
    }): Effect.Effect<void, NotFound | ProjectRefused | BranchNotFound | GitFailed | Failure>
    /**
     * Adds the repository a fork was forked from as a remote of its clone, where its host says it is one and none of its remotes
     * has it: as `upstream`, or `parent` where that name is taken, then fetched. Answers the remote's name. No remote of the
     * person's is renamed or removed; one already there is left as it is.
     */
    addParentRemote(
      projectId: string,
      repositoryId: string,
      commandId?: CommandId,
    ): Effect.Effect<string, NotFound | ProjectRefused | GitFailed | Failure>
    /**
     * Removes a project from Althar: it leaves the window, its plans stop
     * counting down, its runs end and its calls are withdrawn. Its folders,
     * its tasks' worktrees and their branches stay as they are, and so does
     * its record: opening its folder again brings it back (`open`). The
     * agents still on it are the caller's to stop: the threads they are on
     * come back.
     */
    remove(projectId: string, commandId?: CommandId): Effect.Effect<ReadonlyArray<string>, NotFound | Failure>
  }
>()('@althar/runtime/Projects') {
  static readonly layer: Layer.Layer<Projects, never, Store> = Layer.effect(
    Projects,
    Effect.gen(function* () {
      const context = yield* Effect.context<Store>()
      const instance = yield* Instance
      const config = yield* RuntimeConfig
      const run = <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.provideContext(effect, context)

      /**
       * The project already opened at a folder on this device; with `removed`, one removed from Althar there, which adding
       * the folder again brings back: the one with the folder, else the one known by its root removed last. One opened before
       * folders were kept is known by its repository's root. This computer's place for chats is no project a folder opens.
       */
      const knownAt = (path: string, kind: Reading['kind'], removed = false) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const where = removed ? sql`p.archived_at IS NOT NULL` : sql`p.archived_at IS NULL`
          const [byFolder] = yield* sql<{ projectId: ProjectId; slug: string; name: string; threadId: ThreadId }>`
            SELECT p.id AS project_id, p.slug, p.name, t.id AS thread_id FROM project_folders f
            JOIN projects p ON p.id = f.project_id
            JOIN threads t ON t.project_id = p.id AND t.kind = 'coordinator' AND t.owner_actor_id = ${instance.personId}
            WHERE f.path = ${path} AND f.device_id = ${instance.deviceId} AND p.kind = 'repository' AND ${where}`
          if (byFolder !== undefined || kind !== 'repository') return byFolder
          const [byRoot] = yield* sql<{ projectId: ProjectId; slug: string; name: string; threadId: ThreadId }>`
            SELECT p.id AS project_id, p.slug, p.name, t.id AS thread_id FROM repository_locations l
            JOIN projects p ON p.id = l.project_id
            JOIN threads t ON t.project_id = p.id AND t.kind = 'coordinator' AND t.owner_actor_id = ${instance.personId}
            WHERE l.path = ${path} AND l.device_id = ${instance.deviceId} AND p.kind = 'repository' AND ${where}
              AND NOT EXISTS (SELECT 1 FROM project_folders f WHERE f.project_id = p.id)
            ${removed ? sql`ORDER BY p.archived_at DESC, p.rowid DESC` : sql``}`
          return byRoot
        })

      const read = (opened: string) =>
        Effect.gen(function* () {
          const reading = yield* readFolder(opened)
          // With no git here every folder reads as one git has yet to start in, a repository too: said now, not as it is opened.
          if (reading.repositories.length === 0)
            yield* topLevel(reading.path ?? opened).pipe(
              Effect.asVoid,
              Effect.catch((failure) => (failure.missing === undefined ? Effect.void : Effect.fail(failure))),
            )
          const known = yield* knownAt(real(opened), reading.kind)
          // Said before it is opened, so the window can say it comes back rather than make a new one.
          const removed = known === undefined ? yield* knownAt(real(opened), reading.kind, true) : undefined
          return {
            ...reading,
            project: known === undefined ? null : { id: known.projectId, name: known.name },
            ...(removed === undefined ? {} : { removed: { id: removed.projectId, name: removed.name } }),
          } satisfies Reading
        })

      const open = (input: {
        readonly envelope: CommandEnvelope
        readonly path: string
        readonly name?: string
        readonly repositories?: ReadonlyArray<string>
        readonly projectId?: string
        readonly bringBack?: boolean
        readonly ink?: ProjectInk
        readonly place?: 'computer'
      }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const commands = yield* Commands
          const { envelope } = input
          const path = real(input.path)
          const reading = yield* readFolder(path)
          // This computer's place for chats is this device's one, wherever its folder is; it is made once.
          const [placed] =
            input.place === 'computer'
              ? yield* sql<{ projectId: ProjectId; slug: string; name: string; threadId: ThreadId }>`
                  SELECT p.id AS project_id, p.slug, p.name, t.id AS thread_id FROM projects p
                  JOIN threads t ON t.project_id = p.id AND t.kind = 'coordinator' AND t.owner_actor_id = ${instance.personId}
                  WHERE p.kind = 'computer' AND p.device_id = ${instance.deviceId}`
              : []
          if (placed !== undefined)
            return {
              projectId: placed.projectId,
              slug: placed.slug,
              name: placed.name,
              repository: path,
              coordinatorThreadId: placed.threadId,
            }
          // A project made on purpose is new, wherever its folder is; opening a folder finds the project it is already.
          const known = input.place === 'computer' ? undefined : yield* knownAt(path, reading.kind)
          if (known !== undefined && input.projectId === undefined) {
            return { projectId: known.projectId, slug: known.slug, name: known.name, repository: path, coordinatorThreadId: known.threadId }
          }
          // A folder that was a project removed from Althar, and is no other's now, brings that project back as it was: its
          // tasks, their threads and worktrees, and its settings, under its own id and name (DEV-108). Made on purpose, only where
          // the window follows it there (`bringBack`): an older window's gets the new project it asked for.
          const bringsBack = known === undefined && input.place === undefined && (input.projectId === undefined || input.bringBack === true)
          const removed = bringsBack ? yield* knownAt(path, reading.kind, true) : undefined
          if (removed !== undefined)
            return yield* commands.execute({
              envelope,
              result: OpenedProject,
              handle: Effect.gen(function* () {
                // Read again where it is written: brought back meanwhile, by another open at the same moment, it is as it is,
                // and said once.
                const [still] = yield* sql<{ removed: number }>`
                  SELECT archived_at IS NOT NULL AS removed FROM projects WHERE id = ${removed.projectId}`
                if (still?.removed === 1) {
                  const revision = yield* change('projects', removed.projectId, { archivedAt: null })
                  yield* fact({
                    projectId: removed.projectId,
                    aggregateType: 'project',
                    aggregateId: removed.projectId,
                    revision,
                    type: 'project.brought_back',
                    payload: { folder: path },
                    actorId: envelope.actorId,
                    commandId: envelope.commandId,
                  })
                  // Its conversation says so where it picks up, as a line across it.
                  yield* addItem({ projectId: removed.projectId, threadId: removed.threadId }, 'notice', {
                    source: 'runtime',
                    severity: 'info',
                    title: broughtBackWords,
                    description: null,
                  })
                }
                return {
                  projectId: removed.projectId,
                  slug: removed.slug,
                  name: removed.name,
                  repository: path,
                  coordinatorThreadId: removed.threadId,
                }
              }),
            })
          // The ones the person kept, as read here, or roots they added from elsewhere; each must still be a repository's root.
          const chosen: Array<Found> = []
          for (const root of input.repositories ?? reading.repositories.map((found) => found.path)) {
            const found = reading.repositories.find((candidate) => candidate.path === real(root))
            if (found !== undefined) chosen.push(found)
            else {
              const at = yield* rootAt(root)
              if (at !== null && !chosen.some((other) => other.path === at)) chosen.push(yield* describe(at, null))
            }
          }
          // Said as the person chose it, not as the file system resolves it.
          if (chosen.length === 0) return yield* new NotARepository({ path: input.path })
          const repositories = yield* Effect.forEach(chosen, (found) =>
            Effect.gen(function* () {
              return { ...found, remotes: yield* remoteUrls(found.path), base: yield* defaultBranch(found.path) }
            }),
          )
          const name = input.name?.trim() || reading.name
          return yield* commands.execute({
            envelope,
            result: OpenedProject,
            handle: Effect.gen(function* () {
              const createdAt = yield* timestamp
              const projectId =
                input.projectId === undefined
                  ? yield* newId(Ids.project)
                  : yield* Schema.decodeUnknownEffect(Ids.project.schema)(input.projectId)
              // The window's id is the one its mark was drawn from: one taken, by a project removed too, is refused rather than shared.
              if (input.projectId !== undefined) {
                const [held] = yield* sql<{ n: number }>`SELECT count(*) AS n FROM projects WHERE id = ${projectId}`
                if ((held?.n ?? 0) > 0) return yield* new ProjectRefused({ reason: 'id_taken' })
              }
              const taken = yield* sql<{ slug: string }>`SELECT slug FROM projects`
              const slug = freeSlug(
                slugify(name, 'project'),
                taken.map((row) => row.slug),
              )
              const inks = yield* sql<{ ink: string }>`SELECT ink FROM projects WHERE archived_at IS NULL`
              const ink =
                input.ink ??
                inkFor(
                  projectId,
                  inks.map((row) => row.ink),
                )
              yield* sql`INSERT INTO projects ${sql.insert({
                id: projectId,
                name,
                slug,
                ink,
                createdByActorId: envelope.actorId,
                createdAt,
                ...(input.place === 'computer' ? { kind: 'computer', deviceId: instance.deviceId } : {}),
              })}`
              // A project removed from Althar that isn't brought back here, as where an older window makes one on purpose at its
              // folder, lets go of the folder for this one: it is known by its repositories' roots from then on.
              yield* sql`DELETE FROM project_folders WHERE device_id = ${instance.deviceId} AND path = ${path}
                AND project_id IN (SELECT id FROM projects WHERE archived_at IS NOT NULL)`
              // One another project has stays that project's, which opening it finds; this one is known by its repositories.
              const [kept] = yield* sql<{ n: number }>`
                SELECT count(*) AS n FROM project_folders WHERE device_id = ${instance.deviceId} AND path = ${path}`
              if ((kept?.n ?? 0) === 0)
                yield* sql`INSERT INTO project_folders ${sql.insert({
                  id: yield* newId(Ids.projectFolder),
                  projectId,
                  deviceId: instance.deviceId,
                  path,
                  createdAt,
                })}`
              const slugs: Array<string> = []
              for (const repository of repositories) {
                const bindingId = yield* newId(Ids.repositoryBinding)
                const bindingSlug = freeSlug(slugify(repository.name, 'repository'), slugs)
                slugs.push(bindingSlug)
                yield* sql`INSERT INTO repository_bindings ${sql.insert({
                  id: bindingId,
                  projectId,
                  slug: bindingSlug,
                  role: roleFor(repository.name),
                  displayName: repository.name,
                  remoteFingerprints: JSON.stringify(repository.remotes),
                  defaultBaseRef: repository.base,
                  folder: repository.folder,
                  createdAt,
                })}`
                yield* sql`INSERT INTO repository_locations ${sql.insert({
                  id: yield* newId(Ids.repositoryLocation),
                  projectId,
                  bindingId,
                  deviceId: instance.deviceId,
                  kind: 'existing',
                  path: repository.path,
                  observedRemotes: JSON.stringify(repository.remotes),
                  state: 'ready',
                  verifiedAt: createdAt,
                  createdAt,
                })}`
                yield* ownRunnable(projectId, bindingId, createdAt)
              }
              const coordinatorThreadId = yield* newId(Ids.thread)
              yield* sql`INSERT INTO threads ${sql.insert({ id: coordinatorThreadId, projectId, kind: 'coordinator', ownerActorId: instance.personId, createdAt })}`
              // Its rules start from what the person chose for new projects; a project made earlier keeps its own.
              yield* seedRules(projectId, input.place)
              yield* fact({
                projectId,
                aggregateType: 'project',
                aggregateId: projectId,
                revision: 1,
                type: 'project.opened',
                payload: {
                  name,
                  folder: path,
                  repositories: repositories.map((repository) => ({
                    name: repository.name,
                    path: repository.path,
                    folder: repository.folder,
                    remotes: repository.remotes,
                    defaultBranch: repository.base,
                  })),
                },
                actorId: envelope.actorId,
                commandId: envelope.commandId,
              })
              return { projectId, slug, name, repository: path, coordinatorThreadId }
            }),
          })
        })

      const startChange = (input: {
        readonly taskId: string
        readonly name: string
        readonly branch?: string
        readonly on?: string
        readonly toward?: string
        readonly repository?: string
        readonly waitsFor?: string
        readonly actorId: ActorId
      }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const name = input.name.trim()
          if (name === '') return yield* ChangeRefused.of({ _tag: 'ChangeRefused', why: 'unnamed' })
          // The task's own worktrees here, each the change it works on there, the first first.
          const own = yield* sql<{
            id: string
            projectId: ProjectId
            projectSlug: string
            taskSlug: string
            bindingId: string
            slug: string
            repositoryName: string
            path: string
            branch: string
            name: string | null
            toward: string | null
            base: string | null
            changeTarget: string | null
            repository: string
            kind: string | null
          }>`
            SELECT w.id, w.project_id, p.slug AS project_slug, k.slug AS task_slug, w.binding_id, b.slug, b.display_name AS repository_name,
              w.path, w.branch, w.name, w.toward, b.default_base_ref AS base, b.change_target, l.path AS repository, w.kind
            FROM folders w JOIN tasks k ON k.id = w.task_id JOIN projects p ON p.id = k.project_id
            JOIN repository_bindings b ON b.id = w.binding_id
            JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ${instance.deviceId}
            WHERE w.task_id = ${input.taskId} AND w.device_id = ${instance.deviceId} AND w.access = 'write' AND w.reviewing IS NULL
            ORDER BY w.created_at, w.rowid`
          const [first] = own
          // A review reads a copy, and a plain task has its worktree once its lead writes: neither has one to start a change beside.
          if (first === undefined) return yield* ChangeRefused.of({ _tag: 'ChangeRefused', why: 'no_worktree' })
          const asked = input.repository?.trim().toLowerCase()
          const where =
            asked === undefined || asked === ''
              ? first
              : own.find((one) => one.slug === asked || one.repositoryName.toLowerCase() === asked)
          if (where === undefined)
            return yield* ChangeRefused.of({
              _tag: 'ChangeRefused',
              why: 'no_repository',
              repository: input.repository ?? '',
              repositories: [...new Set(own.map((one) => one.repositoryName))],
            })
          const named = (one: (typeof own)[number]) => one.name ?? (one === first ? null : one.branch)
          if (own.some((one) => one.name?.toLowerCase() === name.toLowerCase()))
            return yield* ChangeRefused.of({ _tag: 'ChangeRefused', why: 'name_taken', name })
          // Stacked on another change of the task's: it branches from that one's branch, and its pull request goes into it.
          const below =
            input.on === undefined || input.on.trim() === ''
              ? undefined
              : own.find(
                  (one) =>
                    one.bindingId === where.bindingId &&
                    (one.branch === input.on?.trim() || (named(one) ?? '').toLowerCase() === input.on?.trim().toLowerCase()),
                )
          if (input.on !== undefined && input.on.trim() !== '' && below === undefined)
            return yield* ChangeRefused.of({
              _tag: 'ChangeRefused',
              why: 'nothing_below',
              name: input.on,
              repository: where.repositoryName,
            })
          // Waiting for another to merge, without its code: both go into the same branch, the one it waits for's.
          const waited =
            input.waitsFor === undefined || input.waitsFor.trim() === ''
              ? undefined
              : own.find(
                  (one) =>
                    one.bindingId === where.bindingId &&
                    (one.branch === input.waitsFor?.trim() || (named(one) ?? '').toLowerCase() === input.waitsFor?.trim().toLowerCase()),
                )
          if (input.waitsFor !== undefined && input.waitsFor.trim() !== '' && waited === undefined)
            return yield* ChangeRefused.of({
              _tag: 'ChangeRefused',
              why: 'nothing_waited',
              name: input.waitsFor,
              repository: where.repositoryName,
            })
          if (below !== undefined && waited !== undefined)
            return yield* ChangeRefused.of({ _tag: 'ChangeRefused', why: 'stacks_and_waits' })
          const toward = below?.branch ?? (input.toward?.trim() || null) ?? waited?.toward ?? where.toward
          const { remote, base } =
            below === undefined
              ? yield* startOf({ repository: where.repository, base: where.base, changeTarget: where.changeTarget, toward })
              : { remote: 'origin', base: below.branch }
          if (below === undefined && toward !== null && toward !== where.toward && !(yield* hasBranch(where.repository, toward, remote)))
            return yield* new BranchNotFound({ branch: toward, repository: where.repositoryName })
          // Named by the project's rule for branches, as the task's first was, for the change's own words.
          const [rules] = yield* sql<{ pattern: string | null }>`
            SELECT json_extract(rules, '$.branchPattern') AS pattern FROM policies WHERE project_id = ${where.projectId}
            ORDER BY revision DESC LIMIT 1`
          const planned =
            input.branch?.trim() || branchFor(ruleOf('branch', rules?.pattern ?? undefined), { key: null, slug: slugify(name, 'change') })
          if (own.some((one) => one.branch === planned))
            return yield* ChangeRefused.of({ _tag: 'ChangeRefused', why: 'branch_taken', branch: planned })
          // Beside the task's others, in its folder, named for the change.
          const worktree = join(dirname(first.path), `${where.slug}-${slugify(name, 'change')}`)
          const made = yield* prepareWorktree(where.repository, base, { worktree, branch: planned }, remote)
          const folderId = yield* newId(Ids.folder)
          const at = yield* timestamp
          yield* sql.withTransaction(
            Effect.gen(function* () {
              yield* sql`INSERT INTO folders ${sql.insert({
                id: folderId,
                projectId: where.projectId,
                taskId: input.taskId,
                bindingId: where.bindingId,
                deviceId: instance.deviceId,
                access: 'write',
                path: made.worktree,
                baseRef: below === undefined ? made.baseRef : below.branch,
                baseCommit: made.baseCommit,
                branch: made.branch,
                state: 'ready',
                createdAt: at,
                branchedAt: at,
                // A worktree as the task's first is (kind null): set up, cleaned and moved as any.
                name,
                ...(toward === null ? {} : { toward }),
                ...(waited === undefined ? {} : { waitsFor: waited.id }),
              })}`
              yield* fact({
                projectId: where.projectId,
                aggregateType: 'folder',
                aggregateId: folderId,
                revision: 1,
                type: 'folder.change_started',
                payload: { name, branch: made.branch, toward, on: below?.id ?? null, waitsFor: waited?.id ?? null },
                actorId: input.actorId,
              })
            }),
          )
          // Set up as the task's first worktree was, with the setup its repository keeps.
          yield* (yield* Setups).begin(input.taskId)
          const into = toward === null ? (base ?? 'main') : toward
          return {
            folderId,
            name,
            branch: made.branch,
            path: made.worktree,
            toward: into,
            on: below === undefined ? null : (named(below) ?? below.branch),
            elsewhere: below !== undefined || toward !== first.toward,
          } satisfies StartedChange
        })

      const createTask = (input: {
        readonly envelope: CommandEnvelope
        readonly projectId: string
        readonly title: string
        readonly description?: string
        readonly draft?: boolean
        readonly card?: boolean
        readonly issueKey?: string
        readonly repositories?: ReadonlyArray<string>
        readonly workerRepositoryLimit?: number
        readonly request?: string
        readonly requestInputs?: ReadonlyArray<string>
        readonly plain?: boolean
        readonly occurrence?: string
        readonly worksIn?: WorksIn
        readonly toward?: string | null
        /** The id the window made for it, so what it drew of it before it was made is what it gets: refused where it is taken. */
        readonly taskId?: string
        /** Made on Scratch, an aside, in the transaction that makes it: never on the board, even for a moment. */
        readonly shelf?: 'scratch'
        /**
         * With `shelf`, an artifact's own chat rather than an aside (ADR-104, "Talking to an artifact"): about the canvas by its
         * id, or one it draws first with null. Never listed as a task or an aside, even for a moment.
         */
        readonly artifact?: { readonly canvasId: string | null }
        readonly also?: (made: {
          readonly taskId: string
          readonly slug: string
        }) => Effect.Effect<void, ToolRefused | Failure, SqlClient.SqlClient | Ledger | SecureRandom.SecureRandom>
      }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const commands = yield* Commands
          const { envelope } = input
          const plain = input.plain === true
          const asked = input.taskId === undefined ? undefined : yield* Schema.decodeUnknownEffect(Ids.task.schema)(input.taskId)
          const local = input.worksIn === 'checkout'
          const bindings = yield* sql<{
            projectId: ProjectId
            projectSlug: string
            projectKind: 'repository' | 'computer'
            id: string
            slug: string
            name: string
            base: string | null
            repository: string
            changeTarget: string | null
            workToward: string | null
          }>`
            SELECT p.id AS project_id, p.slug AS project_slug, p.kind AS project_kind, b.id, b.slug, b.display_name AS name,
              b.default_base_ref AS base,
              l.path AS repository, b.change_target, b.work_toward
            FROM projects p
            JOIN repository_bindings b ON b.project_id = p.id AND b.detached_at IS NULL
            JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ${instance.deviceId}
            WHERE p.id = ${input.projectId} AND p.archived_at IS NULL
            ORDER BY b.created_at, b.rowid`
          const [first] = bindings
          if (first === undefined) return yield* new NotFound({ kind: 'project', id: input.projectId })
          // This computer's place has chats and no board: a task there would have nowhere to go.
          if (first.projectKind === 'computer' && input.shelf !== 'scratch')
            return yield* new TaskRefused({ taskId: input.taskId ?? '', why: 'no_board' })
          // An aside without a selection can read the whole project; a task names the repositories it changes.
          const named = (input.repositories ?? []).map((name) => name.trim().toLowerCase()).filter((name) => name !== '')
          const matches = (binding: (typeof bindings)[number], name: string) => binding.slug === name || binding.name.toLowerCase() === name
          const unknown = named.filter((name) => !bindings.some((binding) => matches(binding, name)))
          const choices = bindings.map((binding) => binding.name)
          if (unknown.length > 0) return yield* new RepositoriesNeeded({ unknown, choices })
          const chosen =
            bindings.length === 1 || (input.shelf === 'scratch' && named.length === 0)
              ? bindings
              : bindings.filter((binding) => named.some((name) => matches(binding, name)))
          if (chosen.length === 0) return yield* new RepositoriesNeeded({ unknown: [], choices })
          const placementProblem =
            input.workerRepositoryLimit === undefined ? undefined : workerRepositoryProblem(chosen.length, input.workerRepositoryLimit)
          if (placementProblem !== undefined && input.workerRepositoryLimit !== undefined)
            return yield* ChangeRefused.of({
              _tag: 'ChangeRefused',
              why: 'worker_repositories',
              count: chosen.length,
              most: input.workerRepositoryLimit,
            })
          // The branch each works toward (ADR-093): one asked for is on the remote it starts from, else the task isn't made.
          const towards = new Map(
            yield* Effect.forEach(chosen, (binding) =>
              Effect.map(towardIn(binding, input.toward), (toward) => [binding.id, toward] as const),
            ),
          )
          if (input.toward != null)
            for (const binding of chosen) {
              const toward = towards.get(binding.id) ?? null
              if (toward === null) continue
              const { remote } = yield* startOf({ ...binding, toward })
              if (!(yield* hasBranch(binding.repository, toward, remote)))
                return yield* new BranchNotFound({ branch: toward, repository: binding.name })
            }
          // The person's rule for branch names, if any. Without one, each repository's docs are read once the task is made,
          // as its worktree is, so nothing waits on git before the task is there.
          const [rules] = yield* sql<{ pattern: string | null }>`
            SELECT json_extract(rules, '$.branchPattern') AS pattern FROM policies WHERE project_id = ${first.projectId}
            ORDER BY revision DESC LIMIT 1`
          const rule = ruleOf('branch', rules?.pattern ?? undefined)
          const created = yield* commands.execute({
            envelope,
            projectId: first.projectId,
            result: CreatedTask,
            handle: Effect.gen(function* () {
              // In the command's transaction, so a removal either came first or cancels what this makes.
              const [live] = yield* sql<{ id: string }>`SELECT id FROM projects WHERE id = ${first.projectId} AND archived_at IS NULL`
              if (live === undefined) return yield* new NotFound({ kind: 'project', id: first.projectId })
              const createdAt = yield* timestamp
              // One the window made is new, as a project's is; taken, its row's key refuses it.
              const taskId: TaskId = asked ?? (yield* newId(Ids.task))
              const taken = yield* sql<{ slug: string }>`SELECT slug FROM tasks WHERE project_id = ${first.projectId}`
              const slug = freeSlug(
                slugify(input.title, 'task'),
                taken.map((row) => row.slug),
              )
              yield* newTask(
                input.draft === true ? 'draft' : 'open',
                {
                  id: taskId,
                  projectId: first.projectId,
                  title: input.title,
                  description: input.description ?? '',
                  // What the person asked for, in their words: its thread opens with it.
                  ...(input.request === undefined || input.request.trim() === '' ? {} : { request: input.request.trim() }),
                  slug,
                  ...(input.shelf === undefined ? {} : { shelf: input.shelf }),
                  ...(input.shelf === 'scratch' && input.artifact !== undefined
                    ? { artifactChat: 1, artifactCanvasId: input.artifact.canvasId }
                    : {}),
                  createdByActorId: envelope.actorId,
                  createdAt,
                },
                'Projects.createTask',
              )
              // The messages it was asked in, whose images and files it opens with, referred to where they are kept, whether or not they said anything.
              for (const [index, userInputId] of (input.requestInputs ?? []).entries())
                yield* sql`INSERT INTO task_request_inputs ${sql.insert({ projectId: first.projectId, taskId, position: index + 1, userInputId })}`
              const threadId = yield* newId(Ids.thread)
              yield* sql`INSERT INTO threads ${sql.insert({ id: threadId, projectId: first.projectId, kind: 'task', taskId, createdAt })}`
              // Planned by the rule, else Althar's own until the repository's docs are read.
              const branch = branchFor(rule, { key: input.issueKey ?? null, slug })
              // A worktree for each repository it changes, side by side in the task's folder (ADR-006); Local, its checkout,
              // waiting to be taken (ADR-091).
              const folders: Array<{ id: string; worktree: string; branch: string }> = []
              // One place for all of the task's repositories, read once: a change of place while this runs can't split them.
              const root = config.worktreeRoot
              for (const binding of chosen) {
                yield* sql`INSERT INTO task_repository_requirements ${sql.insert({
                  id: yield* newId(Ids.taskRequirement),
                  projectId: first.projectId,
                  taskId,
                  bindingId: binding.id,
                  access: 'write',
                  baseRef: binding.base,
                })}`
                const folderId = yield* newId(Ids.folder)
                const worktree = local ? binding.repository : join(root, first.projectSlug, slug, binding.slug)
                yield* sql`INSERT INTO folders ${sql.insert({
                  id: folderId,
                  projectId: first.projectId,
                  taskId,
                  bindingId: binding.id,
                  deviceId: instance.deviceId,
                  access: 'write',
                  path: worktree,
                  baseRef: towards.get(binding.id) ?? binding.base ?? 'main',
                  toward: towards.get(binding.id) ?? null,
                  branch,
                  state: 'preparing',
                  createdAt,
                  // A plain task's has its branch only once its lead changes the repository; any other's as it is made.
                  ...(plain ? {} : { branchedAt: createdAt }),
                  ...(local ? { kind: 'checkout' } : {}),
                })}`
                folders.push({ id: folderId, worktree, branch })
              }
              yield* fact({
                projectId: first.projectId,
                aggregateType: 'task',
                aggregateId: taskId,
                revision: 1,
                type: 'task.created',
                payload: { title: input.title, repositories: chosen.map((binding) => binding.slug) },
                actorId: envelope.actorId,
                commandId: envelope.commandId,
              })
              // Where it was put, as `shelve` records it: what moves it off Scratch later counts from here.
              if (input.shelf !== undefined)
                yield* fact({
                  projectId: first.projectId,
                  aggregateType: 'task',
                  aggregateId: taskId,
                  revision: 1,
                  type: 'task.shelved',
                  payload: { shelf: input.shelf },
                  actorId: envelope.actorId,
                })
              yield* indexTask(taskId)
              if (input.occurrence !== undefined) yield* linkTask(input.occurrence, taskId, envelope.actorId)
              // A task started by hand shows in the coordinator's thread as its card; a draft's card comes with its plan, or
              // with it, where it is the coordinator's.
              if (input.draft !== true || input.card === true) yield* postCard(first.projectId, taskId)
              if (input.also !== undefined) yield* input.also({ taskId, slug })
              const [made] = folders
              return { taskId, slug, threadId, folderId: made?.id ?? '', worktree: made?.worktree ?? '', branch: made?.branch ?? '' }
            }),
          })

          // The worktrees, after the task is committed: each one marked ready, or failed, once git has finished with it. A task
          // asked for again once it is over gets none: its own may have been cleaned up since.
          const planned = yield* sql<{
            id: string
            bindingId: string
            state: string
            path: string
            branch: string
            kind: string | null
            toward: string | null
            over: 0 | 1
          }>`
            SELECT w.id, w.binding_id, w.state, w.path, w.branch, w.kind, w.toward, t.state IN ('done', 'abandoned') AS over
            FROM folders w JOIN repository_bindings b ON b.id = w.binding_id JOIN tasks t ON t.id = w.task_id
            WHERE w.task_id = ${created.taskId} AND w.device_id = ${instance.deviceId} ORDER BY b.created_at, b.rowid`
          const ready: Array<{ worktree: string; branch: string }> = []
          for (const folder of planned) {
            if (folder.state === 'ready' || folder.over === 1) {
              ready.push({ worktree: folder.path, branch: folder.branch })
              continue
            }
            const binding = bindings.find((candidate) => candidate.id === folder.bindingId) ?? first
            const { remote, base } = yield* startOf({ ...binding, toward: folder.toward })
            // Merging here and looking for conflicts here go by the branch it works toward, as by the default branch.
            if (folder.toward !== null) yield* towardHere(binding.repository, folder.toward, remote)
            // Named as the repository's docs say, where the person has no rule: read now, from where the task starts.
            const docs = rule === null ? (yield* conventionsOnBase(binding.repository, base, remote)).branch : null
            const branch = docs === null ? folder.branch : branchFor(docs.pattern, { key: input.issueKey ?? null, slug: created.slug })
            // Local, nothing is made now: its checkout is taken as its plan starts, on the branch named now.
            if (folder.kind === 'checkout') {
              if (branch !== folder.branch) yield* change('folders', folder.id, { branch })
              ready.push({ worktree: folder.path, branch })
              continue
            }
            const prepared = yield* Effect.exit(
              // An aside's, made as + is pressed, doesn't wait on the network: it is a copy to read, from the remote as last fetched.
              prepareWorktree(binding.repository, base, { worktree: folder.path, branch }, remote, plain, input.shelf !== 'scratch'),
            )
            yield* sql.withTransaction(
              Effect.gen(function* () {
                const done = prepared._tag === 'Success'
                const revision = yield* change(
                  'folders',
                  folder.id,
                  done
                    ? {
                        state: 'ready',
                        baseRef: prepared.value.baseRef,
                        baseCommit: prepared.value.baseCommit,
                        path: prepared.value.worktree,
                        branch: prepared.value.branch,
                      }
                    : { state: 'failed' },
                )
                yield* fact({
                  projectId: binding.projectId,
                  aggregateType: 'folder',
                  aggregateId: folder.id,
                  revision,
                  type: done ? 'folder.ready' : 'folder.failed',
                  payload: done ? prepared.value : { path: folder.path },
                  actorId: instance.systemId,
                })
              }),
            )
            if (prepared._tag === 'Failure') return yield* Effect.failCause(prepared.cause)
            ready.push({ worktree: prepared.value.worktree, branch: prepared.value.branch })
          }
          // Found by the branches it has now: a repository's docs may have named them otherwise.
          yield* indexTask(created.taskId)
          // Set up now, without waiting, so a draft's worktree is ready by the time its plan starts. One to run on a worker is set up
          // there: set up here too, its lead would be told of this one.
          if (input.workerRepositoryLimit === undefined) yield* (yield* Setups).begin(created.taskId)
          const [made] = ready
          return made === undefined ? created : { ...created, worktree: made.worktree, branch: made.branch }
        })

      /** A project still in the window, and its revision. */
      const projectOf = (projectId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [project] = yield* sql<{ id: ProjectId; revision: number }>`
            SELECT id, revision FROM projects WHERE id = ${projectId} AND archived_at IS NULL`
          return project ?? (yield* new NotFound({ kind: 'project', id: projectId }))
        })

      /** Records a change to a project as one of its own, so every read of the project reads again. */
      const changed = (projectId: string, type: string, payload: unknown, commandId: CommandId | undefined) =>
        Effect.gen(function* () {
          const project = yield* projectOf(projectId)
          const revision = yield* bumpRevision('projects', project.id, project.revision)
          yield* fact({
            projectId: project.id,
            aggregateType: 'project',
            aggregateId: project.id,
            revision,
            type,
            payload,
            actorId: instance.personId,
            ...(commandId === undefined ? {} : { commandId }),
          })
        })

      /** One of a project's repositories still in it. */
      const bindingOf = (projectId: string, repositoryId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [binding] = yield* sql<{ id: string; name: string; path: string | null }>`
            SELECT b.id, b.display_name AS name, l.path FROM repository_bindings b
            LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ${instance.deviceId}
            WHERE b.id = ${repositoryId} AND b.project_id = ${projectId} AND b.detached_at IS NULL`
          return binding ?? (yield* new NotFound({ kind: 'repository', id: repositoryId }))
        })

      const repositories = (projectId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          yield* projectOf(projectId)
          const rows = yield* sql<{
            id: string
            name: string
            path: string | null
            folder: string | null
            role: string
            changeTarget: ChangeTarget | null
            upstreamOfferAt: string | null
            remotes: string
            tasks: number
            recordedSetup: string | null
            base: string | null
            workToward: string | null
          }>`
            SELECT b.id, b.display_name AS name, l.path, b.folder, b.role, b.change_target, b.upstream_offer_at, b.remote_fingerprints AS remotes,
              b.recorded_setup, b.default_base_ref AS base, b.work_toward,
              (SELECT count(DISTINCT w.task_id) FROM folders w JOIN tasks k ON k.id = w.task_id
                WHERE w.binding_id = b.id AND k.state NOT IN ('done', 'abandoned')) AS tasks
            FROM repository_bindings b
            LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ${instance.deviceId}
            WHERE b.project_id = ${projectId} AND b.detached_at IS NULL
            ORDER BY b.created_at, b.rowid`
          return yield* Effect.forEach(rows, (row) =>
            Effect.gen(function* () {
              // Its remotes as its clone here has them; where there is none, as it was added.
              const named = row.path === null ? [] : yield* namedRemotes(row.path).pipe(Effect.orElseSucceed(() => []))
              const added = Option.getOrElse(
                Schema.decodeUnknownOption(Schema.fromJsonString(Schema.Array(Schema.String)))(row.remotes),
                () => [],
              )
              const fork = forkOf(named)
              // What Work toward offers: the branches of the remote its tasks start from, a fork's upstream where its work goes there, with that remote's default.
              const start =
                row.path === null
                  ? { remote: 'origin', base: row.base ?? 'main' }
                  : yield* startOf({ repository: row.path, base: row.base, changeTarget: row.changeTarget, toward: null }).pipe(
                      Effect.orElseSucceed(() => ({ remote: 'origin', base: row.base ?? 'main' })),
                    )
              return {
                id: row.id,
                name: row.name,
                path: row.path,
                folder: row.folder,
                branch: row.path === null ? null : ((yield* currentBranch(row.path)) ?? null),
                remote:
                  (named.find((remote) => remote.name === 'origin') ?? named[0])?.url ?? (row.path === null ? (added[0] ?? null) : null),
                role: Schema.is(RepositoryRole)(row.role) ? row.role : 'other',
                fork:
                  fork === null
                    ? null
                    : {
                        fork: fork.fork.path.join('/'),
                        upstream: fork.upstream.path.join('/'),
                        upstreamUrl: fork.upstream.url,
                        upstreamRemote: fork.upstream.remote,
                        by: fork.by,
                        target: row.changeTarget ?? 'fork',
                        offered: row.upstreamOfferAt !== null,
                      },
                tasks: row.tasks,
                setup: setupShown(row.recordedSetup),
                defaultBranch: start.base,
                workToward: row.workToward,
                branches: row.path === null ? [start.base] : yield* remoteBranches(row.path, start.remote, start.base),
              } satisfies ProjectRepository
            }),
          )
        })

      const rename = (projectId: string, name: string, commandId?: CommandId) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const trimmed = name.trim()
          if (trimmed === '') return yield* new ProjectRefused({ reason: 'no_name' })
          yield* sql.withTransaction(
            Effect.gen(function* () {
              const project = yield* projectOf(projectId)
              const revision = yield* change('projects', project.id, { name: trimmed })
              yield* fact({
                projectId: project.id,
                aggregateType: 'project',
                aggregateId: project.id,
                revision,
                type: 'project.renamed',
                payload: { name: trimmed },
                actorId: instance.personId,
                ...(commandId === undefined ? {} : { commandId }),
              })
            }),
          )
        })

      const setInk = (projectId: string, ink: ProjectInk, commandId?: CommandId) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          yield* sql.withTransaction(
            Effect.gen(function* () {
              const project = yield* projectOf(projectId)
              const revision = yield* change('projects', project.id, { ink })
              yield* fact({
                projectId: project.id,
                aggregateType: 'project',
                aggregateId: project.id,
                revision,
                type: 'project.ink_set',
                payload: { ink },
                actorId: instance.personId,
                ...(commandId === undefined ? {} : { commandId }),
              })
            }),
          )
        })

      const setTracker = (
        projectId: string,
        tracker: { readonly connectionId: string; readonly container: { readonly id: string; readonly name: string } | null } | null,
        commandId?: CommandId,
      ) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          yield* sql.withTransaction(
            Effect.gen(function* () {
              const project = yield* projectOf(projectId)
              if (tracker !== null) {
                const [connection] = yield* sql<{ id: string }>`
                  SELECT id FROM connections WHERE id = ${tracker.connectionId} AND device_id = ${instance.deviceId} AND state <> 'removed'`
                if (connection === undefined) return yield* new NotFound({ kind: 'connection', id: tracker.connectionId })
              }
              const revision = yield* change('projects', project.id, {
                trackerConnectionId: tracker?.connectionId ?? null,
                trackerContainerId: tracker?.container?.id ?? null,
                trackerContainerName: tracker?.container?.name ?? null,
              })
              yield* fact({
                projectId: project.id,
                aggregateType: 'project',
                aggregateId: project.id,
                revision,
                type: 'project.tracker_set',
                payload:
                  tracker === null ? { tracker: null } : { connectionId: tracker.connectionId, container: tracker.container?.name ?? null },
                actorId: instance.personId,
                ...(commandId === undefined ? {} : { commandId }),
              })
            }),
          )
        })

      const addRepositories = (projectId: string, path: string, commandId?: CommandId) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          yield* projectOf(projectId)
          const reading = yield* readFolder(path)
          if (reading.repositories.length === 0) return yield* new NotARepository({ path })
          // Each is added whole: a folder inside one adds the repository it is in.
          const found = yield* Effect.forEach(reading.repositories, (repository) =>
            Effect.gen(function* () {
              return {
                ...repository,
                folder: null,
                remotes: yield* remoteUrls(repository.path),
                base: yield* defaultBranch(repository.path),
              }
            }),
          )
          yield* sql.withTransaction(
            Effect.gen(function* () {
              const createdAt = yield* timestamp
              const bindings = yield* sql<{
                id: string
                slug: string
                path: string | null
                detachedAt: string | null
              }>`
                SELECT b.id, b.slug, l.path, b.detached_at FROM repository_bindings b
                LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ${instance.deviceId}
                WHERE b.project_id = ${projectId}`
              const slugs = bindings.map((binding) => binding.slug)
              const added: Array<string> = []
              for (const repository of found) {
                // Known by its root, whatever folder in it the project was opened at.
                const known = bindings.find((binding) => binding.path === repository.path)
                if (known !== undefined) {
                  // One left out before comes back, with its role and slug, so its tasks' worktrees still name it.
                  if (known.detachedAt !== null) {
                    yield* sql`UPDATE repository_bindings SET detached_at = NULL WHERE id = ${known.id}`
                    added.push(repository.name)
                  }
                  continue
                }
                const bindingId = yield* newId(Ids.repositoryBinding)
                const slug = freeSlug(slugify(repository.name, 'repository'), slugs)
                slugs.push(slug)
                yield* sql`INSERT INTO repository_bindings ${sql.insert({
                  id: bindingId,
                  projectId,
                  slug,
                  role: roleFor(repository.name),
                  displayName: repository.name,
                  remoteFingerprints: JSON.stringify(repository.remotes),
                  defaultBaseRef: repository.base,
                  folder: repository.folder,
                  createdAt,
                })}`
                yield* sql`INSERT INTO repository_locations ${sql.insert({
                  id: yield* newId(Ids.repositoryLocation),
                  projectId,
                  bindingId,
                  deviceId: instance.deviceId,
                  kind: 'existing',
                  path: repository.path,
                  observedRemotes: JSON.stringify(repository.remotes),
                  state: 'ready',
                  verifiedAt: createdAt,
                  createdAt,
                })}`
                yield* ownRunnable(projectId, bindingId, createdAt)
                added.push(repository.name)
              }
              if (added.length > 0) yield* changed(projectId, 'project.repositories_added', { repositories: added }, commandId)
            }),
          )
        })

      const leaveOut = (projectId: string, repositoryId: string, commandId?: CommandId) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          yield* sql.withTransaction(
            Effect.gen(function* () {
              const binding = yield* bindingOf(projectId, repositoryId)
              const [others] = yield* sql<{ n: number }>`
                SELECT count(*) AS n FROM repository_bindings WHERE project_id = ${projectId} AND detached_at IS NULL AND id <> ${binding.id}`
              if ((others?.n ?? 0) === 0) return yield* new ProjectRefused({ reason: 'last_repository' })
              yield* sql`UPDATE repository_bindings SET detached_at = ${yield* timestamp} WHERE id = ${binding.id}`
              yield* changed(projectId, 'project.repository_left_out', { repository: binding.name }, commandId)
            }),
          )
        })

      const setRepository = (input: {
        readonly projectId: string
        readonly repositoryId: string
        readonly role?: string
        readonly changeTarget?: string
        readonly notNow?: boolean
        /** Its setup as the person changed it in the project's settings (ADR-080). */
        readonly setup?: {
          readonly copy: ReadonlyArray<string>
          readonly commands: ReadonlyArray<string>
          /** Absent from a window that doesn't show it: the teardown kept stays. */
          readonly teardown?: ReadonlyArray<string> | undefined
        } | null
        readonly workToward?: string | null
        readonly commandId?: CommandId
      }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const binding = yield* bindingOf(input.projectId, input.repositoryId)
          // Each part is looked at before any is written, and they are written together: one refused changes nothing.
          const role = input.role
          if (role !== undefined && !Schema.is(RepositoryRole)(role)) return yield* new ProjectRefused({ reason: 'no_role' })
          const writes: Array<Effect.Effect<void, Failure | NotFound, Store>> = []
          if (input.workToward !== undefined) {
            const [bound] = yield* sql<{ base: string | null; changeTarget: string | null; workToward: string | null }>`
              SELECT default_base_ref AS base, change_target, work_toward FROM repository_bindings WHERE id = ${binding.id}`
            const workToward = yield* towardIn(
              { repository: binding.path ?? '', base: bound?.base ?? null, changeTarget: bound?.changeTarget ?? null, workToward: null },
              input.workToward,
            )
            if (workToward !== (bound?.workToward ?? null)) {
              // A branch its remote has, where new tasks start: else nothing changes.
              if (workToward !== null) {
                yield* towardThere(
                  { name: binding.name, path: binding.path, base: bound?.base ?? null, changeTarget: bound?.changeTarget ?? null },
                  workToward,
                )
              }
              writes.push(
                Effect.gen(function* () {
                  yield* sql`UPDATE repository_bindings SET work_toward = ${workToward} WHERE id = ${binding.id}`
                  yield* changed(input.projectId, 'project.work_toward_set', { repository: binding.name, workToward }, input.commandId)
                }),
              )
            }
          }
          if (input.setup === null) {
            // Cleared: nothing is kept, so the next task's lead works it out and records it again.
            writes.push(
              Effect.gen(function* () {
                yield* sql`UPDATE repository_bindings SET recorded_setup = NULL WHERE id = ${binding.id}`
                yield* changed(input.projectId, 'project.setup_cleared', { repository: binding.name }, input.commandId)
              }),
            )
          } else if (input.setup !== undefined) {
            // A window too old to show the teardown sends none: the one kept stays as it is.
            const [bound] =
              input.setup.teardown === undefined
                ? yield* sql<{
                    recorded: string | null
                  }>`SELECT recorded_setup AS recorded FROM repository_bindings WHERE id = ${binding.id}`
                : []
            const teardown = input.setup.teardown ?? recordedOf(bound?.recorded ?? null)?.teardown ?? []
            const tidy = setupOf({ ...input.setup, teardown })
            if ('refused' in tidy) return yield* new ProjectRefused({ reason: 'bad_setup' })
            writes.push(
              Effect.gen(function* () {
                // The person's: no task's lead recorded it (taskId null), so a lead asks before replacing it.
                const recorded = JSON.stringify({ ...tidy, at: yield* timestamp, taskId: null })
                yield* sql`UPDATE repository_bindings SET recorded_setup = ${recorded} WHERE id = ${binding.id}`
                yield* changed(input.projectId, 'project.setup_changed', { repository: binding.name, ...tidy }, input.commandId)
              }),
            )
          }
          const target = input.changeTarget
          const forked = target !== undefined || input.notNow === true
          if (forked && ((target !== undefined && !Schema.is(ChangeTarget)(target)) || (yield* forkAt(binding.path)) === null))
            return yield* new ProjectRefused({ reason: 'not_a_fork' })
          if (role !== undefined || forked)
            writes.push(
              Effect.gen(function* () {
                // Pushing upstream, chosen here or from the offer, answers the offer, as not now does: it isn't made again, switched back or not.
                const set = {
                  ...(role === undefined ? {} : { role }),
                  ...(target === undefined ? {} : { changeTarget: target }),
                  ...(target === 'upstream_branch' || input.notNow === true ? { upstreamOfferAt: yield* timestamp } : {}),
                }
                yield* sql`UPDATE repository_bindings SET ${sql.update(set)} WHERE id = ${binding.id}`
                yield* changed(input.projectId, 'project.repository_changed', { repository: binding.name, ...set }, input.commandId)
              }),
            )
          if (writes.length > 0) yield* sql.withTransaction(Effect.all(writes, { discard: true }))
        })

      /** One add of a parent remote at a time in a clone, so two asked at once add it once: the second finds it there. */
      const parentAdds = makeKeyedLock()

      const addParentRemote = (projectId: string, repositoryId: string, commandId?: CommandId) =>
        Effect.gen(function* () {
          const binding = yield* bindingOf(projectId, repositoryId)
          if (binding.path === null) return yield* new ProjectRefused({ reason: 'not_a_fork' })
          const path = binding.path
          return yield* parentAdds.withLock(
            path,
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              const remotes = yield* namedRemotes(path).pipe(Effect.orElseSucceed(() => []))
              const fork = forkOf(remotes)
              if (fork === null) return yield* new ProjectRefused({ reason: 'not_a_fork' })
              if (fork.upstream.remote !== null) return fork.upstream.remote
              const taken = new Set(remotes.map((remote) => remote.name))
              const name = taken.has('upstream') ? freeSlug('parent', [...taken]) : 'upstream'
              yield* git(path, 'remote', 'add', name, fork.upstream.url)
              // Its branches, to start tasks from; where it can't be reached now, the next fetch brings them. Its default branch
              // too, as refs/remotes/<name>/HEAD, so starting a task from it needn't ask the remote each time.
              if (yield* fetchRemote(path, name))
                yield* git(path, 'remote', 'set-head', name, '--auto').pipe(Effect.orElseSucceed(() => ''))
              yield* sql.withTransaction(
                changed(
                  projectId,
                  'project.repository_changed',
                  { repository: binding.name, parentRemote: name, url: fork.upstream.url },
                  commandId,
                ),
              )
              return name
            }),
          )
        })

      const remove = (projectId: string, commandId?: CommandId) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          return yield* sql.withTransaction(
            Effect.gen(function* () {
              const project = yield* projectOf(projectId)
              const at = yield* timestamp
              // Nothing it planned starts: each plan still proposed is declined, its countdown with it.
              const proposed = yield* sql<{ id: string }>`
                SELECT id FROM task_plans WHERE project_id = ${project.id} AND state = 'proposed'`
              for (const plan of proposed)
                yield* movePlanFrom(
                  plan.id,
                  { from: 'proposed', to: 'declined', set: { startsAt: null, decidedAt: at }, by: 'Projects.remove' },
                  { projectId: project.id, type: 'task_plan.declined', actorId: instance.personId },
                )
              // Its calls go: there is no one left to answer them.
              const calls = yield* sql<{ id: string }>`
                SELECT id FROM attention_requests WHERE project_id = ${project.id} AND state = 'open'`
              for (const call of calls) {
                const revision = yield* moveAttention(call.id, { to: 'withdrawn', by: 'Projects.remove' })
                yield* fact({
                  projectId: project.id,
                  aggregateType: 'attention_request',
                  aggregateId: call.id,
                  revision,
                  type: 'attention_request.withdrawn',
                  actorId: instance.personId,
                })
              }
              // Its runs end, cancelled, with the steps they were on: no step is told to carry on, or handed to another agent.
              const runs = yield* sql<{ id: string }>`
                SELECT id FROM runs WHERE project_id = ${project.id} AND state IN ('admitted', 'running', 'suspended')`
              for (const runRow of runs) {
                const attempts = yield* sql<{ id: string }>`
                  SELECT a.id FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
                  WHERE e.run_id = ${runRow.id} AND a.state IN ('ready', 'admitted', 'running', 'waiting_attention', 'verifying', 'held', 'reconciling')`
                for (const attempt of attempts)
                  // One held is held no longer: its row refuses a reason to hold once it is over.
                  yield* moveAttempt(attempt.id, { to: 'cancelled', set: { endedAt: at, holdReason: null }, by: 'Projects.remove' })
                const live = yield* sql<{ id: string; kind: 'run_attempts' | 'workflow_executions' }>`
                  SELECT id, 'run_attempts' AS kind FROM run_attempts WHERE run_id = ${runRow.id} AND state = 'active'
                  UNION ALL SELECT id, 'workflow_executions' AS kind FROM workflow_executions WHERE run_id = ${runRow.id} AND state = 'running'`
                for (const row of live) yield* change(row.kind, row.id, { state: 'cancelled', endedAt: at })
                const revision = yield* moveRun(runRow.id, { to: 'cancelled', set: { endedAt: at }, by: 'Projects.remove' })
                yield* fact({
                  projectId: project.id,
                  aggregateType: 'run',
                  aggregateId: runRow.id,
                  revision,
                  type: 'run.cancelled',
                  payload: { projectRemoved: true },
                  actorId: instance.personId,
                })
              }
              const revision = yield* change('projects', project.id, { archivedAt: at })
              yield* fact({
                projectId: project.id,
                aggregateType: 'project',
                aggregateId: project.id,
                revision,
                type: 'project.removed',
                actorId: instance.personId,
                ...(commandId === undefined ? {} : { commandId }),
              })
              // The threads agents may still be on, for the caller to stop.
              const threads = yield* sql<{
                threadId: string
              }>`SELECT DISTINCT thread_id FROM provider_sessions WHERE project_id = ${project.id}`
              return threads.map((thread) => thread.threadId)
            }),
          )
        })

      return Projects.of({
        read: (path) => run(read(path)),
        open: (input) => run(open(input)),
        createTask: (input) => run(createTask(input)),
        startChange: (input) => run(startChange(input)),
        repositories: (projectId) => run(repositories(projectId)),
        rename: (projectId, name, commandId) => run(rename(projectId, name, commandId)),
        setInk: (projectId, ink, commandId) => run(setInk(projectId, ink, commandId)),
        setTracker: (projectId, tracker, commandId) => run(setTracker(projectId, tracker, commandId)),
        addRepositories: (projectId, path, commandId) => run(addRepositories(projectId, real(path), commandId)),
        leaveOut: (projectId, repositoryId, commandId) => run(leaveOut(projectId, repositoryId, commandId)),
        setRepository: (input) => run(setRepository(input)),
        addParentRemote: (projectId, repositoryId, commandId) => run(addParentRemote(projectId, repositoryId, commandId)),
        remove: (projectId, commandId) => run(remove(projectId, commandId)),
      })
    }),
  )
}
