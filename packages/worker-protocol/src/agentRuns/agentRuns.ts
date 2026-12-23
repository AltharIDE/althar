import { createHash, randomUUID } from 'node:crypto'
import { PassThrough } from 'node:stream'
import { create, fromBinary, toBinary } from '@bufbuild/protobuf'
import { status, type MethodDefinition, type ServerDuplexStream } from '@grpc/grpc-js'

import {
  AgentHomeFrameSchema,
  AgentHomeHelloSchema,
  AgentRunReconcileSchema,
  AgentRunResumeSchema,
  AgentHelperResumeSchema,
  AgentRunBytesSchema,
  AgentRunOutcome,
  AgentRunStartSchema,
  AgentRunStopSchema,
  AgentPreviewOpenSchema,
  AgentSnapshotRequestSchema,
  AgentWorkerFrameSchema,
  AgentWorkerHeartbeatSchema,
  type AgentTaskFolderTorn,
  type AgentWorkerCapacity,
  AgentWorkspaceSetupSchema,
  AgentWorkerRemovedSchema,
  AgentWorkerUpdateOutcome,
  AgentWorkerUpdateSchema,
  AgentBranchPushSchema,
  AgentRepositoryCheckSchema,
  AgentTaskFoldersKeepSchema,
  AgentWorkspaceTeardownSchema,
  WorkerControlService,
  type AgentHelperResumed,
  type AgentHomeFrame,
  type AgentRunExit,
  type AgentRunReady,
  type AgentWorkerCapability,
  type AgentWorkerReadiness,
  type AgentWorkspaceSetupResult,
} from '../gen/althar/worker/v1/control_pb.ts'
import { olderOf, validWorkerProtocolId, WORKER_PROTOCOL_VERSION, WORKER_VERSION_REFUSED, workerVersionOf } from '../handshake/handshake.ts'
import {
  MAX_WORKER_BUNDLE_BYTES,
  MAX_WORKER_HISTORIES,
  MAX_WORKER_HISTORY_COMMITS,
  commitsAgree,
  gitObjectId as objectId,
  heldFor,
  sendLimitOf,
  sendSizeWords,
  SET_ASIDE_MOST,
  fetchMsOf,
  sourceOf,
  transferMsOf,
  validCheckout,
  validBranchName,
  validRemoteHeader,
  validRemoteUrl,
  type WorkerCheckout,
  type WorkerSetAside,
} from './agentCheckout.ts'
import {
  makeWorkerFiles,
  type WorkerFile,
  type WorkerFilePart,
  type WorkerListedFile,
  type WorkerRef,
  type WorkerRefsBundle,
} from './agentFiles.ts'
import { receiveParts, type ReceivingParts, type WorkerBytes } from './agentReceived.ts'
import {
  makeManagedCommands,
  OLDER_WORKER_COMMANDS,
  type WorkerHelperRequest,
  type WorkerManagedCommand,
  type WorkerManagedProcess,
  type WorkerTerminalProcess,
  type WorkerTerminalRequest,
} from './agentManaged.ts'
import { makePreviewTunnels } from './agentPreviews.ts'
import { workerSkillBundle, type WorkerSkillFile } from './agentSkillFiles.ts'
import { deferred, type Deferred } from './deferred.ts'
import { AWAY, HELPER_GONE, KEPT_RUN_GONE, keptProcessOf, makeKeptRun, settleKeptRun, type KeptRun } from './agentKept.ts'
import { framesInOrder, LEDGER_BUSY, askedWhenFree, recordWhenFree } from './ledgerFrames.ts'
import { receiveBrought, type BringingBack, type ReceivingBrought } from './agentBrought.ts'

export {
  MAX_WORKER_FILE_BYTES,
  MAX_WORKER_FILE_PART,
  MAX_WORKER_LISTED_FILES,
  validWorkerFilePath,
  validWorkerPutPath,
  validWorkerRef,
  type WorkerFile,
  type WorkerFilePart,
  type WorkerListedFile,
  type WorkerRef,
  type WorkerRefsBundle,
} from './agentFiles.ts'
export { readBytes, sizeOfBytes, type ReceivedFile, type WorkerBytes } from './agentReceived.ts'
export { HELPER_GONE, KEPT_RUN_GONE } from './agentKept.ts'
export { type BringingBack, type WorkerBrought, type WorkerCheckoutAsked, type WorkerCheckoutBrought } from './agentBrought.ts'
export {
  OLDER_WORKER_COMMANDS,
  type WorkerManagedCommand,
  type WorkerManagedProcess,
  type WorkerTerminalProcess,
  type WorkerTerminalRequest,
} from './agentManaged.ts'
export { MAX_WORKER_SKILL_BYTES, MAX_WORKER_SKILL_FILES, type WorkerSkillFile } from './agentSkillFiles.ts'

/** What a stream says as it ends because a run it reconciled didn't all come back: its worker keeps its folder, and is asked again. */
export const BROUGHT_SHORT =
  'Not all of the task’s last changes came back: they stay on the worker, and are asked for again as it reconnects.'
/** How long after a reconcile ends without its run's end recorded the worker's other streams are offered it again. */
const RECONCILE_AGAIN_MS = 5_000
export const MAX_AGENT_CHUNK = 2_048
/**
 * How long a worker's connection may go without a heartbeat before its workspace ends every stream on it. Its runs go on
 * there, and are taken up again as it connects again: the worker sends one each second, and gives the connection up
 * after as long without an answer (apps/worker's CONNECTION_QUIET).
 */
export const CONNECTION_QUIET_MS = 15_000
/**
 * What the workspace tells a worker of version 1, whose each stream is a connection of its own, its run's lease renewed with
 * each heartbeat answered: how long that stream lasts without one, here as there.
 */
const OLDER_WORKER_LEASE_MS = 8_000
/** How long what a worker said of its capacity holds: its heartbeats say it again every four seconds. */
const CAPACITY_FRESH_MS = 10_000
/**
 * How a worker's update is timed on its workspace: how long one told to update has to come back on its new release before it
 * counts as failed; how long one that ended stays said (done or nothing newer for a short while, failed longer); and how
 * soon one that said it waits for its own work is asked again on the same stream, doubling up to the last.
 */
export const workerUpdateTiming = {
  returnMs: 15 * 60_000,
  shownMs: 2 * 60_000,
  failedShownMs: 60 * 60_000,
  retryMs: 60_000,
  retryMaxMs: 15 * 60_000,
}
/** For tests: the timing, in part, for the rest of the test; puts it back when called. */
export const withWorkerUpdateTiming = (given: Partial<typeof workerUpdateTiming>) => {
  const was = { ...workerUpdateTiming }
  Object.assign(workerUpdateTiming, given)
  return () => void Object.assign(workerUpdateTiming, was)
}
const MAX_UPDATE_MESSAGE = 512
/** How long a worker whose last stream ended has to come back before it is said gone: time for it to connect again. */
export const workerLeaving = { graceMs: 10_000 }
/** For tests: how long a worker has to come back, for the rest of the test; puts it back when called. */
export const withWorkerLeavingGrace = (graceMs: number) => {
  const was = workerLeaving.graceMs
  workerLeaving.graceMs = graceMs
  return () => void (workerLeaving.graceMs = was)
}

/**
 * Where a worker's update stands, by worker, on its workspace: the workspace's own release, named as the worker connects on another
 * (or as the person asks again): asked (until the worker is between runs and the workspace holds it for no task, or connects;
 * said as waiting while it is connected, as it then waits for what runs there); started (told to the worker: it can't be
 * taken back then); waiting (the worker said something of its own runs: asked again soon, on the same stream); or how it
 * ended: on a new release, on the one named already, or failed, and why. Asked or waiting, it takes no new task: it
 * updates before its next, unless the person says to update anyway.
 */
export type WorkerUpdate =
  | { readonly state: 'asked' }
  | { readonly state: 'started' }
  | { readonly state: 'waiting' }
  | { readonly state: 'done'; readonly version: string }
  | { readonly state: 'current'; readonly version?: string }
  | { readonly state: 'failed'; readonly message: string }

