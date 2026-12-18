import { Schema } from 'effect'
import { RpcGroup } from 'effect/rpc'
import {
  WorkerPreviewRequest,
  WorkerPreviewResponse,
  WorkerPreviewRun,
  WorkerPreviewSocketData,
  WorkerPreviewSocketId,
} from '../workers/workerPreview'
import {
  WorkerFile,
  WorkerFileRequest,
  WorkerSnapshot,
  WorkerSnapshotChunk,
  WorkerSnapshotChunkRequest,
  WorkerSnapshotId,
  WorkerSnapshotRequest,
} from '../workers/workerSnapshot'
import { RelayWorkerName } from '../workspaces/relayNames'
import { OpenLiterals } from '../versions/open'
import { call, ClientAuthority, command, stream } from './rpc'
import { AgentsAtOnce, AtOnceCount } from './settings'

export const WorkerCapacity = Schema.Struct({
  platform: Schema.Literals(['linux', 'macos', 'windows']),
  architecture: Schema.Literals(['x64', 'arm64']),
  cpuCores: Schema.Int.check(Schema.isBetween({ minimum: 1, maximum: 65_535 })),
  freeMemoryMib: Schema.Int.check(Schema.isBetween({ minimum: 0, maximum: 0xffffffff })),
  freeDiskMib: Schema.Int.check(Schema.isBetween({ minimum: 0, maximum: 0xffffffff })),
  /** All the memory its runs may use, free or not: what its default for tasks at once comes from. None from an older worker. */
  totalMemoryMib: Schema.optionalKey(Schema.Int.check(Schema.isBetween({ minimum: 1, maximum: 0xffffffff }))),
  /** How busy its CPUs were across its cores when it last reported, 0 to 100. None from an older worker, or before it has a reading. */
  cpuPercent: Schema.optionalKey(Schema.Int.check(Schema.isBetween({ minimum: 0, maximum: 100 }))),
})

export type WorkerCapacity = typeof WorkerCapacity.Type

/**
 * What a worker's own check found (its setup's last step, after each sign-in, and hourly): whether its agents' sandbox
 * starts there, and where not why (NoUserNamespaces, NoBubblewrap, NoSocat, Failed) with the one command an
 * administrator runs to let it; the tools on its PATH; and the models each of its signed-in agents offers there.
 */
export const WorkerReadiness = Schema.Struct({
  sandbox: Schema.Union([
    Schema.Struct({ starts: Schema.Literal(true) }),
    Schema.Struct({ starts: Schema.Literal(false), problem: Schema.String, fix: Schema.optionalKey(Schema.String) }),
  ]),
  tools: Schema.Array(Schema.Struct({ name: Schema.String, version: Schema.String })),
  models: Schema.Array(
    Schema.Struct({ providerId: Schema.String, models: Schema.Array(Schema.Struct({ id: Schema.String, name: Schema.String })) }),
  ),
  /** Each signed-in agent, started once as a run starts it: whether it did, and where not, why in its own words. */
  agents: Schema.optionalKey(
    Schema.Array(Schema.Struct({ providerId: Schema.String, starts: Schema.Boolean, problem: Schema.optionalKey(Schema.String) })),
  ),
})
export type WorkerReadiness = typeof WorkerReadiness.Type

/**
 * A tool a project's files say it needs (`bun.lock` Bun, `.nvmrc` a Node, uv in `pyproject.toml` uv), at the version they
 * pin where they do, with the file that says so; for a worker, those it lacks. A worker installs Bun, Node, pnpm and uv
 * itself, into its own folder, before the task's setup (`installs`); the rest its task's lead sets up there and records.
 */
export const ToolNeed = Schema.Struct({
  name: Schema.String,
  version: Schema.optionalKey(Schema.String),
  why: Schema.String,
  installs: Schema.Boolean,
})
export type ToolNeed = typeof ToolNeed.Type

/**
 * Whether a worker can fetch one of a project's repositories from its code host with its own sign-in, as its check of the
 * project last found (an `ls-remote`, which reads and writes nothing): where it can't, git's words there, and the commands
 * that sign its git in, in order, where its host has them (`gh auth login`, then `gh auth setup-git`).
 */
