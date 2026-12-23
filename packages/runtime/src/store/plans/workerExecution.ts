import type { ProjectWorker, WorkerGrant, WorkerReadiness, WorkerUpdate } from '@althar/contracts'
import type { AgentRequestFailed, AgentStartFailed, Transport } from '@althar/provider-adapters'
import type {
  AgentKeptRuns,
  WorkerFile,
  WorkerFilePart,
  WorkerLocalMcpCommand,
  WorkerManagedCommand,
  WorkerManagedProcess,
  WorkerServerProgram,
  WorkerSetup,
  WorkerTeardown,
  WorkerTorn,
  WorkerSkillFile,
  WorkerTerminalProcess,
} from '@althar/worker-protocol/agent-runs'
import { Data, Effect, type Scope } from 'effect'
import type { WorkerTaken } from './workerWait'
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
/**
 * What a task's folder on its worker had that the workspace never did, set aside there as it opened again: by the workspace's worktree
 * of the repository, the folder there (`''` for the task's own), and the ref it is under, in the folder there and, where it
 * `came`, here too; else why it didn't.
 */
export interface WorkerSetAside {
  readonly workerId: string
  readonly worktree: string
  readonly directory: string
  readonly ref: string
  readonly came: true | { readonly why: string }
}

export interface WorkerOpening {
  readonly folderId: string
  /** The task's own folder, the first repository's where it has several. */
  readonly worktree: string
  readonly providerId: string
  readonly toolPort: number
  readonly setup?: WorkerSetup
  /** What undoes its setup, kept by a worker that keeps the task's folder, run just before it lets it go. */
  readonly teardown?: WorkerTeardown
  readonly repositories?: ReadonlyArray<AssignedRepository>
  /** Said as its folder opens there with its setup, not where it is joined open: its thread shows the setup under way. */
  readonly begins?: Effect.Effect<void>
  /** Keeps what opening it found, as a lead's start keeps it: its setup's outcome. */
  readonly record?: (opened: Pick<WorkerExecution, 'setup' | 'repositorySetup' | 'sent'>) => Effect.Effect<void>
  /** It didn't open after all, its setup begun: what `begins` said under way says it stopped. */
  readonly unfinished?: Effect.Effect<void>
}

/**
 * A worktree's task with work on its worker that the workspace's copy may not have, and why: its folder open there (`open`),
 * its last changes not sent (`unsent`); kept there while the worker isn't connected (`kept`), which come back once it's
 * back; or gone with it, the workspace's copy from its last checkpoint for good, as the worker went offline before they came
 * (`offline`), stopped keeping them (`lost`), or its folder was let go while the worker was away (`stopped`).
 */
export interface WorkerAway {
  readonly workerId: string
  readonly why: 'open' | 'kept' | 'offline' | 'lost' | 'stopped'
}

/** What holds a task's folder on a worker now: its leads and helpers, and the commands and terminals run there, each counted. */
export interface WorkerHeld {
  readonly folderId: string
  readonly agents: number
  readonly commands: number
}

/**
 * Where a worker fetches a repository from: its code host's address (HTTPS, as the workspace's connection to it names it, which
 * `gh auth setup-git` signs git in for; or the remote's own, where no connection knows it), the remote here whose branches
 * say what the host has, the repository as the host names it, the host as a person calls it, and the commands that sign a
 * computer's git in to it, in order, where it has them.
 */
export interface WorkerFetchSource {
  readonly url: string
  readonly remote: string
  readonly repository: string
  readonly host?: string
  readonly signIn?: ReadonlyArray<string>
  /**
   * The sign-in the workspace lends the worker's git for each fetch and check, as git sends it (`http.extraHeader`): its code
   * host connection's, or its own git's. None where it has none for that address: the worker fetches with its own.
   */
  readonly header?: string
}

/**
 * The task folders a worker is to keep, as the runtime finds them: its tasks placed there that haven't settled, each by its
 * project and folder, and the projects whose other task folders there it lets go (the workspace's; another workspace's beside it
 * on the same computer aren't named).
 */
