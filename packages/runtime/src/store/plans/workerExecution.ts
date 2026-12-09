import { type ProjectWorker, type WorkerGrant, type WorkerReadiness, type WorkerUpdate, workerName, workerNameOf } from '@althar/contracts'
import type { AgentRequestFailed, AgentStartFailed, Transport } from '@althar/provider-adapters'
import type {
  AgentKeptRuns,
  WorkerFile,
  WorkerLocalMcpCommand,
  WorkerManagedCommand,
  WorkerManagedProcess,
  WorkerSetup,
  WorkerSkillFile,
  WorkerTerminalProcess,
} from '@althar/worker-protocol/agent-runs'
import { Cause, Effect, Option, type Scope } from 'effect'
import type { WorkerTaken } from './workerWait'
import { NotInWorkspace } from '../../kit/errors/errors'
import { SqlClient } from 'effect/sql'
import { RuntimeConfig } from '../instance/config'

/** A task’s accepted plan is the authority for where its processes run. */
export const taskWorker = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [plan] = yield* sql<{ workerId: string | null }>`
    SELECT json_extract(parameters, '$.workerId') AS worker_id FROM task_plans
    WHERE state = 'accepted' AND task_id = ${taskId}
    ORDER BY decided_at DESC, rowid DESC LIMIT 1`
    return plan?.workerId ?? null
  })

/**
 * Brings what a task's lead did on its worker workspace now, in each of its folders: null where it came, or the task works here;
 * else why not, as the worker said. What reads or pushes the branch reads it first, so it never goes on the workspace's older copy.
 */
export const workBackNow = (taskId: string) =>
  Effect.gen(function* () {
    const workerId = yield* taskWorker(taskId)
    const checkpoint = (yield* RuntimeConfig).workers?.checkpointWorktree
    if (workerId === null || checkpoint === undefined) return null
    const sql = yield* SqlClient.SqlClient
    const folders = yield* sql<{ path: string; projectId: string }>`
      SELECT w.path, k.project_id FROM folders w JOIN tasks k ON k.id = w.task_id
      WHERE w.task_id = ${taskId} AND w.access = 'write' AND w.state <> 'cleaned'`
    for (const folder of folders) {
      const came = yield* Effect.exit(checkpoint({ workerId, projectId: folder.projectId, worktree: folder.path }))
      if (came._tag === 'Failure') {
        const why = Cause.findErrorOption(came.cause)
        return Option.isSome(why) ? why.value.message : 'The worker didn’t answer.'
      }
    }
    return null
  })

/**
 * Brings refs the workspace fetched for a task (`refs/remotes/origin/main` at a commit) into its checkout on its worker, where
 * it works on one: at once where its folder is open there, else as it next opens. None where it works here, as its
 * worktree shares the repository's refs already. Fails with words to show, as for a worker too old to take them.
 */
export const bringToWorker = (taskId: string, worktree: string, refs: ReadonlyArray<{ readonly name: string; readonly commit: string }>) =>
  Effect.gen(function* () {
    const workerId = yield* taskWorker(taskId)
    if (workerId === null || refs.length === 0) return null
    const sql = yield* SqlClient.SqlClient
    const [task] = yield* sql<{ projectId: string }>`SELECT project_id FROM tasks WHERE id = ${taskId}`
    const bring = (yield* RuntimeConfig).workers?.bringRefs
    if (bring === undefined || task === undefined) return yield* Effect.fail('This workspace can’t reach its workers now.')
    return yield* bring({ workerId, projectId: task.projectId, worktree, refs }).pipe(Effect.mapError((error) => error.message))
  }).pipe(Effect.mapError((error) => (typeof error === 'string' ? error : 'Althar couldn’t read where the task works.')))

/**
 * A task's work its worker still has and hasn't sent back, by the worker's name: its folder open there and its last
 * changes not sent (`unsent`), or kept there while the worker isn't connected (`kept`).
 */
export interface NotInWorkspaceYet {
  readonly name: string
  readonly why: 'unsent' | 'kept'
}

/**
 * What a worker still has of a task's work that hasn't come back, by the worker's name: null where it all came, or what
 * didn't won't, its worker no longer having it (its thread says so), when the workspace's copy is all of its work there is.
 */
const notInWorkspaceOf = (workers: WorkerExecutionPlatform, projectId: string, away: WorkerAway): NotInWorkspaceYet | null => {
  if (away.why === 'offline' || away.why === 'lost' || away.why === 'stopped') return null
  const worker = workers.list(projectId).find((one) => one.workerId === away.workerId)
  return {
    name: worker === undefined ? workerNameOf(away.workerId) : workerName(worker),
    why: away.why === 'kept' ? 'kept' : 'unsent',
  }
}

