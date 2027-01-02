import { execFile } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { homedir, tmpdir } from 'node:os'
import { delimiter, join } from 'node:path'

import { available, type Fetch, type Product, type ProductInfo } from '@althar/connectors'
import {
  adapterNode,
  agents,
  type AgentDefinition,
  inFlatpakSandbox,
  type SessionOptions,
  nativeAgent,
  type NativeProvider,
  type Transport,
} from '@althar/provider-adapters'
import { Context, type Duration, Effect, Layer } from 'effect'
import { SecureRandom } from 'effect/crypto'

import type { Machine } from '../../kit/machine/atOnce'
import type { PortLook } from '../../kit/machine/ports'
import type { PressureReading } from '../../kit/machine/resourcePressure'
import { CliUnanswered, UnknownAgent } from '../../kit/errors/errors'
import type { OnDevice } from '../../agents/installs/installs'
import type { LoadOptions } from '../../read/usage/machineLoad'
import type { PlanUsageOptions } from '../../agents/accounts/planUsage'
import type { ModelFactsOptions } from '../../agents/models/modelFacts'
import type { PageAnswer, PageCall } from '../../kit/bridges/pageBridge'
import type { ComputerAnswer, ComputerCall, ComputerOwner } from '../../kit/bridges/computerBridge'
import type { SkillsConfig } from '../../agents/tools/skills'
import type { Converse } from '../../agents/tools/setupHealth'
import type { WorkerExecutionPlatform } from '../plans/workerExecution'
import type { WorkerWait } from '../plans/workerWait'

/** A screenshot an agent asks for: the page, the viewport it is drawn at, and what of it, all of it or one element. */
export interface Shot {
  readonly url: string
  readonly width: number
  readonly height: number
  /** The whole page, as tall as it is, not only what the viewport shows. */
  readonly fullPage: boolean
  /** A CSS selector: only the first element it finds. */
  readonly selector: string | null
  /** The origins of Althar's runs the shot is about; screenshots may be of any HTTP page (ADR-097). */
  readonly origins: ReadonlyArray<string>
  /**
   * A canvas's page (canvas_look): drawn under the canvas view's guard, so none of its requests or navigations reaches one
   * of Althar's own listeners on this computer (ADR-104).
   */
  readonly canvas?: boolean
  /** The largest the picture may be, scaled down to it whole where the page drawn is larger: the layout stays the page's own size. */
  readonly fit?: { readonly width: number; readonly height: number }
}

/** A screenshot taken: a PNG at 1×, as base64, its size, and the page's title. */
export interface Screenshot {
  readonly png: string
  readonly width: number
  readonly height: number
  readonly title: string
}

/**
 * What only the host can do, which the runtime asks of it: its workers, a terminal, the person's browser and editors,
 * and what the desktop app's main process draws and drives with Chromium.
 */
export interface HostConfig {
  readonly workers?: WorkerExecutionPlatform
  /** Opens a line in a terminal for the person to run, such as an agent's own sign-in; whether it could. Without it, the person runs it. */
  readonly openTerminal?: (line: string) => Effect.Effect<boolean>
  /** Opens a page in the person's browser, for an agent's sign-in that doesn't itself; whether it could. Without it, the window offers the link. */
  readonly openUrl?: (url: string) => Effect.Effect<boolean>
  /** The editors on this device a task's files open in, and opening one on a folder, at a file and line where it can; without it, none. */
  readonly editors?: {
    readonly list: () => ReadonlyArray<{ readonly id: string; readonly name: string }>
    readonly open: (editor: string, folder: string, file: string | null, line: number | null) => Effect.Effect<boolean>
  }
  /**
   * Takes a screenshot, headless, where something can draw a page: the
   * desktop app's main process, with Chromium. It fails with why, in words
   * for the agent. Without it, the screenshot tool says this Althar can't.
   */
  readonly screenshot?: (shot: Shot) => Effect.Effect<Screenshot, string>
  /** Althar's tokens as a canvas reads them at `.althar/tokens.css`, for canvas_look to serve beside its files; without them it serves none. */
  readonly canvasTokens?: string
  /**
   * Carries what a lead or the coordinator asks of the page beside its conversation to where the page is: the desktop app's main
   * process, with Chromium (ADR-100). `owner` is the session's own task or project, never the agent's say. It answers in words
   * for the agent, a picture beside them for a screenshot, or fails with why it can't (no window, no page, a guard refusing).
   * Without it, the page tools say this Althar can't drive pages.
   */
  readonly page?: (owner: string, call: PageCall) => Effect.Effect<PageAnswer, string>
  readonly computer?: (owner: ComputerOwner, call: ComputerCall) => Effect.Effect<ComputerAnswer, string>
  readonly computerEnded?: (owner: ComputerOwner) => void
  /**
   * This computer is the person's own, theirs alone, so its home keeps a place for their chats with no project, which work
   * on it as the person can: what the person calls it (`workflow/tasks/computerChats.ts`). Absent on a shared or cloud workspace.
   */
  readonly ownComputer?: { readonly name: string }
}

/**
 * This launch and its store: what Althar is and this device is called, and where the artifact store keeps its bytes
 * (the store's layer).
 */
