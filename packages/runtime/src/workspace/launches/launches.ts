import { existsSync, mkdirSync, readdirSync } from 'node:fs'
import { stat } from 'node:fs/promises'
import { dirname, join, sep } from 'node:path'
import type { Duplex } from 'node:stream'

import {
  workerNameOf,
  workerPreviewAddress,
  type WorkerPreviewRequest,
  type WorkerPreviewResponse,
  type WorkerPreviewRun,
} from '@althar/contracts'
import { type ActorId, Ids, newId, type ProjectId } from '@althar/domain'
import { bumpRevision, type Ledger } from '@althar/persistence-sqlite'
import { cleanUp, removeFully, spawnOwned } from '@althar/provider-adapters'
import { AgentRunOutcome } from '@althar/worker-protocol'
import type { WorkerManagedProcess } from '@althar/worker-protocol/agent-runs'
import { Clock, Context, Deferred, Duration, Effect, Exit, Fiber, Layer, Option, Schema, Scope, Semaphore } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'

import { redact } from '../../store/artifacts/diagnostics'
import { RuntimeConfig } from '../../store/instance/config'
import { copyAt, freshCopy } from '../worktrees/coordinatorFolder'
import { startOf } from '../projects/startsFrom'
import { bringBackThen } from '../worktrees/bringBack'
import { thisDevice } from '../../store/words/device'
import { Fetches, type Wanted } from '../../connections/codeHosts/fetches'
import { git } from '../../kit/git/git'
import { Instance } from '../../store/instance/instance'
import { filesNamed } from './keptRuns'
import { makeKeyedLock } from '../../kit/background/keyedLock'
import { type Carried, carried, saidOf } from '../../kit/errors/errorCodes'
import { NotFound } from '../../kit/errors/errors'
import { endingLine, printedMore, readable, servingAt, uncoloured } from './leftRunning'
import { composeEnvOf, RUN, WORK, workOf } from '../../kit/machine/machine'
import { addItem, updateItem } from '../../store/threads/threads'
import { Live } from '../../store/instance/live'
import { change, fact, timestamp } from '../../store/records/records'
import { shortCommand } from '../../policy/rules/shellCommands'
import { lineOf, type RunCommand, runOf, type Script, scriptsIn, setupIn } from '../../kit/machine/runCommand'
import { endedHow, installedAsLocked, runSpec } from './runProcess'
import { originsOf, shotOf, shotWords, VIEWPORT } from '../../store/artifacts/screenshots'
import { ASIDE_BUILDS, becomeTask, buildsAs } from '../tasks/scratch'
import { Setups } from './setups'
import { workerTornDown } from './teardowns'
import { defineTool, POOL } from '../../store/tools/toolDefinition'
import { type ToolAccess, ToolServer } from '../../agents/tools/toolServer'
import { ToolRefused } from '../../kit/errors/toolErrors'
import { taskWorker, type AssignedTerminal } from '../../store/plans/workerExecution'
import { workerCalled, workerRunOpening, workerRunRefusal } from '../workers/workerRun'
import { readWorkerPreview, workerPreviewPort } from '../workers/workerPreviewHttp'

/*
 * The project run by Althar itself, with no agent (ADR-023): the command that
 * runs a repository, such as `bun run dev`, kept for it or worked out from it,
 * started in a task's worktree to see what the task built, or in a copy of the
 * default branch to see the project as it is. Althar owns the process: it is
 * recorded as its own, in a process group of its own, stops when the person
 * stops it or Althar quits, and one an earlier launch left is stopped as an
 * agent's is. What it prints is read for where it answers, as what an agent
 * leaves running is. Runs are kept in memory: none outlives Althar.
 *
 * A project runs many things (ADR-044): its runnables, a list in the person's
 * order, the first its default, each in one of its repositories. One with no
 * command of its own is its repository's own way to run, as above; the rest
 * say theirs, and are made ready with their repository's setup. Several run
 * at once, one of each in a place; runs of the default branch share their
 * repository's copy, made fresh only where nothing of it runs there.
 *
 * A branch or a pull request runs too (ADR-066), with no task: Althar
 * fetches it itself, with its own sign-in (connections/codeHosts/fetches.ts), into a copy of its
 * own, made as the default branch's is and detached at what it fetched. The
 * copy is the run's alone and goes as the run does, stopped or ended by
 * itself; one an earlier launch left goes as Althar starts.
 */

/** A run as a client shows it. `taskId` is null for a copy of the default branch, or of a branch or pull request. */
export interface ShownLaunch {
  readonly id: string
  readonly taskId: string | null
  /** The branch or pull request it runs a copy of, as it reads at a glance: feature/x, PR #12 · feature/x; null for the default branch or a task's. */
  readonly branch: string | null
  /** Which of the project's runnables it runs. */
  readonly runnableId: string | null
  readonly workerId?: string
  /** Where it runs, in words: the task's title, or the default branch. */
  readonly where: string
  readonly command: string
  /** What it is at a glance: the runnable's name, or the command as it reads at a glance (policy/rules/rules.ts, shortCommand). */
  readonly label: string
  readonly url: string | null
  readonly startedAt: string
  readonly ended: { readonly at: string; readonly code: number | null } | null
}

/** One of a project's runnables as a client shows it: what it runs where it is shown, and who said how. */
export interface ShownRunnable {
  readonly id: string
  readonly name: string | null
  readonly command: string
  /** The repository it runs in, by name. */
  readonly repository: string
  /** It is its repository's own way to run, with no command of its own. */
  readonly own: boolean
  readonly from: 'repository' | 'person' | 'coordinator' | 'agent'
}

/** A branch or a pull request a run was asked for, as its card keeps it to run it again. */
type Ref = { readonly kind: 'branch' | 'pull_request'; readonly which: string }

const sameFolder = (folder: string, directory: { readonly dev: number; readonly ino: number }) =>
  Effect.promise(() =>
    stat(folder).then(
      (current) => current.dev === directory.dev && current.ino === directory.ino,
      (error: NodeJS.ErrnoException) => (error.code === 'ENOENT' || error.code === 'ENOTDIR' ? false : null),
    ),
  )

interface Launch {
  readonly id: string
  readonly projectId: string
  readonly taskId: string | null
  readonly runnableId: string | null
  readonly name: string | null
  readonly where: string
  /** The branch or pull request it runs, at a glance, and the commit Althar fetched of it; null for the default branch or a task's. */
  readonly branch: string | null
  readonly commit: string | null
  /** What was asked for, to run it again: the branch, or the pull request by its number. */
  readonly ref: Ref | null
  readonly bindingId: string
  readonly command: string
  /** The folder it runs in: where a terminal opened from it opens. */
  readonly folder: string
  /** The directory it started in, even if another is later put at the same path. */
  readonly directory: { readonly dev: number; readonly ino: number }
  readonly startedAt: string
  readonly close: Effect.Effect<void>
  /** The leader of its local process group, if it runs on this workspace. */
  readonly pid: number | null
  readonly workerId: string | null
  readonly preview?: {
    readonly open: NonNullable<WorkerManagedProcess['preview']>
    readonly requests: Semaphore.Semaphore
    port: number | null
  }
  /** Its card, in the thread it was asked for in; null where it was asked for in none. */
  card: string | null
  /** The end of what it printed, both streams. */
  printed: string
  /** The end of what it printed on stderr alone. */
  stderr: () => string
  url: string | null
  /** Where it answers on its worker, as the person reads it: its port by the worker's name (hermes-box:5173); null off a worker, or before it says. */
  shown: string | null
  /** How it ended by itself: its exit code, or the signal that killed it. */
  ended: { readonly at: string; readonly code: number | null; readonly signal: string | null } | null
  /** It was stopped, not ended by itself. */
  stopped: boolean
}

/** Why the project can't run that way: of which kind, its code, and its words for the person or an agent. */
export class LaunchRefused extends Schema.TaggedError<LaunchRefused>()('LaunchRefused', {
  /** `unknown`: nothing says how it runs; `elsewhere`: no copy here to run it in; `which`: the repository or runnable named isn't one, or none was in a project of several; `fetch`: the branch or pull request asked for couldn't be fetched; `aside`: an aside, which never sets its copy up to run. */
  why: Schema.Literals(['unknown', 'elsewhere', 'which', 'fetch', 'aside']),
  code: carried<'LaunchRefused'>(),
  message: Schema.String,
}) {}

/** Of which kind each refusal is, by its code's why: those not here are of none to run here (`elsewhere`). */
const kinds: Partial<Record<Carried<'LaunchRefused'>['why'], LaunchRefused['why']>> = {
  no_repository_named: 'which',
  branch_in_worktree: 'which',
  runnable_gone: 'which',
  other_repository: 'which',
  which_repository: 'which',
  which_repository_in: 'which',
  aside: 'aside',
  no_way_to_run: 'unknown',
  unfetched: 'fetch',
}

/** Refused by its code, in its words; what names this computer, or what a worker or a fetch said, in the workspace's (`said`). */
const launchRefused = (code: Omit<Carried<'LaunchRefused'>, '_tag'>, said?: string) => {
  const full: Carried<'LaunchRefused'> = { _tag: 'LaunchRefused', ...code }
  return new LaunchRefused({ why: kinds[code.why] ?? 'elsewhere', code: full, message: saidOf(full, said) })
}

/** How often, and for how long, a run is read for where it answers. */
const SERVING_EVERY = Duration.millis(500)
const SERVING_TRIES = 1_200
/** How long an agent waits for a run it started to say where it answers, so it can give the person a link, or read it. */
const ANSWERING_WITHIN = Duration.seconds(30)
/** How many of the last lines a run printed an agent reads, when it ended at once. */
const LAST_LINES = 15
/** How many runs that left the list, stopped, cleared or run again, still say what they printed: their cards stay in the thread. */
const KEPT_AFTER = 24

interface Binding {
  readonly id: string
  readonly slug: string
  readonly name: string
  /** The branch the project works toward there (ADR-093), its default branch unless it says: what a run with no task runs a copy of. */
  readonly base: string | null
  /** Its default branch, where its work goes, and the branch it works toward: where a run with no task starts, as its tasks do. */
  readonly defaultBase: string | null
  readonly changeTarget: string | null
  readonly workToward: string | null
  readonly within: string | null
  readonly repository: string
  readonly runCommand: string | null
  readonly runSetup: string | null
}

/** One of a project's runnables as kept: a null command is its repository's own way; who kept it, by their actor's kind and agent. */
interface Kept {
  readonly id: string
  readonly bindingId: string
  readonly name: string | null
  readonly command: string | null
  readonly actorKind: string | null
  readonly agentId: string | null
  /** The task it was kept for, by its lead: it goes once that task's worktrees are cleaned up. */
  readonly taskId: string | null
}

type Store = SqlClient.SqlClient | SecureRandom.SecureRandom | Instance | RuntimeConfig | Live | Ledger

/** Where a branch's runs keep their copies, in a project's folder: each run's its own, by its id. */
const BRANCH_COPIES = '.runs'

