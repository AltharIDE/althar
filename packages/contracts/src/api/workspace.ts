import { Schema } from 'effect'
import { RpcGroup } from 'effect/rpc'
import { FeedCheckpoint, FeedLog, FeedPosition, FeedPositions } from '../workspaces/identities'
import { KnownArray, OpenLiterals, OpenUnion } from '../versions/open'
import { FeedObjects, ObjectsWanted } from '../sync/objects'
import { call, ClientAuthority, command, stream } from './rpc'
import {
  AccountStatus,
  BackgroundCommand,
  BoardCall,
  BoardTask,
  CommandId,
  ContextUse,
  Cursor,
  Launch,
  PlacesWhy,
  PlanUsage,
  ProjectSummary,
  ShownTerminal,
  SignIn,
  StepResultItem,
} from './shared'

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

export const Status = Schema.Struct({
  apiVersion: Schema.Number,
  appVersion: Schema.String,
  agents: Schema.Array(AgentStatus),
})
export type Status = typeof Status.Type

/** What a workspace's computer is, as it says when asked: for the window to say what it's on. */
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
  /**
   * Where the person's chats with no project go on this computer: a place of the computer's own, which the list of projects
   * leaves out, by its id, and the computer's name as the person knows it. Absent where the workspace isn't the person's own
   * computer, as a shared or cloud workspace isn't, whose host a chat would otherwise have the run of; and from an older workspace.
   */
  chats: Schema.optional(Schema.Struct({ projectId: Schema.String, computer: Schema.String })),
})
export type Machine = typeof Machine.Type

/**
 * The agents the workspace runs at once (ADR-032) as they stand, for the window's
 * load popover and the Agents at once slider: how many are at work, the
 * person's number (or the default), how many may work for now, fewer while
 * the workspace's computer is under load, and why, and how many tasks wait for
 * one. The number counts the agents at work on the workspace's own computer: those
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
  /** Besides `busy`, the agents at work on the workspace's workers; none where an older workspace doesn't say (it counted them in `busy`). */
  onWorkers: Schema.optionalKey(Schema.Int),
})
export type Places = typeof Places.Type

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
 * The workspace: every project, and across them, what waits on the person, what
 * runs, and what the loop did since they last left the home here, newest
 * first. Which section each goes in is the window's to say.
 */
export const HomeSnapshot = Schema.Struct({
  cursor: Cursor,
  /** Where each log stood as this was read: what a client watches from (`WatchFrom`). */
  positions: Schema.optional(FeedPositions),
  /** When the person last left the home on this Mac; null before they ever did. */
  looked: Schema.NullOr(Schema.String),
  /** What the loop did is read from: when they last left the home, unless the window says. */
  since: Schema.String,
  tasks: Schema.Array(HomeTask),
  calls: KnownArray('kind', [HomeCall]),
  events: KnownArray('kind', HomeEvent.members),
  projects: Schema.Array(ProjectSummary),
})
export type HomeSnapshot = typeof HomeSnapshot.Type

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

/** A change from one of the workspace's logs (`WatchEvent`). */
const ChangedEvent = Schema.Struct({
  _tag: Schema.Literal('Changed'),
  /** Where the change is in the workspace's one order, to tell which of two came first. A client watches again from its positions, never from this. */
  cursor: Cursor,
  /**
   * The log it is on, its project's or, where it is of none, the workspace's, and its place there, one after the place
   * before it: what a client keeps as the log's position.
   */
  log: FeedLog,
  sequence: Schema.Int.check(Schema.isGreaterThanOrEqualTo(1)),
  checkpoint: FeedCheckpoint,
  aggregateType: Schema.String,
  aggregateId: Schema.String,
  projectId: Schema.NullOr(Schema.String),
  threadId: Schema.NullOr(Schema.String),
  /** On a task's change that was a rename: the title it was given, and whether an agent (a lead or the coordinator) gave it, not the person. */
  renamedTo: Schema.optional(Schema.String),
  renamedByAgent: Schema.optional(Schema.Boolean),
  /**
   * To a watch that asked for objects (`objects`): what the change moved of the kinds it asked for, as the workspace made
   * them (sync, Phase 1), each saying where the workspace's order stood as it was made (`at`), which for a card can be
   * before this change (sync/objects.ts). Each goes once a batch, with the last of its changes that moved it, so one
   * that moved again later in the batch comes with the later change. Absent where it moved none the watch asked for,
   * or where the workspace can't tell cheaply what it moved: a client reads again what it touched, as before.
   */
  objects: Schema.optional(FeedObjects),
  /**
   * To a watch of whoever made it: the command that caused it, which a press the client still holds lets go on (sync
   * 1.5). Absent where none did, as Althar's own work, and to everyone else's watches.
   */
  command: Schema.optional(CommandId),
})