export interface StoreConfig {
  readonly appVersion: string
  /**
   * A release, as a packaged app says it is: a move its lifecycle forbids is logged and made, never refused, whatever
   * the environment says (store/records/records.ts, `RefuseForbidden`). Left out, as by the tests, their setup says.
   */
  readonly release?: boolean
  /**
   * The process of the harness that runs this runtime beside another on the same ids (packages/runtime-conformance): what
   * runs under it is the other's, or its own, and never stopped by its mark (workflow/tasks/leftBehind.ts). Never in a
   * packaged app.
   */
  readonly harness?: number
  /** What this device is called, when the profile is new. */
  readonly deviceName: string
  /**
   * Where the artifact store keeps its bytes (`store/artifacts/artifacts.ts`): pictures
   * agents hand back and what commands print, `<root>/<digest>`. Without it,
   * nothing is kept, and the thread says so.
   */
  readonly artifactsRoot?: string
}

/** Projects and tasks, their folders and setups, and other tools' work (the folder's area). */
export interface WorkspaceConfig {
  /** Where task worktrees go: `<root>/<project>/<task>/<repository>` (ADR-006). */
  readonly worktreeRoot: string
  /** The profile and the logs, which About › Storage measures beside the worktrees; without them it says it can't. */
  readonly storage?: { readonly profile: string; readonly logs: string }
  /**
   * Where other tools keep their work (`workflow/tasks/elsewhere.ts`): the person's home and the variables the tools read, such as
   * `CODEX_HOME`. Without it, the person's own, as this process has them.
   */
  readonly elsewhere?: { readonly home: string; readonly env: Readonly<Record<string, string | undefined>> }
  /** How a task's worktree is set up before its lead starts (`workspace/launches/setups.ts`). */
  readonly setups?: SetupOptions
  /** How often what waits for a checkout is looked at again, and settled tasks' checkouts given back (`workspace/worktrees/local.ts`, ADR-091). */
  readonly local?: { readonly every?: Duration.Duration }
}

/**
 * The agents: their accounts' workspaces, those Althar downloads, where they run, their skills and settings, their models,
 * usage and stderr (the agents' area).
 */
export interface AgentsConfig {
  /** Where the workspaces of accounts Althar makes go (ADR-012): `<root>/<account>`. Without it, it makes none. */
  readonly accountsRoot?: string
  /** Where agents Althar downloads at the person's asking are kept (`agents/installs/installs.ts`): `<root>/<agent>`. Without it, it downloads none. */
  readonly agentsRoot?: string
  /**
   * The device outside a sandbox that cannot see it (a Flatpak's host): the
   * person's own commands are found and run out there (`agents/installs/installs.ts`).
   * Without it, everything is looked for and run here, as always.
   */
  readonly onDevice?: OnDevice
  /**
   * Where the models probe may start an agent whose copy lives outside the
   * sandbox (a Flatpak): a folder the device sees at the same path too.
   * Without it, the system's temporary folder (`agents/models/models.ts`).
   */
  readonly probeRoot?: string
  /**
   * How long after an agent couldn't say its models (it wasn't signed in yet, or didn't start in time) the next read of
   * them asks it again: a minute unless a test says otherwise (`agents/models/models.ts`). An agent found signed in is asked again at once.
   */
  readonly modelsAgain?: Duration.Duration
  /**
   * The shared skills store and the local catalog that seeds it. A task's lead, on any agent whose registry entry
   * says how (`skills`), is given the active skills for its session alone. Without it, no run has Althar-selected skills. This is one switch for the whole
   * runtime: there are no per-project bindings or selection yet, so every project's lead gets the same active set.
   * The per-project `repositoryFiles` rules only govern what reaches a repository, not what a run is given.
   */
  readonly skills?: SkillsConfig
  /**
   * The person's own agents' settings (ADR-097): the workspace their MCP servers
   * and skills are read from, which load in every role, and which sync keeps
   * the same; and Althar's folder for sync's record and the copies of the
   * files it changed. Without it, none is read or written: a test's runtime
   * never touches the workspace it runs in.
   */
  readonly agentConfigs?: {
    readonly homeDir: string
    readonly folder: string
    /** The environment that says where each agent keeps its settings (CODEX_HOME, XDG_CONFIG_HOME): Althar's own without it. */
    readonly env?: Readonly<Record<string, string | undefined>>
    /** Runs one of the person's agents' own commands, as sync writes through them; the agents' own on this computer without it. */
    readonly run?: (command: string, args: ReadonlyArray<string>) => Promise<{ readonly code: number; readonly output: string }>
    /** Talks to one of their agents' own commands, as a setup check asks what it loads (`setupHealth.ts`); the agents' own without it. */
    readonly converse?: Converse
  }
  /** Where what is known of models comes from (`agents/models/modelFacts.ts`); without it, nothing is fetched and nothing is known. */
  readonly modelFacts?: ModelFactsOptions
  /** How plan usage is read from each agent, and how often on its own (`agents/accounts/planUsage.ts`). */
  readonly usage?: PlanUsageOptions
  /**
   * What each agent's process writes to stderr, as it comes, by agent and pid: the app keeps it in its log of agents. Without it,
   * only the last few kilobytes are kept, for the error when an agent stops.
   */
  readonly agentStderr?: AgentStderr
}