export const RepositoryAccess = Schema.Struct({
  projectId: Schema.String,
  /** The repository, as its host names it (`AltharIDE/althar`), or its address where no connection knows it. */
  repository: Schema.String,
  /** Its host, as a person calls it (GitHub); none where no connection knows it. */
  host: Schema.optionalKey(Schema.String),
  fetches: Schema.Boolean,
  problem: Schema.optionalKey(Schema.String),
  signIn: Schema.optionalKey(Schema.Array(Schema.String)),
})
export type RepositoryAccess = typeof RepositoryAccess.Type

/** A connected worker the workspace has granted access to this project. */
export const ProjectWorker = Schema.Struct({
  workerId: Schema.String,
  /** As the person added it; none for one enrolled by command, or from an older workspace. */
  name: Schema.optionalKey(Schema.String),
  providers: Schema.Array(Schema.String),
  /**
   * It takes no more tasks now: one that runs tasks side by side runs as many as its number, or updates; an older release
   * runs one. A task placed on it then waits for it.
   */
  busy: Schema.Boolean,
  /** Of one that runs tasks side by side, how many of the workspace's tasks are at work there now, and how many it takes at once. */
  load: Schema.optionalKey(Schema.Struct({ running: Schema.Int, atOnce: Schema.Int })),
  multiRepoProviders: Schema.optional(Schema.Array(Schema.String)),
  capacity: Schema.optionalKey(WorkerCapacity),
  /** Of `providers`, those signed in on it, where it says. */
  signedIn: Schema.optionalKey(Schema.Array(Schema.String)),
  /** What its own check found, where it has checked. */
  readiness: Schema.optionalKey(WorkerReadiness),
  /** What the project's files need that it lacks, where they need anything it lacks. */
  needs: Schema.optionalKey(Schema.Array(ToolNeed)),
  /** Whether it can fetch each of the project's repositories from its code host, where it has checked. None from an older workspace. */
  access: Schema.optionalKey(Schema.Array(RepositoryAccess)),
  /**
   * It runs tasks side by side, as many at once as the workspace starts there, and keeps a task's folder through the workspace's
   * absence; `busy` is then only while it updates. An older release runs one task at a time.
   */
  sideBySide: Schema.optionalKey(Schema.Boolean),
  /**
   * Enrolled and allowed on the project, not connected now: listed so the window can say so; nothing is placed on it until
   * it is back. None from an older workspace, which lists only those connected.
   */
  offline: Schema.optionalKey(Schema.Literal(true)),
})
export type ProjectWorker = typeof ProjectWorker.Type

/**
 * What of its workspace's an update asked of a worker waits for: a task whose agent is at work there (`work`), a command the
 * person runs in a task's folder there (`commands`), or a task's last changes there, which haven't come back yet
 * (`unsent`). Open: a newer workspace may say more, read here as `work`.
 */
export const WorkerUpdateWait = Schema.Struct({
  taskId: Schema.String,
  title: Schema.String,
  why: OpenLiterals(['work', 'commands', 'unsent'], 'work'),
})
export type WorkerUpdateWait = typeof WorkerUpdateWait.Type

/**
 * Where a worker's update to its workspace's own release stands on its workspace, asked as it connected on another or by the person:
 * asked (until it connects; connected, it waits), started (told to the worker, so no longer taken back), waiting
 * (something runs there: the workspace's work, which it says where it knows it, or the worker's own; it's told as soon as
 * that's over, or at once where the person says to update anyway, and takes no new task meanwhile), or how it ended: on a
 * new release (`done`), on the one named already (`current`), or failed, and why. One that ended is said for a while,
 * then not at all.
 */
export const WorkerUpdate = Schema.Union([
  Schema.Struct({ state: Schema.Literal('asked') }),
  Schema.Struct({ state: Schema.Literal('started') }),
  Schema.Struct({ state: Schema.Literal('waiting'), for: Schema.optionalKey(Schema.Array(WorkerUpdateWait)) }),
  Schema.Struct({ state: Schema.Literal('done'), version: Schema.String }),
  Schema.Struct({ state: Schema.Literal('current'), version: Schema.optionalKey(Schema.String) }),
  Schema.Struct({ state: Schema.Literal('failed'), message: Schema.String }),
])
export type WorkerUpdate = typeof WorkerUpdate.Type

/**
 * A worker the workspace enrolled, as Settings › Computers and the load popover
 * list it (ADR-103): whether it is connected now, the tasks at work there
 * against how many it takes at once, what it reported last, the agents it can
 * run and the projects it may work on.
 */