/**
 * What of a task's work its worker still has, as things stand in its folders here, without asking the worker: for what
 * reads it often or mustn't wait on it, as its card and the sweep of finished folders. A folder open there counts only
 * with `open`, as what it changed last may not have come yet; most of the time it has.
 */
export const notInWorkspaceAt = (
  workers: WorkerExecutionPlatform | undefined,
  folders: ReadonlyArray<{ readonly path: string; readonly projectId: string }>,
  open: boolean,
): NotInWorkspaceYet | null => {
  if (workers?.away === undefined) return null
  for (const folder of folders) {
    const away = workers.away(folder.path)
    if (away === undefined || (away.why === 'open' && !open)) continue
    const said = notInWorkspaceOf(workers, folder.projectId, away)
    if (said !== null) return said
  }
  return null
}

/** A task's folders here its lead writes in, each by its project. */
const foldersOf = (taskId: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql<{ path: string; projectId: string }>`SELECT path, project_id FROM folders WHERE task_id = ${taskId} AND access = 'write'`,
  )

/** The same of a task, by its id (`notInWorkspaceAt`). */
export const notInWorkspaceNow = (taskId: string, open: boolean) =>
  Effect.gen(function* () {
    const workers = (yield* RuntimeConfig).workers
    if (workers?.away === undefined) return null
    return notInWorkspaceAt(workers, yield* foldersOf(taskId), open)
  })

/**
 * Brings what a task's lead did on its worker workspace before the workspace acts on its copy, as it ships, merges or pushes it:
 * where some couldn't come and its worker still has it, whose and why (`notInWorkspaceOf`), so nothing goes out of the workspace's
 * copy behind it; null where it all came or the task works here.
 */
export const workBack = (taskId: string) =>
  Effect.gen(function* () {
    const workerId = yield* taskWorker(taskId)
    const workers = (yield* RuntimeConfig).workers
    const checkpoint = workers?.checkpointWorktree
    if (workerId === null || workers === undefined || checkpoint === undefined) return null
    for (const folder of yield* foldersOf(taskId)) {
      const came = yield* Effect.exit(checkpoint({ workerId, projectId: folder.projectId, worktree: folder.path }))
      if (came._tag === 'Success') continue
      const away = workers.away?.(folder.path)
      const said = away === undefined ? null : notInWorkspaceOf(workers, folder.projectId, away)
      if (said !== null) return said
    }
    return null
  })

/** Refused where a task's worker still has work of it that hasn't come back (`workBack`): what goes out is all of it. */
export const backFirst = (taskId: string) =>
  Effect.flatMap(workBack(taskId), (away) => (away === null ? Effect.void : Effect.fail(new NotInWorkspace({ taskId, ...away }))))

export interface WorkerSetupOutcome {
  readonly code: number
  readonly timedOut: boolean
  readonly output: string
}

export interface WorkerExecution {
  readonly transport: Extract<Transport, { _tag: 'Remote' }>
  readonly path: string
  readonly toolPort: number
  readonly setup?: WorkerSetupOutcome
  readonly repositorySetup?: Readonly<Record<string, WorkerSetupOutcome>>
  readonly skillsPath?: string
  readonly localMcp?: ReadonlyArray<WorkerLocalMcpCommand>
  readonly checkpoint: Effect.Effect<void, AgentRequestFailed>
  /**
   * What the workspace sent the worker of the task's repositories, all together: its size, and whether it carried only what the
   * worker's copy of the history lacked (`thin`) or the history too. None where it sent no checkout.
   */
  readonly sent?: WorkerSent
  /** It joined the task's folder open on the worker already, as beside a command run there: no setup ran for it. */
  readonly joined?: boolean
}

export interface WorkerSent {
  readonly bytes: number
  readonly thin: boolean
  /** The worker keeps the history it was sent, so its next send carries only what's new. */
  readonly keeps: boolean
}

export interface AssignedCommand extends WorkerManagedCommand {
  readonly workerId: string
  readonly projectId: string
  readonly worktree: string
  /**
   * How the task's folder opens on the worker where nothing of the task holds it there now, as its lead's start would open
   * it: a command runs whether or not its lead does.
   */
  readonly opening?: Effect.Effect<WorkerOpening, AgentStartFailed>
}

