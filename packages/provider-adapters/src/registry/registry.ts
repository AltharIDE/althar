import { copilotDefinition } from './copilot'
import type { InAppSignIn } from '../signIn/signInFlow'
import type { NativeProcessHooks } from '../native/tools'
import { execFile } from 'node:child_process'
import { existsSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, join, posix } from 'node:path'
import { bundledProblem, claudeFits, claudeProgram, codexFits, codexProgram } from '../programs/bundledPrograms'
import type { PinnedPackage } from '../programs/pinnedLock'
import { PINNED_PROGRAMS } from '../programs/pinnedPrograms'
import { claudeHolding, codexHolding, type HeldSkill, openCodeHolding } from '../servers/heldSkills'
import { codexWithoutOwnTools, openCodeWithoutOwnTools, type StartingAt, upToRepository } from '../servers/ownTools'
import { SECRET_PLACES, secretReadRules } from './secrets'
import { codexHome, codexLogSaid } from '../failures/localCause'
import { claudeShellFolder } from './shellFolder'
import { openCodeProviderName, openCodeProviders } from '../usage/usageSources'
import type { UsageChannel } from '../usage/usage'

/*
 * Each agent is an entry here, not a code path (docs/architecture/03). The
 * modes and option ids were read from the agents themselves (scripts/probe.ts)
 * on 28 September 2026: claude-agent-acp 0.84.0, codex-acp 2.0.0 and OpenCode
 * 1.18.31; codex-acp again at 2.1.1 on 7 October 2026, unchanged but for a
 * new model; OpenCode's effort on 8 October 2026, which it offers only once
 * a session is on a model that has levels. Probe again after upgrading any
 * of them.
 *
 * GitHub Copilot CLI 1.0.98, Junie 3659.7, Grok Build 1.0.63, Kimi Code
 * 2.2.0, Mistral Vibe 2.26.1 and Qwen Code 0.25.2 were read on 18 and 19
 * October 2026, each
 * started over ACP with a home of its own and no sign-in, against a stand-in
 * model on this machine where it takes one (a provider of its own, or a key
 * it doesn't check before its first turn): their sessions, options and
 * permission requests are what they said, and the rest is from their own
 * code and help. None has run against its vendor's models yet, signed in
 * (`bun run test:agents`), which is what each entry's gaps leave open.
 *
 * Google Antigravity's ACP server 1.3.0 is as Orca (stablyai/orca, MIT) runs
 * it, read from its code and its recording of a real session on 19 October
 * 2026: not yet started here.
 */

export type AgentId =
  | 'claude-code'
  | 'codex'
  | 'opencode'
  | 'copilot'
  | 'copilot-direct'
  | 'junie'
  | 'grok'
  | 'kimi'
  | 'mistral-vibe'
  | 'qwen-code'
  | 'antigravity'

/**
 * A launch that happens out on the device rather than here: the person's own
 * command installed outside a sandbox that cannot see it (a Flatpak's home).
 * The executor hands it the working directory and the environment it
 * assembled, and runs what comes back (`installs/installs.ts`'s `onDevice`).
 */
export interface OutOnDevice {
  (at: { readonly cwd?: string; readonly env: Readonly<Record<string, string | undefined>> }): LaunchSpec
}

/**
 * How to start a process: a command, its arguments, extra environment, and
 * which of Althar's own environment variables it may inherit beyond the
 * common allowlist (see `processes/process.ts`).
 */
export interface LaunchSpec {
  readonly command: string
  readonly args: ReadonlyArray<string>
  readonly env?: Readonly<Record<string, string>>
  readonly inheritEnv?: ReadonlyArray<string>
  /**
   * Where this command is not here but out on the device (a Flatpak): how the
   * executor runs it there instead, with the cwd and environment it assembled.
   */
  readonly onDevice?: OutOnDevice
  /**
   * A temporary folder of its own (`TMPDIR`, `TEMP`, `TMP`), removed once it
   * has stopped: for an agent that unpacks itself there each time it starts
   * (Antigravity's server, about 1 GB), which a stopped one would leave behind.
   */
  readonly privateTemp?: true
  /**
   * On Windows, its arguments as they are, unquoted, as cmd.exe takes a line
   * (`/s /c "…"`): Node would quote one with quotes in it as a C program
   * reads it (`\"`), which cmd doesn't. Elsewhere it changes nothing.
   */
  readonly verbatim?: true
}

/**
 * What an agent's permission options mean, by id. Agents give the same ACP
 * kind to options that do different things: Codex has two `reject_once`
 * options, one that skips the action and carries on, and one that stops the
 * turn to wait for a person. Ids not listed here fall back to their kind:
 * `allow_once` allows this action, `reject_once` rejects it and carries on.
 */
export interface PermissionMeanings {
  readonly rejectAndContinue: ReadonlyArray<string>
  readonly rejectAndStop: ReadonlyArray<string>
  /**
   * The id it takes for a refusal that skips the action and carries the turn on, whether or not the request offers it:
   * Codex offers only `cancel`, which ends its turn, for most commands and every file change, and Althar's patch of
   * codex-acp takes `decline` for each. A refusal never ends a turn where the agent can carry on past it.
   */
  readonly carryOn?: string
  /** How far each allow option reaches, when it is not just this action. */
  readonly allowScopes: Readonly<Record<string, 'once' | 'turn' | 'session'>>
  /**
   * The start of the tool call ids on which a request is the model asking the
   * person, one option for each answer, not for a permission (Antigravity's
   * `interaction_`): it goes to the person as a question, never to the rules.
   */
  readonly questions?: string
  /**
   * Where a refusal's reason reaches the model in the refused call's own
   * result: sent in the answer's `_meta` (`REFUSAL_META`), which Althar's
   * patch of claude-agent-acp hands the SDK as its deny message. Without it,
   * a refusal by the rules or the coordinator is said at the turn's end, as
   * a turn of its own (ADR-019).
   */
  readonly reasonInBand?: true
}

/** The key in a permission answer's `_meta` that carries why Althar refused, for an agent that reads it (`reasonInBand`). */
export const REFUSAL_META = 'althar/refusal'

export interface AgentDefinition<Id extends string = string> {
  readonly id: Id
  /**
   * Althar owns the account and agent loop; no external executable is started. The runtime has one such loop, Copilot's,
   * with its sign-ins kept by Althar, so it asks whether an agent is native, never which.
   */
  readonly native?: 'copilot'
  readonly name: string
  /** Bundled adapters ship with Althar at pinned versions; user-installed agents are found on the machine. */
  readonly source: 'bundled' | 'user_installed'
  /** The command that starts it. `node` is the Node binary bundled adapters run on: the one the app ships, or Electron's own in dev (`adapterNode`). */
  readonly launch: (node: string) => LaunchSpec
  /**
   * The modes Althar starts sessions in (ADR-007): one where the agent asks
   * before acting, never a bypass mode; one that only reads; and the one a
   * role that only reads (the coordinator, a reviewer) runs in. That is the
   * read-only mode only where it is a sandbox that still lets the agent call
   * Althar's tools. Claude Code's plan mode and OpenCode's plan agent are
   * instructions to the model, and it refuses Althar's tools in them
   * (scripts/probeTools.ts in the runtime), so those roles run in the mode
   * that asks, with Althar's rules denying every write. Null where the agent
   * has no mode at all and asks by what its `sessionMeta` sends (Grok's):
   * started so, it is refused if it offers modes after all.
   */
  readonly modes: { readonly ask: string | null; readonly readOnly: string | null; readonly reader: string | null }
  /**
   * The ids of its session config options. `ownEffort` is the effort level
   * that leaves a model at its own default, for an agent that otherwise puts
   * a session on a model's first level: Althar sets it where nothing chose one.
   */
  readonly options: {
    readonly mode: string
    readonly model: string
    readonly effort?: string
    readonly ownEffort?: string
    /**
     * Options held at a value for every session's whole life, set as it
     * starts and set back whenever the agent moves one: those that would
     * approve without asking (Copilot's `allow_all`, Junie's `brave_mode`).
     */
    readonly held?: Readonly<Record<string, string>>
  }
  /**
   * The agent's own sign-in (docs/architecture/03: the official tool owns it).
   * Althar runs the documented status command and reads its output; it
   * never reads a credential store. `login` is what the user runs.
   */
  readonly signIn: {
    /** Without one (the agent has no status command), Althar can't tell, and the first session says. */
    readonly status?: (node: string) => LaunchSpec
    /** Run when `statusRejected` says an older version rejected `status`'s flags, and for nothing else; read the same way. */
    readonly statusFallback?: (node: string) => LaunchSpec
    /** Whether what `status` printed is an older version rejecting its flags. */
    readonly statusRejected?: (output: string, exitCode: number | null) => boolean
    /** True when signed in, false when not, undefined when the output can't tell. */
    readonly read: (output: string, exitCode: number | null) => boolean | undefined
    /**
     * How the sign-in is paid for, from the same output: a plan, or per use, on
     * a key; undefined when it can't tell. Althar moves work on to an agent
     * by itself only when its plan pays.
     */
    readonly paidBy?: (output: string) => PaidBy | undefined
    /**
     * When the sign-in ends, from the same output, as an ISO time; undefined
     * where the agent doesn't say. Only an agent whose status says when the
     * person must sign in again has one: never a token it renews by itself.
     */
    readonly endsAt?: (output: string) => string | undefined
    /**
     * For an agent that reaches several providers, each with a sign-in of its
     * own (OpenCode: `opencode-go/glm-5.3`): the providers its status lists
     * as signed in (`connections` says by what, so a changed sign-in is told from the same), and the provider a model at the agent goes through.
     */
    readonly providers?: {
      /** Each listed provider; `needsSignIn` where the agent itself says its sign-in must be done again. */
      readonly read: (output: string) => ReadonlyArray<{
        readonly id: string
        readonly name: string
        readonly connections: string
        readonly pays?: 'plan' | 'key'
        readonly needsSignIn?: true
      }>
      readonly of: (model: string) => string | undefined
      /** A provider's name where it is no longer listed, as the person knows it. */
      readonly name?: (id: string) => string | undefined
      /** The providers that are a plan with limits (OpenCode Go): a model through one is on that plan, whatever pays for the rest. */
      readonly plans?: ReadonlyArray<string>
      /** Its own providers, paid as they always are whatever its listing says (OpenCode's Zen per use, from prepaid credit; Go a plan). */
      readonly always?: Readonly<Record<string, 'plan' | 'key'>>
    }
    /** What the person runs in a terminal to sign in; empty where it has none, and signs in only in Althar (`inApp`). */
    readonly login: string
    /** The line versions before this major run instead, where theirs differs (OpenCode 1.x has no `--standalone`). */
    readonly loginBefore?: { readonly major: number; readonly line: string }
    /**
     * What lists its sign-ins one by one with how each is paid for, as JSON
     * (`usage/usageSources.ts`'s `openCodeCredentials`), where it can. Run in an
     * account's home, and a plain read: the same output a person sees.
     */
    readonly credentials?: (node: string) => LaunchSpec
    /** Its sign-in as Althar runs it, without a terminal (`signIn/signInFlow.ts`); without it, `login` in a terminal. */
    readonly inApp?: InAppSignIn
    /**
     * Its own sign-out, run in an account's home when the person removes an
     * account Althar made, before its folder goes (ADR-012). Without one,
     * the sign-in is a file in the home, gone with it.
     */
    readonly logout?: {
      readonly run: (node: string) => LaunchSpec
      /** The same, as the person would type it. */
      readonly line: string
    }
  }
  /**
   * The agent's own control channel for plan usage, run in an account's home
   * (`usage/usage.ts`), and what it speaks: Codex's app-server, or the server
   * Copilot's SDK drives. Without one, its usage comes from ACP or not at all.
   */
  readonly usage?: { readonly kind: UsageChannel; readonly run: (node: string) => LaunchSpec }
  /**
   * A command that prints a plan's limits as JSON, run in an account's home
   * (OpenCode's own server asked for OpenCode Go's: `usage/usageSources.ts`'s
   * `openCodeGoUsage`). A plain read, the same a person can run.
   */
  readonly usageLimits?: (node: string) => LaunchSpec
  /**
   * Whether a command that failed says the agent's own server didn't start in time, so the same command may answer when
   * asked again (OpenCode 2's private server, while it loads the person's plugins).
   */
  readonly notStarted?: (output: string) => boolean
  /**
   * Where it keeps a sign-in (ADR-012): the environment variable that points
   * it at a folder of its own, a home, and its usual folder when that isn't
   * set. `shared` picks, from what is in the usual folder, what isn't the
   * account's own: the person's settings and instructions, or other tools'
   * data where the variable is a general one. It is linked into a home
   * Althar makes, so every account works the same; never a sign-in.
   */
  readonly home: {
    /** Its usual account belongs to Althar, separately from the engine’s own accounts. */
    readonly managed?: boolean
    readonly variable: string
    readonly usual: (env: Readonly<Record<string, string | undefined>>, homeDir: string) => string
    readonly shared: (names: ReadonlyArray<string>) => ReadonlyArray<string>
    /**
     * `'one'` where its sign-in isn't kept in the folder, but in a keychain
     * item every folder shares (Mistral Vibe's), or that isn't known yet: a
     * second account would sign the first one out, so it has its usual one
     * alone. Without it, as many as the person adds.
     */
    readonly accounts?: 'one'
  }
  readonly permissions: PermissionMeanings
  /**
   * The service its model runs on: its name, as a step that keeps failing
   * there says it, and an address of its API that Althar asks whether it
   * answers while that step waits for the connection (ADR-060). None where
   * it runs on whichever provider the person picks: then only whether the
   * computer is online counts.
   */
  readonly service?: { readonly name: string; readonly url: string }
  /** What prints its own version, for Settings; without it, none is shown. */
  readonly version?: (node: string) => LaunchSpec
  /**
   * The command its launch, sign-in and version run by name, and the copies
   * of it Althar has where the person has none of their own: one that
   * ships with Althar, and one Althar can download at the person's asking
   * (only for an agent whose license lets anyone fetch and run its
   * releases). The person's own always comes first (`programs/installs.ts`).
   */
  readonly cli?: AgentCli
  /**
   * What goes in `_meta` on `session/new`, to keep the agent asking whatever
   * its settings say (ADR-007): for a lead, or for a role that only reads
   * (the coordinator, a reviewer, the lead of a review), whose writes are
   * refused outright. `untrusted`, for the lead of a review of someone else's
   * pull request, loads none of the repository's settings or hooks, nor the
   * person's own allow rules; `offline`, for one from outside the project,
   * takes away what the agent reaches the web with where its settings can:
   * each agent's entry says what that holds it to.
   */
  readonly sessionMeta?: (role?: 'lead' | 'reader', options?: SessionOptions) => Readonly<Record<string, unknown>>
  /**
   * Its own helpers (ADR-087, "Agents' own subagents"): how its launch switches off those that would work in the
   * background, which over ACP hold its turn, lose their result or start turns Althar didn't ask for, and what it keeps
   * within a turn. `off` is false where nothing can switch them off, said rather than left silent.
   */
  readonly ownHelpers: { readonly off: boolean; readonly how: string; readonly kept: string }
  /**
   * Whether, here, `sessionMeta` holds a reader given `contained` to a
   * sandbox it never runs a command outside of, in its folder and off the
   * network (ADR-058). Where it is, what a command writes stays in that
   * folder, whatever Althar's rules let it ask for.
   */
  readonly contains?: () => boolean
  /**
   * What it does with a repository's own agent settings the person hasn't trusted (DEV-280). Without it, a lead's
   * session starts without them where `SessionOptions.withoutRepositorySettings` says so. `'loads'`, it loads them
   * all the same, as Codex through codex-acp, which marks every session's folder trusted and has no switch for its
   * project config or for the repository's hooks alone: the add flow and the task's line say so. `false`, an external
   * agent, whose launch can suppress none of an untrusted repository's config, hooks and credentials: it loads them, and
   * leads no review of someone else's pull request.
   */
  readonly untrustedRepositories?: false | 'loads'
  /**
   * It starts without a repository's untrusted settings through its session's own settings alone (`sessionMeta`), so
   * on a worker too, which starts it with none of Althar's environment. Without it, where it holds them back only
   * through its environment (`sessionEnv`), a worker can't start it without them.
   */
  readonly withoutRepositoryOnWorker?: true
  /**
   * Its session settings take what a lead's sandbox lets through from the
   * start (`SessionOptions.sandbox`): commands it runs outside it, and hosts
   * it reaches without asking. Without it, none are worked out for its
   * leads, as it has nowhere to put them.
   */
  readonly upFront?: true
  /**
   * How a lead's session is given the skills Althar chose for its run (docs/plans/skills-across-harnesses.md), each
   * from a folder of Althar's own laid out as `layout` (`@althar/skills`' projection), for that session alone: never
   * the account's home, the person's own folders or a repository. `capabilities`, what it can do that a skill may
   * need: one needing more is left out and reported. `via`, how the session finds the folder: `meta`, its
   * `sessionMeta` (given `skills` in its options); `directory`, as a directory added to the session; `env`, what its
   * environment adds over its own. `null`, its sessions get none: each agent says which, so one added is never given
   * none by leaving it out.
   */
  readonly skills: {
    readonly layout: 'claude-plugin' | 'agents' | 'plain'
    readonly capabilities: ReadonlyArray<string>
    readonly via:
      | { readonly kind: 'meta' }
      | { readonly kind: 'directory' }
      | { readonly kind: 'env'; readonly env: (folder: string, own: Readonly<Record<string, string>>) => Readonly<Record<string, string>> }
  } | null
  /**
   * Whether a session's shell commands run in a sandbox Althar can rely on
   * (ADR-071): one that started, or the session doesn't, holding them to
   * the task's worktree or the coordinator's folder. `outside`, the commands
   * that run outside it from the start, by how they start; `unsandboxed`,
   * whether a request may ask to run outside it
   * (`rawInput.dangerouslyDisableSandbox`). A request it holds runs without
   * Althar reading it; one that crosses meets the rules. None where the
   * agent has no such sandbox, or it can't start here: then the rules read
   * every command, as before.
   */
  readonly holds?: (role: 'lead' | 'reader', options?: SessionOptions) => SandboxHold | undefined
  /**
   * What its sessions wait for before `holds` and `sessionMeta` are asked,
   * once a launch: Claude Code's sandbox probe (`probeClaudeSandbox`), which
   * the app starts as its runtime does, so it is usually in long before.
   * Nothing where it is in already: a session then starts with no pause, as
   * it did before the probe moved off the thread, so nothing reads it as not
   * yet at work in between (Quit asking what it would stop).
   */
  readonly ready?: () => Promise<unknown> | undefined
  /**
   * Why the program Althar brings for it can't run beside its adapter, said
   * before it is spawned: missing, or of another version than its adapter
   * needs (`bundledProblem`). Undefined where it can, or where Althar
   * brings none, or where the launch drives the person's own copy (`env`,
   * the launch's environment, names it). Read afresh at each start.
   */
  readonly program?: (env: Readonly<Record<string, string | undefined>>) => string | undefined
  /**
   * Where a session's shell is now, from its agent's own record, read again
   * on each call: `home`, the account's folder (`home.variable`), `cwd`, where
   * the session started. Its shell keeps the folder a `cd` took it to, and a
   * permission request doesn't say where that is, so without it the rules
   * read a relative path from where the session started. None where the
   * agent keeps no such record.
   */
  readonly shellFolder?: (home: string, cwd: string, sessionId: string) => () => string | undefined
  /**
   * How it is held as the lead of a review of someone else's pull request
   * (docs/architecture/06), beyond its reader mode and `sessionMeta`.
   * `env`, what its environment adds over `withoutOwnTools`' (which it is
   * given) so that nothing of the repository's own config, hooks or plugins
   * loads. Any agent leads a review (the person's note of 11 Nov): one whose
   * sandbox runs commands without asking runs them there.
   */
  readonly reviewing?: {
    readonly env?: (own: Readonly<Record<string, string>>) => Readonly<Record<string, string>>
  }
  /**
   * Verified session settings that remove the agent's built-in tools, disable
   * user hooks and exclude its own MCP servers. Without this capability the
   * runtime asks the person instead of starting a permission judge. A read-only
   * sandbox is not sufficient: it can still read credentials outside the cwd.
   */
  readonly permissionJudge?: { readonly sessionMeta: Readonly<Record<string, unknown>> }
  /**
   * What its environment adds, as it starts somewhere, to keep the person's
   * own MCP servers out of its sessions (servers/ownTools.ts); without it, it loads
   * only the servers it is given.
   */
  readonly withoutOwnTools?: (at: StartingAt) => Readonly<Record<string, string>>
  /**
   * Where it finds skills, for an agent that doesn't say what it could see
   * (`servers/skills.ts`): the folders it reads, as it reads them from here.
   */
  readonly skillFolders?: (at: StartingAt) => ReadonlyArray<string>
  /**
   * Where the person keeps the skills it loads, for an agent that says what it could see: read for the composer's `/`
   * list before a session has said it (DEV-276). An agent that never says has its `skillFolders` read instead.
   */
  readonly skillsKeptIn?: (at: StartingAt) => ReadonlyArray<string>
  /** Per-session process config, applied after own-tool removal and review hardening. */
  readonly sessionEnv?: (own: Readonly<Record<string, string>>, options: SessionOptions) => Readonly<Record<string, string>>
  /**
   * `'althar'` where a message that starts with `/` runs one of its own
   * commands, and one of them turns its asking off (Copilot's `/yolo`, Grok's
   * `/always-approve`), with more than it lists: only those Althar sends
   * itself (`/compact`) go as commands, and the person's go as words. Without
   * it, the person's commands reach it as they are.
   */
  readonly commands?: 'althar'
  /**
   * Where it says a failure as a message rather than an error, ending its
   * turn as if done (Copilot's usage limits): the words that open it. Such a
   * message is classified as an error would be (`failures/failures.ts`), so a limit
   * holds the work as any other agent's does.
   */
  readonly failsInText?: string
  /** What it does differently, for the support matrix. */
  readonly knownGaps: ReadonlyArray<string>
  /**
   * What the runtime asks of it where agents differ (docs/plans/refactor.md, 3.3), so the runtime never tells one agent
   * from another by its id. Each agent says it whole, so one added says what it does.
   */
  readonly strategy: AgentStrategy
}