export const WorkspaceWorker = Schema.Struct({
  workerId: Schema.String,
  /** As the person added it: the computer's name or its SSH address; none for one enrolled by command, or from an older workspace. */
  name: Schema.optionalKey(Schema.String),
  /** The SSH address it was set up at, where it was: a window signs its agents in there. */
  ssh: Schema.optionalKey(Schema.String),
  connected: Schema.Boolean,
  /**
   * It takes no more tasks now: as many at work there as its number, or it updates (an older release: one runs there); or,
   * offline, it still holds the folder of a task it went offline during, until it says it stopped.
   */
  busy: Schema.Boolean,
  /** What a connected worker is doing, independent of whether it is holding a folder or taking more tasks. */
  activity: Schema.optionalKey(OpenLiterals(['idle', 'working', 'updating'], 'unknown')),
  /**
   * The workspace's tasks whose agents are at work there now, however many. None from an older workspace, which says only `task`.
   */
  tasks: Schema.optionalKey(
    Schema.Array(Schema.Struct({ taskId: Schema.String, threadId: Schema.String, title: Schema.String, project: Schema.String })),
  ),
  /**
   * How many of the workspace's tasks it runs at once, as This Mac's agents at once: its own number where the person set one,
   * else its default from its own cores and memory. Only of one that runs tasks side by side: an older release runs one.
   */
  atOnce: Schema.optionalKey(AgentsAtOnce),
  /**
   * Something of a task is open there: a run, or a folder it keeps, idle or not, which takes it no place against its number
   * but keeps it from being taken out until it closes. Only of one that runs tasks side by side; an older release's `busy`.
   */
  inUse: Schema.optionalKey(Schema.Literal(true)),
  /** What it reported last, while that is current; none while it is offline or hasn't said. */
  capacity: Schema.optionalKey(WorkerCapacity),
  /** The agents it can run, by id; empty while it is offline. */
  providers: Schema.Array(Schema.String),
  /**
   * Of `providers`, those signed in on it, as it said when it connected; none where it doesn't say, as one set up by hand
   * or an older worker doesn't.
   */
  signedIn: Schema.optionalKey(Schema.Array(Schema.String)),
  /** The Althar release it runs, where it says. */
  release: Schema.optionalKey(Schema.String),
  /** It updates when its workspace asks (`UpdateWorker`), where it says: an older worker, or one set up by hand, doesn't. */
  updatesOnRequest: Schema.optionalKey(Schema.Boolean),
  /**
   * Its updater takes its workspace's release and moves anyway where the person says (`UpdateWorker` `anyway`): one of 0.3.4
   * or before updates to the newest release it finds, and only between its runs.
   */
  takesNamedRelease: Schema.optionalKey(Schema.Boolean),
  /**
   * Of it and its workspace, the one to update for the protocol they speak, where one is: connected, the worker, a version
   * behind its workspace, which serves it all the same; not, the one whose version keeps it from connecting. None from an
   * older workspace; `unknown`, one a newer workspace names that this client doesn't.
   */
  behind: Schema.optionalKey(OpenLiterals(['worker', 'workspace'], 'unknown')),
  /** Where its update to its workspace's release stands, where one was asked. */
  update: Schema.optionalKey(WorkerUpdate),
  /** What its own check found, while it is connected and has checked. */
  readiness: Schema.optionalKey(WorkerReadiness),
  /**
   * Whether it can fetch each repository of its projects from its code host, as its check of each found, while it is
   * connected and has checked. None from an older workspace, or an older worker, which takes its task's code from its workspace.
   */
  access: Schema.optionalKey(Schema.Array(RepositoryAccess)),
  /** It works on whatever project it is given, as one the workspace set up does: its projects are picked in the window. */
  anyProject: Schema.optionalKey(Schema.Boolean),
  projects: Schema.Array(Schema.Struct({ id: Schema.String, name: Schema.String })),
  /** One of the workspace's tasks it runs now, or went offline during, where it holds one: `tasks` says them all. */
  task: Schema.NullOr(Schema.Struct({ taskId: Schema.String, threadId: Schema.String, title: Schema.String, project: Schema.String })),
  /**
   * When it was last connected, ISO 8601: since `connectedAt`, until `leftAt` where it has left since. Null for one that
   * has never connected to this workspace; none where the workspace can't say (one enrolled before it kept this, or an older workspace).
   */
  seen: Schema.optionalKey(Schema.NullOr(Schema.Struct({ connectedAt: Schema.String, leftAt: Schema.optionalKey(Schema.String) }))),
  /**
   * The ids of the one-time codes it joined with (`CreateWorkerCode`'s `id`), while each is kept: the same worker may join
   * with a second while its first is kept.
   */
  joinedWith: Schema.optionalKey(Schema.Array(Schema.String)),
})
export type WorkspaceWorker = typeof WorkspaceWorker.Type