/** A terminal in a task's folder on its worker: its shell, in a folder of a repository's there, at the size given. */
export interface AssignedTerminal extends Pick<AssignedCommand, 'workerId' | 'projectId' | 'worktree' | 'opening'> {
  /** Within the repository's folder there: empty for its root. */
  readonly directory: string
  readonly cols: number
  readonly rows: number
  readonly output: (bytes: Uint8Array) => void
  /** What runs in front of its shell, by name, each time it changes. */
  readonly front: (name: string) => void
}

export interface WorkerTerminal {
  readonly process: WorkerTerminalProcess
  /** Where it opened on the worker. */
  readonly path: string
}

/** What a task's folder on a worker opens with: the folder, its repositories and setup, and the agent it is opened for. */
export interface WorkerOpening {
  readonly folderId: string
  /** The task's own folder, the first repository's where it has several. */
  readonly worktree: string
  readonly providerId: string
  readonly toolPort: number
  readonly setup?: WorkerSetup
  readonly repositories?: ReadonlyArray<AssignedRepository>
  /** Keeps what opening it found, as a lead's start keeps it: its setup's outcome. */
  readonly record?: (opened: Pick<WorkerExecution, 'setup' | 'repositorySetup' | 'sent'>) => Effect.Effect<void>
}

/**
 * A worktree's task with work on its worker that the workspace's copy may not have, and why: its folder open there (`open`),
 * its last changes not sent (`unsent`); kept there while the worker isn't connected (`kept`), which come back once it's
 * back; or gone with it, the workspace's copy from its last checkpoint for good, as the worker went offline before they came
 * (`offline`), stopped keeping them (`lost`), or its folder was let go while the worker was away (`stopped`).
 */
export interface WorkerAway {
  readonly workerId: string
  readonly why: 'open' | 'unsent' | 'kept' | 'offline' | 'lost' | 'stopped'
}

/** What holds a task's folder on a worker now: its leads and helpers, and the commands and terminals run there, each counted. */
export interface WorkerHeld {
  readonly folderId: string
  readonly agents: number
  readonly commands: number
}

export interface AssignedRepository {
  readonly folderId: string
  readonly worktree: string
  readonly directory: string
}

interface AssignedHelper {
  readonly copy?: string
  readonly skills?: ReadonlyArray<WorkerSkillFile>
  readonly workerId: string
  readonly projectId: string
  readonly providerId: string
  readonly worktree: string
  readonly toolPort: number
  readonly directory: string
}

/** The runtime owns a task and its permissions. The platform supplies an enrolled execution location. */
export interface CapturedWorkerCheckout {
  readonly head: string
  readonly tree: string
  readonly index: string
}

/** A worker the workspace enrolled, as the workspace's own list of them has it: connected now or not, what it runs and reported. */
export interface EnrolledWorkerState {
  readonly workerId: string
  readonly connected: boolean
  /** Running a task, or holding one's folder after dropping out mid-run. */
  readonly busy: boolean
  /** It runs tasks side by side: busy with one, it takes another. An older release runs one at a time. */
  readonly sideBySide?: boolean
  /**
   * Of one that runs tasks side by side, it updates now, or was asked to and updates before its next task: it takes no
   * task until that is done (`update` says which).
   */
  readonly updating?: boolean
  /** What it reported last, while that is current. */
  readonly capacity?: ProjectWorker['capacity']
  /** The agents it can run, by id, for any project. */
  readonly providers: ReadonlyArray<string>
  /** The projects it may work on. */
  readonly projectIds: ReadonlyArray<string>
  /** The task folder its run holds, connected or not, from its start until it says that run ended. */
  readonly folderId?: string
  /** As the person added it, and the SSH address it was set up at, where it was. */
  readonly name?: string
  readonly ssh?: string
  /** Of `providers`, those signed in on it, where it says. */
  readonly signedIn?: ReadonlyArray<string>
  /** The Althar release it runs, where it says. */
  readonly release?: string
  /** It updates when its workspace asks, where it says. */
  readonly updatesOnRequest?: boolean
  /**
   * Of it and its workspace, the one to update for the protocol they speak: connected, the worker, a version behind its workspace,
   * which serves it all the same; not, the one whose version kept it from connecting.
   */
  readonly behind?: 'worker' | 'workspace'
  /** Where an update asked of it stands, where one was. */
  readonly update?: WorkerUpdate
  /**
   * Of an update that waits, what of this workspace's it waits for, by the task folder's worktree there: an agent's work, a
   * command the person runs, or the folder's last changes, which haven't come back. None where nothing of the workspace's holds
   * it, as when the worker said it waits for something of its own.
   */
  readonly updateWaitsFor?: ReadonlyArray<{ readonly worktree: string; readonly why: 'work' | 'commands' | 'unsent' }>
  /** What its own check found, where it has checked. */
  readonly readiness?: WorkerReadiness
  /** It works on whatever project it is given: the workspace's grants say which. */
  readonly anyProject?: boolean
  /**
   * When it was last connected, by the workspace's clock: since `connectedAt`, until `leftAt` where it left since. Null for one
   * that has never connected; none where the workspace can't say.
   */
  readonly seen?: { readonly connectedAt: number; readonly leftAt?: number } | null
  /** The ids of the one-time codes it joined with, while each is kept. */
  readonly joinedWith?: ReadonlyArray<string>
}