/** An agent's message or thought as far as it has come (`WatchEvent`). */
const StreamingEvent = Schema.Struct({
  _tag: Schema.Literal('Streaming'),
  threadId: Schema.String,
  itemId: Schema.String,
  /** Where the thread places the item, so a window with a cleared view can tell whether it is in it. */
  sequence: Schema.Int,
  /** What it is and who is saying it, so a client can show it before it has read the item; one it doesn't know, it reads when it lands. */
  kind: OpenLiterals(['agent_message', 'agent_thought'], 'unknown'),
  agentId: Schema.String,
  /** Its text as far as it has come; to a watch that asked for `deltas`, what came after `offset`. */
  text: Schema.String,
  /**
   * To a watch that asked for `deltas`: how much of the item's text came
   * before `text`, which the same watch sent already. 0 sends it whole,
   * as the first time an item streams on that watch.
   */
  offset: Schema.optional(Schema.Int.check(Schema.isGreaterThanOrEqualTo(0))),
})

/**
 * A log a watch can't go on with from where the client stood in it, while every other goes on: the client reads
 * again what the log shows (a project's screens; for the workspace's own, the projects, the home, connections and
 * settings) and keeps `position`, where the watch goes on in it. Its place there was another database's or ahead of
 * the log (`elsewhere`), is older than the log keeps (`too_old`), or isn't the log's change there now (`mismatch`);
 * the log moved under the watch (`moved`); or the client held no place in a log with changes in it (`unheld`).
 */
const SnapshotRequiredEvent = Schema.Struct({
  _tag: Schema.Literal('SnapshotRequired'),
  log: FeedLog,
  why: OpenLiterals(['moved', 'elsewhere', 'mismatch', 'too_old', 'unheld'], 'unknown'),
  /** Where the watch goes on in the log; null where the workspace has no such log, which the client forgets. */
  position: Schema.NullOr(FeedPosition),
})

/** Where a client's person is looking: a project, a thread in it and the task it is of, where it is one's; all null, the workspace. */
export const PresencePlace = Schema.Struct({
  projectId: Schema.NullOr(Schema.String),
  threadId: Schema.NullOr(Schema.String),
  taskId: Schema.NullOr(Schema.String),
})
export type PresencePlace = typeof PresencePlace.Type

/**
 * How long a presence lasts, in milliseconds, unless its client says it again (`SayPresence`): a client says it again
 * well within it, every third of it, and a workspace lets go of one it hasn't heard again by then.
 */
export const PRESENCE_LASTS = 60_000

/**
 * Who is looking at what (shape plan, "What screens show"): one connection of a client, by an id the workspace gives it for
 * as long as it is connected, as a device can have two windows open, and whose and which device it is. `at` is where
 * it looks as it last said; null once it went: its connection closed, or it wasn't said again within `PRESENCE_LASTS`.
 * Never in a log: a watch of what happens now is told each as it changes, and every one there is as it begins.
 */
const PresenceEvent = Schema.Struct({
  _tag: Schema.Literal('Presence'),
  id: Schema.String,
  actorId: Schema.String,
  deviceId: Schema.String,
  at: Schema.NullOr(PresencePlace),
})

/** How full the context of the agent on a thread is, as it last said. */
const ContextEvent = Schema.Struct({ _tag: Schema.Literal('Context'), threadId: Schema.String, ...ContextUse.fields })
/** The agent on a thread said again what skills and commands it has: its composer reads them again (`ListAgentCommands`). */
const CommandsEvent = Schema.Struct({ _tag: Schema.Literal('Commands'), threadId: Schema.String })
/** What the session on a thread has left running, whole each time it changes. */
const BackgroundEvent = Schema.Struct({
  _tag: Schema.Literal('Background'),
  threadId: Schema.String,
  background: Schema.Array(BackgroundCommand),
})
/** What Althar runs of a project itself, whole each time it changes. */
const LaunchesEvent = Schema.Struct({ _tag: Schema.Literal('Launches'), projectId: Schema.String, launches: Schema.Array(Launch) })
/** A project's terminals, whole each time one opens, closes, ends or starts or ends a program in front. */
const TerminalsEvent = Schema.Struct({
  _tag: Schema.Literal('Terminals'),
  projectId: Schema.String,
  terminals: Schema.Array(ShownTerminal),
})
/** Every account's plan usage, whole each time it changes. */
const PlanUsageEvent = Schema.Struct({ _tag: Schema.Literal('PlanUsage'), usage: PlanUsage })
/**
 * This computer's Althar account changed: who is signed in, or why they aren't. Nothing of it, as every client hears
 * the feed: the person's own window reads it again (`GetCloudAccount`).
 */