/**
 * The workspace's workers: whether it takes workers at all (it is set up to listen for them), each it enrolled, and whether
 * it adds them itself (`adds`): it is its own authority, and signs a worker's key as the window asks. A workspace that only
 * takes workers by its operator's certificates, or an older one, doesn't.
 */
export const WorkspaceWorkers = Schema.Struct({
  enabled: Schema.Boolean,
  workers: Schema.Array(WorkspaceWorker),
  adds: Schema.optionalKey(Schema.Boolean),
  /** Where a worker may reach the workspace now, `host:port`, best first, as it gives a worker it adds; none where it can't say. */
  addresses: Schema.optionalKey(Schema.Array(Schema.String)),
  /**
   * The worker release the workspace brings its workers to as they connect, its own (0.3.5); none from an older workspace, which
   * named none.
   */
  release: Schema.optionalKey(Schema.String),
})

export type WorkspaceWorkers = typeof WorkspaceWorkers.Type

/** A worker the workspace signed, as the window hands it to the worker it sets up: all it needs to reach the workspace and prove who it is. */
export const WorkerGrant = Schema.Struct({
  workspaceId: Schema.String,
  workerId: Schema.String,
  /** The workspace's own authority's certificate, PEM: all the worker trusts. */
  authority: Schema.String,
  /** The worker's certificate, PEM, signed for its own key. */
  certificate: Schema.String,
  /** The name the workspace's certificate carries, wherever the worker reaches it. */
  serverName: Schema.String,
  port: Schema.Int,
  /** Where the worker may reach the workspace, `host:port`, best first. */
  addresses: Schema.Array(Schema.String),
  /**
   * Where it reaches the workspace where none of those answers: the workspace's names for its workers at Althar's relay, in order,
   * where its relay is on as it signs the worker. A workspace without one, or an older workspace, gives none.
   */
  relays: Schema.optional(Schema.Array(RelayWorkerName).check(Schema.isMaxLength(8))),
})
export type WorkerGrant = typeof WorkerGrant.Type
const WorkerId = Schema.String.check(Schema.isPattern(/^wrk_[a-f0-9]{32}$/u))

/**
 * One of the workspace's open tasks on a worker: `planned` to start there, not begun; or `placed` there, begun or waiting to
 * (`unknown`, one a newer workspace names that this client doesn't). Removing the worker moves it back.
 */
export const WorkerTask = Schema.Struct({
  taskId: Schema.String,
  threadId: Schema.String,
  title: Schema.String,
  project: Schema.String,
  on: OpenLiterals(['planned', 'placed'], 'unknown'),
})
export type WorkerTask = typeof WorkerTask.Type

/**
 * The workers a workspace enrolled: adding, removing, their projects, and those of a project.
 * What a worker serves back: a launch's preview and its sockets, its files and snapshots.
 */
