import { words } from '@althar/words'
import { Context, Effect, Layer, Schema } from 'effect'
import { Rpc, RpcGroup } from 'effect/rpc'
import { AccountsApi } from '../api/accounts'
import { ApprovalsApi } from '../api/approvals'
import { CloudApi } from '../api/cloud'
import { CollectionsApi } from '../api/collections'
import { AttentionApi } from '../api/attention'
import { AutomationsApi } from '../api/automations'
import { CanvasesApi } from '../api/canvases'
import { ChangesApi } from '../api/changes'
import { ConnectionsApi } from '../api/connections'
import { CoordinatorApi } from '../api/coordinator'
import { DevicesApi } from '../api/devices'
import { FoldersApi } from '../api/folders'
import { WorkspaceApi } from '../api/workspace'
import { LaunchesApi } from '../api/launches'
import { AcpApi, ModelsApi } from '../api/models'
import { PlansApi } from '../api/plans'
import { ProjectsApi } from '../api/projects'
import { ReviewsApi } from '../api/reviews'
import { AdminOnly, HereOnly, SocketAllowed } from '../api/rpc'
import { SearchApi } from '../api/search'
import { SessionsApi } from '../api/sessions'
import { SettingsApi } from '../api/settings'
import { AccountStrategy, AlwaysScope, ApiError, CommandId, Holder, Queued, RuleKind } from '../api/shared'
import { SkillsApi } from '../api/skills'
import { TasksApi } from '../api/tasks'
import { PictureApi, ThreadsApi } from '../api/threads'
import { ToolsApi } from '../api/tools'
import { WorkerPreviewApi, WorkersApi, WorkerSnapshotApi } from '../api/workers'
import { codedError, versionWords } from '../words/errorWords'
import type { ConnectionInfo } from '../workspaces/identities'

/*
 * What a client can ask the runtime (docs/architecture/02): commands that
 * change state, queries that return what a screen shows, and one stream of
 * what changes. Everything is a schema, checked on both sides of the port.
 * Queries return projections shaped for screens, never tables.
 *
 * Every command carries an id the client makes, so a retry is answered from
 * the first one's receipt instead of running again. Every query says the
 * change-feed cursor it read at, so a client watches from there and misses
 * nothing between the two.
 */

/**
 * Set by the host on a connection, never accepted from an RPC payload. A paired device is the person: their window on a
 * workspace on another computer, which enrolled its key as the workspace's owner (docs/decisions/foundations.md); or,
 * for one call alone, a phone whose approver signed a challenge for it (ADR-119), named with its approver and challenge.
 */
export type MessageSender =
  | { readonly kind: 'window' }
  | { readonly kind: 'paired_device'; readonly deviceId: string; readonly approverId?: string; readonly challengeId?: string }
  | { readonly kind: 'socket' }
  | { readonly kind: 'internal' }

/**
 * The API's major version. A client and a workspace of the same one work together, whichever is the newer: an older client
 * reads what a newer workspace adds through the contract's open unions, and a newer client makes no call its workspace doesn't
 * say it has (`workspaceHas`). It goes up only for a change no client of another release survives, which the wire check
 * finds (`.github/scripts/wire.py`); a client and a workspace of another one refuse each other as they connect, saying which
 * to update (`workspaceVersionWords`). 2, from 9 Dec 2026: a client's place in the feed is one in each of the workspace's logs
 * (`FeedPositions`), and a watch resumes from them (docs/plans/shape.md, 1.1).
 */
export const API_VERSION = 2

/** The header every client request carries, naming the API version the client speaks. Compatibility is the same major version. */
export const API_VERSION_HEADER = 'x-althar-api-version'

/**
 * The header a read carries when nobody waits on it: one the change feed
 * started, to keep what a screen holds current (`BACKGROUND`). The runtime
 * runs those a few at a time, behind everything else, so a burst of them
 * never holds up a press, where the call's rules put it in that lane
 * (`lane: 'background'`). Without it, a call is answered as it comes.
 */
export const LANE_HEADER = 'x-althar-lane'
export const BACKGROUND = 'background'

/** The reason of the error a runtime answers a client of another API version with. */
export const API_VERSION_MISMATCH = 'ApiVersionMismatch'

/**
 * What a client says where its workspace speaks another major version than it does: which of the two runs the older
 * Althar, and so which to update (`versionWords`, as a client says it of an error's code). The phone says it in its
 * own words.
 */
export const workspaceVersionWords = (homeVersion: number, clientVersion: number = API_VERSION): string =>
  versionWords(homeVersion, clientVersion)

/** A workspace of another major version, as a client refuses it or it refuses the client: its code, with both versions. */
export const workspaceVersionRefusal = (homeVersion: number, clientVersion: number = API_VERSION): ApiError =>
  codedError(
    { _tag: 'ApiVersionMismatch', runtimeVersion: homeVersion, clientVersion },
    { reason: API_VERSION_MISMATCH, clientVersion, runtimeVersion: homeVersion },
  )