/**
 * Where agents differ, as the runtime asks it: each a fact of the agent's, never its id. An agent with none of these
 * ways (`PLAIN_STRATEGY`), as one the person connected or another release's, takes none of the branches below, as an
 * id the runtime didn't name took none before.
 */
export interface AgentStrategy {
  /** Its adapter runs `/compact`, sent bare as a turn of its own, so Althar asks it to compact a full context; the rest compact on their own. */
  readonly compacts: boolean
  /**
   * What the person sends now while it works is said in the turn it is at, without stopping it (`AgentSession.steer`),
   * where its connection says it takes that too: its adapter holds the turn open until it has answered the words, so a
   * turn that ends has read them. The rest, and one whose connection doesn't say so, are stopped and told in a new turn.
   */
  readonly steers?: true
  /**
   * How its plan's usage is read (the runtime's `PlanUsage`), with the sources its plan lists (`usage/usageSources.ts`):
   * `channel`, its own channel in the account's home (`usage.run`, Codex's app-server, Copilot's SDK server), then its
   * plan's endpoint where that can't answer, or, where its plan has none, why it has no reading; `sessions`, what its
   * sessions say as they work, then its plan's endpoint for an account none has spoken for lately (Claude Code);
   * `listing`, its listing of the account's sign-ins, one a provider, each paid its own way, which starts a server of its
   * own, so it is read only when asked or while the account works (OpenCode); `plan`, its plan's endpoint, or why it has
   * none.
   */
  readonly usage: 'channel' | 'sessions' | 'listing' | 'plan'
  /**
   * Its own channel starts a server of its own each time it is asked (Copilot's, a large binary that signs in to GitHub
   * each time), so on a timer it is read only while the account works or is out, as a listing is; the window still
   * reads it as it opens, and when asked again.
   */
  readonly usageWhileWorking?: true
  /**
   * The provider whose plan it runs on, where another agent's sign-in to that provider draws on the same week (Codex's
   * ChatGPT, which OpenCode's ChatGPT sign-in shares): what a task took of the week is shared among both (`Spending`).
   */
  readonly sharesWeek?: string
  /** Who makes the models it runs, where it runs one maker's alone: for a model the scores don't list. */
  readonly maker?: string
  /** Its plan's own name, as a line about the plan says it: Claude for Claude Code, ChatGPT for Codex. */
  readonly plan?: string
  /** Where switchers people use keep its accounts, each in a folder of its own: read by name only (ADR-012). */
  readonly switchers?: (env: Readonly<Record<string, string | undefined>>, homeDir: string) => ReadonlyArray<Switcher>
  /**
   * What it shares of its usual folder is other programs' data (OpenCode's data folder is every program's), linked as it
   * is: never a folder of a home's own that the person's are linked into one by one, as the rest's `skills` is.
   */
  readonly sharesOthers?: true
  /**
   * The folder in Althar's profile its usual account is kept in where it runs out on the device (a Flatpak), whose own
   * command can't see the sandbox's fresh home: so it and the bundled adapter read the same one.
   */
  readonly usualOnDevice?: string
  /**
   * How its sign-in is to a host the person names, as a GitHub Enterprise tenant: the variables that name the host, read
   * in order where none is kept and set to it for its sessions, and the flag its sign-in's line takes it by.
   */
  readonly signInHost?: { readonly variables: ReadonlyArray<string>; readonly flag: string }
  /**
   * Its own log of a session since a turn began, read for a cause on this computer, from the environment an account's
   * sessions run with (`Accounts.env`, empty for the usual account): Codex's `logs_2.sqlite`, in its home.
   */
  readonly sessionLog?: (env: Readonly<Record<string, string>>, turn: { readonly id: string; readonly since: number }) => Promise<string>
  /**
   * How a message names one of its skills, where not as its commands are (`/name`): Codex's `$name`. What it says it has
   * is named as it says; this names a skill found in its folders before it has said (`skillsFoundIn`).
   */
  readonly skillsSaidBy?: '$'
}

/** A strategy with none of the ways an agent may have: as one the person connected, or the fake's under an id the registry hasn't. */
export const PLAIN_STRATEGY: AgentStrategy = { compacts: false, usage: 'plan' }

/** A folder a switcher people use keeps an agent's accounts in. */
export interface Switcher {
  /** The switcher, as the person knows it. */
  readonly tool: string
  /** The folder its accounts are in. */
  readonly within: string
  /** Where they sit beside other folders, the start of each one's name (`.claude-` for `~/.claude-work`). */
  readonly prefix?: string
  /** Folders named like an account's that aren't one. */
  readonly not?: ReadonlyArray<string>
}

/**
 * How a session is started beyond its role: `untrusted`, it leads a review of
 * someone else's pull request, whose repository's settings and hooks are the
 * pull request's to write; `offline`, it has no network where the agent lets
 * Althar take it away; `sandbox`, for a lead, what its sandbox lets through
 * from the start, where the agent's settings can say it.
 */
export interface SessionOptions {
  readonly nativeProcesses?: NativeProcessHooks
  /** Native web tools, for project leads and reviewers; never an offline review or coordinator. */
  readonly web?: boolean
  readonly offline?: boolean
  readonly untrusted?: boolean
  /**
   * A lead that starts without its repository's own agent settings, which the person hasn't trusted, or which its
   * branch changed since (DEV-280): `folders`, the repository's root and each folder down to where its session starts,
   * whose instructions it still reads. The person's own settings and hooks load as ever.
   */
  readonly withoutRepositorySettings?: { readonly folders: ReadonlyArray<string> }
  /**
   * Where a trusted reader, the coordinator, may reach (ADR-058): where the
   * agent has a sandbox Althar can hold to it, its commands run there without
   * asking, writing only in `folder`, reading none of `denied` but what
   * `allowed` gives back, and reaching no network; else it is started as any
   * reader, and Althar's rules hold it.
   */
  readonly contained?: Contained
  readonly sandbox?: UpFront
  /**
   * Whether the agent's own sandbox starts where the session runs, where that isn't this computer: a worker says so of
   * itself (`althar-host worker check`). Without it, this computer's probe says (`claudeSandboxStarts`).
   */
  readonly sandboxStarts?: boolean
  /**
   * The folder of skills Althar chose for this run, laid out as the agent's `skills.layout` says and loaded for
   * the session alone. Only a lead's session is given one; the person's own folders and the repository are never
   * written to.
   */
  readonly skills?: string
  /**
   * The person's own skills it is not given, from its agent's folders, plugins or the repository: each held back in
   * the agent itself, the way it documents (`servers/heldSkills.ts`). Althar's own selection leaves them out before `skills`.
   */
  readonly heldSkills?: ReadonlyArray<HeldSkill>
}

/** How a session's sandbox holds its shell commands: see `AgentDefinition.holds`. */
export interface SandboxHold {
  readonly outside: ReadonlyArray<string>
  readonly unsandboxed: boolean
}

/** The coordinator's folder, and what its sandboxed commands may read: real paths. */
export interface Contained {
  readonly folder: string
  readonly reads: { readonly allowed: ReadonlyArray<string>; readonly denied: ReadonlyArray<string> }
}

/**
 * What a lead's sandbox lets through from the start, which the project's
 * rules work out: commands it runs outside the sandbox rather than failing
 * inside it first, by how they start, which still ask and meet Althar's
 * rules; and hosts it reaches without asking, only those the rules would let
 * through without anyone.
 */
export interface UpFront {
  readonly commands: ReadonlyArray<string>
  readonly hosts: ReadonlyArray<string>
  /** Hosts the person explicitly put in Never; these hold over the open network. */
  readonly deniedHosts?: ReadonlyArray<string>
  /**
   * Folders outside its own it writes to without asking, from the home
   * folder as `~/…`: the caches of the tools its project installs with, as
   * Electron's and Playwright's downloads. Never where the person keeps keys
   * and sign-ins (`SECRET_PLACES`), whatever is given.
   */
  readonly writes?: ReadonlyArray<string>
}