/**
 * Code hosts and trackers: Althar's own apps there, how they are called, and how it tells whether a service answers
 * (the connections' area).
 */
export interface ConnectionsConfig {
  /** The public ids of Althar's apps registered with code hosts and trackers, for their browser sign-in. */
  readonly clientIds?: Partial<Record<Product, string>>
  /**
   * Whether a browser sign-in can come back to this computer's loopback address, as Linear's does: not on a workspace, where
   * the person's browser is on another computer. Where it can't, only sign-ins by a code typed in any browser are offered,
   * GitHub's and GitLab's.
   */
  readonly loopbackSignIn?: boolean
  /** Althar's public OAuth app ID for native Copilot; without it, no sign-in for it is offered: the GitHub App's tokens aren't ones it takes. */
  readonly copilotClientId?: string
  readonly copilotEnterpriseClientIds?: Readonly<Record<string, string>>
  /** Althar's GitHub App, by its slug, for where it is installed on an owner. */
  readonly githubApp?: string
  /**
   * How code hosts and trackers are called. The app gives its own network,
   * which trusts the certificates and proxies the Mac does, as a company's
   * own server needs; Node's `fetch` trusts only its bundled roots.
   */
  readonly fetch?: Fetch
  /** How Althar tells whether an agent's service answers, and how long a step waits before it tries one that failed again (`connections/connectivity.ts`). */
  readonly connectivity?: ConnectivityOptions
  /** Althar Cloud, where this computer signs in to the person's Althar account (`connections/cloudAccount.ts`): its origin. Without it, https://althar.ai. */
  readonly cloudOrigin?: string
  /**
   * Whether the person's Althar account is on as the runtime starts: a feature flag, off until accounts ship, which only a
   * development build of the desktop turns on. Off, nothing reaches Althar Cloud (no sign-in, no account read, no session
   * renewed or ended) and a session kept from before stays as it is (`connections/cloudAccount.ts`). The host switches it
   * while the runtime runs (`Host.accounts`).
   */
  readonly accounts?: boolean
}

/** The rules and what they keep for the person (the policy's area). */
export interface PolicyConfig {
  /** Maximum time for the coordinator to judge a permission, including startup: one minute by default. */
  readonly permissionJudgeTimeout?: Duration.Duration
}

/**
 * An agent's session on a thread: starting and stopping it, its stalls and idle times, and the time it is told (the
 * sessions' layer).
 */
export interface SessionsConfig {
  /** How often a start looks again for the program Althar brings for its agent, and for how long, while it isn't there yet. */
  readonly programWait?: { readonly every: Duration.Duration; readonly within: Duration.Duration }
  /**
   * How often a start asks its agent again for a model it listed lately and doesn't list now, and for how long, before the
   * step goes to the same model on another agent: every 30 seconds for 6 minutes unless a test says otherwise.
   */
  readonly modelWait?: { readonly every: Duration.Duration; readonly within: Duration.Duration }
  /**
   * How a lead's start waits for its worker while another run holds it (store/plans/workerWait.ts), unless a test says
   * otherwise: what it doesn't say, as it is.
   */
  readonly workerWait?: Partial<WorkerWait>
  /** How long stopping an agent waits for it to end its turn before it stops its process: 10 seconds unless a test says otherwise. */
  readonly stopGrace?: Duration.Duration
  /** When a turn counts as stalled, and how much work goes on before the person is asked (`sessions/stalls/stalls.ts`). */
  readonly stalls?: StallOptions
  /** When a lead that ended its turn counts as done, and how long a round waits for one that isn't (`workspace/launches/leftRunning.ts`, `workflow/conflicts/conflicts.ts`). */
  readonly idle?: IdleOptions
  /** The zone the computer is in now, as a lead and the coordinator are told the person's local time in (`kit/time/localTime.ts`): its clock's. */
  readonly zone?: () => string
  /** Told each look for where something an agent left running answers from its port (`kit/machine/ports.ts`), as a test is, to say what it saw. */
  readonly serving?: (look: PortLook) => void
}

/**
 * A task's work as it goes: plans, its change on the code host and its checks, the merge line, folders and what was
 * left running, the places among the agents at work, and automations (the workflow's layer).
 */