/**
 * What a runtime answers a request with when its client speaks another API
 * version than it serves, or didn't say; nothing when it matches. Where the
 * client said one, in the words a client says of its workspace
 * (`workspaceVersionWords`), so it is said the same wherever a client hears it.
 * `headers` are the request's, as the RPC middleware has them.
 */
export const apiVersionRefusal = (headers: Readonly<Record<string, string | undefined>>): ApiError | undefined => {
  const said = headers[API_VERSION_HEADER]
  const spoken = said !== undefined && /^\d+$/.test(said) ? Number(said) : undefined
  if (spoken === API_VERSION) return undefined
  if (spoken !== undefined) return workspaceVersionRefusal(API_VERSION, spoken)
  return codedError(
    { _tag: 'ApiVersionMismatch', runtimeVersion: API_VERSION },
    { reason: API_VERSION_MISMATCH, runtimeVersion: API_VERSION },
  )
}

/** The reason a client refuses a call with, before it goes, where its workspace doesn't have it: a workspace of an older release. */
export const WORKSPACE_LACKS = 'WorkspaceLacks'

/** A call the client's workspace doesn't have, refused before it goes: its code, with the call's name. */
export const workspaceLacks = (tag: string): ApiError =>
  codedError({ _tag: 'WorkspaceLacks', call: tag }, { reason: WORKSPACE_LACKS, detail: tag })

/** Whether a client's workspace has a call, as it said when the client connected; a workspace from before it said has every one the client knows. */
export const workspaceHas = (info: Pick<ConnectionInfo, 'has'>, tag: string): boolean => info.has?.includes(tag) ?? true

/** The percent of a plan left at which a warning is told. */
export const USAGE_WARN_AT = [50, 25, 10, 5] as const

/** Shared by the runtime and the window's optimistic settings. */
export const rotatesAccounts = (strategy: AccountStrategy): boolean => strategy !== 'first'

/**
 * Each kind of request in words, as an always answer keeps it: "Always allow ___", in the window and on the workspace's page.
 * Each is read as it is asked for, since a process chooses its locale after this module loads.
 */
export const ruleKindWords = {
  get 'default-branch'() {
    return words.errors.work.ruleKinds['default-branch']
  },
  get 'force-push'() {
    return words.errors.work.ruleKinds['force-push']
  },
  get 'many-branches'() {
    return words.errors.work.ruleKinds['many-branches']
  },
  get 'delete-branch'() {
    return words.errors.work.ruleKinds['delete-branch']
  },
  get deploy() {
    return words.errors.work.ruleKinds.deploy
  },
  get outside() {
    return words.errors.work.ruleKinds.outside
  },
  get speak() {
    return words.errors.work.ruleKinds.speak
  },
} satisfies Record<RuleKind, string>

/** The decision presented in a security-key ceremony for a restricted HTTPS client. */
export const PermissionApproval = Schema.Struct({
  commandId: CommandId,
  attentionId: Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(128)),
  decision: Schema.Literals(['allow', 'reject']),
  reason: Schema.optionalKey(Schema.String.check(Schema.isMaxLength(1000))),
  always: Schema.optionalKey(AlwaysScope),
})
export type PermissionApproval = typeof PermissionApproval.Type

/** How far back a project's tally of asks and refusals goes. */
export const TALLY_DAYS = 14

/** How long a note may be: a decision, in a sentence or two. */
export const NOTE_LENGTH = 300

export const WorkPlaces = Schema.Struct({
  ...Queued.fields,
  holders: Schema.Array(Holder),
  configured: Schema.Int,
  offline: Schema.Boolean,
})
export type WorkPlaces = typeof WorkPlaces.Type

/** Items to a page, when a client doesn't say. */
export const PAGE = 100

export const Api = WorkspaceApi.merge(
  DevicesApi,
  AttentionApi,
  ProjectsApi,
  TasksApi,
  ThreadsApi,
  PictureApi,
  SearchApi,
  CanvasesApi,
  PlansApi,
  ReviewsApi,
  ChangesApi,
  SessionsApi,
  ModelsApi,
  AcpApi,
  SettingsApi,
  ToolsApi,
  AutomationsApi,
  FoldersApi,
  ConnectionsApi,
  AccountsApi,
  CloudApi,
  WorkersApi,
  WorkerPreviewApi,
  WorkerSnapshotApi,
  LaunchesApi,
  SkillsApi,
  CoordinatorApi,
  CollectionsApi,
  ApprovalsApi,
)
export type Api = typeof Api

/** Every call of the API, by name: what a workspace of this release has, as `GetConnectionInfo` tells each client (`has`). */
export const API_CALLS: ReadonlyArray<string> = [...Api.requests.keys()]

/** The calls a socket connection may make, as `GetConnectionInfo` tells it: what its window offers follows from them. */
export const SOCKET_CALLS: ReadonlyArray<string> = [...Api.requests.values()]
  .filter((rpc) => Context.get(rpc.annotations, SocketAllowed))
  .map((rpc) => rpc._tag)