export class Launches extends Context.Service<
  Launches,
  {
    /**
     * Runs one of the project's runnables, the one asked for, else the first
     * that says how it runs here, of the repository named where one is: in
     * the task's worktree, or a copy of the default branch, or, with `ref`
     * and no task, a copy of its own of a branch or pull request Althar
     * fetches for it. A run of it already there, in the same place, is the
     * one returned.
     */
    start(input: {
      readonly projectId: string
      readonly taskId: string | null
      readonly runnableId?: string
      readonly repository?: string
      /** The thread it was asked for in, where its card goes; null for none. */
      readonly threadId: string | null
      readonly ref?: Exclude<Wanted, { readonly kind: 'tag' }>
    }): Effect.Effect<ShownLaunch, unknown>
    /** Stops a run; it goes from the list. */
    stop(id: string): Effect.Effect<void>
    /** Clears a run that ended by itself from the list. */
    clear(id: string): Effect.Effect<void>
    /**
     * What a run has printed, both streams, without colours: the end of it.
     * It stays readable a while after the run leaves the list, for its card;
     * none outlives Althar.
     */
    output(id: string): Effect.Effect<{ readonly text: string; readonly dropped: number }, NotFound>
    preview(input: WorkerPreviewRequest): Effect.Effect<WorkerPreviewResponse, LaunchRefused>
    previewSocket(input: WorkerPreviewRun): Effect.Effect<Duplex, LaunchRefused>
    /**
     * Stops every run of the project, or only the task's, and clears those
     * that ended: the project is removed, or the task settled, and nothing is
     * left to stop them from.
     */
    stopAll(projectId: string, taskId?: string, startedBy?: string): Effect.Effect<void>
    /** The project's runs, in the order they started. */
    ofProject(projectId: string): Effect.Effect<ReadonlyArray<ShownLaunch>>
    /**
     * Where a terminal opens: the folder the run named ran in, while it is
     * there; else the task's worktree, or the project's own repository, at
     * the folder in it the project is about; the first repository of several.
     * With where that is, in words: the run's, the task's title, or the
     * repository's name.
     */
    terminalFolder(input: { readonly projectId: string; readonly taskId: string | null; readonly launchId?: string }): Effect.Effect<
      {
        readonly path: string
        readonly where: string
        /** What its shell is told beside what it inherits: in a task's own worktree, the stack its folder names. */
        readonly env?: Readonly<Record<string, string>>
        /** The task works on a worker: its terminal opens in its folder there, opened for it where nothing holds it. */
        readonly worker?: Omit<AssignedTerminal, 'cols' | 'rows' | 'output' | 'front'>
      },
      unknown
    >
    /** Every run still running, by its process, in every project: for how hard each works (`read/usage/machineLoad.ts`). */
    processes(): Effect.Effect<ReadonlyArray<{ readonly pid: number; readonly projectId: string; readonly taskId: string | null }>>
    /**
     * Whether something runs from the task's folder, or is starting to: it stays while it does (ADR-056). With `since`, only
     * what started then or after counts: what a settled task ran from before it settled holds nothing.
     */
    using(taskId: string, since?: string): Effect.Effect<boolean>
    /** What the project runs, in its order, as run for the task or the default branch: those that say how they run there. */
    runnables(projectId: string, taskId: string | null): Effect.Effect<ReadonlyArray<ShownRunnable>, unknown>
    /** Keeps how a repository runs, or, with null, goes back to working it out. Says which repository. */
    keep(input: {
      readonly projectId: string
      readonly repository?: string
      readonly run: RunCommand | null
      readonly actorId: ActorId
    }): Effect.Effect<string, unknown>
    /**
     * Keeps something for the project to run: a new one, at the end of the
     * list, unless the same is kept already; or, by id, a change to one. A
     * null command is its repository's own way. Kept for a task, by its lead,
     * it goes once that task's worktrees are cleaned up (`dropCleanedUp`);
     * kept or changed by anyone else, it belongs to no task. One the person
     * kept or changed stays theirs, whoever changes it after. Says which it is.
     */
    keepRunnable(input: {
      readonly projectId: string
      readonly id?: string
      readonly name: string | null
      readonly command: string | null
      readonly repository?: string
      readonly actorId: ActorId
      readonly taskId?: string | null
    }): Effect.Effect<{ readonly id: string; readonly name: string | null; readonly repository: string }, unknown>
    /** Drops one of the project's runnables; a run of it goes on until stopped. */
    dropRunnable(input: { readonly projectId: string; readonly id: string; readonly actorId: ActorId }): Effect.Effect<void, unknown>
    /**
     * Drops the runnables tasks' leads kept, of the task named or of every
     * task, once all that task's worktrees are cleaned up, each with a line
     * in its project's record: what they run mostly lived only on the task's
     * branch. One whose every file it names is on its repository's default
     * branch, as when its config merged, or whose files can't be told for
     * sure, stays, and belongs to no task from then; so does one the person
     * kept or changed. One whose repository can't be read here now waits for
     * the next sweep. Only one still as it was read goes. Says the names of
     * those dropped.
     */
    dropCleanedUp(taskId?: string): Effect.Effect<ReadonlyArray<string>, unknown>
    /** Puts the project's runnables in this order, the first its default; any not named keep theirs, after. */
    orderRunnables(input: {
      readonly projectId: string
      readonly ids: ReadonlyArray<string>
      readonly actorId: ActorId
    }): Effect.Effect<void, unknown>
    /** The scripts in the project's package.json files, each repository's as it is here. */
    scripts(projectId: string): Effect.Effect<ReadonlyArray<Script & { readonly repository: string }>, unknown>
  }