const CloudAccountEvent = Schema.Struct({ _tag: Schema.Literal('CloudAccount') })
/** The tasks a coordinator thread is drafting now, as far as written, whole each time they change. */
const DraftingEvent = Schema.Struct({ _tag: Schema.Literal('Drafting'), threadId: Schema.String, drafts: Schema.Array(Draft) })
/** A command's output as far as it has come, while it runs: its last lines, whole each time, and how many came before them. */
const OutputEvent = Schema.Struct({
  _tag: Schema.Literal('Output'),
  threadId: Schema.String,
  itemId: Schema.String,
  text: Schema.String,
  dropped: Schema.Number,
})

/**
 * What happens now, on a lane apart from the logs (shape plan, 1.3): an agent's streaming, how full its context is, what
 * runs, what is being drafted, and who is looking. None of it is in a log, so none has a place: a client that drops
 * loses only the moment. A watch that begins is told at once what is being drafted and who is looking; the rest it
 * hears as it next changes, and what it shows meanwhile it reads (an agent's message, as the store has it so far).
 * `WatchLive` sends this alone, so the logs' batches and it never wait on each other; `Watch` and `WatchFrom` send it
 * too unless told not to (`live`). A connection hears it of the projects it sees, and never its own presence.
 */
export const LiveLaneEvent = Schema.Union([
  StreamingEvent,
  ContextEvent,
  CommandsEvent,
  BackgroundEvent,
  LaunchesEvent,
  TerminalsEvent,
  PlanUsageEvent,
  CloudAccountEvent,
  DraftingEvent,
  OutputEvent,
  PresenceEvent,
])
export type LiveLaneEvent = typeof LiveLaneEvent.Type

/**
 * What changes, as it happens. `Changed` says a record changed, from one of the workspace's logs, with its place there and,
 * when it belongs to one, its thread: a client reads again what shows it, and keeps the place as the log's position.
 * `SnapshotRequired` says a log can't be gone on with from where the client stood in it. Beside them, unless told not to,
 * the live lane (`LiveLaneEvent`), which is in no log, so has no place.
 */
export const WatchEvent = Schema.Union([
  ChangedEvent,
  StreamingEvent,
  SnapshotRequiredEvent,
  ContextEvent,
  CommandsEvent,
  BackgroundEvent,
  LaunchesEvent,
  TerminalsEvent,
  PlanUsageEvent,
  CloudAccountEvent,
  DraftingEvent,
  OutputEvent,
  PresenceEvent,
])
export type WatchEvent = typeof WatchEvent.Type

/**
 * An event of a watch as a client hears it: one of a type a newer workspace sends
 * and this client doesn't know is `Unknown`, which it passes over. A runtime
 * sends a `WatchEvent`, never `Unknown`.
 */
export const HeardEvent = OpenUnion('_tag', WatchEvent.members, 'Unknown')
export type HeardEvent = typeof HeardEvent.Type

/** Whether a client knows the event it heard. */
export const isKnownEvent = (event: HeardEvent): event is WatchEvent => event._tag !== 'Unknown'

/** An event of the live lane as a client hears it (`WatchLive`): one of a type it doesn't know is `Unknown`, passed over. */
export const HeardLiveLaneEvent = OpenUnion('_tag', LiveLaneEvent.members, 'Unknown')
export type HeardLiveLaneEvent = typeof HeardLiveLaneEvent.Type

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
  /** Swap (Windows' page files) in use and all of it; absent where the computer has none or doesn't say, and from an older workspace. */
  swap: Schema.optionalKey(Schema.Struct({ used: Bytes, total: Bytes })),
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

/**
 * The workspace as a whole: its status, the change feed (Watch, WatchFrom), the home screen, and this computer.
 * Machine, load, places and missed reports; leaving the home screen.
 */