export interface WorkflowConfig {
  /** How long a proposed plan waits before it starts on its own: 25 seconds unless a test says otherwise. */
  readonly countdown?: Duration.Duration
  /**
   * How long a task the coordinator drafted, with no plan yet, stays off the board before it is the person's: five
   * minutes unless a test says otherwise. Its turn ending without a plan brings it to the person sooner.
   */
  readonly drafting?: Duration.Duration
  /** How often a task's pull requests are asked for news while it listens: 30 seconds unless a test says otherwise. */
  readonly listenEvery?: Duration.Duration
  /** How often durable external waits read their code hosts; 30 seconds by default. Time waits wake at their time. */
  readonly externalWaitEvery?: Duration.Duration
  /** How often the merge line is swept, and whether at all (not with an infinite one): 30 seconds unless a test says otherwise (coordinator/mergeLine.ts). */
  readonly mergeLineEvery?: Duration.Duration
  /**
   * How long after a change's work comes back its pull request may show no checks before Althar takes it to have none: a
   * host registers its checks a few seconds after a push. A minute unless a test says otherwise (ADR-040).
   */
  readonly checksAppear?: Duration.Duration
  /**
   * How long the look at a pull request that heard its checks fail has to tell its lead before the card says nobody is on
   * them: a minute unless a test says otherwise.
   */
  readonly checksTold?: Duration.Duration
  /** How long a change's checks may run, while Althar sees them through, before the change is the person's: 45 minutes unless a test says (ADR-041). */
  readonly checksStuck?: Duration.Duration
  /**
   * How long a change's lead holds back from its failed checks while another agent is at work on its pull request: 20
   * minutes unless a test says otherwise (DEV-206).
   */
  readonly othersWait?: Duration.Duration
  /**
   * How long a publish step that failed for a reason that may pass (the code host's 5xx, a rate limit, a timeout, a dropped
   * connection) waits before Althar tries it once more by itself: 30 seconds unless a test says otherwise (DEV-173).
   */
  readonly publishAgain?: Duration.Duration
  /**
   * How long a task its last agent left, with nothing that says why, or whose lead's commits go up as its turn ended, is
   * under way rather than the person's: 30 seconds unless a test says otherwise (DEV-173).
   */
  readonly betweenAgents?: Duration.Duration
  /** When finished tasks' folders are first swept after Althar starts, and how often after: 2 minutes and an hour unless a test says otherwise (ADR-056). */
  readonly foldersFirst?: Duration.Duration
  readonly foldersEvery?: Duration.Duration
  /**
   * When Althar first looks for what settled tasks left running after it starts, and how often after: 20 seconds and 5
   * minutes unless a test says otherwise (workflow/tasks/leftBehind.ts).
   */
  readonly leftFirst?: Duration.Duration
  readonly leftEvery?: Duration.Duration
  /** How full the disk a folder is on is read, in bytes: the system's own figures unless a test says, so none depends on the Mac it runs on. */
  readonly disk?: (path: string) => Effect.Effect<{ readonly total: number; readonly free: number; readonly used: number } | null>
  /**
   * How much is free, in bytes, on the disk a new task's folder goes on, asked before it is made
   * (workspace/worktrees/room.ts): the system's own figure unless a test says; null where unreadable.
   */
  readonly room?: (path: string) => Effect.Effect<number | null>
  /** How often what the store had no room for is tried again (store/instance/reserve.ts): every second unless a test says. */
  readonly reserve?: { readonly every?: Duration.Duration }
  /** Which device a path is on, so a clean-up for one disk takes only folders on it: the system's own unless a test says; null where unreadable. */
  readonly device?: (path: string) => Effect.Effect<number | null>
  /** How many tasks are at work at once here, and how what waits for a place is looked at (`workflow/busy/busy.ts`). */
  readonly busy?: BusyOptions
  /** When automations run, and the clock and zone they are read by (`workflow/tasks/automations.ts`). */
  readonly automations?: AutomationOptions
}

/** What screens show: how long cards are kept, and how this computer's load is read (the read layer). */
export interface ReadConfig {
  /**
   * How long a board's card is kept between reads at most, until its task moves (read/queries/queries.ts): ten seconds unless a test
   * says otherwise. Zero keeps none, as for a test that writes the store by hand, which no change says.
   */
  readonly keptFor?: Duration.Duration
  /** How this computer's load is read, and how often at most (`read/usage/machineLoad.ts`). */
  readonly load?: LoadOptions
  /**
   * How often the search index looks for what changed, once it has caught up (`read/finder/finderIndex.ts`): every 300
   * milliseconds unless a test says otherwise.
   */
  readonly finderEvery?: Duration.Duration
}

/**
 * What the runtime is given, by the area that reads it: what only the host can do, this launch and its store, the
 * folder, the agents, connections, rules, sessions and workflow, and what screens show. A host gives it whole, as one
 * object, and every module reads it whole (`RuntimeConfig`); the areas say whose each option is.
 */
export interface RuntimeOptions
  extends
    HostConfig,
    StoreConfig,
    WorkspaceConfig,
    AgentsConfig,
    ConnectionsConfig,
    PolicyConfig,
    SessionsConfig,
    WorkflowConfig,
    ReadConfig {}

/** Each is the default unless a test says otherwise. */
export interface AutomationOptions {
  /** The zone the computer is in now: its clock's. */
  readonly zone?: () => string
  /** How often the clock is looked at, besides whenever an automation changes: every 30 seconds. */
  readonly tick?: Duration.Duration
  /** How long a run the computer slept through, or Althar was closed for, waits after waking or launching: two minutes. */
  readonly settle?: Duration.Duration
  /** Whether each automation starts its few minutes after its time: yes. */
  readonly stagger?: boolean
  /** Pull requests a review automation lists at a time, reading back from the latest: 100, as many as GitHub gives at once. */
  readonly listed?: number
  /** How often an automation that runs as pull requests come in looks for new ones: every five minutes. */
  readonly listen?: Duration.Duration
}