/**
 * Adding workers, where the workspace is its own authority for them (ADR-103): signing a worker's own key, a one-time code
 * for a machine without SSH, and the projects each works on. Each opens the workspace's worker port first where it isn't
 * open yet, without a restart. Fails with words to show.
 */
export interface WorkerAdmin {
  readonly add: (input: {
    readonly publicKey: Uint8Array
    readonly name: string
    readonly ssh: string | null
  }) => Effect.Effect<WorkerGrant, string>
  readonly code: (name: string) => Effect.Effect<{ readonly code: string; readonly expiresAt: number; readonly id?: string }, string>
  readonly assign: (workerId: string, projectIds: ReadonlyArray<string>) => Effect.Effect<void, string>
}

export interface WorkerExecutionPlatform {
  /** Agent programs installed on the workspace, for the workers it manages. */
  readonly wantAgents?: (ids: ReadonlyArray<string>) => void
  /**
   * The workspace's names at Althar's relay (`h-…`), in order, none without one, given as they change: its workers hear its
   * names for them there (`w-…`), to reach it through the relay where its own addresses don't answer (apps/relay/PROTOCOL.md,
   * section 9). A worker port it opens later is given the last as it opens; a host that opens its own opens it before the
   * relay's door, so it is there to be given them.
   */
  readonly relayNames?: (names: ReadonlyArray<string>) => void
  readonly list: (projectId: string) => ReadonlyArray<ProjectWorker>
  /** Every worker the workspace enrolled, connected or not, in the order they were; null while it isn't listening for workers. */
  readonly enrolled?: () => ReadonlyArray<EnrolledWorkerState> | null
  /** Where a worker may reach the workspace now, `host:port`, best first; null where it takes no workers yet. */
  readonly addresses?: () => ReadonlyArray<string> | null
  /** Takes a worker out of this workspace for good: its certificate is no longer accepted. Fails with words to show. */
  readonly revoke?: (workerId: string) => Effect.Effect<void, string>
  /** Asks a worker to update now, or takes that back while it hasn't started. Fails with words to show. */
  readonly update?: (workerId: string) => Effect.Effect<void, string>
  readonly cancelUpdate?: (workerId: string) => Effect.Effect<void, string>
  /** Adding workers, where the workspace does that itself; none where an operator enrolls them by command. */
  readonly admin?: WorkerAdmin
  /** Whether it adds workers itself now: it listens as its own authority, or doesn't listen yet. */
  readonly adds?: () => boolean
  readonly startCommand?: (input: AssignedCommand) => Effect.Effect<WorkerManagedProcess, AgentStartFailed | WorkerTaken, Scope.Scope>
  /** A terminal in a task's folder on its worker, the folder opened for it where nothing of the task holds it there now. */
  readonly openTerminal?: (input: AssignedTerminal) => Effect.Effect<WorkerTerminal, AgentStartFailed | WorkerTaken, Scope.Scope>
  /**
   * What takes up the runs a worker kept going after its workspace's stream for them ended, as when the workspace restarts: the
   * task folders it had open there, taken up again with what they hold, for its worker pool to be given as it opens.
   */
  readonly kept?: AgentKeptRuns
  /** The workspace's own tools' port, which a task's folder taken up again after a restart reaches its tools by. */
  readonly workspaceTools?: (port: number) => void
  /**
   * What holds the task folder a worker has open for this workspace now, where it has one: none where nothing of a task holds
   * it there, when the workspace's copy is all of its work (`behind` says where its last changes didn't come back).
   */
  readonly held?: (workerId: string) => WorkerHeld | undefined
  /** Whether the task folder of a worktree is open on its worker now: where it isn't, the workspace's copy is its work. */
  readonly holds?: (input: Pick<AssignedCommand, 'workerId' | 'projectId' | 'worktree'>) => boolean
  /**
   * Puts files beneath the task's folder's .althar folder on its worker, where it is open there (as a canvas's version, for
   * its lead to change): nothing to do where it isn't, as the worker then has nothing of the task. Fails with words to show.
   */
  readonly putFiles?: (
    input: Pick<AssignedCommand, 'workerId' | 'projectId' | 'worktree'> & {
      readonly files: ReadonlyArray<{ readonly path: string; readonly bytes: Uint8Array }>
      /** In the folder above a repository set's repositories, where its lead works, rather than the worktree's. */
      readonly root?: boolean
    },
  ) => Effect.Effect<void, AgentRequestFailed>
  /**
   * Closes a task's folder on a worker as the task moves off it: what runs there stops, its last work comes back as best it
   * can, and nothing opens it there again until `unbar`. How many commands it stopped.
   */
  readonly closeFolder?: (
    input: Pick<AssignedCommand, 'workerId' | 'worktree'> & {
      /** The person said to move from what its last checkpoint brought back: it closes even where its last work can't come. */
      readonly fromLastCheckpoint?: boolean
    },
  ) => Effect.Effect<{ readonly stopped: number }, AgentRequestFailed>
  /** A task settled: its folders there taken up after a restart, held for a lead to join, are let go now. */
  readonly settleFolders?: (worktrees: ReadonlyArray<string>) => void
  /** A task's folder on a worker opens there no more from now, as its task moves off it, until `unbar`. */
  readonly bar?: (input: Pick<AssignedCommand, 'workerId' | 'worktree'>) => void
  readonly unbar?: (input: Pick<AssignedCommand, 'workerId' | 'worktree'>) => void
  /** A move placed a task's worktrees on a worker, or on the workspace (none): a start that read its place before then doesn't open it there. */
  readonly placed?: (input: { readonly worktrees: ReadonlyArray<string>; readonly workerId: string | null }) => void
  /** Where a worker's folder closed before its last changes came back: the workspace's copy is behind it. */
  readonly behind?: (worktree: string) => string | undefined
  /** Whose work of a worktree's task hasn't all come back, and why, as things stand, without asking the worker. */
  readonly away?: (worktree: string) => WorkerAway | undefined
  readonly readFile?: (
    input: Pick<AssignedCommand, 'workerId' | 'projectId' | 'worktree'> & { readonly path: string },
  ) => Effect.Effect<WorkerFile, AgentRequestFailed>
  readonly captureCheckouts?: (
    input: Pick<AssignedCommand, 'workerId' | 'projectId' | 'worktree'>,
  ) => Effect.Effect<ReadonlyMap<string, CapturedWorkerCheckout>, AgentRequestFailed>
  /**
   * Brings refs the workspace fetched for a task into its checkout on its worker (`refs/remotes/origin/main` at a commit): at
   * once where its folder is open there (`brought`), else as it next opens there (`later`), so its lead finds them as the
   * workspace has them. Fails with words to show, as for a worker too old to take them.
   */
  readonly bringRefs?: (
    input: Pick<AssignedCommand, 'workerId' | 'projectId' | 'worktree'> & {
      readonly refs: ReadonlyArray<{ readonly name: string; readonly commit: string }>
    },
  ) => Effect.Effect<'brought' | 'later', AgentRequestFailed>
  readonly checkpointWorktree?: (
    input: Pick<AssignedCommand, 'workerId' | 'projectId' | 'worktree'>,
  ) => Effect.Effect<void, AgentRequestFailed>
  readonly openHelper?: (input: AssignedHelper) => Effect.Effect<WorkerExecution, AgentStartFailed, Scope.Scope>
  /**
   * Holds a free worker for a task's folder while its lead starts there, so no other start takes it in between: let go
   * by what it gives back. None where another run holds it or is being readied there.
   */
  readonly reserve?: (workerId: string, folderId: string) => (() => void) | undefined
  /**
   * Where a connected worker holds a run no lead of this workspace holds any more, stops it, as the worker is asked to: true
   * where it asked. A run the worker can't confirm stopped stays outstanding, for it to reconcile when it reconnects.
   */
  readonly settle?: (workerId: string) => boolean
  readonly open: (input: {
    readonly workerId: string
    readonly projectId: string
    readonly folderId: string
    readonly providerId: string
    readonly worktree: string
    readonly toolPort: number
    readonly setup?: WorkerSetup
    readonly repositories?: ReadonlyArray<AssignedRepository>
    readonly skills?: ReadonlyArray<WorkerSkillFile>
  }) => Effect.Effect<WorkerExecution, AgentStartFailed | WorkerTaken, Scope.Scope>
}