export const WorkspaceApi = RpcGroup.make(
  /**
   * Every log the connection may see, from where the client stands in each (`positions`, a place a log, as a read it
   * watches from or `GetConnectionInfo` says them): what it missed of each, in order, then what changes as it happens.
   * A log that begins while it watches, a project made meanwhile, comes from its start: the client learns of it there.
   * One it holds no place in that has changes already is read again from where it stands (`SnapshotRequired`,
   * `unheld`), whenever it began; so is a log its place can't go on from, and the others go on as they were. Refused
   * whole, as `SnapshotRequired` (`elsewhere`), for places of another workspace. With `deltas`, as `Watch`. With `objects`,
   * each change comes with what it moved of the kinds asked for (`Changed`'s `objects`), as `Watch`. With `live: false`,
   * as `Watch`.
   */
  stream(
    'WatchFrom',
    {
      positions: FeedPositions,
      deltas: Schema.optional(Schema.Boolean),
      objects: Schema.optional(ObjectsWanted),
      live: Schema.optional(Schema.Boolean),
    },
    HeardEvent,
    { socket: true },
  ),
  /** The runtime's version and the agents on this machine. Sign-in is checked at most once a minute, unless `recheck`. */
  call('Status', { recheck: Schema.optional(Schema.Boolean) }, Status, { socket: true }),
  /** What the workspace's computer is: its system, cores, memory, room and git. */
  call('GetMachine', {}, Machine, { socket: true }),
  /** The workspace, across every project; what the loop did, from `since` where the window says, else from when the person last left the home. */
  call('GetHome', { since: Schema.optional(Schema.String), cached: Schema.optional(Schema.Boolean) }, HomeSnapshot, {
    socket: true,
    lane: 'background',
  }),
  /** The person left the home: what the loop does from now on is new to them. */
  command('LeftHome', {}, Schema.Void, { socket: true }),
  /** How hard this computer works now, and Althar's work's part, for the window's bar while it shows it. */
  call('GetLoad', {}, Load, { socket: true }),
  /** The agents this computer runs at once as they stand: at work, the number, fewer for now and why, what waits. */
  call('GetPlaces', {}, Places, { socket: true }),
  /** Each model that ended steps without its report in the last week, once reminded, with how often. */
  call('GetMissedReports', {}, Schema.Array(MissedReports), { socket: true }),
  /**
   * What changes from now, on every log, for a client that holds no places: one that resumes watches from them
   * (`WatchFrom`). With `deltas`, an agent's message as it streams comes as what was added since this watch last sent
   * it (`Streaming`'s `offset`), not whole each time. With `objects`, each change comes with what it moved of the kinds
   * asked for, and of a thread's items those of the threads named, which a client puts in what it holds rather than read
   * again; a kind it doesn't know is passed over. A client that asks for none is sent none. Each sends what happens now
   * beside the changes (the live lane), unless `live: false`, for a client that hears it apart (`WatchLive`).
   */
  stream(
    'Watch',
    { deltas: Schema.optional(Schema.Boolean), objects: Schema.optional(ObjectsWanted), live: Schema.optional(Schema.Boolean) },
    HeardEvent,
    { socket: true },
  ),
  /**
   * What happens now, alone (the live lane, shape plan 1.3): an agent's streaming, what runs, what is being drafted, and
   * who else is looking, from the moment it is asked: what is being drafted and who is looking told at once, the rest as
   * it next changes. Never logged, and apart from the logs' watch, so neither waits on the other. Dropped, the next is
   * told the same again, as each is then. With `deltas`, as `Watch`.
   */
  stream('WatchLive', { deltas: Schema.optional(Schema.Boolean) }, HeardLiveLaneEvent, { socket: true }),
  /**
   * Where this connection's person is looking now: a thread (a task's, or a project's conversation), a project, or, with
   * neither, the workspace. Heard by the workspace's other connections that watch what happens now and see the place (`Presence`),
   * and never logged. A place gone, archived or another person's conversation is refused (`NotFound`).
   * It lasts `PRESENCE_LASTS` unless said again, and goes with the connection. A call, not a command: a command's receipt
   * is kept in the store, and nothing of this is.
   */
  call('SayPresence', { projectId: Schema.optional(Schema.String), threadId: Schema.optional(Schema.String) }, Schema.Void, {
    socket: true,
  }),
).middleware(ClientAuthority)