/** Each is the default unless a test says otherwise. */
export interface ConnectivityOptions {
  /** Whether a service answers at its address: whether a light request there gets any answer within five seconds. */
  readonly answers?: (url: string) => Effect.Effect<boolean>
  /** How long a step waits before each try again at a service that keeps failing while the computer is online: 15 s, 1 min, 4 min. */
  readonly pauses?: ReadonlyArray<Duration.Duration>
  /** How often a step waiting for the connection asks again whether its service answers, while the computer says it is online: 30 s. */
  readonly every?: Duration.Duration
}

/** Each is the default unless a test says otherwise. */
export interface IdleOptions {
  /** How long to let a full session's prompt cache cool before compacting: one hour. */
  readonly compaction?: Duration.Duration
  /** How long an idle coordinator keeps its provider session: 30 minutes. */
  readonly coordinator?: Duration.Duration
  /** Holds retirement, an idle coordinator's or a finished lead's let go for its worker, just before provider shutdown in a race test. */
  readonly beforeCoordinatorStop?: (threadId: string) => Effect.Effect<void>
  /** How long an agent must say nothing outside a turn, once what it left running ended, to be taken as done: 30 seconds. */
  readonly quiet?: Duration.Duration
  /** How long a round waits for a lead that is still at work before it judges the branch as it is: 45 minutes. */
  readonly within?: Duration.Duration
  /** How long an agent is given to wake once what it left running ended, before it speaks: five minutes. */
  readonly wake?: Duration.Duration
  /** How long after its turn ends a lead is given to report what it left running: two seconds. */
  readonly reports?: Duration.Duration
  /** How long after its turn ends what an agent says is still that turn's, not work outside it: a second. */
  readonly trails?: Duration.Duration
  /** How long a step's agent whose turn ended having done nothing at all is given before it is told to carry on: a minute. */
  readonly blank?: Duration.Duration
}

export interface BusyOptions {
  /** Automatic pressure-aware admission; false for a test that is not about this host's load. */
  readonly pressure?:
    | false
    | {
        readonly read?: Effect.Effect<PressureReading, unknown>
        readonly every?: Duration.Duration
      }
  /** The machine the default is worked out from: this one, as Node says it, unless a test says. */
  readonly machine?: Machine
  /** How often what waits is looked at, besides whenever an agent's turn or session ends: every 5 seconds. */
  readonly every?: Duration.Duration
  /** How often the CPU of what agents left running is read, while any is: every 2 seconds. */
  readonly sample?: Duration.Duration
  /** How long what an agent left running must stay below real CPU before it stops taking a place: 30 seconds. */
  readonly quiet?: Duration.Duration
  /** How many automations' tasks may be at work at once: one. */
  readonly automations?: number
  /** How many places beyond the number tasks planned small may take (workflow/busy/quickLane.ts): one; none turns the quick lane off. */
  readonly quick?: number
  /**
   * The CPU time of each process in the tree of each of these agents (the agent's process and everything it started), by
   * process and in milliseconds, by thread; null where it can't be said, as for an agent that is no process of its own:
   * read with `ps` from the agent's process, once a sample.
   */
  readonly cpuOf?: (
    agents: ReadonlyArray<{ readonly threadId: string; readonly pid: number | null }>,
  ) => Effect.Effect<ReadonlyMap<string, ReadonlyMap<number, number> | null>>
  /**
   * Holds a task's lead's start, under its thread's lock, just after its worker was looked at, in a race test: let start
   * there (`admitted`) before it goes on, or not, before it keeps what it was asked for.
   */
  readonly gated?: (taskId: string, admitted: boolean) => Effect.Effect<void>
  /**
   * Holds a turn let in, under the queue's lock, just after it was found room and before it holds it, in a race test: what
   * else asks for the same room meanwhile must wait for it.
   */
  readonly letIn?: (taskId: string) => Effect.Effect<void>
  /**
   * Holds the start of a step that waited, after the queue chose its room and outside its lock, before the step takes it,
   * in a race test: what changes where it runs meanwhile decides whether it does.
   */
  readonly starting?: (taskId: string) => Effect.Effect<void>
}

export interface SetupOptions {
  /** How long a setup may run before it is stopped and counts as failed: ten minutes unless a test says otherwise. */
  readonly within?: Duration.Duration
  /** How long a task's folder's teardown may run before it is stopped and the folder goes all the same (`teardowns.ts`): two minutes unless a test says otherwise. */
  readonly teardownWithin?: Duration.Duration
  /** The shell it runs in, as a login shell: the person's own (`SHELL`) unless a test says otherwise. */
  readonly shell?: string
}

/** Called with what an agent's process writes to stderr; and once more, with nothing, as its stderr ends (`ended`). */
export type AgentStderr = (agentId: string, chunk: string, pid: number, ended?: boolean) => void

