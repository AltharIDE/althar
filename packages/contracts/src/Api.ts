import { PairingCodeMade, PairingInvitation, PairingStatus, PairingTokenHash, PhoneAccess } from './pairing'
import { GoalControl, ThreadGoal } from './goals'
import { Context, Effect, Layer, Schema } from 'effect'
import { AcpCatalog, AcpConnection } from './agentCatalog'
import { AttentionEvent } from './attention'
import { Rpc, RpcGroup, RpcMiddleware } from 'effect/rpc'
import {
  ConnectionInfo,
  ClientName,
  ClientPublicKey,
  ClientDeviceId,
  RegisteredClient,
  FeedPosition,
  ClientListOptions,
  ClientPage,
} from './identities'

import {
  ArtifactDrawing,
  ArtifactsHow,
  ArtifactsPlace,
  CanvasDetail,
  CanvasKind,
  CanvasSummary,
  CanvasText,
  RepositoryFolders,
  SentCanvasComment,
} from './canvases'
import { BroughtIn, Elsewhere } from './elsewhere'
import { MESSAGE_FILES } from './files'
import { AutomationCard, AutomationDefinition, AutomationSnapshot, AutomationsSnapshot, FromAutomation } from './automations'
import { MESSAGE_IMAGES } from './pictures'
import { LineComments, SentLineComment, TaskLineComments } from './lineComments'
import { SettingChangeCard, SettingChanged } from './settings'
import {
  WorkerPreviewRequest,
  WorkerPreviewResponse,
  WorkerPreviewRun,
  WorkerPreviewSocketData,
  WorkerPreviewSocketId,
} from './workerPreview'
import {
  WorkerFile,
  WorkerFileRequest,
  WorkerSnapshot,
  WorkerSnapshotChunk,
  WorkerSnapshotChunkRequest,
  WorkerSnapshotId,
  WorkerSnapshotRequest,
} from './workerSnapshot'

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

/** Set by the host on a connection, never accepted from an RPC payload. */
export type MessageSender =
  | { readonly kind: 'window' }
  | { readonly kind: 'paired_device'; readonly deviceId: string }
  | { readonly kind: 'socket' }
  | { readonly kind: 'internal' }

/** ADR-048: new calls are unavailable to a socket until explicitly marked. */
export const SocketAllowed = Context.Reference<boolean>('@althar/contracts/SocketAllowed', { defaultValue: () => false })

/** Bumped when a change would break a client built against an older API. */
export const API_VERSION = 1

/** The header every client request carries, naming the API version the client speaks. Compatibility is an exact match. */
export const API_VERSION_HEADER = 'x-althar-api-version'

/**
 * The header a read carries when nobody waits on it: one the change feed
 * started, to keep what a screen holds current (`BACKGROUND`). The runtime
 * runs those a few at a time, behind everything else, so a burst of them
 * never holds up a press. Without it, a call is answered as it comes.
 */
export const LANE_HEADER = 'x-althar-lane'
export const BACKGROUND = 'background'

/** The most items one `GetThreadItems` reads. */
export const THREAD_ITEMS_AT_ONCE = 500

/** The reason of the error a runtime answers a client of another API version with. */
export const API_VERSION_MISMATCH = 'ApiVersionMismatch'

export class ApiError extends Schema.TaggedError<ApiError>()('ApiError', {
  /** What kind of failure: the runtime's error tag, such as `NotARepository` or `SessionFailed`. */
  reason: Schema.String,
  /** What went wrong, in words the window can show. */
  message: Schema.String,
  /** Its own kind within the reason, where it has one: why a merge couldn't happen (`conflicts`). */
  why: Schema.optional(Schema.String),
  /** What it concerns, where the window can act on it: the files a merge conflicts in. */
  detail: Schema.optional(Schema.String),
  /** For `ApiVersionMismatch`: the API version the client said it speaks; left out where it said none. */
  clientVersion: Schema.optional(Schema.Int),
  /** For `ApiVersionMismatch`: the API version the runtime serves. */
  runtimeVersion: Schema.optional(Schema.Int),
}) {}

/**
 * What a runtime answers a request with when its client speaks another API
 * version than it serves (exact match), or didn't say; nothing when it matches.
 * `headers` are the request's, as the RPC middleware has them.
 */
export const apiVersionRefusal = (headers: Readonly<Record<string, string | undefined>>): ApiError | undefined => {
  const said = headers[API_VERSION_HEADER]
  const spoken = said !== undefined && /^\d+$/.test(said) ? Number(said) : undefined
  if (spoken === API_VERSION) return undefined
  return new ApiError({
    reason: API_VERSION_MISMATCH,
    message:
      spoken === undefined
        ? `This client didn’t say which API version it speaks; this runtime serves version ${API_VERSION}.`
        : `This client speaks API version ${spoken}; this runtime serves version ${API_VERSION}.`,
    runtimeVersion: API_VERSION,
    ...(spoken === undefined ? {} : { clientVersion: spoken }),
  })
}

/** A command's id, made by the client: `cmd_` and 32 hex digits. The same id twice is a retry. */
export const CommandId = Schema.String.check(Schema.isPattern(/^cmd_[0-9a-f]{32}$/))
export type CommandId = typeof CommandId.Type

/** A new project's id, made by the window before the project is, so its mark is drawn from it while it is named: `proj_` and 32 hex digits. */
export const NewProjectId = Schema.String.check(Schema.isPattern(/^proj_[0-9a-f]{32}$/))
export type NewProjectId = typeof NewProjectId.Type

/** A position in the store's change feed. Events after it are the ones a client hasn't seen. */
export const Cursor = Schema.Int.check(Schema.isGreaterThanOrEqualTo(0))

/** What a project does when an agent reaches its usage limit: moves the work on to the next free agent, waits for the reset, or asks the person. */
export const UsageLimit = Schema.Literals(['move', 'wait', 'ask'])
export type UsageLimit = typeof UsageLimit.Type

/**
 * Where a task works (ADR-091): a worktree of its own, or Local, in each of
 * its repositories' own checkout on this device, where the person works, one
 * task at a time.
 */
export const WorksIn = Schema.Literals(['worktree', 'checkout'])
export type WorksIn = typeof WorksIn.Type

/** Another task, by its id and title: one that works in a checkout another waits for. */
export const OtherTask = Schema.Struct({ taskId: Schema.String, title: Schema.String })
export type OtherTask = typeof OtherTask.Type

/**
 * What a Local task waits for before it starts (ADR-091): a checkout another
 * task works in (`taken`, by that task), or the person committing what isn't
 * committed in it, as they chose (`changes`).
 */
export const CheckoutWait = Schema.Union([
  Schema.Struct({ why: Schema.Literal('taken'), by: OtherTask }),
  Schema.Struct({ why: Schema.Literal('changes'), repository: Schema.String }),
])
export type CheckoutWait = typeof CheckoutWait.Type

/**
 * What Althar asks before a Local task takes a repository's checkout
 * (ADR-091): it has changes not committed (`changes`, which files), or is
 * on a branch of the person's own (`branch`), which it never switches
 * without asking. `base` is the branch tasks start from.
 */
export const CheckoutAsk = Schema.Struct({
  repository: Schema.String,
  holdup: Schema.Literals(['changes', 'branch']),
  files: Schema.Array(Schema.String),
  branch: Schema.NullOr(Schema.String),
  base: Schema.String,
})
export type CheckoutAsk = typeof CheckoutAsk.Type

/**
 * The person's answer to a checkout's ask: wait until its changes are
 * committed, start in a worktree instead, check out the task's branch from
 * the branch it is on, or start the task from that branch.
 */
export const CheckoutAnswer = Schema.Literals(['wait', 'worktree', 'switch', 'from_branch'])
export type CheckoutAnswer = typeof CheckoutAnswer.Type

/** What moving a running task did: moved; waiting, and why; or asking first, about the checkout as it was seen. */
/** A preset's parts (a task is a conversation plus parts, "Presets"): only a start; the parts are what a task has. */
export const PresetParts = Schema.Struct({
  workspace: Schema.Literals(['copy', 'worktree', 'local']),
  checked: Schema.Literals(['before', 'after', 'none']),
  /** How it ends; absent, as the project's "How a task ends" says. */
  end: Schema.optional(Schema.Literals(['draft', 'ready', 'none'])),
  shelf: Schema.Literals(['scratch', 'board']),
  /** Its lead and reviewer as `agent/model`; null, picked as for any step. A built-in names none. */
  lead: Schema.NullOr(Schema.String),
  reviewer: Schema.NullOr(Schema.String),
  /** Their efforts, as their models write them; absent or null, their own or the person's default. */
  effort: Schema.optional(Schema.NullOr(Schema.String)),
  reviewerEffort: Schema.optional(Schema.NullOr(Schema.String)),
  brief: Schema.String,
  reviews: Schema.optional(Schema.Boolean),
})
export type PresetParts = typeof PresetParts.Type

/** What the person may set on a built-in preset as their own: its lead and reviewer, their efforts, and its brief. */
export const PresetTuning = Schema.Struct({
  lead: Schema.optional(Schema.NullOr(Schema.String)),
  reviewer: Schema.optional(Schema.NullOr(Schema.String)),
  effort: Schema.optional(Schema.NullOr(Schema.String)),
  reviewerEffort: Schema.optional(Schema.NullOr(Schema.String)),
  brief: Schema.optional(Schema.String),
})
export type PresetTuning = typeof PresetTuning.Type

/** A named set of starting parts: built in, or the person's own, kept to a project where `projectId` says. */
export const Preset = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  parts: PresetParts,
  builtin: Schema.Boolean,
  projectId: Schema.NullOr(Schema.String),
  /** What it holds, in words. */
  about: Schema.String,
  /** The project it is kept to, by name; absent for every project. */
  keptTo: Schema.optional(Schema.String),
  /** The project of the task it was saved from, by name: the one it can be kept to. Absent for one it can't. */
  from: Schema.optional(Schema.String),
  /** A built-in one the person tuned: its lead, reviewer, efforts or brief are theirs, until they reset it. */
  tuned: Schema.optional(Schema.Boolean),
  /** On a tuned one, the built-in as it is, naming no model: what Reset takes it back to, shown at once. */
  asBuilt: Schema.optional(Schema.Struct({ parts: PresetParts, about: Schema.String })),
})
export type Preset = typeof Preset.Type

export const MoveOutcome = Schema.Union([
  Schema.Struct({ kind: Schema.Literal('moved') }),
  Schema.Struct({ kind: Schema.Literal('waits'), why: Schema.String }),
  Schema.Struct({
    kind: Schema.Literal('asks'),
    ask: CheckoutAsk,
    seen: Schema.Struct({ branch: Schema.NullOr(Schema.String), head: Schema.String }),
  }),
])
export type MoveOutcome = typeof MoveOutcome.Type

export const SignIn = Schema.Literals(['signed_in', 'signed_out', 'unknown'])
export type SignIn = typeof SignIn.Type

/** One sign-in of an agent, in a folder of its own (ADR-012): the agent's usual folder first. */
export const AccountStatus = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  /** Its folder, to recognise it by; null for the agent's usual one. */
  home: Schema.NullOr(Schema.String),
  signIn: SignIn,
  paidBy: Schema.Literals(['plan', 'key', 'unknown']),
  /** Out of usage until then, where it is. */
  outUntil: Schema.NullOr(Schema.String),
  /** What made its folder, when Althar didn't. */
  adoptedFrom: Schema.NullOr(Schema.String),
  /** The selected GitHub sign-in host for the Copilot CLI account. */
  signInHost: Schema.optional(Schema.String),
  /** When its sign-in ends, where its agent's status says (Claude Code's claude.ai sign-in); not given where it doesn't. */
  endsAt: Schema.optional(Schema.String),
  /** Its sign-in ends within the days the runtime warns in, or has ended: given with `endsAt`, so the row and the warning agree. */
  endsSoon: Schema.optional(Schema.Boolean),
  /**
   * For an agent that reaches several providers with sign-ins of their own (OpenCode): each one it lists as signed in, and, where
   * a turn on it was refused since, when; how it is paid for where that is known (OpenCode Go a plan, Zen per use). Not given
   * where the agent has one sign-in for everything.
   */
  providers: Schema.optional(
    Schema.Array(
      Schema.Struct({
        id: Schema.String,
        name: Schema.String,
        refusedAt: Schema.NullOr(Schema.String),
        pays: Schema.optional(Schema.Literals(['plan', 'key'])),
      }),
    ),
  ),
})
export type AccountStatus = typeof AccountStatus.Type

/** A plan's window by its length: five hours, a week, a month; anything else, with the agent's name for it. */
export const UsageWindowKind = Schema.Literals(['five_hour', 'weekly', 'monthly', 'other'])
export type UsageWindowKind = typeof UsageWindowKind.Type

/** How much of one window of a plan is used, and when it resets. */
export const UsageWindow = Schema.Struct({
  kind: UsageWindowKind,
  /** The agent's name for it where it gave one: a model's window, or extra usage. */
  label: Schema.NullOr(Schema.String),
  /** 0 to 100. */
  usedPercent: Schema.Number,
  resetsAt: Schema.NullOr(Schema.String),
})
export type UsageWindow = typeof UsageWindow.Type

/**
 * Why an account's usage is missing or old, a fault to fix (docs/plans/plan-usage.md):
 * it is signed out, its sign-in has expired (the agent renews it when it next
 * runs), the provider answered in another shape or can't be reached, the
 * source isn't allowed, the agent has not been read yet, or its sign-ins
 * can't be told plan from key. An agent that reports no usage anyone can
 * read is not a fault: it says so in `noReading`.
 */
export const UsageFaultKind = Schema.Literals([
  'sign_in_again',
  'expired',
  'source_changed',
  'unreachable',
  'no_source',
  'no_data_yet',
  'cannot_classify',
])
export type UsageFaultKind = typeof UsageFaultKind.Type

/** One account's plan usage: its windows as last read, from where, and how old; or the fault. */
export const AccountUsage = Schema.Struct({
  agentId: Schema.String,
  agentName: Schema.String,
  accountId: Schema.String,
  accountName: Schema.String,
  paidBy: Schema.Literals(['plan', 'key', 'unknown']),
  /** Where the windows came from: ACP, an adapter's extension, the agent's own channel, or the provider's endpoint; null before any. */
  source: Schema.NullOr(Schema.Literals(['acp', 'acp_extension', 'agent', 'endpoint'])),
  /** When Althar last saw these numbers; null before any. */
  observedAt: Schema.NullOr(Schema.String),
  /** The plan as the agent names it: plus, pro, max. */
  plan: Schema.NullOr(Schema.String),
  windows: Schema.Array(UsageWindow),
  /**
   * The windows last read of it that have reset since, as last read: not in `windows`, and their `usedPercent` is what it was
   * then, not now. Until they are read again they are only a reset to show.
   */
  resetWindows: Schema.optional(Schema.Array(UsageWindow)),
  /** Why the numbers are missing or old, where they are; the windows shown are the last ones then. */
  fault: Schema.NullOr(Schema.Struct({ kind: UsageFaultKind, message: Schema.String })),
  /** Why Althar reads no usage for it, where the agent reports none anyone can read: shown calmly, not as a fault. */
  noReading: Schema.NullOr(Schema.String),
  /**
   * Every window last read of it has reset since, so none is in `windows`: how much is used is unknown until it is read
   * again. `observedAt` and `fault` still say how old the last reading is and why there is no newer one.
   */
  resetSince: Schema.Boolean,
})
export type AccountUsage = typeof AccountUsage.Type

/**
 * An account whose sign-in ends within its last days, or has just ended (DEV-196): the one warning Althar raises about it, until
 * the person signs in again or puts it aside. Raised once for each sign-in.
 */
export const SignInEnding = Schema.Struct({
  agentId: Schema.String,
  agentName: Schema.String,
  accountId: Schema.String,
  accountName: Schema.String,
  /** The agent has more than one account here, so the account is worth naming. */
  several: Schema.Boolean,
  endsAt: Schema.String,
  /** Where it stands: within its last days, any day now (past the earliest it can end), or ended, by its date or as its check already says signed out. Put aside at one, it is raised again at a later one. */
  stage: Schema.Literals(['soon', 'last', 'ended']),
})
export type SignInEnding = typeof SignInEnding.Type

/** Every account's plan usage, and the sign-ins that end soon, read with them. */
export const PlanUsage = Schema.Struct({ accounts: Schema.Array(AccountUsage), endings: Schema.optional(Schema.Array(SignInEnding)) })
export type PlanUsage = typeof PlanUsage.Type

/**
 * How much room a model has where work on it would start: on the account
 * the runtime picks for it (the most room first, as the project moves work
 * through an agent's accounts), that account's tightest window as last read,
 * a model's own window (Opus's week) counted. Only a model on a plan whose
 * usage is read has one.
 */
export const ModelRoom = Schema.Struct({
  agentId: Schema.String,
  /** The model's id at the agent. */
  model: Schema.String,
  accountId: Schema.String,
  accountName: Schema.String,
  /** The agent has more than one account here, so the account is worth naming. */
  several: Schema.Boolean,
  /** 0 to 100. */
  leftPercent: Schema.Number,
  resetsAt: Schema.NullOr(Schema.String),
  kind: UsageWindowKind,
  label: Schema.NullOr(Schema.String),
  /** The account is marked out of usage, as steering sees it (no fresh reading since shows room): until when. The room above is its last read. */
  outUntil: Schema.optional(Schema.String),
})
export type ModelRoom = typeof ModelRoom.Type

/**
 * How often a model ended a step without its report in the last week, even
 * once reminded, by agent and model: Althar handed each to another model, or
 * it needed the person. Pickers say it beside the model.
 */
export const MissedReports = Schema.Struct({
  agentId: Schema.String,
  /** The model's id at the agent; null for the agent's own default. */
  model: Schema.NullOr(Schema.String),
  count: Schema.Number,
})
export type MissedReports = typeof MissedReports.Type

/** The percent of a plan left at which a warning is told. */
export const USAGE_WARN_AT = [50, 25, 10, 5] as const

export const AgentStatus = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  /** Signed in where any of its accounts is. */
  signIn: SignIn,
  /** The agent's own command for signing in, when it isn't. */
  login: Schema.String,
  /** Its own version, as its CLI says it; null where it doesn't. */
  version: Schema.NullOr(Schema.String),
  /** The ways Althar signs it in itself, without a terminal: in the browser, with a one-time code. */
  ways: Schema.Array(Schema.Literals(['browser', 'device'])),
  /** Its accounts, in the person's order. */
  accounts: Schema.Array(AccountStatus),
  /** More accounts can be added: its sign-in is kept in each account's own folder (ADR-012). */
  addsAccounts: Schema.Boolean,
  /** Its own command signs an account out, so each can be signed out from Althar, its usual folder's included. */
  signsOut: Schema.optional(Schema.Boolean),
  /** Its command is on this device, the person's or the copy Althar downloaded; an agent that ships with Althar always is. */
  installed: Schema.Boolean,
  /** It runs from the copy Althar downloaded, as the person has none of their own. */
  kept: Schema.Boolean,
  /**
   * Althar can download it for the person, about this big; null where it can't. `installing` while it does.
   * `pinned`, the one version it fetches from its maker (Antigravity's server); null for its latest release on GitHub.
   */
  download: Schema.NullOr(Schema.Struct({ size: Schema.String, installing: Schema.Boolean, pinned: Schema.NullOr(Schema.String) })),
  /** Its maker's page on installing it, for a person who installs it themselves; null where Althar names none. */
  guide: Schema.NullOr(Schema.String),
  /** It comes only from Althar's download, and its maker publishes none for this device's system and processor. */
  noBuild: Schema.optional(Schema.Boolean),
  /** Why Althar couldn't check it, in words for the person; null where it could. The other agents are checked all the same. */
  problem: Schema.NullOr(Schema.String),
})
export type AgentStatus = typeof AgentStatus.Type

/** How signing an account in inside Althar stands (ADR-012): the agent's own login, run in the account's home. */
export const AccountSignInState = Schema.Union([
  Schema.Struct({ state: Schema.Literal('starting') }),
  /** Waiting on the browser. `link` opens it elsewhere; `paste`: a code the page shows can be pasted; `refused`: the last one wasn't taken, in the agent's words. */
  Schema.Struct({
    state: Schema.Literal('browser'),
    link: Schema.NullOr(Schema.String),
    paste: Schema.Boolean,
    refused: Schema.NullOr(Schema.String),
  }),
  /** A one-time code to type on `page`, good until `expiresAt`. */
  Schema.Struct({ state: Schema.Literal('device'), code: Schema.String, page: Schema.String, expiresAt: Schema.String }),
  /** Signed in, as `who` on `plan` where the agent says. */
  Schema.Struct({ state: Schema.Literal('done'), who: Schema.NullOr(Schema.String), plan: Schema.NullOr(Schema.String) }),
  Schema.Struct({ state: Schema.Literal('failed'), message: Schema.String }),
])
export type AccountSignInState = typeof AccountSignInState.Type

/** A folder an account switcher keeps one of the agent's accounts in, by a grant for it. */
export const FoundAccount = Schema.Struct({
  grant: Schema.String,
  /** Its name there, as the account's. */
  name: Schema.String,
  /** The folder, shown, never sent back. */
  path: Schema.String,
  /** The switcher that keeps such folders. */
  tool: Schema.String,
})
export type FoundAccount = typeof FoundAccount.Type

/**
 * The models an agent offers, and how hard each can be asked to think, in
 * the agent's own names: from its latest session, or asked of it once.
 */
export const AgentModels = Schema.Struct({
  agentId: Schema.String,
  models: Schema.Array(
    Schema.Struct({
      id: Schema.String,
      name: Schema.String,
      description: Schema.NullOr(Schema.String),
      /** In the agent's order; empty where the model has no such choice, or it isn't known yet. */
      efforts: Schema.Array(Schema.Struct({ id: Schema.String, name: Schema.String })),
      /** The effort a session on it starts at, the person's default aside; null where it isn't known. */
      effort: Schema.NullOr(Schema.String),
    }),
  ),
  /** What it is on, as last seen: its own default, or what it was last set to. */
  model: Schema.NullOr(Schema.String),
  effort: Schema.NullOr(Schema.String),
  /** The person's default effort for each model they set one for: a session on it starts there. */
  defaults: Schema.Array(Schema.Struct({ model: Schema.String, effort: Schema.String })),
  /** The models the person switched off, by id: no plan picks them, and no picker offers them. */
  blocked: Schema.Array(Schema.String),
  /** Being asked now, for an agent not seen before: read again shortly. */
  probing: Schema.Boolean,
  /** It takes images in a message, as it said when last asked or started (ACP's `promptCapabilities.image`); null until it has said. */
  images: Schema.NullOr(Schema.Boolean),
})
export type AgentModels = typeof AgentModels.Type

/** The most agents at work at once the person can set, as Althar is built for (docs/architecture/07). */
export const MOST_AT_ONCE = 16

/** How many agents may be at work at once on this machine: one to MOST_AT_ONCE. */
export const AtOnceCount = Schema.Int.check(Schema.isBetween({ minimum: 1, maximum: MOST_AT_ONCE }))

/**
 * How many tasks' agents may be at work at once on this machine (ADR-032):
 * the person's number, else the default Althar worked out at this launch
 * from the machine's cores and memory, which it says so Settings can say why.
 */
export const AgentsAtOnce = Schema.Struct({
  /** As many as are at work at once now: the person's number, else the default. */
  count: AtOnceCount,
  /** The person's own number; null where they left the default. */
  own: Schema.NullOr(AtOnceCount),
  /** The default, and what it came from: the machine's cores, and its memory in whole GB. */
  machine: Schema.Struct({ count: AtOnceCount, cores: Schema.Int, memory: Schema.Int }),
})
export type AgentsAtOnce = typeof AgentsAtOnce.Type

/**
 * When finished tasks' folders go (ADR-056): by how each task ended
 * (`smart`: a review's at once, a merged change's after 3 days, a done
 * task's after a week, an abandoned one's after 2 weeks, sooner when space
 * runs low), one wait for all, or only when the person cleans up.
 */
export const FolderWait = Schema.Literals(['smart', 'day', 'week', 'month', 'never'])
export type FolderWait = typeof FolderWait.Type

/**
 * How plans start and how long review goes on. Each is a choice from a few, today's value kept until the person changes it;
 * it applies from the next plan proposed or round of review.
 */
export const COUNTDOWNS = [0, 10, 25, 60] as const
export const REVIEW_ROUNDS = [1, 2, 3, 5] as const
/**
 * What a task does when its rounds of review run out with changes no review has seen: goes on to its ending once the lead has
 * settled every finding, or asks the person (the stuck card).
 */
export const ROUNDS_OUT = ['settled', 'ask'] as const

export const PlansAndReviews = Schema.Struct({
  /** Seconds a proposed plan waits before it starts on its own; 0 starts it at once. */
  countdown: Schema.Literals(COUNTDOWNS),
  /** Review rounds before the task goes on or is left to the person, as `roundsOut` says. */
  rounds: Schema.Literals(REVIEW_ROUNDS),
  /** What a task does when its rounds run out and the lead's last fixes were never reviewed. */
  roundsOut: Schema.Literals(ROUNDS_OUT),
})
export type PlansAndReviews = typeof PlansAndReviews.Type

/** What of them is changed: the rest stays. */
export type PlansAndReviewsChange = { readonly [Key in keyof PlansAndReviews]?: PlansAndReviews[Key] | undefined }

/** Today's values, which a setting keeps until the person changes it. */
export const PLANS_AND_REVIEWS: PlansAndReviews = { countdown: 25, rounds: 3, roundsOut: 'settled' }

/**
 * What a small change's review after it merges brings back (docs/decisions/reviews.md): `major`, only blocking and major findings
 * come back to the person, the rest stay in the thread; `all`, any finding does; `none`, no review is owed after the merge.
 */
export const AFTER_MERGE_REVIEWS = ['major', 'all', 'none'] as const
export const AfterMergeRule = Schema.Literals(AFTER_MERGE_REVIEWS)
export type AfterMergeRule = typeof AfterMergeRule.Type

/** How new conversations choose an agent's account; `first` keeps automatic switching off. */
export const AccountStrategy = Schema.Literals(['first', 'most_room', 'least_room', 'random', 'in_order'])
export type AccountStrategy = typeof AccountStrategy.Type

/** Shared by the runtime and the window's optimistic settings. */
export const rotatesAccounts = (strategy: AccountStrategy): boolean => strategy !== 'first'

/**
 * What a project's rules start from when it is made. A project made earlier keeps its own rules, and each is changed in a
 * project afterwards on its rules screen.
 */
export const NewProjectDefaults = Schema.Struct({
  /** What happens to the work when an agent's account runs out. */
  usageLimit: Schema.Literals(['move', 'wait', 'ask']),
  /** Whether work goes on with an agent's next account before the limit applies. */
  rotateAccounts: Schema.Boolean,
  accountStrategy: AccountStrategy,
  /** How a task ends when its plan doesn't say. */
  end: Schema.Literals(['draft', 'ready', 'none']),
  /** Whether a lead's commits go up to its pull request on their own. */
  pushCommits: Schema.Boolean,
  /** Whether a task's screenshots are posted to its pull request on their own. */
  postScreenshots: Schema.Boolean,
  /** Whether a lead resolves a conflict with the default branch on its own. */
  resolveConflicts: Schema.Boolean,
  /** Whether a task's issue moves along with it. */
  moveIssues: Schema.Boolean,
  /** What a small change's review after it merges brings back. */
  afterMergeReview: AfterMergeRule,
})
export type NewProjectDefaults = typeof NewProjectDefaults.Type

/** What of them is changed: the rest stays. */
export type NewProjectDefaultsChange = { readonly [Key in keyof NewProjectDefaults]?: NewProjectDefaults[Key] | undefined }

/** What a project's rules are made with when the person has chosen nothing. */
export const NEW_PROJECT_DEFAULTS: NewProjectDefaults = {
  usageLimit: 'move',
  rotateAccounts: true,
  accountStrategy: 'most_room',
  end: 'draft',
  pushCommits: true,
  postScreenshots: false,
  resolveConflicts: true,
  moveIssues: true,
  afterMergeReview: 'major',
}

/** How the review seal on a pull request looks: a round engraved stamp, a pressed wax seal, or a printer's colophon. */
export const SealStyle = Schema.Literals(['ring', 'wax', 'colophon'])
export type SealStyle = typeof SealStyle.Type

/** The roles the person's MCP servers and skills load in (ADR-097): a task's lead, the reviewer, the coordinator. */
export const ToolRole = Schema.Literals(['lead', 'reviewer', 'coordinator'])
export type ToolRole = typeof ToolRole.Type

/** The person's agents whose servers and skills Althar reads, and keeps the same where they ask it to. */
export const SyncedAgent = Schema.Literals(['claude', 'codex', 'opencode'])
export type SyncedAgent = typeof SyncedAgent.Type

/** Where a server or a skill was found: one of the person's agents, a repository of the project, a plugin, or Althar's store (a skill added from GitHub). */
export const ToolSource = Schema.Struct({
  from: Schema.Literals(['claude', 'codex', 'opencode', 'repository', 'plugin', 'althar']),
  /** The file or folder, as the person names it: ~/.claude.json, .mcp.json. */
  where: Schema.String,
})
export type ToolSource = typeof ToolSource.Type

/** How a server or a skill stands in each of the person's agents, for sync's marks beside its name. */
export const ToolHere = Schema.Literals(['in', 'added', 'missing', 'out', 'differs', 'cant'])
export type ToolHere = typeof ToolHere.Type

/**
 * Whether one of the person's agents is signed in to a server, as the agent's own command says (`claude mcp list`,
 * `codex mcp list`, `opencode mcp list`): yes; no, which the person fixes with that agent's Sign in; none, for a
 * server that needs none; unknown, where that agent says nothing of it or hasn't been asked yet.
 */
export const ToolSignIn = Schema.Literals(['yes', 'no', 'none', 'unknown'])
export type ToolSignIn = typeof ToolSignIn.Type

/** Why a server's last start failed, where it did, in the words the agent or the server gave. */
export const ToolFailure = Schema.Struct({
  /** The agent that said so; null where Althar's own check of the server did. */
  agent: Schema.NullOr(SyncedAgent),
  why: Schema.String,
  at: Schema.String,
})
export type ToolFailure = typeof ToolFailure.Type

/**
 * One of the person's MCP servers or skills, a tile of Settings: where it was found, which roles get it and where,
 * and how it stands in each agent. A repository's own (a project's `.mcp.json` or `.claude/skills`) has `repository`.
 */
export const ToolRow = Schema.Struct({
  name: Schema.String,
  /** What a server runs or calls; what a skill is for. */
  about: Schema.String,
  sources: Schema.Array(ToolSource),
  /** The roles that get it, in every project. A repository's own is in no role until the person turns it on. */
  roles: Schema.Array(ToolRole),
  here: Schema.Record(SyncedAgent, ToolHere),
  /** The projects whose marks the person pressed out: it isn't given in them, whatever the roles say. Empty for a repository's own. */
  offIn: Schema.Array(Schema.String),
  /** The project whose repository it is in; null for the person's own. */
  repository: Schema.NullOr(Schema.String),
  /** A server: whether it runs a command or opens an address. A skill: command. */
  way: Schema.Literals(['command', 'address']),
  /** A server: signed in or not, by agent, for the agents that run it. A skill: every agent unknown. */
  signIn: Schema.Record(SyncedAgent, ToolSignIn),
  /** A server: why its last start failed, while it has; null otherwise. */
  failed: Schema.NullOr(ToolFailure),
  /** A skill: where it lives, as the person names it (a folder, a plugin, Althar's store); a server: null. */
  home: Schema.NullOr(Schema.String),
  /** A skill added from GitHub through Althar: where it came from, and the commit it is at. */
  from: Schema.NullOr(Schema.Struct({ repo: Schema.String, subpath: Schema.String, ref: Schema.String, sha: Schema.String })),
})
export type ToolRow = typeof ToolRow.Type

/**
 * One agent's own file, as it keeps a server: how it stands there, and its lines as that agent writes them. Lines
 * Althar copied are shown as they are in the file; lines it keeps out, as it would write them, to be struck through.
 * Values of env and headers that aren't references to a variable are masked.
 */
export const ToolFile = Schema.Struct({
  agent: Schema.Literals(['claude', 'codex', 'opencode', 'repository']),
  /** As the person names it: ~/.claude.json, ~/.codex/config.toml, .mcp.json. */
  where: Schema.String,
  /**
   * yours: set up there by the person; copied: Althar added it; differs: it runs another way there; out: kept out of it;
   * missing: not there; cant: Althar can't put it there.
   */
  state: Schema.Literals(['yours', 'copied', 'differs', 'out', 'missing', 'cant']),
  lines: Schema.Array(Schema.String),
  /** What it runs in this agent, in a line. */
  runs: Schema.String,
  /** Where Althar can't put it, why, in words. */
  why: Schema.NullOr(Schema.String),
  signIn: ToolSignIn,
})
export type ToolFile = typeof ToolFile.Type

/** A server opened out: each agent's file as it keeps it, and what it exposes, where Althar's own check could read that. */
export const ServerDetail = Schema.Struct({
  name: Schema.String,
  /** What it runs, in a line: its address or its command. */
  runs: Schema.String,
  files: Schema.Array(ToolFile),
  /** How many tools it offers, from Althar's own check; null where that couldn't be read. */
  tools: Schema.NullOr(Schema.Int),
  /** Why there is no count, where there is none: it needs a sign-in, it didn't start, it isn't one Althar can ask. Null otherwise. */
  toolsWhy: Schema.NullOr(Schema.String),
})
export type ServerDetail = typeof ServerDetail.Type

/** A server the person adds: a name, and an address or a command. Values of `env` and `headers` may be `${VARIABLE}` references. */
export const NewServer = Schema.Struct({
  name: Schema.String,
  url: Schema.optional(Schema.String),
  command: Schema.optional(Schema.String),
  args: Schema.optional(Schema.Array(Schema.String)),
  env: Schema.optional(Schema.Record(Schema.String, Schema.String)),
  headers: Schema.optional(Schema.Record(Schema.String, Schema.String)),
})
export type NewServer = typeof NewServer.Type

/** Something sync can't do alone, which the person settles: under To settle, problems first. */
export const SyncSettle = Schema.Union([
  Schema.Struct({ kind: Schema.Literal('unreadable'), agent: SyncedAgent, file: Schema.String, problem: Schema.String }),
  Schema.Struct({
    kind: Schema.Literal('differs'),
    name: Schema.String,
    ways: Schema.Array(Schema.Struct({ agent: SyncedAgent, runs: Schema.String })),
  }),
  Schema.Struct({
    kind: Schema.Literal('cant'),
    name: Schema.String,
    agent: SyncedAgent,
    why: Schema.Literals(['sse', 'secret', 'headers', 'reference']),
  }),
  Schema.Struct({ kind: Schema.Literal('signIn'), name: Schema.String, agents: Schema.Array(SyncedAgent) }),
])
export type SyncSettle = typeof SyncSettle.Type

/** One agent's file or folder that sync writes to, and what it added there or would. */
export const SyncTarget = Schema.Struct({
  agent: SyncedAgent,
  /** As the person names it: ~/.codex/config.toml. */
  where: Schema.String,
  /** What it added there, while on; what turning it on would add, while off. */
  adds: Schema.Array(Schema.String),
  /** What is kept out of it. */
  out: Schema.Array(Schema.String),
})
export type SyncTarget = typeof SyncTarget.Type

/** A change sync saw or made since it was turned on: a line under Since, with its Undo or Put it back. */
export const SyncSince = Schema.Struct({
  id: Schema.String,
  at: Schema.String,
  name: Schema.String,
  kind: Schema.Literals(['copied', 'tookOut']),
  from: SyncedAgent,
  to: Schema.Array(SyncedAgent),
  undone: Schema.Boolean,
})
export type SyncSince = typeof SyncSince.Type

/** How a sync switch stands: on or off, To settle, Since, and each agent's file. */
export const SyncView = Schema.Struct({
  on: Schema.Boolean,
  settle: Schema.Array(SyncSettle),
  since: Schema.Array(SyncSince),
  targets: Schema.Array(SyncTarget),
  /** What its last write couldn't do, in each agent's own words. */
  errors: Schema.Array(Schema.String),
})
export type SyncView = typeof SyncView.Type

/** The person's MCP servers and skills, as Settings shows them, and the two switches that keep their agents the same. */
export const AgentTools = Schema.Struct({
  /** False where this Althar reads no agent's settings (a test, a sandbox): the sections say so and nothing else. */
  enabled: Schema.Boolean,
  servers: Schema.Array(ToolRow),
  skills: Schema.Array(ToolRow),
  serverSync: SyncView,
  skillSync: SyncView,
  /** Where each agent keeps its servers (a file) and its skills (a folder), as the person names them. */
  places: Schema.Array(Schema.Struct({ agent: SyncedAgent, file: Schema.String, folder: Schema.String })),
  /** When the agents' own checks last ran, for the sign-ins and failures the rows say; null before the first. */
  checkedAt: Schema.NullOr(Schema.String),
})
export type AgentTools = typeof AgentTools.Type

/**
 * How far a Ship takes what waits: as far as a push (a draft stays one, a new
 * pull request opens as one), ready for review (a draft is marked ready, a new
 * one opens ready), or merged, once the checks main requires pass.
 */
export const ShipFar = Schema.Literals(['push', 'ready', 'merge'])
export type ShipFar = typeof ShipFar.Type

/** A Ship's route: whether its review comes first, and how far it goes. */
export const ShipRoute = Schema.Struct({ review: Schema.Boolean, far: ShipFar })
export type ShipRoute = typeof ShipRoute.Type

/** The person's settings for the app as a whole. */
export const AppSettings = Schema.Struct({
  plansAndReviews: PlansAndReviews,
  newProjects: NewProjectDefaults,
  /** Althar as co-author of what it sends to a code host, on unless turned off; `line` is the trailer each commit gets. */
  coAuthor: Schema.Struct({ on: Schema.Boolean, line: Schema.String }),
  /** A pull request Althar opens says how its change was reviewed, on unless turned off: a seal in its corner, in `style`, and what the review changed and kept. */
  reviewSeal: Schema.Struct({ on: Schema.Boolean, style: SealStyle }),
  agentsAtOnce: AgentsAtOnce,
  /** A review of the team's pull request posts itself once drafted, without asking; off unless the person turns it on. Outside ones always wait. */
  postTeamReviews: Schema.Boolean,
  /** What "Run it" on code from outside the team does without asking: `ask` each time, its default, run `safe`ly, or trust it `full`y. */
  runOutside: Schema.optional(Schema.Literals(['ask', 'safe', 'full'])),
  /** What sending does while an agent is mid-turn: `queue` it for the turn's end, its default, or `steer` it to the agent at once. */
  sendMidTurn: Schema.optional(Schema.Literals(['queue', 'steer'])),
  /** The route the person's Ships take unless they choose another for one: absent until they make one their default. */
  shipRoute: Schema.optional(ShipRoute),
  /** Every automation is paused: none starts until the person resumes them. Runs under way finish. */
  automationsPaused: Schema.Boolean,
  /** When finished tasks' folders go: `smart` unless the person chose otherwise. */
  folderWait: FolderWait,
})
export type AppSettings = typeof AppSettings.Type

/** How a finished task ended, which its folder's wait goes by. */
export const FolderKind = Schema.Literals(['merged', 'done', 'abandoned', 'review'])
export type FolderKind = typeof FolderKind.Type

/**
 * Why a finished task's folder stays though Clean up runs or its wait is
 * up: changes in it not committed, a change's commits pushed nowhere,
 * something running from it, opened in an editor from Althar within the
 * day, or git couldn't say what is in it. The person can still remove it by
 * hand, but while something runs from it.
 */
export const FolderHold = Schema.Literals(['uncommitted', 'unpushed', 'running', 'opened', 'unreadable'])
export type FolderHold = typeof FolderHold.Type

/**
 * What holds a finished task's folder, the gravest where several do:
 * something running from it, then what would be lost with it, then its
 * being opened lately; and how many of what (files not committed, commits
 * pushed nowhere).
 */
export const FolderHeld = Schema.Struct({ why: FolderHold, count: Schema.NullOr(Schema.Int) })
export type FolderHeld = typeof FolderHeld.Type

/** A finished task's folder still on this computer: its task, how and when it ended, its size, and what holds it, if anything. */
export const FinishedFolder = Schema.Struct({
  taskId: Schema.String,
  threadId: Schema.String,
  title: Schema.String,
  project: Schema.String,
  kind: FolderKind,
  settledAt: Schema.String,
  /** What removing it frees, in bytes, its repositories' folders together: what their files hold that nothing outside them shares, not clones or hardlinks of a package manager's store; null until measured. */
  bytes: Schema.NullOr(Schema.Number),
  /** Why it stays; null where nothing holds it. */
  held: Schema.NullOr(FolderHeld),
})
export type FinishedFolder = typeof FinishedFolder.Type

/** Finished tasks' folders on this computer, and the disk they are on. */
export const TaskFolders = Schema.Struct({
  /** The disk the folders are on, in bytes: its size and what is used; null where it couldn't be read. */
  disk: Schema.NullOr(Schema.Struct({ total: Schema.Number, used: Schema.Number })),
  /** Every finished task's folder still here, the latest settled first. */
  folders: Schema.Array(FinishedFolder),
  /** Some sizes are still being measured; the feed says once they are (`folders`). */
  measuring: Schema.Boolean,
})
export type TaskFolders = typeof TaskFolders.Type

/** A place Althar keeps data, by the id the window asks for it with (About › Storage). */
export const PLACES = ['profile', 'logs', 'worktrees'] as const
export const PlaceId = Schema.Literals(PLACES)
export type PlaceId = typeof PlaceId.Type

/** What measuring a place came to: bytes (approximate where the time was up, a lower bound too where entries couldn't be read), or that it isn't there, or couldn't be read. */
export const StorageSize = Schema.Union([
  Schema.Struct({ state: Schema.Literal('done'), bytes: Schema.Number, approximate: Schema.Boolean, unreadable: Schema.Int }),
  Schema.Struct({ state: Schema.Literal('missing') }),
  Schema.Struct({ state: Schema.Literal('failed') }),
])
export type StorageSize = typeof StorageSize.Type

/** What removing finished tasks' folders freed, in bytes, as they were measured just before they went; and how many it couldn't remove. */
export const FoldersFreed = Schema.Struct({ freed: Schema.Number, failed: Schema.Int })
export type FoldersFreed = typeof FoldersFreed.Type

export const Status = Schema.Struct({
  apiVersion: Schema.Number,
  appVersion: Schema.String,
  agents: Schema.Array(AgentStatus),
})
export type Status = typeof Status.Type

/** A project's ink: the colour its mark is drawn in, chosen when it was made and kept until the person picks another. */
export const ProjectInk = Schema.Literals([
  'clay',
  'ochre',
  'sand',
  'olive',
  'moss',
  'teal',
  'slate',
  'indigo',
  'plum',
  'rose',
  'brick',
  'umber',
])
export type ProjectInk = typeof ProjectInk.Type

export const ProjectSummary = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  slug: Schema.String,
  ink: ProjectInk,
  /** When a task of it was last made or settled; null before it had one. */
  lastWorkAt: Schema.NullOr(Schema.String),
  repository: Schema.NullOr(Schema.String),
  /** The repositories its tasks may change, by name, the first first. */
  repositories: Schema.Array(Schema.String),
  /** The folder its tasks' worktrees are in on this Mac; null before it has had a task. */
  worktrees: Schema.NullOr(Schema.String),
  tasks: Schema.Number,
  /** Sessions working now. */
  running: Schema.Number,
  /** What waits on the person there, each thing once, as its board's Needs you counts it (`waitingOn`). */
  yours: Schema.Number,
  /** Tasks under way: a step running, or held until an agent's usage limit resets. */
  working: Schema.Number,
  /** When an agent reaches its usage limit: its work moves on to the next free agent, waits for the reset, or asks the person. */
  usageLimit: UsageLimit,
  /** Whether work moves on to an agent's next account here when one runs out (ADR-012): off unless the person turned it on. */
  rotateAccounts: Schema.Boolean,
  /** The accounts each agent may use here, by agent; null for every one. */
  onlyAccounts: Schema.NullOr(Schema.Record(Schema.String, Schema.Array(Schema.String))),
  /** The thread of its conversation with the coordinator: what opens a call of the coordinator's there. */
  coordinatorThreadId: Schema.optional(Schema.NullOr(Schema.String)),
})
export type ProjectSummary = typeof ProjectSummary.Type

export const ProjectList = Schema.Struct({
  cursor: Cursor,
  position: Schema.optional(FeedPosition),
  projects: Schema.Array(ProjectSummary),
})

/** Where issues are filed on a tracker, by its own id and its name: a Linear team, a Jira project, a Trello list, a repository. */
export const TrackerContainer = Schema.Struct({
  id: Schema.String,
  /** A short name a person may type for it, where the tracker has one: a team's key (MER). */
  key: Schema.NullOr(Schema.String),
  name: Schema.String,
})
export type TrackerContainer = typeof TrackerContainer.Type

/**
 * The tracker a project is bound to (ADR-059): one connection, and where its
 * issues are filed there, null to be asked. Its drafts go there unless
 * another is named, its issues are listed from it alone, and a bare key is
 * looked for there first.
 */
export const ProjectTracker = Schema.Struct({
  connectionId: Schema.String,
  container: Schema.NullOr(Schema.Struct({ id: Schema.String, name: Schema.String })),
  /** Where it was bound to a connection removed since and not made again: its service and server, and the workspace it reached. */
  gone: Schema.optional(
    Schema.NullOr(Schema.Struct({ product: Schema.String, webUrl: Schema.String, workspace: Schema.NullOr(Schema.String) })),
  ),
})
export type ProjectTracker = typeof ProjectTracker.Type

/** What a repository is to its project. The runtime's vocabulary, said again here, as the contract stands alone. */
export const RepositoryRole = Schema.Literals(['service', 'frontend', 'infrastructure', 'library', 'docs', 'other'])
export type RepositoryRole = typeof RepositoryRole.Type

/**
 * Where a fork's tasks' work goes: pull requests on the repository it was
 * forked from, from the fork's branches; on the fork; or, where its host says
 * the person can push there, branches and pull requests both on the
 * repository it was forked from (ADR-085).
 */
export const ChangeTarget = Schema.Literals(['upstream', 'fork', 'upstream_branch'])
export type ChangeTarget = typeof ChangeTarget.Type

/** A code host or tracker Althar connects to. Cloud and Data Center are separate products. */
export const Product = Schema.Literals([
  'github',
  'gitlab',
  'bitbucket_cloud',
  'bitbucket_dc',
  'linear',
  'jira_cloud',
  'jira_dc',
  'trello',
  'clickup',
])
export type Product = typeof Product.Type

/**
 * Where a repository's work goes: the code host its remote is on, its path
 * there, and who Althar reaches it as. A host Althar doesn't know is named
 * by its address alone.
 */
export const RepositoryHost = Schema.Struct({
  /** The code host, where Althar knows it; null for one it doesn't. */
  product: Schema.NullOr(Product),
  /** As the page says it: GitHub; or, for a host Althar doesn't know, its address, git.example.com. */
  name: Schema.String,
  /** A company's own server, by its address, where the host isn't the hosted service: gitlab.example.com. */
  instance: Schema.NullOr(Schema.String),
  /** Its path there: meridian/app. A fork's is the fork's. */
  path: Schema.String,
  /** Its page there; null on a host Althar doesn't know. */
  url: Schema.NullOr(Schema.String),
  /** Who Althar is signed in as there, and whether that sign-in still works; null where it isn't connected. */
  account: Schema.NullOr(Schema.Struct({ login: Schema.String, state: Schema.Literals(['ready', 'reauth_required']) })),
})
export type RepositoryHost = typeof RepositoryHost.Type

/** One of a project's repositories, as this Mac has it. */
/** A repository's setup (ADR-080): the ignored files to copy from the person's checkout, from its root, and the commands that get a task's folder ready, in order. */
export const RepositorySetup = Schema.Struct({
  copy: Schema.Array(Schema.String),
  commands: Schema.Array(Schema.String),
})
export type RepositorySetup = typeof RepositorySetup.Type

/** A repository's kept setup as the settings show it: who has it as it is, a lead who recorded it or the person who edited it (an agent asks before replacing the person's). */
export const KeptSetup = Schema.Struct({ ...RepositorySetup.fields, by: Schema.Literals(['agent', 'person']) })
export type KeptSetup = typeof KeptSetup.Type

export const ProjectRepository = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  /** Its root on this Mac; null where this Mac has none. */
  path: Schema.NullOr(Schema.String),
  /** The folder inside it the project is about, such as one package of a monorepo; null for all of it. */
  folder: Schema.NullOr(Schema.String),
  /** The branch checked out there. */
  branch: Schema.NullOr(Schema.String),
  /** Where its work goes, from its `origin` (else its first remote); null with no remote, or one that is a folder. */
  host: Schema.NullOr(RepositoryHost),
  role: RepositoryRole,
  /**
   * The fork it is, as its host says, else as its remotes' names say (an `upstream` beside `origin`), by each one's path on its
   * host, and where its work goes; the clone's remote the repository it was forked from is on, by whatever name, null where none
   * is, which AddParentRemote adds; whether its host says the person can push to the repository it was forked from, null where
   * Althar couldn't ask; and whether Althar offers, once, to push its tasks' branches there now that they can (ADR-085).
   */
  fork: Schema.NullOr(
    Schema.Struct({
      fork: Schema.String,
      upstream: Schema.String,
      remote: Schema.NullOr(Schema.String),
      by: Schema.Literals(['host', 'names']),
      target: ChangeTarget,
      canPush: Schema.NullOr(Schema.Boolean),
      offer: Schema.Boolean,
    }),
  ),
  /** Tasks under way that change it: they keep it if it is left out. */
  tasks: Schema.Number,
  /** How each new task's folder of it gets ready (ADR-080): the files copied from the checkout here, and the commands; null until a lead records it. */
  setup: Schema.NullOr(KeptSetup),
  /** Its default branch, as its remote says: main. */
  defaultBranch: Schema.optional(Schema.String),
  /** The branch new tasks work toward there, where it isn't the default (ADR-093): release/0.8.0; null or absent for the default. */
  workToward: Schema.optional(Schema.NullOr(Schema.String)),
  /** Its remote's branches, as this Mac last fetched them, its default first: what Work toward offers. */
  branches: Schema.optional(Schema.Array(Schema.String)),
})
export type ProjectRepository = typeof ProjectRepository.Type

/** A git repository found where a folder was opened. */
export const FoundRepository = Schema.Struct({
  /** Its root on this Mac. */
  path: Schema.String,
  /** The folder inside it the project would be about, such as one package of a monorepo; null for all of it. */
  folder: Schema.NullOr(Schema.String),
  name: Schema.String,
  /** The branch checked out there, or null when none is. */
  branch: Schema.NullOr(Schema.String),
  /** Its first remote, without any password in it; null when it has none. */
  remote: Schema.NullOr(Schema.String),
  /** Whether it has a commit yet: false for one just made with `git init`, which a task can't branch from. */
  commits: Schema.optional(Schema.Boolean),
})
export type FoundRepository = typeof FoundRepository.Type

/** A repository not made yet, in a folder the person chose: its folder's name, and its path on this computer. */
export const PlacedRepository = Schema.Struct({
  /** Its folder's name, from the project's: northwind-ops. */
  name: Schema.String,
  path: Schema.String,
})
export type PlacedRepository = typeof PlacedRepository.Type

/** A repository just made: its root, and the grant a project is opened with it by. */
export const MadeRepository = Schema.Struct({
  grant: Schema.String,
  path: Schema.String,
})
export type MadeRepository = typeof MadeRepository.Type

/** What making a folder ready to be a project's repository did: started git in it, made its first commit, or nothing; on which branch. */
export const PreparedFolder = Schema.Struct({
  did: Schema.Literals(['started', 'committed', 'nothing']),
  /** The repository's root: the folder, or the repository it is in. */
  path: Schema.String,
  branch: Schema.String,
  /** The files its first commit has, where one was made. */
  files: Schema.Number,
})
export type PreparedFolder = typeof PreparedFolder.Type

/** A repository on a connected code host, for choosing one to clone. */
export const HostRepository = Schema.Struct({
  /** As its host names it, by its parts: northwind, app. */
  path: Schema.Array(Schema.String),
  description: Schema.NullOr(Schema.String),
  private: Schema.Boolean,
  /** When it was last pushed to, as an ISO time; null where the host doesn't say. */
  pushedAt: Schema.NullOr(Schema.String),
  webUrl: Schema.String,
  archived: Schema.Boolean,
})
export type HostRepository = typeof HostRepository.Type

/**
 * Whether a code host's connection lists every repository its account has,
 * or fewer, as it was let reach them: a token made for some, an app
 * installed on some. `url` is where it is let reach more, where known.
 */
export const HostReach = Schema.Struct({
  limited: Schema.NullOr(
    Schema.Struct({
      by: Schema.Literals(['token', 'app']),
      url: Schema.NullOr(Schema.String),
      /** The one owner a token is for, whose repositories it was given some or all of; null where it isn't one owner's, or unknown. */
      owner: Schema.NullOr(Schema.String),
    }),
  ),
})
export type HostReach = typeof HostReach.Type

/** Where a connection's account can make a repository: itself, an organization, a group, a workspace or a project. */
export const RepositoryOwner = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  kind: Schema.Literals(['user', 'organization', 'group', 'workspace', 'project']),
})
export type RepositoryOwner = typeof RepositoryOwner.Type

/** A repository cloned onto this computer: the grant of its folder, for OpenProject, and where it is. */
export const ClonedRepository = Schema.Struct({
  grant: Schema.String,
  path: Schema.String,
})
export type ClonedRepository = typeof ClonedRepository.Type

/** A project's repository put on a host: as the host names it, its page, and the branch pushed. */
export const PublishedRepository = Schema.Struct({
  remote: Schema.String,
  webUrl: Schema.String,
  branch: Schema.String,
})
export type PublishedRepository = typeof PublishedRepository.Type

/**
 * What opening a folder would make, read before anything is: a repository, a
 * folder inside one, or a folder holding several, one level down. Reading it
 * changes nothing there.
 */
export const FolderReading = Schema.Struct({
  kind: Schema.Literals(['repository', 'inside', 'folder']),
  /** The project's name, unless the person gives another: the folder's. */
  name: Schema.String,
  repositories: Schema.Array(FoundRepository),
  /** The project it already is, when it was opened before. */
  project: Schema.NullOr(Schema.Struct({ id: Schema.String, name: Schema.String })),
  /** A folder that isn't a repository: whether it has nothing in it but what is hidden, as .DS_Store is. */
  empty: Schema.optional(Schema.Boolean),
  /** A folder that isn't a repository: where it is, as git would be started in it. */
  path: Schema.optional(Schema.String),
})
export type FolderReading = typeof FolderReading.Type

/** A repository found on a home's disk where people keep code, by the grant it opens by and where it is as the person knows it (~/code/site). */
export const HomeRepository = Schema.Struct({
  grant: Schema.String,
  name: Schema.String,
  where: Schema.String,
  /** The branch checked out, or null where none is. */
  branch: Schema.NullOr(Schema.String),
  /** When it was last worked on, as ms since the epoch. */
  worked: Schema.Number,
})
export type HomeRepository = typeof HomeRepository.Type

/**
 * Where on a home a new project's code can come from and go, as the home
 * finds it, for a window that can't show its folder picker there: the
 * repositories in the usual places (~/code, ~/projects and the like), newest
 * work first, and the folder a clone or a new repository goes in. Each by a
 * grant the home made, so the window still names no path of its own.
 */
export const HomeFolders = Schema.Struct({
  /** The places looked in that there are, as the person knows them. */
  lookedIn: Schema.Array(Schema.String),
  repositories: Schema.Array(HomeRepository),
  /** Where a clone or a new repository goes: the folder most of those found are in, else the usual one, made when first used. */
  place: Schema.Struct({ grant: Schema.String, where: Schema.String }),
})
export type HomeFolders = typeof HomeFolders.Type

/** What a home's computer is, as it says when asked: for the window to say what it's on. */
export const Machine = Schema.Struct({
  /** As the system names itself: Ubuntu 24.04.1 LTS, macOS 26.1. */
  system: Schema.String,
  cores: Schema.Int,
  /** In bytes. */
  memory: Schema.Number,
  /** The room on the disk projects go on, in bytes; null where it can't be read. */
  disk: Schema.NullOr(Schema.Struct({ free: Schema.Number, size: Schema.Number })),
  /** git's version (2.43.0), or null where it isn't installed. */
  git: Schema.NullOr(Schema.String),
})
export type Machine = typeof Machine.Type

/** The kinds of request a project's rules can have ask the person, or refuse (ADR-013). */
export const RuleKind = Schema.Literals(['default-branch', 'force-push', 'many-branches', 'delete-branch', 'deploy', 'outside', 'speak'])
export type RuleKind = typeof RuleKind.Type

/** Each kind of request in words, as an always answer keeps it: "Always allow ___", in the window and on the home's page. */
export const ruleKindWords = {
  'default-branch': 'pushes to the default branch',
  'force-push': 'force pushes',
  'many-branches': 'pushes of every branch, tags or a pattern of branches',
  'delete-branch': 'deleting branches that aren’t the task’s',
  deploy: 'deploying and publishing',
  outside: 'writing outside the task’s worktree',
  speak: 'posting for you',
} as const satisfies Record<RuleKind, string>

/**
 * A command the person named: asked about, refused, or let through without
 * asking (ADR-018). By how it starts (`npm publish`, `terraform *`), or, with
 * `match: 'exact'`, as this whole line.
 */
export const CommandRule = Schema.Struct({
  pattern: Schema.String,
  decision: Schema.Literals(['ask', 'never', 'allow']),
  match: Schema.optional(Schema.Literals(['prefix', 'exact'])),
})
export type CommandRule = typeof CommandRule.Type

/** How far an "always" answer to a permission reaches (ADR-018): this exact command, commands that start the same way, or the kind it is. */
export const AlwaysScope = Schema.Literals(['exact', 'prefix', 'kind'])
export type AlwaysScope = typeof AlwaysScope.Type

/** The decision presented in a security-key ceremony for a restricted HTTPS client. */
export const PermissionApproval = Schema.Struct({
  commandId: CommandId,
  attentionId: Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(128)),
  decision: Schema.Literals(['allow', 'reject']),
  reason: Schema.optionalKey(Schema.String.check(Schema.isMaxLength(1000))),
  always: Schema.optionalKey(AlwaysScope),
})
export type PermissionApproval = typeof PermissionApproval.Type

/** What let a request through without asking: a kind the project always allows, or one of its command rules. */
export const AllowedBy = Schema.Union([
  Schema.Struct({ kind: RuleKind }),
  Schema.Struct({ pattern: Schema.String, match: Schema.Literals(['prefix', 'exact']) }),
])
export type AllowedBy = typeof AllowedBy.Type

/** A name pattern a repository's docs spell out, and the doc, by its path in the repository. */
export const FoundPattern = Schema.Struct({ pattern: Schema.String, from: Schema.String })
export type FoundPattern = typeof FoundPattern.Type

/** What one of a project's repositories says of its pull requests, on its default branch: where Althar's names come from without a rule. */
export const RepositoryConventions = Schema.Struct({
  repository: Schema.String,
  /** How its docs say branches and titles are named; null where they don't, and Althar names them its own way. */
  branch: Schema.NullOr(FoundPattern),
  title: Schema.NullOr(FoundPattern),
  /** Its pull request template, by its path; null without one. */
  template: Schema.NullOr(Schema.String),
})
export type RepositoryConventions = typeof RepositoryConventions.Type

/** What the person added to a list Althar works out for a project, and took from it. */
export const SandboxEdits = Schema.Struct({ added: Schema.Array(Schema.String), removed: Schema.Array(Schema.String) })
export type SandboxEdits = typeof SandboxEdits.Type

/**
 * What a project's leads' sandboxes let through from the start: commands
 * they run outside it rather than failing inside it first, and hosts they
 * reach without asking. Each list is what Althar works out from the project,
 * with the person's edits; a command still meets the rules, and the hosts
 * apply only while the rules let the rest through.
 */
export const SandboxReachView = Schema.Struct({
  /** Commands by how they start: `bunx playwright`, `bun run test:e2e`. */
  commands: Schema.Array(Schema.String),
  /** Hosts by name: `github.com`, `registry.npmjs.org`. */
  hosts: Schema.Array(Schema.String),
  /** What the person changed of each, kept over what is worked out later. */
  edits: Schema.Struct({ commands: SandboxEdits, hosts: SandboxEdits }),
})
export type SandboxReachView = typeof SandboxReachView.Type

/**
 * What an ask or a refusal is counted as (ADR-071): one of the project's
 * kinds, what the rules can't read (`unclear`), a command the project named,
 * credentials and keys, the code host, what a role that only reads may not
 * do, and the rest.
 */
export const TallyKind = Schema.Literals([
  'default-branch',
  'force-push',
  'many-branches',
  'delete-branch',
  'deploy',
  'outside',
  'unclear',
  'command',
  'credentials',
  'code-host',
  'reader',
  'other',
])
export type TallyKind = typeof TallyKind.Type

/**
 * How one kind went over the last 14 days, for leads and the coordinator:
 * how often it asked the person and how often they allowed it, how often it
 * was refused, and how often the agent carried on in the same turn after
 * one it wasn't allowed (`workedAround`), which says it found another way.
 */
export const KindTally = Schema.Struct({
  kind: TallyKind,
  asked: Schema.Number,
  allowed: Schema.Number,
  refused: Schema.Number,
  workedAround: Schema.Number,
})
export type KindTally = typeof KindTally.Type

/** How far back a project's tally of asks and refusals goes. */
export const TALLY_DAYS = 14

/** A project's rules, as its rules screen shows them. */
/** Skill and OpenSpec files in a project's repositories: three separate permissions, each off until the person turns it on. */
export const RepositoryFilesSetting = Schema.Struct({
  /** Althar may write its managed skills into the repository's native skill folders when a task asks it to. */
  writeSkills: Schema.Boolean,
  /** OpenSpec artifacts may live in, and be versioned with, the repository. */
  writeOpenSpec: Schema.Boolean,
  /** Changes under the protected skill folders and `openspec/` may be pushed; never follows from either write setting. */
  pushProtected: Schema.Boolean,
})
export type RepositoryFilesSetting = typeof RepositoryFilesSetting.Type

/** A bot a project's leads may hear (code-hosts § Review and triage bots): its account on the host, and what it is called. */
export const TrustedBot = Schema.Struct({
  /** In small letters: `coderabbitai[bot]`. */
  login: Schema.String,
  /** CodeRabbit. */
  name: Schema.String,
})
export type TrustedBot = typeof TrustedBot.Type

export const ProjectRulesView = Schema.Struct({
  projectId: Schema.String,
  /** Which revision of the rules these are: a change that replaces a list names it, so one made meanwhile isn't lost. */
  revision: Schema.Number,
  /**
   * What no rule keeps: allowed (`rules`), judged by the coordinator (`coordinator`), or asked about (`ask`).
   * While everything is allowed, what comes back once it isn't.
   */
  permissions: Schema.Literals(['rules', 'coordinator', 'ask']),
  /** Everything is allowed, what always asks included: only what can't be undone from the task still asks (ADR-067), and `never` holds. */
  allowEverything: Schema.Boolean,
  alwaysAsk: Schema.Array(RuleKind),
  never: Schema.Array(RuleKind),
  /** The kinds let through without asking, short of what always asks or is never allowed (ADR-018). */
  alwaysAllow: Schema.Array(RuleKind),
  commands: Schema.Array(CommandRule),
  /** How a task ends when its plan doesn't say; null: a draft pull request where Althar is connected to the host, else its branch. */
  end: Schema.NullOr(Schema.Literals(['draft', 'ready', 'none'])),
  /** Where new tasks start: a worktree of their own, or Local, in each repository's checkout here (ADR-091). */
  worksIn: WorksIn,
  /** Whether a task's lead resolves a conflict with its default branch on its own, without the person asking it. */
  resolveConflicts: Schema.Boolean,
  /** Whether a lead's commits go up to its task's open pull request on their own as its turn ends, whoever has looked (ADR-072). */
  pushCommits: Schema.Boolean,
  /** Whether a task's screenshots go in a comment on its open pull request on their own, kept as Outputs shows them (ADR-077). */
  postScreenshots: Schema.Boolean,
  /** The bots whose comments and reviews its leads hear, as findings framed as data (code-hosts § Review and triage bots), by their accounts; none unless trusted. */
  trustedBots: Schema.Array(TrustedBot),
  /** Review and triage bots Althar recognised on its tasks' pull requests that aren't trusted yet, the latest first. */
  suggestedBots: Schema.Array(TrustedBot),
  leadsReachWeb: Schema.Boolean,
  usageLimit: UsageLimit,
  rotateAccounts: Schema.Boolean,
  accountStrategy: AccountStrategy,
  onlyAccounts: Schema.NullOr(Schema.Record(Schema.String, Schema.Array(Schema.String))),
  /** The person's patterns for branches and titles (`names.ts`), over what each repository says; null without one. */
  branchPattern: Schema.NullOr(Schema.String),
  titlePattern: Schema.NullOr(Schema.String),
  /** Whether a task's issue is moved along with it: to its tracker's In Progress as it starts, In Review and Done with its pull request. */
  moveIssues: Schema.Boolean,
  /** Whether a task's pull request is linked on its issue as it opens: an attachment, a remote link, or a comment on ClickUp. */
  linkIssues: Schema.Boolean,
  /** What a small change's review after it merges brings back to the person: only major findings, any, or no review at all. */
  afterMergeReview: AfterMergeRule,
  /** Whether skill and OpenSpec files may be written to, committed in, or pushed from the project's repositories; each off unless turned on. */
  repositoryFiles: RepositoryFilesSetting,
  /** What each of the project's repositories says, in the project's order. */
  conventions: Schema.Array(RepositoryConventions),
  /** What its leads' sandboxes let through from the start. */
  sandbox: SandboxReachView,
  /** Each kind that asked or was refused in the last `TALLY_DAYS` days, the most first (ADR-071). */
  tally: Schema.Array(KindTally),
})
export type ProjectRulesView = typeof ProjectRulesView.Type

/**
 * One of a project's notes (ADR-031): a decision the person made in
 * conversation that the code doesn't show, which every coordinator session
 * starts with. The coordinator keeps them; the person sees them in the
 * project's settings, and drops what no longer holds.
 */
export const ProjectNote = Schema.Struct({
  id: Schema.String,
  body: Schema.String,
  createdAt: Schema.String,
  keptBy: Schema.Literals(['coordinator', 'person']),
})
export type ProjectNote = typeof ProjectNote.Type

/** How long a note may be: a decision, in a sentence or two. */
export const NOTE_LENGTH = 300
export type ProjectList = typeof ProjectList.Type

export const TaskSummary = Schema.Struct({
  id: Schema.String,
  projectId: Schema.String,
  title: Schema.String,
  slug: Schema.String,
  threadId: Schema.String,
  state: Schema.String,
  branch: Schema.NullOr(Schema.String),
  /** The agent working on it now, if one is. */
  agentId: Schema.NullOr(Schema.String),
  waiting: Schema.Number,
  createdAt: Schema.String,
})
export type TaskSummary = typeof TaskSummary.Type

export const TaskList = Schema.Struct({ cursor: Cursor, position: Schema.optional(FeedPosition), tasks: Schema.Array(TaskSummary) })
export type TaskList = typeof TaskList.Type

/* ---- Code hosts and trackers (docs/architecture/06) ---- */

/** A person's sign-in to a code host or tracker, on this Mac. */
export const ConnectionSummary = Schema.Struct({
  id: Schema.String,
  product: Product,
  /** The product's name: GitHub, Linear. */
  name: Schema.String,
  /** The instance: https://github.com, or a company's own server. */
  webUrl: Schema.String,
  account: Schema.Struct({ login: Schema.String, name: Schema.NullOr(Schema.String) }),
  auth: Schema.Literals(['device_flow', 'pkce', 'token']),
  /** Ready, or its token stopped working and it needs signing in again. */
  state: Schema.Literals(['ready', 'reauth_required']),
  /**
   * The workspace its sign-in reaches, where it reaches only one (ADR-059):
   * Linear's, by the key its links carry and its name. Null, or left out,
   * where it reaches more, or isn't known yet.
   */
  workspace: Schema.optional(Schema.NullOr(Schema.Struct({ key: Schema.String, name: Schema.String }))),
})
export type ConnectionSummary = typeof ConnectionSummary.Type

/** A service as a person connects it: a product's Cloud and Data Center editions are one service. */
export const Service = Schema.Literals(['github', 'gitlab', 'bitbucket', 'linear', 'jira', 'trello', 'clickup'])
export type Service = typeof Service.Type

/** A product a person can connect, and how they sign in to it. */
export const ProductOption = Schema.Struct({
  product: Product,
  /** The service it is an edition of. */
  service: Service,
  name: Schema.String,
  host: Schema.Boolean,
  tracker: Schema.Boolean,
  /** The hosted service's address; null for one that only runs on a company's own server. */
  hostedUrl: Schema.NullOr(Schema.String),
  /** An instance on a company's own server can be connected, by its address. */
  selfHosted: Schema.Boolean,
  /** A sign-in reaches one of its workspaces, and another is connected beside it (ADR-059): Linear's. Left out for none. */
  workspaces: Schema.optional(Schema.Boolean),
  /** The service's own sign-in, in the browser, is set up here; otherwise a pasted token. */
  browserSignIn: Schema.Boolean,
  /** What a pasted token goes with: the account's email, or the API key it was made for. */
  tokenNeeds: Schema.NullOr(Schema.Literals(['email', 'key'])),
  /** What its tokens start with, to notice one on the clipboard; none where they have no mark of their own. */
  tokenPrefixes: Schema.Array(Schema.String),
  /** Where a token is made for the API key the person typed, with `{key}` where it goes. */
  tokenHelpForKey: Schema.NullOr(Schema.String),
  /** What a typed API key is checked against before it is sent: the first pattern it matches says what is wrong with it. */
  keyChecks: Schema.Array(Schema.Struct({ pattern: Schema.String, says: Schema.String })),
})
export type ProductOption = typeof ProductOption.Type

/** A project's repositories on an instance of a service, as their remotes name them. */
export const ConnectPlace = Schema.Struct({
  product: Product,
  /** The instance: https://github.com, or a company's own server. */
  webUrl: Schema.String,
  project: Schema.String,
  /** The remote that names it, as git calls it, where git was asked: origin. */
  remote: Schema.NullOr(Schema.String),
  /** The repositories' paths there: northwind/meridian-api. */
  repositories: Schema.Array(Schema.String),
})
export type ConnectPlace = typeof ConnectPlace.Type

export const ConnectionList = Schema.Struct({
  cursor: Cursor,
  position: Schema.optional(FeedPosition),
  connections: Schema.Array(ConnectionSummary),
  products: Schema.Array(ProductOption),
  /** Where the projects' code is, on the hosted services and on servers already connected. */
  places: Schema.Array(ConnectPlace),
})
export type ConnectionList = typeof ConnectionList.Type

/** A command-line tool's sign-in on this device, which Althar can take a copy of: gh's or glab's. */
export const CliSignIn = Schema.Struct({
  product: Product,
  webUrl: Schema.String,
  tool: Schema.Literals(['gh', 'glab']),
  /** Who it is signed in as there. */
  account: Schema.String,
  /** Its token's scopes, where the service says them. */
  scopes: Schema.NullOr(Schema.Array(Schema.String)),
})
export type CliSignIn = typeof CliSignIn.Type

/**
 * What connecting a service starts from: where its code is in the person's
 * projects (each server their remotes name asked what it is), the
 * command-line sign-ins on this device, the email the projects commit with,
 * and where a token is made on each instance, filled in for its places.
 */
export const ConnectGuide = Schema.Struct({
  service: Service,
  places: Schema.Array(ConnectPlace),
  clis: Schema.Array(CliSignIn),
  /** The email the projects' commits are made with, and the project whose git says it; null for git's own setting. */
  email: Schema.NullOr(Schema.Struct({ address: Schema.String, project: Schema.NullOr(Schema.String) })),
  tokenPages: Schema.Array(Schema.Struct({ product: Product, webUrl: Schema.String, url: Schema.String })),
})
export type ConnectGuide = typeof ConnectGuide.Type

/** What answered at an address the person typed, and where a token is made there. */
export const FoundServer = Schema.Struct({
  product: Schema.NullOr(Product),
  /** The address as a connection keeps it. */
  webUrl: Schema.String,
  /** Why nothing of the service's did: not an address, nothing answered, or something else did. */
  reason: Schema.NullOr(Schema.Literals(['invalid', 'unreachable', 'other'])),
  tokenPage: Schema.NullOr(Schema.String),
})
export type FoundServer = typeof FoundServer.Type

/** What Althar needs of a connection, each a line of its check. */
export const AccessNeed = Schema.Literals([
  'server',
  'site',
  'key',
  'account',
  'reach',
  'push',
  'changes',
  'checks',
  'issues',
  'read',
  'comment',
  'move',
])
export type AccessNeed = typeof AccessNeed.Type

/** Why a line of a check isn't ok, with what it names and the page that puts it right, where there is one. */
export const AccessReason = Schema.Union([
  Schema.Struct({ kind: Schema.Literal('refused') }),
  Schema.Struct({ kind: Schema.Literal('scope'), scope: Schema.String, url: Schema.NullOr(Schema.String) }),
  Schema.Struct({ kind: Schema.Literal('permission'), permission: Schema.String, url: Schema.NullOr(Schema.String) }),
  /** `names`: the repositories (owner/name) the account's role there keeps it from, where the service says which. */
  Schema.Struct({ kind: Schema.Literal('role'), role: Schema.NullOr(Schema.String), names: Schema.optional(Schema.Array(Schema.String)) }),
  Schema.Struct({ kind: Schema.Literal('unseen'), names: Schema.Array(Schema.String), url: Schema.NullOr(Schema.String) }),
  Schema.Struct({ kind: Schema.Literal('no_push'), names: Schema.Array(Schema.String), url: Schema.NullOr(Schema.String) }),
  Schema.Struct({ kind: Schema.Literal('not_installed'), owner: Schema.String, url: Schema.NullOr(Schema.String) }),
  Schema.Struct({ kind: Schema.Literal('restricted'), owner: Schema.String }),
  Schema.Struct({ kind: Schema.Literal('sso'), owner: Schema.String, url: Schema.String }),
  Schema.Struct({ kind: Schema.Literal('no_check_runs'), url: Schema.String }),
  Schema.Struct({ kind: Schema.Literal('unreadable') }),
  Schema.Struct({ kind: Schema.Literal('failed'), message: Schema.String }),
])
export type AccessReason = typeof AccessReason.Type

export const AccessLine = Schema.Struct({
  need: AccessNeed,
  state: Schema.Literals(['ok', 'no', 'unknown']),
  /** What was found, in the service's words: a login, an owner, a role, a host. */
  fact: Schema.NullOr(Schema.String),
  /** How many, where the fact is a count: boards, teams, projects. */
  count: Schema.NullOr(Schema.Number),
  reason: Schema.NullOr(AccessReason),
  /** Each repository it asked on its own, with its outcome and why: what a project's card says of its own repositories. */
  repositories: Schema.optional(
    Schema.Array(
      Schema.Struct({
        path: Schema.String,
        state: Schema.Literals(['ok', 'no', 'unknown']),
        reason: Schema.NullOr(AccessReason),
        /** Whether the service said the account itself may push there; null where it didn't say. */
        accountPush: Schema.optional(Schema.NullOr(Schema.Boolean)),
      }),
    ),
  ),
})
export type AccessLine = typeof AccessLine.Type

/** What a connection can do, as its service says, asked when it is made and whenever the person asks again. */
export const ConnectionCheck = Schema.Struct({
  connectionId: Schema.String,
  lines: Schema.Array(AccessLine),
  /** When its token runs out, where the service says. */
  expiresAt: Schema.NullOr(Schema.String),
  /** An app's sign-in that renews itself. */
  renews: Schema.Boolean,
  /** Where the person's tokens for it are listed, to change one. */
  settings: Schema.String,
})
export type ConnectionCheck = typeof ConnectionCheck.Type

/** A sign-in under way: a code to type on the service's page, or a page to approve in the browser. */
export const SignInStart = Schema.Union([
  Schema.Struct({
    flowId: Schema.String,
    kind: Schema.Literal('device'),
    userCode: Schema.String,
    verificationUri: Schema.String,
    expiresAt: Schema.String,
  }),
  Schema.Struct({ flowId: Schema.String, kind: Schema.Literal('browser'), url: Schema.String }),
])
export type SignInStart = typeof SignInStart.Type

export const SignInState = Schema.Union([
  Schema.Struct({ state: Schema.Literal('waiting') }),
  Schema.Struct({ state: Schema.Literal('done'), connectionId: Schema.String }),
  Schema.Struct({
    state: Schema.Literal('ended'),
    reason: Schema.Literals(['denied', 'expired', 'failed']),
    message: Schema.String,
    /** Where Althar's app is installed, where that is what the sign-in lacked: the connection it would replace stays. */
    install: Schema.optional(Schema.String),
  }),
])
export type SignInState = typeof SignInState.Type

/** Where an issue stands: in the tracker's words, and as a category every tracker's statuses fall into. */
export const IssueStatus = Schema.Struct({
  name: Schema.String,
  category: Schema.Literals(['triage', 'backlog', 'todo', 'started', 'done', 'cancelled']),
})

/** An issue on a connected tracker, or in the project's repository. */
export const IssueSummary = Schema.Struct({
  product: Product,
  /** What it is read by again: its key, or owner/repo#12. */
  ref: Schema.String,
  key: Schema.String,
  title: Schema.String,
  url: Schema.String,
  status: IssueStatus,
  priority: Schema.NullOr(Schema.Struct({ level: Schema.String, name: Schema.String })),
  container: Schema.NullOr(Schema.String),
})
export type IssueSummary = typeof IssueSummary.Type

/** An issue a task came from: as last seen, and whether the task does only part of it, so its merge comments on it rather than closing it. */
export const TaskIssue = Schema.Struct({
  ...IssueSummary.fields,
  partOf: Schema.optional(Schema.Boolean),
  /** The id of the task's tie to it, which names it alone where two trackers share its key. Absent from a runtime before. */
  link: Schema.optional(Schema.String),
})
export type TaskIssue = typeof TaskIssue.Type

export const IssueList = Schema.Struct({ issues: Schema.Array(IssueSummary) })
export type IssueList = typeof IssueList.Type

/** A head's checks, summed up: how many passed, failed and still run, and which failed. */
export const ChecksSummary = Schema.Struct({
  outcome: Schema.Literals(['none', 'running', 'passed', 'failed']),
  passed: Schema.Number,
  failed: Schema.Number,
  running: Schema.Number,
  total: Schema.Number,
  failing: Schema.Array(Schema.String),
  /** Each check, by name, as it stands, with what it said of itself. */
  list: Schema.Array(
    Schema.Struct({
      name: Schema.String,
      state: Schema.Literals(['queued', 'running', 'passed', 'failed', 'skipped', 'cancelled', 'neutral']),
      summary: Schema.NullOr(Schema.String),
    }),
  ),
})
export type ChecksSummary = typeof ChecksSummary.Type

/** What a press that settled a card in Needs you did (DEV-173). */
export const OnePressAction = Schema.Literals(['merge', 'push', 'done', 'keep', 'resolve', 'carry_on', 'allow', 'reject'])
export type OnePressAction = typeof OnePressAction.Type

/** A task's pull request (GitLab's merge request), as last seen, in its host's words. */
/**
 * Where a task's screenshots stand on one of its pull requests (ADR-077):
 * none posted yet; posted, and as Outputs shows them now; or posted, with so
 * many changed since, or gone or new. `synced` where the project's rules
 * post them on their own as they change. The views the person left out of
 * it, by key (`screenshotsNow`), stay out whoever posts. The comment, once
 * there is one, and why the last try failed, where it did.
 */
export const ScreenshotsOnChange = Schema.Struct({
  standing: Schema.Literals(['unposted', 'posted', 'changed']),
  changed: Schema.Number,
  synced: Schema.Boolean,
  leftOut: Schema.Array(Schema.String),
  commentUrl: Schema.NullOr(Schema.String),
  failed: Schema.NullOr(Schema.String),
})
export type ScreenshotsOnChange = typeof ScreenshotsOnChange.Type

/**
 * One thing merging a change needs on its host, as it stands (DEV-204):
 * met, unmet (someone has something to do), waiting (on someone asked, or
 * something under way), or unknown, where the host doesn't say, never taken
 * as met. Each kind says what it is about, in numbers and names:
 *
 * - `checks`: its required checks, `have` of `need` passed; `who` those that
 *   failed, else those still to finish; `required` their names, where the host
 *   says which are (absent, every check counts); `apart`, the others, which
 *   don't hold it back;
 * - `approvals`: `have` of `need` (absent where the host doesn't say how
 *   many); `who` approved, or, waiting, who is asked;
 * - `code_owners`: a code owner's review, `who` it waits on;
 * - `changes_requested`: none outstanding, else `who` asked for them;
 * - `conversations`: all resolved, `have` of `need` where the host counts;
 * - `up_to_date`: has what its target has, `have` commits behind where not;
 * - `conflicts`, `draft`: no conflict with its target; not a draft;
 * - `pushed`: nothing of its lead's left to push, `have` commits where there
 *   is, waiting where they go up on their own, `said` where they wait for
 *   Ship; unmet too where its branch and it have parted;
 * - `signatures`: every commit signed, `have` not;
 * - `linear_history`: merged as a squash or rebase;
 * - `merge_queue`: merges through its branch's queue, waiting once in it;
 * - `other`: something else holds it back, in the host's words (`said`), or
 *   a rule Althar can't read.
 */
export const MergeNeed = Schema.Struct({
  kind: Schema.Literals([
    'checks',
    'approvals',
    'code_owners',
    'changes_requested',
    'conversations',
    'up_to_date',
    'conflicts',
    'draft',
    'pushed',
    'signatures',
    'linear_history',
    'merge_queue',
    'other',
  ]),
  state: Schema.Literals(['met', 'unmet', 'waiting', 'unknown']),
  have: Schema.optional(Schema.Number),
  need: Schema.optional(Schema.Number),
  who: Schema.optional(Schema.Array(Schema.String)),
  said: Schema.optional(Schema.String),
  required: Schema.optional(Schema.Array(Schema.String)),
  apart: Schema.optional(Schema.Struct({ passed: Schema.Number, failed: Schema.Array(Schema.String), running: Schema.Number })),
})
export type MergeNeed = typeof MergeNeed.Type

export const ChangeSummary = Schema.Struct({
  product: Product,
  number: Schema.Number,
  title: Schema.String,
  url: Schema.String,
  state: Schema.Literals(['open', 'merged', 'closed']),
  draft: Schema.Boolean,
  /** The host's words: pull request or merge request, PR or MR, # or !. */
  noun: Schema.String,
  short: Schema.String,
  prefix: Schema.String,
  repository: Schema.String,
  /** Its repository's folder here, which its files' paths start with in a task of several; null where it isn't known. */
  slug: Schema.NullOr(Schema.String),
  /**
   * The change of the task it is the pull request of (a task is a conversation plus parts, "A task holds as many changes as
   * it needs"): by its worktree's id, and its name where the task has several (null for its first, which the task's title
   * names). Absent where Althar can't tell, as for one it was only told of. `below`, for one stacked on another of the
   * task's changes whose pull request is still open, names that one (PR #714): Merge merges it first.
   */
  change: Schema.optional(
    Schema.Struct({
      id: Schema.String,
      name: Schema.NullOr(Schema.String),
      below: Schema.optional(Schema.String),
      /** The change it waits for to merge, without building on its code: its failing checks wait with it. */
      waitsFor: Schema.optional(Schema.String),
    }),
  ),
  additions: Schema.NullOr(Schema.Number),
  deletions: Schema.NullOr(Schema.Number),
  changedFiles: Schema.NullOr(Schema.Number),
  checks: Schema.NullOr(ChecksSummary),
  /** The branch it merges into, as last seen: main. Absent where Althar saw it before it kept this. */
  target: Schema.optional(Schema.String),
  /**
   * Whether its host says it conflicts with that branch, as last seen, so it
   * can't merge until its branch is brought up to date. Null or absent where
   * the host hasn't worked it out, or doesn't say.
   */
  conflicts: Schema.optional(Schema.NullOr(Schema.Boolean)),
  /** In its target branch's merge queue, where accepting it put it: its host merges it once the queue's checks pass. */
  queued: Schema.optional(Schema.Boolean),
  /** The commit at its head, as last seen: what accepting it merges, and nothing newer. */
  head: Schema.NullOr(Schema.String),
  /** Althar asks its host for news while the task is open. */
  listening: Schema.Boolean,
  /** The head of the task's branch here, for an open one: what pushing it pushes, and nothing newer. */
  localHead: Schema.NullOr(Schema.String),
  /** The task attached to a contributor’s branch with maintainer edits. */
  maintainerEdit: Schema.optional(Schema.Boolean),
  /** Commits on the task's branch here that aren't on it yet: the person pushes them once they've looked. */
  unpushed: Schema.Number,
  /**
   * Where its project's rules push the lead's commits on their own (ADR-072):
   * `held` null while those here go up as its lead's turn ends, so they are
   * nothing for the person to push; else why they wait for the person's push,
   * in a few words. Absent where every push is the person's, as for
   * commits made outside its lead's turn, which nothing pushes (DEV-173).
   * `ship` where they wait on a branch held for Ship, whatever the rules
   * say: Ship sends them up, after its review, and nothing else pushes
   * them, the person's Push included (a task is a conversation plus parts).
   */
  pushing: Schema.optional(Schema.Struct({ held: Schema.NullOr(Schema.String), ship: Schema.optional(Schema.Boolean) })),
  /**
   * Where the task's branch here no longer simply adds to it, so a plain
   * push would be refused; null while it does. `rewritten`: commits Althar
   * pushed were rewritten here, `local` new ones in place of `onPullRequest`
   * of its own. `moved`: it has commits pushed from elsewhere that the branch
   * doesn't, `onPullRequest` of them where they are here to count.
   */
  diverged: Schema.NullOr(
    Schema.Struct({
      kind: Schema.Literals(['rewritten', 'moved']),
      local: Schema.Number,
      onPullRequest: Schema.NullOr(Schema.Number),
    }),
  ),
  /**
   * Where the task's screenshots stand on it (ADR-077): the one comment that
   * shows them, as Outputs does. Absent where its host takes no pictures, or
   * it isn't open.
   */
  screenshots: Schema.optional(ScreenshotsOnChange),
  /**
   * What merging it needs, each as it stands, in order, for an open one
   * (DEV-204): its host's requirements as last read, with its checks, its
   * conflict, whether it is a draft and what is left to push. Absent where its
   * host doesn't read them, or hasn't yet.
   */
  needs: Schema.optional(Schema.Array(MergeNeed)),
  /** The host explicitly allows this viewer to merge without its queue; the action rechecks it. */
  canBypassQueue: Schema.optional(Schema.Boolean),
  /**
   * Merge when checks pass, for an open one: `waiting` while Althar's merge line has it, to merge at `head` once its checks
   * pass (through its host's queue, train or auto-merge where it has one), however it was asked for, or while a press of it
   * is on its way there; `sent_back` where the last press came back without merging, with why, until it is pressed again.
   * `press` names the press it answers (`MergeWhenGreen`'s `press`), where a press asked for it. Absent where neither.
   */
  whenGreen: Schema.optional(
    Schema.Struct({
      state: Schema.Literals(['waiting', 'sent_back']),
      head: Schema.optional(Schema.String),
      reason: Schema.optional(Schema.String),
      press: Schema.optional(Schema.String),
    }),
  ),
})
export type ChangeSummary = typeof ChangeSummary.Type

/**
 * What attaching a pull request to a task did (ADR-052): `attached`, the
 * task follows it now, its branch `started` from its head or not, `kept` of
 * its own commits on top; or `start`, where its branch isn't based on that
 * head, what starting from it would keep (`own`), for the person to say.
 */
export const Attachment = Schema.Struct({
  kind: Schema.Literals(['attached', 'start']),
  /** As the host says it: PR #185. */
  name: Schema.String,
  /** Its branch on its host, which the task's work goes to. */
  source: Schema.String,
  started: Schema.Boolean,
  kept: Schema.Number,
  own: Schema.Number,
})
export type Attachment = typeof Attachment.Type

/** What a task does when its steps are done: open a draft pull request, open one for review, or push its branch only. */
export const TaskEnd = Schema.Literals(['draft', 'ready', 'none'])
export type TaskEnd = typeof TaskEnd.Type

/** The address as the message has it, which can differ from the one the tracker or host gives (`url`); none on a link unfurled before it was kept. */
const Pasted = Schema.optional(Schema.String)

/** A link the person pasted, unfurled: an issue, or a pull request. */
export const Unfurl = Schema.Union([
  Schema.Struct({
    kind: Schema.Literal('issue'),
    product: Product,
    key: Schema.String,
    title: Schema.String,
    url: Schema.String,
    pasted: Pasted,
    status: IssueStatus,
    priority: Schema.NullOr(Schema.Struct({ level: Schema.String, name: Schema.String })),
    container: Schema.NullOr(Schema.String),
  }),
  Schema.Struct({
    kind: Schema.Literal('change'),
    product: Product,
    key: Schema.String,
    title: Schema.String,
    url: Schema.String,
    pasted: Pasted,
    state: Schema.Literals(['draft', 'open', 'merged', 'closed']),
    repository: Schema.String,
  }),
])
export type Unfurl = typeof Unfurl.Type

/* ---- A thread's items, each kind with its own content ---- */

/** A file a tool call touches, and the line, when it says. */
export const ToolLocation = Schema.Struct({ path: Schema.String, line: Schema.optional(Schema.Number) })

const itemFields = {
  id: Schema.String,
  sequence: Schema.Number,
  /** Which agent said it, for what agents say. */
  agentId: Schema.NullOr(Schema.String),
  /**
   * The model its turn ran on, as the runtime recorded it when the turn was given (DEV-154): a session's own
   * model is what it is on now, so a round read after a switch would otherwise take the new model's name.
   * Absent for what no agent wrote, and for threads from before the runtime kept it.
   */
  model: Schema.optional(Schema.NullOr(Schema.String)),
  createdAt: Schema.String,
  /** The turn it came in, by its delivery's id, where an agent's turn wrote it: what its line's time is read from (`TurnTime`). */
  turn: Schema.optional(Schema.String),
}

/**
 * A picture an agent handed back, in a message or a tool's result, or one
 * the person sent with a message: kept in the artifact store by its digest,
 * by which the window asks for its bytes, or not kept, saying why.
 */
export const Picture = Schema.Struct({
  /** Its SHA-256; null for one that wasn't kept. */
  digest: Schema.NullOr(Schema.String),
  mediaType: Schema.String,
  bytes: Schema.Number,
  width: Schema.NullOr(Schema.Number),
  height: Schema.NullOr(Schema.Number),
  /** What it is called, where the agent said. */
  name: Schema.NullOr(Schema.String),
  /** Why it wasn't kept: too large, a kind the window doesn't draw, or nowhere to keep it. */
  unkept: Schema.NullOr(Schema.Literals(['too_large', 'unsupported', 'unkept'])),
})
export type Picture = typeof Picture.Type

/** The most a picture's bytes can be: what the runtime keeps of one (`PICTURE_KEPT`). */
export const PICTURE_BYTES = 20 * 1024 * 1024

/** A kept picture's bytes, read by its digest (`ReadPicture`): what kind it is, and the bytes in base64. */
export const PictureBytes = Schema.Struct({
  mediaType: Schema.Literals(['image/png', 'image/jpeg', 'image/gif', 'image/webp']),
  bodyBase64: Schema.String.check(Schema.isMaxLength(Math.ceil(PICTURE_BYTES / 3) * 4)),
})
export type PictureBytes = typeof PictureBytes.Type

/**
 * An image the person sends with a message: its bytes, in base64, as the
 * window read them; or one Althar keeps already, by its digest, as when a
 * message waiting its turn is taken back to change and sent again. Its name
 * is its file's, where it had one. The runtime believes the bytes, not the
 * name: only PNG, JPEG, GIF and WebP are sent, each of at most
 * `MESSAGE_IMAGES.bytes`.
 */
export const SentImage = Schema.Union([
  Schema.Struct({ data: Schema.String, name: Schema.NullOr(Schema.String) }),
  Schema.Struct({ digest: Schema.String.check(Schema.isPattern(/^[0-9a-f]{64}$/)), name: Schema.NullOr(Schema.String) }),
])
export type SentImage = typeof SentImage.Type

/** The images sent with one message, in the order they show: at most `MESSAGE_IMAGES.count`. */
export const SentImages = Schema.Array(SentImage).check(Schema.isMaxLength(MESSAGE_IMAGES.count))

/**
 * A file or folder the person sends with a message: by the grant the app
 * gave for it as it was dropped, pasted or picked, the window never naming a
 * path; or one Althar keeps a copy of already, by that copy's id, as when a
 * message waiting its turn is taken back to change and sent again. Each is
 * copied where the thread's agent reads, and the prompt links the copy.
 */
export const SentFile = Schema.Union([Schema.Struct({ grant: Schema.String }), Schema.Struct({ kept: Schema.String })])
export type SentFile = typeof SentFile.Type

/** The files and folders sent with one message, in the order they show: at most `MESSAGE_FILES.count`. */
export const SentFiles = Schema.Array(SentFile).check(Schema.isMaxLength(MESSAGE_FILES.count))

/**
 * A file or folder the person sent with a message, as Althar copied it for
 * the agent: its name, what it is, how large (a folder, all its files, and
 * how many), and where the copy is, which the agent was sent a link to.
 */
export const AttachedFile = Schema.Struct({
  /** The copy's id, by which it is sent again (`SentFile`'s `kept`). */
  id: Schema.String,
  name: Schema.String,
  kind: Schema.Literals(['file', 'folder']),
  /** What it is, as its name says; null for a folder, or a name that says nothing. */
  mediaType: Schema.NullOr(Schema.String),
  bytes: Schema.Number,
  /** A folder's files, at every depth; null for a file. */
  entries: Schema.NullOr(Schema.Number),
  /** Where its copy is, in the thread's folder, for the agent to read. */
  path: Schema.String,
})
export type AttachedFile = typeof AttachedFile.Type

/** What the person said, and where it stands with the lead. */
export const UserMessageItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('user_message'),
  /** What they said, the links in it Althar could unfurl, and the images, files and folders they sent with it. */
  content: Schema.Struct({
    text: Schema.String,
    links: Schema.Array(Unfurl),
    pictures: Schema.Array(Picture),
    files: Schema.Array(AttachedFile),
    /** What they said of lines of the task's diff, each with the code it is on (decisions: desktop-app § Comments on the diff). */
    comments: Schema.optional(Schema.Array(SentLineComment)),
  }),
  input: Schema.NullOr(
    Schema.Struct({
      state: Schema.Literals(['queued', 'delivered', 'superseded', 'withdrawn']),
      interrupting: Schema.Boolean,
      /** A turn has taken this input, even if delivery to the agent is still pending. */
      claimed: Schema.optional(Schema.Boolean),
      /** Queued, and no agent is on its way to read it: the agent started for it couldn't start, and none has since. */
      unsent: Schema.optional(Schema.Boolean),
      /** Some of its words came from dictation: the agent was told it may have been misheard. Taken back, it goes back to the composer so. */
      dictated: Schema.optional(Schema.Boolean),
    }),
  ),
})

/** A file an agent wrote whole, or pointed at: by its path as it named it, never its contents. */
export const FileMention = Schema.Struct({
  path: Schema.String,
  how: Schema.Literals(['wrote', 'linked']),
  mediaType: Schema.NullOr(Schema.String),
  bytes: Schema.NullOr(Schema.Number),
  title: Schema.NullOr(Schema.String),
})
export type FileMention = typeof FileMention.Type

/** What a command printed, once it ended: whether it was kept (ReadOutput reads it), how much, and how many of its first lines weren't kept. */
export const CommandOutput = Schema.Struct({
  /** False when it printed nothing, or there was nowhere to keep it. */
  kept: Schema.Boolean,
  lines: Schema.Number,
  bytes: Schema.Number,
  dropped: Schema.Number,
  /** What the tool said of how it ended, where it failed or was stopped: its error, apart from what it printed. */
  error: Schema.NullOr(Schema.String),
})
export type CommandOutput = typeof CommandOutput.Type

/** What a message or a tool call handed back beside its words. */
const handedFields = {
  pictures: Schema.Array(Picture),
  files: Schema.Array(FileMention),
}

/**
 * What an agent said or thought, as far as the store has it, and the pictures and files it handed back as it spoke; and,
 * where the agent says (Codex), whether a message is its answer, ending its turn, or a word on the way.
 */
export const AgentTextItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literals(['agent_message', 'agent_thought']),
  content: Schema.Struct({ text: Schema.String, ...handedFields, answer: Schema.optional(Schema.Boolean) }),
})

/**
 * A tool call: what it is, how it stands, the command it runs and the files
 * it touches, without its raw input and output; and what it handed back:
 * pictures, files it wrote whole or pointed at, and, for a command that
 * ended, what it printed and its exit code.
 */
export const ToolCallItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('tool_call'),
  content: Schema.Struct({
    title: Schema.String,
    /** ACP's tool kind: read, edit, execute, and so on. */
    toolKind: Schema.String,
    /** ACP's status: pending, in_progress, completed or failed. */
    status: Schema.String,
    command: Schema.NullOr(Schema.String),
    /** A command as it reads at a glance (see BackgroundCommand); absent where it is not shortened or there is no command. */
    label: Schema.optional(Schema.String),
    locations: Schema.Array(ToolLocation),
    /** Refused when it asked: by the rules, the lead or the person. */
    declined: Schema.Boolean,
    /** For a refused call: who refused it, and the reason they gave where they gave one. */
    declinedBy: Schema.optional(Schema.Literals(['rules', 'coordinator', 'person'])),
    declinedWhy: Schema.optional(Schema.String),
    /** The agent asking the person something: its question stands in the thread in its place. */
    asks: Schema.optional(Schema.Boolean),
    /**
     * For a call to one of the person's MCP servers that failed because the server was down: which, and why, as its agent
     * reported the server's status (`needs-auth` for one not signed in, `failed` for one that didn't start). Signing in turns
     * the call to done.
     */
    server: Schema.optional(
      Schema.Struct({ name: Schema.String, down: Schema.Literals(['needs-auth', 'failed']), agentId: Schema.optional(Schema.String) }),
    ),
    /** Let through without asking by the project's allow rules, the first that did (ADR-018); absent otherwise. */
    allowedBy: Schema.optional(AllowedBy),
    /** The skills it loads, by the agent's own word (`reported`), or a read of their `SKILL.md`, where the agent has no such word. */
    skill: Schema.optional(Schema.Struct({ names: Schema.Array(Schema.String), reported: Schema.Boolean })),
    /**
     * A call to one of the person's MCP servers (ADR-097): the server and its
     * tool, whether it acts on the outside world or only reads, what it did in
     * a few words, the words it posted, and where to see what it did, read
     * from its result.
     */
    mcp: Schema.optional(
      Schema.Struct({
        server: Schema.String,
        tool: Schema.String,
        acts: Schema.Boolean,
        did: Schema.String,
        words: Schema.optional(Schema.String),
        link: Schema.optional(Schema.String),
      }),
    ),
    /** A search on the web, by its query, or a page the agent read, by its address without its query: what the thread shows of it. */
    web: Schema.optional(
      Schema.Union([
        Schema.Struct({ action: Schema.Literal('search'), query: Schema.String }),
        Schema.Struct({ action: Schema.Literal('fetch'), url: Schema.String }),
      ]),
    ),
    /**
     * A sub-agent the agent started: what it was asked to do, in a line, its
     * kind and model where the agent says, and the start of what it reported
     * back once it ended.
     */
    subAgent: Schema.optional(
      Schema.Struct({
        label: Schema.String,
        type: Schema.optional(Schema.String),
        model: Schema.optional(Schema.String),
        said: Schema.optional(Schema.String),
      }),
    ),
    /** The sub-agent's call that made it, by that call's item, where the agent says which (Claude Code): it stands under it. */
    parent: Schema.optional(Schema.String),
    ...handedFields,
    output: Schema.NullOr(CommandOutput),
    exit: Schema.NullOr(Schema.Number),
  }),
})

/** The agent's plan, as it last said it. */
export const PlanItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('plan'),
  content: Schema.Struct({ entries: Schema.Array(Schema.Struct({ content: Schema.String, status: Schema.String })) }),
})

/** One option of something an agent asks, by the value it wants back. */
export const QuestionChoice = Schema.Struct({
  value: Schema.String,
  label: Schema.String,
  /** What the agent says it implies. */
  note: Schema.optional(Schema.String),
})
export type QuestionChoice = typeof QuestionChoice.Type

/** One thing an agent asks the person, as a field of its form. */
export const QuestionField = Schema.Struct({
  id: Schema.String,
  question: Schema.String,
  /** A short name the agent gave it: "Database". */
  header: Schema.optional(Schema.String),
  /** A choice of the agent's options, words, a number, or yes or no. */
  type: Schema.Literals(['choice', 'text', 'number', 'boolean']),
  options: Schema.Array(QuestionChoice),
  /** Several options may be picked. */
  multiple: Schema.Boolean,
  /** Where the agent takes an answer in the person's own words beside a choice. */
  wordsField: Schema.optional(Schema.String),
  required: Schema.Boolean,
})
export type QuestionField = typeof QuestionField.Type

/** What the person said to one field: the options picked, by value, and any words of their own. */
export const FieldAnswer = Schema.Struct({
  values: Schema.Array(Schema.String),
  words: Schema.optional(Schema.String),
})
export type FieldAnswer = typeof FieldAnswer.Type

/**
 * A question an agent asked the person, where it was asked: open until they
 * answer it in place; then what they said. Withdrawn when the agent took it
 * back or its turn was stopped (`turn`), or its task was stopped (`task`).
 */
export const QuestionItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('question'),
  content: Schema.Struct({
    attentionId: Schema.String,
    /** What the agent said with it. */
    message: Schema.String,
    /** The agent's own tool call the question stands for; the thread shows the question in its place. */
    toolCallId: Schema.NullOr(Schema.String),
    fields: Schema.Array(QuestionField),
    state: Schema.Literals(['open', 'answered', 'withdrawn']),
    answers: Schema.NullOr(Schema.Record(Schema.String, FieldAnswer)),
    withdrawn: Schema.NullOr(Schema.Literals(['turn', 'task'])),
  }),
})

/** A failed check's log, as its arrival shows it: its end, or why there is none to read ("GitHub refused (401)"). */
export const CheckLogShown = Schema.Struct({
  name: Schema.String,
  url: Schema.NullOr(Schema.String),
  log: Schema.NullOr(Schema.String),
  missing: Schema.NullOr(Schema.String),
})
export type CheckLogShown = typeof CheckLogShown.Type

/**
 * Something the agent or Althar notes: a warning from the agent, or a change of scene, such as another agent taking over.
 * What Althar notes has a role, where it isn't news: `aside` for its own housekeeping along the way (a branch made, a
 * loop stopped), which a task's thread keeps with its lead's work; `relayed` for what the coordinator passed on to a
 * task's lead, written when the lead received it, which starts a round of the thread as what the person says does.
 */
export const NoticeItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('notice'),
  content: Schema.Struct({
    source: Schema.Literals(['agent', 'runtime']),
    severity: Schema.Literals(['info', 'warning', 'error']),
    title: Schema.String,
    description: Schema.NullOr(Schema.String),
    /** What the line is built on, kept apart from it: a host's raw answer, pretty-printed, drawn folded under "Details". */
    details: Schema.optional(Schema.String),
    /**
     * Words in the title that are links, by their label (#698, DEV-145): each is drawn as a link to its address. `at`, where
     * given, is where the label starts in the title, for a label that also stands earlier in it ("test" in "test / linux").
     */
    links: Schema.optional(Schema.Array(Schema.Struct({ label: Schema.String, url: Schema.String, at: Schema.optional(Schema.Number) }))),
    /** The failed checks the line names, such as the merge queue's: the end of each one's log, or why it couldn't be read, folded under it. */
    logs: Schema.optional(Schema.Array(CheckLogShown)),
    /**
     * How the thread draws it, where not as Althar's own line: an aside in the
     * work, what the coordinator relayed, or its task's folder going or coming
     * back, a line across the thread (ADR-056); the agent's context compacted,
     * a line with its summary behind it; or its turn interrupted by the person.
     * What was brought in from another tool, and where from, is Althar's own
     * line (`brought`, workspaces-and-runs, "Bringing in other tools' work").
     */
    role: Schema.optional(Schema.Literals(['aside', 'relayed', 'folder', 'compacted', 'interrupted', 'brought'])),
    /**
     * For the agent compacting its context (`compacted`): how it stands, the
     * summary it kept where it said one, and why it failed. Its description
     * says how far it took the context, where Althar knows.
     */
    compaction: Schema.optional(
      Schema.Struct({
        status: Schema.Literals(['in_progress', 'completed', 'failed', 'cancelled']),
        summary: Schema.optional(Schema.String),
        error: Schema.optional(Schema.String),
      }),
    ),
    /** A task the line is about, which it links to: one this task's lead started (ADR-097), once. */
    task: Schema.optional(Schema.Struct({ taskId: Schema.String, slug: Schema.String, title: Schema.String, threadId: Schema.String })),
    /**
     * For a line about an errand that merges, in its own thread: the errand, what of it is still to merge as the line is
     * said (each by its pull request, #1224, or its task's name while it has none, and what it waits for; nothing once it is
     * done or called off), and whether the line only says it
     * moved on (kept, a step done, resumed, done). Those fold into the merging line at the thread's foot; one that needs the
     * person (held, called off, failed) stays a line of its own.
     */
    errand: Schema.optional(
      Schema.Struct({
        id: Schema.String,
        quiet: Schema.Boolean,
        merges: Schema.Array(
          Schema.Struct({
            label: Schema.String,
            /** Its pull request, which tells it apart across repositories; null while it has none. */
            url: Schema.NullOr(Schema.String),
            /** Its task's id, where it has one. */
            task: Schema.NullOr(Schema.String),
            once: Schema.String,
          }),
        ),
      }),
    ),
    /**
     * A step of the work it marks, drawn as a stamped row of its own (a task is a conversation plus parts, "How it reads"): a
     * change started, by its name and branch, and what it works toward where that isn't the task's.
     */
    step: Schema.optional(
      Schema.Struct({
        /** A change started, shipped, merged, kept together with another, or dropped; or a helper its lead started (ADR-087). */
        kind: Schema.Literals(['new_change', 'shipped', 'merged', 'joined', 'dropped', 'helper']),
        name: Schema.String,
        /** Its branch; for one shipped or merged, its pull request as people say it (PR #714). */
        branch: Schema.String,
        /** What it works toward, where that isn't the task's: another change's branch it stacks on, or a branch of its own. */
        toward: Schema.NullOr(Schema.String),
        /** Who split the work: its lead or the coordinator on their own, or its lead's git; Keep them together and Drop it offer only then. */
        by: Schema.optional(Schema.Literals(['lead', 'coordinator', 'git', 'person'])),
        /** The change it waits for to merge, without building on its code. */
        waits: Schema.optional(Schema.String),
        /** A helper's own thread, which its row opens to in place: what it did, as it did it. */
        thread: Schema.optional(Schema.String),
      }),
    ),
    /**
     * What the line offers: a review a lead or the coordinator offered a task whose work turned real with none
     * (`offer_review`), by its reviewer, which Add puts on and No thanks turns down for good; or, in the project's
     * conversation, what was picked to bring in from other tools and didn't come in, each by name and why, with what
     * Try again brings in again (`BringIn`, twice as once). (A preset is offered on its task's card, `presetOffer`, not here.)
     */
    offer: Schema.optional(
      Schema.Union([
        Schema.Struct({
          kind: Schema.Literal('review'),
          projectId: Schema.String,
          taskId: Schema.String,
          agentId: Schema.String,
          model: Schema.NullOr(Schema.String),
          effort: Schema.optional(Schema.NullOr(Schema.String)),
        }),
        Schema.Struct({
          kind: Schema.Literal('bring_in'),
          projectId: Schema.String,
          /** What didn't come in, by name, and why. */
          missed: Schema.Array(Schema.Struct({ name: Schema.String, why: Schema.String })),
          /** What trying again would bring in: empty where nothing that failed could come in on another try. */
          worktrees: Schema.Array(Schema.String),
          setups: Schema.Array(Schema.String),
          conversations: Schema.Array(Schema.String),
        }),
      ]),
    ),
    /**
     * For an agent's turn that failed: why, as the runtime classes it
     * (`auth_required`, `usage_limit`, `context_full`, `session_lost`,
     * `invalid_request`, `unknown`, `agent_exited`…), so the thread offers the
     * way out that fits.
     */
    failure: Schema.optional(Schema.String),
  }),
})

/** Something a review found: how much it matters, where it is, and what is wrong. */
export const Finding = Schema.Struct({
  severity: Schema.Literals(['blocking', 'major', 'minor', 'nit']),
  file: Schema.NullOr(Schema.String),
  line: Schema.NullOr(Schema.Number),
  claim: Schema.String,
  /** The finding in a line, as its reviewer titled it; absent from a review before reviewers gave one. */
  title: Schema.optional(Schema.NullOr(Schema.String)),
})
export type Finding = typeof Finding.Type

/**
 * Something the lead shows to say its change does what it should, with a
 * caption saying what it shows: a screenshot or a recording, as a picture
 * kept like one an agent hands back; a command or a test run, with its exit
 * code and the end of what it printed; or a response, a log or a note, as
 * text.
 */
export const Evidence = Schema.Struct({
  kind: Schema.Literals(['screenshot', 'recording', 'command', 'test_run', 'response', 'log', 'note']),
  caption: Schema.String,
  picture: Schema.NullOr(Picture),
  command: Schema.NullOr(Schema.String),
  exit: Schema.NullOr(Schema.Number),
  /** What it printed or said: its end, where it was long. */
  text: Schema.NullOr(Schema.String),
  /** Lines from the start of the text that weren't kept. */
  dropped: Schema.Number,
  /** For a picture of the work as built: the view it shows, by a name its lead keeps each time it takes it again ("Running page"). Absent where it gave none. */
  view: Schema.optional(Schema.String),
  /** For a picture: one of the options the person chose between, or an exploration, not the work as built. It stays in the thread, and out of a change's Outputs and its pull request. */
  option: Schema.optional(Schema.Boolean),
  /** For a picture: the work before the change, the before of the view it names (`view`, or its caption's name). Shown beside that view's picture in the pull request's comment. */
  before: Schema.optional(Schema.Boolean),
})
export type Evidence = typeof Evidence.Type

/** An explicit edit to the task's visual collection. Omission never removes a view. */
export const GalleryUpdate = Schema.Struct({
  mode: Schema.Literals(['patch', 'replace']),
  remove: Schema.optional(Schema.Array(Schema.String)),
  invalidate: Schema.optional(Schema.Array(Schema.String)),
})
export type GalleryUpdate = typeof GalleryUpdate.Type

/** Images in the task's collection, independent of how its conversation is paged. */
export const EvidenceGallery = Schema.Struct({
  revision: Schema.Number,
  shots: Schema.Array(
    Schema.Struct({
      key: Schema.String,
      id: Schema.String,
      caption: Schema.String,
      picture: Picture,
      sequence: Schema.optional(Schema.Number),
      reportedAt: Schema.optional(Schema.String),
      needsRefresh: Schema.optional(Schema.Boolean),
      earlier: Schema.optional(Schema.Boolean),
    }),
  ),
})
export type EvidenceGallery = typeof EvidenceGallery.Type

/**
 * What a step reported when it ended: the lead's summary of its work or of
 * settling a review, or the review's verdict and findings. The person reads
 * this rather than the work itself.
 */
export const StepResultItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('step_result'),
  content: Schema.Struct({
    step: Schema.Literals(['implement', 'review', 'settle', 'publish']),
    /** The review round, from 0. */
    round: Schema.Number,
    summary: Schema.String,
    /** For publishing: the pull request it opened. */
    change: Schema.NullOr(ChangeSummary),
    verdict: Schema.NullOr(Schema.Literals(['pass', 'changes_requested'])),
    findings: Schema.Array(Finding),
    /** For the lead's steps: what the task has built, as it stood then; the latest is the task's summary, which a step that changed the work says again. Null where it didn't say. */
    built: Schema.NullOr(Schema.String),
    /** For the lead's steps: what it showed of its change working. */
    evidence: Schema.Array(Evidence),
    /** For the lead's steps: the views an earlier step pictured that still show the work as it is, carried beside this step's own pictures. */
    keptViews: Schema.optional(Schema.Array(Schema.String)),
    gallery: Schema.optional(GalleryUpdate),
    /** For the lead's steps: what it couldn't show, as it said it; null where it didn't say, so an earlier step's list stands. */
    unverified: Schema.NullOr(Schema.Array(Schema.String)),
    /** For the lead's steps: its pull request's description, by the slug of the repository each is for, where it gave one. */
    descriptions: Schema.optional(Schema.Record(Schema.String, Schema.String)),
    /**
     * For a review after a merge: the pull request that merged, which it read, as its host names it; and `kept` where what it
     * found stays in the thread, nothing in it being what the project's rule brings back to the person (only blocking and
     * major findings, under Major only). Absent for any other.
     */
    afterMerge: Schema.optional(Schema.Struct({ url: Schema.String, words: Schema.String, kept: Schema.optional(Schema.Boolean) })),
    /** Who reported it, for a review. */
    agentId: Schema.NullOr(Schema.String),
    /**
     * The model its step ran on, as the runtime recorded it when it reported (DEV-154): a session's own model is
     * what it is on now, so a round read after a switch would otherwise take the new model's name. Absent for
     * reports from before the runtime kept it.
     */
    model: Schema.optional(Schema.NullOr(Schema.String)),
  }),
})

/** A picture a lead showed in the thread, with what it shows. */
export const ShownPicture = Schema.Struct({ caption: Schema.String, picture: Picture })
export type ShownPicture = typeof ShownPicture.Type

/**
 * Pictures a lead showed the person in its thread, at any time, step or no
 * step (show_pictures): in order, each with a caption, kept as a step's
 * screenshots are, so they stay once the worktree is gone.
 */
export const PicturesItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('pictures'),
  content: Schema.Struct({ pictures: Schema.Array(ShownPicture) }),
})

/**
 * A version of one of the project's canvases an agent published (ADR-104),
 * in the thread it was published from: its name, title, kind and version,
 * which open it beside the conversation. Althar posts it; the canvas is the
 * project's, so it opens from any conversation, and this is only where it
 * was drawn.
 */
export const CanvasItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('canvas'),
  content: Schema.Struct({
    canvasId: Schema.String,
    name: Schema.String,
    title: Schema.String,
    canvasKind: CanvasKind,
    version: Schema.Number,
    note: Schema.NullOr(Schema.String),
    /** What the agent did: published this version, or opened it beside its conversation. */
    action: Schema.Literals(['published', 'opened']),
    /** Whether it opens beside the conversation as it arrives: a publish or an open that asked to. */
    open: Schema.Boolean,
  }),
})

/**
 * An artifact started from a thread (ADR-104, "An artifact in the thread that started it"): its own chat draws it, and the
 * thread that started it shows it as a picture, drawing while its chat draws the first version, then its latest. Each later
 * version arrives there as an item of its own, `version` saying which; the earlier fold to a line. Althar posts it; what it
 * shows is read from the artifact, so the item holds only which.
 */
export const ArtifactItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('artifact'),
  content: Schema.Struct({
    /** Its chat's task and thread, and the project it is in: what it shows is read from there. */
    taskId: Schema.String,
    threadId: Schema.String,
    projectId: Schema.String,
    /** What it is, as whoever started it named it. */
    title: Schema.String,
    /** The version that arrived; null for the item posted as it started, which shows the latest. */
    version: Schema.NullOr(Schema.Int),
  }),
})

/**
 * Something heard from outside, written by someone else: a comment or a
 * review on the task's pull request, its checks finishing, its being merged,
 * closed or marked ready. It reads as a quoted note, not either side of the
 * conversation.
 */
export const ArrivalItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('arrival'),
  content: Schema.Struct({
    source: Product,
    kind: Schema.Literals(['comment', 'review', 'checks', 'merged', 'closed', 'ready']),
    /** Who: a login; null for what the host itself says. */
    from: Schema.NullOr(Schema.String),
    /** Where: PR #12. */
    where: Schema.String,
    text: Schema.NullOr(Schema.String),
    verdict: Schema.NullOr(Schema.Literals(['approved', 'changes_requested', 'commented'])),
    path: Schema.NullOr(Schema.String),
    line: Schema.NullOr(Schema.Number),
    passed: Schema.NullOr(Schema.Number),
    failed: Schema.NullOr(Schema.Number),
    failing: Schema.Array(Schema.String),
    /** Checks its host doesn't require that failed or were cancelled (#1117): not counted in `failed`, said quietly. Absent where none. */
    optional: Schema.optional(Schema.Array(Schema.String)),
    /** Failed checks' logs: the end of each, or why Althar couldn't read it, with the check's page. None from before it read them here. */
    logs: Schema.Array(CheckLogShown),
    url: Schema.NullOr(Schema.String),
    /** Said by someone who can't write to the repository, as anyone can on a public one: not passed to the lead, for the person to pass on. */
    outsider: Schema.Boolean,
    /**
     * Said by a review or triage bot (code-hosts § Review and triage bots): `trusted`, it reached the lead as findings; not, it didn't, and this, the first it
     * said on the pull request, offers to trust it. Absent for anyone else, and for a bot Althar doesn't recognise as a reviewer.
     */
    bot: Schema.optional(Schema.Struct({ login: Schema.String, name: Schema.String, trusted: Schema.Boolean })),
  }),
})

export const WorkerCapacity = Schema.Struct({
  platform: Schema.Literals(['linux', 'macos', 'windows']),
  architecture: Schema.Literals(['x64', 'arm64']),
  cpuCores: Schema.Int.check(Schema.isBetween({ minimum: 1, maximum: 65_535 })),
  freeMemoryMib: Schema.Int.check(Schema.isBetween({ minimum: 0, maximum: 0xffffffff })),
  freeDiskMib: Schema.Int.check(Schema.isBetween({ minimum: 0, maximum: 0xffffffff })),
  /** All the memory its runs may use, free or not: what its default for tasks at once comes from. None from an older worker. */
  totalMemoryMib: Schema.optionalKey(Schema.Int.check(Schema.isBetween({ minimum: 1, maximum: 0xffffffff }))),
})

export const WorkerSelection = Schema.Union([Schema.Literal('auto'), Schema.String.check(Schema.isPattern(/^wrk_[a-f0-9]{32}$/u))])

/** Where a running task moves to run: the home, or one of its workers. */
export const TaskPlace = Schema.Union([Schema.Literal('home'), Schema.String.check(Schema.isPattern(/^wrk_[a-f0-9]{32}$/u))])
export type TaskPlace = typeof TaskPlace.Type

/** What became of a move between the home and a worker: done, with what the thread says; waiting for the turn; already there. */
export const PlaceOutcome = Schema.Union([
  Schema.Struct({ kind: Schema.Literal('placed'), said: Schema.String }),
  Schema.Struct({ kind: Schema.Literal('waits'), why: Schema.String }),
  Schema.Struct({ kind: Schema.Literal('same') }),
])
export type PlaceOutcome = typeof PlaceOutcome.Type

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

/** A connected worker the home has granted access to this project. */
export const ProjectWorker = Schema.Struct({
  workerId: Schema.String,
  /** As the person added it; none for one enrolled by command, or from an older home. */
  name: Schema.optionalKey(Schema.String),
  providers: Schema.Array(Schema.String),
  /**
   * It takes no more tasks now: one that runs tasks side by side runs as many as its number, or updates; an older release
   * runs one. A task placed on it then waits for it.
   */
  busy: Schema.Boolean,
  /** Of one that runs tasks side by side, how many of the home's tasks are at work there now, and how many it takes at once. */
  load: Schema.optionalKey(Schema.Struct({ running: Schema.Int, atOnce: Schema.Int })),
  multiRepoProviders: Schema.optional(Schema.Array(Schema.String)),
  capacity: Schema.optionalKey(WorkerCapacity),
  /** Of `providers`, those signed in on it, where it says. */
  signedIn: Schema.optionalKey(Schema.Array(Schema.String)),
  /** What its own check found, where it has checked. */
  readiness: Schema.optionalKey(WorkerReadiness),
  /** What the project's files need that it lacks, where they need anything it lacks. */
  needs: Schema.optionalKey(Schema.Array(ToolNeed)),
  /**
   * It runs tasks side by side, as many at once as the home starts there, and keeps a task's folder through the home's
   * absence; `busy` is then only while it updates. An older release runs one task at a time.
   */
  sideBySide: Schema.optionalKey(Schema.Boolean),
  /**
   * Enrolled and allowed on the project, not connected now: listed so the window can say so; nothing is placed on it until
   * it is back. None from an older home, which lists only those connected.
   */
  offline: Schema.optionalKey(Schema.Literal(true)),
})
export type ProjectWorker = typeof ProjectWorker.Type
export type WorkerCapacity = typeof WorkerCapacity.Type

/**
 * Where an update the person asked of a worker stands on its home: asked (until the worker is between runs and held for
 * no task, or connects), started (told to the worker, so no longer taken back), waiting (the worker said something of
 * its own runs: it's asked again before long), or how it ended: on a new release (`done`), with nothing newer it trusts
 * (`current`), or failed, and why. One that ended is said for a while, then not at all.
 */
export const WorkerUpdate = Schema.Union([
  Schema.Struct({ state: Schema.Literal('asked') }),
  Schema.Struct({ state: Schema.Literal('started') }),
  Schema.Struct({ state: Schema.Literal('waiting') }),
  Schema.Struct({ state: Schema.Literal('done'), version: Schema.String }),
  Schema.Struct({ state: Schema.Literal('current'), version: Schema.optionalKey(Schema.String) }),
  Schema.Struct({ state: Schema.Literal('failed'), message: Schema.String }),
])
export type WorkerUpdate = typeof WorkerUpdate.Type

/**
 * A worker the home enrolled, as Settings › Computers and the load popover
 * list it (ADR-103): whether it is connected now, the tasks at work there
 * against how many it takes at once, what it reported last, the agents it can
 * run and the projects it may work on.
 */
export const HomeWorker = Schema.Struct({
  workerId: Schema.String,
  /** As the person added it: the computer's name or its SSH address; none for one enrolled by command, or from an older home. */
  name: Schema.optionalKey(Schema.String),
  /** The SSH address it was set up at, where it was: a window signs its agents in there. */
  ssh: Schema.optionalKey(Schema.String),
  connected: Schema.Boolean,
  /**
   * It takes no more tasks now: as many at work there as its number, or it updates (an older release: one runs there); or,
   * offline, it still holds the workspace of a task it went offline during, until it says it stopped.
   */
  busy: Schema.Boolean,
  /**
   * The home's tasks whose agents are at work there now, however many. None from an older home, which says only `task`.
   */
  tasks: Schema.optionalKey(
    Schema.Array(Schema.Struct({ taskId: Schema.String, threadId: Schema.String, title: Schema.String, project: Schema.String })),
  ),
  /**
   * How many of the home's tasks it runs at once, as This Mac's agents at once: its own number where the person set one,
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
  /** It updates when its home asks (`UpdateWorker`), where it says: an older worker, or one set up by hand, doesn't. */
  updatesOnRequest: Schema.optionalKey(Schema.Boolean),
  /** Where an update the person asked of it stands, where one was. */
  update: Schema.optionalKey(WorkerUpdate),
  /** What its own check found, while it is connected and has checked. */
  readiness: Schema.optionalKey(WorkerReadiness),
  /** It works on whatever project it is given, as one the home set up does: its projects are picked in the window. */
  anyProject: Schema.optionalKey(Schema.Boolean),
  projects: Schema.Array(Schema.Struct({ id: Schema.String, name: Schema.String })),
  /** One of the home's tasks it runs now, or went offline during, where it holds one: `tasks` says them all. */
  task: Schema.NullOr(Schema.Struct({ taskId: Schema.String, threadId: Schema.String, title: Schema.String, project: Schema.String })),
  /**
   * When it was last connected, ISO 8601: since `connectedAt`, until `leftAt` where it has left since. Null for one that
   * has never connected to this home; none where the home can't say (one enrolled before it kept this, or an older home).
   */
  seen: Schema.optionalKey(Schema.NullOr(Schema.Struct({ connectedAt: Schema.String, leftAt: Schema.optionalKey(Schema.String) }))),
  /**
   * The ids of the one-time codes it joined with (`CreateWorkerCode`'s `id`), while each is kept: the same worker may join
   * with a second while its first is kept.
   */
  joinedWith: Schema.optionalKey(Schema.Array(Schema.String)),
})
export type HomeWorker = typeof HomeWorker.Type

/**
 * The home's workers: whether it takes workers at all (it is set up to listen for them), each it enrolled, and whether
 * it adds them itself (`adds`): it is its own authority, and signs a worker's key as the window asks. A home that only
 * takes workers by its operator's certificates, or an older one, doesn't.
 */
export const HomeWorkers = Schema.Struct({
  enabled: Schema.Boolean,
  workers: Schema.Array(HomeWorker),
  adds: Schema.optionalKey(Schema.Boolean),
  /** Where a worker may reach the home now, `host:port`, best first, as it gives a worker it adds; none where it can't say. */
  addresses: Schema.optionalKey(Schema.Array(Schema.String)),
})

/** A worker the home signed, as the window hands it to the worker it sets up: all it needs to reach the home and prove who it is. */
export const WorkerGrant = Schema.Struct({
  homeId: Schema.String,
  workerId: Schema.String,
  /** The home's own authority's certificate, PEM: all the worker trusts. */
  authority: Schema.String,
  /** The worker's certificate, PEM, signed for its own key. */
  certificate: Schema.String,
  /** The name the home's certificate carries, wherever the worker reaches it. */
  serverName: Schema.String,
  port: Schema.Int,
  /** Where the worker may reach the home, `host:port`, best first. */
  addresses: Schema.Array(Schema.String),
})
export type WorkerGrant = typeof WorkerGrant.Type
const WorkerId = Schema.String.check(Schema.isPattern(/^wrk_[a-f0-9]{32}$/u))
export type HomeWorkers = typeof HomeWorkers.Type

/** A step of a task's plan: which kind, who does it, and whether it is skipped. For now only Implement and Review. */
export const PlanStep = Schema.Struct({
  key: Schema.Literals(['implement', 'review']),
  agentId: Schema.String,
  model: Schema.NullOr(Schema.String),
  /** How hard its agent thinks; the agent's own default without one. */
  effort: Schema.optional(Schema.NullOr(Schema.String)),
  skipped: Schema.Boolean,
})
export type PlanStep = typeof PlanStep.Type

export const WorkerPlanRequirements = Schema.Struct({
  repositoryCount: Schema.Int,
  homeOnly: Schema.Boolean,
  readOnly: Schema.Boolean,
})
export type WorkerPlanRequirements = typeof WorkerPlanRequirements.Type

/**
 * A command the agent left running in the background, such as a dev server
 * (docs/decisions/021): what it runs, where it answers once its output says,
 * and how it ended if it did by itself. It runs as long as its session does.
 */
export const BackgroundCommand = Schema.Struct({
  id: Schema.String,
  command: Schema.String,
  /** What the agent says it does, where it named it apart from the command: "Site dev server". Absent where it only gave the command. */
  name: Schema.optional(Schema.String),
  /** The command as it reads at a glance, without a leading `cd`, variables, `timeout` or output plumbing; the command is the whole of it. */
  label: Schema.optional(Schema.String),
  /** Where it answers, as its output said, as a browser opens it: http://localhost:5173/. Null until it says, or where it never does. */
  url: Schema.NullOr(Schema.String),
  startedAt: Schema.String,
  /** It ended by itself: when, and its exit code where its output says. Null while it runs. */
  ended: Schema.NullOr(Schema.Struct({ at: Schema.String, code: Schema.NullOr(Schema.Number) })),
})
export type BackgroundCommand = typeof BackgroundCommand.Type

/**
 * A task's agent holding a place among the agents this machine runs at once
 * (ADR-032): at work in its step or a turn, or, `kept`, only by what it left
 * running that is at work, which `running` lists, to stop from here.
 */
export const Holder = Schema.Struct({
  taskId: Schema.String,
  title: Schema.String,
  /** The thread its agent is on, where what it left running is stopped; null where it has no session yet. */
  threadId: Schema.NullOr(Schema.String),
  kept: Schema.Boolean,
  agentId: Schema.optional(Schema.String),
  role: Schema.optional(Schema.Literals(['lead', 'reviewer', 'helper'])),
  reason: Schema.optional(Schema.Literals(['starting', 'turn', 'background'])),
  running: Schema.Array(BackgroundCommand),
})
export type Holder = typeof Holder.Type

/** Why fewer agents than the person's number may work for now: this computer's memory, or its CPU, is under pressure. */
export const PlacesWhy = Schema.Literals(['memory', 'cpu'])
export type PlacesWhy = typeof PlacesWhy.Type

/**
 * Work waiting for a place among the agents this machine runs at once
 * (ADR-032), as it says why: how many tasks' agents are busy, which hold the
 * places, and how many the machine runs at once. It starts on its own, oldest
 * first, when one is free. `busy` and `holders` are every agent at work here,
 * the waiting task's own among them, so they read as the load peek does. A task
 * with an agent of its own starting or in a turn says none: it is at work.
 */
export const Queued = Schema.Struct({
  busy: Schema.Int,
  atOnce: Schema.Int,
  holders: Schema.optional(Schema.Array(Holder)),
  configured: Schema.optional(Schema.Int),
  offline: Schema.optional(Schema.Boolean),
  /**
   * Held back for now, and why: with the person's number it would have a place, but this computer's memory or CPU lets
   * fewer agents work (`atOnce` < `configured`). It starts as that frees up, or at once where the person starts it anyway.
   */
  held: Schema.optional(PlacesWhy),
  /**
   * Waits for the home's worker its accepted plan placed it on, by name: the worker runs one task at a time, and runs
   * another now. Nothing of this computer's holds it, so `busy` and `holders` are that worker's.
   */
  worker: Schema.optional(Schema.String),
})
export const WorkPlaces = Schema.Struct({
  ...Queued.fields,
  holders: Schema.Array(Holder),
  configured: Schema.Int,
  offline: Schema.Boolean,
})
export type WorkPlaces = typeof WorkPlaces.Type
export type Queued = typeof Queued.Type

/**
 * The agents the home runs at once (ADR-032) as they stand, for the window's
 * load popover and the Agents at once slider: how many are at work, the
 * person's number (or the default), how many may work for now, fewer while
 * the home's computer is under load, and why, and how many tasks wait for
 * one. The number counts the agents at work on the home's own computer: those
 * on its workers take none of its places, and `onWorkers` counts them apart.
 */
export const Places = Schema.Struct({
  busy: Schema.Int,
  configured: Schema.Int,
  atOnce: Schema.Int,
  /** Null while as many may work as the number says. */
  why: Schema.NullOr(PlacesWhy),
  /** How many tasks wait for a place with no agent of their own at work. */
  waiting: Schema.Int,
  /** Besides `busy`, the agents at work on the home's workers; none where an older home doesn't say (it counted them in `busy`). */
  onWorkers: Schema.optionalKey(Schema.Int),
})
export type Places = typeof Places.Type

/**
 * Commits on a task's branch after its last pull request merged or closed,
 * in none yet: what Open a new pull request opens one with (ADR-034).
 */
/** What waits on a task's branch for Ship: since when it's held, and how many commits wait, across its repositories. */
export const HeldForShip = Schema.Struct({
  since: Schema.String,
  commits: Schema.Number,
})
export type HeldForShip = typeof HeldForShip.Type

/** A stop on a Ship's route. */
export const ShipStop = Schema.Literals(['review', 'push', 'ready', 'merge'])
export type ShipStop = typeof ShipStop.Type

/**
 * The route Ship takes on a task when pressed without one chosen: the
 * person's own default (Settings' `shipRoute`), else what the task's plan and
 * ending say, bent where the task makes a stop pointless: no review where it
 * has no reviewer (`reviewable` false), and no further than Ready where main
 * needs someone else's approval (`bent`).
 */
export const ShipRouteOf = Schema.Struct({
  route: ShipRoute,
  /** Whether a review can come first: it has a reviewer to run one. */
  reviewable: Schema.Boolean,
  /** Why it goes less far than the person's default, where it does: main needs an approval from someone else. */
  bent: Schema.NullOr(Schema.Literals(['approval'])),
})
export type ShipRouteOf = typeof ShipRouteOf.Type

/** A Ship under way: its route, as chosen or changed since, and the stop it is at. */
export const ShipUnderWay = Schema.Struct({ route: ShipRoute, at: ShipStop })
export type ShipUnderWay = typeof ShipUnderWay.Type

export const Unshipped = Schema.Struct({
  commits: Schema.Int,
  /** Lines they add and remove, all together. */
  add: Schema.Int,
  del: Schema.Int,
})
export type Unshipped = typeof Unshipped.Type

/**
 * Where a task stands, as the coordinator's thread shows it. `drafting` is a
 * task drafted before its plan is proposed: off the board until the plan comes,
 * as its card in the coordinator's thread is. `kept` is a finished task that
 * isn't a change, which the person kept for later: out of Needs you as it is,
 * not settled.
 */
export const TaskPhase = Schema.Literals(['drafting', 'planned', 'held', 'running', 'waiting', 'ready', 'kept', 'stopped', 'settled'])
export type TaskPhase = typeof TaskPhase.Type

/**
 * What a task makes, read from what it has and never stored (DEV-96): a
 * change has a pull request of its own, commits or changes on its branch, or
 * a plan that ends in one; a review reads someone else's pull request and
 * has no branch of its own; any other task is plain: a question, a
 * prototype, a release from this Mac. A task only moves toward change.
 */
export const TaskKind = Schema.Literals(['change', 'review', 'plain'])
export type TaskKind = typeof TaskKind.Type

/**
 * What a plain task handed back, for its card while it waits for the person:
 * the pictures its lead showed when it last reported, and the files it wrote
 * or pointed at in what it last said, with the lines each added where git
 * can say.
 */
export const Handed = Schema.Struct({
  pictures: Schema.Array(Picture),
  files: Schema.Array(Schema.Struct({ path: Schema.String, add: Schema.NullOr(Schema.Number) })),
})
export type Handed = typeof Handed.Type

/** What a review says of a pull request as a whole: approve it, ask for changes, or only comment. */
export const ReviewVerdict = Schema.Literals(['approve', 'changes', 'comment'])
export type ReviewVerdict = typeof ReviewVerdict.Type

/**
 * Someone else's pull request a task reviews, as its card and its view show
 * it: what it is, whether it comes from outside, how big it is, what the
 * lead's latest draft found (its comments, the blocking among them, and its
 * verdict), and the review once posted.
 */
export const ReviewBrief = Schema.Struct({
  /** Its code host. */
  product: Product,
  /** owner/name. */
  repository: Schema.String,
  number: Schema.Int,
  url: Schema.String,
  title: Schema.String,
  author: Schema.String,
  outside: Schema.Boolean,
  additions: Schema.NullOr(Schema.Int),
  deletions: Schema.NullOr(Schema.Int),
  /** Comments in the latest draft, and those of them that block it; none before the lead drafts. */
  findings: Schema.Int,
  blocking: Schema.Int,
  /** The latest draft's verdict, as chosen; null before one is drafted, or while none is chosen. */
  verdict: Schema.NullOr(ReviewVerdict),
  /** The review, once posted: its link and when. */
  posted: Schema.NullOr(Schema.Struct({ url: Schema.String, at: Schema.String })),
  /**
   * Whether a draft waits for the person to post it. None once its review
   * was posted: written to again, its lead answered, it is finished, the
   * person's to mark done or keep for later, as a quick task is (ADR-051).
   */
  waiting: Schema.optional(Schema.Boolean),
  /**
   * Whether it ever had a draft saved, whatever became of it. Without one, as where its lead's draft couldn't be saved
   * (DEV-315), a review whose lead finished has nothing ever to post: Done settles it.
   */
  drafted: Schema.optional(Schema.Boolean),
  /**
   * How far its code is trusted, once the person said Run it (a task is a conversation plus parts): `safe`, it runs offline
   * with its install scripts off; `full`, as the team's code. Absent while its lead only reads.
   */
  trust: Schema.optional(Schema.Literals(['safe', 'full'])),
})
export type ReviewBrief = typeof ReviewBrief.Type

/**
 * What the person can do to a task as a whole, where it stands now, as its
 * menu offers it (docs/architecture/05, "Task and run lifecycle"): start its
 * plan now, stop it, resume what stopping cut short, leave out the commits
 * after its last pull request that are in none yet (ADR-034), abandon it, or
 * reopen it once abandoned. A merged task has none, but leaving those out.
 */
export const TaskAction = Schema.Literals(['start', 'stop', 'resume', 'leaveOut', 'abandon', 'reopen'])
export type TaskAction = typeof TaskAction.Type

/**
 * An account that could take over a step a usage limit stopped: the agent,
 * the account, and the model it would run, by the agent's id for it (null
 * for the agent's own). Each of the project's accounts but the one out,
 * whether out of usage or signed in, as they stood: the window reads which
 * are free now.
 */
export const LimitChoice = Schema.Struct({ agentId: Schema.String, accountId: Schema.String, model: Schema.NullOr(Schema.String) })
export type LimitChoice = typeof LimitChoice.Type

/**
 * A step held until an agent's usage limit resets: which agent and account
 * ran out, and when it is back; why it waits rather than moving on (the
 * project waits for resets, it moves on but no other model was free, or the
 * person said to wait); and who could take it over now, as they stood when it
 * was held: the window reads which are free. Held before Althar kept those,
 * it says only who and until when.
 */
export const HeldForLimit = Schema.Struct({
  agentId: Schema.String,
  until: Schema.String,
  accountId: Schema.optional(Schema.NullOr(Schema.String)),
  why: Schema.optional(Schema.Literals(['waits', 'nothing_free', 'asked'])),
  choices: Schema.optional(Schema.Array(LimitChoice)),
  /** Held before it ran out, as a new step on an agent nearly out: the share of its tightest limit left, 0 to 100. */
  left: Schema.optional(Schema.Number),
})
export type HeldForLimit = typeof HeldForLimit.Type

/**
 * A step held for the connection (ADR-060): its agent, and its service by
 * name; `offline` while the computer is offline or its service doesn't
 * answer, when it carries on once it does; else when its service, which
 * failed, is tried again, and what it said.
 */
export const HeldForConnection = Schema.Struct({
  agentId: Schema.String,
  service: Schema.String,
  offline: Schema.Boolean,
  /** When it is tried again; null while it waits for the connection. */
  next: Schema.NullOr(Schema.String),
  failure: Schema.NullOr(Schema.String),
  /**
   * Waiting on a local cause another task of the project stopped for (DEV-285), rather than on the connection: the
   * cause, after "<agent> can't start: ". It goes on once the cause is gone.
   */
  local: Schema.optional(Schema.String),
})
export type HeldForConnection = typeof HeldForConnection.Type

/** A lead yielded while the runtime watches a condition on its host, or waits until a time. */
export const HeldForExternal = Schema.Struct({
  reason: Schema.String,
  deadline: Schema.String,
  lastCheck: Schema.NullOr(Schema.String),
  nextCheck: Schema.String,
  error: Schema.NullOr(Schema.String),
})
export type HeldForExternal = typeof HeldForExternal.Type

/**
 * A task as its card shows it, in the coordinator's thread and on the board:
 * where it stands, its plan, the issue it came from, its pull request, the
 * step it is on, what its lead last reported, who leads it.
 */
/** A task's review after a merge, as its card and header say it: which pull request, and where the review stands. */
export const AfterMergeReview = Schema.Struct({
  url: Schema.String,
  /** The pull request, as its host names it: `#715`. */
  words: Schema.String,
  /** Under way, or what it found waits on the person. */
  state: Schema.Literals(['running', 'found']),
  /** How many it found, once it has. */
  findings: Schema.Number,
})
export type AfterMergeReview = typeof AfterMergeReview.Type

/**
 * How a task another waits for stands (tasks wait for their blockers): `planned` before its lead starts, `working` while it
 * does, `stuck` where it waits on the person or stopped, `review` with its pull request open, `merged` once it is done (its
 * work in), `abandoned` once given up: the task waiting for it then waits on the person.
 */
export const BlockerStanding = Schema.Literals(['planned', 'working', 'stuck', 'review', 'merged', 'abandoned'])
export type BlockerStanding = typeof BlockerStanding.Type

/** Another task named on a task's card: what it waits for, or what waits for it. */
export const LinkedTask = Schema.Struct({ taskId: Schema.String, slug: Schema.String, title: Schema.String, threadId: Schema.String })
export type LinkedTask = typeof LinkedTask.Type

/** A task this one waits for, and how it stands. */
export const TaskBlocker = Schema.Struct({ ...LinkedTask.fields, stands: BlockerStanding })
export type TaskBlocker = typeof TaskBlocker.Type

/** An issue a task came from, as its card shows it, with the connection Althar reads it and moves it through, where it has one. */
export const CardIssue = Schema.Struct({
  product: Product,
  key: Schema.String,
  title: Schema.String,
  url: Schema.String,
  connectionId: Schema.optional(Schema.String),
})
export type CardIssue = typeof CardIssue.Type

/** Another task, as a stopped task's card names it: by its title, and its thread, which opens it. */
export const TaskNamed = Schema.Struct({ threadId: Schema.String, title: Schema.String })
export type TaskNamed = typeof TaskNamed.Type

/**
 * What stopped a task's lead, and when. `by` is what its lead's turn ended in: the person declining a call or interrupting it,
 * else Althar, or null where nothing says. `who` is who stopped it, where it is on record: the person, the coordinator, or a
 * lead (another task's, named in `lead`); with `why`, the reason they gave, and `into`, the task its work went on in, where it
 * was folded into another. A task folded into another is settled in all but name: Resume still carries it on.
 */
export const TaskStopped = Schema.Struct({
  by: Schema.NullOr(Schema.Literals(['declined', 'interrupted', 'althar'])),
  at: Schema.NullOr(Schema.String),
  who: Schema.optional(Schema.Literals(['person', 'coordinator', 'lead'])),
  lead: Schema.optional(TaskNamed),
  why: Schema.optional(Schema.String),
  into: Schema.optional(TaskNamed),
})
export type TaskStopped = typeof TaskStopped.Type

export const TaskCard = Schema.Struct({
  /** Open errands concerning this task, from durable records. */
  errands: Schema.optional(Schema.Array(Schema.String)),
  taskId: Schema.String,
  threadId: Schema.String,
  title: Schema.String,
  slug: Schema.String,
  phase: TaskPhase,
  /**
   * Stopped, no agent on it: what stopped its lead, and when. Absent while it isn't stopped; `by` is null where nothing says,
   * `at` where nothing says when. Only a task an agent worked on is stopped, or one drafted whose plan never came: one whose
   * lead is on its way is under way.
   */
  stopped: Schema.optional(Schema.NullOr(TaskStopped)),
  /**
   * Stopped, with its open pull request ready to merge as it stands (not a draft, no conflict, every check passed): the
   * person can accept it all the same, next to Carry on. Absent otherwise.
   */
  mergeable: Schema.optional(Schema.Literal(true)),
  /**
   * Its folder being set up before its lead's first turn (ADR-023): the install its lockfile names, or the setup kept for its
   * repository. Absent otherwise.
   */
  settingUp: Schema.optional(Schema.Literals(['install', 'kept'])),
  /** Discarded: settled without its work, whatever it stood at then (drafted, planned, held or at work). Absent otherwise. */
  discarded: Schema.optional(Schema.Literal(true)),
  /**
   * Drafted, and its plan never came: no plan proposed or started, nothing run. Its card says so and offers to plan or
   * discard it, rather than that it stopped. Absent otherwise, and while its plan is still on its way.
   */
  unplanned: Schema.optional(Schema.Literal(true)),
  /** What it makes, read from what it has now: its card's word, and what the card shows. */
  kind: TaskKind,
  /** The task whose lead started it (ADR-097: leads start tasks), which its card names; absent for one the person or the coordinator started. */
  startedBy: Schema.optional(Schema.Struct({ taskId: Schema.String, slug: Schema.String, title: Schema.String, threadId: Schema.String })),
  /**
   * The worker it runs on now, by id, as its plan places it once started (ADR-103); absent on the home, before it starts,
   * or from an older home. A move to the home drops it, whatever the worker still holds.
   */
  workerId: Schema.optional(Schema.String),
  /** A plain task's pictures and files, while it has some; null or absent otherwise. */
  handed: Schema.optional(Schema.NullOr(Handed)),
  /** The pull request a review task reads, and how its review stands; null or absent for any other task. */
  reviewing: Schema.optional(Schema.NullOr(ReviewBrief)),
  plan: Schema.NullOr(
    Schema.Struct({
      id: Schema.String,
      steps: Schema.Array(PlanStep),
      /** When it starts on its own; null once held or started. */
      startsAt: Schema.NullOr(Schema.String),
      /** How many seconds it waited from being proposed to starting on its own: the whole countdown, as the person's setting had it then. */
      startsAfter: Schema.optional(Schema.Number),
      /** Why the coordinator chose the lead. */
      reason: Schema.NullOr(Schema.String),
      /** What happens when the work is done; null where nothing reaches the repository's host. */
      end: Schema.NullOr(TaskEnd),
      /** Where it works (ADR-091); absent for a worktree, as a review's. */
      worksIn: Schema.optional(WorksIn),
      /** Facts the home reads before offering a worker for the lead. Absent on earlier homes. */
      workerRequirements: Schema.optional(WorkerPlanRequirements),
      /** Where it runs once it starts, as chosen before (PlacePlan): a worker or any free one; absent for the home. */
      runsOn: Schema.optional(Schema.String),
      /** When that choice was made, as PlacePlan's `chosenAt` said: a window's own choice is through once this reaches it. */
      runsOnChosenAt: Schema.optional(Schema.Number),
      /** The preset its parts are, as the card's kicker names it first (a task is a conversation plus parts): Change, Chat. */
      preset: Schema.optional(Schema.String),
      /** Its review reads only once it merges (a small change's, by an explicit request): its review step is then skipped before that, and still has its reviewer. */
      reviewAfterMerge: Schema.optional(Schema.Boolean),
      /** Why it works where it does, in the coordinator's words, where that isn't the project's default; null otherwise. */
      worksInWhy: Schema.optional(Schema.NullOr(Schema.String)),
      /** The task working Local now, which it would wait for there; null where Local is free. */
      localTaken: Schema.optional(Schema.NullOr(OtherTask)),
      /** The branch its work goes into, where it isn't the default (ADR-093): release/0.8.0; null or absent for the default. */
      toward: Schema.optional(Schema.NullOr(Schema.String)),
      /** Its repository's default branch, which `toward` null means. */
      defaultBranch: Schema.optional(Schema.String),
      /** Its repository's branches on the remote, its default first, for the person to point it at another until it starts. */
      branches: Schema.optional(Schema.Array(Schema.String)),
      /** That repository, by its id: where a branch named in the list that it doesn't have is made (CreateBranch). */
      repositoryId: Schema.optional(Schema.String),
    }),
  ),
  /** The (first) issue it came from, and the connection Althar reads it and moves it through, where it has one. */
  issue: Schema.NullOr(CardIssue),
  /** Each issue it came from, on any trackers, the first being `issue`. Absent where it came from one or none, and from a runtime before. */
  fromIssues: Schema.optional(Schema.Array(CardIssue)),
  /** Its pull request, once opened: the open one, else its latest. */
  change: Schema.NullOr(ChangeSummary),
  /** Its other pull requests, newest first: those of earlier rounds of its work, merged or closed (ADR-034). */
  earlier: Schema.optional(Schema.Array(ChangeSummary)),
  /** Commits after its last pull request merged or closed, in none yet; null or absent where there are none. */
  unshipped: Schema.optional(Schema.NullOr(Unshipped)),
  /**
   * What the person's turns with its lead committed after its plan waits on
   * its branch for Ship, which reviews it and then sends it up (a task is a
   * conversation plus parts, "A tweak waits for Ship"): since when, and how
   * many commits. Absent while nothing is held, and from a runtime before it.
   */
  held: Schema.optional(HeldForShip),
  /**
   * When its lead answered a turn the person's words began after its plan, where they haven't had the task open since: it
   * waits in Needs you until they do (a task is a conversation plus parts). Absent otherwise, and from a runtime before it.
   */
  replied: Schema.optional(Schema.String),
  /**
   * Its review after a merge (a task is a conversation plus parts, "After merge, in the same task"): the task's own reviewer
   * reading a pull request of its that merged with something no review read, under way, or what it found, waiting on the
   * person for Fix it or Leave it. Absent otherwise, and from a runtime before it.
   */
  afterMerge: Schema.optional(AfterMergeReview),
  /** How many changes it holds, where it holds more than one (a task is a conversation plus parts); absent for one. */
  changeCount: Schema.optional(Schema.Int),
  /**
   * Where each of its several changes stands, in the task's order (a task is a conversation plus parts, "The card keeps one
   * fact"): what its one sentence counts and names the exception of, and the marks at its foot. Absent with one change.
   */
  changeMarks: Schema.optional(
    Schema.Array(
      Schema.Struct({
        name: Schema.String,
        stands: Schema.Literals(['unshipped', 'draft', 'checking', 'failing', 'ready', 'merged', 'closed']),
      }),
    ),
  ),
  /**
   * A chat on Scratch (a task is a conversation plus parts, "Chats and Scratch"): off the board's lanes, listed by its latest
   * exchange, unless something of it waits on the person. Absent for a task on the board.
   */
  scratch: Schema.optional(Schema.Boolean),
  /**
   * An artifact's own chat (ADR-104, "Talking to an artifact"), on the board while it draws or asks the person something: the
   * canvas it is about, null while it draws a new artifact's first version. Absent for any other task.
   */
  artifact: Schema.optional(Schema.Struct({ canvasId: Schema.NullOr(Schema.String) })),
  /**
   * What its lead left for the person to do on a tracker, where something waits: issues it drafted, to file, and changes it
   * proposed to its issue, to apply. Absent where none waits.
   */
  issues: Schema.optional(Schema.Struct({ drafts: Schema.Int, changes: Schema.Int })),
  /**
   * A chat's latest exchange, as Scratch lists it (a task is a conversation plus parts, "Chats and Scratch"): when, who said
   * it, and its first line. Absent for a task on the board, and for a chat with nothing said yet.
   */
  latest: Schema.optional(Schema.Struct({ at: Schema.String, by: Schema.Literals(['person', 'lead']), said: Schema.String })),
  /**
   * An aside the person opened with + and has said nothing in yet: its lead waits for their first words. Only its own pill
   * shows it, while it is open, and + opens it again rather than another. Absent otherwise.
   */
  unsaid: Schema.optional(Schema.Boolean),
  /**
   * An aside's answer, as its card in the coordinator's thread shows it: its lead's latest report, or, where the person asked
   * it more since, its lead's first line after they did. What its lead says after reporting (that Althar has the summary, say)
   * isn't its answer. Absent for a task on the board, and for an aside with neither yet.
   */
  answer: Schema.optional(Schema.String),
  /** A change ready that built nothing: no commits on its branch and no pull request open or merged. Absent otherwise. */
  nothingBuilt: Schema.optional(Schema.Boolean),
  /**
   * When a change of its reviewer takes effect, once its steps have begun: `now`, before its review round starts or between
   * rounds; `next_round`, in a round under way; `next_ship`, once a review of it ran to its end or it merged: the reviewer named
   * reads what ships next. A skipped review, or one never planned, is not a done one. Absent before its plan runs.
   */
  reviewerChange: Schema.optional(Schema.Literals(['now', 'next_round', 'next_ship'])),
  /**
   * The review its lead or the coordinator offered it, as its work turned real with none (`offer_review`, after the person
   * asked to harden a prototype, say), while it stands: no review on yet, not turned down, not merged. The offer's line in
   * the thread reads it: Add puts this step on (ChangeTeam), No thanks turns it down (DeclineReview), and it isn't offered
   * again. Absent otherwise.
   */
  reviewOffer: Schema.optional(PlanStep),
  /** The step it is on, by key, while it runs. */
  step: Schema.NullOr(Schema.String),
  /**
   * Its Ship's stop past its push, while `step` is still `publish`: marking its pull request ready, or waiting to merge on the
   * checks main requires. Its card and header say that stop, not the opening of a pull request. Absent otherwise.
   */
  shipAt: Schema.optional(Schema.Literals(['ready', 'merge'])),
  /** It runs a round of work after its plan, as the person asked its lead for more (ADR-034). */
  followUp: Schema.optional(Schema.Boolean),
  /** The latest summary the lead reported. */
  summary: Schema.NullOr(Schema.String),
  /** The agent that leads it, or last did: the plan's lead until one starts. */
  lead: Schema.NullOr(Schema.String),
  /** The model it leads on, by the agent's id for it: its latest session's, or the plan's; null for the agent's own. */
  leadModel: Schema.NullOr(Schema.String),
  /** How hard its lead thinks, by the agent's id for the level: its latest session's, or the plan's until that has said; null where neither says. */
  leadEffort: Schema.NullOr(Schema.String),
  branch: Schema.NullOr(Schema.String),
  startedAt: Schema.NullOr(Schema.String),
  /** It works Local, in its repositories' own checkouts here (ADR-091); absent for a worktree. */
  local: Schema.optional(Schema.Boolean),
  /** Started Local, it waits before any agent works on it: for another task's checkout, or the person's commit (ADR-091). */
  waitsForCheckout: Schema.optional(Schema.NullOr(CheckoutWait)),
  /** The branch its work goes into, where it isn't its repository's default (ADR-093): release/0.8.0; absent for the default. */
  toward: Schema.optional(Schema.String),
  /** The step is held until an agent's usage limit resets: which agent, and when it is back. */
  waits: Schema.NullOr(HeldForLimit),
  /** The step is held for the connection: absent or null otherwise (ADR-060). */
  reconnects: Schema.optional(Schema.NullOr(HeldForConnection)),
  externalWait: Schema.optional(HeldForExternal),
  /**
   * Ready, but its lead couldn't resolve the conflict its branch has with its
   * default branch, or fix the checks that failed on the merge Althar pushed,
   * so it's the person's: why, in a sentence. Without it, nothing is.
   */
  handedBack: Schema.optional(Schema.NullOr(Schema.String)),
  /**
   * Ready, its pull request's checks failing, and its lead brought them to the
   * person rather than fixing them (broken on its default branch, say), or
   * spent its tries (ADR-070): why, in a line, with what would fix it. Without
   * it, its lead sees them through, or they don't fail.
   */
  checksBack: Schema.optional(Schema.NullOr(Schema.String)),
  /**
   * Its branch conflicts with its default branch, and Althar didn't ask its
   * lead to resolve it though the rules say it resolves conflicts: why, in a
   * sentence, beside Resolve now (ADR-030). Without it, nothing is unsaid.
   */
  conflictUnsent: Schema.optional(Schema.NullOr(Schema.String)),
  /**
   * Althar couldn't look here for whether its branch conflicts with its
   * default branch, and its host doesn't say it does, where the rules say it
   * resolves conflicts: why, in a sentence, beside Look again (ADR-030).
   */
  conflictUnchecked: Schema.optional(Schema.NullOr(Schema.String)),
  /**
   * When the person kept it for later, as the store has it, whatever phase it reads in (one kept whose pull request opened
   * since reads ready): its kept row says when, and a saved card is checked by it. Null or absent where it isn't kept.
   */
  keptAt: Schema.optional(Schema.NullOr(Schema.String)),
  /** It waits for a place among the agents this machine runs at once (ADR-032): how many are busy, and how many it runs at once. */
  queued: Schema.NullOr(Queued),
  /**
   * The tasks it waits for (tasks wait for their blockers), in the order they were named, merged ones included: its plan
   * starts by itself once they have all merged, and waits on the person once one of them is abandoned. Absent where it waits
   * for none, and once it started.
   */
  waitsFor: Schema.optional(Schema.Array(TaskBlocker)),
  /** The open tasks that wait for it, whose plans start once it merges. Absent where none does. */
  waitedBy: Schema.optional(Schema.Array(LinkedTask)),
  /** Its plan's first step waits for a place, nothing of it started yet: the person can still change the plan. */
  planWaits: Schema.optional(Schema.Boolean),
  /**
   * Its plan can still be held: nothing of it has begun, and its first step waits for a place among the agents or for its
   * checkout. Holding takes it out of the line until the person starts it.
   */
  holdable: Schema.optional(Schema.Boolean),
  /**
   * It waits for a place before any agent has worked on it, whatever its
   * kind (a plan's first step, a review's or a quick task's lead's first
   * turn): it is in its project's line, up next.
   */
  inLine: Schema.optional(Schema.Boolean),
  /**
   * It is under way and none of its agents is at work, and it goes on by
   * itself (ADR-065): its next turn waits for a place (`queued`), or its step
   * is held for a usage limit (`waits`) or the connection (`reconnects`). It
   * is up next, not running.
   */
  continues: Schema.optional(Schema.Boolean),
  /**
   * A turn Althar asked of its lead or reviewer waits for a place, none of its agents at work: the person can let it go
   * (`Interrupt` on its thread), and its agent reads what it would have said with its next turn.
   */
  turnWaits: Schema.optional(Schema.Boolean),
  /**
   * With `inLine`, or `continues` and `queued`: its place in its project's
   * Up next, in the order it gets one, what continues and the line in one
   * order, the person's where they put it; 1 gets one first.
   */
  place: Schema.optional(Schema.Int),
  /** With `inLine`: the line is in an order the person gave it, not the oldest first. */
  reordered: Schema.optional(Schema.Boolean),
  /** The automation whose run it is, where one started it; null or absent otherwise. */
  automation: Schema.optional(Schema.NullOr(FromAutomation)),
  /**
   * Its parts, offered to keep as a preset (a task is a conversation plus parts, "Presets"): parts the person set up
   * themselves a few times, by a name in plain words, which Keep saves from this task. `near`: a built-in preset they
   * are but for one thing, said instead of a new one. `kept`: the preset kept from it, which Undo removes. Absent where
   * nothing was offered on it, or the person said not to.
   */
  presetOffer: Schema.optional(
    Schema.Struct({
      name: Schema.String,
      parts: PresetParts,
      near: Schema.optional(Schema.Struct({ preset: Schema.String, differs: Schema.String })),
      kept: Schema.optional(Schema.Struct({ id: Schema.String, name: Schema.String })),
    }),
  ),
})
export type TaskCard = typeof TaskCard.Type

/**
 * A task in the coordinator's thread: its plan before it starts, with the
 * time it starts on its own, then its card as it runs. Althar posts it and
 * keeps it current; no agent writes it.
 */
export const TaskItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('task'),
  content: TaskCard,
})

/**
 * A run of the project Althar started itself (docs/decisions/022), in the
 * thread it was asked for in: where it runs, the command, where it answers
 * once it says, and how it ended. Althar posts it and keeps it current; it
 * stays as a record once the run is over.
 */
export const RunItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('run'),
  content: Schema.Struct({
    launchId: Schema.String,
    /** What it runs: the task's, or null for a copy of the default branch. */
    taskId: Schema.NullOr(Schema.String),
    /** Which of the project's runnables it runs (ADR-044), for running it again; absent on a card from before there were several. */
    runnableId: Schema.optional(Schema.NullOr(Schema.String)),
    /** What the project keeps it as, in the Run list: Storybook; absent or null where it has no name. */
    name: Schema.optional(Schema.NullOr(Schema.String)),
    /** Where it runs, in words: the task's title, the default branch, or the branch it runs. */
    where: Schema.String,
    /** The branch or pull request it runs a copy of, at a glance, and what was asked for, to run it again (ADR-066); absent or null for the default branch or a task's. */
    branch: Schema.optional(Schema.NullOr(Schema.String)),
    ref: Schema.optional(Schema.NullOr(Schema.Struct({ kind: Schema.Literals(['branch', 'pull_request']), which: Schema.String }))),
    command: Schema.String,
    url: Schema.NullOr(Schema.String),
    startedAt: Schema.String,
    /** It ended: by itself, with its exit code where known and its last line; or stopped. Null while it runs. */
    ended: Schema.NullOr(
      Schema.Struct({ at: Schema.String, code: Schema.NullOr(Schema.Number), stopped: Schema.Boolean, last: Schema.NullOr(Schema.String) }),
    ),
  }),
})

/** One commit of a push the lead asked for: by its short id and its subject. */
export const PushCommit = Schema.Struct({ sha: Schema.String, subject: Schema.String })
export type PushCommit = typeof PushCommit.Type

/**
 * The lead asking the person to push its new commits to the task's pull
 * request, in the task's thread: the commits that would go up, from the pull
 * request's head to the branch's, and the head Push pushes, which is the
 * person's to press. Althar keeps it current: pushed once they push that far;
 * replaced when the lead asks again; closed when the pull request is no
 * longer open. Where the branch changed since, so what was shown isn't on it
 * any more, it shows what is on it now, and Push pushes that.
 */
export const PushRequestItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('push_request'),
  content: Schema.Struct({
    /** The pull request's address: what Push names to the runtime. */
    url: Schema.String,
    /** How the lead and the person name it: PR #106, or web#3 in a task of several repositories. */
    where: Schema.String,
    product: Product,
    /** The commit Push pushes up to, and nothing newer: the branch's head when it was shown. */
    head: Schema.String,
    /** The commits that would go up, oldest first; the first few where there are many. */
    commits: Schema.Array(PushCommit),
    /** How many commits would go up in all. */
    count: Schema.Number,
    /** The branch changed since the lead asked: what this shows is what is on it now. */
    moved: Schema.Boolean,
    /**
     * Why what is on the branch now can't go up, where it changed so: it no
     * longer has what the pull request has (`rewritten`), so a push would need
     * forcing; the pull request has commits the branch doesn't (`behind`); or
     * Althar can't tell what the pull request has (`unknown`). Null otherwise.
     */
    blocked: Schema.NullOr(Schema.Literals(['rewritten', 'behind', 'unknown'])),
    state: Schema.Literals(['open', 'pushed', 'replaced', 'closed']),
    /** When it was pushed, replaced or closed; null while it's open. */
    settledAt: Schema.NullOr(Schema.String),
  }),
})

/** An issue's priority, as every tracker's fall into. */
export const IssuePriority = Schema.Literals(['urgent', 'high', 'medium', 'low', 'none'])
export type IssuePriority = typeof IssuePriority.Type

/**
 * Where an issue the coordinator drafted stands: waiting on you, filed by you and waiting for its tracker (nothing sent yet), being
 * filed, filed, not filed and why, perhaps filed (its answer was lost), or discarded.
 */
export const IssueDraftState = Schema.Literals(['pending', 'waiting', 'filing', 'filed', 'failed', 'uncertain', 'discarded'])
export type IssueDraftState = typeof IssueDraftState.Type

/**
 * One thing changed on an issue, or filed with it, in the tracker's words:
 * its status, closed, its priority, who it is assigned to (null for nobody),
 * its project, milestone, cycle or parent (null for none), its estimate, its
 * type, its components, when it is due, its title, its description; labels,
 * or people where it takes several, added and taken off; or, applied at
 * once, a comment and a link.
 */
export const IssueChangeLine = Schema.Union([
  Schema.Struct({
    field: Schema.Literals([
      'status',
      'close',
      'priority',
      'assignee',
      'project',
      'milestone',
      'cycle',
      'parent',
      'estimate',
      'type',
      'components',
      'due',
      'title',
      'description',
      'comment',
      'link',
    ]),
    to: Schema.NullOr(Schema.String),
  }),
  Schema.Struct({ field: Schema.Literals(['labels', 'assignees']), add: Schema.Array(Schema.String), remove: Schema.Array(Schema.String) }),
])
export type IssueChangeLine = typeof IssueChangeLine.Type

/**
 * An issue the coordinator drafted on a connected tracker, in its thread
 * (docs/architecture/06, "Drafting issues"): where it goes, what it says,
 * and where it stands. Nothing is filed until the person files it here; they
 * can change it first, or discard it. Althar posts it and keeps it current.
 */
export const IssueDraftCard = Schema.Struct({
  draftId: Schema.String,
  product: Product,
  /** The tracker, by its product's name, and its site or account where another connection of the product would leave it unclear: Jira (acme.atlassian.net). */
  tracker: Schema.String,
  /** Where it goes there, by the tracker's name for it: a team, a project, a list on a board, a repository. */
  container: Schema.String,
  title: Schema.String,
  /** Markdown. */
  body: Schema.String,
  labels: Schema.Array(Schema.String),
  /** The priority it is filed with, where the tracker has priorities; null for none, or the tracker's default. */
  priority: Schema.NullOr(IssuePriority),
  state: IssueDraftState,
  /** Why it wasn't filed, while it stands failed, or why it may have been, while uncertain: in the tracker's words, or Althar's. */
  error: Schema.NullOr(Schema.String),
  /** The issue, once filed: its key as the tracker shows it, and its link. */
  issue: Schema.NullOr(Schema.Struct({ key: Schema.String, url: Schema.String })),
  /** What else it is filed with, in the tracker's words: its project, milestone, assignees and the like. Absent on drafts from before. */
  fields: Schema.optional(Schema.Array(IssueChangeLine)),
  /** Whether it was filed at once, as the person prefers, rather than waiting on them here. */
  direct: Schema.optional(Schema.Boolean),
  /** What its tracker left off once filed, in a line each: a label it hasn't, a field it refused. */
  leftOff: Schema.optional(Schema.Array(Schema.String)),
  /** While it waits, when Althar asks its tracker again, as the tracker said; null or absent while it waits its turn. */
  waitingUntil: Schema.optional(Schema.NullOr(Schema.String)),
})
export type IssueDraftCard = typeof IssueDraftCard.Type

export const IssueDraftItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('issue_draft'),
  content: IssueDraftCard,
})

/** Where changes to issues stand: waiting on you, being applied, applied, not all applied (each issue says why), or discarded. */
export const IssueChangeState = Schema.Literals(['pending', 'applying', 'applied', 'failed', 'discarded'])
export type IssueChangeState = typeof IssueChangeState.Type

/**
 * Changes to one or more issues on the person's trackers, in the thread of
 * whoever proposed them (docs/architecture/06, "Changing issues"): each
 * issue, what changes on it, and how applying it went. Status, priority,
 * assignee, labels and closing wait on the person to apply them here, unless
 * the project lets them through; a comment and a link are applied already.
 * Althar posts it and keeps it current.
 */
export const IssueChangesCard = Schema.Struct({
  changesId: Schema.String,
  /** Why, in a sentence, where whoever proposed it said: its pull request merged. */
  note: Schema.NullOr(Schema.String),
  /** Where the note links to, where a pull request moved its task's issue: the pull request. */
  noteUrl: Schema.optional(Schema.NullOr(Schema.String)),
  /** The title of the task whose pull request moved its issue. */
  task: Schema.optional(Schema.NullOr(Schema.String)),
  state: IssueChangeState,
  /** Why not all of it applied, while it stands failed. */
  error: Schema.NullOr(Schema.String),
  /** Whether the project's rules applied it without asking. */
  direct: Schema.Boolean,
  issues: Schema.Array(
    Schema.Struct({
      product: Product,
      tracker: Schema.String,
      key: Schema.String,
      url: Schema.String,
      title: Schema.String,
      /** Its status before the change, in its tracker's words; unset on cards from before it was kept. */
      from: Schema.optional(Schema.NullOr(Schema.String)),
      /** Its status once a close applied, in its tracker's words. */
      became: Schema.optional(Schema.NullOr(Schema.String)),
      changes: Schema.Array(IssueChangeLine),
      /** Applied, or not and why; null until it was tried. */
      applied: Schema.NullOr(Schema.Boolean),
      error: Schema.NullOr(Schema.String),
    }),
  ),
})
export type IssueChangesCard = typeof IssueChangesCard.Type

export const IssueChangesItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('issue_changes'),
  content: IssueChangesCard,
})

/** How much a comment in a review matters, as its lead says: blocking it, a major or minor point, or a nit. */
export const ReviewSeverity = Schema.Literals(['blocking', 'major', 'minor', 'nit'])
export type ReviewSeverity = typeof ReviewSeverity.Type

/** Where a review the lead drafted stands: waiting on you, being posted, posted, not posted and why, perhaps posted (its answer was lost), or discarded. */
export const ReviewDraftState = Schema.Literals(['pending', 'posting', 'posted', 'failed', 'uncertain', 'discarded'])
export type ReviewDraftState = typeof ReviewDraftState.Type

/** A comment in a review draft, on a line of the pull request as it now reads: kept, or dropped by the person. */
export const ReviewComment = Schema.Struct({
  id: Schema.String,
  path: Schema.String,
  line: Schema.Int,
  /** Markdown. */
  body: Schema.String,
  severity: ReviewSeverity,
  kept: Schema.Boolean,
})
export type ReviewComment = typeof ReviewComment.Type

/**
 * A review the lead of a review task drafted of someone else's pull request,
 * in the task's thread (docs/architecture/06, "Reviewing someone else's pull
 * request"): the pull request, the lead's verdict and the one chosen, the
 * summary, its comments on lines, and where it stands. Nothing reaches the
 * code host until the person posts it here, or their setting posts their
 * team's; they can change it first, or discard it. Althar posts it and keeps
 * it current.
 */
export const ReviewDraftCard = Schema.Struct({
  draftId: Schema.String,
  product: Product,
  /** The pull request's repository, as its host names it: owner/name. */
  repository: Schema.String,
  number: Schema.Int,
  url: Schema.String,
  title: Schema.String,
  /** Who opened it, by their login. */
  author: Schema.String,
  /** It comes from outside the repository's people: from a fork, or by an author the host doesn't name one of them. */
  outside: Schema.Boolean,
  /** It comes from a fork: why it counts as outside, where it does. */
  fork: Schema.Boolean,
  /** The agent that drafted it, by name; null where Althar couldn't tell. */
  drafter: Schema.NullOr(Schema.String),
  /** Who it posts as on the host: the connection's account. */
  account: Schema.NullOr(Schema.String),
  /** The lead's verdict: only a suggestion. */
  suggested: ReviewVerdict,
  /** The verdict it posts with: the lead's to begin with, but none for an outside pull request the lead would approve. */
  verdict: Schema.NullOr(ReviewVerdict),
  /** Markdown. */
  summary: Schema.String,
  comments: Schema.Array(ReviewComment),
  state: ReviewDraftState,
  /** Why it wasn't posted, while it stands failed, or why it may have been, while uncertain: in the host's words, or Althar's. */
  error: Schema.NullOr(Schema.String),
  /** The review, once posted: its link and when. */
  review: Schema.NullOr(Schema.Struct({ url: Schema.String, at: Schema.String })),
  /**
   * The automation whose run drafted it, where one did, and whether its
   * reviews post themselves now: its first waits for the person, who can let
   * the next ones post. Null or absent otherwise.
   */
  automation: Schema.optional(Schema.NullOr(Schema.Struct({ ...FromAutomation.fields, postsReviews: Schema.Boolean }))),
})
export type ReviewDraftCard = typeof ReviewDraftCard.Type

export const ReviewDraftItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('review_draft'),
  content: ReviewDraftCard,
})

/**
 * Althar setting up a task's worktree before its lead starts (ADR-023), in
 * the task's thread: the repository, what runs, and how it ended. Althar
 * posts it and keeps it current; it stays as a record once the setup is over.
 */
export const SetupItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('setup'),
  content: Schema.Struct({
    /** The repository whose worktree it sets up, by name. */
    repository: Schema.String,
    command: Schema.String,
    /** It is the setup kept for the repository, rather than the install Althar worked out from its lockfile. */
    kept: Schema.Boolean,
    startedAt: Schema.String,
    /**
     * How it ended: its exit code, 0 for done, null where it didn't end by
     * itself; out of time; stopped because Althar quit; what it copied and
     * the end of what it printed; and the files a recorded setup names that
     * it couldn't copy, which fail it too (ADR-080). Null while it runs.
     */
    ended: Schema.NullOr(
      Schema.Struct({
        at: Schema.String,
        code: Schema.NullOr(Schema.Number),
        timedOut: Schema.Boolean,
        stopped: Schema.Boolean,
        last: Schema.NullOr(Schema.String),
        missing: Schema.optional(Schema.Array(Schema.String)),
      }),
    ),
  }),
})

/**
 * An automation in the coordinator's thread: as the coordinator proposed or
 * changed it, or asking the person to resume it or run it now. The person
 * turns it on there. Althar posts it and keeps it current.
 */
export const AutomationItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('automation'),
  content: AutomationCard,
})

/**
 * The coordinator asking the person to stop, hold, restart, settle or accept
 * a task, or answer its stuck step, in its thread, where no message of theirs
 * in that turn asked it to (ADR-086): one button, which does it as the
 * person's own press, and Not now. Answered, it says what became of it: done, declined, or nothing to do
 * any more and why. Althar posts it and keeps it current.
 */
export const TaskAskItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('task_ask'),
  content: Schema.Struct({
    taskId: Schema.String,
    /** The task's own thread, where its title opens it. */
    threadId: Schema.String,
    slug: Schema.String,
    /** The task's title when it was asked. */
    title: Schema.String,
    /**
     * What it asks: to stop the task, or only its lead's turn; hold its plan; restart it; settle it done, kept for later, or
     * discarded; accept it by merging it here, or push what merged; or answer its stuck step: accepted as it is, its review
     * skipped, tried again, or handed on.
     */
    move: Schema.Literals([
      'stop',
      'stop_turn',
      'hold',
      'restart',
      'done',
      'keep',
      'discard',
      'merge_here',
      'push_here',
      'as_is',
      'skip_review',
      'again',
      'hand_on',
    ]),
    /** Where it goes, where the card names it: the branch a merge here goes into, or the model a stuck step is handed to. */
    to: Schema.optional(Schema.String),
    /** Why the coordinator asks, in a line. */
    why: Schema.NullOr(Schema.String),
    state: Schema.Literals(['open', 'done', 'declined', 'moot']),
    /** What was done, or why there was nothing to do; null while open, and when declined. */
    said: Schema.NullOr(Schema.String),
  }),
})

/**
 * An agent's change to a setting, in its thread (ADR-097): a line with Undo, or a card the person presses where it loosens
 * what asks and no message of theirs asked for it. Althar posts it and keeps it current.
 */
export const SettingItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('setting'),
  content: SettingChangeCard,
})

/** One step of a small change, as its card shows it: what happened, and when. */
export const SmallChangeStep = Schema.Struct({
  key: Schema.Literals(['started', 'changed', 'checks', 'merged', 'review']),
  /** What happened, in a few words: "Changed 1 line in RunMenu.tsx", "Checks pass". */
  what: Schema.String,
  /** When it happened; null until it has. */
  at: Schema.NullOr(Schema.String),
  done: Schema.Boolean,
})

/**
 * A small change's card in its thread: the one-step path a change of a few lines takes. It says what it skipped, each
 * step with its time, and Merge, which still asks; Make it a full task takes the review before it merges instead of
 * after. Althar posts it when the change starts and keeps it current.
 */
export const SmallChangeItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('small_change'),
  content: Schema.Struct({
    taskId: Schema.String,
    /** The task's own thread, where its title opens it. */
    threadId: Schema.String,
    slug: Schema.String,
    title: Schema.String,
    /** Who leads it, and on which model and effort: the lighter one the small path picks. */
    lead: Schema.Struct({
      agentId: Schema.String,
      model: Schema.NullOr(Schema.String),
      effort: Schema.optional(Schema.NullOr(Schema.String)),
    }),
    /** What the path leaves out, in a short line each: "no plan", "reviewed after it merges". */
    skips: Schema.Array(Schema.String),
    /** Explicit after-merge timing; false for new size-only Small changes. Absent on older cards. */
    reviewAfterMerge: Schema.optional(Schema.Boolean),
    steps: Schema.Array(SmallChangeStep),
    /** Its pull request as last seen, where it has one: Merge acts on it, and the card says when it is merged. */
    change: Schema.NullOr(ChangeSummary),
    /** Where its review went once it merged, where one was started: the task that reads the merged change. */
    review: Schema.optional(
      Schema.NullOr(Schema.Struct({ taskId: Schema.String, slug: Schema.String, threadId: Schema.String, title: Schema.String })),
    ),
    /** The person made it a full task, reviewed before it merges: the review task it was given, before and after it merges. */
    fullTask: Schema.optional(
      Schema.NullOr(Schema.Struct({ taskId: Schema.String, slug: Schema.String, threadId: Schema.String, title: Schema.String })),
    ),
    /**
     * Where that full task's review stands: reading, its draft approving or with nothing on its lines (`clear`), with
     * findings on lines (`found`, how many), or its run over with no draft (`stopped`); when it drafted. Absent where it
     * isn't a full task, and from a runtime before it.
     */
    reviewBefore: Schema.optional(
      Schema.Struct({
        state: Schema.Literals(['running', 'clear', 'found', 'stopped']),
        findings: Schema.Number,
        at: Schema.NullOr(Schema.String),
      }),
    ),
    /**
     * What its review after the merge brings back: the project's rule (`afterMergeReview`), the task's own word over it (null
     * where it has none; SetReviewAfterMerge changes it until it merges), and what holds of the two. `none` holds: no review
     * after its merge. Absent from a runtime before it.
     */
    afterMerge: Schema.optional(
      Schema.Struct({
        project: AfterMergeRule,
        task: Schema.NullOr(Schema.Literals(['review', 'none'])),
        holds: AfterMergeRule,
      }),
    ),
    /** Who reads it after it merges, as its plan names them; null where its plan names none. Absent from a runtime before it. */
    reviewer: Schema.optional(Schema.NullOr(Schema.Struct({ agentId: Schema.String, model: Schema.NullOr(Schema.String) }))),
    /**
     * Its review after the merge, once one is owed: under way, nothing found, only what the rule keeps in the thread
     * (`quiet`), what waits on the person (`found`), its lead fixing that, the person leaving it, or stopped; how many it
     * found; and its report's item in this thread,
     * where its findings are, once it reported. Absent before one is owed, and from a runtime before it.
     */
    reviewAfter: Schema.optional(
      Schema.Struct({
        state: Schema.Literals(['running', 'clear', 'quiet', 'found', 'fixing', 'left', 'stopped']),
        findings: Schema.Number,
        at: Schema.NullOr(Schema.String),
        item: Schema.NullOr(Schema.String),
      }),
    ),
  }),
})

/**
 * Auto moving a task's lead to a lighter model, in its thread, because the plan is nearly out: from and to which model,
 * the plan's usage and when it resets, and the way back for this task. Its words after the line are the new model's.
 * Althar posts it and keeps it current.
 */
export const ModelMoveItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('model_move'),
  content: Schema.Struct({
    taskId: Schema.String,
    /** The model it moved from, and the lighter one it moved to, as the agent's ids for them. */
    from: Schema.Struct({ agentId: Schema.String, model: Schema.NullOr(Schema.String) }),
    to: Schema.Struct({ agentId: Schema.String, model: Schema.NullOr(Schema.String) }),
    /** Why: which window of the plan, the share of it used, and when it resets. */
    why: Schema.Struct({
      /** 0 to 100, used. */
      percent: Schema.Number,
      /** The plan's own name, as the line says it: Claude. */
      plan: Schema.String,
      /** The window as a thread says it: "the week". */
      window: Schema.String,
      resetsAt: Schema.NullOr(Schema.String),
    }),
    /** The person kept the heavier model for this task: the way back was pressed, and Undo puts the move again. */
    kept: Schema.Boolean,
  }),
})

/** Where one pull request in the merge line stands. */
export const MergeLineState = Schema.Literals(['waiting', 'checks', 'queued', 'merging', 'merged', 'sent_back', 'conflict'])
export type MergeLineState = typeof MergeLineState.Type

/**
 * The merge line for a branch, in the thread of whoever asked for the merges: each pull request in order, with where it
 * stands. Althar posts it once and keeps it current; it folds to one line once every pull request has merged.
 */
export const MergeLineItem = Schema.Struct({
  ...itemFields,
  kind: Schema.Literal('merge_line'),
  content: Schema.Struct({
    /** The repository and branch it is for, which tell its card from another's in the same thread. */
    key: Schema.String,
    /** The branch, where it isn't the repository's default; null where it is. */
    branch: Schema.NullOr(Schema.String),
    rows: Schema.Array(
      Schema.Struct({
        number: Schema.Number,
        title: Schema.String,
        url: Schema.String,
        state: MergeLineState,
        /** For a pull request that needs someone: what is wrong, and who settles it. */
        reason: Schema.optional(Schema.String),
      }),
    ),
  }),
})

export const ThreadItem = Schema.Union([
  SettingItem,
  SmallChangeItem,
  ModelMoveItem,
  MergeLineItem,
  UserMessageItem,
  AgentTextItem,
  ToolCallItem,
  PlanItem,
  NoticeItem,
  StepResultItem,
  TaskItem,
  ArrivalItem,
  QuestionItem,
  RunItem,
  IssueDraftItem,
  SetupItem,
  PushRequestItem,
  ReviewDraftItem,
  IssueChangesItem,
  AutomationItem,
  PicturesItem,
  TaskAskItem,
  CanvasItem,
  ArtifactItem,
])
export type ThreadItem = typeof ThreadItem.Type

/** How full an agent's context is: the tokens in it, and how many it holds. */
export const ContextUse = Schema.Struct({ used: Schema.Number, size: Schema.Number })
export type ContextUse = typeof ContextUse.Type

/**
 * What a task, or the coordinator's day, used of one account its agents ran
 * on (ADR-084): on a plan, the share of its week; paid per use, the dollars.
 * No total across accounts: a share of a week and dollars don't add up. An
 * agent that reaches several providers, each paid its own way (OpenCode), has
 * one for each provider its turns ran on.
 */
/**
 * Where a turn's time went, in milliseconds (a task is a conversation plus
 * parts, "Where a turn's time goes"): waiting for a place among the agents at
 * work here, starting its session or handing it over to a fresh one, and the
 * agent's own work, of which the tools it ran are a part. Kept as the turn
 * ends; a turn before Althar kept it has none.
 */
export const TurnTime = Schema.Struct({
  /** The turn, by its delivery's id, as its items name it (`turn`). */
  id: Schema.String,
  place: Schema.Number,
  session: Schema.Number,
  /** How its session began, where it was its first turn: started for the work, or handed over to a fresh one; null otherwise. */
  starting: Schema.NullOr(Schema.Literals(['start', 'handover'])),
  work: Schema.Number,
  tools: Schema.Number,
  /** In a task of several changes, where its commits went: each change it committed to, by name, and how many. */
  changes: Schema.optional(Schema.Array(Schema.Struct({ name: Schema.String, commits: Schema.Number }))),
  /** Getting the turn ready before its prompt went out: the coordinator's copies, its news, the turn's record. */
  ready: Schema.optional(Schema.Number),
  /** Of `ready`, bringing the coordinator's copies of the repositories up to date. */
  copies: Schema.optional(Schema.Number),
  /** From the prompt going out to the agent's first word, thought or call. */
  first: Schema.optional(Schema.Number),
})
export type TurnTime = typeof TurnTime.Type

export const AccountUse = Schema.Struct({
  accountId: Schema.String,
  agentId: Schema.String,
  agentName: Schema.String,
  accountName: Schema.String,
  /** Whether the agent has more than one account here, so the account's own name tells them apart. */
  several: Schema.Boolean,
  paidBy: Schema.Literals(['plan', 'key']),
  /** The plan as the agent names it: pro, max; null paid per use, or where it didn't say. */
  plan: Schema.NullOr(Schema.String),
  /** On a plan, the points of its week's percent it took: an estimate, from the week's readings; null where none was read. */
  took: Schema.NullOr(Schema.Number),
  /** Paid per use, the dollars spent: what the agent said, else its tokens at list prices; null where neither is known. */
  spent: Schema.NullOr(Schema.Number),
  /** Whether the figure is an estimate: a plan's share always; dollars where a session was priced at list prices, not said by its agent. */
  estimated: Schema.Boolean,
  /** The models that ran on it, by id, in the order they first did. */
  models: Schema.Array(Schema.String),
  tokens: Schema.Number,
  /** Its tokens by model, in the order the models first ran (ADR-087: a task's usage by model, its helpers' too). */
  byModel: Schema.optional(Schema.Array(Schema.Struct({ model: Schema.String, tokens: Schema.Number }))),
  /** The provider within the agent these turns ran on, by id (OpenCode's `opencode`, Zen); absent for an agent with one. */
  provider: Schema.optional(Schema.String),
  /** Why there is no figure, where it can't be known: said on the figure, as its place stays quiet. */
  why: Schema.optional(Schema.String),
})
export type AccountUse = typeof AccountUse.Type

/**
 * The project as Althar runs it itself, with no agent (docs/decisions/022):
 * in a task's worktree, to see what it built, or, `taskId` null, in a copy of
 * the default branch, or of a branch or pull request Althar fetched for it
 * (ADR-066). It runs until the person stops it, or Althar quits.
 */
export const Launch = Schema.Struct({
  ...BackgroundCommand.fields,
  taskId: Schema.NullOr(Schema.String),
  /** Which of the project's runnables it runs (ADR-044). */
  runnableId: Schema.NullOr(Schema.String),
  /** Where it runs, in words: the task's title, the default branch, or the branch it runs. */
  where: Schema.String,
  workerId: Schema.optional(Schema.String.check(Schema.isPattern(/^wrk_[a-f0-9]{32}$/))),
  /** The branch or pull request it runs a copy of, at a glance (feature/x, PR #12 · feature/x); none for the default branch or a task's. */
  branch: Schema.optional(Schema.NullOr(Schema.String)),
})
export type Launch = typeof Launch.Type

/**
 * Something a project runs, with no agent (ADR-044): one of a list in the
 * person's order, the first its default, each in one of its repositories.
 * Its command is what it runs where it is shown: in a task's worktree on the
 * task, in the default branch's copy on the project. One that is its
 * repository's own way (`own`) runs what is kept for the repository with
 * set_run_command, or worked out from it (ADR-023).
 */
export const Runnable = Schema.Struct({
  id: Schema.String,
  /** What it is, in a word or two, where someone named it: Storybook. */
  name: Schema.NullOr(Schema.String),
  /** What it runs: `bun --filter @althar/ui storybook`. */
  command: Schema.String,
  /** The repository it runs in, by name. */
  repository: Schema.String,
  /** It is its repository's own way to run, kept for it or worked out: no command of its own. */
  own: Schema.Boolean,
  /** Who said how it runs: worked out from the repository, or kept by the person, the coordinator or another agent. */
  from: Schema.Literals(['repository', 'person', 'coordinator', 'agent']),
})
export type Runnable = typeof Runnable.Type

/** An open pull request the Run menu offers to run (ADR-066). */
export const OfferedPullRequest = Schema.Struct({
  number: Schema.Number,
  /** As its host writes it: PR #12, MR !12. */
  name: Schema.String,
  title: Schema.String,
  branch: Schema.String,
  author: Schema.NullOr(Schema.String),
  draft: Schema.Boolean,
  /** Its branch is on a fork. */
  fork: Schema.Boolean,
})
export type OfferedPullRequest = typeof OfferedPullRequest.Type

/** What one of a project's repositories offers to run, as its remote has it now: its open pull requests, then its branches. */
export const OfferedRefs = Schema.Struct({
  repository: Schema.String,
  pullRequests: Schema.Array(OfferedPullRequest),
  /** By name, its default first. */
  branches: Schema.Array(Schema.String),
  /** Why it lists less than it might, in words; null where it lists all. */
  note: Schema.NullOr(Schema.String),
  /** The host of its remote, by name, where no connection of Althar's reaches it: its pull requests aren't listed until one does. Null where one does, or it has no remote. */
  unconnected: Schema.NullOr(Schema.String),
  /** Its host has more open pull requests than it listed: asked again with words, it searches them there. */
  more: Schema.Boolean,
})
export type OfferedRefs = typeof OfferedRefs.Type

/** A script in one of a project's package.json files, as Althar would run it from its repository's root. */
export const RepositoryScript = Schema.Struct({
  /** The repository it is in, by name. */
  repository: Schema.String,
  /** The package it is in: `althar` at the root, `@althar/ui` in a workspace. */
  package: Schema.String,
  name: Schema.String,
  /** What the script itself says: `storybook dev --port 6006 --no-open`. */
  body: Schema.String,
  /** The command that runs it: `bun --filter @althar/ui storybook`. */
  command: Schema.String,
})
export type RepositoryScript = typeof RepositoryScript.Type

export const SessionSummary = Schema.Struct({
  id: Schema.String,
  agentId: Schema.String,
  agentName: Schema.String,
  state: Schema.String,
  model: Schema.NullOr(Schema.String),
  /** The account it runs on, by its name; null where it isn't known. */
  account: Schema.NullOr(Schema.String),
  /** How hard it thinks, where the agent offers a choice. */
  effort: Schema.NullOr(Schema.String),
  /** The models the agent offers for this session. */
  models: Schema.Array(Schema.String),
  /** Whether a new message waits behind work already claimed, including a turn still preparing its prompt. */
  accepting: Schema.optional(Schema.Literals(['now', 'queued'])),
  turnRunning: Schema.Boolean,
  /** When the turn running started, by the runtime's clock; null between turns. What the wait for its first word is counted from. */
  turnStartedAt: Schema.NullOr(Schema.String),
  /**
   * When its last turn ended, by the runtime's clock; null before its first,
   * or where the runtime no longer holds it. A message delivered before it
   * was answered, if with nothing: no reply is waited for on it any more.
   */
  turnEndedAt: Schema.NullOr(Schema.String),
  /**
   * Whether the runtime still holds a session on this thread: the one that
   * takes a note, and that makes starting another refuse. A recorded session
   * it no longer has — left by a crash, or by a start that never took — looks
   * the same as a live one here, but can take neither a note nor a choice:
   * sending one back to such a lead has to start it afresh. While the thread
   * is held, a note waits its turn there, running or between turns.
   */
  held: Schema.Boolean,
  /**
   * A switch or a fresh session is taking the thread over, until it holds it, even after the one going out has let it go
   * (`held` false then): a model or effort picked now is the incoming session's, sent as on a held thread, never as a start.
   * `nextLead` is what that session leads as then.
   */
  handover: Schema.optional(Schema.Boolean),
  /** Who leads the thread from its next turn, where that was changed while it worked or waited; absent or null otherwise. */
  nextLead: Schema.optional(
    Schema.NullOr(Schema.Struct({ agentId: Schema.String, model: Schema.NullOr(Schema.String), effort: Schema.NullOr(Schema.String) })),
  ),
  /**
   * The lead it stands in for, where Althar handed the thread to it: who the task was given, why (its usage ran out, it was
   * nearly out, or it ended a step without its report), and when that one is back and takes over again (null: once the step
   * is done). Absent or null where it leads as chosen.
   */
  standsIn: Schema.optional(
    Schema.NullOr(
      Schema.Struct({
        agentId: Schema.String,
        model: Schema.NullOr(Schema.String),
        effort: Schema.NullOr(Schema.String),
        until: Schema.NullOr(Schema.String),
        why: Schema.optional(Schema.Literals(['limit', 'low', 'stall'])),
      }),
    ),
  ),
  /** How full its context is, in tokens, as the agent last said while it runs; null until it says, or where it doesn't. */
  context: Schema.NullOr(ContextUse),
  /** What it left running in the background, while it runs, in the order it started them. */
  background: Schema.Array(BackgroundCommand),
})
export type SessionSummary = typeof SessionSummary.Type

/** What a step a usage limit stopped asks with: whose account, when it resets (null where it didn't say), and who could take it over. */
export const LimitCall = Schema.Struct({
  accountId: Schema.NullOr(Schema.String),
  resetsAt: Schema.NullOr(Schema.String),
  choices: Schema.Array(LimitChoice),
  /** Asked before it ran out, as a new step on an agent nearly out: the share of its tightest limit left, 0 to 100. */
  left: Schema.optional(Schema.Number),
})
export type LimitCall = typeof LimitCall.Type

/**
 * A step of a task's plan that needs the person (docs/architecture/05): its
 * agent didn't report after a reminder, went, couldn't start, or a restart
 * stopped it; or review ran out of rounds with changes it hasn't seen.
 */
export const StuckStep = Schema.Struct({
  step: Schema.Literals(['implement', 'review', 'settle', 'publish']),
  why: Schema.Literals([
    'no_report',
    'session_ended',
    'failed_to_start',
    'restarted',
    'round_limit',
    'not_connected',
    'usage_limit',
    'stalled',
    'looping',
    'over_budget',
    'refused',
    // Its agent's service kept failing while the computer was online (ADR-060).
    'transient',
    // Its agent's account is signed out: signing it in again in Settings, then trying again, is the way on.
    'signed_out',
    // Its agent's sign-in was there and has ended: the same way on (DEV-196).
    'sign_in_ended',
    // Its agent isn't installed, or isn't where Althar runs it from: installing it in Settings, then trying again.
    'not_installed',
    // The lead stopped to wait for the person's answer: its detail is the question, and the answer starts it again.
    'waiting_on_person',
    // Its agent can't start for a reason on this computer, such as a file where it reads a folder (DEV-285): the detail
    // says it, the coordinator can be asked to fix it, and it is tried again once the cause is gone.
    'local_cause',
    // The code host refused the push that opens the pull request: its detail says whose sign-in, for which repository, and what
    // puts it right; the host's connection is changed in Settings, then it is tried again.
    'push_refused',
  ]),
  /** What went wrong, in the agent's or Althar's words; for the last round, the lead's summary. */
  detail: Schema.NullOr(Schema.String),
  /** The agent on the step. */
  agentId: Schema.NullOr(Schema.String),
  /** How hard it thought, where it said. */
  effort: Schema.optional(Schema.String),
  /** The review round, from 0. */
  round: Schema.Number,
  /** Review findings the lead hasn't settled. */
  open: Schema.Number,
  /** What Althar did before asking: told the agent to carry on, started it afresh, told it to try another way, or handed the step to another model. */
  tried: Schema.optional(Schema.Array(Schema.Literals(['carried_on', 'restarted', 'redirected', 'handed_on']))),
  /** For a usage limit: the account that reached it, and when it resets, where it said, and who could take the step over. */
  limit: Schema.optional(LimitCall),
  /** For a service that kept failing: its name. */
  service: Schema.optional(Schema.String),
  /** The model it last ran on, where it had one: the one that failed, so handing on can leave it out; for a sign-in refused, the provider within the agent that refused it (OpenCode Go). */
  model: Schema.optional(Schema.String),
  provider: Schema.optional(Schema.String),
  /** For a local cause: the path in the way, where there is one, and when the coordinator was asked to fix it. */
  cause: Schema.optional(Schema.Struct({ path: Schema.optional(Schema.String), askedAt: Schema.optional(Schema.String) })),
})
export type StuckStep = typeof StuckStep.Type

/**
 * The kinds of what can't be undone, as a project's Rules list them
 * (ADR-097): lost work and history, publishing and merging, speaking for
 * the person, and secrets.
 */
export const IrreversibleKind = Schema.Literals(['history', 'publish', 'speak', 'secrets'])
export type IrreversibleKind = typeof IrreversibleKind.Type

/** Where a call that can't be undone goes: one of the person's MCP servers and its tool, or a command. */
export const IrreversibleThrough = Schema.Union([
  Schema.Struct({ server: Schema.String, tool: Schema.String }),
  Schema.Struct({ command: Schema.String }),
])

/** What a permission that can't be undone says on its card: the kind, the action, what can't be taken back, what it would post. */
export const Irreversible = Schema.Struct({
  kind: IrreversibleKind,
  /** The action, as its button says it: Merge #635. */
  verb: Schema.String,
  /** What it did, once allowed: Merged #635. */
  done: Schema.String,
  /** What can't be taken back, in one line. */
  stays: Schema.String,
  /** The words it would post, for one that speaks for the person. */
  words: Schema.optional(Schema.String),
  through: IrreversibleThrough,
})
export type Irreversible = typeof Irreversible.Type

/** A call waiting on the person: a permission the rules keep for them, a step that needs them, or an agent's question. */
export const AttentionRequest = Schema.Struct({
  id: Schema.String,
  kind: Schema.Literals(['permission', 'stuck', 'question', 'checkout']),
  /** What the agent wants to do, as it put it. */
  title: Schema.String,
  /** Why it waits for the person: the rule that keeps it for them. */
  reason: Schema.String,
  command: Schema.NullOr(Schema.String),
  /** The command as it reads at a glance (see BackgroundCommand); absent where it is not shortened or there is no command. */
  label: Schema.optional(Schema.String),
  /** For a permission: a kind or a command the project always asks about keeps it, so no "always allow" can answer it. */
  held: Schema.optional(Schema.Boolean),
  /** For a permission the rules read as what can't be undone: what its card says (ADR-097). */
  irreversible: Schema.optional(Irreversible),
  /**
   * For a call that waits while the person is away: where else it reached them, and when. The turn isn't held by it: the
   * lead goes on with what doesn't need the answer, and the call is kept until answered.
   */
  reached: Schema.optional(Schema.Struct({ device: Schema.String, at: Schema.String })),
  /** For a call set aside so its lead could go on: it is told when the person answers. */
  setAside: Schema.optional(Schema.Boolean),
  /** For a step that needs the person: which, and why. */
  stuck: Schema.NullOr(StuckStep),
  /** For a Local task's checkout: what Althar asks before it takes it (ADR-091). */
  checkout: Schema.optional(CheckoutAsk),
  /** For an agent's question: what it asks, field by field; it is answered in the thread, where it was asked. */
  question: Schema.optional(
    Schema.Struct({
      message: Schema.String,
      fields: Schema.Array(QuestionField),
      /** Why it asks, in a line: what the agent said just before. */
      why: Schema.optional(Schema.String),
      /** Who asks: the agent and model of the session that asked. */
      askedBy: Schema.optional(Schema.Struct({ agentId: Schema.String, model: Schema.NullOr(Schema.String) })),
    }),
  ),
  /**
   * For a permission: what an "always" answer would keep in the project's
   * rules (ADR-018), and the scopes Allow always and Deny always each hold
   * for; none offered for an answer whose rule wouldn't hold, as Allow
   * always for what always asks. Absent where it can't be kept as a rule.
   */
  always: Schema.optional(
    Schema.Struct({
      /** This exact command; null where it runs none. */
      command: Schema.NullOr(Schema.String),
      /** How its command starts, as a rule keeps it: `git status`. */
      prefix: Schema.NullOr(Schema.String),
      kind: Schema.NullOr(RuleKind),
      allow: Schema.Array(AlwaysScope),
      deny: Schema.Array(AlwaysScope),
    }),
  ),
  createdAt: Schema.String,
})
export type AttentionRequest = typeof AttentionRequest.Type

/**
 * A file a task changed, from its base to its worktree as it stands: how,
 * how much, and whether some of that isn't committed yet, so isn't in what
 * Althar pushes.
 */
export const ChangedFile = Schema.Struct({
  path: Schema.String,
  /** Where it was, for a file that moved. */
  from: Schema.NullOr(Schema.String),
  status: Schema.Literals(['added', 'modified', 'deleted', 'renamed']),
  add: Schema.Number,
  del: Schema.Number,
  binary: Schema.Boolean,
  uncommitted: Schema.Boolean,
})
export type ChangedFile = typeof ChangedFile.Type

/** A line of a diff: a hunk's head, or a line of the file, with its numbers and, for a changed line, the stretch that differs. */
export const DiffLine = Schema.Union([
  Schema.Struct({ kind: Schema.Literal('hunk'), text: Schema.String }),
  Schema.Struct({ kind: Schema.Literal('context'), old: Schema.Number, new: Schema.Number, text: Schema.String }),
  Schema.Struct({
    kind: Schema.Literal('added'),
    new: Schema.Number,
    text: Schema.String,
    changed: Schema.optional(Schema.Array(Schema.String)),
  }),
  Schema.Struct({
    kind: Schema.Literal('removed'),
    old: Schema.Number,
    text: Schema.String,
    changed: Schema.optional(Schema.Array(Schema.String)),
  }),
])
export type DiffLine = typeof DiffLine.Type

/**
 * Something a review of a task found, as it stands: what the reviewer said,
 * in which review, and what the lead did about it. `at` is where it points
 * in the task's change as it is now, its line carried past what changed
 * since the review read it; null where it points at no file of the change's
 * repositories (a picture, a check), or at one gone since.
 */
export const TaskFinding = Schema.Struct({
  id: Schema.String,
  /** The review that found it, by its attempt: what a review's report names. */
  review: Schema.String,
  /** The review round that found it, from 0. */
  round: Schema.Number,
  severity: Finding.fields.severity,
  /** The finding in a line, as its reviewer titled it; null from a reviewer that gave none. */
  title: Schema.NullOr(Schema.String),
  claim: Schema.String,
  /** Where the reviewer said, as it read the change. */
  file: Schema.NullOr(Schema.String),
  line: Schema.NullOr(Schema.Number),
  at: Schema.NullOr(
    Schema.Struct({
      /** As the task's Changes view names it: with its repository's slug first, for a task of several. */
      path: Schema.String,
      /** Its line in the file now, from 1; null where the reviewer named the file alone. */
      line: Schema.NullOr(Schema.Number),
      /** The task changed the file since the review read it, the line it points at among what changed. */
      changed: Schema.Boolean,
      /** The task's change leaves the file as it was: it is in the change only because the finding names it. */
      untouched: Schema.Boolean,
    }),
  ),
  state: Schema.Literals(['open', 'fixed', 'set_aside']),
  /** The lead's words on it: what changed, for one fixed; why it stays, for one set aside. */
  reason: Schema.NullOr(Schema.String),
  /** The commit the lead said fixed it. */
  commit: Schema.NullOr(Schema.String),
})
export type TaskFinding = typeof TaskFinding.Type

/**
 * What the reviews of one of a task's runs found, oldest review first, each
 * review's in the reviewer's order; read from the store and git when asked
 * for. `review` is the review asked about, where one was and is known.
 */
export const TaskFindings = Schema.Struct({ findings: Schema.Array(TaskFinding), review: Schema.NullOr(Schema.String) })
export type TaskFindings = typeof TaskFindings.Type

/** One file's diff, read from git when asked for, never kept: its lines, cut short past a limit and saying so. */
export const FileDiff = Schema.Struct({
  file: ChangedFile,
  lines: Schema.Array(DiffLine),
  truncated: Schema.Boolean,
  /** The lines are the whole file, every one of it from its first, unchanged ones too; not one read in hunks. Where it is absent, they are not known to be. */
  whole: Schema.optional(Schema.Boolean),
})
export type FileDiff = typeof FileDiff.Type

/** One of a task's repositories that merges on this Mac, with no pull request: the default branch it goes into, and the head of its branch as last read. */
export const TaskRepositoryHere = Schema.Struct({
  /** Its slug, which merging names it by. */
  repository: Schema.String,
  name: Schema.String,
  branch: Schema.String,
  head: Schema.NullOr(Schema.String),
  /**
   * Where the task's own branch stands on the repository's remote, for
   * pushing it without a connection: the remote it goes to, whether the
   * remote has it, how many commits of it the remote doesn't have, and the
   * host's page for a new pull request from it, where that can be told.
   * None for a repository without a remote. How many it doesn't have is
   * null until the remote says, as the task is looked at, unless this
   * computer knows it has them all.
   */
  remote: Schema.optional(
    Schema.NullOr(
      Schema.Struct({
        name: Schema.String,
        /** The task's branch, as it is named there. */
        branch: Schema.String,
        pushed: Schema.Boolean,
        ahead: Schema.NullOr(Schema.Number),
        newPullRequest: Schema.NullOr(Schema.String),
      }),
    ),
  ),
})
export type TaskRepositoryHere = typeof TaskRepositoryHere.Type

/** A repository a task merged into its default branch here, and how that branch stands with its remote. */
export const TaskRepositoryMerged = Schema.Struct({
  repository: Schema.String,
  name: Schema.String,
  branch: Schema.String,
  /** The branch it follows there: origin/main. */
  remote: Schema.NullOr(Schema.String),
  /** Commits on the branch here the remote doesn't have. */
  ahead: Schema.Number,
})
export type TaskRepositoryMerged = typeof TaskRepositoryMerged.Type

/**
 * Where a step of a task's graph stands: done; running (an agent on it); waiting (on a call of the person's); held (until an
 * agent is free or back from its usage limit); failed; cancelled (cut short, as a stop does); next (still to come).
 */
export const GraphStepState = Schema.Literals(['done', 'running', 'waiting', 'held', 'failed', 'cancelled', 'next'])
export type GraphStepState = typeof GraphStepState.Type

/** A step of a round of work, as the runtime's graph has it: one node, however many times it was tried. */
export const GraphStep = Schema.Struct({
  /** Its node's id, or, for a step still to come, its round's id with its key and iteration. */
  id: Schema.String,
  key: Schema.Literals(['implement', 'review', 'settle', 'publish']),
  /** The how-manyth review, or the settling of the how-manyth review, from 0, as a step's report counts it. */
  iteration: Schema.Int,
  state: GraphStepState,
  /** What it is held for, while it is. */
  hold: Schema.NullOr(Schema.Literals(['usage_limit', 'agent_unavailable', 'machine_busy'])),
  /** The agent on its last try, on which model; the one its plan names for a step to come; none for Althar's own (publishing). */
  agentId: Schema.NullOr(Schema.String),
  model: Schema.NullOr(Schema.String),
  /** When its first try started, and its last ended. */
  startedAt: Schema.NullOr(Schema.String),
  endedAt: Schema.NullOr(Schema.String),
  /** A change to the steps put it in after its round began, as making a quick task a change does. */
  added: Schema.Boolean,
})
export type GraphStep = typeof GraphStep.Type

/**
 * A round of work of a task: its plan's run, or a follow-up (ADR-034), with its steps in the order they ran, then those
 * still to come.
 */
export const GraphRound = Schema.Struct({
  /** Its run's id. */
  id: Schema.String,
  followUp: Schema.Boolean,
  /** A Ship's run (a task is a conversation plus parts): the person shipped what waited, with no work step. Absent otherwise. */
  ships: Schema.optional(Schema.Boolean),
  createdAt: Schema.String,
  endedAt: Schema.NullOr(Schema.String),
  /** What the person said that started it, for a follow-up: their message, or what the coordinator passed on. */
  said: Schema.NullOr(Schema.Struct({ itemId: Schema.String, text: Schema.String, relayed: Schema.Boolean })),
  /** When a change to its steps added to them, if one did. */
  changedAt: Schema.NullOr(Schema.String),
  steps: Schema.Array(GraphStep),
  /** The helpers its lead started in it (ADR-087), each a lane of its model's on the Graph face. Absent where none. */
  helpers: Schema.optional(
    Schema.Array(
      Schema.Struct({
        id: Schema.String,
        name: Schema.String,
        agentId: Schema.String,
        model: Schema.NullOr(Schema.String),
        state: Schema.Literals(['working', 'done', 'stopped', 'failed']),
        startedAt: Schema.String,
        endedAt: Schema.NullOr(Schema.String),
      }),
    ),
  ),
})
export type GraphRound = typeof GraphRound.Type

/** A task's thread: its task and project, the agent working on it, the calls waiting on the person, and a page of its items. */
export const ThreadSnapshot = Schema.Struct({
  threadId: Schema.String,
  /** The runtime's placement for a new message, including work between sessions. */
  accepting: Schema.optional(Schema.Literals(['now', 'queued'])),
  /** The complete visual collection, read independently of the thread's report limit. */
  gallery: Schema.optional(EvidenceGallery),

  /** Changes when undo rewrites the visible conversation; pages from an older version must be dropped. */
  conversationVersion: Schema.optional(Schema.Int),
  /** Delivered messages with a complete file checkpoint, eligible for Undo from here. */
  undoable: Schema.optional(Schema.Array(Schema.String)),
  cursor: Cursor,
  position: Schema.optional(FeedPosition),
  /** What the task used of each account its agents ran on, in every thread of it, its reviews' too (ADR-084). */
  usage: Schema.optional(Schema.Array(AccountUse)),
  project: Schema.Struct({ id: Schema.String, name: Schema.String }),
  /** Where the project's repository is hosted, and whether Althar is connected there: what a pull request needs. */
  host: Schema.NullOr(Schema.Struct({ product: Product, name: Schema.String, webUrl: Schema.String, connected: Schema.Boolean })),
  task: Schema.Struct({
    id: Schema.String,
    goal: Schema.optional(Schema.NullOr(ThreadGoal)),
    title: Schema.String,
    description: Schema.String,
    /** What the person asked for, in their words, which its thread opens with; null for a task made before Althar kept it. */
    request: Schema.NullOr(Schema.String),
    /** The images the person sent with it, as their message to the coordinator shows them; none where they sent none. */
    requestPictures: Schema.optional(Schema.Array(Picture)),
    /** The files and folders they sent with it, as that message shows them. */
    requestFiles: Schema.optional(Schema.Array(AttachedFile)),
    slug: Schema.String,
    state: Schema.String,
    branch: Schema.NullOr(Schema.String),
    worktree: Schema.NullOr(Schema.String),
    /** It works Local, its folder the repository's own checkout here (ADR-091); absent for a worktree. */
    local: Schema.optional(Schema.Boolean),
    /** A chat on Scratch, off the board's lanes (a task is a conversation plus parts); absent for a task on the board. */
    scratch: Schema.optional(Schema.Boolean),
    /**
     * An artifact's own chat (ADR-104, "Talking to an artifact"): the canvas it is about, or null while it draws its first
     * version. It opens as the artifact, never as a task. Absent for any other task.
     */
    artifact: Schema.optional(Schema.Struct({ canvasId: Schema.NullOr(Schema.String) })),
    /**
     * Its changes, where it holds several (a task is a conversation plus parts, "The header lists every change"): each by
     * name and branch, the change it is stacked on or waits for, its pull request's link, whether commits wait for Ship on
     * it, and the helper at work on it. Absent with one change, whose row is the worktree's and its pull request's.
     */
    lines: Schema.optional(
      Schema.Array(
        Schema.Struct({
          id: Schema.String,
          name: Schema.String,
          branch: Schema.String,
          stackedOn: Schema.NullOr(Schema.String),
          waitsFor: Schema.NullOr(Schema.String),
          url: Schema.NullOr(Schema.String),
          waiting: Schema.Boolean,
          helper: Schema.NullOr(Schema.String),
        }),
      ),
    ),
    /** The helpers its lead started that are at work (ADR-087): each by name, the change it works on, and its model. */
    helpers: Schema.optional(
      Schema.Array(Schema.Struct({ id: Schema.String, name: Schema.String, change: Schema.NullOr(Schema.String), model: Schema.String })),
    ),
    /**
     * A move between a worktree and Local the person asked for that waits (a task is a conversation plus parts): where to,
     * and why, in words. `seen`, where it asks first, about a checkout on a branch of the person's own: what it was on and at,
     * which Switch it holds for.
     */
    moving: Schema.optional(
      Schema.Struct({
        to: WorksIn,
        why: Schema.String,
        seen: Schema.optional(Schema.Struct({ branch: Schema.NullOr(Schema.String), head: Schema.String })),
      }),
    ),
    /** Started Local, what it waits for before its lead starts, as its card says. */
    waitsForCheckout: Schema.optional(Schema.NullOr(CheckoutWait)),
    /** The tasks its plan waits for, and how each stands, as its card says (tasks wait for their blockers). */
    waitsFor: Schema.optional(Schema.Array(TaskBlocker)),
    /** The open tasks that wait for it, as its card says. */
    waitedBy: Schema.optional(Schema.Array(LinkedTask)),
    /** The branch its work goes into, where it isn't its repository's default (ADR-093): release/0.8.0; absent for the default. */
    toward: Schema.optional(Schema.String),
    /**
     * Its folder, where it isn't on this computer as it should be: removed once
     * the task finished (ADR-056), or coming back, from its branch, and
     * setting up again. Absent while it is here.
     */
    folder: Schema.optional(Schema.Literals(['removed', 'returning'])),
    baseRef: Schema.NullOr(Schema.String),
    /** Where it stands, as its card says: ready once its run passed review. */
    phase: Schema.NullOr(TaskPhase),
    /** Stopped, no agent on it: what stopped its lead, and when, as its card says. Absent while it isn't stopped. */
    stopped: Schema.optional(Schema.NullOr(TaskStopped)),
    /** Stopped, with its open pull request ready to merge as it stands: it can be accepted all the same, as its card says. */
    mergeable: Schema.optional(Schema.Literal(true)),
    /** What it makes, read from what it has now, as its card says: where it opens, an outputs view for a change only. */
    kind: Schema.optional(TaskKind),
    /** Why its lead couldn't resolve a conflict, or fix the checks on the merge, which is the person's now, as its card says. */
    handedBack: Schema.optional(Schema.NullOr(Schema.String)),
    /** Why the checks failing on its pull request are the person's, as its card says (ADR-070). */
    checksBack: Schema.optional(Schema.NullOr(Schema.String)),
    /** Why its conflict with its default branch wasn't asked of its lead, as its card says, beside Resolve now. */
    conflictUnsent: Schema.optional(Schema.NullOr(Schema.String)),
    /** Why Althar couldn't look for a conflict with its default branch, as its card says, beside Look again. */
    conflictUnchecked: Schema.optional(Schema.NullOr(Schema.String)),
    /** When its lead made it a change, where it began as a quick task: what it showed before was a prototype's, not the change's. */
    madeChangeAt: Schema.optional(Schema.NullOr(Schema.String)),
    /** Its step held until an agent's usage limit resets: which agent, and when it is back. */
    waits: Schema.NullOr(HeldForLimit),
    /** Its step held for the connection: absent or null otherwise (ADR-060). */
    reconnects: Schema.optional(Schema.NullOr(HeldForConnection)),
    externalWait: Schema.optional(HeldForExternal),
    /** It waits for a place among the agents this machine runs at once: how many are busy, and how many it runs at once. */
    queued: Schema.NullOr(Queued),
    /** Its place in its project's Up next, waiting for a place, as its card says: 1 gets one first; absent out of it. */
    place: Schema.optional(Schema.Int),
    /** It waits up next behind another of its tasks, or is a plan waiting to start, so the person can put it at the front. */
    front: Schema.optional(Schema.Boolean),
    /** Its plan's steps, as its header's track shows them; empty without a plan. */
    steps: Schema.Array(PlanStep),
    /** Its plan's ending: a first or new pull request goes through Ship and its review, even before a hold was recorded. */
    end: Schema.optional(Schema.NullOr(TaskEnd)),
    /** Its rounds of work as its graph had them, oldest first: what its Graph face draws. Absent from a runtime before it. */
    graph: Schema.optional(Schema.Array(GraphRound)),
    /** Who leads it, running or not: the last agent on its thread, on its model and account, else the one its plan names. */
    lead: Schema.NullOr(
      Schema.Struct({ agentId: Schema.String, model: Schema.NullOr(Schema.String), account: Schema.NullOr(Schema.String) }),
    ),
    /** The step it is on, by key, while it runs, and since when. */
    step: Schema.NullOr(Schema.String),
    stepAt: Schema.NullOr(Schema.String),
    /** When its work started, and when it settled: how long it has run. */
    startedAt: Schema.NullOr(Schema.String),
    settledAt: Schema.NullOr(Schema.String),
    /** The (first) issue it came from. */
    issue: Schema.NullOr(IssueSummary),
    /** It does only part of its (first) issue: its merge comments on it and leaves it open, rather than closing it. */
    issuePartOf: Schema.optional(Schema.Boolean),
    /** Each issue it came from, on any trackers, the first being `issue`, each with its own `partOf`. Absent from a runtime before. */
    fromIssues: Schema.optional(Schema.Array(TaskIssue)),
    /** Its pull requests, as last seen, oldest first. */
    changes: Schema.Array(ChangeSummary),
    /** Commits after its last pull request merged or closed, in none yet: what Open a new pull request opens one with. */
    unshipped: Schema.optional(Schema.NullOr(Unshipped)),
    /** What waits on its branch for Ship, as its card has it (`TaskCard.held`). Absent while nothing is held. */
    held: Schema.optional(HeldForShip),
    /** When its lead last answered the person unseen, as its card has it (`TaskCard.replied`). */
    replied: Schema.optional(Schema.String),
    /** Its review after a merge, under way or waiting on the person, as its card has it (`TaskCard.afterMerge`). */
    afterMerge: Schema.optional(AfterMergeReview),
    /** A change ready that built nothing: no commits on its branch, no pull request open or merged. Absent otherwise. */
    nothingBuilt: Schema.optional(Schema.Boolean),
    /** The review of its run under way can still be skipped, as the person may (ADR-034). */
    skipReview: Schema.optional(Schema.Boolean),
    /** The route its Ship takes when pressed without one chosen, while something waits for Ship. Absent otherwise. */
    shipRoute: Schema.optional(ShipRouteOf),
    /** Its Ship under way: the route and the stop it is at. Absent while none is. */
    shipping: Schema.optional(ShipUnderWay),
    /**
     * It can be made a change in one move, as its menu's Make it a change does: begun, of its own work, not merged, and
     * ending with no pull request (a prototype, a chat, a quick task).
     */
    toChange: Schema.optional(Schema.Boolean),
    /** It runs a round of work after its plan. */
    followUp: Schema.optional(Schema.Boolean),
    /** What it changed since it started, committed or not, file by file, and in how many commits; empty without a worktree here. */
    files: Schema.Array(ChangedFile),
    commits: Schema.Number,
    /** Its repositories with no pull request, not merged yet, which merge here. */
    here: Schema.Array(TaskRepositoryHere),
    /** Those it merged here: into which branch, the remote that branch follows (none for a repository without one), and how many commits that remote doesn't have yet. */
    merged: Schema.Array(TaskRepositoryMerged),
    /** What the person can do to it as a whole now, in its menu's order. */
    actions: Schema.Array(TaskAction),
    /** Its plan still waiting to start, by id, for starting it now; null once started, or where it has none. */
    planId: Schema.NullOr(Schema.String),
    /** The worker assigned to this task's accepted plan. */
    workerId: Schema.optional(Schema.NullOr(Schema.String)),
    /** A move between the home and its workers that waits for its lead's turn to end: where to (`home` or a worker), and why, in words. */
    placing: Schema.optional(Schema.Struct({ to: Schema.String, why: Schema.String })),
    /** What it can run in its worktree, in the project's order, the first its default (ADR-044); empty where nothing says how. */
    runnables: Schema.Array(Runnable),
    /** What Althar runs of it, in its worktree. */
    launches: Schema.Array(Launch),
    /**
     * Whether its lead resolves a conflict with its default branch on its
     * own, unasked: as the task says, or, where it says nothing (null), as
     * its project's rules do, which `project` is.
     */
    resolveConflicts: Schema.Struct({ task: Schema.NullOr(Schema.Boolean), project: Schema.Boolean }),
    /**
     * Whether everything its agents ask is allowed, short of what its project
     * never allows: turned on for the task (`task`), or by its project's
     * rules for every task (`project`).
     */
    allowEverything: Schema.Struct({ task: Schema.Boolean, project: Schema.Boolean }),
    /** Someone else's pull request it reviews, where it is a review: its thread opens with it, and its view says what the lead can reach. */
    review: Schema.optional(Schema.NullOr(ReviewBrief)),
  }),
  session: Schema.NullOr(SessionSummary),
  /** Whether Try again can act now, from the runtime's retry rule. */
  retryable: Schema.optional(Schema.Boolean),
  attention: Schema.Array(AttentionRequest),
  /** The newest items before the page's start, oldest first. */
  items: Schema.Array(ThreadItem),
  /** There are items before these. */
  earlier: Schema.Boolean,
  /** Its steps' reports, on this page or not, newest two hundred: its finished view is read from the lead's, its graph from all. */
  reports: Schema.Array(ThreadItem),
  /** Where the time went of each turn its page's items came in, that kept it; absent from a runtime before it. */
  turns: Schema.optional(Schema.Array(TurnTime)),
  /** Every task its lead started, oldest first, whatever page of its thread says so and however long ago they settled. */
  started: Schema.optional(
    Schema.Array(Schema.Struct({ taskId: Schema.String, slug: Schema.String, title: Schema.String, threadId: Schema.String })),
  ),
})
export type ThreadSnapshot = typeof ThreadSnapshot.Type

/** A task on the board: its card, how it ended, and, ready without a pull request, how big its change is. */
export const BoardTask = Schema.Struct({
  ...TaskCard.fields,
  state: Schema.String,
  createdAt: Schema.String,
  settledAt: Schema.NullOr(Schema.String),
  /** What a ready task, or a change at work, changed when it has no pull request to say so: its files, and lines added and removed. */
  changed: Schema.NullOr(Schema.Struct({ files: Schema.Number, add: Schema.Number, del: Schema.Number })),
  /** A ready task's repositories with no pull request, not merged yet, which merge here. */
  here: Schema.Array(TaskRepositoryHere),
})
export type BoardTask = typeof BoardTask.Type

/** A call that waits on the person, with the task it holds. */
export const BoardCall = Schema.Struct({
  ...AttentionRequest.fields,
  /** The task it waits in; null for a question the coordinator asks, which waits in its conversation. */
  taskId: Schema.NullOr(Schema.String),
  threadId: Schema.String,
  taskTitle: Schema.NullOr(Schema.String),
  taskSlug: Schema.NullOr(Schema.String),
})
export type BoardCall = typeof BoardCall.Type

/** A task on the home, from any project: running, stopped, waiting on a call, or ready to accept. */
export const HomeTask = Schema.Struct({ ...BoardTask.fields, projectId: Schema.String })
export type HomeTask = typeof HomeTask.Type

/** A call on the home, from any project. */
export const HomeCall = Schema.Struct({ ...BoardCall.fields, projectId: Schema.String })
export type HomeCall = typeof HomeCall.Type

/** The task something the loop did happened to. */
const HomeEventTask = Schema.Struct({ id: Schema.String, threadId: Schema.String, slug: Schema.String, title: Schema.String })

/**
 * Something the loop did while the person was away, never something they
 * did: a step ending, with its result; a usage limit or a step gone quiet
 * that it dealt with; or permission asks answered within the projects'
 * rules, counted across every project.
 */
export const HomeEvent = Schema.Union([
  Schema.Struct({
    kind: Schema.Literal('step'),
    id: Schema.String,
    at: Schema.String,
    projectId: Schema.String,
    task: HomeEventTask,
    result: StepResultItem.fields.content,
  }),
  Schema.Struct({
    kind: Schema.Literal('dealt'),
    id: Schema.String,
    at: Schema.String,
    projectId: Schema.String,
    task: HomeEventTask,
    /** What it dealt with: an agent out of usage, or a step gone quiet. */
    about: Schema.Literals(['limit', 'stall']),
    title: Schema.String,
    description: Schema.NullOr(Schema.String),
  }),
  Schema.Struct({
    kind: Schema.Literal('answered'),
    id: Schema.String,
    /** Omitted by older runtimes, whose answers all came from the rules. */
    by: Schema.optional(Schema.Literals(['rules', 'coordinator'])),
    /** The first of them. */
    at: Schema.String,
    count: Schema.Number,
  }),
])
export type HomeEvent = typeof HomeEvent.Type

/**
 * The home: every project, and across them, what waits on the person, what
 * runs, and what the loop did since they last left the home here, newest
 * first. Which section each goes in is the window's to say.
 */
export const HomeSnapshot = Schema.Struct({
  cursor: Cursor,
  position: Schema.optional(FeedPosition),
  /** When the person last left the home on this Mac; null before they ever did. */
  looked: Schema.NullOr(Schema.String),
  /** What the loop did is read from: when they last left the home, unless the window says. */
  since: Schema.String,
  tasks: Schema.Array(HomeTask),
  calls: Schema.Array(HomeCall),
  events: Schema.Array(HomeEvent),
  projects: Schema.Array(ProjectSummary),
})
export type HomeSnapshot = typeof HomeSnapshot.Type

/**
 * A project's board: every task it hasn't settled, and the most recently
 * settled, each with its card; and every call that waits on the person.
 * Which lane each goes in is the window's to say.
 */
export const BoardSnapshot = Schema.Struct({
  cursor: Cursor,
  position: Schema.optional(FeedPosition),
  tasks: Schema.Array(BoardTask),
  calls: Schema.Array(BoardCall),
  /** How many tasks the project has settled (done or abandoned), in all: `tasks` holds only the most recent of them. */
  settledTotal: Schema.Number,
})
export type BoardSnapshot = typeof BoardSnapshot.Type

/**
 * How the coordinator's thread is read: the person can clear its view, which
 * starts the thread where they cleared it and leaves the conversation to the
 * coordinator and to Show earlier, or forget the conversation altogether.
 */
export const ConversationView = Schema.Struct({
  /** The view was cleared: the thread starts at the clear, with what is still open carried in. */
  cleared: Schema.Boolean,
  /** The conversation before the clear is read in the thread's place. */
  earlierOpen: Schema.Boolean,
  /** The sequence where the cleared view begins; null while the view is whole. An item before it belongs to the earlier conversation. */
  from: Schema.NullOr(Schema.Int),
  /** There is something in the view to clear. */
  clearable: Schema.Boolean,
  /** There is a conversation to forget: its messages, or the session that holds it. */
  forgettable: Schema.Boolean,
  /** Moves on whenever the view is cleared, opened on the earlier conversation or restored, or the conversation is forgotten: pages read before it are of another thread. */
  version: Schema.Int,
})
export type ConversationView = typeof ConversationView.Type

/**
 * A project's coordinator thread: the agent working on it, if one is, the one
 * it would start on, and a page of its items. The coordinator starts when you
 * first say something to it.
 */
export const CoordinatorSnapshot = Schema.Struct({
  threadId: Schema.String,
  /** The runtime's placement for a new message, including work between sessions. */
  accepting: Schema.optional(Schema.Literals(['now', 'queued'])),
  cursor: Cursor,
  position: Schema.optional(FeedPosition),
  /** What the coordinator used today, since this computer's midnight, of each account it ran on (ADR-084). */
  usage: Schema.optional(Schema.Array(AccountUse)),
  project: Schema.Struct({ id: Schema.String, name: Schema.String }),
  session: Schema.NullOr(SessionSummary),
  /** Whether Try again can act now, from the runtime's retry rule. */
  retryable: Schema.optional(Schema.Boolean),
  /** The agent, model and effort it starts on: whatever you used last. Unavailable when that agent isn't signed in. */
  suggested: Schema.NullOr(
    Schema.Struct({
      agentId: Schema.String,
      agentName: Schema.String,
      model: Schema.NullOr(Schema.String),
      effort: Schema.NullOr(Schema.String),
      available: Schema.Boolean,
    }),
  ),
  items: Schema.Array(ThreadItem),
  earlier: Schema.Boolean,
  /** Where the time went of each turn its page's items came in, that kept it; absent from a runtime before it. */
  turns: Schema.optional(Schema.Array(TurnTime)),
  view: ConversationView,
  /** Where the project's repository is hosted, when its remote says, and whether Althar is connected to it there. */
  host: Schema.NullOr(Schema.Struct({ product: Product, name: Schema.String, webUrl: Schema.String, connected: Schema.Boolean })),
  /** What the project runs, in its order, the first its default (ADR-044), as run in the default branch's copy; empty where nothing says how. */
  runnables: Schema.Array(Runnable),
  /** What Althar runs of the project's default branch. */
  launches: Schema.Array(Launch),
})
export type CoordinatorSnapshot = typeof CoordinatorSnapshot.Type

/** Items to a page, when a client doesn't say. */
export const PAGE = 100

/**
 * What changes, as it happens. `Changed` says a record changed, from the
 * store's change feed, with its cursor and, when it belongs to one, its
 * thread: a client reads again what shows it. `Streaming` is an agent's
 * message or thought as far as it has come, whole each time, before the store
 * has all of it: a client shows it in place of the item's text. `Context` is
 * how full the context of the agent on a thread is, as it last said. Neither
 * is in the feed, so they have no cursor.
 */
/** Who does a step of a plan being drafted, once the coordinator has written it and Althar knows the model. */
export const DraftStep = Schema.Struct({
  agentId: Schema.String,
  model: Schema.NullOr(Schema.String),
  effort: Schema.NullOr(Schema.String),
})
export type DraftStep = typeof DraftStep.Type

/**
 * A task the coordinator is drafting now, as far as it has written it, so its
 * card shows from the moment the draft begins: its title, whether its
 * description is written, the task it became once drafted, and its plan as
 * that is written. It lasts the coordinator's turn; once planned, its card is
 * in the thread.
 */
export const Draft = Schema.Struct({
  key: Schema.String,
  title: Schema.NullOr(Schema.String),
  brief: Schema.Boolean,
  taskId: Schema.NullOr(Schema.String),
  slug: Schema.NullOr(Schema.String),
  planning: Schema.Boolean,
  lead: Schema.NullOr(DraftStep),
  review: Schema.NullOr(DraftStep),
  noReview: Schema.Boolean,
  preset: Schema.NullOr(Schema.String),
  planned: Schema.Boolean,
  /** The person held it while it was drafted: its plan comes held. */
  held: Schema.Boolean,
  /** Its plan's call failed and no other has begun: it says it has no plan, rather than sizing it for ever. */
  unplanned: Schema.optional(Schema.Boolean),
  /** Its task was discarded while it was drafted. */
  discarded: Schema.optional(Schema.Boolean),
})
export type Draft = typeof Draft.Type

/**
 * A terminal the person opened in a project: a shell of their own in a
 * pseudo-terminal, in the task's worktree, the project's repository, or the
 * folder a run ran in. It lives while Althar runs; none outlives it.
 */
export const ShownTerminal = Schema.Struct({
  id: Schema.String,
  projectId: Schema.String,
  /** The task whose worktree it opened in; null on the project. */
  taskId: Schema.NullOr(Schema.String),
  /** The run it was opened from, in that run's folder; null for none. */
  launchId: Schema.NullOr(Schema.String),
  /** The folder it opened in. */
  folder: Schema.String,
  /** Where that is, in words: the run's, the task's title, or the repository's name. */
  where: Schema.String,
  /** What runs in it in front now: the shell, or the program the person started from it (`vim`, `bun`). */
  title: Schema.String,
  /** Something besides the shell runs in it now: closing it stops that too. */
  busy: Schema.Boolean,
  startedAt: Schema.String,
  /** How its shell ended, where it did by itself and not well; one that ended well is gone. */
  exited: Schema.NullOr(Schema.Struct({ code: Schema.Number })),
})
export type ShownTerminal = typeof ShownTerminal.Type

/** What a terminal prints, as it comes: what it printed so far first, then each piece; and once, how its shell ended. */
export const TerminalChunk = Schema.Union([
  Schema.Struct({ _tag: Schema.Literal('Data'), data: Schema.String }),
  Schema.Struct({ _tag: Schema.Literal('Exit'), code: Schema.Number }),
])
export type TerminalChunk = typeof TerminalChunk.Type

const TerminalSize = Schema.Int.check(Schema.isBetween({ minimum: 2, maximum: 2_000 }))

export const WatchEvent = Schema.Union([
  Schema.Struct({
    _tag: Schema.Literal('Changed'),
    cursor: Cursor,
    /** Present on WatchFrom. Carry this into the next saved FeedPosition. */
    checkpoint: Schema.optional(Schema.String),
    aggregateType: Schema.String,
    aggregateId: Schema.String,
    projectId: Schema.NullOr(Schema.String),
    threadId: Schema.NullOr(Schema.String),
    /** On a task's change that was a rename: the title it was given, and whether an agent (a lead or the coordinator) gave it, not the person. */
    renamedTo: Schema.optional(Schema.String),
    renamedByAgent: Schema.optional(Schema.Boolean),
  }),
  Schema.Struct({
    _tag: Schema.Literal('Streaming'),
    threadId: Schema.String,
    itemId: Schema.String,
    /** Where the thread places the item, so a window with a cleared view can tell whether it is in it. */
    sequence: Schema.Int,
    /** What it is and who is saying it, so a client can show it before it has read the item. */
    kind: Schema.Literals(['agent_message', 'agent_thought']),
    agentId: Schema.String,
    /** Its text as far as it has come; to a watch that asked for `deltas`, what came after `offset`. */
    text: Schema.String,
    /**
     * To a watch that asked for `deltas`: how much of the item's text came
     * before `text`, which the same watch sent already. 0 sends it whole,
     * as the first time an item streams on that watch.
     */
    offset: Schema.optional(Schema.Int.check(Schema.isGreaterThanOrEqualTo(0))),
  }),
  Schema.Struct({ _tag: Schema.Literal('Context'), threadId: Schema.String, ...ContextUse.fields }),
  /** What the session on a thread has left running, whole each time it changes. */
  Schema.Struct({ _tag: Schema.Literal('Background'), threadId: Schema.String, background: Schema.Array(BackgroundCommand) }),
  /** What Althar runs of a project itself, whole each time it changes. */
  Schema.Struct({ _tag: Schema.Literal('Launches'), projectId: Schema.String, launches: Schema.Array(Launch) }),
  /** A project's terminals, whole each time one opens, closes, ends or starts or ends a program in front. */
  Schema.Struct({ _tag: Schema.Literal('Terminals'), projectId: Schema.String, terminals: Schema.Array(ShownTerminal) }),
  /** Every account's plan usage, whole each time it changes. */
  Schema.Struct({ _tag: Schema.Literal('PlanUsage'), usage: PlanUsage }),
  /** The tasks a coordinator thread is drafting now, as far as written, whole each time they change. */
  Schema.Struct({ _tag: Schema.Literal('Drafting'), threadId: Schema.String, drafts: Schema.Array(Draft) }),
  /** A command's output as far as it has come, while it runs: its last lines, whole each time, and how many came before them. */
  Schema.Struct({
    _tag: Schema.Literal('Output'),
    threadId: Schema.String,
    itemId: Schema.String,
    text: Schema.String,
    dropped: Schema.Number,
  }),
])
export type WatchEvent = typeof WatchEvent.Type

/** What a command printed, as kept: its end, and how many lines before it weren't kept. */
export const OutputText = Schema.Struct({ text: Schema.String, dropped: Schema.Number })
export type OutputText = typeof OutputText.Type

/** A markdown document an agent wrote, read from where it is now: its path as asked, its text, and how big. */
export const DocumentText = Schema.Struct({ path: Schema.String, body: Schema.String, bytes: Schema.Number, lines: Schema.Number })
export type DocumentText = typeof DocumentText.Type

/**
 * Where the code a thread's agent names is read from: a task's worktrees as
 * they are now, what isn't committed too; or, for the coordinator, each of
 * the project's repositories at its default branch, as this device last
 * fetched it. Each repository with its branch; where there are several, a
 * path starts with its repository's slug.
 */
export const CodePlace = Schema.Struct({
  kind: Schema.Literals(['task', 'default']),
  repositories: Schema.Array(Schema.Struct({ slug: Schema.String, name: Schema.String, branch: Schema.String })),
})
export type CodePlace = typeof CodePlace.Type

const CodeLine = Schema.Int.check(Schema.isGreaterThanOrEqualTo(1))

/**
 * A file a name in a message names, there: by its path as the place names
 * it, with the lines the name gave, if any. A name in code (`listEditors`)
 * names the one file that declares it, at that line. What its task changed
 * in it, against where the task's branch started; and, on the default branch,
 * how it was when the message was said, where it changed since, with where
 * the lines named are now (null: they were rewritten since).
 */
export const CodeFile = Schema.Struct({
  kind: Schema.Literal('file'),
  /** The name, as the agent wrote it. */
  name: Schema.String,
  path: Schema.String,
  line: Schema.optional(CodeLine),
  end: Schema.optional(CodeLine),
  /** The name in code it named, where it named one rather than the file. */
  symbol: Schema.optional(Schema.String),
  /** Found by its file's name alone: the one file of that name, or the one in a folder the message names. */
  byName: Schema.Boolean,
  bytes: Schema.Number,
  /** Its lines; none counted for what isn't text, or is too large to read. */
  lines: Schema.Number,
  /** Text to show; not text; or too large to read here. */
  content: Schema.Literals(['text', 'binary', 'large']),
  changed: Schema.NullOr(Schema.Struct({ add: Schema.Number, del: Schema.Number })),
  since: Schema.NullOr(
    Schema.Struct({
      /** The commit it was read at when said. */
      commit: Schema.String,
      /** When the message was said. */
      said: Schema.String,
      /** Where the lines named are now; null where they were rewritten since; absent where it named none. */
      now: Schema.optional(Schema.NullOr(Schema.Struct({ line: CodeLine, end: Schema.optional(CodeLine) }))),
    }),
  ),
})
export type CodeFile = typeof CodeFile.Type

/**
 * What a name in a message names: a file; a path that isn't there, with
 * files of nearly its name; or a file's name that several files have, which
 * the message doesn't tell apart. A name that is none of these, such as a
 * command or a word, isn't code, and isn't answered.
 */
export const CodeFound = Schema.Union([
  CodeFile,
  Schema.Struct({ kind: Schema.Literal('missing'), name: Schema.String, path: Schema.String, near: Schema.Array(Schema.String) }),
  Schema.Struct({
    kind: Schema.Literal('several'),
    name: Schema.String,
    line: Schema.optional(CodeLine),
    end: Schema.optional(CodeLine),
    paths: Schema.Array(Schema.String),
  }),
])
export type CodeFound = typeof CodeFound.Type

/** The most names one message is asked about, and the most messages at once. */
export const CODE_NAMES = { perMessage: 100, messages: 200 } as const

/** A file's text, whole, or past a size the lines around the one asked for: `from` is its first line's number, `total` how many it has. */
export const CodeText = Schema.Struct({
  path: Schema.String,
  text: Schema.String,
  from: CodeLine,
  total: Schema.Number,
  cut: Schema.Boolean,
  /** Asked for as a picture: its bytes in base64 and their kind, with no text. */
  image: Schema.optional(Schema.Struct({ type: Schema.String, data: Schema.String })),
})
export type CodeText = typeof CodeText.Type

/** A stretch of what a found task holds, in order: the words that matched what was asked for are `hit`. */
export const FoundPart = Schema.Struct({ text: Schema.String, hit: Schema.Boolean })
export type FoundPart = typeof FoundPart.Type

/**
 * A task found by what it was about (ADR-035): enough to show it in a list
 * and open it. Where it stands is read as its card's phase is, from the
 * store and the agents at work, never from git.
 */
export const FoundTask = Schema.Struct({
  taskId: Schema.String,
  /** Its own thread, which opens it. */
  threadId: Schema.String,
  projectId: Schema.String,
  title: Schema.String,
  slug: Schema.String,
  phase: TaskPhase,
  /** As the store keeps it: draft, open, done or abandoned. */
  state: Schema.String,
  /** Its latest pull request, as its host writes it (#143, !12); null where it has none. */
  pullRequest: Schema.NullOr(Schema.String),
  /** When what it is found by last changed. */
  changedAt: Schema.String,
  /** What matched besides its title, a few words either side, ellipses where it was cut; null where only its title did, or nothing was asked for. */
  matched: Schema.NullOr(Schema.Array(FoundPart)),
})
export type FoundTask = typeof FoundTask.Type

/** The most a search finds at once. */
export const FOUND_MOST = 50

/** What a search found, best first. */
export const FoundTasks = Schema.Struct({ tasks: Schema.Array(FoundTask) })
export type FoundTasks = typeof FoundTasks.Type

const DocumentKind = Schema.Literals(['task', 'pull', 'issue', 'conversation', 'said', 'note'])

export const FinderQuery = Schema.Struct({
  text: Schema.String.check(Schema.isMaxLength(500)),
  projectId: Schema.optional(Schema.String),
  kinds: Schema.optional(Schema.Array(DocumentKind).check(Schema.isMaxLength(6))),
  /** Find related documents that contain at least one of the search words. */
  matchAny: Schema.optional(Schema.Boolean),
})
export type FinderQuery = typeof FinderQuery.Type

/** Local documents found by search. The original catalog is still paged. */
export const SearchDocument = Schema.Struct({
  id: Schema.String,
  kind: DocumentKind,
  projectId: Schema.String,
  threadId: Schema.NullOr(Schema.String),
  taskId: Schema.NullOr(Schema.String),
  itemId: Schema.NullOr(Schema.String),
  title: Schema.String,
  body: Schema.String,
  ref: Schema.String,
  url: Schema.NullOr(Schema.String),
  changedAt: Schema.String,
  state: Schema.String,
})
export type SearchDocument = typeof SearchDocument.Type
export const SearchDocuments = Schema.Struct({
  documents: Schema.Array(SearchDocument),
  next: Schema.NullOr(Schema.String),
  indexed: Schema.optional(Schema.Boolean),
  indexing: Schema.optional(Schema.Boolean),
})
export type SearchDocuments = typeof SearchDocuments.Type

/** A part of the whole, 0 to 1. */
const Part = Schema.Number.check(Schema.isBetween({ minimum: 0, maximum: 1 }))
/** A number of bytes. */
const Bytes = Schema.Number.check(Schema.isGreaterThanOrEqualTo(0))

/** How hard macOS works to find memory, in its own three levels: the honest sign memory is short, as a Mac keeps it full of cache on purpose. */
export const MemoryPressure = Schema.Literals(['normal', 'warning', 'critical'])
export type MemoryPressure = typeof MemoryPressure.Type

/**
 * Work Althar runs, and its part of this computer, with everything it
 * started: a task's (its lead's agent, its steps' agents and its runs), a
 * project's coordinator, or the project run on its default branch.
 */
export const LoadShare = Schema.Struct({
  kind: Schema.Literals(['task', 'coordinator', 'run']),
  projectId: Schema.String,
  /** The project's name. */
  project: Schema.String,
  /** The task's id, its own thread, which opens it, and its title; null for a coordinator or the default branch. */
  taskId: Schema.NullOr(Schema.String),
  threadId: Schema.NullOr(Schema.String),
  title: Schema.NullOr(Schema.String),
  /** The agent leading it; null for a run of the default branch, which has none. */
  agent: Schema.NullOr(Schema.Struct({ id: Schema.String, name: Schema.String })),
  /** Its part of all the CPU since the reading before. */
  cpu: Part,
  /** The memory its processes hold: what each has resident, added up. */
  memory: Bytes,
  processes: Schema.Int.check(Schema.isGreaterThanOrEqualTo(1)),
})
export type LoadShare = typeof LoadShare.Type

/** Althar itself and its part of this computer: the app, its windows and the runtime, without the work they started. */
export const LoadOwn = Schema.Struct({
  cpu: Part,
  memory: Bytes,
  processes: Schema.Int.check(Schema.isGreaterThanOrEqualTo(1)),
})
export type LoadOwn = typeof LoadOwn.Type

/** A reading of how hard this computer works: the whole of it, and Althar's work's part. */
export const LoadPoint = Schema.Struct({ cpu: Part, work: Part })
export type LoadPoint = typeof LoadPoint.Type

/**
 * How hard this computer works, as the runtime read it a moment ago, for the
 * window's bar: read when a window asks and, while the meter is on, on its
 * own, at most every few seconds however many windows ask.
 */
export const Load = Schema.Struct({
  /** All the CPU in use since the reading before, across every core. */
  cpu: Part,
  /** Memory in use and all of it. In use is as Activity Monitor counts it on a Mac: without what the system keeps as cache. */
  memoryUsed: Bytes,
  memoryTotal: Bytes,
  /** Null where the system doesn't say: anywhere but a Mac. */
  pressure: Schema.NullOr(MemoryPressure),
  /** Althar's work, most CPU first; null where its processes can't be read, as on Windows. */
  shares: Schema.NullOr(Schema.Array(LoadShare)),
  /** Althar itself, part of Althar's work as the bar counts it; null where its processes can't be read. */
  althar: Schema.NullOr(LoadOwn),
  /** The readings of the last two minutes, oldest first, one every few seconds. A gap of more than a few readings starts them afresh, so there may be fewer; none is made up. */
  history: Schema.Array(LoadPoint),
})
export type Load = typeof Load.Type

/** Where an installed skill came from: GitHub, or a folder the person imported. Althar ships none of its own. */
export const SkillSource = Schema.Literals(['github', 'local'])

/** One installed skill, as the skills page lists it. */
export const InstalledSkill = Schema.Struct({
  id: Schema.String,
  source: SkillSource,
  description: Schema.NullOr(Schema.String),
  license: Schema.NullOr(Schema.String),
  /** For one from GitHub: the repository, the folder in it, the ref it was installed from and the commit it is at. */
  repo: Schema.NullOr(Schema.String),
  subpath: Schema.NullOr(Schema.String),
  ref: Schema.NullOr(Schema.String),
  sha: Schema.NullOr(Schema.String),
  treeHash: Schema.String,
  review: Schema.Literals(['not-reviewed', 'reviewed']),
  /** Whether later runs are given it. */
  active: Schema.Boolean,
  /** Whether it has an earlier version to go back to. */
  canRollBack: Schema.Boolean,
  /**
   * Why it is broken, in words for the person, where Althar can't read what it keeps of it (its record or its stored
   * files): listed on its own, given to no run, while the rest are listed as they are (ADR-047). Absent when it reads.
   */
  problem: Schema.optional(Schema.String),
})
export type InstalledSkill = typeof InstalledSkill.Type

/** The skills store: off where the runtime has none. */
export const SkillList = Schema.Struct({
  enabled: Schema.Boolean,
  skills: Schema.Array(InstalledSkill),
})
export type SkillList = typeof SkillList.Type

export const SkillFinding = Schema.Struct({
  level: Schema.Literals(['reject', 'flag']),
  code: Schema.String,
  message: Schema.String,
  path: Schema.optional(Schema.String),
})

/** What a person reads before a version of a skill from GitHub is installed (`@althar/skills`' review card). */
export const SkillReviewCard = Schema.Struct({
  id: Schema.String,
  source: Schema.Struct({
    kind: Schema.Literal('github'),
    repo: Schema.String,
    ref: Schema.String,
    sha: Schema.String,
    subpath: Schema.String,
  }),
  treeHash: Schema.String,
  name: Schema.NullOr(Schema.String),
  description: Schema.NullOr(Schema.String),
  license: Schema.NullOr(Schema.String),
  instructions: Schema.String,
  files: Schema.Array(Schema.Struct({ path: Schema.String, bytes: Schema.Int, sha256: Schema.String, executable: Schema.Boolean })),
  findings: Schema.Array(SkillFinding),
  installable: Schema.Boolean,
  installed: Schema.NullOr(
    Schema.Struct({
      source: SkillSource,
      treeHash: Schema.String,
      review: Schema.Literals(['not-reviewed', 'reviewed']),
      active: Schema.Boolean,
      repo: Schema.optional(Schema.String),
      subpath: Schema.optional(Schema.String),
      sha: Schema.optional(Schema.String),
    }),
  ),
  changes: Schema.Array(
    Schema.Struct({
      path: Schema.String,
      change: Schema.Literals(['added', 'removed', 'changed']),
      lines: Schema.Array(Schema.Struct({ kind: Schema.Literals(['same', 'added', 'removed']), text: Schema.String })),
    }),
  ),
})
export type SkillReviewCard = typeof SkillReviewCard.Type

/** The skill folders a GitHub repository holds at the commit its ref names now, to choose one to review. */
export const SkillsFound = Schema.Struct({
  repo: Schema.String,
  ref: Schema.String,
  sha: Schema.String,
  paths: Schema.Array(Schema.String),
})
export type SkillsFound = typeof SkillsFound.Type

/** One GitHub skill's update check: current, a newer version to review, or why it couldn't be checked. */
export const SkillUpdate = Schema.Union([
  Schema.Struct({ id: Schema.String, state: Schema.Literal('current'), sha: Schema.String }),
  Schema.Struct({ id: Schema.String, state: Schema.Literal('available'), card: SkillReviewCard }),
  Schema.Struct({ id: Schema.String, state: Schema.Literal('failed'), error: Schema.String }),
])
export type SkillUpdate = typeof SkillUpdate.Type

/** Enforced by the runtime for each connection, including streaming calls. */
export class ClientAuthority extends RpcMiddleware.Service<ClientAuthority>()('@althar/contracts/ClientAuthority', { error: ApiError }) {}

/** A native host can subscribe without constructing the desktop's complete client. Uses the same authenticated API. */
export const AttentionApi = RpcGroup.make(
  Rpc.make('WatchAttention', { payload: {}, success: AttentionEvent, error: ApiError, stream: true }).annotate(SocketAllowed, true),
).middleware(ClientAuthority)

const socketCalls = new Set<string>([
  'IssueDevicePairing',
  'CreatePairingCode',
  'GetPairingStatus',
  'GetPhoneAccess',
  'SetPhoneAccess',
  'ListClientDevices',
  'RevokeConnectionDevice',
  'GetConnectionInfo',
  'Status',
  'ListProjects',
  'ListProjectWorkers',
  'GetProject',
  'GetTask',
  'GetThread',
  'GetThreadItem',
  'GetThreadItems',
  'ReadOutput',
  'ReadDocument',
  'ListCanvases',
  'ListArtifactsDrawing',
  'GetCanvas',
  'ReadCanvasText',
  'FindCode',
  'ReadCode',
  'GetFileDiff',
  'GetTaskFindings',
  'GetLineComments',
  'GetBoard',
  'GetOlderSettled',
  'GetHome',
  'GetCoordinator',
  'GetModels',
  'GetPlanUsage',
  'GetSettings',
  'GetLoad',
  'GetPlaces',
  'GetWorkers',
  'AddWorker',
  'CreateWorkerCode',
  'SetWorkerProjects',
  'SetWorkerAgentsAtOnce',
  'RemoveWorker',
  'UpdateWorker',
  'CancelWorkerUpdate',
  'SearchTasks',
  'GetSearchDocuments',
  'GetSearchFiles',
  'Watch',
  'Send',
  'SetThreadGoal',
  'TakeBack',
  'StartTask',
  'StartPlan',
  'HoldPlan',
  'PlacePlan',
  'CreateTask',
  'StopTask',
  'ResumeTask',
  'StartSession',
  'StopSession',
  'Interrupt',
  'SwitchAgent',
  'SetModel',
  'SetEffort',
  'SetAgent',
  'GetRepositoryScripts',
  'ReadLaunchPreview',
  'OpenLaunchPreviewSocket',
  'ReadLaunchPreviewSocket',
  'WriteLaunchPreviewSocket',
  'CloseLaunchPreviewSocket',
  // The status line along a home's window: the project's runs there, and terminals opened in its folders on the home.
  'RunProject',
  'ListLaunches',
  'ReadLaunchOutput',
  'StopLaunch',
  'ClearLaunch',
  'OpenTerminal',
  'ListTerminals',
  'AttachTerminal',
  'WriteTerminal',
  'ResizeTerminal',
  'CloseTerminal',
  'PrepareWorkerSnapshot',
  'ReadWorkerSnapshotChunk',
  'ReleaseWorkerSnapshot',
  'ReadWorkerFile',
  // A picture a thread shows, by its digest: what a window on another computer, or a phone, draws it from (PictureApi).
  'ReadPicture',
  // Making a project on the home the window is on: where its code comes from (a clone, a folder the home found, a new
  // repository there), by grants the home made, never a path the window names. An agent's task can do as much there.
  'FindHomeFolders',
  'GetMachine',
  'ListConnections',
  'ListHostRepositories',
  'ReadHostReach',
  'GetRepositories',
  'ReadFolder',
  'PlaceRepository',
  'MakeRepository',
  'PrepareFolder',
  'CloneRepository',
  'OpenProject',
  // Setting the home up from the window: the code hosts it works with, connected there (a token made on the host's page and
  // pasted, the home's own gh or glab sign-in, or the host's device sign-in where the home has Althar's app for it), and its
  // agents' accounts signed in there (the agent's page opened in the window's browser and its code pasted back, or a device
  // code). Each keeps its credential on the home, sealed out of its agents' reach, as one made on the home itself would.
  'GetConnectGuide',
  'FindServer',
  'StartSignIn',
  'GetSignIn',
  'CancelSignIn',
  'ConnectToken',
  'ConnectCli',
  'CheckConnection',
  'Disconnect',
  'AddAccount',
  'RenameAccount',
  'RemoveAccount',
  'SignOutAccount',
  'OrderAccounts',
  'FindAccounts',
  'SignInAccount',
  'StartAccountSignIn',
  'GetAccountSignIn',
  'PasteAccountSignInCode',
  'CancelAccountSignIn',
  // The home's own settings, changed from its window as Settings shows them under the home's name: how its tasks go, its
  // pull requests, its presets, how many agents work there at once, its automations and its finished tasks' folders.
  // What a project's rules give stays with the project's own settings, and what only the person decides with the person:
  // trusting outside code fully (SetRunOutside), removing finished tasks' folders and what they hold (CleanUpFolders,
  // RemoveTaskFolder), and removing a preset of their own (RemovePreset).
  'SetPlansAndReviews',
  'SetSendMidTurn',
  'SetNewProjectDefaults',
  'SetAutomationsPaused',
  'ListPresets',
  'EditPreset',
  'TunePreset',
  'ResetPreset',
  'SetPostTeamReviews',
  'SetCoAuthor',
  'SetReviewSeal',
  'SetReviewSealStyle',
  'SetShipRoute',
  'SetAgentsAtOnce',
  'GetTaskFolders',
  'SetFolderWait',
  // The home's MCP servers and skills, its agents' own (ADR-097): read, given to roles and projects, synced, added and
  // removed from its window. A server's sign-in runs the agent's own command where it is, opening a browser on the home,
  // so it stays with a window on that computer.
  'GetAgentTools',
  'GetServerDetail',
  'CheckServers',
  'SetToolRoles',
  'SetToolInProject',
  'SetToolSync',
  'SetToolKeptOut',
  'PickToolWay',
  'UndoToolSync',
  'AddServer',
  'RemoveServer',
  'ListSkills',
  'FindSkills',
  'StageSkill',
  'ApproveSkill',
  'CheckSkillUpdates',
  'RollBackSkill',
  'UninstallSkill',
])

/**
 * The code hosts a socket sets its home up with, by product and by service: connected, checked or removed there. A
 * tracker's connection, like a project's tracker, stays with the person's own window.
 */
export const SOCKET_CODE_HOSTS: ReadonlySet<string> = new Set<Product>(['github', 'gitlab', 'bitbucket_cloud', 'bitbucket_dc'])
export const SOCKET_CODE_SERVICES: ReadonlySet<string> = new Set<Service>(['github', 'gitlab', 'bitbucket'])

export const Disposition = Schema.Literals(['after_current', 'interrupt_and_continue'])
/** The same deny-by-default policy used at authenticated ingress, for clients that show their connection's capabilities. */
export const socketCanCall = (tag: string): boolean => tag === 'WatchFrom' || tag === 'WatchAttention' || socketCalls.has(tag)

/** The prompt returned to the composer after its turn and later conversation were undone. */
export const UndoTurnResult = Schema.Struct({
  prompt: Schema.String,
  restored: Schema.Int,
  messages: Schema.Array(UserMessageItem.fields.content),
})
export type UndoTurnResult = typeof UndoTurnResult.Type

const call = <const Tag extends string, P extends Schema.Struct.Fields, S extends Schema.Top>(tag: Tag, payload: P, success: S) =>
  Rpc.make(tag, { payload, success, error: ApiError }).annotate(SocketAllowed, socketCanCall(tag))

/** A command: what it says, and the client's id for it. */
const command = <const Tag extends string, P extends Schema.Struct.Fields, S extends Schema.Top>(tag: Tag, payload: P, success: S) =>
  call(tag, { commandId: CommandId, ...payload }, success)

const limit = Schema.optional(Schema.Int.check(Schema.isBetween({ minimum: 0, maximum: 500 })))

const ConnectionApi = RpcGroup.make(
  call('GetConnectionInfo', {}, ConnectionInfo),
  command('IssueDevicePairing', { tokenHash: PairingTokenHash }, PairingInvitation),
  // A call, not a command: a command's receipt would keep the code, a bearer, in the profile's database.
  call('CreatePairingCode', {}, PairingCodeMade),
  call('GetPairingStatus', { tokenHash: PairingTokenHash }, PairingStatus),
  call('GetPhoneAccess', {}, PhoneAccess),
  command('SetPhoneAccess', { on: Schema.Boolean }, PhoneAccess),
  command('RevokeConnectionDevice', { deviceId: ClientDeviceId }, Schema.Void),
  call('ListClientDevices', ClientListOptions.fields, ClientPage),
  command(
    'RegisterClientDevice',
    { name: ClientName, publicKey: ClientPublicKey, role: Schema.Literals(['paired_device', 'socket']) },
    RegisteredClient,
  ),
  command('RevokeClientDevice', { deviceId: ClientDeviceId }, Schema.Void),
  Rpc.make('WatchFrom', { payload: { position: FeedPosition }, success: WatchEvent, error: ApiError, stream: true }).annotate(
    SocketAllowed,
    true,
  ),
).middleware(ClientAuthority)

const ProjectApi = RpcGroup.make(
  /** The runtime's version and the agents on this machine. Sign-in is checked at most once a minute, unless `recheck`. */
  call('Status', { recheck: Schema.optional(Schema.Boolean) }, Status),
  Rpc.make('ListProjects', { success: ProjectList, error: ApiError }).annotate(SocketAllowed, true),
  /** Reads a folder the person chose, by its grant, for what opening it would make. */
  call('ReadFolder', { grant: Schema.String }, FolderReading),
  /** Where on the home a new project's code can come from and go: what it finds where people keep code, and where a new one goes. */
  call('FindHomeFolders', {}, HomeFolders),
  /** What the home's computer is: its system, cores, memory, room and git. */
  call('GetMachine', {}, Machine),
  /**
   * Where a new repository named after `name` would go, in the folder the
   * person chose by `grant`, read without making anything: refused where a
   * folder of its name has something in it already.
   */
  call('PlaceRepository', { grant: Schema.String, name: Schema.String }, PlacedRepository),
  /**
   * Makes that repository: its folder, `git init` on main, and a first
   * commit with nothing in it, so a task has a commit to branch from. Its
   * grant comes back, for OpenProject.
   */
  call('MakeRepository', { grant: Schema.String, name: Schema.String }, MadeRepository),
  /**
   * Makes the folder the person chose ready to be a project's repository, as
   * the project is made: git on main, with what is in it as its first
   * commit, where it has no git; its first commit, where it has git and no
   * commit. Refused where it can't be read, is too wide to be one project
   * (the home folder), has too many files, or has repositories inside it.
   * What this made is taken away where it fails. `path` is a repository's
   * root inside the folder chosen, where it is one of several found there.
   */
  command('PrepareFolder', { grant: Schema.String, path: Schema.optional(Schema.String) }, PreparedFolder),
  /**
   * What other tools left for a project's repositories on this computer
   * (docs/decisions/workspaces-and-runs.md, "Bringing in other tools' work"):
   * their worktrees, the setups they keep, and Claude Code's and Codex's
   * conversations there, each with what it became where it was brought in
   * already. Read only: nothing of another tool's changes. Of a project, or
   * of a folder the person chose (`grant`), before its project is made: the
   * keys are the same, so what is picked there is brought in once it is.
   */
  call('LookElsewhere', { projectId: Schema.optional(Schema.String), grant: Schema.optional(Schema.String) }, Elsewhere),
  /**
   * Brings in what the person picked, by the keys LookElsewhere gave: each
   * worktree as a task in place, its plan held on `steps` until they start
   * it, with the conversations that ran in it as its history; each setup as
   * its repository's; each other conversation as an aside. What was brought
   * in before is found, never made twice; one that can't come in says why,
   * and the rest come in all the same.
   */
  command(
    'BringIn',
    {
      projectId: Schema.String,
      worktrees: Schema.Array(Schema.String),
      setups: Schema.Array(Schema.String),
      conversations: Schema.Array(Schema.String),
      steps: Schema.Array(PlanStep),
    },
    BroughtIn,
  ),
  /** Every repository a code host's connection reaches, last pushed to first. */
  call('ListHostRepositories', { connectionId: Schema.String }, Schema.Array(HostRepository)),
  /** Whether that list is every repository the account has, or fewer, as the connection was let reach them. */
  call('ReadHostReach', { connectionId: Schema.String }, HostReach),
  /** Where a code host's connection can make a repository: its account first, then its organizations, groups or workspaces. */
  call('ListRepositoryOwners', { connectionId: Schema.String }, Schema.Array(RepositoryOwner)),
  /**
   * Clones a repository into a folder of its name in the folder the person
   * chose (`grant`): one on a connection's host, by its path there; or one by
   * its URL, signed in through the connection whose host it is on, else with
   * the person's own git sign-in. Refused where that folder has something in
   * it already; what a failed clone made is taken away. `folder` names it in
   * place of the repository's own name, as for two of one name cloned into
   * one place; a single name, never a path.
   */
  command(
    'CloneRepository',
    {
      grant: Schema.String,
      from: Schema.Union([
        Schema.Struct({ connectionId: Schema.String, path: Schema.Array(Schema.String) }),
        Schema.Struct({ url: Schema.String }),
      ]),
      folder: Schema.optional(Schema.String),
    },
    ClonedRepository,
  ),
  /**
   * Puts a repository only on this computer on a code host: a project's, or
   * one in a folder the person chose, before its project is made. Makes an
   * empty repository there, under `owner`, sets it as `origin`, and pushes
   * the branch checked out, which follows it from then on. Refused where the
   * repository has a remote already, or the host has one of that name. Made
   * and not pushed, trying again pushes to the one made.
   */
  command(
    'PublishRepository',
    {
      at: Schema.Union([
        /** A project's repository, by its id, or its slug, as a task's names it. */
        Schema.Struct({ projectId: Schema.String, repositoryId: Schema.String }),
        Schema.Struct({ grant: Schema.String, path: Schema.optional(Schema.String) }),
      ]),
      connectionId: Schema.String,
      owner: RepositoryOwner,
      name: Schema.String,
      private: Schema.Boolean,
    },
    PublishedRepository,
  ),
  /**
   * Opens the folder the person chose, by the grant the app gave for it: the
   * window never names a path. A folder holding several repositories opens
   * with `repositories`, the ones the person kept, each by the grant of the
   * folder it was found in and its root as read; without it, every one found.
   * A project made on purpose comes with the id the window made for it
   * (`projectId`, refused where it is taken), and is made even where its
   * folder is another project's already; with `ink`, in the ink the person
   * chose, otherwise the runtime's pick (`inkFor`).
   */
  command(
    'OpenProject',
    {
      grant: Schema.String,
      name: Schema.optional(Schema.String),
      repositories: Schema.optional(Schema.Array(Schema.Struct({ grant: Schema.String, path: Schema.String }))),
      projectId: Schema.optional(NewProjectId),
      ink: Schema.optional(ProjectInk),
    },
    ProjectSummary,
  ),
  /** Renames a project. Its mark, and the folders its tasks' worktrees are in, stay as they are. */
  command('RenameProject', { projectId: Schema.String, name: Schema.String }, Schema.Void),
  /** Draws a project's mark in another ink, wherever it shows. The drawing, which comes from its id, stays. */
  command('SetProjectInk', { projectId: Schema.String, ink: ProjectInk }, Schema.Void),
  /** The tracker a project is bound to, through a connection still there; null where its issues' tracker is learned. */
  call('GetProjectTracker', { projectId: Schema.String }, Schema.NullOr(ProjectTracker)),
  /** Binds a project to a tracker, and where its issues are filed there, or, with null, leaves it to be learned again. */
  command('SetProjectTracker', { projectId: Schema.String, tracker: Schema.NullOr(ProjectTracker) }, Schema.Void),
  /** Where issues can be filed on a connected tracker: its teams, projects or lists, as it says them. */
  call('ListContainers', { connectionId: Schema.String }, Schema.Array(TrackerContainer)),
  /**
   * Removes a project from Althar: its agents stop, its plans don't start and
   * its runs end. Its folders, its tasks' worktrees and their branches stay.
   */
  command('RemoveProject', { projectId: Schema.String }, Schema.Void),
  /** A project's repositories, as this Mac has them. */
  call('GetRepositories', { projectId: Schema.String }, Schema.Array(ProjectRepository)),
  /** Adds the repositories at a folder the person chose, by its grant: the one it is or is in, or those directly inside it. */
  command('AddRepositories', { projectId: Schema.String, grant: Schema.String }, Schema.Void),
  /** Leaves a repository out of the project: new tasks can't change it; tasks made with it keep it. */
  command('LeaveOutRepository', { projectId: Schema.String, repositoryId: Schema.String }, Schema.Void),
  /**
   * Sets a repository's role; for a fork, where its work goes: choosing answers the offer to push its branches upstream, as
   * `notNow` does without changing it, and its branches go upstream only where its host says the person can push there; or how
   * each new task's folder of it gets ready.
   */
  command(
    'SetRepository',
    {
      projectId: Schema.String,
      repositoryId: Schema.String,
      role: Schema.optional(RepositoryRole),
      changeTarget: Schema.optional(ChangeTarget),
      notNow: Schema.optional(Schema.Boolean),
      /** The setup the person edited, kept as theirs; null clears it, so a lead records it again. Worktrees made already are left as they are. */
      setup: Schema.optional(Schema.NullOr(RepositorySetup)),
      /** The branch new tasks work toward there (ADR-093); null for its default branch. Tasks made already keep theirs. */
      workToward: Schema.optional(Schema.NullOr(Schema.String)),
    },
    Schema.Void,
  ),
  /**
   * Adds the repository a fork was forked from as a remote of its clone, where its host says it is a fork and none of its remotes
   * has that repository: as `upstream`, or `parent` where that is taken. The person's own remotes stay as they are.
   */
  command('AddParentRemote', { projectId: Schema.String, repositoryId: Schema.String }, Schema.Void),
  /**
   * Makes a branch on the code host, from the remote's default branch, where
   * the repository's tasks start (ADR-093): a name typed in a branch list
   * that it didn't have. Never forced: one there already is left as it is.
   * Answers the branch's name as made.
   */
  command(
    'CreateBranch',
    {
      projectId: Schema.String,
      repositoryId: Schema.String,
      branch: Schema.String,
    },
    Schema.String,
  ),
  call('ListProjectWorkers', { projectId: Schema.String }, Schema.Array(ProjectWorker)),
  call('ListTasks', { projectId: Schema.String }, TaskList),
  /**
   * Finds tasks by what they were about: their titles, what the person asked,
   * what their leads reported and built, their pull requests' numbers and
   * issues' keys, their branches, and the files their leads changed. In one
   * project, or every one still in the window; each word typed finds the
   * words it begins, and every word must be found. Best first, recent first
   * among equals; with nothing typed, the most recently changed.
   */
  call(
    'SearchTasks',
    {
      projectId: Schema.optional(Schema.String),
      text: Schema.String.check(Schema.isMaxLength(500)),
      limit: Schema.optional(Schema.Int.check(Schema.isBetween({ minimum: 1, maximum: FOUND_MOST }))),
    },
    FoundTasks,
  ),
  call('GetSearchDocuments', { after: Schema.optional(Schema.String), search: Schema.optional(FinderQuery) }, SearchDocuments),
  call('GetSearchFiles', { threadId: Schema.String }, Schema.Struct({ files: Schema.Array(Schema.String) })),
  command(
    'CreateTask',
    {
      projectId: Schema.String,
      title: Schema.String,
      description: Schema.optional(Schema.String),
      issue: Schema.optional(Schema.String),
      /** Other issues it comes from, beside issue, on any trackers: each its link or key. */
      issues: Schema.optional(Schema.Array(Schema.String)),
      /** The project's repositories it changes, by name: needed only in a project of several. */
      repositories: Schema.optional(Schema.Array(Schema.String)),
    },
    TaskSummary,
  ),
  /** The thread, with the newest `limit` items before `before` (a sequence), or none with `limit: 0`. */
  call(
    'GetThread',
    {
      threadId: Schema.String,
      before: Schema.optional(Schema.Int),
      limit,
      /** Reads the files its task changed from git, past what the runtime keeps: for the person looking at them. */
      fresh: Schema.optional(Schema.Boolean),
    },
    ThreadSnapshot,
  ),
  /** One file a task changed, as a diff from its base to its worktree. */
  /**
   * One file a task changed, as a diff from its base to its worktree; with
   * `untouched`, a file it left as it was, every line of it unchanged, as a
   * review's finding may name one.
   */
  call('GetFileDiff', { taskId: Schema.String, path: Schema.String, untouched: Schema.optional(Schema.Boolean) }, FileDiff),
  /**
   * What the reviews of a task's run found, each where it is in the change
   * now and what became of it: the run of the review whose report is
   * `review`, a thread item; without it, the latest run that found anything.
   */
  call('GetTaskFindings', { taskId: Schema.String, review: Schema.optional(Schema.String) }, TaskFindings),
  /**
   * The comments the person sent on lines of a task's diff (decisions: desktop-app § Comments on the diff), each
   * where its lines are in the change now, and addressed once a commit since
   * it was made changed them.
   */
  call('GetLineComments', { taskId: Schema.String }, TaskLineComments),
  /** A project's board: its tasks, by card, and the calls that wait on the person. */
  call('GetBoard', { projectId: Schema.String, cached: Schema.optional(Schema.Boolean) }, BoardSnapshot),
  /** The next page of a project's settled tasks, as cards, older than the one settled at `before` (`taskId` breaking a tie), most recent first. */
  call(
    'GetOlderSettled',
    { projectId: Schema.String, before: Schema.String, taskId: Schema.String },
    Schema.Struct({ tasks: Schema.Array(BoardTask) }),
  ),
  /** The home, across every project; what the loop did, from `since` where the window says, else from when the person last left the home. */
  call('GetHome', { since: Schema.optional(Schema.String), cached: Schema.optional(Schema.Boolean) }, HomeSnapshot),
  /** The person left the home: what the loop does from now on is new to them. */
  command('LeftHome', {}, Schema.Void),
  /**
   * The person opened a task's screen. A plain task that finished, with
   * nothing to accept and nothing waiting on them, is done once seen.
   */
  command('SeeTask', { taskId: Schema.String }, Schema.Void),
  /**
   * The person settled a card in Needs you with one press where it shows, the
   * board or the home, not its task's screen (DEV-173): kept on this computer,
   * with whether its task went unopened since the card came in. A call's,
   * by the call; else the task's.
   */
  command(
    'SettledWithOnePress',
    { taskId: Schema.optional(Schema.String), attentionId: Schema.optional(Schema.String), action: OnePressAction },
    Schema.Void,
  ),
  /** One item of a thread, as its page has it: null for one the thread keeps for Althar and never shows, such as what a lead could see. */
  call('GetThreadItem', { threadId: Schema.String, itemId: Schema.String }, Schema.NullOr(ThreadItem)),
  /**
   * Several items of a thread at once, as `GetThreadItem` reads each: what a
   * burst of changes touched, in one call. Those of them the thread shows; an
   * item asked for and not among them is one it keeps for Althar, or gone.
   */
  call(
    'GetThreadItems',
    { threadId: Schema.String, itemIds: Schema.Array(Schema.String).check(Schema.isMaxLength(THREAD_ITEMS_AT_ONCE)) },
    Schema.Array(ThreadItem),
  ),
  /** What a command in a thread printed, as kept once it ended. */
  call('ReadOutput', { threadId: Schema.String, itemId: Schema.String }, OutputText),
  /** What a command a thread's session left running has printed so far, while its session lives. */
  call('ReadBackgroundOutput', { threadId: Schema.String, id: Schema.String }, OutputText),
  /**
   * A markdown document an agent in a thread wrote, as it is now in the
   * task's worktree: by the path the thread names it by. Only a markdown
   * file inside one of the task's worktrees, and not too large to read.
   */
  call('ReadDocument', { threadId: Schema.String, path: Schema.String }, DocumentText),
  /** A project's canvases (ADR-104), each with its latest version, newest first; archived ones only where asked. */
  call('ListCanvases', { projectId: Schema.String, archived: Schema.optional(Schema.Boolean) }, Schema.Array(CanvasSummary)),
  /** A project's artifacts whose own chat is drawing their first version, newest first: each shows among its artifacts at once. */
  call('ListArtifactsDrawing', { projectId: Schema.String }, Schema.Array(ArtifactDrawing)),
  /** One of a project's canvases whole: its versions, and the comments sent on it. */
  call('GetCanvas', { canvasId: Schema.String }, CanvasDetail),
  /** A version's entry as the window draws it, for a document, a diagram or an SVG: its words, read from the artifact store. */
  call('ReadCanvasText', { canvasId: Schema.String, version: Schema.Number }, CanvasText),
  /** Where a project's artifacts go when saved to a repository: its place for them, or Althar's pick for the first save. */
  call('GetArtifactsPlace', { projectId: Schema.String }, ArtifactsPlace),
  /** One of a project's repositories' folders at the head of its default branch: where an artifact could be saved. */
  call('ListRepositoryFolders', { projectId: Schema.String, repositoryId: Schema.String }, RepositoryFolders),
  /**
   * What the names in a thread's messages name, where its agent works
   * (CodePlace): for each message, by the item it is where it has one, so
   * it is read as it was when it was said, what its names are.
   */
  call(
    'FindCode',
    {
      threadId: Schema.String,
      messages: Schema.Array(
        Schema.Struct({
          itemId: Schema.optional(Schema.String),
          names: Schema.Array(Schema.String.check(Schema.isMaxLength(300))).check(Schema.isMaxLength(CODE_NAMES.perMessage)),
        }),
      ).check(Schema.isMaxLength(CODE_NAMES.messages)),
    },
    Schema.Struct({ place: CodePlace, messages: Schema.Array(Schema.Struct({ found: Schema.Array(CodeFound) })) }),
  ),
  /**
   * A file where a thread's agent works, by its path as FindCode named it:
   * as it is now, or at the commit it was when a message was said. Whole,
   * or past a size, the lines around `line`. With `image`, a picture a task's
   * markdown file names beside it, as it is now: only an image, only from
   * inside the task's folders, and not past a size.
   */
  call(
    'ReadCode',
    {
      threadId: Schema.String,
      path: Schema.String,
      commit: Schema.optional(Schema.String),
      line: Schema.optional(CodeLine),
      image: Schema.optional(Schema.Boolean),
    },
    CodeText,
  ),
  /** The project's coordinator thread, made the first time it is asked for. */
  call('GetCoordinator', { projectId: Schema.String, before: Schema.optional(Schema.Int), limit }, CoordinatorSnapshot),
  /** Starts a task you planned yourself: it shows in the coordinator's thread like one it planned, and starts at once. */
  command(
    'StartTask',
    {
      projectId: Schema.String,
      workerId: Schema.optional(WorkerSelection),
      title: Schema.String,
      description: Schema.optional(Schema.String),
      steps: Schema.Array(PlanStep),
      /** The issue it comes from: its link or its key. */
      issue: Schema.optional(Schema.String),
      /** Other issues it comes from, beside issue, on any trackers: each its link or key. */
      issues: Schema.optional(Schema.Array(Schema.String)),
      /** What happens when the work is done; without it, a draft pull request where the repository's host is connected. */
      end: Schema.optional(Schema.NullOr(TaskEnd)),
      /** The project's repositories it changes, by name: needed only in a project of several. */
      repositories: Schema.optional(Schema.Array(Schema.String)),
      /**
       * An aside: a chat of the person's own beside the coordinator's conversation (docs/decisions/tasks.md, "Asides"). It is
       * plain, made on Scratch, and nothing of it leaves this computer; `end` is not read. Started as + is pressed, with no
       * `description`, its lead's brief waits for the person's first words, sent to its thread as any message is.
       */
      chat: Schema.optional(Schema.Boolean),
      /** The id the window made for it, as a project's may be: an aside's pill is keyed by it from the moment + is pressed. */
      taskId: Schema.optional(Schema.String),
      /**
       * With `chat`, an artifact's own chat (ADR-104, "Talking to an artifact") rather than an aside: about the canvas by its
       * id, or a new artifact it draws first with null. It is never listed as a task or an aside, nor waits on the person. An
       * artifact has one: asked again for a canvas that has one open, the runtime answers with that one.
       */
      artifact: Schema.optional(Schema.Struct({ canvasId: Schema.NullOr(Schema.String) })),
    },
    TaskSummary,
  ),
  /** Starts a planned task now, rather than when its time runs out. */
  command(
    'StartPlan',
    {
      planId: Schema.String,
      /** Where it runs: a worker, any free one, or null for the home; absent, where it was placed before it started (PlacePlan). */
      workerId: Schema.optional(Schema.NullOr(WorkerSelection)),
    },
    Schema.Void,
  ),
  /** Stops a task waiting for another (tasks wait for their blockers): where it waits for nothing else, its plan starts as planned. */
  command('StopWaiting', { taskId: Schema.String, on: Schema.String }, Schema.Void),
  /** Holds a planned task: it waits until you start it. Whether it was held: false where it had begun already, and its team changes as a running task's does. */
  command('HoldPlan', { planId: Schema.String }, Schema.Boolean),
  /**
   * Where a planned task runs once it starts (ADR-103), chosen as it counts down or is held: a worker, any free worker, or null
   * for the home. Its countdown starts it there. Whether it was held: one counting down that the place can't take now is.
   */
  command(
    'PlacePlan',
    {
      planId: Schema.String,
      workerId: Schema.NullOr(WorkerSelection),
      /** When the person chose it, in milliseconds: one chosen before the plan's last choice reaches it late and changes nothing. */
      chosenAt: Schema.optional(Schema.Number),
    },
    Schema.Boolean,
  ),
  /** Holds a task the coordinator is drafting, by its draft's key: its plan comes held, even one that would start at once. */
  command('HoldDraft', { threadId: Schema.String, key: Schema.String }, Schema.Void),
  /** Changes who does a planned task's steps, or skips one, before it starts. */
  command(
    'ChangePlan',
    {
      planId: Schema.String,
      steps: Schema.Array(PlanStep),
      end: Schema.optional(Schema.NullOr(TaskEnd)),
      /** Where it works (ADR-091), until its first step starts; the plan's as it was without it. */
      worksIn: Schema.optional(WorksIn),
      /** The branch it works toward (ADR-093), until its first step starts; null for the default branch, absent to leave it. */
      toward: Schema.optional(Schema.NullOr(Schema.String)),
    },
    Schema.Void,
  ),
  /**
   * Changes who leads and who reviews a task at any time before it merges. Its lead changes from its next turn, never in the one it
   * is in; its reviewer until its review round starts, and from the next round during one, not once a review of it ran to its
   * end. A review skipped or never planned can be added until the task merges; where its work is up already, it starts a round.
   * Only supplied steps change; omit untouched steps, and explicitly skip the review step to remove its reviewer.
   */
  command('ChangeTeam', { taskId: Schema.String, steps: Schema.Array(PlanStep) }, Schema.Void),
  /** Changes what an issue the coordinator drafted says, before it is filed. */
  command(
    'ChangeIssueDraft',
    {
      draftId: Schema.String,
      title: Schema.String,
      body: Schema.String,
      labels: Schema.Array(Schema.String),
      /** Left out, it stays as it is; null files it at the tracker's default. */
      priority: Schema.optional(Schema.NullOr(IssuePriority)),
    },
    Schema.Void,
  ),
  /** Files an issue the coordinator drafted, on its tracker; or one that wasn't filed, again. Its card says how it went. */
  command('FileIssueDraft', { draftId: Schema.String }, Schema.Void),
  /** Discards an issue the coordinator drafted: nothing is filed. */
  command('DiscardIssueDraft', { draftId: Schema.String }, Schema.Void),
  /** Applies changes to issues on their trackers; or what didn't apply, again. Its card says how it went. */
  command('ApplyIssueChanges', { changesId: Schema.String }, Schema.Void),
  /**
   * Says to the coordinator, as the person, that issues are filed and
   * changed at once from now on, or that each waits on the person's card
   * first; it keeps that as one of the project's notes, and a task's lead
   * where it was said hears it too. From an issue card, in `threadId`.
   */
  command('PreferIssueCards', { threadId: Schema.String, atOnce: Schema.Boolean }, Schema.Void),
  /** Whether a task does only part of its issue: its merge comments on the issue and leaves it open, rather than closing it. */
  /** Whether a task does only part of an issue it came from: the one named by its ref or key, or its first where none is. */
  command('SetTaskIssuePart', { taskId: Schema.String, partOf: Schema.Boolean, issue: Schema.optional(Schema.String) }, Schema.Void),
  /** Discards changes to issues: nothing changes on the tracker. */
  command('DiscardIssueChanges', { changesId: Schema.String }, Schema.Void),
  /**
   * Changes a review the lead drafted, before it is posted: the verdict it
   * posts with, its summary, and which of its comments are kept, or what
   * each says. What isn't given stays as it is.
   */
  command(
    'ChangeReviewDraft',
    {
      draftId: Schema.String,
      verdict: Schema.optional(ReviewVerdict),
      summary: Schema.optional(Schema.String),
      comments: Schema.optional(
        Schema.Array(Schema.Struct({ id: Schema.String, kept: Schema.optional(Schema.Boolean), body: Schema.optional(Schema.String) })),
      ),
    },
    Schema.Void,
  ),
  /** Posts a review the lead drafted, with its verdict and the comments kept; or one that wasn't posted, again. Its card says how it went. */
  command('PostReviewDraft', { draftId: Schema.String }, Schema.Void),
  /** Discards a review the lead drafted: nothing is posted. */
  command('DiscardReviewDraft', { draftId: Schema.String }, Schema.Void),
  command(
    'StartSession',
    { threadId: Schema.String, agentId: Schema.String, model: Schema.optional(Schema.String), effort: Schema.optional(Schema.String) },
    Schema.String,
  ),
  /** Hands the thread to another agent; with what the person said, that is the new lead's first turn, after its brief. */
  command(
    'SwitchAgent',
    {
      threadId: Schema.String,
      agentId: Schema.String,
      model: Schema.optional(Schema.String),
      effort: Schema.optional(Schema.String),
      body: Schema.optional(Schema.String),
      /** Images sent with what the person said. */
      images: Schema.optional(SentImages),
      /** Files and folders sent with what the person said. */
      files: Schema.optional(SentFiles),
      /** Any of what the person said came from dictation. */
      dictated: Schema.optional(Schema.Boolean),
      /** Comments on lines of the task's diff sent with what the person said (decisions: desktop-app § Comments on the diff). */
      comments: Schema.optional(LineComments),
    },
    Schema.String,
  ),
  /**
   * The person's pick of the thread's model, taken at once: the thread's session shows it as who leads from its next turn
   * (`nextLead`), and the runtime sets it on the agent in the background, once no turn runs. What the agent wouldn't take is
   * said in the thread, and the lead stays as it was. `agentId` is the agent whose model it is, as the picker showed it: the
   * one on the thread where left out; while another takes the thread over, the one going out takes it back.
   */
  command('SetModel', { threadId: Schema.String, agentId: Schema.optional(Schema.String), model: Schema.String }, Schema.Void),
  /** How hard the thread's agent thinks, picked as `SetModel` is: taken at once, set on the agent in the background. */
  command('SetEffort', { threadId: Schema.String, agentId: Schema.optional(Schema.String), effort: Schema.String }, Schema.Void),
  /**
   * The thread's agent picked with nothing of its model or effort chosen, as `SetModel` is: the one on the thread picked back
   * over another waiting to take over keeps the thread, as it is; the one going out, picked while another takes over, takes it back.
   */
  command('SetAgent', { threadId: Schema.String, agentId: Schema.String }, Schema.Void),
  /** Every agent's models and efforts, as far as Althar knows them. */
  call('GetModels', {}, Schema.Array(AgentModels)),
  /** The person's default effort for one of an agent's models, kept for the profile. */
  command('SetDefaultEffort', { agentId: Schema.String, model: Schema.String, effort: Schema.String }, Schema.Void),
  /** Switches one of an agent's models off, or on again: one switched off is never planned, and no picker offers it. */
  command('SetModelBlocked', { agentId: Schema.String, model: Schema.String, blocked: Schema.Boolean }, Schema.Void),
  call('GetSettings', {}, AppSettings),
  /** The presets the person has, in a project where one is named: built in, then their own. */
  call('ListPresets', { projectId: Schema.optional(Schema.String) }, Schema.Array(Preset)),
  /** The person's MCP servers and skills, which roles get each, for every project or one, and how sync stands (ADR-097). */
  call('GetAgentTools', { projectId: Schema.NullOr(Schema.String) }, AgentTools),
  /** Which roles get one of the person's servers or skills in every project; `repository` names the project whose own it is. A skill added from GitHub is on while any role gets it. */
  command(
    'SetToolRoles',
    {
      kind: Schema.Literals(['server', 'skill']),
      name: Schema.String,
      roles: Schema.Array(ToolRole),
      projectId: Schema.NullOr(Schema.String),
      repository: Schema.optional(Schema.NullOr(Schema.String)),
    },
    Schema.Void,
  ),
  /** One project's mark pressed out or in on a server or skill: out, it isn't given in that project; in, it goes by the roles again. */
  command(
    'SetToolInProject',
    { kind: Schema.Literals(['server', 'skill']), name: Schema.String, projectId: Schema.String, on: Schema.Boolean },
    Schema.Void,
  ),
  /** A server opened out: each agent's file as it keeps it, and its tools counted by Althar's own check. May take a few seconds. */
  call('GetServerDetail', { name: Schema.String, repository: Schema.NullOr(Schema.String) }, ServerDetail),
  /** Asks each of the person's agents, through its own command, how each server stands: signed in, or why it failed to start. */
  command('CheckServers', {}, Schema.Void),
  /** Adds a server to each of the agents listed, in its own file, as the person's own there. Refused where the name is taken in one of them. */
  command('AddServer', { server: NewServer, agents: Schema.Array(SyncedAgent) }, Schema.Void),
  /** Takes a server out of every one of the agents' files that has it, and out of what sync keeps for it. */
  command('RemoveServer', { name: Schema.String }, Schema.Void),
  /** Turns a sync switch on, or off with what it added left in or taken back out. */
  command('SetToolSync', { kind: Schema.Literals(['server', 'skill']), on: Schema.Boolean, takeBack: Schema.Boolean }, Schema.Void),
  /** Keeps a server or a skill out of one agent (taken back out where sync added it), or puts it back. */
  command(
    'SetToolKeptOut',
    { kind: Schema.Literals(['server', 'skill']), agent: SyncedAgent, name: Schema.String, out: Schema.Boolean },
    Schema.Void,
  ),
  /** For one set up two ways: whose way it runs everywhere, or left out of syncing. */
  command(
    'PickToolWay',
    { kind: Schema.Literals(['server', 'skill']), name: Schema.String, way: Schema.Literals(['claude', 'codex', 'opencode', 'apart']) },
    Schema.Void,
  ),
  /** Undoes a line under Since. */
  command('UndoToolSync', { id: Schema.String }, Schema.Void),
  /** Starts a server's sign-in in one of the person's agents, through its own command. */
  command('SignInToolServer', { agent: SyncedAgent, name: Schema.String }, Schema.Void),
  /** Turns Althar's co-authoring of commits and pull requests on or off; the agents' own credit lines go either way. */
  command('SetCoAuthor', { on: Schema.Boolean }, Schema.Void),
  /** Whether a review of the person's team's pull request posts itself once drafted; an outside one always waits. */
  command('SetPostTeamReviews', { on: Schema.Boolean }, Schema.Void),
  /** What "Run it" on code from outside the team does without asking: ask each time, run safely, or trust it fully. */
  command('SetRunOutside', { to: Schema.Literals(['ask', 'safe', 'full']) }, Schema.Void),
  /** What sending a message does while an agent is mid-turn: queue it, or steer the agent with it at once. */
  command('SetSendMidTurn', { to: Schema.Literals(['queue', 'steer']) }, Schema.Void),
  /** Makes a route the person's default for every Ship, as Make this my default does; null goes back to each task's own. */
  command('SetShipRoute', { route: Schema.NullOr(ShipRoute) }, Schema.Void),
  /**
   * Saves a preset: a task's parts, team and first lines of its brief (Save as preset), or the parts the coordinator offered;
   * kept to the task's project with `projectOnly`. Its name, as kept.
   */
  command(
    'SavePreset',
    {
      name: Schema.String,
      taskId: Schema.optional(Schema.String),
      parts: Schema.optional(PresetParts),
      projectOnly: Schema.optional(Schema.Boolean),
      /** Only as a new preset, as a card's offer keeps one: a name another preset has is refused rather than replaced. */
      asNew: Schema.optional(Schema.Boolean),
    },
    Schema.Struct({ name: Schema.String }),
  ),
  /** Removes one of the person's presets; a built-in one stays. */
  command('RemovePreset', { id: Schema.String }, Schema.Void),
  /** Says not to offer a task's parts as a preset: its card stops offering them, and they aren't offered again. */
  command('DeclinePresetOffer', { taskId: Schema.String }, Schema.Void),
  /** Edits one of the person's presets, from Settings: its name, its parts, and whether it is kept to its task's project. */
  command(
    'EditPreset',
    { id: Schema.String, name: Schema.String, parts: PresetParts, projectOnly: Schema.optional(Schema.Boolean) },
    Schema.Void,
  ),
  /**
   * Tunes a built-in preset as the person's own, from Settings: its lead and reviewer, their efforts, and its brief. The
   * built-in itself names no model; nothing differing from it, it is back to its default.
   */
  command('TunePreset', { id: Schema.String, tuning: PresetTuning }, Schema.Void),
  /** Takes a built-in preset back to its default, the person's tuning gone. */
  command('ResetPreset', { id: Schema.String }, Schema.Void),
  /**
   * Picks another preset for a plan before it starts (a task is a conversation plus parts, "How a task starts"), by its id or
   * name: the plan's parts change to match. The preset's name.
   */
  command('ApplyPreset', { planId: Schema.String, preset: Schema.String }, Schema.String),
  /**
   * "Run it" on the pull request a review task reviews, as the person said (a task is a conversation plus parts): the team's
   * code is trusted fully; an outside author's runs as `how` says, else as their setting answers, else they are asked
   * (`asks`). What it did, in words.
   */
  command(
    'RunIt',
    { taskId: Schema.String, how: Schema.optional(Schema.Literals(['safe', 'full'])) },
    Schema.Union([
      Schema.Struct({ kind: Schema.Literal('ran'), trust: Schema.Literals(['safe', 'full']), said: Schema.String }),
      Schema.Struct({ kind: Schema.Literal('asks') }),
    ]),
  ),
  /**
   * Stop running it (a task is a conversation plus parts, "Access moving back"): what its lead started of the pull request
   * stops, its copy is read only again, and its lead starts afresh as a reader. What it did, in words.
   */
  command('StopRunning', { taskId: Schema.String }, Schema.String),
  /** Whether a pull request Althar opens says how its change was reviewed: the seal and the folded review. */
  command('SetReviewSeal', { on: Schema.Boolean }, Schema.Void),
  /** How the review seal looks. */
  command('SetReviewSealStyle', { style: SealStyle }, Schema.Void),
  /** A project's automations, for its Automations tab. */
  call('GetAutomations', { projectId: Schema.String }, AutomationsSnapshot),
  /** One automation, for its own page: its definition, its limits and its runs. */
  call('GetAutomation', { automationId: Schema.String }, AutomationSnapshot),
  /** Makes an automation in a project, on this computer: proposed, waiting for the person to turn it on, unless `on`. */
  command(
    'MakeAutomation',
    { projectId: Schema.String, definition: AutomationDefinition, on: Schema.optional(Schema.Boolean) },
    Schema.Struct({ automationId: Schema.String }),
  ),
  /** The person changes an automation: it holds from its next run, and stays on where it is. */
  command('ChangeAutomation', { automationId: Schema.String, definition: AutomationDefinition }, Schema.Void),
  /** Turns an automation on, or back on: no time before now counts. `itemId`, where the person did it from the coordinator's card asking it. */
  command('TurnOnAutomation', { automationId: Schema.String, itemId: Schema.optional(Schema.String) }, Schema.Void),
  /** Pauses an automation: nothing of it starts until it is turned on again. A run under way finishes. */
  command('PauseAutomation', { automationId: Schema.String }, Schema.Void),
  /** Runs an automation once now, with every limit a run has, whether it is on or not yet. */
  command('RunAutomationNow', { automationId: Schema.String, itemId: Schema.optional(Schema.String) }, Schema.Void),
  /** Deletes an automation: nothing of it starts again. The tasks its runs made stay. */
  command('DeleteAutomation', { automationId: Schema.String }, Schema.Void),
  /** The person answers the coordinator's card asking to stop, hold, restart or settle a task: yes does it, as their own press would. */
  command('AnswerTaskAsk', { itemId: Schema.String, yes: Schema.Boolean }, Schema.Void),
  /**
   * Takes a small change out of the fast lane: its change is reviewed before it merges, by the reviewer its plan named,
   * instead of after. The card folds to the line saying what was made.
   */
  command('MakeItAFullTask', { taskId: Schema.String }, Schema.Void),
  /** Keeps the heavier model for this task, as the line Auto moved the lead with offers: Auto moves nothing more here. */
  command('KeepTheModel', { itemId: Schema.String }, Schema.Void),
  /** Puts the move Auto made again, after Keep: the task's lead may move back to the lighter model. */
  command('UndoTheModelMove', { itemId: Schema.String }, Schema.Void),
  /** Puts back what the coordinator changed an automation from, as the card in its thread shows it. */
  command('UndoAutomationChange', { itemId: Schema.String }, Schema.Void),
  /** The person answers an agent's card asking to change a setting that loosens what asks: yes makes it, as their own change. */
  command('AnswerSettingChange', { itemId: Schema.String, yes: Schema.Boolean }, Schema.Void),
  /** Puts back what an agent changed a setting from, as its line shows it: the person's press, so it goes at once. */
  command('UndoSettingChange', { itemId: Schema.String }, Schema.Void),
  /**
   * The settings an agent changed last and that are still as it left them, with who and when (ADR-097): a project's, or,
   * with no project, Althar's own.
   */
  call('GetSettingChanges', { projectId: Schema.NullOr(Schema.String) }, Schema.Array(SettingChanged)),
  /** Whether an automation's reviews post themselves once drafted, as the person said on its first; an outside pull request's still waits. */
  command('SetAutomationPostsReviews', { automationId: Schema.String, on: Schema.Boolean }, Schema.Void),
  /** Pauses every automation, or lets them run again. Runs under way finish. */
  command('SetAutomationsPaused', { paused: Schema.Boolean }, Schema.Void),
  /**
   * How many agents may be at work at once on this machine, from now on:
   * the person's number, or, null, the default again. What waits starts if
   * there is room now.
   */
  command('SetAgentsAtOnce', { count: Schema.NullOr(AtOnceCount) }, Schema.Void),
  /** When finished tasks' folders go from now on; a sweep runs at once by it. */
  command('SetFolderWait', { wait: FolderWait }, Schema.Void),
  /** Changes how plans start and how long review goes on, from the next plan or round; what isn't given stays. */
  command(
    'SetPlansAndReviews',
    {
      countdown: Schema.optional(PlansAndReviews.fields.countdown),
      rounds: Schema.optional(PlansAndReviews.fields.rounds),
      roundsOut: Schema.optional(PlansAndReviews.fields.roundsOut),
    },
    Schema.Void,
  ),
  /** Changes what the rules of projects made from now on start with; a project made earlier keeps its own. What isn't given stays. */
  command(
    'SetNewProjectDefaults',
    {
      usageLimit: Schema.optional(NewProjectDefaults.fields.usageLimit),
      rotateAccounts: Schema.optional(NewProjectDefaults.fields.rotateAccounts),
      accountStrategy: Schema.optional(AccountStrategy),
      end: Schema.optional(NewProjectDefaults.fields.end),
      pushCommits: Schema.optional(NewProjectDefaults.fields.pushCommits),
      postScreenshots: Schema.optional(NewProjectDefaults.fields.postScreenshots),
      resolveConflicts: Schema.optional(NewProjectDefaults.fields.resolveConflicts),
      moveIssues: Schema.optional(NewProjectDefaults.fields.moveIssues),
      afterMergeReview: Schema.optional(NewProjectDefaults.fields.afterMergeReview),
    },
    Schema.Void,
  ),
).middleware(ClientAuthority)

const WorkApi = RpcGroup.make(
  /** Finished tasks' folders on this computer, with the disk they are on: sizes not yet measured start being measured. */
  call('GetTaskFolders', {}, TaskFolders),
  /**
   * What a place Althar keeps data in takes on disk, as the same walk counts what removing task folders frees. Kept for the session; `refresh` measures again, for longer. Giving up on the call (About closed) stops the walk when no one else waits on it.
   */
  call('GetStorageSize', { place: PlaceId, refresh: Schema.Boolean }, StorageSize),
  /** Removes every finished task's folder nothing holds, whatever its wait; their branches stay, and each comes back when its task needs it. */
  command('CleanUpFolders', {}, FoldersFreed),
  /**
   * Removes one finished task's folder by hand, though something holds it,
   * but while something runs from it. `seen` is what the person was told
   * holds it as they chose to: where more would be lost with it now, it
   * stays, refused (`ChangedSinceSeen`).
   */
  command('RemoveTaskFolder', { taskId: Schema.String, seen: Schema.NullOr(FolderHeld) }, FoldersFreed),
  /**
   * Puts a task in its project's Up next at a place, from 0 the front, the
   * rest keeping their order; past the end is its end. What continues and
   * the line are one order: a task goes anywhere in it. A plan waiting to
   * start starts, at that place. Places are given in that order, kept after
   * a restart; a task that joins later goes to its end. Nothing moves for a
   * task that isn't up next.
   */
  command('MoveInLine', { taskId: Schema.String, to: Schema.Int.check(Schema.isGreaterThanOrEqualTo(0)) }, Schema.Void),
  /** Puts a project's line back in the order its tasks began waiting: the oldest first. */
  command('LineOldestFirst', { projectId: Schema.String }, Schema.Void),
  /**
   * Starts what of a task waits for a place now, whatever is free, as the person's own start, which never waits (ADR-037):
   * Start anyway, on a task held back while this computer lets fewer agents work than the number. False, and nothing
   * changes, where nothing of it waits any more.
   */
  command('StartAnyway', { taskId: Schema.String }, Schema.Boolean),
  /**
   * Stops the turn the thread's agent is in. Between turns, where a turn Althar asked of a task's lead or reviewer waits for a
   * place up next, that turn is let go instead: it leaves Up next, and its agent reads what it would have said with its next.
   */
  command('Interrupt', { threadId: Schema.String }, Schema.Void),
  /**
   * Tries the thread's last turn again, where it failed, as on the
   * connection: what the person said in it goes to its agent again (ADR-060).
   */
  command('TryAgain', { threadId: Schema.String }, Schema.Void),
  /**
   * Asks the thread's agent to compact its context, as a turn of its own after
   * what was said before; it never waits for a place among the agents at work.
   */
  command('CompactContext', { threadId: Schema.String }, Schema.Void),
  /**
   * Clears the view of a project's coordinator thread: it starts here, with
   * what is still open carried in. Nothing is forgotten: the coordinator keeps
   * the conversation, and the earlier part stays a press away.
   */
  command('ClearView', { threadId: Schema.String }, Schema.Void),
  /** Opens the conversation before a cleared view in the thread's place, or puts it away again. */
  command('ShowEarlier', { threadId: Schema.String, open: Schema.Boolean }, Schema.Void),
  /** Takes back a cleared view: the whole thread shows again. */
  command('UndoClearView', { threadId: Schema.String }, Schema.Void),
  /**
   * Ends the coordinator's session and deletes its conversation, so nothing of
   * it can be read again; what is still open, and the project's notes, tasks
   * and errands, stay. Its next session starts from those. It can't be undone.
   */
  command('ForgetConversation', { threadId: Schema.String }, Schema.Void),
  command('StopSession', { threadId: Schema.String }, Schema.Void),
  /** Stops a task: every agent on it stops, and the step it was on waits until the person resumes it. */
  command('StopTask', { taskId: Schema.String }, Schema.Void),
  /**
   * Whether a task's lead resolves a conflict with its default branch on its
   * own, otherwise than its project's rules say; null goes back to them.
   * Turned on, what already conflicts is resolved now, not at the next
   * conflict.
   */
  command('SetTaskResolveConflicts', { taskId: Schema.String, resolveConflicts: Schema.NullOr(Schema.Boolean) }, Schema.Void),
  /**
   * Resolve now: the task is merged with its default branch here, fetched
   * again, and what conflicts is asked of its lead, though the rules leave
   * it to the person, they stopped it, or its last round was handed back.
   * Done apart.
   */
  command('ResolveConflictsNow', { taskId: Schema.String }, Schema.Void),
  /** Each open task of the project looked at now for a conflict with its default branch, fetched again, under its rules. Done apart. */
  command('LookForConflicts', { projectId: Schema.String }, Schema.Void),
  /** Allows everything its agents ask on one task, short of what its project never allows; turned on, what waits on the person is decided again. */
  command('SetTaskAllowEverything', { taskId: Schema.String, allowEverything: Schema.Boolean }, Schema.Void),
  /**
   * Carries a stopped task on from the step it was on: with its last lead,
   * or the agent and model given. What the person said before it waits in
   * its thread and is the lead's first word.
   */
  command(
    'ResumeTask',
    {
      taskId: Schema.String,
      agentId: Schema.optional(Schema.String),
      /** Its model and effort: the agent's own where null or left out. */
      model: Schema.optional(Schema.NullOr(Schema.String)),
      effort: Schema.optional(Schema.NullOr(Schema.String)),
    },
    Schema.Void,
  ),
  /**
   * Leaves out the commits after a task's last pull request that are in none
   * yet (ADR-034): it settles without them, done where every pull request of
   * it merged; they stay on its branch, in its worktree. Nothing, where it
   * has none, or its lead is at work.
   */
  command('LeaveOutCommits', { taskId: Schema.String }, Schema.Void),
  /** Settles a task without its change: its agents stop and its plan doesn't start; its worktree and branch stay as they are. */
  command('AbandonTask', { taskId: Schema.String }, Schema.Void),
  /**
   * Settles a finished task that isn't a change, as Done: what its agents
   * left running, such as a page, stops. Nothing for a change, or one at work.
   */
  command('MarkTaskDone', { taskId: Schema.String }, Schema.Void),
  /**
   * Takes a finished task that isn't a change out of Needs you as it is,
   * kept for later: nothing stops. Writing to it again brings it back.
   */
  command('KeepTaskForLater', { taskId: Schema.String }, Schema.Void),
  /** Gives a task another title, in any state. Its slug, branch, worktree folder, and the title of a pull request or issue already opened, stay as they are. */
  command('RenameTask', { taskId: Schema.String, title: Schema.String }, Schema.Void),
  /** Opens an abandoned task again, on the same worktree and branch; nothing runs until the person says so. Never a merged one. */
  command('ReopenTask', { taskId: Schema.String }, Schema.Void),
  /** Says something to a thread's agent, with any images, files and folders: empty words with any of them are a message too. */
  command(
    'Send',
    {
      threadId: Schema.String,
      body: Schema.String,
      disposition: Disposition,
      images: Schema.optional(SentImages),
      files: Schema.optional(SentFiles),
      /** Any of its words came from dictation, even if the person edited them after: the agent is told, so it reads past what was misheard. */
      dictated: Schema.optional(Schema.Boolean),
      /** Comments on lines of a task's diff (decisions: desktop-app § Comments on the diff): the agent reads each with its file, its lines and the code quoted, after the words. */
      comments: Schema.optional(LineComments),
      /** The person's comments on canvases (ADR-104), kept with the message and in the same command: until it is sent, each is only the person's draft. */
      canvasComments: Schema.optional(Schema.Array(SentCanvasComment).check(Schema.isMaxLength(50))),
    },
    Schema.Void,
  ),
  command(
    'SetThreadGoal',
    {
      threadId: Schema.String,
      control: GoalControl,
      lead: Schema.optional(
        Schema.Struct({ agentId: Schema.String, model: Schema.optional(Schema.String), effort: Schema.optional(Schema.String) }),
      ),
    },
    Schema.NullOr(ThreadGoal),
  ),
  /** Takes back a message still waiting its turn, by its item: to edit it, or to drop it. One the agent already has stays. */
  command('TakeBack', { itemId: Schema.String }, Schema.Void),
  /** Restores the files and conversation before this delivered message, retaining the original record. */
  command('UndoTurn', { itemId: Schema.String }, UndoTurnResult),
  /**
   * The person's answer to a step that needs them: tell its agent what to do,
   * hand it to an agent (on an account and model, where they picked one), or
   * abandon it (a review is gone on without). A step a usage limit stopped
   * can also wait for the reset, where it is known.
   */
  command(
    'AnswerStuck',
    {
      attentionId: Schema.String,
      answer: Schema.Union([
        Schema.Struct({ kind: Schema.Literal('tell'), note: Schema.String }),
        Schema.Struct({
          kind: Schema.Literal('retry'),
          agentId: Schema.String,
          accountId: Schema.optional(Schema.String),
          model: Schema.optional(Schema.String),
          /** How hard the agent it is handed to thinks, as the model offers it; without it, the model's own default. */
          effort: Schema.optional(Schema.String),
        }),
        Schema.Struct({ kind: Schema.Literal('wait') }),
        Schema.Struct({ kind: Schema.Literal('abandon') }),
      ]),
    },
    Schema.Void,
  ),
  /**
   * Asks the project's coordinator to fix what stops a step's agent on this computer (DEV-285): it hears the cause in
   * its news, puts it right or plans a fix, and tries the step again once it is gone. The call stays open meanwhile.
   */
  command('FixWithCoordinator', { attentionId: Schema.String }, Schema.Void),
  /**
   * Hands a step held for a usage limit to another agent, on the account and
   * model the person picked, rather than waiting for the reset: as answering
   * its call would. A lead's step without a free place waits its turn in Up next.
   */
  command(
    'HandOverHeld',
    { taskId: Schema.String, agentId: Schema.String, accountId: Schema.optional(Schema.String), model: Schema.optional(Schema.String) },
    Schema.Void,
  ),
  /** The person's answer to an agent's question, field by field: the options picked, and any words of their own. */
  command('AnswerQuestion', { attentionId: Schema.String, answers: Schema.Record(Schema.String, FieldAnswer) }, Schema.Void),
  /** The person's answer to what Althar asked before a Local task takes a checkout (ADR-091). */
  command('AnswerCheckout', { attentionId: Schema.String, answer: CheckoutAnswer }, Schema.Void),
  /**
   * Moves a running task between a worktree and Local, between its lead's turns (a task is a conversation plus parts): moved
   * at once, or waiting, and why, tried again until it can; or asking first, about a checkout on a branch of the person's own,
   * which `consent`, what they were shown, answers.
   */
  command(
    'MoveTask',
    {
      taskId: Schema.String,
      to: WorksIn,
      change: Schema.optional(Schema.NullOr(Schema.String)),
      consent: Schema.optional(Schema.Struct({ branch: Schema.NullOr(Schema.String), head: Schema.String })),
    },
    MoveOutcome,
  ),
  /** Calls off a move that waits: the task stays where it works. */
  command('DropMove', { taskId: Schema.String }, Schema.Void),
  /**
   * Moves a running task between the home and its workers, or between workers (ADR-103), from its ⋯ menu: between its
   * lead's turns, with its work; its lead starts afresh there, on `lead`'s model where its own isn't offered there. Moved,
   * waiting for the turn under way, or already there; refused, with words, where it can't go.
   */
  command(
    'MoveTaskTo',
    {
      taskId: Schema.String,
      to: TaskPlace,
      lead: Schema.optional(Schema.Struct({ model: Schema.optional(Schema.String), effort: Schema.optional(Schema.String) })),
      /** Where the worker it runs on can't bring its work home now: move from what its last turn brought home. */
      fromLastTurn: Schema.optional(Schema.Boolean),
    },
    PlaceOutcome,
  ),
  /**
   * Keep them together: carries one change's commits onto another of the task's, before either ships, and its folder goes;
   * its branch stays (a task is a conversation plus parts). Into the task's first change unless `into` names one.
   */
  command('JoinChanges', { taskId: Schema.String, change: Schema.String, into: Schema.optional(Schema.String) }, Schema.Void),
  /** Drop it: a change's folder goes, after what it hadn't committed is; its branch, and any pull request, stay. */
  command('DropChange', { taskId: Schema.String, change: Schema.String }, Schema.Void),
  /** Stops a helper the task's lead started, by its id (ADR-087): what it had said stays on its thread. */
  command('StopHelper', { taskId: Schema.String, helper: Schema.String }, Schema.Void),
  /** Puts a task on Scratch, or on the board with null (a task is a conversation plus parts, "Chats and Scratch"). */
  command('ShelveTask', { taskId: Schema.String, shelf: Schema.NullOr(Schema.Literal('scratch')) }, Schema.Void),
  /** Sets the project's place for artifacts, or clears it with null: where Save to repo puts one unless someone picks elsewhere. */
  command(
    'SetArtifactsHome',
    {
      projectId: Schema.String,
      home: Schema.NullOr(Schema.Struct({ repositoryId: Schema.String, folder: Schema.String, how: ArtifactsHow, follow: Schema.Boolean })),
    },
    Schema.Void,
  ),
  /**
   * Saves a canvas's latest version to a folder of its own in one of the project's repositories (`path`, with a trailing
   * slash), in a pull request of its own or straight to the default branch, or moves it there where it was saved elsewhere.
   * It answers at once, the canvas saying it is saving; the commit follows, and the canvas says how it went. `makeHome`
   * makes the folder it is in the project's place for artifacts from now on.
   */
  command(
    'SaveCanvas',
    {
      canvasId: Schema.String,
      repositoryId: Schema.String,
      path: Schema.String,
      how: ArtifactsHow,
      follow: Schema.Boolean,
      makeHome: Schema.optional(Schema.Boolean),
    },
    Schema.Void,
  ),
  /** Stops saving a canvas to its repository: what was committed stays there, and new versions stay in Althar. */
  command('StopSavingCanvas', { canvasId: Schema.String }, Schema.Void),
  /** The person opened a canvas at a version: it is seen, up to that version, and no longer new to them. */
  command('SeeCanvas', { canvasId: Schema.String, version: Schema.Number }, Schema.Void),
  /**
   * The person deletes a canvas for good: its versions, comments and save settings go, and its own chat is abandoned.
   * What was committed to a repository stays there. Agents only ever archive (canvas_archive).
   */
  command('DeleteCanvas', { canvasId: Schema.String }, Schema.Void),
  /**
   * Points a running task at another branch to work toward, or its default with null (a task is a conversation plus parts):
   * rebased where nothing is pushed, else onto a fresh branch whose pull request opens into it. What it did, in words.
   */
  command('WorkToward', { taskId: Schema.String, toward: Schema.NullOr(Schema.String) }, Schema.Array(Schema.String)),
  /** The person's answer to a permission; with `always`, it is also kept in the project's rules by that scope, one of those offered. */
  command(
    'Answer',
    {
      attentionId: Schema.String,
      decision: Schema.Literals(['allow', 'reject']),
      reason: Schema.optional(Schema.String),
      always: Schema.optional(AlwaysScope),
    },
    Schema.Void,
  ),
  /** The connections on the home, and the code hosts and trackers a person can connect. */
  Rpc.make('ListConnections', { success: ConnectionList, error: ApiError }).annotate(SocketAllowed, socketCanCall('ListConnections')),
  /** Starts the service's own sign-in: a code to type on its page, or a page to approve in the browser. */
  command(
    'StartSignIn',
    // With a connection, the sign-in is to sign that one in again, and is taken only for its account.
    { product: Product, webUrl: Schema.optional(Schema.String), connectionId: Schema.optional(Schema.String) },
    SignInStart,
  ),
  /** How a sign-in stands. */
  call('GetSignIn', { flowId: Schema.String }, SignInState),
  command('CancelSignIn', { flowId: Schema.String }, Schema.Void),
  /**
   * Connects with a token the person pasted, and what goes with it, all of
   * which goes to the keychain. With a connection, it signs that one in again
   * with a new token, keeping its address, email and key, for the account it
   * was.
   */
  command(
    'ConnectToken',
    {
      product: Product,
      webUrl: Schema.optional(Schema.String),
      user: Schema.optional(Schema.String),
      key: Schema.optional(Schema.String),
      token: Schema.String,
      connectionId: Schema.optional(Schema.String),
    },
    ConnectionSummary,
  ),
  /** What connecting a service starts from: where its code is, gh's or glab's sign-in, the email to go with a token, and the token pages. */
  call('GetConnectGuide', { service: Service }, ConnectGuide),
  /** Which of a service's products answers at an address, asked without signing in. */
  call('FindServer', { service: Service, webUrl: Schema.String }, FoundServer),
  /** Connects with gh's or glab's sign-in on this device: Althar keeps its own copy of the token, which agents never see. */
  command('ConnectCli', { product: Product, webUrl: Schema.String, connectionId: Schema.optional(Schema.String) }, ConnectionSummary),
  /** Asks the service what a connection can do. */
  /** A connection's check; for one project, by its name, only that project's repositories, and where its work is pushed. */
  call('CheckConnection', { connectionId: Schema.String, project: Schema.optional(Schema.String) }, ConnectionCheck),
  command('Disconnect', { connectionId: Schema.String }, Schema.Void),
  /** The person's open issues on the connected trackers, and in the project's repository. */
  call('ListIssues', { projectId: Schema.String }, IssueList),
  /** Marks the task's draft pull request ready for review. */
  command('MarkReady', { taskId: Schema.String, url: Schema.optional(Schema.String) }, Schema.Void),
  /**
   * Puts the task's screenshots, as its Outputs show them now, in one comment
   * on its pull request at `url`, or writes that comment anew (ADR-077):
   * without the views `leftOut` names, which stay out of it from then on,
   * whoever posts. Fails, saying why, where its host takes no pictures.
   */
  command('PostScreenshots', { taskId: Schema.String, url: Schema.String, leftOut: Schema.Array(Schema.String) }, Schema.Void),
  /**
   * Adds an account to an agent: the folder a grant names, as another tool
   * made it, or, without one, a folder Althar makes, to sign in to.
   */
  command('AddAccount', { agentId: Schema.String, name: Schema.String, grant: Schema.optional(Schema.String) }, AccountStatus),
  command('RenameAccount', { accountId: Schema.String, name: Schema.String }, Schema.Void),
  /** Stops using an account; its folder, with its sign-in, stays. Not the agent's usual one. */
  command('RemoveAccount', { accountId: Schema.String, anyway: Schema.optional(Schema.Boolean) }, Schema.Void),
  /**
   * Signs an account out with its agent's own tool, and keeps it, to sign in again: the usual folder's too, which signs the
   * agent's own command out with it. Not for an agent without a command that signs out (AgentStatus' `signsOut`).
   */
  command('SignOutAccount', { accountId: Schema.String }, Schema.Void),
  /** Puts an agent's accounts in the person's order: the first that can runs work first. */
  command('OrderAccounts', { agentId: Schema.String, accountIds: Schema.Array(Schema.String) }, Schema.Void),
  /** Folders account switchers keep the agent's accounts in, not added yet. */
  call('FindAccounts', { agentId: Schema.String }, Schema.Struct({ found: Schema.Array(FoundAccount) })),
  /**
   * Opens the agent's own sign-in for the account, in Terminal, where the
   * person signs in: the line it runs, and whether it could open it.
   * Copilot CLI accepts a GitHub host, remembered for the account.
   */
  command(
    'SignInAccount',
    { accountId: Schema.String, host: Schema.optional(Schema.String) },
    Schema.Struct({ line: Schema.String, opened: Schema.Boolean }),
  ),
  /** Signs an account in inside Althar, this way: its id, to ask how it stands. */
  command(
    'StartAccountSignIn',
    { accountId: Schema.String, way: Schema.Literals(['browser', 'device']), host: Schema.optional(Schema.String) },
    Schema.Struct({ flowId: Schema.String, state: AccountSignInState }),
  ),
  call('GetAccountSignIn', { flowId: Schema.String }, AccountSignInState),
  /** A code the browser's page showed, for the agent. */
  command('PasteAccountSignInCode', { flowId: Schema.String, code: Schema.String }, Schema.Void),
  command('CancelAccountSignIn', { flowId: Schema.String }, Schema.Void),
  /** A project's rules. */
  call('GetProjectRules', { projectId: Schema.String }, ProjectRulesView),
  /** A project's notes, oldest first: the decisions the coordinator keeps for it. */
  call('GetProjectNotes', { projectId: Schema.String }, Schema.Array(ProjectNote)),
  /** Drops one of a project's notes: it no longer holds, and no coordinator session starts with it. */
  command('DropProjectNote', { projectId: Schema.String, noteId: Schema.String }, Schema.Void),
  /** Says one of a project's notes in other words, the person's: a sentence or two, as the coordinator keeps one. */
  command('EditProjectNote', { projectId: Schema.String, noteId: Schema.String, body: Schema.String }, Schema.Void),
  /**
   * The names a project's code uses that have parts (`RefundLedger`,
   * `useEffect`, `charges-api.ts`), most used first, so dictation can write
   * them as the project does (ADR-017).
   */
  call('GetVocabulary', { projectId: Schema.String }, Schema.Array(Schema.String)),
  /** Changes what is given of a project's rules, as a new revision recorded as the person's. */
  command(
    'SetProjectRules',
    {
      projectId: Schema.String,
      permissions: Schema.optional(Schema.Literals(['rules', 'coordinator', 'ask'])),
      /** Turned on, what waits on the person in the project's tasks is decided again, and goes ahead, short of `never`. */
      allowEverything: Schema.optional(Schema.Boolean),
      alwaysAsk: Schema.optional(Schema.Array(RuleKind)),
      never: Schema.optional(Schema.Array(RuleKind)),
      alwaysAllow: Schema.optional(Schema.Array(RuleKind)),
      commands: Schema.optional(Schema.Array(CommandRule)),
      end: Schema.optional(Schema.NullOr(Schema.Literals(['draft', 'ready', 'none']))),
      /** Where new tasks start; tasks under way stay where they are. */
      worksIn: Schema.optional(WorksIn),
      /** Turned on, the project's tasks that already conflict are resolved now, not at their next conflict. */
      resolveConflicts: Schema.optional(Schema.Boolean),
      /** Turned on, what each open task's lead committed and left waiting goes up now, not at its next turn's end. */
      pushCommits: Schema.optional(Schema.Boolean),
      /** Turned on, each open task's screenshots go up to its pull request now, not when they next change. */
      postScreenshots: Schema.optional(Schema.Boolean),
      /** The bots its leads hear, by their accounts, the list whole. */
      trustedBots: Schema.optional(Schema.Array(Schema.String)),
      leadsReachWeb: Schema.optional(Schema.Boolean),
      usageLimit: Schema.optional(UsageLimit),
      rotateAccounts: Schema.optional(Schema.Boolean),
      accountStrategy: Schema.optional(AccountStrategy),
      onlyAccounts: Schema.optional(Schema.NullOr(Schema.Record(Schema.String, Schema.Array(Schema.String)))),
      /** Null goes back to what each repository says. */
      branchPattern: Schema.optional(Schema.NullOr(Schema.String)),
      titlePattern: Schema.optional(Schema.NullOr(Schema.String)),
      moveIssues: Schema.optional(Schema.Boolean),
      linkIssues: Schema.optional(Schema.Boolean),
      afterMergeReview: Schema.optional(AfterMergeRule),
      repositoryFiles: Schema.optional(RepositoryFilesSetting),
      /** What the person changed of what leads' sandboxes let through, each list whole. */
      sandbox: Schema.optional(Schema.Struct({ commands: Schema.optional(SandboxEdits), hosts: Schema.optional(SandboxEdits) })),
      /** The revision the change was made against: refused (`RulesChanged`) where the rules have moved on since. */
      expectedRevision: Schema.optional(Schema.Number),
    },
    ProjectRulesView,
  ),
  /**
   * Trusts a bot in a task's project (code-hosts § Review and triage bots), from the thread where it spoke: its leads hear its comments and reviews from
   * then on, as findings framed as data. A new revision of the project's rules, the person's, its other trusted bots kept.
   */
  command('TrustBot', { taskId: Schema.String, login: Schema.String }, Schema.Void),
  /** Whether work moves on to an agent's next account in the project, and which accounts each agent may use there (null: every one). */
  command(
    'SetProjectAccounts',
    {
      projectId: Schema.String,
      rotate: Schema.Boolean,
      only: Schema.NullOr(Schema.Record(Schema.String, Schema.Array(Schema.String))),
    },
    Schema.Void,
  ),
  /** What the project does when an agent reaches its usage limit. */
  command('SetUsageLimit', { projectId: Schema.String, policy: UsageLimit }, Schema.Void),
  /**
   * Opens the pull request of a task whose work ended on its branch: a
   * draft, as the person said. A task whose last pull request merged or
   * closed opens its next, for the commits after it, on a new branch (ADR-034).
   */
  command('OpenChange', { taskId: Schema.String }, Schema.Void),
  /** Skips the review of the task's run under way: a review under way stops, and work whose lead is done is ready (ADR-034). */
  command('SkipReview', { taskId: Schema.String }, Schema.Void),
  /**
   * Gives a task another preset's parts at once, as its menu's Make it a change does (a task is a conversation plus parts):
   * its review, its ending, a worktree with its branch where it had none, and where it sits; its lead stays.
   */
  command('ShapeTask', { taskId: Schema.String, preset: Schema.String }, Schema.Void),
  /** Turns down the review a change was offered as its work turned real: it isn't offered again. */
  command('DeclineReview', { taskId: Schema.String }, Schema.Void),
  /**
   * One small change's own word on its review after the merge, over its project's rule (`afterMergeReview`), until it merges:
   * `review`, reviewed after it merges though the rule says none; `none`, not reviewed after it; null, as the rule says. Its
   * card reads what holds (`SmallChangeContent.afterMerge`).
   */
  command('SetReviewAfterMerge', { taskId: Schema.String, review: Schema.NullOr(Schema.Literals(['review', 'none'])) }, Schema.Void),
  /**
   * Ships what waits on the task's branch, as the person said (a task is a
   * conversation plus parts, "A tweak waits for Ship"): its review first,
   * where its plan has one before the work ships, over everything since the
   * last; then its commits go up. Refused while the task is at work, or
   * where nothing waits (`ShipRefused`).
   */
  // A change named ships alone, with what waits beneath it in its stack; none, every change waiting, the bottom of a stack first.
  // `route` is this Ship's, as the person chose it; without it, the task's own (`TaskView.shipRoute`).
  command('Ship', { taskId: Schema.String, change: Schema.optional(Schema.String), route: Schema.optional(ShipRoute) }, Schema.Void),
  /**
   * Changes the route of the task's Ship under way: how far it goes, where it
   * hasn't gone past that yet, and its review, which stops as Skip review
   * stops it where the route turns it off. Refused where no Ship is under way.
   */
  command('RouteShip', { taskId: Schema.String, route: ShipRoute }, Schema.Void),
  /**
   * Fix it, on what a review after a merge found (a task is a conversation
   * plus parts, "After merge, in the same task"): the findings go to the
   * task's lead as the person's word, and once its turn is over its fix
   * ships as a new pull request after the merged one. `url` names the merged
   * pull request where the task has several waiting; the latest otherwise.
   */
  command('FixAfterMerge', { taskId: Schema.String, url: Schema.optional(Schema.String) }, Schema.Void),
  /** Leave it, on what a review after a merge found: the findings close, and stay in the thread. */
  command('LeaveAfterMerge', { taskId: Schema.String, url: Schema.optional(Schema.String) }, Schema.Void),
  /**
   * Merges the task's pull request at the head the person saw, because they
   * said to; a draft is marked ready first. A pull request that moved on
   * since isn't merged. Agents never merge. With commits not shipped (a task
   * is a conversation plus parts), `how` says which of the two the person
   * pressed: `review`, Review and merge, one review of what waits, then it
   * goes up and merges; `now`, Merge now, up and merged at once, reviewed
   * after the merge where the task has a reviewer.
   */
  command(
    'Merge',
    {
      taskId: Schema.String,
      head: Schema.String,
      url: Schema.optional(Schema.String),
      how: Schema.optional(Schema.Literals(['review', 'now'])),
      /** Explicitly merge without the host's queue, using the viewer's bypass permission. */
      bypassQueue: Schema.optional(Schema.Boolean),
    },
    Schema.Void,
  ),
  /**
   * Merge when checks pass: puts the task's pull request at `url` in Althar's merge line at the head the person saw, to merge
   * once its checks pass, through its host's merge queue, merge train or auto-merge where it has one. A failed check, a push
   * or a conflict sends it back, saying why (`whenGreen`). Refused where it moved on since `head`.
   */
  command(
    'MergeWhenGreen',
    {
      taskId: Schema.String,
      url: Schema.String,
      head: Schema.String,
      /** The press's own id, which the pull request's `whenGreen.press` names once it answers it. */
      press: Schema.String,
    },
    Schema.Void,
  ),
  /** Don't merge: takes the pull request at `url` out of the merge line, and out of its host's queue, train or auto-merge. */
  command(
    'LeaveMergeLine',
    {
      taskId: Schema.String,
      url: Schema.String,
      /** Its own id, which `whenGreen.press` names where the host didn't let go of it. */
      press: Schema.String,
    },
    Schema.Void,
  ),
  /**
   * Merges a task without a pull request into each of its repositories'
   * default branches on this Mac, up to the commit the person saw in each:
   * all or none, and nothing pushed. Its task settles.
   */
  command(
    'MergeHere',
    { taskId: Schema.String, heads: Schema.Array(Schema.Struct({ repository: Schema.String, head: Schema.String })) },
    Schema.Void,
  ),
  /** Pushes the default branches a task merged into here to the remotes they follow, with the person's own git sign-in. */
  command('PushHere', { taskId: Schema.String }, Schema.Void),
  /**
   * Pushes a task's branch, in each repository without a pull request, to
   * that repository's remote, up to the commit the person saw in each, with
   * their own git sign-in: no connection needed, and nothing opened there.
   */
  command(
    'PushBranch',
    { taskId: Schema.String, heads: Schema.Array(Schema.Struct({ repository: Schema.String, head: Schema.String })) },
    Schema.Void,
  ),
  /** The editors on this device a task's files open in, by the name people know them. */
  call('ListEditors', {}, Schema.Array(Schema.Struct({ id: Schema.String, name: Schema.String }))),
  /** How hard this computer works now, and Althar's work's part, for the window's bar while it shows it. */
  call('GetLoad', {}, Load),
  /** The agents this computer runs at once as they stand: at work, the number, fewer for now and why, what waits. */
  call('GetPlaces', {}, Places),
  /** The workers this home enrolled, connected or not, and what each runs and reported. */
  call('GetWorkers', {}, HomeWorkers),
  /** Takes a worker out of this home: its certificate is no longer accepted, and it gets no more work. */
  command('RemoveWorker', { workerId: WorkerId }, Schema.Void),
  /**
   * Asks a worker to update now, as its hourly timer would: at once where it is between runs, else once its run ends or
   * it connects. Its update unfolds on `HomeWorker.update`. Refused for a worker that can't be asked.
   */
  command('UpdateWorker', { workerId: WorkerId }, Schema.Void),
  /** Takes back an update asked of a worker that hasn't started yet. */
  command('CancelWorkerUpdate', { workerId: WorkerId }, Schema.Void),
  /**
   * Adds a worker: the home signs the worker's own P-256 public key (SPKI DER, base64url) as its certificate, enrolls it
   * by that key under the name the person knows it by, and opens its worker port where it hasn't yet. Again for the same
   * key, the same worker. The home's operator or the person's own client only, as pairing a device is.
   */
  command(
    'AddWorker',
    {
      publicKey: Schema.String.check(Schema.isMaxLength(512)),
      name: Schema.String.check(Schema.isMaxLength(80)),
      ssh: Schema.optional(Schema.String.check(Schema.isMaxLength(255))),
    },
    WorkerGrant,
  ),
  /** A one-time code a machine without SSH adds itself with, good for ten minutes and one worker. Not a command: no receipt keeps the code. */
  call(
    'CreateWorkerCode',
    { name: Schema.String.check(Schema.isMaxLength(80)) },
    // Its id: the worker that joins with it says it (`HomeWorker.joinedWith`). None from an older home.
    Schema.Struct({ code: Schema.String, expiresAt: Schema.Number, id: Schema.optionalKey(Schema.String) }),
  ),
  /** The projects a worker may work on, as the person picks them: one taken off stops its run there. */
  command('SetWorkerProjects', { workerId: WorkerId, projectIds: Schema.Array(Schema.String).check(Schema.isMaxLength(256)) }, Schema.Void),
  /** How many of the home's tasks a worker runs at once, as the person sets it; null goes back to its default. */
  command('SetWorkerAgentsAtOnce', { workerId: WorkerId, count: Schema.NullOr(AtOnceCount) }, Schema.Void),
  /** Every account's plan usage: read again first where `refresh`, else as kept (at most a minute old). */
  call('GetPlanUsage', { refresh: Schema.optional(Schema.Boolean) }, PlanUsage),
  /** Puts aside the warning that an account's sign-in ends at `endsAt`: it isn't raised again for that sign-in. */
  command(
    'DismissSignInEnding',
    { accountId: Schema.String, endsAt: Schema.String, stage: Schema.Literals(['soon', 'last', 'ended']) },
    Schema.Void,
  ),
  /** Each model's room where work on it would start, in the project where given (its rule for moving work through accounts): read again as plan usage changes. */
  call('GetModelRooms', { projectId: Schema.optional(Schema.String) }, Schema.Array(ModelRoom)),
  /** Each model that ended steps without its report in the last week, once reminded, with how often. */
  call('GetMissedReports', {}, Schema.Array(MissedReports)),
  /** Downloads an agent's latest release for the person, checks it against the digest its release publishes, and keeps it for Althar to run; done once it is ready. */
  command('InstallAgent', { agentId: Schema.String }, Schema.Void),
  /** Opens a task's folder in an editor, at one of its files and a line where given; whether it could. The path is the task's, as its changes list it. */
  command(
    'OpenInEditor',
    { taskId: Schema.String, editor: Schema.String, path: Schema.optional(Schema.String), line: Schema.optional(Schema.Number) },
    Schema.Boolean,
  ),
  /**
   * Opens a file a thread's agent named in an editor, at a line where given,
   * by its path as FindCode named it: a task's in the task's folder, the
   * coordinator's in the person's own checkout of its repository, the folder
   * alone where the file isn't there. Whether it could.
   */
  command(
    'OpenCode',
    { threadId: Schema.String, editor: Schema.String, path: Schema.String, line: Schema.optional(CodeLine) },
    Schema.Boolean,
  ),
  /** Pushes the task's branch to its open pull request, up to the commit the person saw. */
  command('Push', { taskId: Schema.String, head: Schema.String, url: Schema.optional(Schema.String) }, Schema.Void),
  /**
   * Replaces the commits on the task's pull request with its branch here, up
   * to the commit the person saw, once the branch was rewritten after it was
   * pushed: a force push they confirmed, only while the pull request is still
   * at `replaces`, the head they saw it at.
   */
  command(
    'ReplacePullRequest',
    { taskId: Schema.String, head: Schema.String, replaces: Schema.String, url: Schema.optional(Schema.String) },
    Schema.Void,
  ),
  /**
   * What to tell the lead so its branch takes the pull request's commits in
   * by merging, and a plain push works again: the pull request's head is
   * fetched to the task's worktree first.
   */
  command('MergeNote', { taskId: Schema.String, url: Schema.optional(Schema.String) }, Schema.Struct({ note: Schema.String })),
  /**
   * Closes the task's pull request at this address without merging it,
   * because the person said to; with `deleteBranch`, its branch on the host
   * goes too, once it is closed. What the host refused to close fails, and
   * it stays open. `branch` is what the host said to deleting the branch,
   * null where it went or wasn't asked to.
   */
  command(
    'ClosePullRequest',
    { taskId: Schema.String, url: Schema.String, deleteBranch: Schema.Boolean },
    Schema.Struct({ branch: Schema.NullOr(Schema.String) }),
  ),
  /** Asks the task's pull request for news now. */
  command('RefreshTask', { taskId: Schema.String }, Schema.Void),
  /** Stops listening to the task's pull request at this address: nothing said there after arrives, and the lead hears none of it. */
  command('StopListening', { taskId: Schema.String, url: Schema.String }, Schema.Void),
  /**
   * Attaches the task to an open pull request it didn't open, by its link or
   * number, and follows it from then on (ADR-052). Where the task's branch
   * isn't based on its head, nothing changes, and it answers `start`, with
   * how many commits of its own starting from the head keeps; `start` says
   * to start it there.
   */
  command('AttachPullRequest', { taskId: Schema.String, pullRequest: Schema.String, start: Schema.optional(Schema.Boolean) }, Attachment),
  /** Stops a command the session on a thread left running; it goes from the list. */
  command('StopBackground', { threadId: Schema.String, id: Schema.String }, Schema.Void),
  /** Clears one that ended by itself from the list. */
  command('ClearBackground', { threadId: Schema.String, id: Schema.String }, Schema.Void),
  /**
   * Runs one of the project's runnables with no agent, its default without
   * one: what the task built, in its worktree, or, with no task, a copy of the
   * default branch, or of the branch or pull request named, which Althar
   * fetches first (ADR-066). One already running there is the one returned.
   */
  command(
    'RunProject',
    {
      projectId: Schema.String,
      taskId: Schema.NullOr(Schema.String),
      /** The thread it was asked for in, where its card goes; null for none. */
      threadId: Schema.NullOr(Schema.String),
      runnableId: Schema.optional(Schema.String),
      /** A branch on the repository's remote, by name. */
      branch: Schema.optional(Schema.String),
      /** A pull request, by its number or link. */
      pullRequest: Schema.optional(Schema.String),
      repository: Schema.optional(Schema.String),
    },
    Launch,
  ),
  /**
   * What the project's repositories offer to run besides their default
   * branch, asked of their remotes now: open pull requests, then branches.
   * With words, only the open pull requests whose titles have them, searched
   * on the host, for one past those a first listing had room for.
   */
  call('GetRunnableRefs', { projectId: Schema.String, text: Schema.optional(Schema.String) }, Schema.Array(OfferedRefs)),
  /**
   * Keeps something for the project to run (ADR-044): a new one, at the end
   * of the list, or, by id, a change to one. A null command is the
   * repository's own way to run. In a project of several repositories, say
   * which; the first otherwise.
   */
  command(
    'KeepRunnable',
    {
      projectId: Schema.String,
      id: Schema.optional(Schema.String),
      name: Schema.NullOr(Schema.String),
      command: Schema.NullOr(Schema.String),
      repository: Schema.optional(Schema.String),
    },
    Schema.Struct({ id: Schema.String }),
  ),
  /** Drops one of the project's runnables; one running goes on until stopped. */
  command('DropRunnable', { projectId: Schema.String, id: Schema.String }, Schema.Void),
  /** Puts the project's runnables in the person's order: the first is its default. */
  command('OrderRunnables', { projectId: Schema.String, ids: Schema.Array(Schema.String) }, Schema.Void),
  /** The scripts in the project's package.json files, to pick something to run from; its repositories as they are here. */
  call('GetRepositoryScripts', { projectId: Schema.String }, Schema.Array(RepositoryScript)),
  /** Stops a run of the project; it goes from the list. */
  command('StopLaunch', { id: Schema.String }, Schema.Void),
  /** Clears a run that ended by itself from the list. */
  command('ClearLaunch', { id: Schema.String }, Schema.Void),
  /** What a run of the project has printed so far, the end of it; readable a while after it leaves the list, while Althar runs. */
  call('ReadLaunchOutput', { id: Schema.String }, OutputText),
  /**
   * Opens a terminal, by the id the client gave it, so the client shows it
   * at once: in the folder the run named ran in, else in the task's
   * worktree, else in the project's repository. One by that id already open
   * is the one returned.
   */
  command(
    'OpenTerminal',
    {
      id: Schema.String.check(Schema.isPattern(/^term_[A-Za-z0-9_-]{6,64}$/)),
      projectId: Schema.String,
      taskId: Schema.NullOr(Schema.String),
      launchId: Schema.optional(Schema.String),
      cols: TerminalSize,
      rows: TerminalSize,
    },
    ShownTerminal,
  ),
  /** The project's terminals, in the order they opened. */
  call('ListTerminals', { projectId: Schema.String }, Schema.Array(ShownTerminal)),
  /** What Althar runs of the project itself, its tasks' too, in the order they started. */
  call('ListLaunches', { projectId: Schema.String }, Schema.Array(Launch)),
  /** What a terminal prints: what it printed so far, kept to its end, then each piece as it comes, until it ends or is closed. */
  Rpc.make('AttachTerminal', { payload: { id: Schema.String }, success: TerminalChunk, error: ApiError, stream: true }).annotate(
    SocketAllowed,
    socketCanCall('AttachTerminal'),
  ),
  /** What the person typed or pasted into a terminal, as its keys send it. */
  call('WriteTerminal', { id: Schema.String, data: Schema.String.check(Schema.isMaxLength(1_000_000)) }, Schema.Void),
  /** A terminal's new size, in characters. */
  call('ResizeTerminal', { id: Schema.String, cols: TerminalSize, rows: TerminalSize }, Schema.Void),
  /** Closes a terminal, stopping its shell and whatever runs in it. */
  command('CloseTerminal', { id: Schema.String }, Schema.Void),
  /** The skills a task's lead is given: what the person added from GitHub and turned on. */
  call('ListSkills', {}, SkillList),
  /** The skill folders in a GitHub repository (a URL or `owner/name`), at the ref given or its default branch. */
  call('FindSkills', { source: Schema.String, ref: Schema.optional(Schema.String) }, SkillsFound),
  /** Fetches one skill from GitHub at the commit its ref names now and returns its review card; nothing is installed. */
  call('StageSkill', { repo: Schema.String, ref: Schema.String, subpath: Schema.String }, SkillReviewCard),
  /** Installs the version on a card the person approved, active; `replace` puts it in place of one of the same name from elsewhere. */
  command(
    'ApproveSkill',
    {
      id: Schema.String,
      repo: Schema.String,
      ref: Schema.String,
      sha: Schema.String,
      subpath: Schema.String,
      treeHash: Schema.String,
      replace: Schema.optional(Schema.Boolean),
    },
    InstalledSkill,
  ),
  /** Checks each skill installed from GitHub for a newer commit on its ref; a newer one comes back as a card to review. */
  call('CheckSkillUpdates', {}, Schema.Array(SkillUpdate)),
  /** Puts a skill back to the version before its last update. */
  command('RollBackSkill', { id: Schema.String }, InstalledSkill),
  /** Removes a skill the person installed; one Althar ships can only be turned off. */
  command('UninstallSkill', { id: Schema.String }, Schema.Void),
  /**
   * What changes after `since`, or from now without it. With `deltas`, an
   * agent's message as it streams comes as what was added since this watch
   * last sent it (`Streaming`'s `offset`), not whole each time.
   */
  Rpc.make('Watch', {
    payload: { since: Schema.optional(Cursor), deltas: Schema.optional(Schema.Boolean) },
    success: WatchEvent,
    error: ApiError,
    stream: true,
  }).annotate(SocketAllowed, true),
).middleware(ClientAuthority)

/** External ACP connections share the API's authority boundary, with a small handler group of their own. */
export const AcpApi = RpcGroup.make(
  call('GetAgentCatalog', { refresh: Schema.optional(Schema.Boolean) }, AcpCatalog),
  command('SaveAcpConnection', { connection: AcpConnection }, Schema.Number),
  command('CheckAcpConnection', { agentId: Schema.String }, Schema.Number),
  command('RemoveAcpConnection', { agentId: Schema.String }, Schema.Number),
).middleware(ClientAuthority)

export const WorkerPreviewApi = RpcGroup.make(
  call('ReadLaunchPreview', WorkerPreviewRequest.fields, WorkerPreviewResponse),
  call('OpenLaunchPreviewSocket', WorkerPreviewRun.fields, WorkerPreviewSocketId),
  Rpc.make('ReadLaunchPreviewSocket', {
    payload: { socket: WorkerPreviewSocketId },
    success: WorkerPreviewSocketData,
    error: ApiError,
    stream: true,
  }).annotate(SocketAllowed, true),
  call('WriteLaunchPreviewSocket', { socket: WorkerPreviewSocketId, data: WorkerPreviewSocketData }, Schema.Void),
  call('CloseLaunchPreviewSocket', { socket: WorkerPreviewSocketId }, Schema.Void),
).middleware(ClientAuthority)

export const WorkerSnapshotApi = RpcGroup.make(
  call('ReadWorkerFile', WorkerFileRequest.fields, WorkerFile),
  call('PrepareWorkerSnapshot', WorkerSnapshotRequest.fields, WorkerSnapshot),
  call('ReadWorkerSnapshotChunk', WorkerSnapshotChunkRequest.fields, WorkerSnapshotChunk),
  call('ReleaseWorkerSnapshot', { id: WorkerSnapshotId }, Schema.Void),
).middleware(ClientAuthority)

/**
 * A picture a thread shows (a lead's report, show_pictures, a check's or review's shots, a canvas's picture), by its digest in
 * the home's artifact store: how a window on another computer and a phone draw what the home keeps, through the home's own
 * connection. Only what a window draws is given (PNG, JPEG, GIF, WebP), whole: a smaller copy is made where it is shown.
 */
export const PictureApi = RpcGroup.make(
  call('ReadPicture', { digest: Schema.String.check(Schema.isPattern(/^[0-9a-f]{64}$/)) }, PictureBytes),
).middleware(ClientAuthority)

export const Api = ProjectApi.merge(WorkApi, ConnectionApi, AttentionApi, AcpApi, WorkerPreviewApi, WorkerSnapshotApi, PictureApi)
export type Api = typeof Api

/** The calls a socket connection may make, as `GetConnectionInfo` tells it: what its window offers follows from them. */
export const SOCKET_CALLS: ReadonlyArray<string> = [...Api.requests.values()]
  .filter((rpc) => Context.get(rpc.annotations, SocketAllowed))
  .map((rpc) => rpc._tag)
/** Closed handlers capture their services when built; callers cannot accidentally require another client's context. */
export type ApiHandlers = { readonly [R in RpcGroup.Rpcs<Api> as R['_tag']]: Rpc.ToHandlerFn<R, never> }

/** Build once per connection, then install bounded groups to keep handler service inference tractable as the API grows. */
export const apiLayer = <E = never, R = never>(build: ApiHandlers | Effect.Effect<ApiHandlers, E, R>) =>
  Layer.unwrap(
    Effect.map(Effect.isEffect(build) ? build : Effect.succeed(build), (handlers) =>
      Layer.mergeAll(
        ProjectApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof ProjectApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        WorkApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof WorkApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        ConnectionApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof ConnectionApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        AttentionApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof AttentionApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        AcpApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof AcpApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
        WorkerPreviewApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof WorkerPreviewApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(
          handlers,
        ),
        WorkerSnapshotApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof WorkerSnapshotApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(
          handlers,
        ),
        PictureApi.toLayer<{ readonly [P in RpcGroup.Rpcs<typeof PictureApi> as P['_tag']]: Rpc.ToHandlerFn<P, never> }>(handlers),
      ),
    ),
  )