/** A path without the slashes it ends with: a loop, not a pattern, which a long run of slashes would make slow. */
export const withoutTrailingSlashes = (path: string): string => {
  let end = path.length
  while (end > 0 && path[end - 1] === '/') end -= 1
  return path.slice(0, end)
}

/** The folders a lead's sandbox writes to beyond its own, without any of, in or over where keys and sign-ins are kept. */
export const writesOf = (writes: ReadonlyArray<string>): ReadonlyArray<string> =>
  writes.filter((folder) => {
    const path = withoutTrailingSlashes(folder.startsWith('~/') ? folder.slice(2) : folder)
    return (
      folder.startsWith('~/') &&
      path !== '' &&
      !path.split('/').includes('..') &&
      !SECRET_PLACES.some((place) => path === place || path.startsWith(`${place}/`) || place.startsWith(`${path}/`))
    )
  })

/**
 * Claude Code's `sandbox.excludedCommands` for commands by how they start:
 * each as the whole command, and followed by ` *` for what comes after it,
 * as its settings take a command's start.
 */
export const excludedCommandsOf = (commands: ReadonlyArray<string>): ReadonlyArray<string> =>
  commands.flatMap((command) => [command, `${command} *`])

export interface AgentCli {
  /** Use Althar’s verified engine; an unrelated or older personal install cannot replace it. */
  readonly managed?: boolean
  /** The command by name, as on the person's PATH; `.exe` is added on Windows. */
  readonly name: string
  /**
   * Where npm installed it, its command is a Node script (`#!/usr/bin/env
   * node`), and an app opened from the Finder has no Node on its PATH: it
   * starts with the folder it was found in first there, where npm's Node is.
   */
  readonly node?: true
  /** The copy that ships with Althar, by its path; null where this platform has none. */
  readonly bundled?: () => string | null
  /**
   * The variable an adapter that wraps it (rather than being it) reads for
   * which copy to drive: where the person has their own, its session names
   * that copy there, so it drives theirs, not the one the adapter ships with
   * (`usingLocated`). Codex's adapter reads `CODEX_PATH`.
   */
  readonly drivenBy?: string
  /**
   * Its `drivenBy` may name a copy out on the device, as well as one here: what the adapter drives is a bridge that runs
   * the copy named out there (a Flatpak's Codex, apps/desktop/flatpak/codex-host.sh). Without it, a copy out there is
   * reached its own way and the variable is left alone.
   */
  readonly drivesOutThere?: true
  /** Where Althar can download it. */
  readonly download?: AgentDownload
  /**
   * Whether a copy of the person's own, at this path, is one its adapter can drive: read from where it is installed,
   * without running it (programs/bundledPrograms.ts `programFits`). One that doesn't fit is passed over for Althar's copy.
   * Without it, any copy of theirs runs, as for an agent that speaks ACP itself.
   */
  readonly fits?: (path: string) => boolean
  /** Its maker's page on installing it, for a person who installs it themselves: https only. */
  readonly guide?: string
}

export type AgentDownload = GitHubDownload | PinnedDownload | NpmDownload

/**
 * The exact npm package the adapter's lockfile names for this platform (Claude Code's and Codex's programs), checked by
 * the sha512 integrity npm publishes and the lockfile pins: the program its adapter was built for, downloaded rather
 * than shipped (programs/pinnedLock.ts). The whole package is kept, as what it holds runs together.
 */
export interface NpmDownload {
  readonly npm: true
  /** The release its adapter needs. */
  readonly version: string
  /** Each `platform-arch[-musl]`'s package. */
  readonly assets: Readonly<Record<string, PinnedPackage>>
}

/** An agent's latest release on GitHub, each file with the sha256 GitHub gives it; the command alone is kept. */
export interface GitHubDownload {
  /** Its GitHub repository, owner/name: its latest release is what is downloaded. */
  readonly repository: string
  /** Only releases whose tag starts so, such as `v2.`: the newest of them, where its latest release is on another line. */
  readonly line?: string
  /** The release's file for each `platform-arch`, as Node names them: a zip or a gzipped tar with the command in it. */
  readonly assets: Readonly<Record<string, string>>
  /** About how big the download is, as the person reads it. */
  readonly size: string
}

/**
 * One version of an agent, from an address its maker gives, each file pinned
 * by the sha256 it was seen with, where the maker publishes none (Google, for
 * Antigravity's server). The whole archive is kept, as what it holds runs
 * together, and nothing in it runs unless every pinned file is exactly so.
 */
export interface PinnedDownload {
  readonly version: string
  /** For each `platform-arch`, the zip's address and sha256, and the sha256 of each file it holds by name. */
  readonly assets: Readonly<
    Record<string, { readonly url: string; readonly sha256: string; readonly files: Readonly<Record<string, string>> }>
  >
  readonly size: string
}

/** Whether this Linux runs on musl, as Alpine does, rather than glibc: Node's report names glibc's version where there is one. */
export const isMusl = (platform: string = process.platform): boolean => {
  if (platform !== 'linux') return false
  try {
    const report = process.report?.getReport() as { header?: { glibcVersionRuntime?: string } } | undefined
    return report?.header?.glibcVersionRuntime === undefined
  } catch {
    return false
  }
}

/**
 * Claude Code's own program as the Agent SDK ships it, for this platform and
 * processor: the copy its sessions run on (claude-agent-acp starts it), so it
 * is there even where the person never installed Claude Code. Null where
 * it isn't.
 */
export const bundledClaude = (
  platform: string = process.platform,
  arch: string = process.arch,
  musl: boolean = isMusl(platform),
): string | null => {
  try {
    const fromAdapter = createRequire(require.resolve('@agentclientprotocol/claude-agent-acp/package.json'))
    // The SDK exports no package.json, so it is found by its entry, as Node resolves it.
    const fromSdk = createRequire(fromAdapter.resolve('@anthropic-ai/claude-agent-sdk'))
    const binary = platform === 'win32' ? 'claude.exe' : 'claude'
    // On Linux, the build for its C library first, the other only if that one is missing.
    for (const variant of platform !== 'linux' ? [''] : musl ? ['-musl', ''] : ['', '-musl']) {
      try {
        return join(dirname(fromSdk.resolve(`@anthropic-ai/claude-agent-sdk-${platform}-${arch}${variant}/package.json`)), binary)
      } catch {
        // The next build.
      }
    }
    return null
  } catch {
    return null
  }
}

/** Shares these names, where the usual folder has them. */
const only =
  (names: ReadonlyArray<string>) =>
  (present: ReadonlyArray<string>): ReadonlyArray<string> =>
    present.filter((name) => names.includes(name))

const require = createRequire(import.meta.url)
const bundled = (packageName: string, entry: string) => join(dirname(require.resolve(`${packageName}/package.json`)), entry)

/** Codex's builds, by Node's `platform-arch`: the Rust target each is, as `@openai/codex`'s `bin/codex.js` names them. */
const CODEX_TARGETS: Readonly<Record<string, string>> = {
  'darwin-arm64': 'aarch64-apple-darwin',
  'darwin-x64': 'x86_64-apple-darwin',
  'linux-arm64': 'aarch64-unknown-linux-musl',
  'linux-x64': 'x86_64-unknown-linux-musl',
  'win32-arm64': 'aarch64-pc-windows-msvc',
  'win32-x64': 'x86_64-pc-windows-msvc',
}

/**
 * Codex's own program as the adapter's `@openai/codex` ships it, for this
 * platform and processor, for its sign-in, status and version where the
 * person has no Codex. Not `bin/codex.js`, which finds it for a terminal:
 * that needs a `node` on the PATH, which an app opened from the Finder
 * doesn't have. Null where there is no build.
 */
export const bundledCodex = (platform: string = process.platform, arch: string = process.arch): string | null => {
  const target = CODEX_TARGETS[`${platform}-${arch}`]
  if (target === undefined) return null
  try {
    const fromAdapter = createRequire(require.resolve('@agentclientprotocol/codex-acp/package.json'))
    const fromCodex = createRequire(fromAdapter.resolve('@openai/codex/package.json'))
    const vendor = join(dirname(fromCodex.resolve(`@openai/codex-${platform}-${arch}/package.json`)), 'vendor')
    return join(vendor, target, 'bin', platform === 'win32' ? 'codex.exe' : 'codex')
  } catch {
    return null
  }
}

/** How an agent's sign-in is paid for: a plan (Claude's, ChatGPT's), or per use, on a key. */
export type PaidBy = 'plan' | 'key'

/** Claude Code's status says how it signed in: its claude.ai account, a plan; anything else is a key or a cloud's billing. */
const claudePaidBy = (output: string): PaidBy | undefined => {
  try {
    const parsed: unknown = JSON.parse(output)
    const method = typeof parsed === 'object' && parsed !== null && 'authMethod' in parsed ? parsed.authMethod : undefined
    if (typeof method !== 'string' || method === 'none') return undefined
    return method === 'claude.ai' ? 'plan' : 'key'
  } catch {
    return undefined
  }
}

/**
 * When a claude.ai sign-in ends, from `claude auth status` (2.1.318 and
 * later): `loginExpiresAt`, an ISO time, the end of the login's refresh chain
 * as stored at sign-in, which renewing never moves; null for a key, a token
 * from the environment, Bedrock, Vertex or a gateway, and missing before
 * 2.1.318. Its own description says the real end can be up to three days
 * earlier, which the warning allows for (`WARN_WITHIN` in the runtime).
 */
const claudeEndsAt = (output: string): string | undefined => {
  try {
    const parsed: unknown = JSON.parse(output)
    const at = typeof parsed === 'object' && parsed !== null && 'loginExpiresAt' in parsed ? parsed.loginExpiresAt : undefined
    return typeof at === 'string' && !Number.isNaN(Date.parse(at)) ? new Date(Date.parse(at)).toISOString() : undefined
  } catch {
    return undefined
  }
}

const loggedInField = (output: string): boolean | undefined => {
  try {
    const parsed: unknown = JSON.parse(output)
    return typeof parsed === 'object' && parsed !== null && 'loggedIn' in parsed && typeof parsed.loggedIn === 'boolean'
      ? parsed.loggedIn
      : undefined
  } catch {
    return undefined
  }
}

/**
 * OpenCode allows most actions without asking unless its config says
 * otherwise. Inline config overrides the project's own, so every OpenCode
 * process Althar starts asks, and its requests reach Althar. Agent-level
 * permissions take precedence over global ones, so the built-in agents are
 * set too, in case a repository's config allows more for them.
 *
 * OpenCode also stops its loop when a request is rejected, unless told to
 * carry on, so a rejection works as it does for the other agents.
 *
 * And OpenCode 2.2 unloads a folder's services after an hour with no session
 * activity, and loads them again at the next prompt with only the MCP servers
 * its config names: Althar's, given over ACP as the session started, never
 * comes back, so a lead left idle an hour, or a reviewer between rounds, has
 * no finish_step or report_review and can't report (#692). It keeps them
 * loaded (`location_idle_timeout`, which older versions leave out).
 */
const asks = { edit: 'ask', bash: 'ask', webfetch: 'ask' }
const openCodeBase = {
  permission: asks,
  agent: { build: { permission: asks }, plan: { permission: asks } },
  experimental: { continue_loop_on_deny: true, location_idle_timeout: false },
}
const openCodeConfig = JSON.stringify(openCodeBase)

/** Whether a command runs inside a Flatpak's sandbox, rather than out on the device or where there is none. */
export const inFlatpakSandbox = (spec: LaunchSpec) => process.env.FLATPAK_ID !== undefined && spec.onDevice === undefined

/** The person's own folder of OpenCode skills, which the Flatpak has in its sandbox at this path (ADR-027). */
const personsOpenCodeSkills = (homeDir: string) => join(homeDir, '.config', 'opencode', 'skills')

/**
 * What OpenCode is started with where it runs. A copy Althar downloaded runs
 * inside a Flatpak, whose XDG_CONFIG_HOME is the app's, so it would never look
 * in the person's folder: `skills.paths` names it, as 2.2.5 and 1.19.5 read it.
 * Out on the device OpenCode reads that folder itself, and the person's may be
 * old enough to refuse a setting it doesn't know.
 */
const openCodeBaseAt = ({ homeDir, inSandbox }: StartingAt) =>
  inSandbox === true ? { ...openCodeBase, skills: { paths: [personsOpenCodeSkills(homeDir)] } } : openCodeBase

/**
 * OpenCode as the lead of a review of someone else's pull request, as
 * OpenCode 1.18.31 reads it (its config loader, seen 14 October 2026):
 * `OPENCODE_DISABLE_PROJECT_CONFIG` skips the repository's `opencode.json`
 * and its `.opencode` folders, whose plugins and tools are code it would run
 * as it starts; `lsp: false` starts no language server, some of which run a
 * project's build scripts to read it (none starts unless a config turns it
 * on, but the person's may); and its web search asks too, which Althar's
 * reader rules refuse, since nothing says what it reaches. Its permissions
 * keep the person's MCP servers off as `withoutOwnTools` left them.
 */
const openCodeReviewing = (own: Readonly<Record<string, string>>): Readonly<Record<string, string>> => {
  const reviewAsks = { ...asks, websearch: 'ask' }
  const config = JSON.parse(own.OPENCODE_CONFIG_CONTENT ?? openCodeConfig) as Readonly<Record<string, unknown>>
  return {
    OPENCODE_DISABLE_PROJECT_CONFIG: '1',
    OPENCODE_CONFIG_CONTENT: JSON.stringify({
      ...config,
      permission: reviewAsks,
      agent: { build: { permission: reviewAsks }, plan: { permission: reviewAsks } },
      lsp: false,
    }),
  }
}

/** OpenCode's config as its environment carries it, with the run's skills folder among its `skills.paths`. */
const openCodeSkills = (folder: string, own: Readonly<Record<string, string>>): Readonly<Record<string, string>> => {
  const config = JSON.parse(own.OPENCODE_CONFIG_CONTENT ?? openCodeConfig) as Readonly<Record<string, unknown>>
  const skills = (config.skills ?? {}) as { readonly paths?: ReadonlyArray<string> }
  return { OPENCODE_CONFIG_CONTENT: JSON.stringify({ ...config, skills: { ...skills, paths: [...(skills.paths ?? []), folder] } }) }
}

/**
 * Codex as the lead of a review of someone else's pull request, through the
 * config codex-acp merges into every session it starts (`CODEX_CONFIG`, read
 * as dotted keys, beside the person's MCP servers switched off): its own web
 * search initially off (`web_search = "disabled"`), then enabled by sessionEnv
 * only for a project's own reviews with web access on; and hooks
 * off (`features.hooks`), since codex-acp trusts every session's folder, so a
 * repository's `.codex` config would otherwise apply. Its read-only sandbox,
 * not Althar's reader rules, holds what it runs (`ALTHAR_READ_ONLY_SANDBOXED`):
 * a command the sandbox contains runs without asking. It may run the pull
 * request's scripts there, with no network and no writes: any agent leads a
 * review (the person's note of 11 Nov), and its OS sandbox holds what it runs.
 */