/** Asked of a worker that can't be asked: one set up by hand, or from before workers could be. */
export const WORKER_UPDATE_UNSUPPORTED = 'This worker can’t be asked to update: update it the way it was set up.'
export const WORKER_UPDATE_LOST = 'It began updating and hasn’t come back since.'
/** Asked of a workspace that names no release of its own: it has none to bring its workers to, so none is told to update. */
export const WORKER_UPDATE_NO_RELEASE = 'Its workspace names no release to update it to, so it wasn’t asked. Update the workspace first.'
const MAX_CAPABILITIES = 32
const MAX_BUFFERED_BYTES = 64 * 1024
const START_TIMEOUT_MS = 30_000
/** The most helpers a frame of a resume names, as one frame holds them (`MAX_HELLO_BYTES`); the rest follow in more. */
const RESUME_PAGE = 64
/** How many of a stream's frames the workspace leaves with gRPC at once, unread by the worker yet; the rest wait their turn. */
const WRITE_AHEAD = 16
/** How many wait their turn at most: a worker that leaves more unread isn't reading them, and its stream ends. */
const MOST_WAITING = 1_024
const NOT_READING = 'The worker is not reading its messages.'
/** How long a start waits for a worker that runs tasks side by side to open its next waiting stream. */
const NEXT_STREAM_MS = 10_000
const STOP_TIMEOUT_MS = 6_000
const CHECKOUT_TIMEOUT_MS = 180_000
const SNAPSHOT_TIMEOUT_MS = 60_000
/** What a worker on an older release sends back at once, as its checkpoint's patch and its new commits. */
const OLDER_WORKER_PATCH_BYTES = 16 * 1024 * 1024
const OLDER_WORKER_COMMIT_BYTES = 64 * 1024 * 1024
const MAX_SETUP_BYTES = 128 * 1024
const SETUP_TIMEOUT_MS = 10 * 60_000 + START_TIMEOUT_MS
export {
  MAX_WORKER_BUNDLE_BYTES,
  MAX_WORKER_HISTORY_BYTES,
  KNOWN_MOST,
  MOST_HELD,
  REMOTE_FETCH_MS,
  sendLimitOf,
  SET_ASIDE_MOST,
  setAsideRef,
  sendSizeWords,
  validRemoteHeader,
  validRemoteUrl,
  type WorkerCheckout,
  type WorkerRemote,
  type WorkerSetAside,
} from './agentCheckout.ts'
const PROVIDER_ID = /^[a-z][a-z0-9-]{0,47}$/
/** A workspace's name for its workers at Althar's relay (apps/relay/PROTOCOL.md, section 1): `w-<workspace>.<region>.<domain>`. */
const RELAY_WORKER_NAME = /^w-[0-9a-f]{32}\.[a-z]{2,8}(?:\.[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?)+$/
/** One for each region a workspace's pass names, at most. */
const MAX_RELAY_NAMES = 8
/** Where a worker may reach its workspace (`host:port`), as its enrollment keeps it, and at most how many it keeps. */
const HOME_ADDRESS = /^[A-Za-z0-9.:[\]_-]{1,270}$/u
const MAX_HOME_ADDRESSES = 16
/** How long the workspace's addresses are taken as they were last read: its heartbeats' replies say them each second. */
const ADDRESSES_READ_FOR_MS = 30_000
// eslint-disable-next-line no-control-regex -- Why a worker couldn't send its changes is shown, on one line.
const SHOWN_PROBLEM = /^[^\x00-\x1f\x7f]{1,600}$/u
const MCP_COMMAND_NAME = /^[a-zA-Z0-9_.-]{1,64}$/
const MAX_MCP_COMMANDS = 16
/** A program an MCP server starts, as a worker is asked for it: a bare name, or an absolute path. */
// eslint-disable-next-line no-control-regex -- A path a peer is asked for or names: no control characters.
const SERVER_PROGRAM = /^(?:[A-Za-z0-9][A-Za-z0-9._+-]{0,63}|\/[^\x00-\x1f\x7f]{1,1023})$/u
/** The most programs a worker is asked for, and says where it has. */
export const MAX_SERVER_PROGRAMS = 32
/** Whether a worker can be asked for a program an MCP server starts: a bare name, or an absolute path. */
export const isServerProgram = (name: string) => SERVER_PROGRAM.test(name)
/** The most kept runs a worker's hello names. */
const MAX_KEPT_NAMED = 64

const identity = (value: Buffer): Buffer => value
export const runAgentMethod: MethodDefinition<Buffer, Buffer> = {
  path: `/${WorkerControlService.typeName}/${WorkerControlService.method.runAgent.name}`,
  requestStream: true,
  responseStream: true,
  requestSerialize: identity,
  requestDeserialize: identity,
  responseSerialize: identity,
  responseDeserialize: identity,
}

export interface AgentPlacement {
  readonly projectId: string
  /** The agent the run starts there; none (empty) for a task's folder opened with no agent of its own. */
  readonly providerId: string
  readonly folderId: string
}

export interface AgentRunAssignment extends AgentPlacement {
  readonly runId: string
}

interface AgentRunOptions {
  readonly signal?: AbortSignal
  /**
   * The run goes only to a slot whose own check, as it said it last, found its agents' sandbox starts and this provider
   * started there: the slot that receives it, not one the workspace looked at before.
   */
  readonly requireReady?: boolean
  readonly checkout?: WorkerCheckout
  readonly toolPort?: number
  readonly setup?: WorkerSetup
  readonly repositories?: ReadonlyArray<WorkerRepository>
  readonly skills?: ReadonlyArray<WorkerSkillFile>
  /**
   * Kept going on the worker, with its folder, through its workspace's stream ending (a restart, a connection that drops), for
   * the workspace to take up again (`AgentKeptRuns`): only for a folder opened with no agent of its own. A worker of version 2
   * keeps every run so, its commands and terminals with it, and runs no other.
   */
  readonly keep?: boolean
  /**
   * Opened as its task's own folder, on a worker that keeps one (`keepsTaskFolders`): the one it has of the task, brought
   * to the send in place, what Git ignores there kept, and its setup not run again; made only where it has none.
   */
  readonly taskFolder?: boolean
  /**
   * What undoes what its setup started outside a task's folder, such as a Compose stack: sent with its task's folder to a
   * worker that tears one down (`tears_down`), which keeps the latest a start sent and runs it just before the folder goes.
   * None, it keeps none. Laid out as its setup is, with no tools.
   */
  readonly teardown?: WorkerTeardown
}

/** A commit of a task's folder pushed to its code host from the worker, as the task's branch (`WorkerAgentProcess.pushBranch`). */
export interface WorkerBranchPush {
  /** The repository of a set it is pushed from; none for a task of one repository. */
  readonly folderId?: string
  /** The code host's address, HTTPS or as the person's git reaches it, never with a credential in it. */
  readonly url: string
  /** The sign-in the workspace lends for the push alone: one header git sends. None, the worker's own. */
  readonly header?: string
  readonly commit: string
  readonly branch: string
  /** The commit the branch must still be on there for this to replace it (empty: it mustn't be there yet); none, never forced. */
  readonly lease?: string
}

/** How long the workspace waits for a worker's push of a task's branch: a minute more than the worker gives it (agent_remote.rs). */
export const BRANCH_PUSH_MS = 11 * 60_000
/** The most a worker's words for a push that didn't go may be. */
const MAX_PUSH_PROBLEM = 512
/** A task folder a worker keeps, by its project and the task's folder (its first repository's). */
export interface WorkerTaskFolder {
  readonly projectId: string
  readonly folderId: string
}
/** How long the workspace waits for a worker to say which task folders it let go: their teardowns, side by side, have two minutes. */
export const FOLDERS_KEEP_MS = 5 * 60_000
/** The most of what a worker's teardown printed the workspace keeps, from its end. */
const MAX_TORN_PRINTED = 2_048

/** How a task folder's teardown went in one repository on its worker, as it let the folder go. */
export interface WorkerTornRepository {
  /** The repository's folder: the task's own for one of one repository, or one of a set's. */
  readonly folderId: string
  readonly code: number
  readonly timedOut: boolean
  /** The end of what it printed. */
  readonly printed: string
}

/** A task folder its worker tore down as it let it go, and how, by repository: it went whatever that says. */
export interface WorkerTorn extends WorkerTaskFolder {
  readonly repositories: ReadonlyArray<WorkerTornRepository>
}

/** What a worker said of the task folders it was told to keep: those it let go, and how each teardown it ran went. */
export interface WorkerLetGo {
  readonly dropped: ReadonlyArray<WorkerTaskFolder>
  readonly torn: ReadonlyArray<WorkerTorn>
}

/**
 * Runs a worker kept going after the workspace's stream for them ended, as a new stream's hello names them: the workspace says
 * which it takes up again, and is given each it took up, as a start gives one. One it doesn't take up is reconciled:
 * stopped, and its end recorded.
 */
export interface AgentKeptRuns {
  /** Whether the workspace takes up this run, with its tools' port here and its repositories where it has several; none where it doesn't. */
  readonly wants: (
    workerId: string,
    run: AgentRunAssignment,
  ) => { readonly toolPort?: number; readonly repositories?: ReadonlyArray<string> } | 'wait' | undefined
  readonly taken: (workerId: string, run: AgentRunAssignment, process: WorkerAgentProcess) => void
  /** One it wanted that couldn't be taken up: it ended meanwhile, or its stream was lost before it was. */
  readonly lost: (workerId: string, runId: string) => void
  /**
   * What of a run it reconciles the workspace brings back before the worker lets its folder go, where it kept what it last
   * took of it, once it has read where its own copy stands: none where it kept nothing of it, or all of it is workspace.
   */
  readonly bringBack?: (workerId: string, runId: string) => Promise<BringingBack | undefined> | BringingBack | undefined
}

export interface WorkerSetupCommands {
  readonly directory: string
  readonly commands: ReadonlyArray<string>
}

/** A program on a worker's PATH, or one a run asks it to install first: `bun`, `node`, `pnpm` or `uv`, at a version or `latest`. */
export interface WorkerTool {
  readonly name: string
  readonly version: string
}

/** A task folder's teardown, laid out as its setup is: its one repository's commands, or each of a set's, by its folder. */
export type WorkerTeardown =
  | WorkerSetupCommands
  | { readonly repositories: ReadonlyArray<WorkerSetupCommands & { readonly folderId: string }> }

/**
 * How the teardowns a worker ran as it let task folders go went, as its answer says them: each of a folder of a project
 * the keep named, a set's by each repository's folder; none where it says any other, or what no teardown says.
 */
const tornOf = (torn: ReadonlyArray<AgentTaskFolderTorn>, projectIds: ReadonlySet<string>): ReadonlyArray<WorkerTorn> | undefined => {
  const printed = (bytes: Uint8Array) => new TextDecoder().decode(bytes.subarray(-MAX_TORN_PRINTED))
  const said: WorkerTorn[] = []
  for (const { folder, result } of torn) {
    if (
      folder === undefined ||
      result === undefined ||
      !projectIds.has(folder.projectId) ||
      !validWorkerProtocolId(folder.workspaceId, 'ws_') ||
      result.repositories.some((one) => !validWorkerProtocolId(one.workspaceId, 'ws_'))
    )
      return undefined
    said.push({
      projectId: folder.projectId,
      folderId: folder.workspaceId,
      repositories:
        result.repositories.length === 0
          ? [{ folderId: folder.workspaceId, code: result.exitCode, timedOut: result.timedOut, printed: printed(result.outputTail) }]
          : result.repositories.map((one) => ({
              folderId: one.workspaceId,
              code: one.exitCode,
              timedOut: one.timedOut,
              printed: printed(one.outputTail),
            })),
    })
  }
  return said
}

/** A teardown as a start carries it: a set's repositories each by its folder, as the message names it (`workspaceId`). */
const teardownOf = (teardown: WorkerTeardown) =>
  create(
    AgentWorkspaceTeardownSchema,
    'repositories' in teardown
      ? {
          repositories: teardown.repositories.map(({ folderId, directory, commands }) => ({
            workspaceId: folderId,
            directory,
            commands: [...commands],
          })),
        }
      : { directory: teardown.directory, commands: [...teardown.commands] },
  )

export type WorkerSetup = (
  | WorkerSetupCommands
  | { readonly repositories: ReadonlyArray<WorkerSetupCommands & { readonly folderId: string }> }
) & {
  /** What the worker installs into its own folder, without root, before the commands run. */
  readonly tools?: ReadonlyArray<WorkerTool>
}

/**
 * What a worker's own check found (`althar-host worker check`): whether Claude Code's sandbox starts there, and where not
 * why (`NoUserNamespaces`, `NoBubblewrap`, `NoSocat`, `Failed`) with the command an administrator runs to let it; the
 * tools on its PATH; and the models each of its signed-in agents offers.
 */
export interface WorkerReadiness {
  readonly sandbox: { readonly starts: true } | { readonly starts: false; readonly problem: string; readonly fix?: string }
  readonly tools: ReadonlyArray<WorkerTool>
  readonly models: ReadonlyArray<{
    readonly providerId: string
    readonly models: ReadonlyArray<{ readonly id: string; readonly name: string }>
  }>
  /** Each signed-in agent, started once as a run starts it: whether it did, and where not, why. */
  readonly agents: ReadonlyArray<{ readonly providerId: string; readonly starts: boolean; readonly problem?: string }>
}

const SANDBOX_PROBLEMS = new Set(['NoUserNamespaces', 'NoBubblewrap', 'NoSocat', 'Failed'])
const TOOL_NAME = /^[a-z0-9][a-z0-9._+-]{0,47}$/u
const TOOL_VERSION = /^[A-Za-z0-9][A-Za-z0-9._+-]{0,63}$/u
// eslint-disable-next-line no-control-regex -- A name a worker reports is shown: no control characters.
const SHOWN = /^[^\x00-\x1f\x7f]{1,200}$/u
// eslint-disable-next-line no-control-regex -- Why an agent couldn't start is shown, on one line.
const SHOWN_LONG = /^[^\x00-\x1f\x7f]{1,400}$/u
// eslint-disable-next-line no-control-regex -- The command is shown to copy, on one line.
const FIX = /^[^\x00-\x1f\x7f]{1,4096}$/u

/** Why a worker's own check, as it reported it, keeps a provider's run from it; none where it found both start. */
export const unreadyOf = (readiness: WorkerReadiness | undefined, providerId: string): string | undefined => {
  if (readiness === undefined) return 'The worker hasn’t checked it can run a task yet.'
  if (!readiness.sandbox.starts) return 'The worker’s agents’ sandbox can’t start there.'
  const started = readiness.agents.find((agent) => agent.providerId === providerId)
  if (started?.starts === true) return undefined
  // Why, in the agent's own words, where its check said.
  if (started === undefined) return 'The worker hasn’t started this agent once yet.'
  return started.problem === undefined
    ? 'This agent couldn’t start on the worker.'
    : `This agent couldn’t start on the worker: ${started.problem}`
}

/**
 * Where a worker has a program an MCP server of its workspace's starts, as its check found it: `path`, absolute, or none
 * where it isn't there.
 */
export interface WorkerServerProgram {
  readonly name: string
  readonly path?: string
}

/** What a worker's check said of the programs it was asked for, kept to the names it could be asked and paths there. */
export const serverProgramsOf = (reported: AgentWorkerReadiness): ReadonlyArray<WorkerServerProgram> => {
  const found = new Map<string, WorkerServerProgram>()
  for (const { name, path } of reported.serverPrograms.slice(0, MAX_SERVER_PROGRAMS)) {
    if (!SERVER_PROGRAM.test(name) || found.has(name) || (path !== '' && !validPath(path))) continue
    found.set(name, path === '' ? { name } : { name, path })
  }
  return [...found.values()]
}

/** A worker's check as it reported it, kept to what can be shown and trusted. */
export const readinessOf = (reported: AgentWorkerReadiness): WorkerReadiness => {
  const problem = SANDBOX_PROBLEMS.has(reported.sandboxProblem) ? reported.sandboxProblem : 'Failed'
  const fix = FIX.test(reported.sandboxFix)
  return {
    sandbox: reported.sandboxStarts ? { starts: true } : { starts: false, problem, ...(fix ? { fix: reported.sandboxFix } : {}) },
    tools: reported.tools
      .filter((tool) => TOOL_NAME.test(tool.name) && TOOL_VERSION.test(tool.version))
      .slice(0, 64)
      .map(({ name, version }) => ({ name, version })),
    models: reported.models
      .filter((entry) => PROVIDER_ID.test(entry.providerId))
      .slice(0, MAX_CAPABILITIES)
      .map((entry) => ({
        providerId: entry.providerId,
        models: entry.models
          .filter((model) => SHOWN.test(model.id) && SHOWN.test(model.name))
          .slice(0, 96)
          .map(({ id, name }) => ({ id, name })),
      })),
    agents: reported.agents
      .filter((agent) => PROVIDER_ID.test(agent.providerId))
      .slice(0, MAX_CAPABILITIES)
      .map(({ providerId, starts, problem }) => ({
        providerId,
        starts,
        ...(starts || !SHOWN_LONG.test(problem) ? {} : { problem }),
      })),
  }
}

export interface WorkerRepository {
  readonly folderId: string
  readonly directory: string
  readonly checkout: WorkerCheckout
}

/** The workspace records authority before sending a start and clears it only on confirmed exit. */
export interface AgentRunLedger {
  /** A previous run in this task's folder on this worker ended, so reopening it resumes existing work. */
  readonly ranHere?: (workerId: string, folderId: string) => boolean
  readonly bind: (workerId: string, journalId: string) => boolean
  readonly permits: (workerId: string, projectId: string) => boolean
  readonly permitsRun: (workerId: string, runId: string) => boolean
  /** Each run the worker may still be at, from its start until it says it ended, in the order they began. */
  readonly outstanding: (workerId: string) => ReadonlyArray<AgentRunAssignment>
  readonly begin: (workerId: string, run: AgentRunAssignment) => boolean
  readonly finish: (workerId: string, result: AgentRunExit) => boolean
  /**
   * Whether a call failed only because another connection held the ledger for a moment, as an operator's command does
   * from its own process: a frame is taken again shortly, and a stream that ends for it says so (`LEDGER_BUSY`).
   */
  readonly busy?: (error: unknown) => boolean
}

export interface WorkerPatch {
  readonly tree: string
  readonly head: string
  readonly patch: WorkerBytes
  /**
   * Its commits the workspace lacked: none where its head is the base's, or a commit the workspace said it holds
   * (`readPatch`'s `holds`), with all of its history.
   */
  readonly commits: WorkerBytes
  /** Its patch is against its head's tree, not the base's (`patch_from_head`): what its commits carry doesn't come twice. */
  readonly fromHead?: boolean
  readonly index?: { readonly tree: string; readonly patch: WorkerBytes }
  /** Lets the files it was received into go, once taken in or not wanted: none where it holds none. */
  readonly release?: () => void
}

export interface WorkerLocalMcpCommand {
  readonly name: string
  readonly executable: string
}

export interface WorkerAgentProcess {
  /** The run on its worker, as its workspace's ledger keeps it. */
  readonly runId: string
  /** Its worker sends what is staged there with its changes (`readPatch`'s `captureIndex`). */
  readonly copiesStaging?: boolean
  readonly workspacePath: string
  readonly toolPort?: number
  readonly setup?: AgentWorkspaceSetupResult
  readonly skillsPath?: string
  readonly localMcp?: ReadonlyArray<WorkerLocalMcpCommand>
  readonly startCommand: (input: WorkerManagedCommand) => Promise<WorkerManagedProcess>
  readonly startHelper?: (input: WorkerHelperRequest) => Promise<WorkerManagedProcess>
  /** A terminal in the run's folder, where the worker opens them. */
  readonly startTerminal?: (input: WorkerTerminalRequest) => Promise<WorkerTerminalProcess>
  /** The files beneath a folder of a repository's checkout, or of a repository set's own folder (no folder), where it lists them. */
  readonly listFiles?: (relativePath: string, folderId?: string) => Promise<ReadonlyArray<WorkerListedFile>>
  readonly output: PassThrough
  /** Settles only when the worker confirms the outcome or this stream is lost. */
  readonly exit: Promise<AgentRunExit>
  readonly write: (chunk: Uint8Array) => Promise<void>
  readonly stop: () => Promise<AgentRunExit>
  readonly ownsRun: () => boolean
  readonly readFile?: (relativePath: string, folderId?: string) => Promise<WorkerFile>
  /** A part of a file of any size there, in turn with the parts asked for before it; null where it has no such file. */
  readonly readFilePart?: (relativePath: string, offset: number, length: number, folderId?: string) => Promise<WorkerFilePart | null>
  /** Puts a file beneath its checkout's .althar folder, as a canvas's version, where the worker takes such files. */
  readonly writeFile?: (relativePath: string, bytes: Uint8Array, folderId?: string) => Promise<void>
  /**
   * Brings refs the workspace fetched into a repository of its checkout, from a bundle thin against what it holds, where the
   * worker takes them: settles once each is set there at its commit, or fails with why not, in words to show.
   */
  readonly bringRefs?: (refs: ReadonlyArray<WorkerRef>, bundle: WorkerRefsBundle, folderId?: string) => Promise<void>
  /** Opened as its task's folder kept there from an earlier run (`AgentRunOptions.taskFolder`): its setup wasn't run again. */
  readonly kept?: boolean
  /**
   * What its task's folder kept there has set aside that the workspace hasn't taken yet (`WorkerCheckout.known`): this run's,
   * and any earlier run's that never came back. The workspace takes each workspace, then deletes its ref there.
   */
  readonly setAside?: ReadonlyArray<WorkerSetAside>
  /**
   * Pushes a commit of its task's folder to the code host as the task's branch, where it is the task's own folder on a
   * worker that keeps them: settles once the host has it, or fails with git's words, to show.
   */
  readonly pushBranch?: (push: WorkerBranchPush) => Promise<void>
  /**
   * Its changes since `baseTree` and `baseHead`: its commits but what the workspace `holds` already, as the project's main
   * a branch merged in, and its patch against its head's tree where that's a new commit (DEV-329).
   */
  readonly readPatch: (
    baseTree: string,
    baseHead: string,
    folderId?: string,
    captureIndex?: boolean,
    holds?: ReadonlyArray<string>,
  ) => Promise<WorkerPatch>
  /**
   * Its worker keeps it through a connection that drops, its helpers at work in it too, and no stream has it now: the
   * workspace takes it up again as the worker's next stream says it kept it. Meanwhile what reaches the worker waits or fails.
   */
  readonly away?: () => boolean
  /**
   * Lets its stream go without stopping it: a folder its worker keeps, as through a connection that drops, taken up again as
   * its next stream says it kept it. For a folder with nothing running in it whose worker is to update: its checkout, the
   * task's own copy of its work, stays there through it.
   */
  readonly release?: () => void
}

export interface WorkerCapacity {
  readonly platform: 'linux' | 'macos' | 'windows'
  readonly architecture: 'x64' | 'arm64'
  readonly cpuCores: number
  readonly freeMemoryMib: number
  readonly freeDiskMib: number
  /** All the memory its runs may use, free or not; none from an older worker, which doesn't say. */
  readonly totalMemoryMib?: number
  /** How busy its CPUs were since its last report, 0 to 100; none from an older worker, or before it has a reading. */
  readonly cpuPercent?: number
}

const capacityOf = (reported: AgentWorkerCapacity | undefined): WorkerCapacity | undefined => {
  if (reported === undefined) return undefined
  const { platform, architecture, cpuCores, freeMemoryMib, freeDiskMib, totalMemoryMib, cpuPercent } = reported
  if (
    (platform !== 'linux' && platform !== 'macos' && platform !== 'windows') ||
    (architecture !== 'x64' && architecture !== 'arm64') ||
    cpuCores < 1 ||
    cpuCores > 65_535
  )
    return undefined
  return {
    platform,
    architecture,
    cpuCores,
    freeMemoryMib,
    freeDiskMib,
    ...(totalMemoryMib > 0 ? { totalMemoryMib } : {}),
    ...(cpuPercent === undefined ? {} : { cpuPercent: Math.min(100, cpuPercent) }),
  }
}

export interface AvailableAgentWorker {
  readonly workerId: string
  readonly capacity?: WorkerCapacity
  /** Of its providers, those signed in on it, where it says. */
  readonly signedIn?: ReadonlyArray<string>
  /** The Althar release it runs, where it says. */
  readonly release?: string
  /** It updates when its workspace asks, where it says. */
  readonly updatesOnRequest?: boolean
  /** Its updater takes the release its workspace names, and moves anyway where asked; one of 0.3.4 or before doesn't. */
  readonly takesNamedRelease?: boolean
  /** It speaks the protocol a version behind its workspace's, which serves it all the same: it's the one to update. */
  readonly behind?: boolean
  /** What its own check found, where it has checked. */
  readonly readiness?: WorkerReadiness
  /** It offers its agents for any project the workspace grants it. */
  readonly anyProject?: boolean
  /**
   * It runs the person's MCP servers that start as a command, as its hello says (`runs_mcp_servers`): its check finds or
   * installs the programs they start, and its agents are given them with their arguments and environment.
   */
  readonly runsServers?: boolean
  /** Where it has each program the workspace's MCP servers start, as its check last said; of one that runs them. */
  readonly serverPrograms?: ReadonlyArray<WorkerServerProgram>
  readonly capabilities: ReadonlyArray<
    Pick<AgentWorkerCapability, 'projectId' | 'providerId'> &
      Partial<
        Pick<
          AgentWorkerCapability,
          | 'workspaceSets'
          | 'helperAgents'
          | 'helperSkillFiles'
          | 'managedCommands'
          | 'fileWrites'
          | 'manyCommands'
          | 'terminals'
          | 'folderFiles'
          | 'folderRuns'
          | 'refPuts'
          | 'keptHelpers'
        >
      >
  >
  /** It can't take a task now: on an older release, one runs there; or it is updating. */
  readonly busy: boolean
  /** It runs tasks side by side, as many at once as the workspace starts there. */
  readonly sideBySide?: boolean
  /** How many runs of this workspace it serves now. */
  readonly running?: number
  /** It keeps each task's folder for the task, not a run, until its workspace says to let it go, and pushes its branch from there. */
  readonly keepsTaskFolders?: boolean
}

/**
 * What a worker holds of a project's Git history, as it said it last: whether it keeps a copy at all, and the commits that
 * copy holds with all their history. A send to it need carry only what those lack, up to `maxBytes`.
 */
export interface WorkerHistory {
  readonly keeps: boolean
  readonly commits: ReadonlyArray<string>
  readonly maxBytes: number
  /**
   * It fetches a repository from its code host itself, with its own sign-in (version 2): a send to it names where
   * (`WorkerCheckout.remote`) and carries only what the host hasn't.
   */
  readonly fetches?: boolean
}

/** Whether a worker can fetch a repository from its code host, as its check found: where not, git's own words. */
export type RepositoryAccess = { readonly fetches: true } | { readonly fetches: false; readonly problem: string }

/** How long a worker's check of a repository may take: git's own wait for a host that doesn't answer is longer. */
export const REPOSITORY_CHECK_MS = 45_000
/** The most a worker's words for a repository it can't fetch may be. */
const MAX_CHECK_PROBLEM = 512

interface Slot {
  readonly workerId: string
  /** The protocol version it speaks with its workspace: from 2, its runs are all its worker's, kept through any stream ending. */
  readonly version: number
  /**
   * It fetches a task's repository from its code host itself and answers repository checks, as its hello says: a worker
   * that doesn't say so, of any version, takes all of a task's code from its workspace.
   */
  readonly fetches: boolean
  /** It keeps each task's folder for the task, as its hello says (`keeps_task_folders`). */
  readonly keepsFolders: boolean
  /** It tears a task's folder down before it lets it go, as its hello says (`tears_down`): only it is sent a teardown. */
  readonly tearsDown: boolean
  /** Its worker runs tasks side by side, a stream each. */
  readonly sideBySide: boolean
  /** Whether it keeps each project's history, and the commits it holds of each (`WorkerHistory`). */
  readonly history: { readonly keeps: boolean; readonly commits: ReadonlyMap<string, ReadonlyArray<string>> }
  /** What its connection said of its worker; who is signed in, again with its heartbeats. */
  readonly said: Said
  readonly capacity: () => WorkerCapacity | undefined
  readonly capabilities: ReadonlyArray<AgentWorkerCapability>
  readonly start: (placement: AgentPlacement, options: AgentRunOptions) => Promise<WorkerAgentProcess>
  readonly openTools: (runId: string, invalidate: () => void) => { port: number; active: () => boolean; release: () => void } | undefined
  readonly busy: () => boolean
  /** It waits for work: it runs, reconciles or takes up nothing, and its worker isn't updating. */
  readonly idle: () => boolean
  /** The run it serves, reconciles or takes up now, by id. */
  readonly holding: () => string | undefined
  /** Tells it the person removed it, so it takes itself off its computer, and ends its stream: where it is idle. */
  readonly remove: () => boolean
  /** Ends its stream, as its worker goes. */
  readonly end: (error: Error) => void
  /**
   * Reconciles a run its worker may still be at: it stops it, sends back what the workspace asks of its folder, and says how
   * it ended. Only while it waits for work.
   */
  readonly reconcile: (run: AgentRunAssignment, bringing?: Promise<BringingBack | undefined> | BringingBack) => void
  /** Takes up a run its worker kept going, as `AgentKeptRuns` wants it. Only while it waits for work. */
  readonly takeUp: (run: AgentRunAssignment, wanted: { readonly toolPort?: number; readonly repositories?: ReadonlyArray<string> }) => void
  /** Takes up again a run the workspace kept through its last stream ending, its helpers with it. Only while it waits for work. */
  readonly reattach: (run: KeptRun) => void
  /**
   * Tells it to update to its workspace's release now, where it is idle, says it can, and its workspace holds it for no task, or
   * whatever runs there where `now` (the person said to update anyway): busy until it says how that went, or restarts.
   * The update counts as started from then: it can't be taken back.
   */
  readonly update: (now?: boolean) => boolean
  /**
   * Stops the run it holds, where the workspace holds it no longer: confirmed stopped, the slot frees; unconfirmed, the stream
   * ends and the run stays outstanding, for the worker to reconcile when it reconnects. False where it holds none now.
   */
  readonly stopRun: () => boolean
  /** Asks its worker whether it can fetch a repository from its code host (version 2): it answers on this stream. */
  readonly checkRepository: (url: string, header?: string) => Promise<RepositoryAccess>
  /**
   * Tells its worker which task folders of `projectIds` to keep, the rest let go: those it let go, and how each teardown it
   * ran first went, as it answers on this stream.
   */
  readonly keepFolders: (projectIds: ReadonlyArray<string>, folders: ReadonlyArray<WorkerTaskFolder>) => Promise<WorkerLetGo>
}

/** What a worker's connection said of it: as its latest hello there said it, who is signed in and its check as its heartbeats do. */
type Said = Pick<
  AvailableAgentWorker,
  | 'signedIn'
  | 'release'
  | 'anyProject'
  | 'readiness'
  | 'updatesOnRequest'
  | 'takesNamedRelease'
  | 'behind'
  | 'runsServers'
  | 'serverPrograms'
>

/**
 * A worker's connection to its workspace, as its streams name it: one heartbeat, on whichever of them waits for work, keeps
 * all of them, and once it goes quiet they all end. Its runs don't: they are its worker's, taken up again as it connects
 * again. A worker of version 1 has one a stream.
 */
interface Connection {
  readonly workerId: string
  readonly id: string
  /** How long it goes without a heartbeat before its streams end. */
  readonly quietMs: number
  /** How each of its streams ends. */
  readonly streams: Set<(error: Error) => void>
  quiet?: NodeJS.Timeout
  said: Said
  capacity: WorkerCapacity | undefined
  /** An older worker's account is held by a run of its own. */
  accountReserved: boolean
  sampledAt: number
}

interface PendingSnapshot {
  readonly result: Deferred<WorkerPatch>
  timer: NodeJS.Timeout
  readonly baseHead: string
  readonly baseTree: string
  readonly folderId: string
  readonly captureIndex: boolean
  /** It named commits it holds: the worker sends none where the workspace holds its head already. */
  readonly holds: boolean
  /** Its patch, commits and, where asked, staged patch, as parts 0, 1 and 2, each received into a file of its own. */
  transfer?: {
    readonly tree: string
    readonly head: string
    readonly indexTree?: string
    readonly fromHead: boolean
    readonly parts: ReceivingParts
    finishing?: true
  }
}

interface Run {
  readonly id: string
  readonly output: PassThrough
  readonly ready: Deferred<WorkerAgentProcess>
  readonly exit: Deferred<AgentRunExit>
  readonly starting: NodeJS.Timeout
  readonly cleanup: () => void
  readonly toolPort: number | undefined
  readonly requiresSetup: boolean
  readonly requiresSkills: boolean
  readonly workspaceIndex: boolean
  readonly setupRepositories: ReadonlySet<string>
  readonly repositories: ReadonlySet<string>
  readonly managed: ReturnType<typeof makeManagedCommands>
  readonly files: ReturnType<typeof makeWorkerFiles>
  readonly fileReads: boolean
  readonly fileParts: boolean
  readonly fileWrites: boolean
  /** It lists folders, and reads and writes at a repository set's own folder. */
  readonly folderFiles: boolean
  /** It takes refs the workspace brings into its checkout. */
  readonly refPuts: boolean
  /** Opened as its task's own folder on a worker that keeps them: it may say it was kept, and pushes the task's branch. */
  readonly taskFolder: boolean
  /** Its pushes of the task's branch under way, by id, until the worker says how each went. */
  readonly pushes: Map<string, Deferred<void>>
  /** A kept run taken up on this stream: it is ready once the worker says it resumed it. */
  readonly resumed: boolean
  /** The helpers a worker of version 2 said it took up so far, a frame at a time, before the last of its answer. */
  tookUp?: Array<AgentHelperResumed>
  /** A task's folder its worker keeps through a dropped connection, helpers and all, as the workspace holds it across streams. */
  readonly kept?: KeptRun
  /** What its send carried into the worker's copy of the project's history, once it is ready there. */
  readonly sent?: { readonly projectId: string; readonly commits: ReadonlyArray<string> }
  readonly tunnels: Set<() => void>
  stopping?: NodeJS.Timeout
  snapshot?: PendingSnapshot
  accept?: Deferred<boolean>
  phase: 'starting' | 'running' | 'stopping'
}

const encode = (payload: AgentHomeFrame['payload']): Buffer =>
  Buffer.from(toBinary(AgentHomeFrameSchema, create(AgentHomeFrameSchema, { payload })))
/** What a worker the person removed hears from its workspace, between runs or in place of a hello. */
export const removedFrame = (): Buffer => encode({ case: 'removed', value: create(AgentWorkerRemovedSchema) })

/** A capability for any project the workspace grants: a worker its workspace set up offers its agents so, and the grants decide. */
export const ANY_PROJECT = '*'
const covers = (capability: Pick<AgentWorkerCapability, 'projectId'>, projectId: string): boolean =>
  capability.projectId === projectId || capability.projectId === ANY_PROJECT

/** What a worker offers a run of this placement: its agent's, or, for a folder with no agent of its own, any agent's for the project that opens one. */
const capabilitiesFor = (slot: Pick<Slot, 'capabilities'>, projectId: string, providerId: string): ReadonlyArray<AgentWorkerCapability> =>
  slot.capabilities.filter((item) => covers(item, projectId) && (providerId === '' ? item.folderRuns : item.providerId === providerId))

const supports = (slot: Slot, projectId: string, providerId: string): boolean => capabilitiesFor(slot, projectId, providerId).length > 0

export const MAX_WORKER_REPOSITORIES = 8
/** All of a repository set's sends together, to a worker that doesn't keep history. One that does takes each up to its limit. */
export const MAX_WORKER_SET_BYTES = 2 * MAX_WORKER_BUNDLE_BYTES
export const WORKER_REPOSITORY_FOLDER = /^[a-z0-9][a-z0-9._-]{0,63}$/

const validRepositorySet = (entries: ReadonlyArray<WorkerRepository>, primary: string, keepsHistory: boolean): boolean =>
  entries.length >= 2 &&
  entries.length <= MAX_WORKER_REPOSITORIES &&
  entries.some((entry) => entry.folderId === primary) &&
  new Set(entries.map((entry) => entry.folderId)).size === entries.length &&
  new Set(entries.map((entry) => entry.directory)).size === entries.length &&
  entries.every(
    (entry) =>
      validWorkerProtocolId(entry.folderId, 'ws_') &&
      WORKER_REPOSITORY_FOLDER.test(entry.directory) &&
      validCheckout(entry.checkout, sendLimitOf(keepsHistory)),
  ) &&
  (keepsHistory || entries.reduce((sum, entry) => sum + entry.checkout.size, 0) <= MAX_WORKER_SET_BYTES)

const validPath = (path: string): boolean =>
  path.startsWith('/') &&
  path.length <= 1_024 &&
  // eslint-disable-next-line no-control-regex -- Reject control characters in paths reported by a peer.
  !/[\x00-\x1f\x7f]/u.test(path) &&
  path
    .slice(1)
    .split('/')
    .every((part) => part !== '' && part !== '.' && part !== '..')

const validOutcome = (exit: AgentRunExit): boolean =>
  exit.workerBusy
    ? exit.outcome === AgentRunOutcome.START_FAILED && exit.exitCode === undefined
    : exit.outcome === AgentRunOutcome.EXITED
      ? exit.exitCode !== undefined && exit.exitCode <= 255
      : exit.exitCode === undefined &&
        (exit.outcome === AgentRunOutcome.STOPPED ||
          exit.outcome === AgentRunOutcome.START_FAILED ||
          exit.outcome === AgentRunOutcome.UNCONFIRMED)

const validSetupResult = (current: Run, result: AgentWorkspaceSetupResult | undefined): boolean => {
  if (result === undefined) return !current.requiresSetup
  if (!current.requiresSetup) return false
  const readable = (one: { exitCode: number; timedOut: boolean; outputTail: Uint8Array }, maximum: number) =>
    one.exitCode <= 255 && one.outputTail.byteLength <= maximum && (!one.timedOut || one.exitCode !== 0)
  if (current.setupRepositories.size === 0) return result.repositories.length === 0 && readable(result, MAX_AGENT_CHUNK)
  return (
    result.exitCode === 0 &&
    !result.timedOut &&
    result.outputTail.byteLength === 0 &&
    result.repositories.length === current.setupRepositories.size &&
    new Set(result.repositories.map(({ workspaceId }) => workspaceId)).size === result.repositories.length &&
    result.repositories.every((report) => current.setupRepositories.has(report.workspaceId) && readable(report, 192))
  )
}

export type AgentWorkerConnection = 'connected' | 'disconnected'

/** A start a worker refused only because another run holds it: one to wait for, not a failure. */
export const workerBusyError = (message: string): Error => Object.assign(new Error(message), { workerBusy: true as const })
export const isWorkerBusy = (error: unknown): boolean =>
  error instanceof Error && (error as Error & { readonly workerBusy?: boolean }).workerBusy === true

/** A worker's streams first opened or all closed, by the worker: what the workspace keeps of when each was last connected. */
export type AgentWorkerConnectionChanged = (outcome: AgentWorkerConnection, workerId: string) => void

/** The workspace routes by a verified certificate and the worker's operator-granted project and provider. */
export const makeAgentWorkerPool = (
  ledger: AgentRunLedger,
  connectionChanged?: AgentWorkerConnectionChanged,
  /**
   * A workspace that takes up the runs its workers kept (`keepRuns`): it reconciles nothing a worker may still be at until what
   * takes them up is given, as it starts.
   */
  options: {
    readonly takesKeptRuns?: boolean
    /** The protocol version it speaks: its own, but in a test of a workspace a version ahead of its workers. */
    readonly version?: number
    /**
     * The release it brings its workers to, its own (0.3.5): named to each that connects on another, which updates to it
     * before its next task. None names none, as a workspace before this did.
     */
    readonly release?: string
  } = {},
) => {
  const protocol = options.version ?? WORKER_PROTOCOL_VERSION
  /**
   * The workers it refused for the protocol they speak, by which of the two to update, as each one's last hello said: the
   * worker, too far behind; or the workspace, which a worker is ahead of. A hello it takes forgets it.
   */
  const refused = new Map<string, 'worker' | 'workspace'>()
  /** Each worker's streams: one, on an older release; side by side, one waiting beside each at work. */
  const slots = new Map<string, Set<Slot>>()
  let wantedAgents: ReadonlyArray<string> = []
  /** The programs the workspace's MCP servers start, the latest asked for first, for the workers that run them to have. */
  let wantedPrograms: ReadonlyArray<string> = []
  /** The workspace's names for its workers at Althar's relay, in order, which each heartbeat's reply tells them. */
  let namesAtRelay: ReadonlyArray<string> = []
  /** Where its workers may reach the workspace now, best first, which each heartbeat's reply tells them too; read at most twice a minute. */
  let addressesNow: () => ReadonlyArray<string> = () => []
  let addressesRead: { readonly at: number; readonly addresses: ReadonlyArray<string> } | undefined
  const homeAddresses = (): ReadonlyArray<string> => {
    if (addressesRead === undefined || performance.now() - addressesRead.at > ADDRESSES_READ_FOR_MS) {
      let addresses: ReadonlyArray<string> = []
      try {
        addresses = [...new Set(addressesNow().filter((one) => HOME_ADDRESS.test(one)))].slice(0, MAX_HOME_ADDRESSES)
      } catch {
        // Its networks unread this time: none said, and a worker keeps those it has.
      }
      addressesRead = { at: performance.now(), addresses }
    }
    return addressesRead.addresses
  }
  const streamsOf = (workerId: string): ReadonlyArray<Slot> => [...(slots.get(workerId) ?? [])]
  /** The stream that said last what its worker is: each says the same, the latest most recently. */
  const latest = (workerId: string): Slot | undefined => streamsOf(workerId).at(-1)
  const holdingAny = (workerId: string) => streamsOf(workerId).some((one) => one.holding() !== undefined)
  /** Workers told to update and not yet said how that went: nothing starts on any of their streams meanwhile. */
  const updating = new Set<string>()
  /** Starts waiting for a worker's next stream, by worker: told as one says hello. */
  const waiters = new Map<string, Set<() => void>>()
  const wake = (workerId: string) => {
    // Each takes itself out of the set as it is told: a set goes on past what is taken out of it.
    for (const waiter of waiters.get(workerId) ?? []) waiter()
  }
  const busy = (error: unknown): boolean => ledger.busy?.(error) === true
  /** What takes up the runs workers kept going after their streams ended. */
  let kept: AgentKeptRuns | undefined
  /**
   * Tells what takes up kept runs that one was lost, which it records in the ledger, from the listener, timer or promise's
   * handler that finds it so: a busy ledger waits as a frame does, then each second, and nothing is thrown.
   */
  const lose = (workerId: string, runId: string): void => recordWhenFree(() => kept?.lost(workerId, runId), busy)
  /**
   * The commits each worker took into its copy of each project's history since its streams last said so: a stream that
   * waits beside one at work said its history before that one's send, so the next send leaves out what that one sent too.
   */
  const sentTo = new Map<string, Map<string, ReadonlyArray<string>>>()
  const MAX_SENT_KNOWN = 16
  const noteSent = (workerId: string, projectId: string, commits: ReadonlyArray<string>) => {
    const byProject = sentTo.get(workerId) ?? new Map<string, ReadonlyArray<string>>()
    byProject.set(projectId, [...new Set([...commits, ...(byProject.get(projectId) ?? [])])].slice(0, MAX_SENT_KNOWN))
    sentTo.set(workerId, byProject)
  }
  /** The runs each worker kept going, as its latest stream said them, and whether it keeps more than it said. */
  const keptBy = new Map<string, ReadonlySet<string>>()
  /**
   * Task folders kept through a dropped connection, helpers and all, by run: what the workspace was given of each lasts while a
   * worker's next stream takes it up again (`reattach`), and it is lost once one comes back without it.
   */
  const keptRuns = new Map<string, KeptRun>()
  const loseKeptRun = (keptRun: KeptRun, error: Error) => {
    if (keptRuns.get(keptRun.assignment.runId) === keptRun) keptRuns.delete(keptRun.assignment.runId)
    settleKeptRun(keptRun, { error })
  }
  /** Stops a kept run on the stream that has it; with none, it ends here, and its worker stops it as its next stream says it kept it. */
  const stopKept = (keptRun: KeptRun): Promise<AgentRunExit> => {
    const process = keptRun.process
    if (process !== undefined) return process.stop()
    loseKeptRun(keptRun, new Error(AWAY))
    return keptRun.exit.promise
  }
  const keepsMore = new Set<string>()
  /**
   * Runs a worker of version 2 was asked to take up and no longer holds, as after it restarted, though it keeps their
   * folder, so their end isn't confirmed: reconciled on its next stream, what their folder holds brought back first.
   */
  const unheld = new Set<string>()
  /**
   * Gives what a worker may still be at, and no stream of it holds, to its streams waiting for work: a run it kept going
   * and the workspace wants, taken up; any other, reconciled. One it kept waits while nothing here takes kept runs yet.
   */
  const offerOwed = (workerId: string) => {
    const streams = streamsOf(workerId)
    const theirs = new Set(streams.map((one) => one.holding()))
    const keptThere = keptBy.get(workerId) ?? new Set()
    if (kept === undefined && options.takesKeptRuns === true) return
    for (const owed of ledger.outstanding(workerId)) {
      if (theirs.has(owed.runId)) continue
      const waiting = streams.find((one) => one.idle())
      if (waiting === undefined) return
      if (unheld.delete(owed.runId)) {
        waiting.reconcile(owed, kept?.bringBack?.(workerId, owed.runId))
        theirs.add(owed.runId)
        continue
      }
      // From version 2 a worker's runs are its own, and its hello names those it kept as it said it: one its stream let go
      // of just after isn't named, and may be kept all the same. Each is asked for as one named is, and the worker says
      // whether it has it, taking it up or saying how it ended (apps/worker's resume_run); only an older worker's hello is
      // the last word on what it kept.
      const asked = keptThere.has(owed.runId) || waiting.version >= 2
      // One the workspace kept through its last stream ending, its helpers with it: taken up again as it was, where the worker
      // still keeps it; lost where it came back without it.
      const held = keptRuns.get(owed.runId)
      if (held !== undefined && held.workerId === workerId && held.process === undefined) {
        if (asked) {
          waiting.reattach(held)
          theirs.add(owed.runId)
          continue
        }
        if (keepsMore.has(workerId)) continue
        loseKeptRun(held, new Error(KEPT_RUN_GONE))
        const bringing = kept?.bringBack?.(workerId, owed.runId)
        lose(workerId, owed.runId)
        waiting.reconcile(owed, bringing)
        theirs.add(owed.runId)
        continue
      }
      let losing = false
      // With nothing here to take it up, one not named is reconciled.
      if (keptThere.has(owed.runId) || (asked && kept !== undefined)) {
        if (kept === undefined) continue
        const wanted = kept.wants(workerId, owed)
        if (wanted === 'wait') continue
        if (wanted !== undefined) {
          waiting.takeUp(owed, wanted)
          theirs.add(owed.runId)
          continue
        }
      } else {
        // It keeps more than it named: one it didn't may be kept, for a later hello to name.
        if (keepsMore.has(workerId)) continue
        // Not before the workspace can say what its copy lacks of it, where it kept anything of it: then said, as it stops.
        if (kept?.wants(workerId, owed) === 'wait') continue
        losing = true
      }
      // What its folder there holds since the workspace's last checkpoint comes back before it goes, where the workspace kept that.
      const bringing = kept?.bringBack?.(workerId, owed.runId)
      if (losing) lose(workerId, owed.runId)
      waiting.reconcile(owed, bringing)
      theirs.add(owed.runId)
    }
  }
  /**
   * Updates asked for, by worker, outliving its streams (one a run, and the restart an update makes): what it ran when
   * asked, to tell its new release by, and when the update last moved.
   */
  const updates = new Map<string, { update: WorkerUpdate; from: string | undefined; at: number; waits: number; released?: boolean }>()
  /** Moves a worker's update on, keeping what it ran when asked, and how many times it said it waits unless given. */
  const setUpdate = (workerId: string, update: WorkerUpdate, waits?: number): void => {
    const was = updates.get(workerId)
    updates.set(workerId, { update, from: was?.from, at: performance.now(), waits: waits ?? was?.waits ?? 0 })
  }
  /** Asking again one that waits for its own work, by worker. */
  const retries = new Map<string, NodeJS.Timeout>()
  const stopRetry = (workerId: string): void => {
    clearTimeout(retries.get(workerId))
    retries.delete(workerId)
  }
  /** Whether the workspace holds a worker for a task it is readying there (reserved, or preparing): an update waits for it. */
  let held: (workerId: string) => boolean = () => false
  /** Updates the person said to make anyway, by worker: told at once, whatever runs there. */
  const anyway = new Set<string>()
  /**
   * An update asked of a worker connected now, not yet told, or one it said it waits for: it updates before its next task,
   * so no new task starts there until it has updated, failed, or the person took it back.
   */
  const awaitsUpdate = (workerId: string): boolean => {
    const state = updates.get(workerId)?.update.state
    return (state === 'asked' || state === 'waiting') && latest(workerId)?.said.updatesOnRequest === true
  }
  /**
   * Tells a worker asked to update, where it can be told now; else it's told as soon as it can be: its next stream, a
   * stream of it freed, its workspace's hold lifted, or on retry.
   */
  const dispatch = (workerId: string): void => {
    const state = updates.get(workerId)?.update.state
    // The stream carrying an update may close just after its replacement said hello.
    // Ask again on the free stream only once the old one no longer owns the update.
    if (updating.has(workerId) || (state !== 'asked' && state !== 'waiting' && state !== 'started')) return
    // Anyway: on the stream of it that waits for work, whatever runs on its others. A run's stream serves only its run:
    // where none waits, the next that does is told (a worker side by side keeps one waiting).
    if (anyway.has(workerId)) {
      void streamsOf(workerId)
        .find((one) => one.idle())
        ?.update(true)
      return
    }
    if (!holdingAny(workerId))
      streamsOf(workerId)
        .find((one) => one.idle())
        ?.update()
  }
  const previews = makePreviewTunnels(busy)
  const reportConnection = (outcome: AgentWorkerConnection, workerId: string): void => {
    try {
      connectionChanged?.(outcome, workerId)
    } catch {
      // Reporting must never interrupt worker execution or cleanup.
    }
  }
  /**
   * Workers whose last stream ended, each until it is said gone: one whose next stream says hello within the grace
   * (`workerLeaving`) never was, as when its connection dropped and it connected again at once. Only a worker with no
   * stream for longer than that left.
   */
  const leaving = new Map<string, NodeJS.Timeout>()
  const lastStreamEnded = (workerId: string): void => {
    clearTimeout(leaving.get(workerId))
    const timer = setTimeout(() => {
      leaving.delete(workerId)
      if (!slots.has(workerId)) reportConnection('disconnected', workerId)
    }, workerLeaving.graceMs)
    timer.unref()
    leaving.set(workerId, timer)
  }
  /** A worker's first stream said hello: connected, unless it never left, its last stream having ended only a moment ago. */
  /** Its first stream since it was said gone, or ever: whether it connected now, rather than came back within its lease. */
  const firstStreamSaidHello = (workerId: string): boolean => {
    const pending = leaving.get(workerId)
    if (pending === undefined) {
      reportConnection('connected', workerId)
      return true
    }
    clearTimeout(pending)
    leaving.delete(workerId)
    return false
  }
  /** Each worker's latest connection of version 2, by worker: one older than it is over. */
  const connections = new Map<string, Connection>()
  /** A heartbeat on one of its streams, or a hello: the connection is there, for as long again. */
  const heard = (connection: Connection): void => {
    clearTimeout(connection.quiet)
    if (connection.streams.size === 0) return
    connection.quiet = setTimeout(() => {
      for (const end of connection.streams) end(new Error('The worker’s connection went quiet.'))
    }, connection.quietMs)
    connection.quiet.unref()
  }
  /**
   * The connection a stream that said hello is on, its end among its streams': the worker's latest, where the hello names
   * it; a new one, which ends the streams of any older, where it doesn't. A worker of version 1 has one a stream.
   */
  const joinConnection = (workerId: string, id: string, end: (error: Error) => void, said: Said): Connection => {
    const latestOne = id === '' ? undefined : connections.get(workerId)
    const connection: Connection =
      latestOne?.id === id
        ? latestOne
        : {
            workerId,
            id,
            quietMs: id === '' ? OLDER_WORKER_LEASE_MS : CONNECTION_QUIET_MS,
            streams: new Set(),
            said,
            capacity: undefined,
            accountReserved: false,
            sampledAt: 0,
          }
    if (id !== '' && latestOne !== connection) {
      connections.set(workerId, connection)
      // Its worker gave the older up, and its runs there are kept, for this one's hello to name.
      for (const older of latestOne?.streams ?? []) older(new Error('The worker connected again.'))
    }
    connection.said = said
    connection.streams.add(end)
    heard(connection)
    return connection
  }
  const leaveConnection = (connection: Connection, end: (error: Error) => void): void => {
    connection.streams.delete(end)
    if (connection.streams.size > 0) return
    clearTimeout(connection.quiet)
    if (connections.get(connection.workerId) === connection) connections.delete(connection.workerId)
  }

  const connect = (call: ServerDuplexStream<Buffer, Buffer>, workspaceId: string, enrolledWorker: () => string | undefined): void => {
    let slot: Slot | undefined
    /** The connection it is on, once it said hello. */
    let connection: Connection | undefined
    /** The protocol version it speaks, once it said hello: from 2, its runs are its worker's, and outlast it. */
    let speaks = 0
    let reserveBeforeTransfer = false
    let run: Run | undefined
    let recovering: AgentRunAssignment | undefined
    /** What of the run it reconciles comes back on this stream, before its end is recorded. */
    let bringing: ReceivingBrought | undefined
    /** The worker said how the run it reconciles ended: recorded once what it sent has landed. */
    let reconciled = false
    /** The reconcile was sent, once the workspace knew what of the run to ask for. */
    let reconciling = false
    /** A run the worker kept going that this stream takes up: its process goes to `kept` once the worker says so. */
    let resuming: AgentRunAssignment | undefined
    // Asked to update on this stream, and not yet said how it went: no run starts on its worker meanwhile.
    let updatingHere = false
    /** Its worker's checks of repositories asked on this stream, by id, until it answers. */
    const checks = new Map<string, Deferred<RepositoryAccess>>()
    /** Its worker's answers to the task folders it was told to keep on this stream, by id, until it answers. */
    /** Each keep told on this stream, by its id, with the projects it named: what it let go is only ever of them. */
    const keeps = new Map<string, { readonly answer: Deferred<WorkerLetGo>; readonly projectIds: ReadonlySet<string> }>()
    let sideBySide = false
    /** It sends what a reconcile asks of its run's folder: one that doesn't is asked for nothing. */
    let bringsHome = false
    let closed = false
    let sequence = 0
    /**
     * Its frames to send, in order, beyond what gRPC holds for the worker to read (`WRITE_AHEAD`): a burst of the workspace's
     * own, as a folder taken up with all its commands and terminals, waits its turn rather than ends the stream.
     */
    const waiting: Array<{ readonly bytes: Buffer; readonly done: (error?: Error | null) => void }> = []

    const ownsRun = (current: Run): boolean =>
      !closed &&
      run === current &&
      current.phase === 'running' &&
      slot !== undefined &&
      enrolledWorker() === slot.workerId &&
      ledger.permitsRun(slot.workerId, current.id)

    const closeTools = (current: Run): void => {
      for (const invalidate of current.tunnels) invalidate()
      current.tunnels.clear()
    }
    const openTools: Slot['openTools'] = (runId, invalidate) => {
      const current = run
      if (current === undefined || current.id !== runId || !ownsRun(current) || current.toolPort === undefined || current.tunnels.size >= 4)
        return
      current.tunnels.add(invalidate)
      return {
        port: current.toolPort,
        active: () => ownsRun(current),
        release: () => {
          current.tunnels.delete(invalidate)
        },
      }
    }
    const release = (error: Error): void => {
      if (closed) return
      closed = true
      // What waits its turn goes to gRPC now, to go before the stream ends, as all went straight there before: where the
      // stream can still be written.
      for (const frame of waiting.splice(0)) {
        if (call.writable === false) frame.done(error)
        else call.write(frame.bytes, frame.done)
      }
      clearTimeout(unheard)
      for (const check of checks.values()) check.reject(new Error('The worker’s connection ended before its check answered.'))
      checks.clear()
      for (const keep of keeps.values())
        keep.answer.reject(new Error('The worker’s connection ended before it said which task folders it let go.'))
      keeps.clear()
      if (connection !== undefined) leaveConnection(connection, end)
      frames.close()
      if (slot !== undefined && slots.get(slot.workerId)?.has(slot) === true) {
        const streams = slots.get(slot.workerId)
        streams?.delete(slot)
        if (updatingHere) updating.delete(slot.workerId)
        if (streams?.size === 0) {
          slots.delete(slot.workerId)
          lastStreamEnded(slot.workerId)
        }
        // What it held is over: an update asked meanwhile is told on a stream of it waiting for work, where one is, now
        // rather than at its next stream or retry, which may never come.
        const freed = slot.workerId
        queueMicrotask(() => dispatch(freed))
      }
      // What it sent of a run it reconciles, before it said how that ended, stays on the worker.
      void bringing?.end(false).catch(() => undefined)
      // A run it reconciled whose end it didn't record is the worker's still: its other streams, already said hello, are
      // offered it again in a while, as a new one would be.
      if (recovering !== undefined && slot !== undefined) {
        const again = slot.workerId
        setTimeout(() => offerOwed(again), RECONCILE_AGAIN_MS).unref()
      }
      const keptRun = run?.kept
      if (resuming !== undefined && slot !== undefined && run?.resumed === true && run.phase === 'starting' && keptRun?.given === undefined)
        lose(slot.workerId, resuming.runId)
      // Kept by its worker, its helpers at work in it: held here for the worker's next stream to take up again, nothing of
      // it ended but what was of this stream. One stopping, or not yet the workspace's, ends as any run does.
      if (run !== undefined && keptRun !== undefined && keptRun.given !== undefined && run.phase !== 'stopping') {
        clearTimeout(run.starting)
        run.cleanup()
        closeTools(run)
        run.files.close(error)
        run.managed.detach(error)
        interruptSnapshot(run, error)
        if (keptRun.given.output !== run.output) run.output.destroy()
        delete keptRun.process
        return
      }
      if (keptRun !== undefined && keptRun.given !== undefined) loseKeptRun(keptRun, error)
      if (run !== undefined) {
        clearTimeout(run.starting)
        clearTimeout(run.stopping)
        run.cleanup()
        closeTools(run)
        run.ready.reject(error)
        run.managed.close(error)
        run.files.close(error)
        interruptSnapshot(run, error)
        run.output.destroy(error)
        run.exit.reject(error)
      }
    }
    const fail = (code: status, message: string): void => {
      if (closed) return
      release(new Error(message))
      call.emit('error', Object.assign(new Error(message), { code }))
    }
    const lost = (): void => release(new Error('The worker connection closed before it confirmed the agent had stopped.'))
    /** Ends this stream as its connection does: gone quiet, or given up for a newer one. */
    const end = (error: Error): void => fail(status.UNAVAILABLE, error.message)
    /** Its hello, which comes first, in time. */
    const unheard = setTimeout(() => fail(status.DEADLINE_EXCEEDED, 'The worker did not say hello in time.'), 5_000)
    unheard.unref()
    /** Hands gRPC the frames waiting, in order, while it holds fewer than `WRITE_AHEAD` the worker hasn't read. */
    const flush = (): void => {
      while (!closed && waiting.length > 0 && call.writableLength < WRITE_AHEAD) {
        const next = waiting.shift()!
        call.write(next.bytes, (error?: Error | null) => {
          next.done(error)
          flush()
        })
      }
    }
    /** Sends a frame after those before it, once the worker has read enough of them; settled once gRPC has it. */
    const send = (payload: AgentHomeFrame['payload']): Promise<void> =>
      new Promise((resolve, reject) => {
        if (closed) return reject(new Error('The worker connection is closed.'))
        if (waiting.length >= MOST_WAITING) {
          fail(status.RESOURCE_EXHAUSTED, NOT_READING)
          return reject(new Error(NOT_READING))
        }
        waiting.push({ bytes: encode(payload), done: (error) => (error ? reject(error) : resolve()) })
        flush()
      })
    const sendControl = (payload: AgentHomeFrame['payload']): void => {
      void send(payload).catch(() => fail(status.UNAVAILABLE, 'Could not send an agent frame to the worker.'))
    }
    const stage = async (current: Run, checkout: WorkerCheckout, signal: AbortSignal): Promise<void> => {
      let bytes = 0
      for await (const chunk of checkout.contents(signal)) {
        for (let offset = 0; offset < chunk.byteLength; offset += MAX_AGENT_CHUNK) {
          if (run !== current || current.phase !== 'starting' || signal.aborted) return
          const data = chunk.subarray(offset, offset + MAX_AGENT_CHUNK)
          bytes += data.byteLength
          if (bytes > checkout.size) throw new Error('The prepared folder exceeded its declared size.')
          await send({ case: 'checkout', value: create(AgentRunBytesSchema, { runId: current.id, data }) })
        }
      }
      if (!signal.aborted && bytes !== checkout.size) throw new Error('The prepared folder ended early.')
    }
    const interruptSnapshot = (current: Run, error: Error): void => {
      const pending = current.snapshot
      if (pending === undefined) return
      delete current.snapshot
      clearTimeout(pending.timer)
      pending.transfer?.parts.discard()
      pending.result.reject(error)
    }
    const readPatch = (
      current: Run,
      baseTree: string,
      baseHead: string,
      folderId = '',
      captureIndex = false,
      holding?: ReadonlyArray<string>,
    ): Promise<WorkerPatch> => {
      if (!ownsRun(current) || current.snapshot !== undefined || !objectId.test(baseTree) || !objectId.test(baseHead))
        return Promise.reject(new Error('The worker cannot check that folder now.'))
      const leasedHelper = current.managed.ownsCheckout(folderId)
      if (!leasedHelper && (current.repositories.size === 0 ? folderId !== '' : !current.repositories.has(folderId)))
        return Promise.reject(new Error('This run does not own that repository.'))
      const result = deferred<WorkerPatch>()
      const timer = setTimeout(() => fail(status.DEADLINE_EXCEEDED, 'The worker did not return its folder changes.'), SNAPSHOT_TIMEOUT_MS)
      timer.unref()
      const holds = heldFor(holding, baseHead)
      current.snapshot = { result, timer, baseHead, baseTree, folderId, captureIndex, holds: holds.length > 0 }
      sendControl({
        case: 'snapshot',
        value: create(AgentSnapshotRequestSchema, {
          runId: current.id,
          baseTree,
          baseHead,
          workspaceId: folderId,
          captureIndex,
          holds,
          patchFromHead: true,
        }),
      })
      return result.promise
    }
    const finishSnapshot = (current: Run, pending: PendingSnapshot): void => {
      const transfer = pending.transfer
      if (transfer === undefined || transfer.finishing === true || !transfer.parts.complete()) return
      transfer.finishing = true
      void transfer.parts.finish().then(
        ([patch = new Uint8Array(), commits = new Uint8Array(), index]) => {
          if (current.snapshot !== pending) return transfer.parts.discard()
          clearTimeout(pending.timer)
          delete current.snapshot
          pending.result.resolve({
            tree: transfer.tree,
            head: transfer.head,
            patch,
            commits,
            ...(transfer.fromHead ? { fromHead: true } : {}),
            ...(transfer.indexTree === undefined || index === undefined ? {} : { index: { tree: transfer.indexTree, patch: index } }),
            release: transfer.parts.discard,
          })
        },
        (error: unknown) => {
          if (current.snapshot !== pending) return transfer.parts.discard()
          const digest = error instanceof Error && error.message.includes('digest')
          if (digest) return fail(status.INVALID_ARGUMENT, 'The worker returned the wrong folder transfer digest.')
          interruptSnapshot(current, error instanceof Error ? error : new Error('The workspace couldn’t keep the worker’s changes.'))
        },
      )
    }
    const start: Slot['start'] = (placement, { checkout, repositories, signal, toolPort, setup, skills, keep, taskFolder, teardown }) => {
      if (closed || run !== undefined || recovering !== undefined || resuming !== undefined)
        return Promise.reject(workerBusyError('The worker is already running an agent.'))
      // Told to update, it runs nothing until it says how that went: the task waits for it, as for a busy worker.
      if (slot !== undefined && updating.has(slot.workerId))
        return Promise.reject(workerBusyError('The worker is updating. Its task starts once that’s done.'))
      // A returning task can need a fresh stream while another task keeps the update pending.
      // Decide from the ledger before beginning this run, so a first start cannot admit itself.
      if (slot !== undefined && awaitsUpdate(slot.workerId) && !(slot.sideBySide && ledger.ranHere?.(slot.workerId, placement.folderId)))
        return Promise.reject(workerBusyError('The worker updates before its next task. Its task starts once that’s done.'))
      if (signal?.aborted === true) return Promise.reject(new Error('The agent start was cancelled.'))
      const group = setup !== undefined && 'repositories' in setup ? setup.repositories : undefined
      if (
        group !== undefined &&
        (group.length === 0 ||
          group.some((entry) => !repositories?.some((one) => one.folderId === entry.folderId)) ||
          new Set(group.map((entry) => entry.folderId)).size !== group.length)
      )
        return Promise.reject(new Error('The worker setup does not match its task repositories.'))
      const undoing = teardown !== undefined && 'repositories' in teardown ? teardown.repositories : undefined
      if (
        undoing !== undefined &&
        (undoing.some((entry) => !repositories?.some((one) => one.folderId === entry.folderId)) ||
          new Set(undoing.map((entry) => entry.folderId)).size !== undoing.length)
      )
        return Promise.reject(new Error('The worker teardown does not match its task repositories.'))
      const plan =
        setup === undefined
          ? undefined
          : toBinary(
              AgentWorkspaceSetupSchema,
              create(
                AgentWorkspaceSetupSchema,
                'repositories' in setup
                  ? {
                      // Each repository's folder, as the message names it: its `workspaceId`.
                      repositories: setup.repositories.map(({ folderId, ...one }) => ({
                        ...one,
                        workspaceId: folderId,
                        commands: [...one.commands],
                      })),
                      tools: [...(setup.tools ?? [])],
                    }
                  : { directory: setup.directory, commands: [...setup.commands], tools: [...(setup.tools ?? [])] },
              ),
            )
      if (plan !== undefined && (plan.byteLength === 0 || plan.byteLength > MAX_SETUP_BYTES))
        return Promise.reject(new Error('The project setup is too large for the worker.'))
      const assets = skills === undefined ? undefined : workerSkillBundle(skills)
      const id = `war_${randomUUID().replaceAll('-', '')}`
      if (slot === undefined) return Promise.reject(new Error('The worker connection is closed.'))
      if (!ledger.begin(slot.workerId, { ...placement, runId: id })) {
        // Its folder's earlier run there not ended yet, as the worker last said, or a command the worker runs alone: the start
        // waits for it as for a busy worker, and goes once it is over, rather than failing on its own predecessor and being
        // tried again into it. Neither, the worker isn't the project's.
        const earlier = ledger.outstanding(slot.workerId).some((one) => one.folderId === placement.folderId)
        if (earlier) return Promise.reject(workerBusyError('An earlier run of this task there hasn’t ended yet. It starts once that has.'))
        if (ledger.permits(slot.workerId, placement.projectId))
          return Promise.reject(workerBusyError('The worker is running a command of its own. Its task starts once that’s done.'))
        return Promise.reject(new Error('This worker isn’t set up for this project now.'))
      }
      const output = new PassThrough({ highWaterMark: MAX_BUFFERED_BYTES })
      // A disconnect can arrive before a consumer has attached to either result.
      output.on('error', () => undefined)
      const exit = deferred<AgentRunExit>()
      void exit.promise.catch(() => undefined)
      // A large send, such as a project's whole history the first time, has longer to arrive.
      const sending = (checkout?.size ?? 0) + (repositories ?? []).reduce((sum, one) => sum + one.checkout.size, 0)
      const starting = setTimeout(
        () => fail(status.DEADLINE_EXCEEDED, 'The worker did not start the agent in time.'),
        (checkout === undefined && repositories === undefined && assets === undefined
          ? START_TIMEOUT_MS
          : CHECKOUT_TIMEOUT_MS + transferMsOf(sending) + fetchMsOf([checkout, ...(repositories ?? []).map((one) => one.checkout)])) +
          (plan === undefined ? 0 : SETUP_TIMEOUT_MS),
      )
      starting.unref()
      const transfer = new AbortController()
      const accept = reserveBeforeTransfer ? deferred<boolean>() : undefined
      const abort = (): void => {
        if (run?.id !== id) return
        run.ready.reject(new Error('The agent start was cancelled.'))
        void stop(run).catch(() => undefined)
      }
      const cleanup = (): void => {
        signal?.removeEventListener('abort', abort)
        transfer.abort()
        accept?.resolve(false)
      }
      const capability = capabilitiesFor(slot, placement.projectId, placement.providerId)[0]
      // A folder kept through a dropped connection, helpers and all, where its worker keeps them: every run of a worker of
      // version 2, its commands and terminals too.
      const keptRun =
        speaks >= 2 || (keep === true && capability?.keptHelpers === true)
          ? makeKeptRun(
              slot.workerId,
              { ...placement, runId: id },
              toolPort,
              (repositories ?? []).map((one) => one.folderId),
            )
          : undefined
      // Its task's own folder where the worker keeps them: an older one makes a folder for the run, as before.
      const asFolder = taskFolder === true && slot.keepsFolders
      const current = newRun(id, capability, {
        starting,
        output,
        exit,
        cleanup,
        toolPort,
        taskFolder: asFolder,
        ...(keptRun === undefined ? {} : { kept: keptRun }),
        requiresSetup: plan !== undefined,
        requiresSkills: assets !== undefined,
        setupRepositories: new Set(group?.map((entry) => entry.folderId)),
        repositories: new Set(repositories?.map((entry) => entry.folderId)),
        resumed: false,
        sent: {
          projectId: placement.projectId,
          commits: [checkout, ...(repositories ?? []).map((one) => one.checkout)].flatMap((sent) =>
            sent === undefined ? [] : [sent.head, ...(sent.basis === undefined ? [] : [sent.basis])],
          ),
        },
        ...(accept === undefined ? {} : { accept }),
      })
      run = current
      signal?.addEventListener('abort', abort, { once: true })
      const source = checkout === undefined ? undefined : sourceOf(checkout)
      const entries = repositories?.map((one) => ({
        workspaceId: one.folderId,
        directory: one.directory,
        source: sourceOf(one.checkout),
      }))
      void send({
        case: 'start',
        value: create(AgentRunStartSchema, {
          projectId: placement.projectId,
          providerId: placement.providerId,
          workspaceId: placement.folderId,
          runId: id,
          tools: toolPort !== undefined,
          ...(keep === true ? { keep: true } : {}),
          ...(asFolder ? { taskFolder: true } : {}),
          // Its teardown goes with its task's folder, to a worker that keeps one to run as the folder goes.
          ...(asFolder && slot.tearsDown && teardown !== undefined ? { teardown: teardownOf(teardown) } : {}),
          ...(source === undefined ? {} : { source }),
          ...(entries === undefined ? {} : { repositories: entries }),
          ...(plan === undefined ? {} : { setup: { size: plan.byteLength, sha256: createHash('sha256').update(plan).digest() } }),
          ...(assets === undefined ? {} : { skills: { size: assets.byteLength, sha256: createHash('sha256').update(assets).digest() } }),
        }),
      })
        .then(async () => {
          if (accept !== undefined && !(await accept.promise)) return
          for (const [kind, descriptor] of [
            ['setupChunk', plan],
            ['skillsChunk', assets],
          ] as const) {
            if (descriptor === undefined) continue
            for (let offset = 0; offset < descriptor.byteLength; offset += MAX_AGENT_CHUNK) {
              if (run !== current || current.phase !== 'starting' || transfer.signal.aborted) return
              const data = descriptor.subarray(offset, offset + MAX_AGENT_CHUNK)
              await send({ case: kind, value: create(AgentRunBytesSchema, { runId: current.id, data }) })
            }
          }
          if (checkout !== undefined) await stage(current, checkout, transfer.signal)
          for (const one of repositories ?? []) await stage(current, one.checkout, transfer.signal)
        })
        .catch(() => {
          if (!transfer.signal.aborted) fail(status.UNAVAILABLE, 'Could not send the project folder to the worker.')
        })
      return current.ready.promise
    }
    /** A run of this stream, its commands, files and tools as its worker's release offers them for its project. */
    const newRun = (
      id: string,
      capability: AgentWorkerCapability | undefined,
      given: Pick<
        Run,
        | 'starting'
        | 'output'
        | 'exit'
        | 'cleanup'
        | 'toolPort'
        | 'requiresSetup'
        | 'requiresSkills'
        | 'setupRepositories'
        | 'repositories'
        | 'resumed'
        | 'accept'
        | 'sent'
        | 'kept'
        | 'taskFolder'
      >,
    ): Run => {
      if (slot === undefined) throw new Error('The worker stream has no hello yet.')
      const workerId = slot.workerId
      const projectOf = capability?.projectId
      const managed = makeManagedCommands(
        id,
        capability?.managedCommands === true,
        () => run?.id === id && ownsRun(run),
        send,
        (message, cause) => (busy(cause) ? fail(status.UNAVAILABLE, LEDGER_BUSY) : fail(status.INVALID_ARGUMENT, message)),
        (providerId, withSkills, withCheckout) => {
          const cap = slot?.capabilities.find(
            (each) => projectOf !== undefined && covers(each, projectOf) && each.providerId === providerId,
          )
          if (cap === undefined) return 'agent'
          // What it lacks is what a newer worker reports it can do.
          return cap.helperAgents && (!withSkills || cap.helperSkillFiles) && (!withCheckout || cap.helperCheckouts) ? undefined : 'update'
        },
        capability?.managedPreview === true
          ? {
              open: (commandId, port, active, signal) =>
                previews.open(
                  workerId,
                  commandId,
                  active,
                  (tunnelId) => {
                    sendControl({
                      case: 'previewOpen',
                      value: create(AgentPreviewOpenSchema, { tunnelId, port, managed: { runId: id, commandId } }),
                    })
                  },
                  signal,
                ),
              close: (commandId) => previews.close(workerId, commandId),
            }
          : undefined,
        sendLimitOf(slot.history.keeps),
        {
          ...(capability?.manyCommands === true
            ? { terminals: capability.terminals }
            : { terminals: capability?.terminals === true, most: OLDER_WORKER_COMMANDS }),
          // From version 2 its commands and terminals are kept through a dropped connection too, as its helpers are.
          ...(speaks >= 2 ? { keepsAll: true } : {}),
        },
        busy,
        given.kept?.helpers,
      )
      const files = makeWorkerFiles(
        id,
        () => run?.id === id && ownsRun(run),
        sendControl,
        (message) => fail(status.INVALID_ARGUMENT, message),
        send,
      )
      return {
        id,
        ...given,
        ready: deferred<WorkerAgentProcess>(),
        workspaceIndex: capability?.workspaceIndex === true,
        managed,
        files,
        fileReads: capability?.fileReads === true,
        fileParts: capability?.fileParts === true,
        fileWrites: capability?.fileWrites === true,
        folderFiles: capability?.folderFiles === true,
        refPuts: capability?.refPuts === true,
        pushes: new Map(),
        tunnels: new Set(),
        phase: 'starting',
      }
    }
    /** Takes up on this stream a run its worker kept going, as `kept` asked: ready once the worker says it resumed it. */
    const resume = (
      assignment: AgentRunAssignment,
      wanted: { readonly toolPort?: number; readonly repositories?: ReadonlyArray<string> },
    ) => {
      if (slot === undefined) return
      const output = new PassThrough({ highWaterMark: MAX_BUFFERED_BYTES })
      output.on('error', () => undefined)
      const exit = deferred<AgentRunExit>()
      void exit.promise.catch(() => undefined)
      const starting = setTimeout(
        () => fail(status.DEADLINE_EXCEEDED, 'The worker did not take up its kept run in time.'),
        START_TIMEOUT_MS,
      )
      starting.unref()
      const capability = capabilitiesFor(slot, assignment.projectId, assignment.providerId)[0]
      // Held from here on through a dropped connection, helpers and all, where its worker keeps them.
      const keptRun =
        speaks >= 2 || capability?.keptHelpers === true
          ? makeKeptRun(slot.workerId, assignment, wanted.toolPort, wanted.repositories ?? [])
          : undefined
      const current = newRun(assignment.runId, capability, {
        starting,
        output,
        exit,
        cleanup: () => undefined,
        toolPort: wanted.toolPort,
        requiresSetup: false,
        requiresSkills: false,
        setupRepositories: new Set(),
        repositories: new Set(wanted.repositories ?? []),
        resumed: true,
        // Taken up again, it may be its task's own folder: the worker says so where it isn't, as a push there asks.
        taskFolder: slot.keepsFolders,
        ...(keptRun === undefined ? {} : { kept: keptRun }),
      })
      run = current
      const workerId = slot.workerId
      void current.ready.promise.then(
        // One the workspace can't take up, for anything but a busy ledger, is stopped: nothing here holds it.
        (process) =>
          recordWhenFree(
            () => kept?.taken(workerId, assignment, process),
            busy,
            () => void process.stop().catch(() => undefined),
          ),
        () => lose(workerId, assignment.runId),
      )
      sendControl({ case: 'resume', value: create(AgentRunResumeSchema, { runId: assignment.runId }) })
    }
    /**
     * Takes up again on this stream a run the workspace kept through its last stream ending, helpers and all: each helper still
     * at work is named with what the workspace has of what it said, for the worker to say the rest; nothing of it is the
     * runtime's to take up, as what it was given of it lasts. One lost again before the worker says so stays held.
     */
    const reattach = (keptRun: KeptRun) => {
      if (slot === undefined) return
      const output = new PassThrough({ highWaterMark: MAX_BUFFERED_BYTES })
      output.on('error', () => undefined)
      // Its own agent is none: anything it prints is let go.
      output.resume()
      const exit = deferred<AgentRunExit>()
      void exit.promise.catch(() => undefined)
      const starting = setTimeout(
        () => fail(status.DEADLINE_EXCEEDED, 'The worker did not take up its kept run in time.'),
        START_TIMEOUT_MS,
      )
      starting.unref()
      const { assignment } = keptRun
      const current = newRun(assignment.runId, capabilitiesFor(slot, assignment.projectId, assignment.providerId)[0], {
        starting,
        output,
        exit,
        cleanup: () => undefined,
        toolPort: keptRun.toolPort,
        requiresSetup: false,
        requiresSkills: false,
        setupRepositories: new Set(),
        repositories: new Set(keptRun.repositories),
        resumed: true,
        taskFolder: slot.keepsFolders,
        kept: keptRun,
      })
      void current.ready.promise.catch(() => undefined)
      run = current
      resuming = assignment
      const helpers = [...keptRun.helpers.values()]
        .filter((helper) => !helper.settled())
        .map((helper) => create(AgentHelperResumeSchema, { commandId: helper.id, outputReceived: BigInt(helper.received()) }))
      // As many as a frame holds each, the last saying no more follow: a worker of version 2 runs as many as it has room for.
      for (let at = 0; at === 0 || at < helpers.length; at += RESUME_PAGE) {
        const more = at + RESUME_PAGE < helpers.length
        sendControl({
          case: 'resume',
          value: create(AgentRunResumeSchema, { runId: assignment.runId, helpers: helpers.slice(at, at + RESUME_PAGE), more }),
        })
      }
    }
    /** What a run ready on this stream does, as a start or a take-up gives it. */
    const processOf = (current: Run, ready: AgentRunReady): WorkerAgentProcess => {
      const { setup, skillsPath, workspacePath, mcpCommands } = ready
      const hasPort = ready.toolsPort > 0 && ready.toolsPort <= 65_535
      /** A repository of the run's by its folder, or, where it lists and reads its folder, a set's own folder (none). */
      const owns = (folderId: string, root: boolean) =>
        current.repositories.size === 0
          ? folderId === ''
          : current.repositories.has(folderId) || (root && current.folderFiles && folderId === '')
      return {
        runId: current.id,
        copiesStaging: current.workspaceIndex,
        workspacePath,
        ...(hasPort ? { toolPort: ready.toolsPort } : {}),
        ...(setup === undefined ? {} : { setup }),
        ...(ready.kept ? { kept: true } : {}),
        ...(ready.setAside.length === 0
          ? {}
          : {
              setAside: ready.setAside.map(({ workspaceId: folderId, commit, runId }) => ({
                ...(folderId === '' ? {} : { folderId }),
                runId,
                commit,
              })),
            }),
        ...(skillsPath === '' ? {} : { skillsPath }),
        ...(mcpCommands.length === 0 ? {} : { localMcp: mcpCommands.map(({ name, executable }) => ({ name, executable })) }),
        ...(current.taskFolder ? { pushBranch: (push: WorkerBranchPush) => pushBranch(current, push) } : {}),
        startCommand: current.managed.start,
        startHelper: async (requested) => {
          const process = await current.managed.start(requested)
          if (requested.skills === undefined && requested.checkout === undefined) return process
          const folder = workspacePath.slice(0, workspacePath.lastIndexOf('/'))
          const scope = `${current.id}-${requested.id}`
          return {
            ...process,
            ...(requested.skills === undefined ? {} : { skillsPath: `${folder}/.${scope}.skills` }),
            ...(requested.checkout === undefined ? {} : { checkoutPath: `${folder}/${scope}` }),
          }
        },
        output: current.output,
        exit: current.exit.promise,
        write: (chunk) => write(current, chunk),
        stop: () => stop(current),
        ownsRun: () => ownsRun(current),
        ...(current.kept === undefined
          ? {}
          : {
              release: () => {
                if (run !== current || current.phase !== 'running' || closed || slot === undefined) return
                const workerId = slot.workerId
                const pending = updates.get(workerId)
                if (pending !== undefined && awaitsUpdate(workerId)) pending.released = true
                lost()
                call.end()
              },
            }),
        ...(current.fileWrites
          ? {
              writeFile: (path: string, bytes: Uint8Array, folderId = '') => {
                if (!owns(folderId, true)) return Promise.reject(new Error('This run does not own that repository.'))
                return current.files.write(folderId, path, bytes)
              },
            }
          : {}),
        ...(current.fileReads
          ? {
              readFile: (path: string, folderId = '') => {
                if (!owns(folderId, true)) return Promise.reject(new Error('This run does not own that repository.'))
                return current.files.read(folderId, path)
              },
            }
          : {}),
        ...(current.fileReads && current.fileParts
          ? {
              readFilePart: (path: string, offset: number, length: number, folderId = '') => {
                if (!owns(folderId, true)) return Promise.reject(new Error('This run does not own that repository.'))
                return current.files.part(folderId, path, offset, length)
              },
            }
          : {}),
        ...(current.refPuts
          ? {
              bringRefs: (refs: ReadonlyArray<WorkerRef>, bundle: WorkerRefsBundle, folderId = '') => {
                if (!owns(folderId, false)) return Promise.reject(new Error('This run does not own that repository.'))
                return current.files.bring(folderId, refs, bundle)
              },
            }
          : {}),
        ...(current.folderFiles
          ? {
              listFiles: (path: string, folderId = '') => {
                if (!owns(folderId, true)) return Promise.reject(new Error('This run does not own that repository.'))
                return current.files.list(folderId, path)
              },
            }
          : {}),
        startTerminal: (input) => current.managed.terminal(input),
        readPatch: (baseTree, baseHead, folderId, captureIndex, holds) => {
          if (captureIndex && !current.workspaceIndex) return Promise.reject(new Error('Update this worker to copy its staged files.'))
          return readPatch(current, baseTree, baseHead, folderId, captureIndex, holds)
        },
      }
    }
    /** Pushes the task's branch from the run's folder, as its worker answers on this stream. */
    const pushBranch = (current: Run, push: WorkerBranchPush): Promise<void> => {
      const folderId = push.folderId ?? ''
      if (!ownsRun(current) || current.phase !== 'running') return Promise.reject(new Error('The worker agent no longer owns this run.'))
      if (current.repositories.size === 0 ? folderId !== '' : !current.repositories.has(folderId))
        return Promise.reject(new Error('This run does not own that repository.'))
      if (!validRemoteUrl(push.url)) return Promise.reject(new Error('That isn’t an address a worker pushes to.'))
      if (push.header !== undefined && !validRemoteHeader(push.header))
        return Promise.reject(new Error('That isn’t a sign-in a worker’s git sends.'))
      if (!objectId.test(push.commit) || (push.lease !== undefined && push.lease !== '' && !objectId.test(push.lease)))
        return Promise.reject(new Error('That isn’t a commit a worker pushes.'))
      if (!validBranchName(push.branch)) return Promise.reject(new Error('That isn’t a branch a worker pushes to.'))
      const pushId = `wbp_${randomUUID().replaceAll('-', '')}`
      const answer = deferred<void>()
      const timer = setTimeout(() => {
        current.pushes.delete(pushId)
        answer.reject(new Error('The worker didn’t say whether it pushed the task’s branch in time.'))
      }, BRANCH_PUSH_MS)
      timer.unref()
      void answer.promise.then(
        () => clearTimeout(timer),
        () => clearTimeout(timer),
      )
      current.pushes.set(pushId, answer)
      void send({
        case: 'branchPush',
        value: create(AgentBranchPushSchema, {
          runId: current.id,
          pushId,
          workspaceId: folderId,
          url: push.url,
          header: push.header ?? '',
          commit: push.commit,
          branch: push.branch,
          leased: push.lease !== undefined,
          lease: push.lease ?? '',
        }),
      }).catch((error: unknown) => {
        current.pushes.delete(pushId)
        answer.reject(error instanceof Error ? error : new Error('The worker’s connection ended before it pushed.'))
      })
      return answer.promise
    }
    const write = async (current: Run, bytes: Uint8Array): Promise<void> => {
      for (let offset = 0; offset < bytes.byteLength; offset += MAX_AGENT_CHUNK) {
        if (!ownsRun(current)) throw new Error('The worker agent no longer owns this run.')
        const data = bytes.subarray(offset, offset + MAX_AGENT_CHUNK)
        await send({ case: 'input', value: create(AgentRunBytesSchema, { runId: current.id, data }) })
      }
    }
    const stop = (current: Run): Promise<AgentRunExit> => {
      if (run === current && current.phase !== 'stopping') {
        current.phase = 'stopping'
        closeTools(current)
        current.files.close(new Error('The worker folder is stopping.'))
        current.managed.close(new Error('The worker folder is stopping.'))
        for (const push of current.pushes.values()) push.reject(new Error('The worker folder is stopping.'))
        current.pushes.clear()
        current.cleanup()
        clearTimeout(current.starting)
        current.stopping = setTimeout(
          () => fail(status.DEADLINE_EXCEEDED, 'The worker did not confirm that the agent stopped.'),
          STOP_TIMEOUT_MS,
        )
        current.stopping.unref()
        // An unread provider stream may have paused this call. Stop and its
        // confirmation must still get through after the provider is released.
        call.resume()
        sendControl({ case: 'stop', value: create(AgentRunStopSchema, { runId: current.id }) })
      }
      return current.exit.promise
    }

    call.once('cancelled', lost)
    call.once('close', lost)
    call.once('error', lost)
    const receive = (bytes: Buffer): void => {
      if (closed) return
      try {
        const workerId = frames.before(enrolledWorker)
        if (workerId === undefined || (slot !== undefined && slot.workerId !== workerId))
          return fail(status.UNAUTHENTICATED, 'The worker certificate is not enrolled.')
        const { payload } = fromBinary(AgentWorkerFrameSchema, bytes, { readUnknownFields: false })
        if (slot === undefined) {
          if (payload.case !== 'hello' || payload.value.workerId !== workerId)
            return fail(status.PERMISSION_DENIED, 'The worker identity did not match.')
          // Its own version, or one behind, which it serves all the same; further apart, refused, saying which to update.
          const version = workerVersionOf(payload.value.version, payload.value.version, protocol)
          if (version === undefined) {
            const older = olderOf(payload.value.version, protocol)
            refused.set(workerId, older)
            return fail(status.PERMISSION_DENIED, WORKER_VERSION_REFUSED[older])
          }
          refused.delete(workerId)
          speaks = version
          const { capabilities } = payload.value
          const distinct = new Set(capabilities.map(({ projectId, providerId }) => `${projectId}/${providerId}`))
          if (
            !validWorkerProtocolId(workerId, 'wrk_') ||
            capabilities.length === 0 ||
            capabilities.length > MAX_CAPABILITIES ||
            distinct.size !== capabilities.length ||
            capabilities.some(
              ({ projectId, providerId }) =>
                !(validWorkerProtocolId(projectId, 'proj_') || (payload.value.anyProject && projectId === ANY_PROJECT)) ||
                !PROVIDER_ID.test(providerId),
            ) ||
            payload.value.signedIn.length > MAX_CAPABILITIES ||
            payload.value.signedIn.some((providerId) => !PROVIDER_ID.test(providerId)) ||
            payload.value.release.length > 64 ||
            payload.value.histories.length > MAX_WORKER_HISTORIES ||
            new Set(payload.value.histories.map(({ projectId }) => projectId)).size !== payload.value.histories.length ||
            payload.value.histories.some(
              ({ projectId, commits }) =>
                !validWorkerProtocolId(projectId, 'proj_') ||
                commits.length > MAX_WORKER_HISTORY_COMMITS ||
                commits.some((commit) => !objectId.test(commit)),
            ) ||
            payload.value.detachedRuns.length > MAX_KEPT_NAMED ||
            payload.value.detachedRuns.some((runId) => !validWorkerProtocolId(runId, 'war_')) ||
            // From version 2, the connection it is on, which all its streams there name; none before.
            (speaks >= 2 ? !validWorkerProtocolId(payload.value.connectionId, 'wcn_') : payload.value.connectionId !== '')
          )
            return fail(status.INVALID_ARGUMENT, 'The worker sent invalid agent capabilities.')
          sideBySide = payload.value.sideBySide
          bringsHome = payload.value.bringsHome
          const others = streamsOf(workerId)
          // An older release has one stream; one that runs tasks side by side opens one beside each at work.
          if (others.length > 0 && !(sideBySide && others.every((one) => one.sideBySide)))
            return fail(status.ALREADY_EXISTS, 'This worker already has an agent stream.')
          const { journalId } = payload.value
          if (!validWorkerProtocolId(journalId, 'wjn_') || !frames.before(() => ledger.bind(workerId, journalId)))
            return fail(status.PERMISSION_DENIED, 'The worker does not have its enrolled execution journal.')
          const hello = payload.value
          // Its connection's streams end where it is a newer one: their runs are kept there, for this hello to name.
          const on = joinConnection(workerId, hello.connectionId, end, {
            ...(hello.reportsSignIn ? { signedIn: [...new Set(hello.signedIn)] } : {}),
            ...(hello.release === '' ? {} : { release: hello.release }),
            ...(hello.anyProject ? { anyProject: true } : {}),
            ...(hello.readiness === undefined ? {} : { readiness: readinessOf(hello.readiness) }),
            ...(hello.runsMcpServers ? { runsServers: true } : {}),
            ...(hello.runsMcpServers && hello.readiness !== undefined ? { serverPrograms: serverProgramsOf(hello.readiness) } : {}),
            ...(hello.updatesOnRequest ? { updatesOnRequest: true } : {}),
            ...(hello.takesNamedRelease ? { takesNamedRelease: true } : {}),
            ...(speaks < protocol ? { behind: true } : {}),
          })
          connection = on
          clearTimeout(unheard)
          keptBy.set(workerId, new Set(hello.detachedRuns))
          if (hello.moreDetached) keepsMore.add(workerId)
          else keepsMore.delete(workerId)
          on.capacity = capacityOf(hello.capacity)
          on.accountReserved = hello.capacity?.accountReserved ?? false
          on.sampledAt = performance.now()
          reserveBeforeTransfer = hello.reserveBeforeTransfer
          slot = {
            workerId,
            version: speaks,
            fetches: hello.fetchesFromCodeHost,
            keepsFolders: hello.keepsTaskFolders,
            tearsDown: hello.keepsTaskFolders && hello.tearsDown,
            sideBySide,
            get said() {
              return on.said
            },
            capabilities,
            history: {
              keeps: hello.keepsHistory,
              commits: new Map(hello.keepsHistory ? hello.histories.map(({ projectId, commits }) => [projectId, [...commits]]) : []),
            },
            start,
            openTools,
            busy: () =>
              run !== undefined ||
              recovering !== undefined ||
              resuming !== undefined ||
              updating.has(workerId) ||
              (!sideBySide && on.accountReserved && performance.now() - on.sampledAt <= CAPACITY_FRESH_MS),
            idle: () => !closed && run === undefined && recovering === undefined && resuming === undefined && !updating.has(workerId),
            holding: () => run?.id ?? recovering?.runId ?? resuming?.runId,
            capacity: () => (performance.now() - on.sampledAt > CAPACITY_FRESH_MS ? undefined : on.capacity),
            stopRun: () => {
              if (closed || run === undefined) return false
              void stop(run).catch(() => undefined)
              return true
            },
            remove: () => {
              // A run, or one to reconcile, holds its folder: the workspace doesn't remove a worker then.
              if (closed || run !== undefined || recovering !== undefined || resuming !== undefined) return false
              const told = send({ case: 'removed', value: create(AgentWorkerRemovedSchema) })
              release(new Error('The person removed this worker.'))
              void told.then(
                () => call.end(),
                () => undefined,
              )
              return true
            },
            end: (error) => {
              if (closed) return
              release(error)
              call.end()
            },
            reconcile: (owed, home) => {
              recovering = owed
              // Sent once the workspace knows what of the run to ask for, from where its own copy stands; its worker waits meanwhile.
              const ask = (given: BringingBack | undefined) => {
                if (closed || recovering !== owed) {
                  void given?.take({ kind: 'short', why: 'The worker’s connection ended before the task’s last changes there came back.' })
                  return
                }
                const nothing = given === undefined || (given.asked.length === 0 && given.canvases !== true)
                // A worker of a release that sends none, or one whose project no longer grants it the run: asked for nothing,
                // its end recorded as it says it, and the workspace's copy is from its last checkpoint.
                const withheld = !nothing && slot !== undefined && !ledger.permitsRun(slot.workerId, owed.runId)
                if (!nothing && (!bringsHome || withheld))
                  void given.take({ kind: withheld ? 'withdrawn' : 'older' }).catch(() => undefined)
                bringing =
                  nothing || !bringsHome || withheld
                    ? undefined
                    : receiveBrought(owed.runId, given, () => slot !== undefined && ledger.permitsRun(slot.workerId, owed.runId))
                reconciling = true
                sendControl({
                  case: 'reconcile',
                  value: create(AgentRunReconcileSchema, {
                    runId: owed.runId,
                    workspaceId: owed.folderId,
                    projectId: owed.projectId,
                    checkouts: bringing?.checkouts ?? [],
                    ...(bringing?.canvases === undefined ? {} : { canvases: bringing.canvases }),
                  }),
                })
              }
              // Known at once, as where the workspace kept nothing of it: asked at once.
              if (!(home instanceof Promise)) return ask(home)
              void home.then(ask, () =>
                fail(
                  status.UNAVAILABLE,
                  'The workspace couldn’t read what it has of the task’s folder: it asks again as the worker comes back.',
                ),
              )
            },
            takeUp: (owed, wanted) => {
              resuming = owed
              resume(owed, wanted)
            },
            reattach,
            update: (asked = false) => {
              if (closed || slot === undefined || updating.has(slot.workerId) || slot.said.updatesOnRequest !== true) return false
              // Between runs, unless the person said to update anyway, to a worker whose updater can: then whatever runs
              // there stops. An older one's waits for its runs all the same.
              const now = asked && slot.said.takesNamedRelease === true
              if (
                !now &&
                (run !== undefined ||
                  recovering !== undefined ||
                  resuming !== undefined ||
                  holdingAny(slot.workerId) ||
                  held(slot.workerId))
              )
                return false
              updating.add(slot.workerId)
              updatingHere = true
              anyway.delete(slot.workerId)
              stopRetry(slot.workerId)
              // Told now: started, from the workspace's side, and no longer the person's to take back.
              setUpdate(slot.workerId, { state: 'started' })
              sendControl({ case: 'update', value: create(AgentWorkerUpdateSchema, { release: options.release ?? '', anyway: now }) })
              return true
            },
            checkRepository: (url, header) => {
              if (closed) return Promise.reject(new Error('The worker’s connection ended.'))
              if (!hello.fetchesFromCodeHost)
                return Promise.reject(new Error('Update this worker: it fetches from code hosts from its next release.'))
              if (!validRemoteUrl(url)) return Promise.reject(new Error('That isn’t an address a worker fetches from.'))
              if (header !== undefined && !validRemoteHeader(header))
                return Promise.reject(new Error('That isn’t a sign-in a worker’s git sends.'))
              const checkId = `wrc_${randomUUID().replaceAll('-', '')}`
              const answer = deferred<RepositoryAccess>()
              const timer = setTimeout(() => {
                checks.delete(checkId)
                answer.reject(new Error('The worker didn’t say whether it can fetch the repository in time.'))
              }, REPOSITORY_CHECK_MS)
              timer.unref()
              void answer.promise.then(
                () => clearTimeout(timer),
                () => clearTimeout(timer),
              )
              checks.set(checkId, answer)
              sendControl({ case: 'repositoryCheck', value: create(AgentRepositoryCheckSchema, { checkId, url, header: header ?? '' }) })
              return answer.promise
            },
            keepFolders: (projectIds, folders) => {
              if (closed) return Promise.reject(new Error('The worker’s connection ended.'))
              if (!hello.keepsTaskFolders) return Promise.resolve({ dropped: [], torn: [] })
              if (
                projectIds.some((one) => !validWorkerProtocolId(one, 'proj_')) ||
                folders.some((one) => !validWorkerProtocolId(one.projectId, 'proj_') || !validWorkerProtocolId(one.folderId, 'ws_'))
              )
                return Promise.reject(new Error('Those aren’t task folders a worker keeps.'))
              const keepId = `wfk_${randomUUID().replaceAll('-', '')}`
              const answer = deferred<WorkerLetGo>()
              const timer = setTimeout(() => {
                keeps.delete(keepId)
                answer.reject(new Error('The worker didn’t say which task folders it let go in time.'))
              }, FOLDERS_KEEP_MS)
              timer.unref()
              void answer.promise.then(
                () => clearTimeout(timer),
                () => clearTimeout(timer),
              )
              keeps.set(keepId, { answer, projectIds: new Set(projectIds) })
              sendControl({
                case: 'foldersKeep',
                value: create(AgentTaskFoldersKeepSchema, {
                  keepId,
                  projectIds: [...projectIds],
                  folders: folders.map(({ projectId, folderId }) => ({ projectId, workspaceId: folderId })),
                }),
              })
              return answer.promise
            },
          }
          const streams = slots.get(workerId) ?? new Set<Slot>()
          streams.add(slot)
          slots.set(workerId, streams)
          const connected = streams.size === 1 && firstStreamSaidHello(workerId)
          sendControl({
            case: 'hello',
            value: create(AgentHomeHelloSchema, {
              homeId: workspaceId,
              workerId,
              // The version they speak: a worker a version behind hears its own, and talks on.
              version: speaks,
              // A worker of version 1 renews its run's lease with each heartbeat answered on its stream; one of version 2
              // has none, and its runs outlast their streams.
              ...(speaks < 2 ? { leaseMs: OLDER_WORKER_LEASE_MS } : {}),
              reserveBeforeTransfer,
              // What comes back goes through its disk (agentReceived.ts): each part up to the protocol's 4 GiB.
              takesLargeCheckpoints: true,
              // A kept run's helpers are taken up again with it (reattach): its worker keeps them through the stream ending.
              keepsHelpers: true,
              // Its own, where it serves a worker a version behind: an older worker's updater took no release past it.
              homeVersion: protocol,
            }),
          })
          // A worker can replace its waiting stream as soon as it keeps the released folder. If we
          // reattach first, that folder blocks the very update it was released for, even mid-update.
          const asked = updates.get(workerId)
          const updateFirst = asked?.released === true || asked?.update.state === 'started'
          if (!updateFirst) offerOwed(workerId)
          // An update asked for: back on a new release, it's done; otherwise asked again here, where it can be.
          if (
            asked !== undefined &&
            (asked.update.state === 'asked' || asked.update.state === 'started' || asked.update.state === 'waiting')
          ) {
            if (hello.release !== '' && (hello.release === options.release || (asked.from !== undefined && hello.release !== asked.from)))
              setUpdate(workerId, { state: 'done', version: hello.release })
            else if (!hello.updatesOnRequest) setUpdate(workerId, { state: 'failed', message: WORKER_UPDATE_UNSUPPORTED })
            else if (recovering === undefined && resuming === undefined) {
              // Told before and back on the same release: told again here, its updater going on where it was.
              dispatch(workerId)
            }
          }
          if (updateFirst) offerOwed(workerId)
          if (slot.idle()) wake(workerId)
          // Its workspace's own release, named as it connects on another, or comes back from an update on another: it updates
          // to it before its next task. Each new connection names it again. A worker whose updater takes none of its
          // workspace's (0.3.4 and before) is asked all the same, and takes no new task meanwhile, so its updater finds no
          // run holding it: it moves to the newest release, which takes its workspace's, named as it comes back.
          const was = updates.get(workerId)?.update.state
          if (
            options.release !== undefined &&
            options.release !== '' &&
            hello.updatesOnRequest &&
            hello.release !== '' &&
            hello.release !== options.release &&
            (connected || was === 'done') &&
            was !== 'asked' &&
            was !== 'started' &&
            was !== 'waiting'
          ) {
            updates.set(workerId, { update: { state: 'asked' }, from: hello.release, at: performance.now(), waits: 0 })
            if (recovering === undefined && resuming === undefined) dispatch(workerId)
          }
          return
        }
        if (payload.case === 'foldersKept') {
          // Only as an answer to a keep told on this stream, which may run beside a run.
          const { keepId, dropped, torn } = payload.value
          const asked = keeps.get(keepId)
          if (asked === undefined) return fail(status.FAILED_PRECONDITION, 'The worker said which task folders it let go unasked.')
          keeps.delete(keepId)
          const said = tornOf(torn, asked.projectIds)
          if (said === undefined) return fail(status.INVALID_ARGUMENT, 'The worker said how a teardown went that it can’t have run.')
          asked.answer.resolve({ dropped: dropped.map(({ projectId, workspaceId }) => ({ projectId, folderId: workspaceId })), torn: said })
          return
        }
        if (payload.case === 'repositoryChecked') {
          // Only as an answer to a check asked on this stream, which may run beside a run.
          const { checkId, fetches, problem } = payload.value
          const asked = checks.get(checkId)
          if (asked === undefined) return fail(status.FAILED_PRECONDITION, 'The worker answered a repository check that wasn’t asked.')
          checks.delete(checkId)
          const said = problem.trim().slice(0, MAX_CHECK_PROBLEM)
          asked.resolve(fetches ? { fetches: true } : { fetches: false, problem: said === '' ? 'Git didn’t say why.' : said })
          return
        }
        if (payload.case === 'updateState') {
          // Only as an answer to the workspace asking, on this stream.
          if (!updatingHere) return fail(status.FAILED_PRECONDITION, 'The worker said how an update went that wasn’t asked for.')
          const { outcome, version, message } = payload.value
          if (version.length > 64) return fail(status.INVALID_ARGUMENT, 'The worker sent an invalid update version.')
          if (outcome === AgentWorkerUpdateOutcome.STARTED) setUpdate(workerId, { state: 'started' })
          else if (outcome === AgentWorkerUpdateOutcome.CURRENT) {
            updatingHere = false
            updating.delete(workerId)
            setUpdate(workerId, { state: 'current', ...(version === '' ? {} : { version }) })
          } else if (outcome === AgentWorkerUpdateOutcome.WAITING) {
            // Something of its own runs: asked again here before long, sooner the first times, and on any new stream.
            updatingHere = false
            updating.delete(workerId)
            const waits = updates.get(workerId)?.waits ?? 0
            setUpdate(workerId, { state: 'waiting' }, waits + 1)
            stopRetry(workerId)
            const again = setTimeout(
              () => {
                retries.delete(workerId)
                dispatch(workerId)
              },
              Math.min(workerUpdateTiming.retryMaxMs, workerUpdateTiming.retryMs * 2 ** waits),
            )
            again.unref()
            retries.set(workerId, again)
          } else if (outcome === AgentWorkerUpdateOutcome.FAILED) {
            updatingHere = false
            updating.delete(workerId)
            const said = message.trim().slice(0, MAX_UPDATE_MESSAGE)
            setUpdate(workerId, { state: 'failed', message: said === '' ? 'Its updater stopped without saying why.' : said })
          } else return fail(status.INVALID_ARGUMENT, 'The worker sent an invalid update outcome.')
          // The update may have used the only available stream. A kept folder needs no further hello.
          if (!updatingHere) {
            offerOwed(workerId)
            wake(workerId)
          }
          return
        }
        // A project grant can end independently of the worker certificate. Let the same
        // stream confirm stop, while rejecting any further effect from its withdrawn run.
        const ongoing = run
        if (ongoing !== undefined && !frames.before(() => ledger.permitsRun(workerId, ongoing.id))) {
          void stop(ongoing).catch(() => undefined)
          if (payload.case !== 'heartbeat' && payload.case !== 'exit') return
        }
        if (payload.case === 'heartbeat') {
          if (payload.value.sequence !== sequence + 1) return fail(status.INVALID_ARGUMENT, 'The worker heartbeat was out of order.')
          sequence = payload.value.sequence
          // Said once for its connection, every stream of it at work or not.
          const on = connection
          if (on === undefined) return fail(status.FAILED_PRECONDITION, 'The worker stream has no hello yet.')
          if (payload.value.reportsSignIn && payload.value.signedIn.every((providerId) => PROVIDER_ID.test(providerId)))
            on.said = { ...on.said, signedIn: [...new Set(payload.value.signedIn)].slice(0, MAX_CAPABILITIES) }
          if (payload.value.readiness !== undefined)
            on.said = {
              ...on.said,
              readiness: readinessOf(payload.value.readiness),
              ...(on.said.runsServers === true ? { serverPrograms: serverProgramsOf(payload.value.readiness) } : {}),
            }
          if (payload.value.capacity !== undefined) {
            on.capacity = capacityOf(payload.value.capacity)
            on.accountReserved = payload.value.capacity.accountReserved
            on.sampledAt = performance.now()
          }
          heard(on)
          sendControl({
            case: 'heartbeat',
            value: create(AgentWorkerHeartbeatSchema, {
              sequence,
              wantedAgents: slot.said.anyProject === true && run === undefined && !updatingHere ? [...wantedAgents] : [],
              // Only to one that runs them and has its check, one its workspace set up: what it finds of them is what its
              // agents are given.
              wantedServerPrograms:
                slot.said.runsServers === true && slot.said.signedIn !== undefined && run === undefined && !updatingHere
                  ? [...wantedPrograms]
                  : [],
              // On every stream, at work or not: one that loses the workspace's own addresses tries these next.
              relayNames: [...namesAtRelay],
              // And its addresses as they are now: a worker connected at one keeps those the workspace took since (a new
              // network, Tailscale) for when it no longer answers there.
              homeAddresses: [...homeAddresses()],
            }),
          })
          return
        }
        if (recovering !== undefined) {
          // What it asked of the run's folder, as the worker sends it before it says how the run ended.
          if (
            !reconciled &&
            bringing !== undefined &&
            (payload.case === 'snapshot' ||
              payload.case === 'patch' ||
              payload.case === 'commits' ||
              payload.case === 'indexPatch' ||
              payload.case === 'fileListing' ||
              payload.case === 'fileResult' ||
              payload.case === 'fileChunk')
          ) {
            // Its project no longer grants it the run: nothing more of it lands, though its stop is still taken.
            const taken = frames.before(() => ledger.permitsRun(workerId, recovering?.runId ?? ''))
              ? bringing.frame(payload)
              : bringing.withdraw()
            if (taken === 'invalid')
              return fail(status.INVALID_ARGUMENT, 'The worker sent changes of its run the workspace didn’t ask for.')
            if (taken !== undefined) {
              // Its disk is slower than the worker: the worker waits for it.
              call.pause()
              void taken.then(() => {
                if (!closed) call.resume()
              })
            }
            return
          }
          if (
            !reconciling ||
            reconciled ||
            payload.case !== 'exit' ||
            payload.value.runId !== recovering.runId ||
            !validOutcome(payload.value)
          )
            return fail(status.PERMISSION_DENIED, 'The worker has not reconciled its previous agent run.')
          if (payload.value.outcome === AgentRunOutcome.UNCONFIRMED)
            return fail(status.FAILED_PRECONDITION, 'The previous agent run has not stopped.')
          const exit = payload.value
          const recorded = () => {
            recovering = undefined
            lost()
            call.end()
          }
          // Nothing asked of it, or its project no longer grants the worker the run: its stop is recorded, nothing landing.
          if (bringing === undefined || !frames.before(() => ledger.permitsRun(workerId, exit.runId))) {
            bringing?.withdraw()
            if (!frames.before(() => ledger.finish(workerId, exit)))
              return fail(status.FAILED_PRECONDITION, 'The previous agent run is no longer current.')
            return recorded()
          }
          // What came lands first: the worker lets the folder go once the end is recorded, its heartbeats going meanwhile. Where
          // not all of it came, or landed, the end isn't recorded: the stream ends, the folder stays, and it is asked again.
          reconciled = true
          const landing = bringing
          void landing
            .end(true)
            .catch(() => false)
            .then((home) => {
              if (closed) return undefined
              if (!home) {
                fail(status.UNAVAILABLE, BROUGHT_SHORT)
                return undefined
              }
              return askedWhenFree(() => ledger.finish(workerId, exit), busy)
            })
            .then(
              (finished) => {
                if (closed || finished === undefined) return
                if (!finished) return fail(status.FAILED_PRECONDITION, 'The previous agent run is no longer current.')
                recorded()
              },
              () => fail(status.UNAVAILABLE, LEDGER_BUSY),
            )
          return
        }
        const current = run
        if (payload.case === 'filePutResult') {
          if (current === undefined || !current.fileWrites)
            return fail(status.FAILED_PRECONDITION, 'The worker answered a file the workspace didn’t put.')
          // Each answer asks the ledger whether the run still owns its files before it does anything.
          if (current.phase !== 'stopping') frames.before(() => current.files.written(payload))
          return
        }
        if (payload.case === 'branchPushed') {
          const { runId, pushId, pushed, problem } = payload.value
          const asked = current?.id === runId ? current.pushes.get(pushId) : undefined
          if (current === undefined || asked === undefined)
            return fail(status.FAILED_PRECONDITION, 'The worker said how a push went that wasn’t asked for.')
          current.pushes.delete(pushId)
          const said = problem.trim().slice(0, MAX_PUSH_PROBLEM)
          if (pushed) asked.resolve()
          else asked.reject(new Error(said === '' ? 'Git didn’t say why.' : said))
          return
        }
        if (payload.case === 'refsResult') {
          if (current === undefined || !current.refPuts)
            return fail(status.FAILED_PRECONDITION, 'The worker answered refs the workspace didn’t bring.')
          if (current.phase !== 'stopping') frames.before(() => current.files.brought(payload))
          return
        }
        if (payload.case === 'fileListing') {
          if (current === undefined || !current.folderFiles)
            return fail(status.PERMISSION_DENIED, 'There is no active folder for this folder.')
          if (current.phase !== 'stopping') frames.before(() => current.files.listed(payload))
          return
        }
        if (payload.case === 'fileResult' || payload.case === 'fileChunk') {
          if (current === undefined || !current.fileReads) return fail(status.PERMISSION_DENIED, 'There is no active folder for this file.')
          if (current.phase !== 'stopping') frames.before(() => current.files.receive(payload))
          return
        }
        if (
          payload.case === 'managedReady' ||
          payload.case === 'managedOutput' ||
          payload.case === 'managedExit' ||
          payload.case === 'terminalFront'
        ) {
          if (current === undefined) return fail(status.PERMISSION_DENIED, 'There is no active worker folder for this command.')
          // As a file's: whether the run still owns its commands is asked first.
          if (current.phase !== 'stopping') frames.before(() => current.managed.receive(payload))
          return
        }
        if (
          current === undefined ||
          (payload.case !== 'accepted' &&
            payload.case !== 'ready' &&
            payload.case !== 'resumed' &&
            payload.case !== 'output' &&
            payload.case !== 'exit' &&
            payload.case !== 'snapshot' &&
            payload.case !== 'patch' &&
            payload.case !== 'indexPatch' &&
            payload.case !== 'commits') ||
          payload.value.runId !== current.id
        )
          return fail(status.PERMISSION_DENIED, 'This stream does not own that agent run.')
        if (payload.case === 'accepted') {
          if (current.phase === 'stopping') return
          if (current.phase !== 'starting' || current.accept === undefined)
            return fail(status.INVALID_ARGUMENT, 'The worker sent an unexpected run reservation.')
          current.accept.resolve(true)
          delete current.accept
          return
        }
        if (payload.case === 'ready' || payload.case === 'resumed') {
          if ((payload.case === 'resumed') !== current.resumed)
            return fail(status.INVALID_ARGUMENT, 'The worker said it resumed a run it wasn’t asked to take up.')
          // From a worker of version 2, the helpers it took up a frame at a time, the last with the rest of what it says.
          if (payload.value.moreHelpers) {
            const tookUp = (current.tookUp ??= [])
            if (
              payload.case !== 'resumed' ||
              current.kept === undefined ||
              tookUp.length + payload.value.helpers.length > current.kept.helpers.size
            )
              return fail(status.INVALID_ARGUMENT, 'The worker took up helpers it wasn’t asked to.')
            if (current.phase === 'starting') tookUp.push(...payload.value.helpers)
            return
          }
          if (current.phase === 'stopping' && validPath(payload.value.workspacePath)) return
          const hasPort = payload.value.toolsPort > 0 && payload.value.toolsPort <= 65_535
          const { setup, skillsPath, workspacePath, mcpCommands, kept, setAside } = payload.value
          const names = new Set(mcpCommands.map(({ name }) => name))
          const invalidMcp = mcpCommands.some(
            ({ name, executable }) =>
              !MCP_COMMAND_NAME.test(name) ||
              !validPath(executable) ||
              /\p{Cc}/u.test(executable) ||
              executable === workspacePath ||
              executable.startsWith(workspacePath + '/'),
          )
          const expectedSkills = workspacePath.slice(0, workspacePath.lastIndexOf('/')) + `/.${current.id}.skills`
          if (
            current.phase !== 'starting' ||
            current.accept !== undefined ||
            !validPath(workspacePath) ||
            // Its task's folder kept there ran no setup again; only a start that opened it as one may say it was kept.
            (current.resumed
              ? setup !== undefined || kept
              : kept
                ? !current.taskFolder || setup !== undefined
                : !validSetupResult(current, setup)) ||
            // Only a task's own folder, opened as it starts, says what it set aside: by the run that did, each once, at
            // most as many for each of its repositories as the worker says.
            (setAside.length > 0 &&
              (current.resumed ||
                !current.taskFolder ||
                setAside.length > SET_ASIDE_MOST * Math.max(1, current.repositories.size) ||
                new Set(setAside.map(({ workspaceId, runId }) => `${workspaceId} ${runId}`)).size !== setAside.length ||
                setAside.some(
                  ({ workspaceId, commit, runId }) =>
                    !objectId.test(commit) ||
                    !validWorkerProtocolId(runId, 'war_') ||
                    (current.repositories.size === 0 ? workspaceId !== '' : !current.repositories.has(workspaceId)),
                ))) ||
            invalidMcp ||
            names.size > MAX_MCP_COMMANDS ||
            names.size !== mcpCommands.length ||
            (current.requiresSkills ? skillsPath !== expectedSkills : skillsPath !== '') ||
            (current.toolPort === undefined ? payload.value.toolsPort !== 0 : !hasPort)
          )
            return fail(status.INVALID_ARGUMENT, 'The worker sent invalid agent readiness.')
          const keptRun = current.kept
          const named = [...(current.tookUp ?? []), ...payload.value.helpers]
          delete current.tookUp
          if (
            named.length > 0 &&
            (keptRun === undefined ||
              payload.case !== 'resumed' ||
              new Set(named.map(({ commandId }) => commandId)).size !== named.length ||
              named.some(
                ({ commandId, inputReceived }) => !keptRun.helpers.has(commandId) || inputReceived > BigInt(Number.MAX_SAFE_INTEGER),
              ))
          )
            return fail(status.INVALID_ARGUMENT, 'The worker took up helpers it wasn’t asked to.')
          clearTimeout(current.starting)
          current.cleanup()
          current.phase = 'running'
          // Taken into its copy of the history: the next send to it leaves that out, whatever its waiting stream said.
          if (current.sent !== undefined && slot !== undefined) noteSent(slot.workerId, current.sent.projectId, current.sent.commits)
          const process = processOf(current, payload.value)
          if (keptRun === undefined) {
            current.ready.resolve(process)
            return
          }
          // Its helpers taken up go on from here, what they were sent and the worker didn't take sent again; the rest are gone.
          for (const helper of keptRun.helpers.values()) {
            const taken = named.find(({ commandId }) => commandId === helper.id)
            if (taken === undefined || !current.managed.adopt(helper, Number(taken.inputReceived))) {
              keptRun.helpers.delete(helper.id)
              helper.lose(new Error(HELPER_GONE))
            }
          }
          keptRun.process = process
          if (keptRun.given === undefined) {
            keptRun.given = keptProcessOf(keptRun, process, () => stopKept(keptRun))
            keptRuns.set(keptRun.assignment.runId, keptRun)
          }
          current.ready.resolve(keptRun.given)
          return
        }
        if (payload.case === 'output') {
          const { data } = payload.value
          if (current.phase === 'starting' || data.byteLength === 0 || data.byteLength > MAX_AGENT_CHUNK)
            return fail(status.INVALID_ARGUMENT, 'The worker sent invalid agent output.')
          if (current.phase === 'stopping') return
          if (!current.output.write(data)) {
            call.pause()
            current.output.once('drain', () => {
              if (!closed) call.resume()
            })
          }
          return
        }
        if (payload.case === 'snapshot' || payload.case === 'patch' || payload.case === 'commits' || payload.case === 'indexPatch') {
          const pending = current.snapshot
          if (pending === undefined) return fail(status.FAILED_PRECONDITION, 'There is no request for folder changes.')
          if (payload.case === 'snapshot') {
            const { size, sha256, tree, head, commitsSize, commitsSha256, unavailable, index, problem, patchFromHead } = payload.value
            if (pending.transfer !== undefined) return fail(status.INVALID_ARGUMENT, 'The worker already sent its patch metadata.')
            if (payload.value.workspaceId !== pending.folderId)
              return fail(status.INVALID_ARGUMENT, 'The worker returned changes for a different repository.')
            if (unavailable)
              return interruptSnapshot(
                current,
                new Error(
                  SHOWN_PROBLEM.test(problem)
                    ? problem
                    : slot?.history.keeps === true
                      ? 'The worker could not read its folder changes.'
                      : `The worker could not read its folder changes. Where they’re large, update the worker: on its older release it sends back at most ${sendSizeWords(OLDER_WORKER_COMMIT_BYTES)} of new commits and ${sendSizeWords(OLDER_WORKER_PATCH_BYTES)} of other changes at once.`,
                ),
              )
            if (
              !objectId.test(tree) ||
              !objectId.test(head) ||
              sha256.byteLength !== 32 ||
              commitsSha256.byteLength !== 32 ||
              !commitsAgree(head, pending.baseHead, commitsSize, pending.holds) ||
              pending.captureIndex !== (index !== undefined) ||
              (index !== undefined &&
                (!objectId.test(index.tree) ||
                  index.tree.length !== pending.baseTree.length ||
                  index.sha256.byteLength !== 32 ||
                  (index.tree === pending.baseTree) !== (index.size === 0)))
            )
              return fail(status.INVALID_ARGUMENT, 'The worker sent invalid folder transfer metadata.')
            let parts: ReceivingParts
            try {
              parts = receiveParts([
                { size, sha256 },
                { size: commitsSize, sha256: commitsSha256 },
                ...(index === undefined ? [] : [{ size: index.size, sha256: index.sha256 }]),
              ])
            } catch (error) {
              // No room for them here: said so, and the changes stay on the worker.
              return interruptSnapshot(
                current,
                error instanceof Error ? error : new Error('The workspace couldn’t keep the worker’s changes.'),
              )
            }
            pending.transfer = { tree, head, fromHead: patchFromHead, parts, ...(index === undefined ? {} : { indexTree: index.tree }) }
            // Large changes have longer to arrive, at a slow link's pace.
            clearTimeout(pending.timer)
            pending.timer = setTimeout(
              () => fail(status.DEADLINE_EXCEEDED, 'The worker did not return its folder changes.'),
              SNAPSHOT_TIMEOUT_MS + transferMsOf(size + commitsSize + (index?.size ?? 0)),
            )
            pending.timer.unref()
            finishSnapshot(current, pending)
            return
          }
          const at = payload.case === 'patch' ? 0 : payload.case === 'commits' ? 1 : 2
          const { data } = payload.value
          const transfer = pending.transfer
          const written =
            transfer === undefined || data.byteLength > MAX_AGENT_CHUNK || (at === 2 && transfer.indexTree === undefined)
              ? 'invalid'
              : transfer.parts.write(at, data)
          if (written === 'invalid') return fail(status.INVALID_ARGUMENT, 'The worker sent invalid folder transfer bytes.')
          if (written === 'wait' && transfer !== undefined) {
            // Its disk is slower than the worker: the worker waits for it.
            call.pause()
            void transfer.parts.drained(at).then(() => {
              if (!closed) call.resume()
            })
          }
          finishSnapshot(current, pending)
          return
        }
        if (!validOutcome(payload.value)) return fail(status.INVALID_ARGUMENT, 'The worker sent an invalid agent outcome.')
        const exit = payload.value
        // A folder kept through its stream ending, the workspace's process of it given: an end its worker can't confirm is
        // that stream lost, not the run's end. A worker of version 1 says one where its lease ran out while the workspace slept, and
        // keeps the run going all the same: it is held here as for any stream lost, for the worker's next stream to name
        // kept, or come back without. One of version 2 never ends a run for its stream: what it says is the run's end, as
        // when it is asked for one it no longer has.
        if (
          speaks < 2 &&
          exit.outcome === AgentRunOutcome.UNCONFIRMED &&
          current.kept?.given !== undefined &&
          current.phase !== 'stopping'
        ) {
          lost()
          call.end()
          return
        }
        // Asked to take up one it no longer holds, its folder kept: reconciled on its next stream (`unheld`).
        if (speaks >= 2 && exit.outcome === AgentRunOutcome.UNCONFIRMED && current.resumed && current.phase === 'starting')
          unheld.add(exit.runId)
        if (exit.outcome !== AgentRunOutcome.UNCONFIRMED && !frames.before(() => ledger.finish(workerId, exit)))
          return fail(status.FAILED_PRECONDITION, 'The agent run is no longer current.')
        clearTimeout(current.starting)
        clearTimeout(current.stopping)
        current.cleanup()
        current.ready.reject(
          payload.value.workerBusy
            ? workerBusyError('This worker account is busy. Wait for its current task to finish.')
            : new Error(
                // Its own words where it gave them, such as the disk the task's checkout needs there.
                SHOWN_PROBLEM.test(payload.value.problem)
                  ? payload.value.problem
                  : 'The worker could not start the agent. Check the worker log and provider setup.',
              ),
        )
        current.files.close(new Error('The worker folder ended.'))
        current.managed.close(new Error('The worker folder ended.'))
        closeTools(current)
        interruptSnapshot(current, new Error('The agent ended before its changes were received.'))
        current.output.end()
        current.exit.resolve(payload.value)
        const keptRun = current.kept
        if (keptRun !== undefined) {
          if (keptRuns.get(keptRun.assignment.runId) === keptRun) keptRuns.delete(keptRun.assignment.runId)
          settleKeptRun(keptRun, { exit: payload.value })
        }
        run = undefined
        resuming = undefined
        lost()
        call.end()
      } catch (error) {
        if (frames.again(error)) return
        if (busy(error)) return fail(status.UNAVAILABLE, LEDGER_BUSY)
        fail(status.INVALID_ARGUMENT, 'The worker sent an invalid agent frame.')
      }
    }
    // Each frame asks the ledger before it changes anything (`frames.before`), but a hello's look at the runs owed.
    const frames = framesInOrder(receive, () => fail(status.CANCELLED, 'The worker closed its agent stream.'), busy, call)
    call.on('data', frames.push)
    call.once('end', frames.end)
  }

  /** A worker as its streams say it: the latest's words, and whether it can take a task now. */
  const workerOf = (workerId: string) => {
    const streams = streamsOf(workerId)
    const last = streams.at(-1)
    if (last === undefined) return undefined
    const sideBySide = streams.every((one) => one.sideBySide)
    return {
      last,
      sideBySide,
      // Side by side, it takes another whenever it isn't updating; otherwise while its one stream is free. Asked to update,
      // it takes none until it has.
      busy: awaitsUpdate(workerId) || (sideBySide ? updating.has(workerId) : streams.some((one) => one.busy())),
      running: streams.filter((one) => one.holding() !== undefined).length,
    }
  }
  /** A stream of the worker waiting for work: the one there now, or, on a worker that opens one beside each at work, its next. */
  const waitingStream = async (workerId: string, signal?: AbortSignal): Promise<Slot | undefined> => {
    const deadline = performance.now() + NEXT_STREAM_MS
    for (;;) {
      const streams = streamsOf(workerId)
      const free = streams.find((one) => one.idle())
      if (free !== undefined) return free
      // An older release has one stream: its start says it's busy.
      if (streams.length === 0 || !streams.every((one) => one.sideBySide) || updating.has(workerId)) return streams[0]
      const left = deadline - performance.now()
      if (left <= 0 || signal?.aborted === true) return undefined
      await new Promise<void>((resolve) => {
        const waiting = waiters.get(workerId) ?? new Set()
        waiters.set(workerId, waiting)
        const done = () => {
          clearTimeout(timer)
          waiting.delete(done)
          signal?.removeEventListener('abort', done)
          if (waiting.size === 0) waiters.delete(workerId)
          resolve()
        }
        const timer = setTimeout(done, left)
        timer.unref()
        waiting.add(done)
        signal?.addEventListener('abort', done, { once: true })
      })
    }
  }

  return {
    connect,
    connectPreview: previews.connect,
    ...(ledger.ranHere === undefined ? {} : { ranHere: ledger.ranHere }),
    wantAgents: (ids: ReadonlyArray<string>): void => {
      wantedAgents = [...new Set(ids.filter((id) => PROVIDER_ID.test(id)))].slice(0, MAX_CAPABILITIES)
    },
    /**
     * The programs the workspace's MCP servers start (`npx`, `uvx`, `/usr/local/bin/tool`), never their arguments or
     * environment, for the workers that run them to find, or install where a package runner is missing: added to those asked
     * for before, the latest first, as each session's servers are read. A worker that hears none keeps what it found.
     */
    wantServerPrograms: (programs: ReadonlyArray<string>): void => {
      const asked = programs.filter((one) => SERVER_PROGRAM.test(one))
      if (asked.length === 0) return
      wantedPrograms = [...new Set([...asked, ...wantedPrograms])].slice(0, MAX_SERVER_PROGRAMS)
    },
    /**
     * Where a connected worker has each program its MCP servers start, as its check last said; null for one that doesn't
     * run them (an older release). Undefined for one that doesn't look for them, set up by hand, whose programs are its
     * operator's, and where it isn't connected.
     */
    serverPrograms: (workerId: string): ReadonlyArray<WorkerServerProgram> | null | undefined => {
      const said = latest(workerId)?.said
      if (said === undefined) return undefined
      if (said.runsServers !== true) return null
      return said.signedIn === undefined ? undefined : (said.serverPrograms ?? [])
    },
    /**
     * The workspace's names for its workers at Althar's relay (`w-…`), in the order to try them: each heartbeat's reply carries
     * them, so a worker away from the workspace's network reaches it through the relay once its own addresses don't answer.
     * None where the workspace has no relay.
     */
    relayNames: (names: ReadonlyArray<string>): void => {
      namesAtRelay = [...new Set(names.filter((name) => name.length <= 253 && RELAY_WORKER_NAME.test(name)))].slice(0, MAX_RELAY_NAMES)
    },
    /**
     * Where its workers may reach the workspace now (`host:port`), best first, read as each heartbeat's reply says them: a
     * worker keeps them for when the address it is connected at no longer answers, without being set up again.
     */
    homeAddresses: (read: () => ReadonlyArray<string>): void => {
      addressesNow = read
      addressesRead = undefined
    },
    /** What takes up the runs workers kept going after their streams ended (`AgentKeptRuns`). */
    keepRuns: (handlers: AgentKeptRuns): void => {
      kept = handlers
      for (const workerId of slots.keys()) offerOwed(workerId)
    },
    list: (projectId: string): ReadonlyArray<AvailableAgentWorker> =>
      [...slots.keys()]
        .filter((workerId) => ledger.permits(workerId, projectId))
        .flatMap((workerId) => {
          const worker = workerOf(workerId)
          if (worker === undefined) return []
          const { capabilities, capacity, said } = worker.last
          const reported = capacity()
          return [
            {
              workerId,
              ...(said.signedIn === undefined ? {} : { signedIn: said.signedIn }),
              ...(said.readiness === undefined ? {} : { readiness: said.readiness }),
              // One for any project is, here, for this one.
              capabilities: capabilities.filter((item) => covers(item, projectId)).map((item) => ({ ...item, projectId })),
              busy: worker.busy,
              ...(worker.sideBySide ? { sideBySide: true } : {}),
              running: worker.running,
              ...(reported === undefined ? {} : { capacity: reported }),
              ...(worker.last.keepsFolders ? { keepsTaskFolders: true } : {}),
            },
          ]
        })
        .filter((item) => item.capabilities.length > 0),
    /** Every worker connected now, whatever it may work on: for the workspace's own list of its workers, not for placing work. */
    connected: (): ReadonlyArray<AvailableAgentWorker> =>
      [...slots.keys()].flatMap((workerId) => {
        const worker = workerOf(workerId)
        if (worker === undefined) return []
        const { capabilities, capacity, said } = worker.last
        const reported = capacity()
        return [
          {
            workerId,
            ...said,
            capabilities: capabilities.map(({ projectId, providerId }) => ({ projectId, providerId })),
            busy: worker.busy,
            ...(worker.sideBySide ? { sideBySide: true } : {}),
            running: worker.running,
            ...(reported === undefined ? {} : { capacity: reported }),
            ...(worker.last.keepsFolders ? { keepsTaskFolders: true } : {}),
          },
        ]
      }),
    openTools: (workerId: string, runId: string, invalidate: () => void) => {
      for (const stream of streamsOf(workerId)) {
        if (stream.holding() !== runId) continue
        const opened = stream.openTools(runId, invalidate)
        if (opened !== undefined) return opened
      }
      return undefined
    },
    /**
     * What a connected worker holds of a project's history, as its stream said: what a send to it for that project may leave
     * out, and how large it may be. None where it isn't connected.
     */
    history: (workerId: string, projectId: string): WorkerHistory | undefined => {
      const slot = latest(workerId)
      if (slot === undefined) return undefined
      const said = slot.history.commits.get(projectId) ?? []
      const sent = slot.history.keeps ? (sentTo.get(workerId)?.get(projectId) ?? []) : []
      return {
        keeps: slot.history.keeps,
        commits: [...new Set([...said, ...sent])],
        maxBytes: sendLimitOf(slot.history.keeps),
        ...(slot.fetches ? { fetches: true } : {}),
      }
    },
    /**
     * Stops the run a connected worker of an older release holds that the workspace has no use for any more (`Slot.stopRun`).
     * One that runs tasks side by side holds nothing a start waits for.
     */
    /**
     * Whether a connected worker can fetch a repository from its code host with its own sign-in, as it finds now: asked on
     * its stream that waits for work, or any other of it. Rejected where it isn't connected, is of version 1, or doesn't
     * answer in time.
     */
    checkRepository: (workerId: string, url: string, header?: string): Promise<RepositoryAccess> => {
      const streams = streamsOf(workerId)
      const slot = streams.find((one) => one.idle()) ?? streams.at(-1)
      if (slot === undefined) return Promise.reject(new Error('The worker isn’t connected.'))
      return slot.checkRepository(url, header)
    },
    /**
     * Tells a connected worker that keeps task folders which of `projectIds`' to keep: each other it lets go, save one a run
     * has open there, torn down first where it keeps a teardown for it. Those it let go, and how each teardown went; none
     * from a worker that doesn't keep them. Rejected where it isn't connected.
     */
    keepFolders: (workerId: string, projectIds: ReadonlyArray<string>, folders: ReadonlyArray<WorkerTaskFolder>): Promise<WorkerLetGo> => {
      const streams = streamsOf(workerId)
      const slot = streams.find((one) => one.idle()) ?? streams.at(-1)
      if (slot === undefined) return Promise.reject(new Error('The worker isn’t connected.'))
      return slot.keepFolders(projectIds, folders)
    },
    stopRun: (workerId: string): boolean => {
      const worker = workerOf(workerId)
      if (worker === undefined || worker.sideBySide) return false
      return worker.last.stopRun()
    },
    /** Tells a worker connected now that the person removed it: whether it was there, idle, to hear it. */
    remove: (workerId: string): boolean => {
      const streams = streamsOf(workerId)
      if (streams.length === 0 || holdingAny(workerId)) return false
      const [told, ...others] = streams
      if (told === undefined || !told.remove()) return false
      for (const other of others) other.end(new Error('The person removed this worker.'))
      return true
    },
    /**
     * Asks a worker to update now: at once where it is connected and idle, else as soon as it is (its next stream, after
     * its run or once it connects). Refused for one connected that can't be asked. What it ran when asked tells its new
     * release by; `release` is what the workspace last knew of one that isn't connected.
     */
    update: (workerId: string, release?: string, isHeld?: (workerId: string) => boolean, now = false): boolean => {
      if (isHeld !== undefined) held = isHeld
      const slot = latest(workerId)
      if (slot !== undefined && slot.said.updatesOnRequest !== true) return false
      const was = updates.get(workerId)?.update.state
      if (was !== 'asked' && was !== 'started' && was !== 'waiting')
        updates.set(workerId, { update: { state: 'asked' }, from: slot?.said.release ?? release, at: performance.now(), waits: 0 })
      // Anyway: told on its next stream, or now where it's connected, whatever runs there.
      if (now && was !== 'started') anyway.add(workerId)
      // Asked again while it waits: now, not at its retry.
      stopRetry(workerId)
      dispatch(workerId)
      return true
    },
    /** What holds a worker's update back: a task its workspace readies there. Told an update once that's let go (`retryUpdate`). */
    holdUpdatesWhile: (isHeld: (workerId: string) => boolean): void => {
      held = isHeld
    },
    /** The release it brings its workers to, where it names one. */
    release: options.release,
    /** Tells a worker asked to update, now that its workspace holds it no longer (`update`'s `isHeld`), where it can be told. */
    retryUpdate: (workerId: string): void => dispatch(workerId),
    /** Of a worker it refused for the protocol it speaks and its workspace, the one to update; none for one it serves. */
    refusedFor: (workerId: string): 'worker' | 'workspace' | undefined => refused.get(workerId),
    /** Takes back an update asked for that the worker hasn't been told of yet: whether there was one. */
    cancelUpdate: (workerId: string): boolean => {
      const state = updates.get(workerId)?.update.state
      if (state !== 'asked' && state !== 'waiting') return false
      stopRetry(workerId)
      anyway.delete(workerId)
      updates.delete(workerId)
      return true
    },
    /**
     * Where a worker's update stands, where one was asked for: one that ended is said for a while, then forgotten; one
     * that began and never came back on a new release, failed.
     */
    updateOf: (workerId: string): WorkerUpdate | undefined => {
      const entry = updates.get(workerId)
      if (entry === undefined) return undefined
      const age = performance.now() - entry.at
      const { update } = entry
      if (update.state === 'started' && age > workerUpdateTiming.returnMs && !slots.has(workerId)) {
        setUpdate(workerId, { state: 'failed', message: WORKER_UPDATE_LOST })
        return updates.get(workerId)?.update
      }
      const shown = update.state === 'failed' ? workerUpdateTiming.failedShownMs : workerUpdateTiming.shownMs
      if ((update.state === 'done' || update.state === 'current' || update.state === 'failed') && age > shown) {
        updates.delete(workerId)
        return undefined
      }
      // Asked of one connected now and not told: something runs there, or its workspace readies a task there, and it is told
      // once that's over. It waits; nothing is being got yet.
      if (update.state === 'asked' && slots.has(workerId)) return { state: 'waiting' }
      return update
    },
    start: async (workerId: string, placement: AgentPlacement, options: AgentRunOptions = {}): Promise<WorkerAgentProcess> => {
      const { checkout, repositories, toolPort, skills } = options
      if (toolPort !== undefined && (!Number.isInteger(toolPort) || toolPort < 1 || toolPort > 65_535))
        throw new Error('The worker needs a valid local tool server port.')
      const known = latest(workerId)
      if (
        known === undefined ||
        !ledger.permits(workerId, placement.projectId) ||
        !supports(known, placement.projectId, placement.providerId)
      )
        return Promise.reject(
          new Error(
            placement.providerId === '' && known !== undefined && supports(known, placement.projectId, placement.providerId) === false
              ? 'Update this worker to open a task’s folder there with no agent of its own.'
              : 'This agent isn’t available on the worker. See Settings › Computers.',
          ),
        )
      if (!validWorkerProtocolId(placement.folderId, 'ws_')) return Promise.reject(new Error('The worker needs a valid folder ID.'))
      if (options.keep === true && placement.providerId !== '')
        throw new Error('Only a task’s folder is kept through the workspace’s absence.')
      // From version 2 a run is a task's folder, and its agents run beside it, as helpers.
      if (known.version >= 2 && placement.providerId !== '')
        throw new Error('This worker runs a task’s agents only as helpers in its folder.')
      if (options.requireReady === true && placement.providerId !== '') {
        const unready = unreadyOf(known.said.readiness, placement.providerId)
        if (unready !== undefined) return Promise.reject(new Error(unready))
      }
      const offered = capabilitiesFor(known, placement.projectId, placement.providerId)
      const limit = sendLimitOf(known.history.keeps)
      if (checkout !== undefined && !validCheckout(checkout, limit)) throw new Error('The worker needs a valid, bounded Git bundle.')
      // Only a worker that says it fetches from the code host does: any other takes the whole send.
      if (!known.fetches && [checkout, ...(repositories ?? []).map((one) => one.checkout)].some((one) => one?.remote !== undefined))
        throw new Error('Update this worker: it fetches a task’s code from its code host from its next release.')
      if (repositories !== undefined) {
        const together = repositories.reduce((sum, one) => sum + one.checkout.size, 0)
        // Each fits, but not all at once: an older worker takes a set only up to its own limit.
        if (checkout === undefined && !known.history.keeps && together > MAX_WORKER_SET_BYTES)
          throw new Error(
            `The task’s repositories come to ${sendSizeWords(together)} together; this worker takes at most ${sendSizeWords(MAX_WORKER_SET_BYTES)} at once on its release. Update the worker, or run this task on the workspace.`,
          )
        if (checkout !== undefined || !validRepositorySet(repositories, placement.folderId, known.history.keeps))
          throw new Error('The worker needs a valid, bounded set of Git repositories.')
        if (!offered.some((cap) => cap.workspaceSets)) throw new Error('Update this worker to run a task with several repositories.')
      }
      if (skills !== undefined && !offered.some((cap) => cap.skillFiles)) throw new Error('Update this worker to load the selected skills.')
      if (options.setup !== undefined && !offered.some((entry) => entry.workspaceSetup))
        throw new Error('Update this worker to run the project’s setup in its task checkout.')
      // A worker that runs tasks side by side opens a stream beside each at work: one taken just now, the next.
      for (;;) {
        const slot = await waitingStream(workerId, options.signal)
        if (slot === undefined)
          throw new Error(
            options.signal?.aborted === true ? 'The agent start was cancelled.' : 'The worker didn’t open its next stream in time.',
          )
        // Taken by another start as both waited: the next one.
        if (slot.sideBySide && !slot.idle() && !updating.has(workerId)) continue
        return slot.start(placement, options)
      }
    },
  }
}

export type AgentWorkerPool = ReturnType<typeof makeAgentWorkerPool>