/** Each is the default unless a test says otherwise. */
export interface StallOptions {
  /** How often running turns are looked at: 30 seconds. */
  readonly every?: Duration.Duration
  /** How long a turn may show no sign of life before it counts as stalled: 10 minutes. */
  readonly quiet?: Duration.Duration
  /** The same while one of the agent's tools is running, such as a command: 20 minutes. */
  readonly quietInTool?: Duration.Duration
  /** How long an agent has to end a turn it was asked to stop, before it is started afresh: a minute. */
  readonly cancelGrace?: Duration.Duration
  /** How late a look at the turns may come before it means the machine slept: a minute past when it was due. */
  readonly asleepAfter?: Duration.Duration
  /** How long the agents may work on a thread since the person last said anything there: 6 hours. */
  readonly work?: Duration.Duration
  /** How many turns they may take in that time: 40. */
  readonly turns?: number
  /** The CPU time each process and everything it started have used, in milliseconds, or null once it's gone: read with `ps`, once a look. */
  readonly cpuOf?: (pids: ReadonlyArray<number>) => Effect.Effect<ReadonlyMap<number, number | null>>
}

export class RuntimeConfig extends Context.Service<RuntimeConfig, RuntimeOptions>()('@althar/runtime/RuntimeConfig') {}

/** An agent the runtime can start: its registry entry, and how to reach it from a working directory. */
export interface AgentEntry {
  readonly definition: AgentDefinition
  /**
   * How to reach it from a working directory, with an account's home in its
   * environment (ADR-012); `untrusted`, as the lead of a review of someone
   * else's pull request, with what keeps that repository's config from running;
   * `skills`, with the run's skills folder where the agent finds it in its environment.
   */
  readonly transport: (cwd: string, env?: Readonly<Record<string, string>>, options?: SessionOptions) => Transport
}

/**
 * The agents the runtime starts. In the app they are the registry's, each run
 * as a process; tests put the fake agent here.
 */
export class Agents extends Context.Service<
  Agents,
  {
    /** Every agent the runtime can start. */
    readonly list: ReadonlyArray<AgentEntry>
    get(agentId: string): Effect.Effect<AgentEntry, UnknownAgent>
    readonly register?: (entry: AgentEntry) => void
    readonly remove?: (agentId: string) => void
  }
>()('@althar/runtime/Agents') {
  /** Agents from a list of entries. */
  static readonly from = (entries: ReadonlyArray<AgentEntry>) => {
    const current = new Map(entries.map((entry) => [entry.definition.id as string, entry]))
    return Agents.of({
      get list() {
        return [...current.values()]
      },
      register: (entry) => {
        current.set(entry.definition.id, entry)
      },
      remove: (agentId) => {
        current.delete(agentId)
      },
      get: (agentId) => {
        const entry = current.get(agentId)
        return entry === undefined ? Effect.fail(new UnknownAgent({ agentId })) : Effect.succeed(entry)
      },
    })
  }

  /**
   * The registry's agents, each as `located` points its commands: at the person's own, or the copy Althar downloaded. What each
   * process writes to stderr goes to `stderr`, where it is given.
   */
  static readonly fromRegistry = (
    located: (definition: AgentDefinition) => AgentDefinition = (definition) => definition,
    stderr?: AgentStderr,
    nativeCopilot?: (accountId: string) => NativeProvider,
    definitions: ReadonlyArray<AgentDefinition> = Object.values(agents),
  ) => {
    let signedOut: string | undefined
    return Agents.from(
      definitions.map(located).map((definition) => ({
        definition,
        transport: (cwd: string, env: Readonly<Record<string, string>> = {}, options: SessionOptions = {}) => {
          if (options.untrusted === true) signedOut ??= mkdtempSync(join(tmpdir(), 'althar-no-sign-in-'))
          if (definition.native !== undefined) {
            const provider = nativeCopilot?.(env.ALTHAR_COPILOT_ACCOUNT ?? '') ?? {
              models: async () => {
                throw new Error('GitHub Copilot authentication required. Sign in through Althar.')
              },
              complete: async () => {
                throw new Error('GitHub Copilot authentication required. Sign in through Althar.')
              },
            }
            return {
              _tag: 'InProcess' as const,
              agent: nativeAgent(provider, {
                env: {
                  ...agentGit,
                  ...(signedOut !== undefined && options.untrusted === true ? { ...withoutSignIns(signedOut), ...readingUntrusted } : {}),
                  ...env,
                },
                ...(options.skills === undefined ? {} : { skills: options.skills }),
                ...(options.untrusted === undefined ? {} : { untrusted: options.untrusted }),
                ...(options.offline === undefined ? {} : { offline: options.offline }),
                ...(options.nativeProcesses === undefined ? {} : { processes: options.nativeProcesses }),
              }),
            }
          }
          const spec = definition.launch(adapterNode())
          const own =
            definition.withoutOwnTools?.({
              env: { ...process.env, ...env },
              homeDir: homedir(),
              cwd,
              inSandbox: inFlatpakSandbox(spec),
            }) ?? {}
          const held = options.untrusted === true ? { ...readingUntrusted, ...definition.reviewing?.env?.({ ...spec.env, ...own }) } : {}
          // The run's skills, where the agent finds them through its environment: what it would have, with the folder added.
          const via = definition.skills?.via
          const skills =
            options.skills !== undefined && via?.kind === 'env' ? via.env(options.skills, { ...spec.env, ...own, ...held }) : {}
          return {
            _tag: 'Process' as const,
            spec: {
              ...spec,
              env: {
                ...spec.env,
                ...agentGit,
                ...(signedOut !== undefined && options.untrusted === true ? withoutSignIns(signedOut) : {}),
                ...own,
                ...held,
                ...skills,
                ...definition.sessionEnv?.({ ...spec.env, ...own, ...held, ...skills }, options),
                ...env,
              },
            },
            cwd,
            ...(stderr === undefined
              ? {}
              : { stderr: (chunk: string, pid: number, ended?: boolean) => stderr(definition.id, chunk, pid, ended) }),
          }
        },
      })),
    )
  }
}