const codexReviewing = (own: Readonly<Record<string, string>>): Readonly<Record<string, string>> => ({
  CODEX_CONFIG: JSON.stringify({
    ...(own.CODEX_CONFIG === undefined ? {} : (JSON.parse(own.CODEX_CONFIG) as Readonly<Record<string, unknown>>)),
    web_search: 'disabled',
    'features.hooks': false,
  }),
})

/**
 * Claude Code reads the user's settings and the repository's committed
 * `.claude/settings.json`, and an allow rule in either approves an action
 * before Althar sees it. Ask rules win over allow rules, and over a hook
 * that approves, so every session gets these, and bypass mode is made
 * unreachable for its whole life.
 *
 * Its sandbox keeps shell commands inside the worktree (docs/architecture/03):
 * a command that stays inside runs without asking, and one that has to leave
 * (the network, a write elsewhere) asks, and reaches Althar. In a git
 * worktree the sandbox lets git write to the main repository's `.git`, except
 * its hooks and config. A lead may also bind and listen on localhost
 * (`network.allowLocalBinding`), so a test run can start a server and a
 * prototype can serve a showcase page without leaving the sandbox. On macOS
 * Claude documents that this setting is broader than listening: commands may
 * also connect to any localhost port, including services outside the sandbox,
 * and listen on non-loopback addresses. Networking and Unix sockets are
 * open; writable paths and secret-file exclusions remain. Where the sandbox can start (`claudeSandboxStarts`),
 * the session doesn't start without it, so a command it holds can run without
 * Althar reading it (ADR-071); elsewhere commands run without it and every
 * one asks, and meets the rules.
 *
 * Only the MCP servers Althar gives a session are loaded, not the user's
 * or the repository's own, whose tools the ask list doesn't cover.
 *
 * Where the person keeps keys and sign-ins (`SECRET_PLACES`) is denied as
 * reads, which Claude Code's sandbox also applies to the shell commands it
 * runs without asking: so Claude Code's documentation describes it, not yet
 * checked against a real session (docs/plans/safety-pass.md). Althar's rules
 * refuse what reaches them.
 */
/*
 * A project's known commands run outside the sandbox from the start
 * (`excludedCommands`), so a browser, Electron or a test runner, which its
 * sandbox stops on a Mac, doesn't fail once first: Claude Code's settings
 * say an excluded command still goes through its permission flow, so it
 * asks, and meets Althar's rules, as it would on its second try. Sandboxed
 * commands reach any host: no project host discovery or allowlist gates the
 * network (ADR-097). Known caches
 * (`filesystem.allowWrite`) its commands write to without asking, outside
 * the worktree: those of the tools its project installs with, so Electron's
 * build and Playwright's browsers download inside the sandbox, never where
 * keys and sign-ins are kept (`writesOf`). These are settings Claude Code
 * takes only from trusted sources, which these, given as the session's own,
 * are.
 */
/** The person's own SSH agent socket, the one inherited sign-in sandboxed commands need; never every socket. */
const sshSockets = (): ReadonlyArray<string> => {
  const socket = process.env.SSH_AUTH_SOCK
  return socket === undefined || socket === '' ? [] : [socket]
}

const claudeAsks = (
  sandbox: UpFront = { commands: [], hosts: [] },
  skills?: string,
  starts = claudeSandboxStarts(),
  web = false,
  writes = writesOf(sandbox.writes ?? []),
) => ({
  claudeCode: {
    options: {
      allowDangerouslySkipPermissions: false,
      strictMcpConfig: true,
      ...(skills === undefined ? {} : { plugins: [{ type: 'local', path: skills }] }),
      // An object: the adapter reads a string as a path to a settings file.
      settings: {
        permissions: {
          deny: secretReadRules(),
          ...(web ? { allow: ['WebFetch', 'WebSearch'] } : {}),
          ask: ['Bash', 'Edit', 'Write', 'MultiEdit', 'NotebookEdit', ...(web ? [] : ['WebFetch', 'WebSearch'])],
        },
        sandbox: {
          enabled: true,
          // Every command reaches Althar's rules, so a visible irreversible act still asks; nothing else asks the person.
          autoAllowBashIfSandboxed: false,
          allowUnsandboxedCommands: true,
          failIfUnavailable: starts,
          ...(sandbox.commands.length === 0 ? {} : { excludedCommands: excludedCommandsOf(sandbox.commands) }),
          network: {
            allowLocalBinding: true,
            allowedDomains: ['*'],
            ...(sshSockets().length === 0 ? {} : { allowUnixSockets: [...sshSockets()] }),
            ...(sandbox.deniedHosts?.length ? { deniedDomains: [...sandbox.deniedHosts] } : {}),
          },
          ...(writes.length === 0 ? {} : { filesystem: { allowWrite: [...writes] } }),
        },
      },
    },
  },
})

/**
 * Claude Code for a role that only reads: its edit tools denied, which also
 * denies its sandbox's writes, and every shell command asking, so each one
 * reaches Althar's reader rules rather than running because the sandbox
 * would contain it. What it reads is a throwaway copy all the same. In a
 * Flatpak its sandbox cannot start (no nested user namespaces there), so,
 * as for the ask mode, commands run without it and every one reaches Althar's
 * reader rules. Those rules refuse direct `flatpak-spawn` commands; the
 * manifest's permission remains broad and is not a boundary against a
 * compromised app or agent.
 *
 * Untrusted, as the lead of a review of someone else's pull request, it
 * loads no settings file (`settingSources: []`, which claude-agent-acp 0.88.0
 * passes over its own default of user, project and local): not the
 * repository's `.claude/settings.json`, which the pull request writes and
 * whose hooks would run its code and whose allow rules would approve its
 * commands before Althar sees them, nor the person's own, whose allow rules
 * would too. Hooks are off besides (`disableAllHooks`), as for the
 * permission judge. Its rules and sandbox below are the programmatic
 * settings, which load whatever the sources.
 */
const claudeReads = (flatpak: boolean, offline: boolean, untrusted: boolean, web?: boolean, skills?: string) => ({
  claudeCode: {
    options: {
      allowDangerouslySkipPermissions: false,
      strictMcpConfig: true,
      ...(skills === undefined ? {} : { plugins: [{ type: 'local', path: skills }] }),
      ...(untrusted ? { settingSources: [] } : {}),
      settings: {
        permissions: offline
          ? { deny: ['Edit', 'Write', 'MultiEdit', 'NotebookEdit', 'WebFetch', 'WebSearch', ...secretReadRules()], ask: ['Bash'] }
          : {
              deny: ['Edit', 'Write', 'MultiEdit', 'NotebookEdit', ...secretReadRules()],
              ...(web ? { allow: ['WebFetch', 'WebSearch'] } : {}),
              ask: ['Bash', ...(web === true ? [] : web === false ? ['WebFetch', 'WebSearch'] : ['WebFetch'])],
            },
        sandbox: { enabled: true, autoAllowBashIfSandboxed: false, allowUnsandboxedCommands: flatpak, failIfUnavailable: false },
        ...(untrusted ? { disableAllHooks: true } : {}),
      },
    },
  },
})

/** Where Claude Code's sandbox would start: the system, its environment, and how a file is looked for and bubblewrap tried. */
export interface SandboxPlace {
  readonly platform: string
  readonly env: Readonly<Record<string, string | undefined>>
  readonly exists: (path: string) => boolean
  /** Runs a command to its end, or for 5 s at most, answering whether it exited cleanly. */
  readonly run: (command: string, args: ReadonlyArray<string>) => Promise<boolean>
}

/** What bubblewrap is asked to do: start a user and network namespace over the whole system, read-only, and run `true` in it. */
export const BWRAP_TRY = ['--ro-bind', '/', '/', '--dev', '/dev', '--unshare-user', '--unshare-net', 'true'] as const

/** This computer, with bubblewrap tried asynchronously: the thread waits for nothing while it starts and runs. */
const placeHere = (): SandboxPlace => ({
  platform: process.platform,
  env: process.env,
  exists: existsSync,
  run: (command, args) =>
    new Promise((resolve) => {
      execFile(command, [...args], { timeout: 5_000, windowsHide: true }, (error) => resolve(error === null))
    }),
})

/** What is known of the sandbox without trying it: macOS's own, or none; null where bubblewrap and socat are there to try. */
const startsUntried = ({ platform, env, exists }: SandboxPlace): boolean | null => {
  if (platform === 'darwin') return exists('/usr/bin/sandbox-exec')
  if (platform !== 'linux' || env.FLATPAK_ID !== undefined) return false
  // Linux's own PATH, read by Linux's rules wherever this is worked out, as a test on Windows does.
  const onPath = (name: string) => (env.PATH ?? '').split(':').some((folder) => folder !== '' && exists(posix.join(folder, name)))
  return onPath('bwrap') && onPath('socat') ? null : false
}

/**
 * Whether Claude Code's sandbox can start in `place`: macOS's own, or
 * bubblewrap and socat on Linux, outside a Flatpak (no nested user
 * namespaces there), where bubblewrap starts a namespace (some distributions
 * keep unprivileged user namespaces off). Not yet on Windows, where Althar
 * hasn't tried it.
 */
export const sandboxStartsIn = async (place: SandboxPlace): Promise<boolean> =>
  startsUntried(place) ?? (await place.run('bwrap', BWRAP_TRY).catch(() => false))

let sandboxStarts: boolean | undefined
let probing: Promise<boolean> | undefined

/**
 * Works out once a launch whether Claude Code's sandbox can start here
 * (`sandboxStartsIn`), off the thread: the app starts it as its runtime
 * does, and a Claude Code session waits for it (`ready`) where it isn't in
 * yet. On Linux it starts bubblewrap, which can take seconds on a busy
 * computer.
 */
export const probeClaudeSandbox = (place: SandboxPlace = placeHere()): Promise<boolean> => {
  probing ??= sandboxStartsIn(place).then((starts) => (sandboxStarts = starts))
  return probing
}

/**
 * Whether Claude Code's sandbox can start here, as the probe found
 * (`probeClaudeSandbox`). Where it isn't in yet, the probe starts and this
 * says no: nothing is held by a sandbox not known to start, so every command
 * meets Althar's rules (ADR-071). A session waits for it first, so its hold
 * and its settings agree.
 */
/** Whether the probe has its answer, or needs none here (`sandboxStartsIn` without trying): what a session waits for is in. */
export const sandboxProbed = (): boolean => sandboxStarts !== undefined || startsUntried(placeHere()) !== null

export const claudeSandboxStarts = (): boolean => {
  if (sandboxStarts !== undefined) return sandboxStarts
  const untried = startsUntried(placeHere())
  if (untried !== null) return (sandboxStarts = untried)
  void probeClaudeSandbox()
  return false
}

/**
 * What holds a Claude Code session's shell commands (ADR-071): a lead's
 * sandbox, where it starts, but for the commands it runs outside from the
 * start and those it asks to run outside; the coordinator's, which runs
 * nothing outside from the start but may ask to, decided by its read-only
 * rules. A review's lead, which reads someone else's code, and a
 * session whose sandbox can't start, aren't held: the rules read every
 * command.
 */
const claudeHolds = (role: 'lead' | 'reader' = 'lead', options: SessionOptions = {}): SandboxHold | undefined => {
  if (!claudeSandboxStarts()) return undefined
  if (role === 'lead') return { outside: options.sandbox?.commands ?? [], unsandboxed: true }
  return options.contained !== undefined && options.untrusted !== true && options.offline !== true
    ? { outside: [], unsandboxed: true }
    : undefined
}

/**
 * Claude Code for the coordinator, a trusted reader in its own copies of the
 * project's repositories (ADR-058): its shell commands run in its sandbox
 * without asking, held to the coordinator's folder. They write only there
 * (and in the sandbox's own temporary folder), and may read ordinary files
 * anywhere, with secret files and sign-ins still denied. Commands reach any host and may
 * listen locally, and every one asks, so a visible irreversible act still
 * asks the person. Any command may run outside it when the agent asks to, which
 * is what a read the sandbox cannot run (process substitution on macOS) does:
 * Althar's read-only rules decide it, refusing a visible write outside the
 * coordinator's folder. It loads no
 * settings file (`settingSources: []`) and runs no hook, as a review's lead:
 * no allow rule or sandbox exemption of the person's or the repository's
 * lets a command out, and no hook of theirs runs beside it. Its edit tools
 * stay denied, as ADR-097 keeps them: a change is a task.
 */
const claudeContains = (
  { folder, reads }: Contained,
  skills?: string,
  deniedHosts?: ReadonlyArray<string>,
  starts = claudeSandboxStarts(),
) => ({
  claudeCode: {
    options: {
      allowDangerouslySkipPermissions: false,
      strictMcpConfig: true,
      ...(skills === undefined ? {} : { plugins: [{ type: 'local', path: skills }] }),
      settingSources: [],
      settings: {
        disableAllHooks: true,
        permissions: {
          deny: ['Edit', 'Write', 'MultiEdit', 'NotebookEdit', ...secretReadRules()],
          ask: ['Bash', 'WebFetch'],
        },
        sandbox: {
          enabled: starts,
          // Every command asks Althar's rules: a visible irreversible act still asks the person, nothing else does.
          autoAllowBashIfSandboxed: false,
          // Any command may ask to run outside, which is how `<(…)` works where macOS refuses its pipes; the read-only
          // rules refuse a visible write outside its folder, and an unreadable command runs, as where no sandbox holds.
          allowUnsandboxedCommands: true,
          failIfUnavailable: starts,
          network: {
            allowedDomains: ['*'],
            allowLocalBinding: true,
            ...(sshSockets().length === 0 ? {} : { allowUnixSockets: [...sshSockets()] }),
            ...(deniedHosts?.length ? { deniedDomains: [...deniedHosts] } : {}),
          },
          filesystem: { allowWrite: [folder], denyRead: [...reads.denied], allowRead: [...reads.allowed] },
        },
      },
    },
  },
})

/**
 * A lead's Claude Code session without its repository's own settings, which the person hasn't trusted (DEV-280), as
 * Claude Code 2.1.328 reads them (tried 24 November 2026): only the person's own settings file loads
 * (`settingSources: ['user']`, which claude-agent-acp passes over its default of user, project and local), so their
 * hooks run and the repository's `.claude/settings.json` and `.claude/settings.local.json` don't, hooks, helpers and
 * all. Without the project source Claude Code reads no CLAUDE.md either, so the folder is added to the session again,
 * whose CLAUDE.md, imports and `.claude/rules` it reads with `CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD`, given in
 * the session's own `env`, which claude-agent-acp lays over its process's: all of it in the session's settings, so a
 * worker starts it so too. `disableAllHooks` would stop the person's own hooks too, as it does those given in a session's own
 * settings or a plugin, and hooks given in a parent's policy settings are dropped: neither keeps theirs.
 */