>()('@althar/runtime/Launches') {
  static readonly layer: Layer.Layer<Launches, never, Store | ToolServer | Setups | Fetches> = Layer.effect(
    Launches,
    Effect.gen(function* () {
      const context = yield* Effect.context<Store>()
      const provide = <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.provideContext(effect, context)
      const instance = yield* Instance
      const setups = yield* Setups
      const live = yield* Live
      const config = yield* RuntimeConfig
      const toolServer = yield* ToolServer
      const fetches = yield* Fetches
      // How a task's folder opens on its worker for its branch to go up from there (ADR-103), as a command's would.
      config.workers?.openingOn?.((worktree) =>
        Effect.runPromise(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const [task] = yield* sql<{ taskId: string; projectId: string }>`
              SELECT w.task_id, t.project_id FROM folders w JOIN tasks t ON t.id = w.task_id
              WHERE w.path = ${worktree} AND w.device_id = ${instance.deviceId} AND w.access = 'write'`
            if (task === undefined) return null
            const workerId = yield* taskWorker(task.taskId)
            if (workerId === null) return null
            return yield* workerRunOpening({
              setups,
              platform: config.workers,
              projectId: task.projectId,
              taskId: task.taskId,
              workerId,
              toolPort: toolServer.port,
              deviceId: instance.deviceId,
            })
          }).pipe(
            Effect.orElseSucceed(() => null),
            provide,
          ),
        ),
      )
      // A teardown a worker ran as it let a task's folder go that didn't go through: said in its thread, as one here is.
      config.workers?.tornOn?.((workerId, torn) => Effect.runPromise(workerTornDown(workerId, torn).pipe(provide)))
      // What a task's folder on its worker had that never came here, set aside there as it opened again: said in its thread.
      config.workers?.setAsideOn?.((kept) =>
        Effect.runPromise(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const [lead] = yield* sql<{ threadId: string; projectId: string }>`
              SELECT h.id AS thread_id, t.project_id FROM folders w JOIN tasks t ON t.id = w.task_id
              JOIN threads h ON h.task_id = t.id AND h.kind = 'task'
              WHERE w.path = ${kept.worktree} AND w.device_id = ${instance.deviceId} AND w.access = 'write'`
            if (lead === undefined) return
            const name = workerCalled(config.workers, lead.projectId, kept.workerId)
            const folder = kept.directory === '' ? 'task’s folder' : `task’s ${kept.directory} folder`
            const had = `The ${folder} there had changes that never came here, as after a crash or a forced stop.`
            yield* addItem({ projectId: lead.projectId as ProjectId, threadId: lead.threadId }, 'notice', {
              source: 'runtime',
              severity: 'warning',
              title: `Work only ${name} had was set aside`,
              description:
                kept.came === true
                  ? `${had} All of them are kept, here and there, at ${kept.ref}: run git stash apply ${kept.ref} in the ${folder} to bring them back.`
                  : `${had} All of them are kept there, at ${kept.ref}: run git stash apply ${kept.ref} in the ${folder} on ${name} to bring them back. They couldn’t come here: ${kept.came.why}`,
            })
          }).pipe(Effect.ignore, provide),
        ),
      )
      // Every run lives in this scope: closed, as Althar stops, each run's process group is stopped.
      const launchesScope = yield* Scope.fork(yield* Effect.scope, 'parallel')
      const launches = new Map<string, Launch>()
      // Runs that left the list, the latest last: what each printed is still read from its card.
      const leftBehind = new Map<string, Launch>()
      /** Takes a run off the list, keeping what it printed to read, and what it prints still as its group stops. */
      const forget = (launch: Launch) => {
        launches.delete(launch.id)
        leftBehind.delete(launch.id)
        leftBehind.set(launch.id, launch)
        for (const old of leftBehind.keys()) {
          if (leftBehind.size <= KEPT_AFTER) break
          leftBehind.delete(old)
        }
      }
      // A run's card an earlier launch left open says its run stopped: none outlives Althar.
      yield* provide(
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const open = yield* sql<{ id: string; projectId: string; content: string }>`
            SELECT id, project_id, content FROM thread_items WHERE kind = 'run' AND json_extract(content, '$.ended') IS NULL`
          const at = yield* timestamp
          for (const card of open)
            yield* updateItem(card.projectId as ProjectId, card.id, 'run', {
              ...(JSON.parse(card.content) as Record<string, unknown>),
              ended: { at, code: null, stopped: true, last: null },
            })
        }),
      ).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not close the cards of earlier runs', cause)))
      // A branch's copy an earlier launch left goes with its run: none outlives Althar.
      const projects = yield* Effect.try(() => (existsSync(config.worktreeRoot) ? readdirSync(config.worktreeRoot) : [])).pipe(
        Effect.orElseSucceed((): ReadonlyArray<string> => []),
      )
      for (const project of projects) {
        const folder = join(config.worktreeRoot, project)
        const inside = yield* Effect.orElseSucceed(
          Effect.try(() => readdirSync(folder)),
          (): ReadonlyArray<string> => [],
        )
        // And any set aside to go, as a runtime that removes them behind its window leaves them where it is stopped first.
        for (const name of inside)
          if (name === BRANCH_COPIES || name.startsWith(`${BRANCH_COPIES}-`))
            yield* cleanUp(join(folder, name), 'copies of branches earlier runs ran from')
      }

      const shown = (launch: Launch): ShownLaunch => ({
        id: launch.id,
        taskId: launch.taskId,
        branch: launch.branch,
        runnableId: launch.runnableId,
        ...(launch.workerId === null ? {} : { workerId: launch.workerId }),
        where: launch.where,
        command: launch.command,
        label: launch.name ?? shortCommand(launch.command),
        url: launch.url,
        ...(launch.shown === null ? {} : { shown: launch.shown }),
        startedAt: launch.startedAt,
        ended: launch.ended === null ? null : { at: launch.ended.at, code: launch.ended.code },
      })
      const ofProject = (projectId: string) => [...launches.values()].filter((launch) => launch.projectId === projectId).map(shown)
      const told = (projectId: string) => live.publish({ _tag: 'Launches', projectId, launches: ofProject(projectId) })

      const bindingsOf = (projectId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          return yield* sql<Binding>`
            SELECT b.id, b.slug, b.display_name AS name, coalesce(b.work_toward, b.default_base_ref) AS base,
              b.default_base_ref AS default_base, b.change_target, b.work_toward, b.folder AS within,
              l.path AS repository, b.run_command, b.run_setup
            FROM repository_bindings b
            JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ${instance.deviceId}
            WHERE b.project_id = ${projectId} AND b.detached_at IS NULL
            ORDER BY b.created_at, b.rowid`
        })

      /** The project's runnables as kept, in its order. */
      const keptOf = (projectId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          return yield* sql<Kept>`
            SELECT r.id, r.binding_id, r.name, r.command, a.kind AS actor_kind, a.agent_id, r.task_id
            FROM runnables r LEFT JOIN actors a ON a.id = r.kept_by_actor_id
            WHERE r.project_id = ${projectId} AND r.dropped_at IS NULL
            ORDER BY r.position, r.created_at, r.rowid`
        })

      /** Where a repository runs for a task: its worktree, or the folder in it the project is about; never a copy it only reads, as a review's. */
      const worktreesOf = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const rows = yield* sql<{ bindingId: string; path: string }>`
            SELECT binding_id, path FROM folders WHERE task_id = ${taskId} AND device_id = ${instance.deviceId} AND access = 'write'`
          return new Map(rows.map((row) => [row.bindingId, row.path]))
        })

      const within = (binding: Binding, root: string) => (binding.within === null ? root : join(root, binding.within))

      /** How a repository runs in a folder: as kept for it, else as what is in the folder says. */
      const runIn = (binding: Binding, folder: string, root: string, platform = process.platform): RunCommand | null =>
        runOf({ command: binding.runCommand, setup: binding.runSetup }, folder, root, platform)

      /** How a runnable runs from a root: its repository's own way, or its command after its repository's setup; null where its own way can't be told. */
      const runOfKept = (kept: Kept, binding: Binding, root: string, platform = process.platform): RunCommand | null => {
        const folder = within(binding, root)
        return kept.command === null
          ? runIn(binding, folder, root, platform)
          : { command: kept.command, setup: binding.runSetup ?? setupIn(folder, root, platform) }
      }

      /** Who said how a runnable runs: worked out from its repository, or kept by the person, the coordinator or another agent. */
      const fromOf = (kept: Kept, binding: Binding): ShownRunnable['from'] =>
        kept.command === null
          ? binding.runCommand === null
            ? 'repository'
            : 'agent'
          : kept.actorKind === 'person'
            ? 'person'
            : kept.agentId === 'coordinator'
              ? 'coordinator'
              : 'agent'

      /** The repositories a run can be in, the one named first and alone, each with the root it runs from now. */
      const placesOf = (projectId: string, taskId: string | null, named: string | undefined) =>
        Effect.gen(function* () {
          const bindings = yield* bindingsOf(projectId)
          const worktrees = taskId === null ? null : yield* worktreesOf(taskId)
          const here = bindings.flatMap((binding) => {
            const root = worktrees === null ? binding.repository : worktrees.get(binding.id)
            return root === undefined ? [] : [{ binding, root }]
          })
          if (named === undefined) return here
          const wanted = named.trim().toLowerCase()
          const found = here.filter(({ binding }) => binding.name.toLowerCase() === wanted || binding.slug === wanted)
          if (found.length === 0)
            return yield* launchRefused({
              why: 'no_repository_named',
              repository: named,
              ...(taskId === null ? {} : { task: true }),
              repositories: here.map(({ binding }) => binding.name),
            })
          return found
        })

      const runnables = (projectId: string, taskId: string | null) =>
        provide(
          Effect.gen(function* () {
            const places = yield* placesOf(projectId, taskId, undefined)
            return (yield* keptOf(projectId)).flatMap((kept): ReadonlyArray<ShownRunnable> => {
              const place = places.find(({ binding }) => binding.id === kept.bindingId)
              // A finished task's folder that was removed says how it runs from its repository's own folder, until running
              // brings it back (ADR-056).
              const root = place === undefined ? null : existsSync(place.root) ? place.root : place.binding.repository
              const run = place === undefined || root === null ? null : runOfKept(kept, place.binding, root)
              return place === undefined || run === null
                ? []
                : [
                    {
                      id: kept.id,
                      name: kept.name,
                      command: run.command,
                      repository: place.binding.name,
                      own: kept.command === null,
                      from: fromOf(kept, place.binding),
                    },
                  ]
            })
          }),
        )

      /**
       * A copy of the repository's default branch to run, Althar's own: made
       * fresh as a run starts, unless something of the repository runs from it
       * now, which a fresh copy would change under it.
       */
      /**
       * The branch each repository's run copy was made of, by binding: what a run there runs, which stays as it was while
       * one runs there, even where the project's Work toward has moved since (ADR-093).
       */
      const copiedOf = new Map<string, string>()
      const runCopy = (projectId: string, binding: Binding) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [project] = yield* sql<{ slug: string }>`SELECT slug FROM projects WHERE id = ${projectId}`
          const folder = join(config.worktreeRoot, project?.slug ?? projectId, '.run')
          mkdirSync(folder, { recursive: true })
          const path = join(folder, binding.slug)
          const busy = [...launches.values()].some(
            (launch) => launch.taskId === null && launch.branch === null && launch.bindingId === binding.id && launch.ended === null,
          )
          if (!busy || !existsSync(path)) {
            const { remote, base } = yield* startOf({
              repository: binding.repository,
              base: binding.defaultBase,
              changeTarget: binding.changeTarget,
              toward: binding.workToward,
            })
            yield* freshCopy(binding.repository, path, base, binding.repository, remote)
            yield* installedAsLocked(path)
            // The branch the copy is of, as resolved: a fork's upstream's default, where its work goes there, needn't be named as its own.
            copiedOf.set(binding.id, base)
          }
          return { path, branch: copiedOf.get(binding.id) ?? binding.base ?? 'main' }
        })

      /** A run's card as its thread keeps it: what it runs, where it answers, and how it ended, with its last line. */
      const cardOf = (launch: Launch) => ({
        launchId: launch.id,
        taskId: launch.taskId,
        branch: launch.branch,
        ref: launch.ref,
        runnableId: launch.runnableId,
        name: launch.name ?? shortCommand(launch.command),
        where: launch.where,
        command: launch.command,
        url: launch.url,
        ...(launch.shown === null ? {} : { shown: launch.shown }),
        startedAt: launch.startedAt,
        ended:
          launch.ended === null
            ? null
            : {
                at: launch.ended.at,
                code: launch.ended.code,
                stopped: launch.stopped,
                last: launch.stopped ? null : endingLine(launch.printed, launch.ended.code, launch.stderr()),
              },
      })
      /** Keeps a run's card in step with it. */
      const toldCard = (launch: Launch) =>
        launch.card === null
          ? Effect.void
          : provide(updateItem(launch.projectId as ProjectId, launch.card, 'run', cardOf(launch))).pipe(
              Effect.catchCause((cause) => Effect.logWarning('Could not keep a run’s card', cause)),
            )

      /** Reads what a run prints, now and then, until it says where it answers, ends, or a while goes by. */
      const watchServing = (launch: Launch) =>
        Effect.gen(function* () {
          for (let tries = 0; tries < SERVING_TRIES; tries += 1) {
            if (launch.url !== null || launch.ended !== null || !launches.has(launch.id)) return
            const url = servingAt(launch.printed)
            if (url !== null) {
              if (launch.preview !== undefined) {
                const port = workerPreviewPort(url)
                if (port === null) return
                launch.preview.port = port
                launch.url = workerPreviewAddress(launch.projectId, launch.id)
                if (launch.workerId !== null) launch.shown = `${workerCalled(config.workers, launch.projectId, launch.workerId)}:${port}`
              } else launch.url = url
              yield* toldCard(launch)
              return yield* told(launch.projectId)
            }
            yield* Effect.sleep(SERVING_EVERY)
          }
        })

      /*
       * One run starts at a time in a place, the default branch's copy or a
       * task's worktree: a second asking waits until the first is in
       * `launches`, so it neither freshens the copy under it nor starts the
       * same one twice.
       */
      const startLocks = makeKeyedLock()
      const placeKey = (projectId: string, taskId: string | null) => `${projectId}:${taskId ?? ''}`

      /**
       * The run of it already going, which is the one there is: two would want the same port. One being stopped isn't, but
       * holds its port and its folder until it is over, so the next waits for that.
       */
      const goingOn = (same: (launch: Launch) => boolean) =>
        Effect.gen(function* () {
          const over = new Set<Launch>()
          for (;;) {
            const found = [...launches.values()].find((launch) => launch.ended === null && !over.has(launch) && same(launch))
            if (found === undefined || !found.stopped) return found
            yield* found.close
            over.add(found)
          }
        })

      /** One that ended there by itself goes as the next of it starts, which says how it runs now: said at once, as the next may not start. */
      const forgetEnded = (projectId: string, same: (launch: Launch) => boolean) =>
        Effect.suspend(() => {
          const ended = [...launches.values()].filter((launch) => launch.ended !== null && same(launch))
          ended.forEach(forget)
          return ended.length === 0 ? Effect.void : told(projectId)
        })

      /** Tasks something is starting to run from, by how many: their folders stay while it does (ADR-056). */
      const startingFrom = new Map<string, number>()
      /**
       * Runs `effect`, which starts something from the task's folder: a
       * folder removed once it finished comes back first, and is marked as
       * being started from before anything can remove it again, until what
       * starts runs, or doesn't (ADR-056).
       */
      const fromFolder = <A, E, R>(taskId: string | null, effect: Effect.Effect<A, E, R>) =>
        taskId === null
          ? effect
          : Effect.acquireUseRelease(
              bringBackThen(
                taskId,
                instance.personId,
                Effect.sync(() => void startingFrom.set(taskId, (startingFrom.get(taskId) ?? 0) + 1)),
              ),
              () => effect,
              () =>
                Effect.sync(() => {
                  const left = (startingFrom.get(taskId) ?? 1) - 1
                  if (left > 0) startingFrom.set(taskId, left)
                  else startingFrom.delete(taskId)
                }),
            )

      const start = (input: {
        readonly projectId: string
        readonly taskId: string | null
        readonly runnableId?: string
        readonly repository?: string
        /** The thread it was asked for in, where its card goes; null for none. */
        readonly threadId: string | null
        readonly ref?: Exclude<Wanted, { readonly kind: 'tag' }>
      }) =>
        input.ref !== undefined
          ? input.taskId !== null
            ? Effect.fail(launchRefused({ why: 'branch_in_worktree' }))
            : startRef({ ...input, ref: input.ref })
          : provide(
              // The folder first: its removal holds it as it waits for this place's starts (`stopAll`), so a start with its place
              // held never waits for the folder.
              fromFolder(
                input.taskId,
                startLocks.withLock(
                  placeKey(input.projectId, input.taskId),
                  Effect.gen(function* () {
                    const sql = yield* SqlClient.SqlClient
                    // An aside's copy is never set up, so nothing of the project runs from it: running it makes it a task (store/threads/cards.ts).
                    if (input.taskId !== null && (yield* buildsAs(input.taskId)) === 'never') return yield* launchRefused({ why: 'aside' })
                    // A task's folder is set up before anything runs from it, however it came back: here, or as it opened, or before (ADR-056).
                    const workerId = input.taskId === null ? null : yield* taskWorker(input.taskId)
                    const platform = workerId === null ? process.platform : 'linux'
                    if (input.taskId !== null && workerId === null) yield* setups.ready(input.taskId)
                    const places = yield* placesOf(input.projectId, input.taskId, input.repository)
                    if (places.length === 0)
                      return yield* input.taskId === null
                        ? launchRefused({ why: 'project_not_here' }, `The project has no repository on ${thisDevice()} to run.`)
                        : launchRefused({ why: 'task_not_here' })
                    const kept = yield* keptOf(input.projectId)
                    const asked = input.runnableId === undefined ? undefined : kept.find((one) => one.id === input.runnableId)
                    if (input.runnableId !== undefined && asked === undefined) return yield* launchRefused({ why: 'runnable_gone' })
                    if (asked !== undefined && !places.some(({ binding }) => binding.id === asked.bindingId))
                      return yield* input.taskId === null
                        ? launchRefused({ why: 'repository_not_here' }, `Its repository has no copy on ${thisDevice()} to run it in.`)
                        : launchRefused({ why: 'task_repository_not_here' })
                    // The one asked for, else the first of those here that says how it runs, as the place's copy is now.
                    let chosen: { readonly kept: Kept; readonly binding: Binding } | undefined
                    for (const one of asked === undefined ? kept : [asked]) {
                      const place = places.find(({ binding }) => binding.id === one.bindingId)
                      if (place !== undefined && runOfKept(one, place.binding, place.root, platform) !== null) {
                        chosen = { kept: one, binding: place.binding }
                        break
                      }
                    }
                    if (chosen === undefined)
                      return yield* launchRefused({ why: 'no_way_to_run', repositories: places.map(({ binding }) => binding.name) })
                    const same = (launch: Launch) =>
                      launch.taskId === input.taskId && launch.branch === null && launch.runnableId === chosen.kept.id
                    const running = yield* goingOn(same)
                    if (running !== undefined) return shown(running)
                    yield* forgetEnded(input.projectId, same)
                    const { binding } = chosen
                    const copy = input.taskId === null ? yield* runCopy(input.projectId, binding) : null
                    const at = copy?.path ?? places.find((place) => place.binding.id === binding.id)?.root ?? ''
                    const folder = within(binding, at)
                    const run = runOfKept(chosen.kept, binding, at, platform)
                    if (run === null) return yield* launchRefused({ why: 'no_way_to_run', repositories: [binding.name] })
                    // An aside of start_task's that really runs is a task from here, its copy set up first.
                    if (input.taskId !== null && (yield* buildsAs(input.taskId)) === 'becomes') {
                      yield* becomeTask(input.taskId)
                      if (workerId === null) yield* setups.ready(input.taskId)
                    }
                    // Where it runs, in words: what the task is, or the branch its copy is of, which may be the one before Work toward moved.
                    const [task] =
                      input.taskId === null ? [] : yield* sql<{ title: string }>`SELECT title FROM tasks WHERE id = ${input.taskId}`
                    return yield* launchIn({
                      id: yield* newId(Ids.process),
                      projectId: input.projectId,
                      taskId: input.taskId,
                      threadId: input.threadId,
                      kept: chosen.kept,
                      binding,
                      run,
                      folder,
                      where: task?.title ?? copy?.branch ?? binding.base ?? 'main',
                      branch: null,
                      copy: null,
                      ...(workerId === null ? {} : { worker: { id: workerId, worktree: at } }),
                    })
                  }),
                ),
              ),
            )

      /**
       * Removes a branch's copy, Althar's own, once nothing runs from it; one a run still writes in a moment is tried
       * again, and one that stays is logged and left (`cleanUp`).
       */
      const removeCopy = (copy: string) =>
        Effect.gen(function* () {
          for (let tries = 0; tries < 2 && existsSync(copy); tries += 1) {
            yield* Effect.ignore(removeFully(copy))
            if (existsSync(copy)) yield* Effect.sleep(Duration.millis(300))
          }
          yield* cleanUp(copy, 'a copy of a branch a run ran from')
        })

      /**
       * What starts in a folder of a task's own worktree is told the Compose stack the task's folder names, as its setup,
       * its agents and its teardown are (kit/machine/machine.ts); nothing in the person's checkout, Local, or another
       * tool's folder.
       */
      const stackIn = (taskId: string | null, folder: string) =>
        Effect.gen(function* () {
          if (taskId === null) return {}
          const sql = yield* SqlClient.SqlClient
          const own = yield* sql<{ path: string }>`
            SELECT path FROM folders WHERE task_id = ${taskId} AND device_id = ${instance.deviceId} AND kind IS NULL
              AND made_by IS NULL AND state = 'ready'`
          const found = own.find(({ path }) => folder === path || folder.startsWith(path + sep))
          return found === undefined ? {} : composeEnvOf(dirname(found.path))
        })

      /**
       * A run on a worker that didn't start there, as its card says it in the thread it was asked for in: failed, with why as
       * its last line, beside Run again, rather than said only once where the person pressed Run.
       */
      const refusedOnWorker = (
        input: { readonly id: string; readonly projectId: string; readonly taskId: string | null; readonly threadId: string | null },
        shown: { readonly kept: Kept; readonly where: string; readonly command: string },
        error: unknown,
      ) =>
        input.threadId === null || !(error instanceof LaunchRefused) || !error.code.why.startsWith('worker')
          ? Effect.void
          : Effect.gen(function* () {
              const at = yield* timestamp
              yield* addItem({ projectId: input.projectId as ProjectId, threadId: input.threadId! }, 'run', {
                launchId: input.id,
                taskId: input.taskId,
                branch: null,
                ref: null,
                runnableId: shown.kept.id,
                name: shown.kept.name ?? shortCommand(shown.command),
                where: shown.where,
                command: shown.command,
                url: null,
                startedAt: at,
                ended: { at, code: null, stopped: false, last: error.message },
              })
            }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not post a run’s card', cause)))

      /**
       * Starts a run in a folder, Althar's own process: recorded before it is
       * spawned, its card in the thread it was asked for in, what it prints
       * read for where it answers; a copy of its own goes as it does.
       */
      const launchIn = (input: {
        readonly id: string
        readonly projectId: string
        readonly taskId: string | null
        readonly threadId: string | null
        readonly kept: Kept
        readonly binding: Binding
        readonly run: RunCommand
        readonly folder: string
        readonly where: string
        readonly branch: { readonly label: string; readonly commit: string; readonly ref: Ref } | null
        /** The run's own copy, removed as it ends or is stopped. */
        readonly copy: string | null
        readonly worker?: { readonly id: string; readonly worktree: string }
      }) =>
        provide(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const { id, run, folder, binding, worker } = input
            const startCommand = config.workers?.startCommand
            if (worker !== undefined && startCommand === undefined)
              return yield* launchRefused({ why: 'worker_old', worker: workerNameOf(worker.id) })
            // On a worker, what really keeps it from running there now: away, or at work on another task.
            const refusal =
              worker === undefined || input.taskId === null
                ? undefined
                : yield* workerRunRefusal({
                    platform: config.workers,
                    projectId: input.projectId,
                    taskId: input.taskId,
                    workerId: worker.id,
                    worktree: worker.worktree,
                  })
            if (refusal !== undefined) return yield* launchRefused({ why: 'worker_refused' }, refusal)
            const directory = yield* Effect.tryPromise(() => stat(folder))
            const copy = input.copy
            const copyDirectory = copy === null || copy === folder ? directory : yield* Effect.tryPromise(() => stat(copy))
            const line = lineOf(run)
            // Whose work it is, in its environment, so all it starts is counted as that work's however it runs (read/usage/machineLoad.ts);
            // in a task's own worktree, the stack its folder names; not in a copy of a branch.
            const spec = runSpec(
              line,
              {
                [RUN]: id,
                [WORK]: workOf({ kind: 'run', projectId: input.projectId, taskId: input.taskId }),
                ...(worker !== undefined || copy !== null ? {} : yield* stackIn(input.taskId, folder)),
              },
              worker === undefined ? process.platform : 'linux',
            )
            // Recorded before it is spawned, so a crash in between leaves a trace to reconcile.
            if (worker === undefined)
              yield* sql`INSERT INTO processes ${sql.insert({
                id,
                projectId: input.projectId,
                deviceId: instance.deviceId,
                runtimeInstanceId: instance.id,
                purpose: 'run',
                executable: spec.command,
                argsRedacted: JSON.stringify(spec.args.map(redact)),
                controllerGeneration: 1,
                state: 'launching',
                launchedAt: yield* timestamp,
              })}`
            const scope = yield* Scope.fork(launchesScope, 'sequential')
            const close = yield* Effect.cached(Scope.close(scope, Exit.void))
            return yield* Effect.gen(function* () {
              // Its copy goes once its process group has: the scope's finalizers run last added first.
              if (copy !== null)
                yield* Scope.addFinalizer(
                  scope,
                  Effect.flatMap(sameFolder(copy, copyDirectory), (stillThere) => (stillThere === true ? removeCopy(copy) : Effect.void)),
                )
              // What it writes to stderr is what it printed too, as a terminal shows both: a run that fails mostly says why there.
              const printed = { early: '', to: undefined as Launch | undefined }
              const print = (text: string) => {
                if (printed.to === undefined) printed.early = printedMore(printed.early, text)
                else printed.to.printed = printedMore(printed.to.printed, text)
              }
              const decoder = new TextDecoder()
              const owned =
                worker === undefined || startCommand === undefined
                  ? yield* spawnOwned(spec, folder, { stderr: print, stopWithOwner: true }).pipe(Scope.provide(scope))
                  : null
              const remote =
                worker === undefined || startCommand === undefined
                  ? null
                  : yield* startCommand({
                      id,
                      workerId: worker.id,
                      projectId: input.projectId,
                      worktree: worker.worktree,
                      directory: (binding.within ?? '').split(sep).join('/'),
                      command: line,
                      output: (bytes) => print(decoder.decode(bytes, { stream: true })),
                      // Nothing of the task open there, as with its lead stopped: it opens as its lead's start would open it.
                      ...(input.taskId === null
                        ? {}
                        : {
                            opening: workerRunOpening({
                              setups,
                              platform: config.workers,
                              projectId: input.projectId,
                              taskId: input.taskId,
                              workerId: worker.id,
                              toolPort: toolServer.port,
                              deviceId: instance.deviceId,
                            }).pipe(Effect.provideService(SqlClient.SqlClient, sql)),
                          }),
                    }).pipe(
                      Scope.provide(scope),
                      Effect.mapError((error) =>
                        error._tag === 'WorkerTaken'
                          ? launchRefused({ why: 'worker_taken', worker: workerCalled(config.workers, input.projectId, worker.id) })
                          : launchRefused({ why: 'worker_said' }, error.reason),
                      ),
                    )
              if (owned !== null)
                yield* change('processes', id, {
                  pid: owned.pid,
                  processGroupId: owned.pid,
                  osStartedAt: owned.osStartedAt ?? null,
                  environmentDigest: owned.environmentDigest,
                  state: 'running',
                })
              const launch: Launch = {
                id,
                projectId: input.projectId,
                taskId: input.taskId,
                runnableId: input.kept.id,
                name: input.kept.name,
                where: input.where,
                branch: input.branch?.label ?? null,
                commit: input.branch?.commit ?? null,
                ref: input.branch?.ref ?? null,
                bindingId: binding.id,
                command: run.command,
                folder,
                directory,
                startedAt: yield* timestamp,
                close,
                pid: owned?.pid ?? null,
                workerId: worker?.id ?? null,
                ...(remote?.preview === undefined
                  ? {}
                  : { preview: { open: remote.preview, port: null, requests: yield* Semaphore.make(3) } }),
                card: null,
                printed: printed.early,
                shown: null,
                stderr: owned?.stderrTail ?? (() => ''),
                url: null,
                ended: null,
                stopped: false,
              }
              printed.to = launch
              launches.set(id, launch)
              // Removing a project also stops its runs. If that happened while this one was starting and wasn't
              // in the list yet, close it here.
              const [project] = yield* sql`SELECT 1 FROM projects WHERE id = ${input.projectId} AND archived_at IS NULL`
              if (project === undefined) return yield* launchRefused({ why: 'project_removed' })
              // Its card goes in the thread it was asked for in; a run doesn't wait on its card.
              if (input.threadId !== null)
                launch.card = yield* addItem(
                  { projectId: input.projectId as ProjectId, threadId: input.threadId },
                  'run',
                  cardOf(launch),
                ).pipe(Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not post a run’s card', cause), null)))
              // What it prints is read as it comes, so it never waits on a full pipe.
              const output =
                owned === null
                  ? null
                  : yield* Effect.forkIn(
                      Effect.promise(async (signal) => {
                        const reader = owned.stdout.getReader()
                        const decoder = new TextDecoder()
                        const cancel = () => void reader.cancel().catch(() => {})
                        signal.addEventListener('abort', cancel, { once: true })
                        try {
                          for (;;) {
                            const { done, value } = await reader.read().catch(() => ({ done: true, value: undefined }))
                            if (done || value === undefined) return
                            print(decoder.decode(value, { stream: true }))
                          }
                        } finally {
                          signal.removeEventListener('abort', cancel)
                          reader.releaseLock()
                        }
                      }),
                      launchesScope,
                    )
              if (remote === null || launch.preview !== undefined) yield* Effect.forkIn(watchServing(launch), scope)
              // Ended by itself, it stays, to say how, and anything it left behind is stopped with its group.
              yield* Effect.forkIn(
                provide(
                  Effect.gen(function* () {
                    const exit =
                      owned !== null
                        ? yield* Deferred.await(owned.exited)
                        : yield* Effect.promise(async () => {
                            const result = await remote?.exit.catch(() => undefined)
                            print(decoder.decode())
                            if (result === undefined || result.outcome === AgentRunOutcome.UNCONFIRMED)
                              print('\nThe worker disconnected before it confirmed this command had stopped.\n')
                            return { code: result?.exitCode ?? null, signal: null }
                          })
                    // Exit can precede the last pipe read. Stop descendants that kept it open, then drain it before
                    // recording the final card. A detached descendant can still hold the pipe, so the drain is bounded.
                    yield* close
                    if (output !== null) {
                      yield* Fiber.join(output).pipe(Effect.timeoutOption('1 second'))
                      yield* Fiber.interrupt(output)
                    }
                    const at = yield* timestamp
                    if (!launches.has(id) || launch.stopped) return
                    launch.ended = { at, code: exit.code, signal: exit.signal }
                    if (worker !== undefined) launch.url = null
                    if (owned !== null)
                      yield* change('processes', id, { state: 'exited', exitCode: exit.code, signal: exit.signal, endedAt: at })
                    yield* toldCard(launch)
                    yield* told(input.projectId)
                  }),
                ),
                launchesScope,
              )
              yield* Effect.forkIn(checkRunFolder(launch), launchesScope)
              yield* told(input.projectId)
              return shown(launch)
            }).pipe(
              Effect.onExit((exit) =>
                Exit.isSuccess(exit)
                  ? Effect.void
                  : Effect.gen(function* () {
                      launches.delete(id)
                      yield* close
                      if (worker === undefined)
                        yield* Effect.ignore(Effect.flatMap(timestamp, (endedAt) => change('processes', id, { state: 'unknown', endedAt })))
                    }),
              ),
            )
          }).pipe(
            // Refused on its worker: its card says why, failed, beside Run again.
            Effect.tapError((error) => refusedOnWorker(input, { kept: input.kept, where: input.where, command: input.run.command }, error)),
          ),
        )

      /**
       * Runs a branch or a pull request (ADR-066): fetched by Althar into the
       * person's repository, then run in a copy of its own detached at what it
       * got, the runnable asked for, else the first of its repository's that
       * says how it runs there. One of it already running is the one there is.
       */
      const startRef = (input: {
        readonly projectId: string
        readonly runnableId?: string
        readonly repository?: string
        readonly threadId: string | null
        readonly ref: Exclude<Wanted, { readonly kind: 'tag' }>
      }) =>
        provide(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const places = yield* placesOf(input.projectId, null, input.repository)
            if (places.length === 0)
              return yield* launchRefused({ why: 'project_not_here' }, `The project has no repository on ${thisDevice()} to run.`)
            const kept = yield* keptOf(input.projectId)
            const asked = input.runnableId === undefined ? undefined : kept.find((one) => one.id === input.runnableId)
            if (input.runnableId !== undefined && asked === undefined) return yield* launchRefused({ why: 'runnable_gone' })
            // Its repository: that of what it runs, where that was asked for; else, of those here (the one named, where one was), the repository of the first kept in the person's order, as a run of the default branch picks; else the first.
            const place =
              asked !== undefined
                ? places.find(({ binding }) => binding.id === asked.bindingId)
                : (kept.map((one) => places.find(({ binding }) => binding.id === one.bindingId)).find((one) => one !== undefined) ??
                  places[0])
            // A pull request or branch is one repository's: what another repository runs can't run on it.
            if (place === undefined && asked !== undefined && input.repository !== undefined && places.length > 0)
              return yield* launchRefused({
                why: 'other_repository',
                runnable: String(asked.name ?? asked.command),
                repository: input.repository,
              })
            if (place === undefined)
              return yield* launchRefused({ why: 'repository_not_here' }, `Its repository has no copy on ${thisDevice()} to run it in.`)
            const { binding } = place
            const key = input.ref.kind === 'branch' ? `branch:${input.ref.name.trim()}` : `pull:${input.ref.which.trim()}`
            return yield* startLocks.withLock(
              `${input.projectId}:${binding.id}:${key}`,
              Effect.gen(function* () {
                const fetched = yield* fetches
                  .fetch(binding.repository, input.ref)
                  .pipe(Effect.mapError((refused) => launchRefused({ why: 'unfetched' }, refused.message)))
                const [project] = yield* sql<{ slug: string }>`SELECT slug FROM projects WHERE id = ${input.projectId}`
                const id = yield* newId(Ids.process)
                const copy = join(config.worktreeRoot, project?.slug ?? input.projectId, BRANCH_COPIES, id)
                mkdirSync(join(copy, '..'), { recursive: true })
                return yield* Effect.gen(function* () {
                  yield* copyAt(binding.repository, copy, fetched.commit)
                  const chosen = (asked === undefined ? kept.filter((one) => one.bindingId === binding.id) : [asked]).find(
                    (one) => runOfKept(one, binding, copy) !== null,
                  )
                  const run = chosen === undefined ? null : runOfKept(chosen, binding, copy)
                  if (chosen === undefined || run === null)
                    return yield* launchRefused({ why: 'no_way_to_run', repositories: [binding.name], on: fetched.label })
                  // One at a time as what it was fetched as too: `12`, `#12` and its link are one pull request.
                  return yield* startLocks.withLock(
                    `${input.projectId}:${binding.id}:fetched:${fetched.label}`,
                    Effect.gen(function* () {
                      const same = (launch: Launch) =>
                        launch.branch === fetched.label && launch.bindingId === binding.id && launch.runnableId === chosen.id
                      const running = yield* goingOn(same)
                      if (running !== undefined) {
                        yield* removeCopy(copy)
                        return shown(running)
                      }
                      yield* forgetEnded(input.projectId, same)
                      return yield* launchIn({
                        id,
                        projectId: input.projectId,
                        taskId: null,
                        threadId: input.threadId,
                        kept: chosen,
                        binding,
                        run,
                        folder: within(binding, copy),
                        where: fetched.label,
                        branch: {
                          label: fetched.label,
                          commit: fetched.commit,
                          // Run again, it fetches afresh what was asked for: the branch, or the pull request, whatever its branch is by then.
                          ref:
                            fetched.pullRequest === null
                              ? { kind: 'branch', which: fetched.branch ?? fetched.label }
                              : { kind: 'pull_request', which: String(fetched.pullRequest.number) },
                        },
                        copy,
                      })
                    }),
                  )
                }).pipe(Effect.onError(() => removeCopy(copy)))
              }),
            )
          }),
        )

      const stop = (id: string) =>
        provide(
          Effect.gen(function* () {
            const launch = launches.get(id)
            if (launch === undefined) return
            if (launch.ended === null) {
              launch.stopped = true
              yield* launch.close
              if (!launches.has(id)) return
              forget(launch)
              const at = yield* timestamp
              if (launch.pid !== null) yield* change('processes', id, { state: 'killed', endedAt: at })
              launch.ended = { at, code: null, signal: null }
              if (launch.workerId !== null) launch.url = null
              yield* toldCard(launch)
            } else forget(launch)
            yield* told(launch.projectId)
          }),
        ).pipe(
          Effect.uninterruptible,
          Effect.catchCause((cause) => Effect.logWarning('Could not stop a run', cause)),
        )

      // Althar stops runs before removing their folders. Also catch folders deleted or replaced outside Althar.
      const checkRunFolder = (launch: Launch) =>
        Effect.gen(function* () {
          for (;;) {
            yield* Effect.sleep('2 seconds')
            if (launch.ended !== null || !launches.has(launch.id)) return
            if ((yield* sameFolder(launch.folder, launch.directory)) === false) return yield* stop(launch.id)
          }
        })

      const clear = (id: string) =>
        Effect.gen(function* () {
          const launch = launches.get(id)
          if (launch === undefined || launch.ended === null) return
          forget(launch)
          yield* told(launch.projectId)
        })

      const stopAll = (projectId: string, taskId?: string, startedBy?: string) => {
        const ours = (launch: Launch) =>
          launch.projectId === projectId &&
          (taskId === undefined || launch.taskId === taskId) &&
          (startedBy === undefined || launch.startedAt <= startedBy)
        const stopping = Effect.suspend(() =>
          Effect.forEach([...launches.values()].filter(ours), (launch) => (launch.ended === null ? stop(launch.id) : clear(launch.id)), {
            discard: true,
          }),
        )
        // A task's folders on its worker that nothing runs in now close too, as one taken up after a restart would linger.
        const settling =
          taskId === undefined || startedBy !== undefined
            ? Effect.void
            : provide(
                Effect.flatMap(worktreesOf(taskId), (worktrees) =>
                  Effect.sync(() => config.workers?.settleFolders?.([...worktrees.values()])),
                ),
              ).pipe(Effect.ignore)
        // A task's run starting meanwhile is in the list once it has, and goes with the rest.
        return taskId === undefined ? stopping : Effect.andThen(startLocks.withLock(placeKey(projectId, taskId), stopping), settling)
      }

      /** The project changes with what it runs, so every screen that offers to run it reads it again; and the change is on the record. */
      const recorded = (projectId: string, actorId: ActorId, type: string, payload: Record<string, unknown>) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [project] = yield* sql<{ revision: number }>`SELECT revision FROM projects WHERE id = ${projectId}`
          const revision = yield* bumpRevision('projects', projectId, project?.revision ?? 1)
          yield* fact({
            projectId: projectId as ProjectId,
            aggregateType: 'project',
            aggregateId: projectId,
            revision,
            type,
            payload,
            actorId,
          })
        })

      const keep = (input: {
        readonly projectId: string
        readonly repository?: string
        readonly run: RunCommand | null
        readonly actorId: ActorId
      }) =>
        provide(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const bindings = yield* placesOf(input.projectId, null, input.repository)
            const [binding] = bindings
            if (binding === undefined)
              return yield* launchRefused({ why: 'none_to_keep' }, `The project has no repository on ${thisDevice()} to keep a way to run.`)
            if (input.repository === undefined && bindings.length > 1)
              return yield* launchRefused({ why: 'which_repository', repositories: bindings.map(({ binding }) => binding.name) })
            yield* sql.withTransaction(
              Effect.gen(function* () {
                yield* sql`UPDATE repository_bindings SET ${sql.update({
                  runCommand: input.run?.command ?? null,
                  runSetup: input.run?.setup ?? null,
                })} WHERE id = ${binding.binding.id}`
                yield* recorded(input.projectId, input.actorId, 'project.run_command_kept', {
                  repository: binding.binding.name,
                  command: input.run?.command ?? null,
                  setup: input.run?.setup ?? null,
                })
              }),
            )
            return binding.binding.name
          }),
        )

      /** Words with nothing in them are none. */
      const trimmed = (words: string | null) => {
        const kept = words?.trim() ?? ''
        return kept === '' ? null : kept
      }

      const keepRunnable = (input: {
        readonly projectId: string
        readonly id?: string
        readonly name: string | null
        readonly command: string | null
        readonly repository?: string
        readonly actorId: ActorId
        readonly taskId?: string | null
      }) =>
        provide(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const name = trimmed(input.name)
            const command = trimmed(input.command)
            const kept = yield* keptOf(input.projectId)
            const bindings = yield* bindingsOf(input.projectId)
            const was = input.id === undefined ? undefined : kept.find((one) => one.id === input.id)
            if (input.id !== undefined && was === undefined) return yield* launchRefused({ why: 'runnable_gone' })
            // Its repository: the one named, else the one it runs in already, else the project's only one.
            const places = yield* placesOf(input.projectId, null, input.repository)
            const binding =
              input.repository !== undefined
                ? places[0]?.binding
                : was !== undefined
                  ? bindings.find((one) => one.id === was.bindingId)
                  : places.length === 1
                    ? places[0]?.binding
                    : undefined
            if (binding === undefined)
              return yield* places.length === 0
                ? launchRefused({ why: 'none_to_run_in' }, `The project has no repository on ${thisDevice()} to run it in.`)
                : launchRefused({ why: 'which_repository_in', repositories: places.map((place) => place.binding.name) })
            const at = yield* timestamp
            if (was === undefined) {
              // The same kept already is the one there is: a list doesn't need it twice.
              const same = kept.find((one) => one.bindingId === binding.id && one.command === command)
              if (same !== undefined) return { id: same.id, name: same.name, repository: binding.name }
              const id = yield* newId(Ids.runnable)
              yield* sql.withTransaction(
                Effect.gen(function* () {
                  // At the end of the list: after every one, dropped or not, so positions never meet.
                  const [last] = yield* sql<{ position: number | null }>`
                    SELECT max(position) AS position FROM runnables WHERE project_id = ${input.projectId}`
                  yield* sql`INSERT INTO runnables ${sql.insert({
                    id,
                    projectId: input.projectId,
                    bindingId: binding.id,
                    name,
                    command,
                    position: (last?.position ?? -1) + 1,
                    keptByActorId: input.actorId,
                    createdAt: at,
                    taskId: input.taskId ?? null,
                  })}`
                  yield* recorded(input.projectId, input.actorId, 'project.runnable_kept', { name, command, repository: binding.name })
                }),
              )
              return { id, name, repository: binding.name }
            }
            // One the person kept or changed stays theirs, whoever changes it after: no task's, so it never goes with one.
            const theirs = was.actorKind === 'person'
            yield* sql.withTransaction(
              Effect.gen(function* () {
                yield* sql`UPDATE runnables SET ${sql.update({
                  bindingId: binding.id,
                  name,
                  command,
                  ...(theirs ? {} : { keptByActorId: input.actorId }),
                  taskId: theirs ? null : (input.taskId ?? null),
                })}, revision = revision + 1 WHERE id = ${was.id}`
                yield* recorded(input.projectId, input.actorId, 'project.runnable_kept', {
                  id: was.id,
                  name,
                  command,
                  repository: binding.name,
                })
              }),
            )
            return { id: was.id, name, repository: binding.name }
          }),
        )

      const dropRunnable = (input: { readonly projectId: string; readonly id: string; readonly actorId: ActorId }) =>
        provide(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const kept = (yield* keptOf(input.projectId)).find((one) => one.id === input.id)
            if (kept === undefined) return
            yield* sql.withTransaction(
              Effect.gen(function* () {
                yield* sql`UPDATE runnables SET ${sql.update({
                  droppedAt: yield* timestamp,
                  droppedByActorId: input.actorId,
                })}, revision = revision + 1 WHERE id = ${kept.id}`
                yield* recorded(input.projectId, input.actorId, 'project.runnable_dropped', {
                  id: kept.id,
                  name: kept.name,
                  command: kept.command,
                })
              }),
            )
          }),
        )

      const orderRunnables = (input: { readonly projectId: string; readonly ids: ReadonlyArray<string>; readonly actorId: ActorId }) =>
        provide(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const kept = yield* keptOf(input.projectId)
            const named = input.ids.flatMap((id) => kept.filter((one) => one.id === id))
            const order = [...new Set([...named, ...kept])]
            yield* sql.withTransaction(
              Effect.gen(function* () {
                for (const [position, one] of order.entries())
                  yield* sql`UPDATE runnables SET position = ${position}, revision = revision + 1 WHERE id = ${one.id}`
                yield* recorded(input.projectId, input.actorId, 'project.runnables_ordered', { ids: order.map((one) => one.id) })
              }),
            )
          }),
        )

      /**
       * What becomes of a run a task kept once its worktrees went: `keep` where every file it names is on its repository's
       * default branch, as fetched or here, or where what it needs can't be told for sure; `drop` where it names none, or one
       * its branch, read, doesn't have; `later` where its repository, its branch or a folder it runs in can't be read here
       * now (on another device, missing, or git failing), to look again as Althar next starts.
       */
      const fateOf = (binding: Binding | undefined, command: string, within: string | null) =>
        Effect.gen(function* () {
          const named = filesNamed(command, within)
          if (named === null) return 'keep' as const
          // A folder outside the repository it runs in: there, what it needs there can't be told; not here, it may be another
          // device's, so it waits for one that has it.
          if (named.outside.length > 0) return named.outside.every((folder) => existsSync(folder)) ? ('keep' as const) : ('later' as const)
          if (named.files.length === 0) return 'drop' as const
          if (binding === undefined || !existsSync(binding.repository)) return 'later' as const
          const { remote, base } = yield* startOf({
            repository: binding.repository,
            base: binding.defaultBase,
            changeTarget: binding.changeTarget,
          }).pipe(Effect.orElseSucceed(() => ({ remote: 'origin', base: binding.defaultBase ?? 'main' })))
          const refs: Array<string> = []
          for (const ref of [`refs/remotes/${remote}/${base}`, `refs/heads/${base}`])
            if (
              yield* git(binding.repository, 'rev-parse', '--verify', '--quiet', `${ref}^{commit}`).pipe(
                Effect.as(true),
                Effect.orElseSucceed(() => false),
              )
            )
              refs.push(ref)
          if (refs.length === 0) return 'later' as const
          // Its branch read, a file it lists nothing for isn't there; where git can't list it, it can't be told yet.
          for (const ref of refs) {
            let holds = true
            for (const file of named.files) {
              const listed = yield* git(
                binding.repository,
                '--literal-pathspecs',
                'ls-tree',
                '-z',
                '--name-only',
                '--full-tree',
                ref,
                '--',
                file,
              ).pipe(Effect.option)
              if (Option.isNone(listed)) return 'later' as const
              if (listed.value === '') {
                holds = false
                break
              }
            }
            if (holds) return 'keep' as const
          }
          return 'drop' as const
        })

      const dropCleanedUp = (taskId?: string) =>
        provide(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            // A task's that had a worktree, every one cleaned up now, on any device; a review's copy is no worktree of its.
            const cleanedUp = (one: string | null) => sql`
              r.dropped_at IS NULL AND r.task_id IS NOT NULL AND r.command IS NOT NULL
                AND (${one} IS NULL OR r.task_id = ${one})
                AND coalesce((SELECT a.kind FROM actors a WHERE a.id = r.kept_by_actor_id), '') <> 'person'
                AND EXISTS (SELECT 1 FROM folders w WHERE w.task_id = r.task_id AND w.access = 'write' AND w.reviewing IS NULL)
                AND NOT EXISTS (SELECT 1 FROM folders w
                  WHERE w.task_id = r.task_id AND w.access = 'write' AND w.reviewing IS NULL AND w.state <> 'cleaned')`
            const gone = yield* sql<{
              id: string
              projectId: string
              bindingId: string
              name: string | null
              command: string
              taskId: string
              revision: number
            }>`
              SELECT r.id, r.project_id, r.binding_id, r.name, r.command, r.task_id, r.revision
              FROM runnables r WHERE ${cleanedUp(taskId ?? null)}
              ORDER BY r.project_id, r.position`
            const dropped: Array<string> = []
            const bindings = new Map<string, ReadonlyArray<Binding>>()
            for (const run of gone) {
              const of = bindings.get(run.projectId) ?? (yield* bindingsOf(run.projectId))
              bindings.set(run.projectId, of)
              const binding = of.find((one) => one.id === run.bindingId)
              const fate = yield* fateOf(binding, run.command, binding?.within ?? null)
              if (fate === 'later') continue
              const at = yield* timestamp
              // Only as it was read, and still its task's to drop: changed meanwhile, as by the person, or dropped by
              // another sweep, it is left, and nothing is said.
              const still = sql`r.id = ${run.id} AND r.revision = ${run.revision} AND r.task_id = ${run.taskId} AND ${cleanedUp(run.taskId)}`
              if (fate === 'keep') {
                // It runs as kept on the default branch, or can't be told not to: the project's now, not the task's.
                yield* sql`UPDATE runnables AS r SET task_id = NULL, revision = revision + 1 WHERE ${still}`
                continue
              }
              const went = yield* sql.withTransaction(
                Effect.gen(function* () {
                  const changed = yield* sql<{ id: string }>`UPDATE runnables AS r SET ${sql.update({
                    droppedAt: at,
                    droppedByActorId: instance.systemId,
                  })}, revision = revision + 1 WHERE ${still} RETURNING id`
                  if (changed.length === 0) return false
                  yield* recorded(run.projectId, instance.systemId, 'project.runnable_dropped', {
                    id: run.id,
                    name: run.name,
                    command: run.command,
                    task: run.taskId,
                    why: 'worktree_cleaned',
                  })
                  return true
                }),
              )
              if (went) dropped.push(run.name ?? run.command)
            }
            return dropped
          }),
        )

      const scripts = (projectId: string) =>
        provide(
          Effect.gen(function* () {
            const places = yield* placesOf(projectId, null, undefined)
            return places.flatMap(({ binding, root }) =>
              scriptsIn(within(binding, root), root).map((script) => ({ ...script, repository: binding.name })),
            )
          }),
        )

      /* ---- What agents can do about it ---- */

      const KeptCommand = Schema.Struct({
        command: Schema.NullOr(Schema.String),
        setup: Schema.optional(Schema.NullOr(Schema.String)),
        repository: Schema.optional(Schema.String),
      })
      const KeptRun = Schema.Struct({
        name: Schema.String,
        command: Schema.NullOr(Schema.String),
        repository: Schema.optional(Schema.String),
      })
      const Asked = Schema.Struct({
        task: Schema.optional(Schema.String),
        branch: Schema.optional(Schema.String),
        pull_request: Schema.optional(Schema.Union([Schema.String, Schema.Number])),
        run: Schema.optional(Schema.String),
        repository: Schema.optional(Schema.String),
      })
      /** A run refused, in words for the agent, with what it can do about it; anything else as it failed. */
      const said = <A, E, R>(effect: Effect.Effect<A, E, R>) =>
        effect.pipe(
          Effect.catchIf(
            (error): error is Extract<E, LaunchRefused> => error instanceof LaunchRefused,
            (error) =>
              Effect.fail(
                new ToolRefused({
                  message:
                    error.why === 'unknown'
                      ? `${error.message.replace(/ Ask the coordinator to keep how it runs\.$/, '')} Read the repository and keep how it runs with set_run_command, then run it again.`
                      : error.message,
                }),
              ),
          ),
        )

      /** What the project runs, a line each, for an agent: by name, what it runs, and which is the default. */
      const listed = (projectId: string) =>
        Effect.gen(function* () {
          const all = yield* runnables(projectId, null)
          if (all.length === 0) return 'The project has nothing to run that Althar can tell.'
          return `What the project runs, the first by default:\n${all
            .map(
              (one) =>
                `- ${one.name ?? one.command}${one.name === null ? '' : `: \`${one.command}\``}${one.own ? ` (${one.repository}'s own way to run)` : ''}`,
            )
            .join('\n')}`
        })

      // One set for leads and the coordinator (ADR-097): each reads its role where they differ.
      const actorOf = (access: ToolAccess) => (access.role === 'coordinator' ? instance.coordinatorId : instance.systemId)

      const keepTool = defineTool({
        name: 'set_run_command',
        roles: POOL,
        description:
          "Keeps how the project runs, for Althar to run it for the person with no agent: the command that runs it (such as `bun run dev`), and setup, what makes a fresh copy ready (such as `test -d node_modules || bun install --frozen-lockfile`). Althar runs the setup itself, outside any agent's sandbox: before each run, and in each new task's worktree as it is made, before its lead starts, where no setup is recorded with record_setup, so the lead finds its dependencies installed. Without a setup, Althar works it out: installing the packages the lockfile names, never changing the lockfile. Use it when Althar can't work out how it runs, or works it out wrong, or when you change how it runs or what it needs installed first. A null command goes back to working both out from the repository. In a project of several repositories, say which, as repository. For more things to run beside it, such as Storybook or a watcher, use keep_run.",
        input: {
          type: 'object',
          properties: {
            command: { type: ['string', 'null'] },
            setup: { type: ['string', 'null'] },
            repository: { type: 'string' },
          },
          required: ['command'],
        },
        decode: KeptCommand,
        call: (asked, access) =>
          said(
            Effect.gen(function* () {
              const command = asked.command?.trim() ?? ''
              const setup = asked.setup?.trim() ?? ''
              const repository = yield* keep({
                projectId: access.projectId,
                ...(asked.repository === undefined ? {} : { repository: asked.repository }),
                run: command === '' ? null : { command, setup: setup === '' ? null : setup },
                actorId: actorOf(access),
              })
              return command === ''
                ? `Althar works out how ${repository} runs from the repository again.`
                : `Kept: ${repository} runs with \`${command}\`${setup === '' ? '' : `, after \`${setup}\`, which sets up each new task's worktree too`}.`
            }),
          ),
      })

      const keepRunTool = defineTool({
        name: 'keep_run',
        roles: POOL,
        description:
          "Keeps something more for the project to run, beside how it runs by default, for the person to run with no agent from the Run button's list: a dev server, Storybook, the app itself, tests in watch mode, a docs site, a one-off script. Give it a short name the person knows it by (Storybook) and the command that runs it from the repository's root (`bun --filter @althar/ui storybook`); Althar runs its repository's setup first. A name kept already changes to the command given; a null command drops it. Keep only what is worth running by hand: not every script. In a project of several repositories, say which, as repository. It says what the project runs after.",
        input: {
          type: 'object',
          properties: {
            name: { type: 'string' },
            command: { type: ['string', 'null'] },
            repository: { type: 'string' },
          },
          required: ['name', 'command'],
        },
        decode: KeptRun,
        call: (asked, access) =>
          said(
            Effect.gen(function* () {
              const name = asked.name.trim()
              if (name === '') return yield* new ToolRefused({ message: 'Give it a name, such as Storybook.' })
              const all = yield* runnables(access.projectId, null)
              const same = all.find((one) => one.name?.toLowerCase() === name.toLowerCase())
              const command = asked.command?.trim() ?? ''
              if (command === '') {
                if (same === undefined) return yield* new ToolRefused({ message: `The project runs nothing called ${name}.` })
                yield* dropRunnable({ projectId: access.projectId, id: same.id, actorId: actorOf(access) })
                return `Dropped ${name}. ${yield* listed(access.projectId)}`
              }
              yield* keepRunnable({
                projectId: access.projectId,
                ...(same === undefined ? {} : { id: same.id }),
                name,
                command,
                ...(asked.repository === undefined ? {} : { repository: asked.repository }),
                actorId: actorOf(access),
                // A lead's is its task's: it goes as that task's worktree does.
                taskId: access.role === 'lead' ? access.taskId : null,
              })
              return `Kept: ${name} runs with \`${command}\`. ${yield* listed(access.projectId)}`
            }),
          ),
      })

      /** A run once it says where it answers, or ends, or `within` goes by; what it was then, or nothing once it's gone. */
      const settled = (id: string, within: Duration.Duration) =>
        Effect.gen(function* () {
          const until = (yield* Clock.currentTimeMillis) + Duration.toMillis(within)
          for (;;) {
            const launch = launches.get(id)
            if (launch === undefined || launch.url !== null || launch.ended !== null || (yield* Clock.currentTimeMillis) > until)
              return launch
            yield* Effect.sleep(Duration.millis(250))
          }
        })
      const lastLines = (printed: string) => uncoloured(printed).trimEnd().split('\n').slice(-LAST_LINES).join('\n') || null

      /** The project's runnable an agent names, by its name or its command; its default without one. */
      const namedRun = (projectId: string, run: string | undefined) =>
        Effect.gen(function* () {
          const wanted = run?.trim().toLowerCase()
          if (wanted === undefined || wanted === '') return undefined
          const named = (yield* runnables(projectId, null)).find(
            (one) => one.name?.toLowerCase() === wanted || one.command.toLowerCase() === wanted,
          )
          if (named === undefined)
            return yield* new ToolRefused({ message: `The project runs nothing called ${run}. ${yield* listed(projectId)}` })
          return named
        })

      /** Starts a run an agent asked for, and says how it is once it says where it answers, or ends, or a while goes by. */
      const runFor = (
        access: ToolAccess,
        task: { readonly id: string; readonly slug: string } | undefined,
        asked: Pick<typeof Asked.Type, 'run' | 'repository'> & { readonly ref?: Exclude<Wanted, { readonly kind: 'tag' }> },
        where: string,
        after: { readonly answering: string; readonly quiet: string },
      ) =>
        Effect.gen(function* () {
          const named = yield* namedRun(access.projectId, asked.run)
          const started = yield* start({
            projectId: access.projectId,
            taskId: task?.id ?? null,
            threadId: access.threadId,
            ...(named === undefined ? {} : { runnableId: named.id }),
            ...(asked.repository === undefined ? {} : { repository: asked.repository }),
            ...(asked.ref === undefined ? {} : { ref: asked.ref }),
          })
          // It mostly says where it answers within seconds: waiting for that gives the person a link at once.
          const launch = yield* settled(started.id, ANSWERING_WITHIN)
          // A branch's run says what Althar fetched of it.
          const commit = launches.get(started.id)?.commit ?? null
          const place =
            started.branch === null
              ? where
              : `a copy of ${started.branch}${commit === null ? '' : ` at ${commit.slice(0, 12)}`}, fetched just now`
          const running = `Running \`${started.command}\` in ${place}`
          if (launch?.ended != null) {
            const ended = `\`${started.command}\` in ${place} ended at once${endedHow(launch.ended)}`
            const last = lastLines(launch.printed)
            // Said as it is, so whoever reads it knows nothing was cut off.
            return last === null
              ? `${ended}, and printed nothing, on stdout or stderr.\n\n${after.quiet}`
              : `${ended}. Its last lines, stdout and stderr:\n\n${last}\n\n${after.quiet}`
          }
          if (launch?.url != null) return `${running}, at ${launch.url}. ${after.answering}`
          return `${running}. It hasn't said where it answers yet; the person sees it in Run’s list, with its address once it says, and stops it there.`
        })

      /*
       * The project run as Althar runs it for the person, by the coordinator or a lead: one tool for both (ADR-097). A lead
       * runs its own worktree unless it names something else; the coordinator a fresh copy of the branch the project works
       * toward. Either may name a task's worktree, a branch or a pull request, which run in a copy Althar fetches itself.
       */
      const runTool = defineTool({
        name: 'run_project',
        roles: POOL,
        description:
          "Runs the project as Althar runs it for the person, with no agent and outside your sandbox: its default run command, or with run the one of its runnables by that name (Storybook), after its setup. Use it rather than starting a dev server yourself: the person sees it in Run’s list, in the task’s bar or on the project’s front, with where it answers once it says, and can open or stop it there. It returns once it says where it answers, or ends, with its last lines if it did; a run of it already going is the one returned. Where: a task's lead without task, branch or pull_request runs its own worktree; the coordinator, a fresh copy of the branch the project works toward (its default branch, unless its Work toward says another). With task, in that task's worktree, to see what it built. With branch (its name on the remote) or pull_request (its number or link), in a throwaway copy of it that Althar fetches from the code host itself, with its own sign-in, so it needs nothing pulled or checked out: when the person asks to start, run, try or see a branch or a pull request, even one not pulled yet, use this rather than starting a task. An unknown branch is refused, with the names like it. It stays running until it is stopped (stop_project, or the person); a branch's copy goes when it stops. Stop what you ran once you no longer need it. In a project of several repositories, say which, as repository.",
        input: {
          type: 'object',
          properties: {
            task: { type: 'string', description: "The task's slug." },
            branch: { type: 'string', description: 'A branch on the remote, such as feature/find-a-pro.' },
            pull_request: { type: ['string', 'integer'], description: 'A pull request, by its number (12, #12) or its link.' },
            run: {
              type: 'string',
              description: 'The name of one of the things the project runs, as keep_run kept it; its default without.',
            },
            repository: { type: 'string' },
          },
        },
        decode: Asked,
        call: (asked, access) =>
          said(
            provide(
              Effect.gen(function* () {
                // The lead of an aside that never builds runs nothing, its own copy, a task's worktree or a branch's: each is set up to run (an install).
                if (access.role === 'lead' && access.taskId !== null && (yield* buildsAs(access.taskId)) === 'never')
                  return yield* new ToolRefused({ message: ASIDE_BUILDS })
                if ([asked.task, asked.branch, asked.pull_request].filter((one) => one !== undefined).length > 1)
                  return yield* new ToolRefused({ message: 'Give one of task, branch or pull_request.' })
                const ref: Exclude<Wanted, { readonly kind: 'tag' }> | undefined =
                  asked.branch !== undefined
                    ? { kind: 'branch', name: asked.branch }
                    : asked.pull_request !== undefined
                      ? { kind: 'pull_request', which: String(asked.pull_request) }
                      : undefined
                const sql = yield* SqlClient.SqlClient
                // A lead naming nothing runs its own worktree.
                const own = access.role === 'lead' && asked.task === undefined && ref === undefined ? access.taskId : null
                const named = own ?? asked.task
                const [task] =
                  named == null
                    ? []
                    : yield* sql<{ id: string; slug: string }>`
                        SELECT id, slug FROM tasks WHERE project_id = ${access.projectId} AND (id = ${named} OR slug = ${named})`
                if (named != null && task === undefined)
                  return yield* new ToolRefused({
                    message:
                      own === null
                        ? `This project has no task ${named}. list_tasks shows them.`
                        : 'Althar can’t find this task. Tell the person.',
                  })
                if (own !== null && task !== undefined)
                  return yield* runFor(access, task, asked, 'your worktree', {
                    answering:
                      'Read it there, or take a screenshot of it with screenshot; stop it with stop_project once you no longer need it.',
                    quiet: 'Fix what stopped it, or, if how it runs is wrong, keep how with set_run_command or keep_run, and run it again.',
                  })
                // A copy of the branch the project works toward, where it says one (ADR-093); its default branch's otherwise.
                const [toward] = yield* sql<{ branch: string }>`
                  SELECT work_toward AS branch FROM repository_bindings
                  WHERE project_id = ${access.projectId} AND detached_at IS NULL AND work_toward IS NOT NULL ORDER BY created_at, rowid`
                return yield* runFor(
                  access,
                  task,
                  { ...asked, ...(ref === undefined ? {} : { ref }) },
                  task === undefined
                    ? `a fresh copy of ${toward === undefined ? 'the default branch' : toward.branch}`
                    : `${task.slug}'s worktree`,
                  {
                    answering:
                      "Give the person that address as a link, with the page on it they'd want, if one; they can open and stop it from Run’s list too.",
                    quiet:
                      'Tell the person why, in a sentence; if how it runs is wrong, keep how with set_run_command or keep_run and run it again.',
                  },
                )
              }),
            ),
          ),
      })

      const StopAsked = Schema.Struct({ run: Schema.optional(Schema.String), task: Schema.optional(Schema.String) })
      const stopTool = defineTool({
        name: 'stop_project',
        roles: POOL,
        description:
          "Stops what runs from run_project, or what the person ran: with run, the one by that name or command; without, each of them. A task's lead without task stops its own worktree's runs; with task, that task's; the coordinator without task, what runs in its copies of a branch. It goes from Run’s list.",
        input: { type: 'object', properties: { run: { type: 'string' }, task: { type: 'string', description: "The task's slug." } } },
        decode: StopAsked,
        call: (asked, access) =>
          said(
            provide(
              Effect.gen(function* () {
                const sql = yield* SqlClient.SqlClient
                const [task] =
                  asked.task === undefined
                    ? []
                    : yield* sql<{ id: string; slug: string }>`
                        SELECT id, slug FROM tasks WHERE project_id = ${access.projectId} AND (id = ${asked.task} OR slug = ${asked.task})`
                if (asked.task !== undefined && task === undefined)
                  return yield* new ToolRefused({ message: `This project has no task ${asked.task}. list_tasks shows them.` })
                const taskId = task?.id ?? (access.role === 'lead' ? access.taskId : null)
                const where = task !== undefined ? `${task.slug}'s worktree` : access.role === 'lead' ? 'your worktree' : 'your copies'
                const ours = [...launches.values()].filter((launch) => launch.projectId === access.projectId && launch.taskId === taskId)
                const wanted = asked.run?.trim().toLowerCase()
                const chosen =
                  wanted === undefined || wanted === ''
                    ? ours
                    : ours.filter((launch) => launch.name?.toLowerCase() === wanted || launch.command.toLowerCase() === wanted)
                if (chosen.length === 0)
                  return ours.length === 0
                    ? `Nothing runs in ${where}, so there was nothing to stop.`
                    : yield* new ToolRefused({
                        message: `Nothing called ${asked.run} runs in ${where}. What runs there: ${ours.map((launch) => launch.name ?? launch.command).join(', ')}.`,
                      })
                for (const launch of chosen) yield* stop(launch.id)
                return `Stopped ${chosen.map((launch) => `\`${launch.command}\``).join(', ')} in ${where}.`
              }),
            ),
          ),
      })

      /*
       * A screenshot Althar takes itself, headless, outside the agent's
       * sandbox, where Chromium in the agent's would fail: of a page served on
       * this computer, a run's or a dev server's, given back as a picture.
       */
      const screenshotTool = defineTool({
        name: 'screenshot',
        roles: POOL,
        inHelper: true,
        inChat: true,
        description: `Takes a screenshot of any HTTP or HTTPS web page, including a dev server or Storybook on localhost, and gives it back to you as a picture, at 1×. Althar draws it itself, headless, outside your sandbox, so use it rather than starting a browser yourself. The viewport is ${VIEWPORT.width}×${VIEWPORT.height} without width and height; full_page takes the whole page, as tall as it is; selector takes only the first element a CSS selector finds. It waits for the page to load, not for what it fetches after: for a page that fills in later, take it again. Each picture stays in your context, so take only what you need to see.`,
        input: {
          type: 'object',
          properties: {
            url: { type: 'string', description: 'The page, such as http://localhost:5173/settings.' },
            width: { type: 'integer', minimum: 240, maximum: 3840 },
            height: { type: 'integer', minimum: 160, maximum: 2160 },
            full_page: { type: 'boolean' },
            selector: { type: 'string', description: 'A CSS selector, for one element of the page.' },
          },
          required: ['url'],
        },
        decode: (input) => {
          const shot = shotOf(input, [])
          return typeof shot === 'string' ? Effect.fail(new ToolRefused({ message: shot })) : Effect.succeed(shot)
        },
        call: (asked, access) =>
          Effect.gen(function* () {
            const take = config.screenshot
            if (take === undefined)
              return yield* new ToolRefused({ message: 'This Althar can’t take screenshots: only the desktop app draws pages.' })
            // What Althar runs for the project answers where it says, which may be by this computer's name rather than localhost.
            const running = [...launches.values()].flatMap((launch) =>
              launch.projectId === access.projectId && launch.ended === null && launch.url !== null ? [launch.url] : [],
            )
            const shot = { ...asked, origins: originsOf(running) }
            const taken = yield* take(shot).pipe(Effect.mapError((why) => new ToolRefused({ message: `Althar couldn’t take it: ${why}` })))
            return { text: shotWords(shot, taken), image: { data: taken.png, mimeType: 'image/png' } }
          }),
      })

      yield* toolServer.serve([screenshotTool, runTool, stopTool, keepTool, keepRunTool])
      // What tasks' leads kept for tasks whose worktrees went while Althar was away, or before it said which task kept each,
      // goes now: away from the start, as it reads each repository's default branch.
      yield* Effect.forkIn(
        dropCleanedUp().pipe(Effect.catchCause((cause) => Effect.logWarning('Could not drop what finished tasks kept to run', cause))),
        launchesScope,
      )

      const previewOf = (input: WorkerPreviewRun) => {
        const launch = launches.get(input.id)
        const current = launch?.preview
        const port = current?.port
        return launch?.projectId !== input.projectId || launch.ended !== null || launch.stopped || current === undefined || port == null
          ? null
          : { ...current, port }
      }
      const previewUnavailable = () => launchRefused({ why: 'preview_stopped' })
      /** The run is going, but nothing of it answered on its port on the worker: it hasn't started listening, or listens elsewhere. */
      const previewUnreached = (port: number) => () => launchRefused({ why: 'preview_unreached', port })

      return Launches.of({
        start,
        stop,
        clear,
        output: (id) =>
          Effect.suspend(() => {
            const launch = launches.get(id) ?? leftBehind.get(id)
            return launch === undefined
              ? Effect.fail(new NotFound({ kind: 'run', id }))
              : Effect.succeed({ text: readable(launch.printed), dropped: 0 })
          }),
        preview: (input) =>
          Effect.suspend(() => {
            const current = previewOf(input)
            if (current === null) return Effect.fail(previewUnavailable())
            return current.requests.withPermits(1)(
              Effect.tryPromise({
                try: (signal) => readWorkerPreview(current.open, current.port, input, signal),
                catch: previewUnreached(current.port),
              }),
            )
          }),
        previewSocket: (input) =>
          Effect.suspend(() => {
            const current = previewOf(input)
            if (current === null) return Effect.fail(previewUnavailable())
            return Effect.uninterruptibleMask((restore) =>
              Effect.gen(function* () {
                yield* restore(current.requests.take(1))
                const release = current.requests.release(1)
                const opened = yield* Effect.exit(
                  restore(
                    Effect.tryPromise({
                      try: (signal) => current.open(current.port, signal),
                      catch: previewUnreached(current.port),
                    }),
                  ),
                )
                if (Exit.isFailure(opened)) {
                  yield* release
                  return yield* Effect.failCause(opened.cause)
                }
                const socket = opened.value
                if (socket.destroyed) yield* release
                else
                  socket.once('close', () => {
                    Effect.runSync(release)
                  })
                return socket
              }),
            )
          }),
        stopAll,
        ofProject: (projectId) => Effect.sync(() => ofProject(projectId)),
        terminalFolder: ({ projectId, taskId, launchId }) =>
          provide(
            Effect.gen(function* () {
              const launch = launchId === undefined ? undefined : (launches.get(launchId) ?? leftBehind.get(launchId))
              // A run on a worker: its terminal opens where it runs, in its task's folder there.
              const ofTask = launch?.workerId != null ? launch.taskId : taskId
              if (launch?.workerId != null && ofTask === null)
                return yield* launchRefused({ why: 'worker_no_task', worker: workerNameOf(launch.workerId) })
              if (launch !== undefined && launch.workerId == null && existsSync(launch.folder))
                return { path: launch.folder, where: launch.where, env: yield* stackIn(launch.taskId, launch.folder) }
              const onWorker = ofTask === null ? null : yield* taskWorker(ofTask)
              if (onWorker !== null && ofTask !== null) {
                const places = yield* placesOf(projectId, ofTask, undefined)
                // Beside a run, in the repository it runs in; else the task's first.
                const place =
                  (launch?.workerId != null
                    ? places.find(({ root }) => launch.folder === root || launch.folder.startsWith(root + sep))
                    : undefined) ?? places[0]
                if (place === undefined) return yield* launchRefused({ why: 'no_worktree_for_worker' })
                if (config.workers?.openTerminal === undefined)
                  return yield* launchRefused({ why: 'worker_no_terminals', worker: workerNameOf(onWorker) })
                const sql = yield* SqlClient.SqlClient
                const [task] = yield* sql<{ title: string }>`SELECT title FROM tasks WHERE id = ${ofTask}`
                return {
                  path: place.root,
                  where: task?.title ?? place.binding.name,
                  worker: {
                    workerId: onWorker,
                    projectId,
                    worktree: place.root,
                    directory: (place.binding.within ?? '').split(sep).join('/'),
                    // Nothing of the task open there: it opens as its lead's start would open it, as a command run there does.
                    opening: workerRunOpening({
                      setups,
                      platform: config.workers,
                      projectId,
                      taskId: ofTask,
                      workerId: onWorker,
                      toolPort: toolServer.port,
                      deviceId: instance.deviceId,
                    }).pipe(Effect.provideService(SqlClient.SqlClient, sql)),
                  },
                }
              }
              const [place] = yield* placesOf(projectId, taskId, undefined)
              if (place === undefined)
                return yield* taskId === null ? launchRefused({ why: 'project_off_computer' }) : launchRefused({ why: 'task_off_computer' })
              const sql = yield* SqlClient.SqlClient
              const [task] = taskId === null ? [] : yield* sql<{ title: string }>`SELECT title FROM tasks WHERE id = ${taskId}`
              // A finished task's folder that was removed opens in its repository's own folder, as its runs say (ADR-056).
              const path = within(place.binding, existsSync(place.root) ? place.root : place.binding.repository)
              return { path, where: task?.title ?? place.binding.name, env: yield* stackIn(taskId, path) }
            }),
          ),
        processes: () =>
          Effect.sync(() =>
            [...launches.values()].flatMap((launch) =>
              launch.ended === null && launch.pid !== null ? [{ pid: launch.pid, projectId: launch.projectId, taskId: launch.taskId }] : [],
            ),
          ),
        using: (taskId, since) =>
          Effect.sync(
            () =>
              startingFrom.has(taskId) ||
              [...launches.values()].some(
                (launch) => launch.ended === null && launch.taskId === taskId && (since === undefined || launch.startedAt >= since),
              ),
          ),
        runnables,
        keep,
        keepRunnable,
        dropRunnable,
        dropCleanedUp,
        orderRunnables,
        scripts,
      })
    }),
  )
}