const socketCalls: ReadonlySet<string> = new Set(SOCKET_CALLS)
/** Whether a socket may make a call, by each call's rules (`SocketAllowed`): for a client of a workspace that doesn't say. */
export const socketCanCall = (tag: string): boolean => socketCalls.has(tag)
const adminCalls: ReadonlySet<string> = new Set(
  [...Api.requests.values()].filter((rpc) => Context.get(rpc.annotations, AdminOnly)).map((rpc) => rpc._tag),
)
/**
 * Whether only the person's own clients may make a call (`AdminOnly`), as pairing a device: a socket from another
 * computer can't on any workspace, of any release, so a workspace that keeps it from one keeps it for good.
 */
export const ownClientsOnly = (tag: string): boolean => adminCalls.has(tag)
const hereCalls: ReadonlySet<string> = new Set(
  [...Api.requests.values()].filter((rpc) => Context.get(rpc.annotations, HereOnly)).map((rpc) => rpc._tag),
)
/**
 * Whether only a window on the runtime's own computer may make a call (`HereOnly`), as opening an editor there: never a
 * client on another computer, the person's paired window included.
 */
export const hereOnly = (tag: string): boolean => hereCalls.has(tag)
/**
 * The calls the person's window paired with a workspace on another computer may make there, as `GetConnectionInfo` tells
 * it: every one but that computer's own (`HereOnly`).
 */
export const PAIRED_CALLS: ReadonlyArray<string> = API_CALLS.filter((tag) => !hereCalls.has(tag))
/**
 * Whether a client's workspace lacks a call this connection could make there, being of an older release: what updating it
 * would give. That is one it doesn't have, or, for a socket, one this client's contract lets a socket make that the workspace
 * doesn't list for it (`calls`), as a workspace from before a call came to a socket doesn't, whether or not it says what it
 * has. One a socket can't make by this client's contract, a socket's connection couldn't make on a newer workspace either, so
 * the workspace's age isn't why; nor is it why one only the person's own clients may make isn't listed.
 */
export const workspaceTooOldFor = (info: Pick<ConnectionInfo, 'has' | 'identity' | 'calls'>, tag: string): boolean =>
  info.identity.role !== 'socket'
    ? !workspaceHas(info, tag)
    : socketCanCall(tag) && (!workspaceHas(info, tag) || (!ownClientsOnly(tag) && info.calls !== undefined && !info.calls.includes(tag)))
/** The calls one socket may make: those only the person's own clients may make (`AdminOnly`) too, where it's one of them. */
export const socketCallsOf = (admin: boolean): ReadonlyArray<string> =>
  admin ? SOCKET_CALLS : SOCKET_CALLS.filter((tag) => !adminCalls.has(tag))
/** The calls the person's paired window may make: those only the person's own clients may make (`AdminOnly`) too, where it's one of them. */
export const pairedCallsOf = (admin: boolean): ReadonlyArray<string> =>
  admin ? PAIRED_CALLS : PAIRED_CALLS.filter((tag) => !adminCalls.has(tag))
/** Closed handlers capture their services when built; callers cannot accidentally require another client's context. */
export type ApiHandlers = { readonly [R in RpcGroup.Rpcs<Api> as R['_tag']]: Rpc.ToHandlerFn<R, never> }

/** Build once per connection, then install bounded groups to keep handler service inference tractable as the API grows. */
export const apiLayer = <E = never, R = never>(build: ApiHandlers | Effect.Effect<ApiHandlers, E, R>) =>
  Layer.unwrap(
    Effect.map(Effect.isEffect(build) ? build : Effect.succeed(build), (handlers) =>
      Layer.mergeAll(
        WorkspaceApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof WorkspaceApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        DevicesApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof DevicesApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        AttentionApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof AttentionApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        ProjectsApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof ProjectsApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        TasksApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof TasksApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        ThreadsApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof ThreadsApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        PictureApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof PictureApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        SearchApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof SearchApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        CanvasesApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof CanvasesApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        PlansApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof PlansApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        ReviewsApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof ReviewsApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        ChangesApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof ChangesApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        SessionsApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof SessionsApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        ModelsApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof ModelsApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        AcpApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof AcpApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        SettingsApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof SettingsApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        ToolsApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof ToolsApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        AutomationsApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof AutomationsApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        FoldersApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof FoldersApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        ConnectionsApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof ConnectionsApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        AccountsApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof AccountsApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        CloudApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof CloudApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        WorkersApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof WorkersApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        WorkerPreviewApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof WorkerPreviewApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(
          handlers,
        ),
        WorkerSnapshotApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof WorkerSnapshotApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(
          handlers,
        ),
        LaunchesApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof LaunchesApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        SkillsApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof SkillsApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        CoordinatorApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof CoordinatorApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        CollectionsApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof CollectionsApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        ApprovalsApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof ApprovalsApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
      ),
    ),
  )