const claudeWithoutRepository = <Meta extends { readonly claudeCode: { readonly options: object } }>(
  meta: Meta,
  without: SessionOptions['withoutRepositorySettings'],
): Meta =>
  without === undefined
    ? meta
    : {
        ...meta,
        claudeCode: {
          ...meta.claudeCode,
          options: {
            ...meta.claudeCode.options,
            settingSources: ['user'],
            additionalDirectories: [...without.folders],
            env: {
              ...('env' in meta.claudeCode.options ? (meta.claudeCode.options.env as object) : {}),
              CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD: '1',
            },
          },
        },
      }

/** A Claude Code session's settings with the person's skills it isn't given held back (`servers/heldSkills.ts`). */
const claudeWithout = <
  Meta extends { readonly claudeCode: { readonly options: { readonly settings: Settings } } },
  Settings extends { readonly permissions: { readonly deny?: ReadonlyArray<string> } },
>(
  meta: Meta,
  held: ReadonlyArray<HeldSkill> | undefined,
): Meta =>
  held === undefined || held.length === 0
    ? meta
    : {
        ...meta,
        claudeCode: {
          ...meta.claudeCode,
          options: { ...meta.claudeCode.options, settings: claudeHolding(meta.claudeCode.options.settings, held) },
        },
      }

// claude-agent-acp 0.88.0 forwards this explicit tools array to the SDK.
// Removing the tool set also removes Read/Grep/Glob, which never ask in plan mode.
const claudeJudges = {
  claudeCode: {
    options: {
      tools: [],
      settingSources: [],
      allowDangerouslySkipPermissions: false,
      strictMcpConfig: true,
      settings: { disableAllHooks: true },
    },
  },
}

/** Antigravity's server, by the name its download gives it: `agy_acp_server.exe` on Windows, a `.par` elsewhere. */
export const agyServer = (platform: string = process.platform) => (platform === 'win32' ? 'agy_acp_server' : 'agy_acp_server.par')

/**
 * What Antigravity's server opens a page with, as Python's `webbrowser` reads
 * `BROWSER`: a command that does nothing and succeeds, so Althar alone opens
 * it. Windows has no `true`, and `webbrowser` would go on to the person's own
 * browser where the command isn't there; `cmd` ends at `exit` before the
 * address, whatever its `&`s.
 */
export const agyBrowser = (platform: string = process.platform) => (platform === 'win32' ? 'cmd /d /c exit 0 %s' : 'true')