/** How many ordinary git config entries precede the lead's guard. */
export const SIGNED_OUT_GIT_CONFIG = 1

/** Keep branch creation within the worktree without resetting the person's credential helpers (ADR-097). */
export const agentGit: Readonly<Record<string, string>> = {
  GIT_CONFIG_COUNT: String(SIGNED_OUT_GIT_CONFIG),
  GIT_CONFIG_KEY_0: 'branch.autoSetupMerge',
  GIT_CONFIG_VALUE_0: 'false',
  GIT_TERMINAL_PROMPT: '0',
}

/** What signs the person in to a code host in Althar's own environment, which every other agent is given: a token, or a way to one. */
const SIGN_INS = [
  'GH_TOKEN',
  'GH_ENTERPRISE_TOKEN',
  'GITHUB_TOKEN',
  'GITHUB_ENTERPRISE_TOKEN',
  'GLAB_TOKEN',
  'GITLAB_TOKEN',
  'GITLAB_ACCESS_TOKEN',
  'SSH_AUTH_SOCK',
  'SSH_AGENT_PID',
  'SSH_ASKPASS',
  'GIT_ASKPASS',
  'GIT_SSH',
]

/** How git reaches a host over SSH signed out: by none of the person's keys, agents or settings, in place of a command of theirs that may name a key. */
const SSH_SIGNED_OUT = 'ssh -F none -o BatchMode=yes -o IdentityAgent=none -o IdentityFile=none'

/**
 * What an agent's environment adds so it carries none of the person's
 * sign-ins to code hosts: the variables that hold one are empty, which git,
 * ssh and the hosts' tools read as not set. And a branch it makes from a remote's follows
 * nothing: git would write that to the repository's `.git/config`, which an
 * agent's sandbox refuses, so `git switch -c x origin/x` failed halfway,
 * leaving the worktree where it was (ADR-066).
 */
export const withoutSignIns = (signedOut: string): Readonly<Record<string, string>> => ({
  ...Object.fromEntries(SIGN_INS.map((name) => [name, ''])),
  GIT_SSH_COMMAND: SSH_SIGNED_OUT,
  GH_CONFIG_DIR: signedOut,
  GLAB_CONFIG_DIR: signedOut,
  // An empty helper resets git's list of them: the person's keychain and stored credentials aren't asked.
  GIT_CONFIG_COUNT: '2',
  GIT_CONFIG_KEY_0: 'credential.helper',
  GIT_CONFIG_VALUE_0: '',
  GIT_CONFIG_KEY_1: 'branch.autoSetupMerge',
  GIT_CONFIG_VALUE_1: 'false',
  GIT_TERMINAL_PROMPT: '0',
})

/**
 * What the environment of a review's lead adds to `withoutSignIns`' (whose
 * git settings it keeps), beside its agent's `reviewing.env`. Git reads
 * none of the person's config or the system's: a filter, diff or merge
 * driver defined there (`python -m nbstripout`, a textconv) would run on the
 * pull request's files as the lead's `git status` or `git diff` reads them,
 * in the copy, where it finds the pull request's own modules first; the
 * copy is a repository of its own whose config defines none (`addReadCopy`).
 * And git uses a bare repository only where it is named, never one it finds
 * by itself: a pull request can carry one, under any name, whose config
 * names a program for git to run (an external diff, a signature checker);
 * `git -C` into it would run it.
 */
export const readingUntrusted: Readonly<Record<string, string>> = {
  GIT_CONFIG_NOSYSTEM: '1',
  GIT_CONFIG_GLOBAL: '/dev/null',
  GIT_CONFIG_COUNT: '3',
  GIT_CONFIG_KEY_2: 'safe.bareRepository',
  GIT_CONFIG_VALUE_2: 'explicit',
}

/** Secure randomness from the platform's Web Crypto, which Node and Electron both have. */
export const WebCrypto: Layer.Layer<SecureRandom.SecureRandom> = SecureRandom.layerWebCrypto

/** A command-line tool for a code host, whose sign-in on this device Althar can take a copy of. */
export type CliTool = 'gh' | 'glab'

/**
 * The token a tool is signed in to a host with, read the way the tool itself
 * hands it out (from its config or the keychain it keeps it in), or null
 * where it isn't there or says it isn't signed in. A tool that didn't get to
 * say, timed out or never started, fails. Only the runtime reads it; it goes
 * to Althar's own keychain and never to an agent.
 */