export interface WorkerOwned {
  readonly projectIds: ReadonlyArray<string>
  readonly folders: ReadonlyArray<{ readonly projectId: string; readonly folderId: string }>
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

/**
 * Why a worker didn't push a task's branch: it isn't connected (`away`), its release can't run a command in the task's
 * folder (`old`), it isn't signed in to the code host for git (`sign_in`), or the host refused the push (`refused`); what
 * git said there (`said`), the host's own words where it gave them.
 */
export class WorkerPushFailed extends Data.TaggedError('WorkerPushFailed')<{
  readonly why: 'away' | 'old' | 'sign_in' | 'refused'
  readonly said: string
}> {}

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
  /** Its updater takes its workspace's release, and moves anyway where asked; one of 0.3.4 or before doesn't. */
  readonly takesNamedRelease?: boolean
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
  /** A returning task can join or reopen its folder, or is waiting for its kept run to reconnect. */
  readonly resumeOf?: (workerId: string, folderId: string) => 'ready' | 'away' | undefined
  /** Agent programs installed on the workspace, for the workers it manages. */
  readonly wantAgents?: (ids: ReadonlyArray<string>) => void
  /**
   * The programs the person's MCP servers start, by name or absolute path, for the workers that run those servers to find,
   * or install where a package runner is missing: added to those asked for before, as sessions read the servers.
   */
  readonly wantServerPrograms?: (programs: ReadonlyArray<string>) => void
  /**
   * Where a connected worker has each program asked for, as its check last said (a path, or none where it isn't there); null
   * for one whose release doesn't run the person's servers; undefined for one that doesn't look for their programs, set up
   * by hand, and where it isn't connected.
   */
  readonly serverPrograms?: (workerId: string) => ReadonlyArray<WorkerServerProgram> | null | undefined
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
  /** The worker release the workspace brings its workers to as they connect; none where it names none. */
  readonly release?: () => string | undefined
  /** Takes a worker out of this workspace for good: its certificate is no longer accepted. Fails with words to show. */
  readonly revoke?: (workerId: string) => Effect.Effect<void, string>
  /**
   * Asks a worker to update to the workspace's release now (between its runs, or `anyway`, whatever runs there), or takes that
   * back while it hasn't started. Fails with words to show.
   */
  readonly update?: (workerId: string, anyway?: boolean) => Effect.Effect<void, string>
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
   * Where a worker fetches a task's repository from, by the workspace's worktree of it: given once by the runtime, which knows
   * the code hosts the workspace is connected to. Without it, or where it finds none, the worker takes all of it from the workspace.
   */
  readonly fetchesFrom?: (find: (worktree: string) => Promise<WorkerFetchSource | null>) => void
  /**
   * Which task folders a worker keeps for the workspace, by worker: given once by the runtime, which knows where each task is
   * placed and whether it settled. The workspace tells each worker that keeps task folders, and it lets the rest go.
   */
  readonly ownedOn?: (find: (workerId: string) => Promise<WorkerOwned>) => void
  /**
   * How a task's folder opens on its worker, by the workspace's worktree of it, as a command's would: given once by the runtime,
   * which knows the task's repositories and setup. None where the worktree is no task's on a worker.
   */
  readonly openingOn?: (find: (worktree: string) => Promise<WorkerOpening | null>) => void
  /**
   * Who hears that a task's folder on its worker opened again with work the workspace never had (as after a crash, or a stop
   * before its work came back), which the worker set aside there before bringing the folder to the workspace's send: given once by
   * the runtime, which says so in the task's thread. `came` where it came back too, under the same ref; else why not.
   */
  readonly setAsideOn?: (tell: (kept: WorkerSetAside) => Promise<void>) => void
  /**
   * Who hears how the teardowns a worker ran went, as it let task folders go: given once by the runtime, which says one that
   * didn't go through in its task's thread. The folders went all the same.
   */
  readonly tornOn?: (tell: (workerId: string, torn: ReadonlyArray<WorkerTorn>) => Promise<void>) => void
  /**
   * Pushes a commit of a task's repository to its code host as its branch, from the task's folder on the worker that owns
   * it (ADR-103), with the sign-in the workspace lends: its folder there opened for it where nothing of the task has it open, and
   * the commit brought there first where the workspace made it (its commits credited). `here` where that worker can't push from
   * a folder of the task's own (an older release): the workspace pushes its own copy. Fails with git's words there (`refused`),
   * or as the worker isn't connected (`away`).
   */
  readonly pushBranch?: (
    input: Pick<AssignedCommand, 'workerId' | 'projectId' | 'worktree'> & {
      readonly url: string
      readonly header?: string
      readonly commit: string
      /** The branch there. */
      readonly branch: string
      /** The commit the branch must still be on there for this to replace it (empty: it mustn't be there yet); none, never forced. */
      readonly lease?: string
    },
  ) => Effect.Effect<'pushed' | 'here', WorkerPushFailed>
  /**
   * Whether a connected worker can fetch a repository from its code host, with the sign-in the workspace lends it (`header`) or
   * else its own, as it finds now: its check of a project. Fails with words where it can't be asked (not connected, or a
   * release that takes its code from its workspace).
   */
  readonly checkRepository?: (
    workerId: string,
    url: string,
    header?: string,
  ) => Effect.Effect<{ readonly fetches: boolean; readonly problem?: string }, string>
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
  ) => Effect.Effect<
    {
      readonly stopped: number
      /**
       * What it stopped ran there after its work was last pushed: the folder stays open, nothing running in it, for its work
       * to be pushed once more, and closes as it is asked again.
       */
      readonly again?: boolean
    },
    AgentRequestFailed
  >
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
  /**
   * A part of a file of a task's folder open on its worker, however large the file: null where the folder has no such file,
   * and failing where its worker can't be asked.
   */
  readonly readFilePart?: (
    input: Pick<AssignedCommand, 'workerId' | 'projectId' | 'worktree'> & {
      readonly path: string
      readonly offset: number
      readonly length: number
    },
  ) => Effect.Effect<WorkerFilePart | null, AgentRequestFailed>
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
  /**
   * Has a task's folder on its worker send its work back, where its work is (the worker's checkout is the task's own copy of
   * it): its HEAD, with the commits of it the workspace doesn't have (`known` are commits it has) as a git bundle over the
   * worker's own connection, in a file here (`bundle`, null where the workspace has the head already). Nothing goes to the code
   * host. Whether anything there isn't committed (`dirty`), which stays there; `here` where nothing of the task is on the
   * worker, the workspace's copy then being all of it. Fails with why, in git's words there.
   */
  readonly pushFrom?: (
    input: Pick<AssignedCommand, 'workerId' | 'projectId' | 'worktree'> & {
      readonly known: ReadonlyArray<string>
    },
  ) => Effect.Effect<{ readonly commit: string; readonly dirty: boolean; readonly bundle: string | null } | 'here', WorkerPushFailed>
  readonly openHelper?: (input: AssignedHelper) => Effect.Effect<WorkerExecution, AgentStartFailed, Scope.Scope>
  /**
   * A task's reviewer on its worker, where the task's work is: the task's folder there opened as its lead's start opens it, or
   * joined where it is open, and the reviewer started beside it in a copy of its own, made there of the workspace's review copy
   * (`copy`) from the code host and what the host lacks, as a helper's copy is. It reads the work where it runs, and nothing
   * it does reaches the task's folder.
   */
  readonly openReviewer?: (
    input: Parameters<WorkerExecutionPlatform['open']>[0] & { readonly copy: string; readonly directory: string },
  ) => Effect.Effect<WorkerExecution, AgentStartFailed | WorkerTaken, Scope.Scope>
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
    readonly teardown?: WorkerTeardown
    readonly repositories?: ReadonlyArray<AssignedRepository>
    readonly skills?: ReadonlyArray<WorkerSkillFile>
    /**
     * Said as the folder opens there with its setup, before it is sent and set up, which can take minutes: not where the
     * start joins it open already, when no setup runs.
     */
    readonly setupBegins?: Effect.Effect<void>
  }) => Effect.Effect<WorkerExecution, AgentStartFailed | WorkerTaken, Scope.Scope>
}