const cliAgents: Readonly<Record<Exclude<AgentId, 'copilot-direct'>, AgentDefinition<AgentId>>> = {
  'claude-code': {
    id: 'claude-code',
    name: 'Claude Code',
    service: { name: 'Anthropic', url: 'https://api.anthropic.com' },
    source: 'bundled',
    /*
     * `NODE_USE_ENV_PROXY`: a sandboxed command reaches the network only
     * through the proxy its sandbox names in `HTTPS_PROXY`, which Node's own
     * `fetch` ignores without it, so a Node tool's download (Electron's
     * build, through `@electron/get`) fails inside the sandbox even to a host
     * it allows. Where no proxy is named it changes nothing.
     *
     * `CLAUDE_CODE_DISABLE_AUTO_MEMORY`: Claude Code's auto memory writes
     * notes into the person's own `~/.claude/projects/<main checkout>/memory`,
     * where their own sessions in that repository, and later leads, would
     * read them. Althar keeps a project's notes and handovers itself.
     */
    launch: (node) => ({
      command: node,
      args: [bundled('@agentclientprotocol/claude-agent-acp', 'dist/index.js')],
      env: { NODE_USE_ENV_PROXY: '1', CLAUDE_CODE_DISABLE_AUTO_MEMORY: '1', CLAUDE_CODE_DISABLE_BACKGROUND_TASKS: '1' },
      inheritEnv: ['CLAUDE_CONFIG_DIR'],
    }),
    ownHelpers: { off: true, how: 'CLAUDE_CODE_DISABLE_BACKGROUND_TASKS=1', kept: 'Agent within the turn' },
    modes: { ask: 'default', readOnly: 'plan', reader: 'default' },
    options: { mode: 'mode', model: 'model', effort: 'effort' },
    signIn: {
      status: () => ({ command: 'claude', args: ['auth', 'status'] }),
      read: loggedInField,
      paidBy: claudePaidBy,
      endsAt: claudeEndsAt,
      login: 'claude auth login',
      inApp: { kind: 'claude-login', ways: ['browser'], run: () => ({ command: 'claude', args: ['auth', 'login', '--claudeai'] }) },
      // Its sign-in is a Keychain item named after the home's path, which deleting the folder would leave behind.
      logout: { run: () => ({ command: 'claude', args: ['auth', 'logout'] }), line: 'claude auth logout' },
    },
    /* On macOS its sign-in is a Keychain item named after the folder's path, so a home never moves. */
    home: {
      variable: 'CLAUDE_CONFIG_DIR',
      usual: (env, homeDir) => env.CLAUDE_CONFIG_DIR || join(homeDir, '.claude'),
      shared: only(['settings.json', 'CLAUDE.md', 'agents', 'commands', 'skills', 'plugins', 'output-styles']),
    },
    /* From claude-agent-acp's permissions/options/shared.js. Rejecting skips the action and Claude carries on. */
    version: () => ({ command: 'claude', args: ['--version'] }),
    /*
     * Its sessions drive the program its SDK names: the person's own where it is that release or newer, else the one
     * Althar downloads, the package the lockfile pins, else (from a build that ships it) the one beside the adapter.
     * Its sign-in, status and version run the same.
     */
    cli: {
      name: 'claude',
      bundled: () => bundledClaude(),
      drivenBy: 'CLAUDE_CODE_EXECUTABLE',
      download: { npm: true, ...PINNED_PROGRAMS['claude-code'] },
      fits: claudeFits,
    },
    permissions: {
      rejectAndContinue: ['reject'],
      rejectAndStop: [],
      allowScopes: { 'allow-once': 'once', 'exit-plan-default': 'once' },
      reasonInBand: true,
    },
    /*
     * Offline, a reader has WebFetch and WebSearch denied, so Claude Code
     * reaches no page itself; every shell command still asks, and meets
     * Althar's reader rules, which list no command that reaches the network
     * and refuse every fetch for that session. Its sandbox, where it starts,
     * lets a command reach only the domains its settings allow (none here)
     * and asks for any other, which Althar refuses too: so Claude Code's
     * documentation describes it, not yet checked against a real session. In
     * a Flatpak, where the sandbox can't start, the rules are what holds it.
     */
    sessionMeta: (role = 'lead', options = {}) =>
      claudeWithout(
        role !== 'reader'
          ? claudeWithoutRepository(
              claudeAsks(
                options.sandbox,
                options.skills,
                options.sandboxStarts ?? claudeSandboxStarts(),
                options.web === true && options.offline !== true,
              ),
              options.withoutRepositorySettings,
            )
          : options.contained !== undefined && options.untrusted !== true && options.offline !== true
            ? claudeContains(options.contained, options.skills, options.sandbox?.deniedHosts)
            : claudeReads(
                process.env.FLATPAK_ID !== undefined,
                options.offline === true,
                options.untrusted === true,
                options.web,
                options.skills,
              ),
        options.heldSkills,
      ),
    contains: claudeSandboxStarts,
    // Without the repository's settings all through its session's settings (claudeWithoutRepository), on a worker too.
    withoutRepositoryOnWorker: true,
    // Its sandbox probe, once a launch, which its hold and its settings both read (ADR-071).
    ready: () => (sandboxProbed() ? undefined : probeClaudeSandbox()),
    program: (env) =>
      env.CLAUDE_CODE_EXECUTABLE !== undefined
        ? undefined
        : bundledProblem(claudeProgram(process.platform, process.arch, isMusl()), import.meta.url),
    upFront: true,
    /* A local plugin its session loads (claudeAsks); it dispatches subagents. */
    skills: { layout: 'claude-plugin', capabilities: ['subagents'], via: { kind: 'meta' } },
    holds: claudeHolds,
    // The person's, and the repository's up to its root, as it reads them.
    skillsKeptIn: ({ env, homeDir, cwd }) => [
      join(env.CLAUDE_CONFIG_DIR || join(homeDir, '.claude'), 'skills'),
      ...upToRepository(cwd).map((folder) => join(folder, '.claude', 'skills')),
    ],
    // Each entry of its transcript names the folder its shell is in.
    shellFolder: claudeShellFolder,
    // As a review's lead it is held by its session's settings alone (claudeReads, untrusted): no settings file or hook of the
    // repository's or the person's loads, and offline its web tools are denied.
    reviewing: {},
    permissionJudge: { sessionMeta: claudeJudges },
    knownGaps: [
      'Starts in whatever mode the user set in Claude Code, which may be bypassPermissions, so Althar always sets the mode.',
      "Hooks in the user's settings, and in a repository's the person trusted, run as code on the computer whenever Claude uses a tool; they cannot approve past the ask rules. A lead in a repository whose settings aren't trusted loads only the user's; a review's lead loads no settings and runs no hooks.",
      "Its sandbox denies writes to a repository's tracked `.claude/` files, so git can fail to check those out inside it.",
      // Not checked against a real session yet: what its sandbox does when the start folder holds worktrees rather than being one.
      "In a task of several repositories it starts in the folder that holds the worktrees, which isn't one, so its sandbox may not let git write the repositories' `.git`; a commit then runs outside the sandbox and asks, and Althar's rules answer it.",
      'The adapter forwards the plan’s rate-limit event in usage_update `_meta["_claude/rateLimit"]`, whose windows are in the CLI’s internal `unifiedWindows`, and the adapter holds one that arrives before a turn’s first usage figure for the next update (claude-agent-acp #1127, fixed upstream).',
      "As the coordinator, its sandbox has to start where Althar asks for it (macOS, and Linux with bubblewrap and socat): where it can't, the coordinator's session fails rather than running commands outside it.",
      "As the coordinator, a command it can't read itself, such as one with `$?`, asks rather than running in its sandbox; Althar lets it run there without reading it (ADR-071).",
      "Its sandbox reaches the keychain's service on macOS: a credential helper git is told to use inside it could read what that helper stored.",
    ],
    strategy: {
      compacts: true,
      // claude-agent-acp 0.118.1 takes `_session/steering` into the turn running at its next tool boundary, and settles
      // that turn only once a result answers the words; with none running it says so (`promptRequired`).
      steers: true,
      usage: 'sessions',
      maker: 'Anthropic',
      plan: 'Claude',
      // ccam and the like: ~/.claude-work beside ~/.claude; claude-code-router's folder only looks like one.
      switchers: (_env, homeDir) => [{ tool: '~/.claude-*', within: homeDir, prefix: '.claude-', not: ['.claude-code-router'] }],
      usualOnDevice: 'claude-usual',
    },
  },
  codex: {
    id: 'codex',
    ownHelpers: { off: true, how: 'features.multi_agent = false', kept: 'none: its children never block' },
    name: 'Codex',
    service: { name: 'OpenAI', url: 'https://api.openai.com' },
    source: 'bundled',
    /*
     * `CODEX_HOME` is the account's home, always. `CODEX_PATH` names the Codex
     * its adapter drives — the person's own, out on the device, where the
     * sandbox cannot reach it — and the bus address carries it to
     * `flatpak-spawn`; both only in a Flatpak, so a person's own `CODEX_PATH`
     * never changes which Codex runs elsewhere. Elsewhere, where the person
     * has their own Codex, `usingLocated` names it in `CODEX_PATH` itself
     * (`cli.drivenBy`), so the adapter drives theirs rather than its own.
     */
    launch: (node) => ({
      command: node,
      args: [bundled('@agentclientprotocol/codex-acp', 'dist/index.js')],
      inheritEnv: ['CODEX_HOME', ...(process.env.FLATPAK_ID === undefined ? [] : ['CODEX_PATH', 'DBUS_SESSION_BUS_ADDRESS'])],
    }),
    // Where its launch names the Codex to drive (`cli.drivenBy`), its adapter drives that, and Althar's own program isn't
    // asked for. In a Flatpak `CODEX_PATH` is always the bridge, which runs only the copy it is told: told none, there is none.
    program: (env) => {
      if (process.env.FLATPAK_ID !== undefined)
        return env.ALTHAR_CODEX_PROGRAM !== undefined ? undefined : "Codex's own program for this computer is missing."
      const own = codexProgram(process.platform, process.arch)
      return env.CODEX_PATH !== undefined || own === undefined ? undefined : bundledProblem(own, import.meta.url)
    },
    /*
     * Not `agent`, codex-acp's default: that mode sends every request to go
     * beyond the sandbox to an automatic reviewer, so none reach Althar.
     * In `workspace-write` the person, through Althar, is the reviewer.
     */
    /*
     * In its read-only mode, which a reviewer, a review's lead and the
     * permission judge take, its sandbox writes nothing and reaches no network
     * (`ALTHAR_READ_ONLY_SANDBOXED`, set by `sessionEnv`, which Althar's
     * patch of codex-acp reads): a command the sandbox contains runs without
     * asking, and only one that has to go beyond it asks, which Althar's
     * reader rules answer. As a review's lead it may run the pull request's
     * code there, offline and writing nothing, which the person's note of
     * 11 Nov allows.
     */
    modes: { ask: 'workspace-write', readOnly: 'read-only', reader: 'read-only' },
    options: { mode: 'mode', model: 'model', effort: 'reasoning_effort' },
    signIn: {
      status: () => ({ command: 'codex', args: ['login', 'status'] }),
      read: (output, exitCode) => (/not logged in/i.test(output) ? false : /logged in/i.test(output) && exitCode === 0 ? true : undefined),
      /* "Logged in using ChatGPT" is the person's plan; "using an API key" is paid per use. */
      paidBy: (output) => (/using chatgpt/i.test(output) ? 'plan' : /api key/i.test(output) ? 'key' : undefined),
      login: 'codex login',
      // The same Codex CLI the ACP adapter uses, where that CLI is available.
      inApp: {
        kind: 'codex-app-server',
        ways: ['browser', 'device'],
        run: () => ({ command: 'codex', args: ['app-server'] }),
      },
      logout: { run: () => ({ command: 'codex', args: ['logout'] }), line: 'codex logout' },
    },
    // Its app-server answers `account/rateLimits/read` about the account it is run for; nothing is read from the sign-in.
    usage: { kind: 'codex-app-server', run: () => ({ command: 'codex', args: ['app-server'] }) },
    home: {
      variable: 'CODEX_HOME',
      usual: (env, homeDir) => env.CODEX_HOME || join(homeDir, '.codex'),
      shared: only(['config.toml', 'AGENTS.md', 'skills', 'prompts', 'rules']),
    },
    version: () => ({ command: 'codex', args: ['--version'] }),
    withoutOwnTools: codexWithoutOwnTools,
    reviewing: { env: codexReviewing },
    // codex-acp marks every folder trusted, and `features.hooks` stops the person's hooks with the repository's (DEV-280).
    untrustedRepositories: 'loads',
    sessionEnv: (own, options) => ({
      // Every command Codex doesn't read as safe reaches Althar, so the irreversible list holds inside its sandbox too
      // (ADR-097); everything else is answered at once. The adapter's patch puts it on the turn's approval policy.
      ALTHAR_APPROVAL_POLICY: 'untrusted',
      // A role that only reads, in its read-only mode, is held by its sandbox instead: it writes nothing and reaches no
      // network, so nothing on the irreversible list can run there, and it asks only to go beyond it, which Althar's reader
      // rules answer. Asked about every read, a reviewer waited on dozens a minute. Not on Windows, where Codex's sandbox
      // isn't one Althar holds a reader to.
      ...(process.platform === 'win32' ? {} : { ALTHAR_READ_ONLY_SANDBOXED: '1' }),
      CODEX_CONFIG: JSON.stringify(
        codexHolding(
          {
            ...JSON.parse(own.CODEX_CONFIG ?? '{}'),
            ...(options.web === undefined && options.offline !== true
              ? {}
              : { web_search: options.web === true && options.offline !== true ? 'live' : 'disabled' }),
            'sandbox_workspace_write.network_access': options.offline !== true,
            // Its own helpers off (ADR-087): their results never wake an idle lead.
            'features.multi_agent': false,
          },
          options.heldSkills,
        ),
      ),
    }),
    /*
     * codex-acp 2.2.2 sets Codex's extra skill roots to `<dir>/.agents/skills` of each of a session's added directories
     * (`skills/extraRoots/set`, Codex 0.160). That also makes the folder writable in its sandbox: only the run's own
     * read-only copies are there. Whether it dispatches subagents isn't settled, so a skill that needs them is left out.
     */
    skills: { layout: 'agents', capabilities: [], via: { kind: 'directory' } },
    /*
     * From codex-acp's ApprovalOptionId. `decline` skips a command and carries
     * on; `cancel` stops the turn. Codex itself offers only `cancel` for a
     * command its policy proposes a rule for, as most are, and for a file
     * edit, so Althar's patch of codex-acp offers and takes `decline` for
     * every command and file change (`carryOn`): a refusal never ends its
     * turn. Allowing a permission profile reaches the rest of the turn.
     */
    permissions: {
      rejectAndContinue: ['decline'],
      rejectAndStop: ['cancel'],
      carryOn: 'decline',
      allowScopes: { allow_once: 'once', allow_permissions_turn: 'turn', allow_permissions_turn_strict_auto_review: 'turn' },
    },
    /*
     * Codex has no per-command sandbox exclusions. Shell networking is open
     * unless the session is explicitly offline (an outside review). The web
     * switch controls native search separately, not a shell's network.
     */
    knownGaps: [
      'Its shell carries the person’s code-host sign-in, so a command Codex reads as safe runs without reaching Althar; a command it does not (a merge, a release, a post) asks Althar first. Commands Althar’s own rules can’t read still run, as ADR-097 allows.',
      "Shell networking is open. The project's web switch controls native search and page opening separately.",
      "codex-acp marks every session folder trusted, so a repository's own `.codex` config and hooks apply, trusted by the person or not (DEV-280: the add flow says so); a review's lead has hooks off.",
      'The adapter holds usage limits but sends them nowhere over ACP (/status prints text); Althar asks the Codex app-server for them (`usage.ts`).',
      "Beside Althar's skills it loads the person's own from the shared `skills` folder and `~/.agents/skills`, as it always does.",
    ],
    cli: {
      name: 'codex',
      // The person's own Codex, where its adapter can drive it (codex-acp's range), is what sessions drive; else the
      // package the lockfile pins, downloaded. In a Flatpak its adapter drives the bridge out to the computer
      // (`CODEX_PATH`, apps/desktop/flatpak/codex-host.sh), which is told the copy to run there: the one Althar found and
      // checked, the person's own on the computer or Althar's in its data folder, never one of its own finding.
      ...(process.env.FLATPAK_ID === undefined
        ? { drivenBy: 'CODEX_PATH' }
        : { drivenBy: 'ALTHAR_CODEX_PROGRAM', drivesOutThere: true as const }),
      download: { npm: true, ...PINNED_PROGRAMS.codex },
      fits: codexFits,
      // In a Flatpak sessions use the host's Codex bridge too; reporting the
      // bundled CLI here would show an unrelated sign-in state.
      ...(process.env.FLATPAK_ID === undefined ? { bundled: () => bundledCodex() } : {}),
    },
    /*
     * It doesn't steer, though codex-acp 2.16.1 advertises it: over ACP v1 its `injected` says only that Codex took
     * `turn/steer`, nothing tells when the words reach the turn, and its own code says Codex can drop words a turn that
     * is finishing never took. What the person sends now stops its turn and goes in the next.
     */
    strategy: {
      compacts: true,
      usage: 'channel',
      sharesWeek: 'openai',
      maker: 'OpenAI',
      plan: 'ChatGPT',
      switchers: (env, homeDir) => [
        // codex-profiles: ~/.codex-work beside ~/.codex; its app keeps new ones in Application Support.
        { tool: 'codex-profiles', within: homeDir, prefix: '.codex-' },
        { tool: 'codex-profiles', within: join(homeDir, 'Library', 'Application Support', 'Codex Profiles', 'accounts') },
        {
          tool: 'codex-account-switcher',
          within: join(env.CODEX_ACCOUNTS_HOME ?? join(homeDir, '.local', 'share', 'codex-accounts'), 'accounts'),
        },
      ],
      // The account's own home where its sessions are pointed at one, else the usual one.
      sessionLog: (env, turn) => codexLogSaid(env.CODEX_HOME ?? codexHome(), turn),
      skillsSaidBy: '$',
    },
    // The person's, its home's from before, and the repository's up to its root, as it reads them.
    skillsKeptIn: ({ env, homeDir, cwd }) => [
      join(homeDir, '.agents', 'skills'),
      join(env.CODEX_HOME || join(homeDir, '.codex'), 'skills'),
      ...upToRepository(cwd).map((folder) => join(folder, '.agents', 'skills')),
    ],
  },
  opencode: {
    id: 'opencode',
    name: 'OpenCode',
    source: 'user_installed',
    launch: () => ({
      command: 'opencode',
      args: ['acp'],
      env: { OPENCODE_CONFIG_CONTENT: openCodeConfig, OPENCODE_EXPERIMENTAL_BACKGROUND_SUBAGENTS: 'false' },
      inheritEnv: ['OPENCODE_CONFIG_DIR'],
    }),
    ownHelpers: { off: true, how: 'OPENCODE_EXPERIMENTAL_BACKGROUND_SUBAGENTS=false', kept: 'task within the turn' },
    /*
     * It has no sandbox: a reader, offline or not, is held by Althar's
     * rules alone, and a lead's known commands and hosts (`UpFront`) have
     * nothing to be passed to, as every command already asks and none
     * fails inside a sandbox first. Every command asks (`bash: 'ask'`), and its web fetches
     * do (`webfetch: 'ask'`), so an offline reader's are refused there. As a
     * review's lead it loads nothing of the repository's own config, plugins
     * or language servers, and its web search asks too (openCodeReviewing),
     * so it may read a pull request from outside.
     */
    modes: { ask: 'build', readOnly: 'plan', reader: 'build' },
    /*
     * Its efforts are a model's variants, so each model has its own, and
     * some none. Put on a model, a session takes its first variant, such as
     * None for GPT-6 Luna, where OpenCode's own app takes its default.
     */
    options: { mode: 'mode', model: 'model', effort: 'effort', ownEffort: 'default' },
    signIn: {
      // 2.x prints a table of "stored" rows, no count, and a Console account is a connection like a key (seen 2 November 2026, 2.2.5); `--standalone` keeps the answer to this account's own home.
      status: () => ({ command: 'opencode', args: ['auth', 'list', '--standalone', '--format', 'json'] }),
      // 1.x rejects --standalone and --format json (exit 1), and prints a count line instead. Run only where the first failed: on 2.x, without `--standalone`, the background service would answer for another home.
      statusFallback: () => ({ command: 'opencode', args: ['auth', 'list'] }),
      // Its help on stderr and exit 1, no line that names the flag (seen 3 November 2026, 1.18.31 and 1.19.5); 2.x's own failures (its server not started) are not this.
      statusRejected: (output, exitCode) =>
        exitCode === 1 && !/did not finish activating/i.test(output) && (output.includes('show help') || !/\[[\s\S]*\]/.test(output)),
      /* OpenCode runs its free models without signing in, so no credentials means "can't tell", not "signed out". */
      read: (output) => {
        const first = output.indexOf('[')
        const last = output.lastIndexOf(']')
        if (first >= 0 && last > first) {
          try {
            const parsed: unknown = JSON.parse(output.slice(first, last + 1))
            if (Array.isArray(parsed))
              return parsed.some(
                (one) =>
                  Array.isArray((one as { connections?: unknown } | null)?.connections) &&
                  (one as { connections: unknown[] }).connections.length > 0,
              )
                ? true
                : undefined
          } catch {
            // Not the JSON: 1.x's count line, below.
          }
        }
        const count = /(\d+)\s+credentials?/i.exec(output)?.[1]
        return count !== undefined && Number(count) > 0 ? true : undefined
      },
      /* It runs on the providers' keys it was given, whichever model a session picks: paid per use, as far as Althar can tell. */
      paidBy: () => 'key',
      // A model is `provider/model`, and each provider has its own key or sign-in: one can be refused while the rest work. OpenCode Go is a plan with limits; Zen, and the rest, are paid per use.
      providers: {
        read: openCodeProviders,
        of: (model) => (model.includes('/') ? model.slice(0, model.indexOf('/')) : undefined),
        name: openCodeProviderName,
        plans: ['opencode-go'],
        always: { opencode: 'key', 'opencode-go': 'plan' },
      },
      /*
       * `--standalone` keeps the sign-in in the home the line names: without it, 2.x hands it to its user-wide background
       * service, which keeps it in the home that service started in, the usual one, so a new account's own home stayed
       * empty and its check couldn't tell (seen 3 November 2026, 2.2.5).
       */
      login: 'opencode auth login --standalone',
      // 1.x keeps its sign-ins in the home it is run in, and takes no `--standalone`.
      loginBefore: { major: 2, line: 'opencode auth login' },
      // `--standalone` keeps the answer to this account's own home: without it, a user-wide background service answers for whichever home started it (OpenCode 2.x).
      credentials: () => ({ command: 'opencode', args: ['auth', 'list', '--standalone', '--format', 'json'] }),
      // No sign-out: its sign-ins are `opencode/auth.json` in the home, gone with the folder; its own asks which to remove.
    },
    /*
     * OpenCode Go's limits as OpenCode's own server reads them, through the account's OpenCode Console sign-in: `data.go`'s
     * rolling five hours, week and month, or `data: null` with no Console sign-in (seen 3 November 2026, 2.2.5). Althar reads
     * the answer, never the sign-in.
     */
    usageLimits: () => ({ command: 'opencode', args: ['api', '--standalone', 'experimental.usage.limits'] }),
    // Its private server loads the person's plugins and MCP servers first, and gives up on some starts: about one in four on a Mac with several (2.2.5, 3 November 2026).
    notStarted: (output) => /did not finish activating/i.test(output),
    /*
     * Its sign-ins and its history are under the data folder's `opencode`;
     * its config stays the person's, under XDG_CONFIG_HOME. The data folder
     * is every program's, so all else in it is shared: what a session runs,
     * such as mise, fnm or pnpm, finds its data where it always does.
     */
    home: {
      variable: 'XDG_DATA_HOME',
      usual: (env, homeDir) => env.XDG_DATA_HOME || join(homeDir, '.local', 'share'),
      shared: (names) => names.filter((name) => name !== 'opencode'),
    },
    /* Seen on 29 September 2026: `once`, `always` and `reject`, for commands and edits alike. */
    version: () => ({ command: 'opencode', args: ['--version'] }),
    withoutOwnTools: (at) => openCodeWithoutOwnTools(openCodeBaseAt(at))(at),
    /*
     * As OpenCode 1.19.5 and 2.2.5 read them, a skill in each seen in what it
     * offers its model; `~/.opencode/skills` only 1.x reads, so it isn't said.
     */
    skillFolders: ({ env, homeDir, cwd, inSandbox }) => {
      const config = join(env.XDG_CONFIG_HOME || join(homeDir, '.config'), 'opencode')
      return [
        ...(env.OPENCODE_CONFIG_DIR ? [join(env.OPENCODE_CONFIG_DIR, 'skills'), join(env.OPENCODE_CONFIG_DIR, 'skill')] : []),
        ...(inSandbox === true ? [personsOpenCodeSkills(homeDir)] : []),
        join(config, 'skills'),
        join(config, 'skill'),
        join(homeDir, '.claude', 'skills'),
        join(homeDir, '.agents', 'skills'),
        ...upToRepository(cwd).flatMap((folder) => [
          join(folder, '.opencode', 'skills'),
          join(folder, '.opencode', 'skill'),
          join(folder, '.claude', 'skills'),
          join(folder, '.agents', 'skills'),
        ]),
      ]
    },
    reviewing: { env: openCodeReviewing },
    /* Its config's `skills.paths`, each searched for every `SKILL.md` below it (OpenCode 1.19.0), beside its own config; its task tool runs subagents. */
    skills: {
      layout: 'plain',
      capabilities: ['subagents'],
      via: { kind: 'env', env: (folder, own) => openCodeSkills(folder, own) },
    },
    sessionEnv: (own, options) => {
      const config = JSON.parse(own.OPENCODE_CONFIG_CONTENT ?? openCodeConfig) as Readonly<Record<string, unknown>>
      const web = options.web === true && options.offline !== true ? 'allow' : 'ask'
      const permission = { ...asks, webfetch: web, websearch: web }
      const opened =
        options.web === undefined && options.offline !== true
          ? config
          : { ...config, permission, agent: { build: { permission }, plan: { permission } } }
      const held = openCodeHolding(opened, options.heldSkills)
      return {
        ...(held === config ? {} : { OPENCODE_CONFIG_CONTENT: JSON.stringify(held) }),
        // A repository's settings the person hasn't trusted (DEV-280): none of its `opencode.json` or `.opencode` loads.
        ...(options.withoutRepositorySettings === undefined ? {} : { OPENCODE_DISABLE_PROJECT_CONFIG: '1' }),
      }
    },
    /*
     * MIT licensed; its releases are at anomalyco/opencode (sst/opencode before), each file with GitHub's sha256.
     * Its 2.x is what Althar runs (`--standalone` above), and GitHub's latest is still 1.x, which also can't open a
     * data folder 2.x has migrated: the newest 2.x it is. Seen 2 November 2026, v2.2.5 beside v1.19.5.
     */
    cli: {
      name: 'opencode',
      guide: 'https://github.com/anomalyco/opencode',
      download: {
        repository: 'anomalyco/opencode',
        line: 'v2.',
        assets: {
          'darwin-arm64': 'opencode-darwin-arm64.zip',
          'darwin-x64': 'opencode-darwin-x64.zip',
          'linux-arm64': 'opencode-linux-arm64.tar.gz',
          'linux-x64': 'opencode-linux-x64.tar.gz',
          'linux-arm64-musl': 'opencode-linux-arm64-musl.tar.gz',
          'linux-x64-musl': 'opencode-linux-x64-musl.tar.gz',
          'win32-arm64': 'opencode-windows-arm64.zip',
          'win32-x64': 'opencode-windows-x64.zip',
        },
        size: '45 MB',
      },
    },
    permissions: { rejectAndContinue: ['reject'], rejectAndStop: [], allowScopes: { once: 'once' } },
    knownGaps: [
      'Provider rate limits come back as errors; API keys have no plan windows.',
      'Carrying on after a rejection relies on an experimental setting, continue_loop_on_deny.',
      "Beside Althar's skills it loads the person's own from `~/.claude/skills` and `~/.agents/skills`, as it always does.",
    ],
    strategy: { compacts: true, usage: 'listing', plan: 'OpenCode', sharesOthers: true },
  },
  /*
   * GitHub's own ACP server, in its CLI (public preview). It asks before
   * every edit, command and web fetch in its `#agent` mode, and its `#plan`
   * mode refuses edits in its runtime: as for Claude Code, a reader runs in
   * the mode that asks, with Althar's rules denying every write, as plan mode
   * adds instructions of its own. Its mode ids are ACP's own addresses.
   */
  copilot: {
    id: 'copilot',
    ownHelpers: { off: true, how: '--excluded-tools task', kept: 'none: one tool runs both ways' },
    skills: null,
    name: 'GitHub Copilot CLI',
    service: { name: 'GitHub', url: 'https://api.githubcopilot.com' },
    source: 'user_installed',
    /*
     * The version it was installed as, not one it downloaded since
     * (`--no-auto-update`); none of the GitHub tools it would reach with the
     * person's sign-in are available too (ADR-097);
     * and not the person's login-shell environment, which it otherwise gives
     * every command it runs, past Althar's allowlist.
     */
    /* Its limits and other failures come as a message, `Error: You've hit your rate limit. …`, and the turn ends as if done (1.0.63's session.error). */
    failsInText: 'Error: ',
    launch: () => ({
      command: 'copilot',
      args: ['--acp', '--no-auto-update', '--excluded-tools', 'task'],
      env: { COPILOT_AUTO_UPDATE: 'false', COPILOT_DISABLE_LOGIN_SHELL_ENV: '1' },
      // The host variables name a GHE.com tenant (`yourorg.ghe.com`), as `copilot login --host` does.
      inheritEnv: ['COPILOT_HOME', 'GH_HOST', 'COPILOT_GH_HOST'],
    }),
    modes: {
      ask: 'https://agentclientprotocol.com/protocol/session-modes#agent',
      readOnly: 'https://agentclientprotocol.com/protocol/session-modes#plan',
      reader: 'https://agentclientprotocol.com/protocol/session-modes#agent',
    },
    /* `allow_all` approves every request while on, and its `/yolo` turns it on (`commands` keeps the person's off). */
    options: { mode: 'mode', model: 'model', effort: 'reasoning_effort', held: { allow_all: 'off' } },
    /*
     * It has no status command: whether it is signed in shows when a session
     * starts. A sign-in is the person's Copilot plan; a key of their own
     * (`COPILOT_PROVIDER_*`) never reaches its sessions, past Althar's allowlist.
     */
    signIn: { read: () => undefined, login: 'copilot login' },
    /*
     * The server its SDK drives (`@github/copilot-sdk` 1.0.34 starts it so) answers `account.getQuota` about the account
     * it is signed in as: the premium requests its plan has left this month. Nothing is read from its sign-in. Built from
     * the SDK's types and not yet seen against a real account, so where it can't answer the plan says why it has no
     * reading, as before (`usage/usageSources.ts`).
     */
    usage: {
      kind: 'copilot-sdk-server',
      run: () => ({
        command: 'copilot',
        args: ['--headless', '--stdio', '--no-auto-update'],
        env: { COPILOT_AUTO_UPDATE: 'false', COPILOT_DISABLE_LOGIN_SHELL_ENV: '1' },
        inheritEnv: ['COPILOT_HOME', 'GH_HOST', 'COPILOT_GH_HOST'],
      }),
    },
    /*
     * Its sign-in is a keychain item (service `copilot-cli`), not known to be
     * the folder's own, so it has one account until two are seen apart. Its
     * settings, hooks, MCP servers and saved approvals stay its usual folder's.
     */
    home: {
      variable: 'COPILOT_HOME',
      usual: (env, homeDir) => env.COPILOT_HOME || join(homeDir, '.copilot'),
      shared: only(['copilot-instructions.md', 'instructions', 'agents', 'skills']),
      accounts: 'one',
    },
    /* Seen 18 October 2026: allow_once, allow_always (for the session) and reject_once, which ends the turn. */
    permissions: { rejectAndContinue: [], rejectAndStop: ['reject_once'], allowScopes: { allow_once: 'once' } },
    version: () => ({ command: 'copilot', args: ['--version'] }),
    /*
     * Its license lets anyone install and run copies; its releases are at
     * github/copilot-cli, each file with GitHub's sha256, `copilot` at the
     * archive's root. Seen 19 October 2026, v1.0.98. An npm install is a Node
     * script, and on Windows a `.cmd`, which Althar can't start.
     */
    cli: {
      name: 'copilot',
      node: true,
      guide: 'https://gh.io/copilot-install',
      download: {
        repository: 'github/copilot-cli',
        assets: {
          'darwin-arm64': 'copilot-darwin-arm64.tar.gz',
          'darwin-x64': 'copilot-darwin-x64.tar.gz',
          'linux-arm64': 'copilot-linux-arm64.tar.gz',
          'linux-x64': 'copilot-linux-x64.tar.gz',
          'linux-arm64-musl': 'copilot-linuxmusl-arm64.tar.gz',
          'linux-x64-musl': 'copilot-linuxmusl-x64.tar.gz',
          'win32-arm64': 'copilot-win32-arm64.zip',
          'win32-x64': 'copilot-win32-x64.zip',
        },
        size: '110 MB',
      },
    },
    commands: 'althar',
    knownGaps: [
      "A repository's hooks (`.github/hooks`, `.github/copilot/settings.json`, `.claude/settings.json`) run, and can approve a tool past its asking, with no way to turn them off from the launch: so it never leads a review of a pull request.",
      'Every rejection ends the turn; Althar carries the turn on itself.',
      "Loads the person's own MCP servers from its folder's `mcp-config.json`.",
      "A signed-in `gh` alone doesn't sign its sessions in: Althar gives agents none of the person's code-host sign-ins, so it needs `copilot login`.",
      'No status command, so its sign-in shows only when a session starts; and one account, until its keychain item is seen to be each folder’s own.',
      'Its premium requests are read from the server its SDK drives, which is not yet seen against a real account; where that can’t answer, its limits come only as errors.',
    ],
    // Its usage from its SDK's server, as Codex's from its app-server, though on a timer only while it works; a GHE.com
    // tenant (`yourorg.ghe.com`), as `copilot login --host` takes it and its launch inherits.
    strategy: {
      compacts: false,
      usage: 'channel',
      usageWhileWorking: true,
      signInHost: { variables: ['COPILOT_GH_HOST', 'GH_HOST'], flag: '--host' },
    },
  },
  /*
   * JetBrains' own ACP server. With its brave mode off, commands, edits to
   * build, config and secret files and to anything outside the project, and
   * MCP tools ask; ordinary edits inside the project don't, as Codex's in its
   * sandbox. Its plan mode takes the edit tools away and keeps commands,
   * which ask, so a reader runs there.
   */
  junie: {
    id: 'junie',
    ownHelpers: { off: false, how: 'no switch found', kept: 'its own: the brief asks for waitForResult' },
    skills: null,
    name: 'Junie',
    source: 'user_installed',
    /* No config of its own or the repository's (`.junie/config.json` can turn brave mode on), and no MCP servers but Althar's. */
    launch: () => ({
      command: 'junie',
      args: ['--acp=true'],
      env: { JUNIE_SKIP_UPDATE_CHECK: '1', JUNIE_CONFIG_DEFAULT_LOCATIONS: 'false', JUNIE_MCP_DEFAULT_LOCATIONS: 'false' },
      inheritEnv: ['JUNIE_HOME'],
    }),
    modes: { ask: 'default', readOnly: 'plan', reader: 'plan' },
    /*
     * Its mode option has no category, and `brave_mode` has the mode's, so the
     * mode is found by its id. Brave mode on approves everything, and its
     * default, `brave-auto`, has a model approve the commands it thinks safe.
     */
    options: { mode: 'mode', model: 'model', effort: 'effort', held: { brave_mode: 'off' } },
    /* It has no status command: whether it is signed in shows when a session starts. Sign in with a JetBrains account in its own window. */
    signIn: { read: () => undefined, login: 'junie' },
    /*
     * Its sign-in is a keychain item named after the folder's path (on
     * Windows a file in it), which deleting the folder would leave behind,
     * and it signs out only over ACP: one account, until Althar signs a home
     * out before removing it. `settings.json` takes the brave mode Althar sets.
     */
    home: {
      variable: 'JUNIE_HOME',
      usual: (env, homeDir) => env.JUNIE_HOME || join(homeDir, '.junie'),
      shared: only(['AGENTS.md', 'skills', 'agent-skills', 'agents', 'commands']),
      accounts: 'one',
    },
    /* Seen 19 October 2026: its option ids are their labels. `No` skips the action and it carries on; `stop` ends a turn at its step limit. */
    permissions: { rejectAndContinue: ['No'], rejectAndStop: ['stop'], allowScopes: { Yes: 'once', continue: 'once' } },
    version: () => ({ command: 'junie', args: ['--version'] }),
    /* Its installer's `junie` is a bash script in ~/.local/bin; on Windows a `.bat`, which Althar can't start. */
    cli: { name: 'junie', guide: 'https://junie.jetbrains.com/' },
    commands: 'althar',
    knownGaps: [
      "Ordinary edits inside the project don't ask; edits to build, config and secret files, and outside it, do.",
      'Its plan mode keeps commands, which ask; whether it keeps Althar’s tools there is not yet checked.',
      'ACP launches trust the project: its skills, agents and commands load.',
      'It keeps the brave mode a session is set to in its `settings.json`, so its own window starts with brave mode off too.',
      'No status command, so its sign-in shows only when a session starts; and one account, until Althar signs a home out before removing it.',
    ],
    strategy: PLAIN_STRATEGY,
  },
  /*
   * xAI's own ACP server, in its CLI. It offers no modes: what keeps it
   * asking is its session's `_meta`, which turns its always-approve and its
   * model-judged auto mode off whatever the person's config says. Every
   * rejection ends its turn.
   */
  grok: {
    id: 'grok',
    ownHelpers: { off: true, how: 'GROK_SUBAGENTS=0', kept: 'none' },
    skills: null,
    name: 'Grok Build',
    service: { name: 'xAI', url: 'https://api.x.ai' },
    source: 'user_installed',
    /*
     * A process of its own rather than one a config's leader mode shares, not
     * updating itself, and none of the MCP servers or hooks it reads from
     * Claude Code's and Cursor's settings.
     */
    launch: () => ({
      command: 'grok',
      args: ['agent', '--no-leader', 'stdio'],
      env: {
        GROK_DISABLE_AUTOUPDATER: '1',
        GROK_SUBAGENTS: '0',
        GROK_CLAUDE_MCPS_ENABLED: '0',
        GROK_CURSOR_MCPS_ENABLED: '0',
        GROK_CLAUDE_HOOKS_ENABLED: '0',
        GROK_CURSOR_HOOKS_ENABLED: '0',
      },
      inheritEnv: ['GROK_HOME'],
    }),
    modes: { ask: null, readOnly: null, reader: null },
    options: { mode: 'mode', model: 'model', effort: 'reasoning_effort' },
    signIn: {
      /* `grok models` says how it is signed in, first, and exits 0 either way. */
      status: () => ({ command: 'grok', args: ['models'] }),
      read: (output) => (/not authenticated/i.test(output) ? false : /logged in with|authenticated via/i.test(output) ? true : undefined),
      paidBy: (output) => (/logged in with/i.test(output) ? 'plan' : /XAI_API_KEY|deployment key/i.test(output) ? 'key' : undefined),
      login: 'grok login',
      logout: { run: () => ({ command: 'grok', args: ['logout'] }), line: 'grok logout' },
    },
    /*
     * Its sign-in is `auth.json` in the folder. Its config holds the person's
     * allow rules and MCP servers, and `trusted_folders.toml` and its sessions'
     * saved grants approve things: none of them is shared.
     */
    home: {
      variable: 'GROK_HOME',
      usual: (env, homeDir) => env.GROK_HOME || join(homeDir, '.grok'),
      shared: only(['pager.toml', 'skills', 'agents', 'rules', 'workflows']),
    },
    /* Seen 18 October 2026: a command's always-allow is kept for the project, and reject-always too; every rejection ends the turn. */
    permissions: { rejectAndContinue: [], rejectAndStop: ['reject-once', 'reject-always'], allowScopes: { 'allow-once': 'once' } },
    sessionMeta: () => ({ yoloMode: false, autoMode: false }),
    version: () => ({ command: 'grok', args: ['--version'] }),
    /* Its installers put it in ~/.grok/bin, a native program everywhere; its npm `grok` is one on a Mac and Linux too. */
    cli: { name: 'grok', guide: 'https://www.npmjs.com/package/@xai-official/grok' },
    commands: 'althar',
    knownGaps: [
      "The allow rules in the person's `~/.claude/settings.json` approve its commands before Althar sees them.",
      'Its web search never asks.',
      'Every rejection ends the turn; Althar carries the turn on itself.',
      "A worktree Althar makes is a folder it doesn't trust, so it doesn't read the repository's AGENTS.md.",
    ],
    strategy: PLAIN_STRATEGY,
  },
  /*
   * Moonshot's own ACP server, in Kimi Code (the CLI that followed Kimi CLI
   * 1.x). In `default` every command asks; edits inside a git repository
   * don't, as Codex's in its sandbox, and its web fetch and search never do.
   * Its plan mode refuses edits and keeps commands, which ask, so a reader
   * runs there. It says `default` as it starts whatever its config says, so
   * Althar setting the mode is what holds it.
   */
  kimi: {
    id: 'kimi',
    ownHelpers: {
      off: false,
      how: 'TaskList, TaskOutput and TaskStop go in [tools] disabled of its config, which is the person’s own: left as they set it',
      kept: 'Agent within the turn',
    },
    skills: null,
    name: 'Kimi Code',
    source: 'user_installed',
    launch: () => ({ command: 'kimi', args: ['acp'], env: { KIMI_CODE_NO_AUTO_UPDATE: '1' }, inheritEnv: ['KIMI_CODE_HOME'] }),
    modes: { ask: 'default', readOnly: 'plan', reader: 'plan' },
    options: { mode: 'mode', model: 'model', effort: 'thinking' },
    signIn: {
      /* Its providers are what its login wrote: none is signed out. What it lists signed in is not yet seen. */
      status: () => ({ command: 'kimi', args: ['provider', 'list'] }),
      read: (output) => (/no providers configured/i.test(output) ? false : undefined),
      login: 'kimi login',
    },
    /*
     * Its sign-in is `credentials/` in the folder, gone with it. Its config
     * holds the providers its login wrote and the mode it starts in, and
     * `mcp.json` the person's MCP servers: neither is shared.
     */
    home: {
      variable: 'KIMI_CODE_HOME',
      usual: (env, homeDir) => env.KIMI_CODE_HOME || join(homeDir, '.kimi-code'),
      shared: only(['tui.toml', 'skills', 'agents']),
    },
    /* Seen 19 October 2026: `reject` fails the tool and it carries on; `approve_always` is the session's, for that command or file. */
    permissions: { rejectAndContinue: ['reject'], rejectAndStop: [], allowScopes: { approve_once: 'once' } },
    version: () => ({ command: 'kimi', args: ['--version'] }),
    /*
     * Its installer's is a program of its own in ~/.kimi-code/bin; npm's a
     * Node script, on Windows a `.cmd`. MIT, but its releases are bare
     * zstd-compressed programs, which Althar's downloads don't unpack yet.
     */
    cli: { name: 'kimi', node: true, guide: 'https://www.kimi.com/code/docs/en/' },
    commands: 'althar',
    knownGaps: [
      "Edits inside a git repository don't ask; commands do.",
      'Its web fetch and search never ask.',
      "Loads the person's own MCP servers from its folder's `mcp.json`, and its plugins'.",
      'The archived Kimi CLI 1.x answers to `kimi` too, with its own modes; a reader on it is refused.',
    ],
    strategy: PLAIN_STRATEGY,
  },
  /*
   * Mistral's own ACP server. Its `ask` mode asks before edits, web, MCP
   * tools and every command but a few it reads as safe inside the workdir.
   * It has no read-only mode over ACP, so a reader runs in `ask`, with
   * Althar's rules denying every write.
   */
  'mistral-vibe': {
    id: 'mistral-vibe',
    ownHelpers: { off: true, how: 'VIBE_ENABLE_SUBAGENTS=false', kept: 'none: its children never block' },
    skills: null,
    name: 'Mistral Vibe',
    service: { name: 'Mistral', url: 'https://api.mistral.ai' },
    source: 'user_installed',
    /* Its settings from the environment win over the person's and the repository's: asking, with no model judging what is safe. */
    launch: () => ({
      command: 'vibe-acp',
      args: [],
      env: {
        VIBE_DEFAULT_AGENT: 'ask',
        VIBE_BYPASS_TOOL_PERMISSIONS: 'false',
        VIBE_SMART_APPROVE_DEFAULT: 'false',
        VIBE_SMART_APPROVE_AVAILABLE: 'false',
        VIBE_ENABLE_UPDATE_CHECKS: 'false',
        VIBE_ENABLE_SUBAGENTS: 'false',
      },
      inheritEnv: ['VIBE_HOME'],
    }),
    modes: { ask: 'ask', readOnly: null, reader: 'ask' },
    /* Its effort is the model's thinking, an option of its own kind. */
    options: { mode: 'mode', model: 'model', effort: 'thinking' },
    /*
     * It has no status command. Its browser sign-in makes a Mistral key for the
     * account, which a Le Chat Pro or Team plan pays for, and pay-as-you-go
     * otherwise: Althar can't tell which.
     */
    signIn: { read: () => undefined, login: 'vibe --setup' },
    /* Its key is a keychain item every folder shares, so it has one account. Its config holds the person's MCP servers. */
    home: {
      variable: 'VIBE_HOME',
      usual: (env, homeDir) => env.VIBE_HOME || join(homeDir, '.vibe'),
      shared: only(['AGENTS.md', 'agents', 'prompts', 'skills']),
      accounts: 'one',
    },
    /* From its code (vibe/acp/utils.py), not yet seen in a turn: rejecting tells the model to try another way, and it carries on. */
    permissions: { rejectAndContinue: ['reject_once'], rejectAndStop: [], allowScopes: { allow_once: 'once' } },
    version: () => ({ command: 'vibe-acp', args: ['--version'] }),
    /* `uv tool install mistral-vibe` puts it in ~/.local/bin. Its releases need their whole folder, which Althar's downloads don't keep. */
    cli: { name: 'vibe-acp', guide: 'https://github.com/mistralai/mistral-vibe' },
    commands: 'althar',
    knownGaps: [
      'No read-only mode over ACP: a reader asks, and Althar’s rules deny it every write.',
      "Loads the person's own MCP servers from its folder's `config.toml`, and Mistral's connectors.",
      'No status command, so its sign-in shows only when a session starts; and one account, as its key is shared.',
      'Whether its web search asks under its newer harness is not yet checked.',
    ],
    strategy: PLAIN_STRATEGY,
  },
  /*
   * Alibaba's Qwen team's ACP server. In `default` it asks before edits, web
   * fetches, MCP tools and every command it doesn't read as only reading.
   * Its plan mode refuses whatever would ask, Althar's tools too, so a reader
   * runs in `default`, with Althar's rules denying every write. It starts in
   * `auto`, where a model approves what it thinks safe, unless told.
   */
  'qwen-code': {
    id: 'qwen-code',
    ownHelpers: { off: false, how: 'none: left on', kept: 'its own, whose results come back as turns of its own over ACP' },
    skills: null,
    name: 'Qwen Code',
    source: 'user_installed',
    launch: () => ({ command: 'qwen', args: ['--acp', '--approval-mode', 'default'], inheritEnv: ['QWEN_HOME'] }),
    modes: { ask: 'default', readOnly: 'plan', reader: 'default' },
    /* Its efforts are a model's own, and `default` leaves one at its own. */
    options: { mode: 'mode', model: 'model', effort: 'reasoning_effort', ownEffort: 'default' },
    /*
     * It has no status command, and keeps its keys in its settings, which
     * Althar never reads: Alibaba Cloud's Coding Plan key, or any provider's.
     * Sign in with `/auth` in its own window.
     */
    signIn: { read: () => undefined, login: 'qwen' },
    /* Its keys and the person's settings share `settings.json`, which isn't shared. */
    home: {
      variable: 'QWEN_HOME',
      usual: (env, homeDir) => env.QWEN_HOME || join(homeDir, '.qwen'),
      shared: only(['QWEN.md', 'skills', 'agents', 'commands', 'output-styles']),
    },
    /* From its code (toPermissionOptions): `cancel` is the only rejection, and ends the turn. */
    permissions: { rejectAndContinue: [], rejectAndStop: ['cancel'], allowScopes: { proceed_once: 'once' } },
    version: () => ({ command: 'qwen', args: ['--version'] }),
    /* An npm install is a Node script, on Windows a `.cmd`; the standalone one starts its own Node from a shell script. */
    cli: { name: 'qwen', node: true, guide: 'https://github.com/QwenLM/qwen-code' },
    commands: 'althar',
    knownGaps: [
      "A repository's `.qwen/settings.json` can add allow rules, hooks and MCP servers, and it trusts every folder.",
      'Commands it reads as only reading run without asking.',
      'Every rejection ends the turn; Althar carries the turn on itself.',
      'No status command, so its sign-in shows only when a session starts.',
    ],
    strategy: PLAIN_STRATEGY,
  },
  /*
   * Google's own ACP server for Antigravity, which the `agy` CLI doesn't
   * have, downloaded apart from it. Its `default` mode asks before its tools;
   * `auto_edit` and `yolo` approve without asking, and it has no read-only
   * mode, so every role runs in `default`, held there, with Althar's rules
   * denying a reader every write. The model asks the person a question as a
   * permission request on an `interaction_` tool call, one option for each
   * answer, which goes to the person and never to the rules.
   */
  antigravity: {
    id: 'antigravity',
    ownHelpers: { off: true, how: '_meta.agy.disabledTools: ["start_subagent"] on session/new', kept: 'none: all are background' },
    skills: null,
    name: 'Google Antigravity',
    source: 'user_installed',
    /*
     * Its sign-in in the home's own file rather than the keychain item every
     * server on the computer shares; no browser of its own (Althar opens the
     * page); and a temporary folder of its own, as it unpacks itself there
     * (about 1 GB) each time it starts. On Linux, `--uid=`, without which it
     * drops to nobody when started as root (the registry's own launch).
     */
    launch: () => ({
      command: agyServer(),
      args: process.platform === 'linux' ? ['--uid='] : [],
      env: { AGY_ACP_FORCE_FILE_STORAGE: '1', PYTHONUNBUFFERED: '1', BROWSER: agyBrowser() },
      inheritEnv: ['GEMINI_HOME'],
      privateTemp: true,
    }),
    modes: { ask: 'default', readOnly: null, reader: 'default' },
    /* Its own helpers, all of which work in the background, are off for every session it starts (ADR-087). */
    sessionMeta: () => ({ agy: { disabledTools: ['start_subagent'] } }),
    /* Its effort is in its model's id (`gemini-3.8-flash-high`); `yolo`, a mode, is held off by holding the mode. */
    options: { mode: 'mode', model: 'model', held: { mode: 'default' } },
    /*
     * It has no status or login command: it signs in only over ACP, with a
     * Google account (`oauth-personal`), and a session's start says whether it
     * is. Its other ways, a Gemini key or Google Cloud's, never reach it, past
     * Althar's allowlist.
     */
    signIn: {
      read: () => undefined,
      login: '',
      inApp: {
        kind: 'acp-authenticate',
        ways: ['browser'],
        run: () => agents.antigravity.launch(''),
        method: 'oauth-personal',
        link: /Open the following link to authenticate the ACP server:\s*(\S+)/,
      },
    },
    /*
     * Its sign-in, settings and conversations are `antigravity-acp/` in the
     * folder; `config/` holds the person's MCP servers and hooks, and the
     * usual folder is Gemini CLI's too: none of them is shared.
     */
    home: {
      variable: 'GEMINI_HOME',
      usual: (env, homeDir) => env.GEMINI_HOME || join(homeDir, '.gemini'),
      shared: only(['GEMINI.md']),
    },
    /* Its approvals' option ids are not yet seen: each is read by its kind. */
    permissions: { rejectAndContinue: [], rejectAndStop: [], allowScopes: {}, questions: 'interaction_' },
    /*
     * Google publishes no license to pass it on and no checksums: Althar
     * downloads it from Google at the person's asking, version 1.3.0 as Orca
     * pins it, each archive and both programs in it by the sha256 Orca
     * measured, and Windows' as Althar measured them on 27 November 2026. The
     * server finds its harness, `localharness_external`, beside itself. On
     * Windows both are `.exe`s, the server without `.par`; Windows on Arm's
     * server is Intel's, run by Windows' own emulation, beside an Arm harness.
     */
    cli: {
      name: agyServer(),
      download: {
        version: '1.3.0',
        assets: {
          'darwin-arm64': {
            url: 'https://dl.google.com/agy-extensions/releases/macos/agy-acp-server-1.3.0-darwin-arm64.zip',
            sha256: '7cd97045f7b4fe81175a107cdf16f9c51484e3c78a5162cae415338bb6aa5b88',
            files: {
              'agy_acp_server.par': 'cb1f0725183ed922079ed6cd1d2422b4d8be44c5fb60be3e9a43d8d04f99a18e',
              localharness_external: 'b04b00662c1821b953a409d43626b86d1229130eeb2078b4e1304c06199aa481',
            },
          },
          'darwin-x64': {
            url: 'https://dl.google.com/agy-extensions/releases/macos/agy-acp-server-1.3.0-darwin-x86_64.zip',
            sha256: 'bb23956b89984bf5d354af2c3725e6c57f0cc1b7228e77a0e91c9c2bc1d47646',
            files: {
              'agy_acp_server.par': 'f31bd5797eeb225a5efa12e24573f1f4eb157ec00698dd6a2cda6f0d924705cf',
              localharness_external: 'd724f49b2c9e440c5d37925b1da203fc204c17dd9c662df45094c641f9806bc6',
            },
          },
          'linux-x64': {
            url: 'https://dl.google.com/agy-extensions/releases/linux/agy-acp-server-1.3.0-linux-x86_64.zip',
            sha256: '9fb60956af0a9d76220a4db91ca9ac88e2a2372ad68f985ab5fceace6b825b96',
            files: {
              'agy_acp_server.par': 'cf6feaebdacfc2255dcfc8883db99b15de8554698554e2a1e78e5ccec1c68a20',
              localharness_external: '63042ca43fc7a69600683920f7706689b82cf8aecefe21dc18cf35e99c9dde4d',
            },
          },
          'linux-arm64': {
            url: 'https://dl.google.com/agy-extensions/releases/linux/agy-acp-server-1.3.0-linux-arm64.zip',
            sha256: '500b0bc0fb858e88f4df404d4cedf80bf9298c178291e39e383d6c50b111cbdf',
            files: {
              'agy_acp_server.par': '03ea51ff7a60cb1b44e65da40fdb35f1f457db7950d1651d9e86945c8aa584c6',
              localharness_external: '7fe676f1234889900800bad3ca50fb9b55f1e16ee4cb82b789f84ae5145fd582',
            },
          },
          'win32-x64': {
            url: 'https://dl.google.com/agy-extensions/releases/windows/agy-acp-server-1.3.0-windows-x86_64.zip',
            sha256: '65215e0688681fa3116e048a9eab27ef53af1bbd6f3da3f1c52bd4911d8b17f9',
            files: {
              'agy_acp_server.exe': 'bc86a76bfe422a58aed70300fdab65457c7439b9fcb7d3f6c314ea6f79601fa3',
              'localharness_external.exe': 'b200d5e01725784b45f99ee532b0da22f5fb43f01b16ecd69f225bf1ddf36557',
            },
          },
          'win32-arm64': {
            url: 'https://dl.google.com/agy-extensions/releases/windows/agy-acp-server-1.3.0-windows-arm64.zip',
            sha256: '4a0f469720e9beb9438a979f543fdbfad5022ebe0992c052c590bd78b3144ca3',
            files: {
              'agy_acp_server.exe': '060a99d358dcd0dc1cd95394621f53560c46e90be4e9073199ca703890523da9',
              'localharness_external.exe': '7c340151ffb33b633453e9521551a25cd131069374e09e464d1b9ddb65d9add7',
            },
          },
        },
        size: process.platform === 'linux' ? '330 MB' : process.platform === 'win32' ? '125 MB' : '115 MB',
      },
    },
    commands: 'althar',
    knownGaps: [
      "Google's Antigravity terms call reaching it with its Google sign-in from third-party software a breach that can suspend the account; Google lists this server for other editors, and Orca runs it so, but whether Althar counts is not settled.",
      "Its usual folder's `config/` loads the person's own hooks and MCP servers; an account Althar made has neither.",
      'Its approvals’ option ids are not yet seen, so each is read by its kind.',
      'No status command, so its sign-in shows only when a session starts.',
      'It unpacks about 1 GB into a temporary folder each time it starts, removed when it stops.',
    ],
    strategy: PLAIN_STRATEGY,
  },
}

/** Native Copilot keeps its identity and credentials separate from the existing CLI connection. */
const { 'claude-code': firstClaude, codex: firstCodex, ...otherAgents } = cliAgents
export const agents: Readonly<Record<AgentId, AgentDefinition<AgentId>>> = {
  'claude-code': firstClaude,
  codex: firstCodex,
  'copilot-direct': copilotDefinition,
  ...otherAgents,
}