export const cliToken = (
  tool: CliTool,
  host: string,
  /** How long it has to answer: ten seconds, or longer where it starts slowly, as on a machine running tests. */
  within = 10_000,
): Effect.Effect<string | null, CliUnanswered> =>
  Effect.callback<string | null, CliUnanswered>((resume) => {
    const args = tool === 'gh' ? ['auth', 'token', '--hostname', host] : ['config', 'get', 'token', '--host', host]
    // An app opened from the Finder has a short PATH: where Homebrew puts the tools is looked in too.
    const path = [process.env.PATH, '/opt/homebrew/bin', '/usr/local/bin']
      .filter((part) => part !== undefined && part !== '')
      .join(delimiter)
    execFile(
      tool,
      args,
      { timeout: within, windowsHide: true, env: { ...process.env, PATH: path, GH_PROMPT_DISABLED: '1', NO_COLOR: '1' } },
      (error, stdout) => {
        const token = stdout.trim()
        if (error === null) return resume(Effect.succeed(/^\S{20,400}$/.test(token) ? token : null))
        // It ran and said no, or isn't installed: it has no sign-in to give.
        if (error.killed !== true && (typeof error.code === 'number' || error.code === 'ENOENT')) return resume(Effect.succeed(null))
        resume(
          Effect.fail(new CliUnanswered({ tool, message: `${tool} didn’t answer (${error.signal ?? error.code ?? 'no reason given'})` })),
        )
      },
    )
  })

/** The public ids of Althar's own apps, as a build bakes them in; an empty one is none. */
export interface BakedSignIns {
  readonly github: string
  /** Althar's GitHub App, by its slug, for its install page. */
  readonly githubApp: string
  readonly gitlab: string
  readonly linear: string
  /** Trello's app, for its OAuth 2.0. */
  readonly trello: string
  readonly copilot: string
}

/**
 * The runtime's sign-in options from what the build baked, each under a value the environment gives at run time:
 * ALTHAR_GITHUB_CLIENT_ID, ALTHAR_GITHUB_APP, ALTHAR_GITLAB_CLIENT_ID, ALTHAR_LINEAR_CLIENT_ID,
 * ALTHAR_TRELLO_CLIENT_ID and ALTHAR_COPILOT_CLIENT_ID. Copilot keeps its own app: the GitHub App's tokens aren't the OAuth app's it takes.
 */
export const signInsOf = (
  baked: BakedSignIns,
  env: Readonly<Record<string, string | undefined>>,
): Pick<RuntimeOptions, 'clientIds' | 'githubApp' | 'copilotClientId'> => {
  const given = (name: string, built: string) => env[name] || built
  const clientIds: Partial<Record<Product, string>> = Object.fromEntries(
    (
      [
        ['github', given('ALTHAR_GITHUB_CLIENT_ID', baked.github)],
        ['gitlab', given('ALTHAR_GITLAB_CLIENT_ID', baked.gitlab)],
        ['linear', given('ALTHAR_LINEAR_CLIENT_ID', baked.linear)],
        ['trello', given('ALTHAR_TRELLO_CLIENT_ID', baked.trello)],
      ] as const
    ).filter(([, id]) => id !== ''),
  )
  const githubApp = given('ALTHAR_GITHUB_APP', baked.githubApp)
  const copilotClientId = given('ALTHAR_COPILOT_CLIENT_ID', baked.copilot)
  return { clientIds, ...(githubApp === '' ? {} : { githubApp }), ...(copilotClientId === '' ? {} : { copilotClientId }) }
}

/** The ids of sign-ins by a code typed in any browser alone: those whose browser comes back to the loopback address left out. */
export const deviceSignInsOnly = (clientIds: Partial<Record<Product, string>>): Partial<Record<Product, string>> => {
  const products = available()
  return Object.fromEntries(
    Object.entries(clientIds).filter(([product]) => products.find((info) => info.product === product)?.browser?.kind === 'device'),
  )
}

/**
 * The code hosts and trackers the runtime connects to (docs/architecture/06):
 * each product it has an adapter for, how it calls their APIs, the public ids
 * of Althar's own apps registered with them (a product without one takes
 * a pasted token), its GitHub App's slug, for where it is installed, the
 * loopback port a browser sign-in comes back to, and how a command-line
 * tool's sign-in is read. Tests put fakes here.
 */
export class Connectors extends Context.Service<
  Connectors,
  {
    readonly products: ReadonlyArray<ProductInfo>
    readonly fetch: Fetch
    readonly clientIds: Partial<Record<Product, string>>
    readonly callbackPort: number
    readonly appSlug?: string
    readonly cliToken: (tool: CliTool, host: string) => Effect.Effect<string | null, CliUnanswered>
  }
>()('@althar/runtime/Connectors') {
  /** The products with adapters, over the network. */
  static readonly live = (
    clientIds: Partial<Record<Product, string>> = {},
    fetch: Fetch = globalThis.fetch,
    appSlug?: string,
  ): Layer.Layer<Connectors> =>
    Layer.succeed(
      Connectors,
      Connectors.of({
        products: available(),
        fetch,
        clientIds,
        callbackPort: 47821,
        cliToken,
        ...(appSlug === undefined ? {} : { appSlug }),
      }),
    )
}