export const WorkersApi = RpcGroup.make(
  call('ListProjectWorkers', { projectId: Schema.String }, Schema.Array(ProjectWorker), { socket: true }),
  /** The workers this workspace enrolled, connected or not, and what each runs and reported. */
  call('GetWorkers', {}, WorkspaceWorkers, { socket: true }),
  /** The workspace's tasks planned or placed on a worker, as Remove names them before it moves them back. */
  call('GetWorkerTasks', { workerId: WorkerId }, Schema.Struct({ tasks: Schema.Array(WorkerTask) }), { socket: true, admin: true }),
  /**
   * Takes a worker out of this workspace: its tasks move back first, each as Move to the workspace moves one (planned
   * there, it plans to start on the workspace; placed there, its work comes along); then its certificate is no longer accepted, and it
   * gets no more work. Refused while its tasks' leads are at work there, unless `stopWork`, which stops their turns first.
   * A task placed on it while it is offline moves as its last turn there left them only with `fromLastTurn`, the person
   * told so; else, it gone offline, the removal is refused.
   */
  command(
    'RemoveWorker',
    { workerId: WorkerId, stopWork: Schema.optionalKey(Schema.Boolean), fromLastTurn: Schema.optionalKey(Schema.Boolean) },
    Schema.Void,
    {
      socket: true,
      admin: true,
    },
  ),
  /**
   * Asks a worker to update to the workspace's own release now, as the workspace does as it connects on another: at once where it is
   * between runs, else once its run ends or it connects; `anyway`, at once whatever runs there, which stops. Its update
   * unfolds on `WorkspaceWorker.update`. Refused for a worker that can't be asked.
   */
  command('UpdateWorker', { workerId: WorkerId, anyway: Schema.optionalKey(Schema.Boolean) }, Schema.Void, { socket: true }),
  /** Takes back an update asked of a worker that hasn't started yet. */
  command('CancelWorkerUpdate', { workerId: WorkerId }, Schema.Void, { socket: true }),
  /**
   * Adds a worker: the workspace signs the worker's own P-256 public key (SPKI DER, base64url) as its certificate, enrolls it
   * by that key under the name the person knows it by, and opens its worker port where it hasn't yet. Again for the same
   * key, the same worker. The workspace's operator or the person's own client only, as pairing a device is.
   */
  command(
    'AddWorker',
    {
      publicKey: Schema.String.check(Schema.isMaxLength(512)),
      name: Schema.String.check(Schema.isMaxLength(80)),
      ssh: Schema.optional(Schema.String.check(Schema.isMaxLength(255))),
    },
    WorkerGrant,
    { socket: true, admin: true },
  ),
  /** A one-time code a machine without SSH adds itself with, good for ten minutes and one worker. Not a command: no receipt keeps the code. */
  call(
    'CreateWorkerCode',
    { name: Schema.String.check(Schema.isMaxLength(80)) },
    // Its id: the worker that joins with it says it (`WorkspaceWorker.joinedWith`). None from an older workspace.
    Schema.Struct({ code: Schema.String, expiresAt: Schema.Number, id: Schema.optionalKey(Schema.String) }),
    { socket: true, admin: true },
  ),
  /** The projects a worker may work on, as the person picks them: one taken off stops its run there. */
  command(
    'SetWorkerProjects',
    { workerId: WorkerId, projectIds: Schema.Array(Schema.String).check(Schema.isMaxLength(256)) },
    Schema.Void,
    { socket: true, admin: true },
  ),
  /** How many of the workspace's tasks a worker runs at once, as the person sets it; null goes back to its default. */
  command('SetWorkerAgentsAtOnce', { workerId: WorkerId, count: Schema.NullOr(AtOnceCount) }, Schema.Void, { socket: true, admin: true }),
).middleware(ClientAuthority)

export const WorkerPreviewApi = RpcGroup.make(
  call('ReadLaunchPreview', WorkerPreviewRequest.fields, WorkerPreviewResponse, { socket: true }),
  call('OpenLaunchPreviewSocket', WorkerPreviewRun.fields, WorkerPreviewSocketId, { socket: true }),
  stream('ReadLaunchPreviewSocket', { socket: WorkerPreviewSocketId }, WorkerPreviewSocketData, { socket: true }),
  call('WriteLaunchPreviewSocket', { socket: WorkerPreviewSocketId, data: WorkerPreviewSocketData }, Schema.Void, { socket: true }),
  call('CloseLaunchPreviewSocket', { socket: WorkerPreviewSocketId }, Schema.Void, { socket: true }),
).middleware(ClientAuthority)

export const WorkerSnapshotApi = RpcGroup.make(
  call('ReadWorkerFile', WorkerFileRequest.fields, WorkerFile, { socket: true }),
  call('PrepareWorkerSnapshot', WorkerSnapshotRequest.fields, WorkerSnapshot, { socket: true }),
  call('ReadWorkerSnapshotChunk', WorkerSnapshotChunkRequest.fields, WorkerSnapshotChunk, { socket: true }),
  call('ReleaseWorkerSnapshot', { id: WorkerSnapshotId }, Schema.Void, { socket: true }),
).middleware(ClientAuthority)
