import { deadline, realPath, removeTreeSync, slashPath } from '@althar/testing'
import { execFileSync } from 'node:child_process'
import { constants, copyFileSync, cpSync, existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'

import { type AgentDefinition, type AgentId, agents as registry, PLAIN_STRATEGY, type SessionOptions } from '@althar/provider-adapters'
import { codexLikeMeanings, fakeAgent, type FakeAgentOptions, fakeAgentMain } from '@althar/provider-adapters/testing'
import { Clock, Duration, Effect, Layer, Option } from 'effect'
import { until } from '@althar/testing/effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { type AdapterOptions, type Fetch, products } from '@althar/connectors'
import { byToken, type FakeService } from '@althar/connectors/testing'

import { Client } from '@modelcontextprotocol/sdk/client/index.js'
import { StreamableHTTPClientTransport } from '@modelcontextprotocol/sdk/client/streamableHttp.js'

import {
  Agents,
  type AgentEntry,
  type AutomationOptions,
  type BusyOptions,
  Connectors,
  type IdleOptions,
  type RuntimeOptions,
  type SetupOptions,
  type StallOptions,
} from '../../src/store/instance/config'
import { Background } from '../../src/kit/background/background'
import type { CliUnanswered } from '../../src/kit/errors/errors'
import { FollowUps, type TurnEnd } from '../../src/store/records/followUps'
import { Instance } from '../../src/store/instance/instance'
import { Live } from '../../src/store/instance/live'
import { Policies } from '../../src/policy/policies'
import { Projects } from '../../src/workspace/projects/projects'
import * as Runtime from '../../src/runtime'
import { ToolServer, type ToolAccess } from '../../src/agents/tools/toolServer'
import { Secrets } from '../../src/connections/secrets'
import { Sessions } from '../../src/sessions/sessions'
import { timestamp } from '../../src/store/records/records'
import { Ids, newId, type ProjectId } from '@althar/domain'
import type { LoadOptions } from '../../src/read/usage/machineLoad'
import { WORK } from '../../src/kit/machine/machine'
import type { PlanUsageOptions } from '../../src/agents/accounts/planUsage'
import type { ModelFactsOptions } from '../../src/agents/models/modelFacts'
import { KEPT_FOR } from '../../src/read/queries/cards'

/** The repository every test starts from, made once per worker: copying it is much quicker than running git anew. */
let template: string | undefined

/** A git repository with one commit on `main`. */
export const repository = () => {
  if (template === undefined) {
    template = mkdtempSync(join(tmpdir(), 'althar-template-'))
    const run = (...args: Array<string>) =>
      execFileSync('git', args, {
        cwd: template,
        env: {
          ...process.env,
          GIT_AUTHOR_NAME: 'Test',
          GIT_AUTHOR_EMAIL: 'test@althar.test',
          GIT_COMMITTER_NAME: 'Test',
          GIT_COMMITTER_EMAIL: 'test@althar.test',
        },
      })
    run('init', '-q', '-b', 'main')
    // A commit starts `git maintenance run --auto --detach`, which can take and drop a lock in .git/objects after the
    // commit returns, so a copy made then fails on the lock that went. Off here, it is off in every copy too.
    run('config', 'maintenance.auto', 'false')
    writeFileSync(join(template, 'README.md'), '# Meridian\n')
    run('add', '.')
    run('commit', '-q', '-m', 'Start')
  }
  const path = mkdtempSync(join(tmpdir(), 'althar-repo-'))
  cpSync(template, path, { recursive: true })
  return realPath(path)
}

/**
 * Whether the disk the tests' folders are on clones a file (APFS, Btrfs, XFS), as a setup then clones what it copies
 * from the person's checkout (DEV-349); not ext4, nor Windows', where Node can't ask for one.
 */
export const clonesHere = (() => {
  const folder = mkdtempSync(join(tmpdir(), 'althar-clones-'))
  writeFileSync(join(folder, 'one'), 'one')
  try {
    copyFileSync(join(folder, 'one'), join(folder, 'two'), constants.COPYFILE_FICLONE_FORCE)
    return true
  } catch {
    return false
  } finally {
    removeTreeSync(folder)
  }
})()

/** How a setup says it copied a file from the person's checkout here: as a clone where the disk makes one. */
export const copiedAs = clonesHere ? 'Cloned' : 'Copied'

/** Where the fake agents' usual folders are: each agent's own, under one made for the test run. */
const fakeHomes = mkdtempSync(join(tmpdir(), 'althar-fake-homes-'))

/** Lines the runtime would have opened in a terminal, such as an account's sign-in. */
export const opened: Array<string> = []

/**
 * Every fake agent started, where it started, with the environment its
 * account gave it (its home, or nothing for its usual folder), and how its
 * session was started beyond its role: as a review's lead, untrusted.
 */
export const launches: Array<{
  readonly agentId: string
  readonly cwd: string
  readonly env: Readonly<Record<string, string>>
  readonly options?: SessionOptions | undefined
  /** For an agent given its skills by its environment, what the registry's own launch of it would carry. */
  readonly launched?: Readonly<Record<string, string>> | undefined
}> = []

/**
 * The latest session's launch. Not the latest launch: a models probe the catalogue begins in the background launches its
 * agent too, with no session of its own, and may land after a session's, on a slow computer (agents/models/models.ts).
 */
export const lastSession = () => launches.findLast((one) => one.env.ALTHAR_WORKER !== undefined)

/** What each fake agent in this process was asked as a session started, as it received it: its added directories and `_meta`. */
export const sessionsAsked: Array<{
  readonly agentId: string
  readonly params: Parameters<NonNullable<FakeAgentOptions['sessionAsked']>>[0]
}> = []

/** Each prompt a fake agent in this process received, when and as it read it: what a test says it was asked, failing. */
export const promptsGot: Array<{ readonly agentId: string; readonly at: string; readonly text: string }> = []

/** What the registry's launch reads of this machine for an agent's own config, set aside while it is made here. */
const MACHINE_CONFIG = ['HOME', 'TMPDIR', 'XDG_CONFIG_HOME', 'OPENCODE_CONFIG', 'OPENCODE_CONFIG_DIR', 'OPENCODE_CONFIG_CONTENT'] as const

/**
 * The environment the registry's agent of this id would be launched with, from the same arguments, as `Agents.fromRegistry`
 * composes it: for one given its skills through it, as OpenCode is, so a test sees the registry's own setting in that
 * launch rather than a fake's. Only for a launch given skills, and in a workspace and a temporary folder of its own, removed
 * after: the registry reads the agent's config from the workspace and makes a folder in the temporary one.
 */
const launchedEnv = (agentId: string, cwd: string, env: Readonly<Record<string, string>>, options: SessionOptions | undefined) => {
  if (options?.skills === undefined || registry[agentId as AgentId]?.skills?.via.kind !== 'env') return undefined
  const aside = mkdtempSync(join(tmpdir(), 'althar-registry-launch-'))
  const before = MACHINE_CONFIG.map((name) => [name, process.env[name]] as const)
  for (const name of MACHINE_CONFIG) delete process.env[name]
  process.env.HOME = aside
  process.env.TMPDIR = aside
  try {
    const made = Agents.fromRegistry()
      .list.find((entry) => entry.definition.id === agentId)
      ?.transport(cwd, env, options)
    return made?._tag === 'Process' ? made.spec.env : undefined
  } finally {
    for (const [name, value] of before) {
      if (value === undefined) delete process.env[name]
      else process.env[name] = value
    }
    removeTreeSync(aside)
  }
}

/** What each session of the fake agent with session options (`claude-code`) was started as: its role, and its options. */
export const sessionMetas: Array<{ readonly role: 'lead' | 'reader' | undefined; readonly options: SessionOptions | undefined }> = []

/**
 * Each models probe of that agent, kept out of `sessionMetas`: a probe is no session, and gives none of a session's options.
 * The catalogue begins one in the background, behind a sign-in check, so it may land after a session's (agents/models/models.ts).
 */
export const probeMetas: Array<{ readonly role: 'lead' | 'reader' | undefined }> = []

/**
 * Whether the fake `claude-code` holds the coordinator in a sandbox it never leaves, as Claude Code's does where it starts;
 * and its sandbox probe, which each of its sessions waits for first (`ready`), in at once unless a test holds it.
 */
export const fakeSandbox = { contains: false, ready: (): Promise<unknown> => Promise.resolve() }

/** When a fake agent's sign-in ends, by its id, as its status says it where the test sets one (Claude Code's claude.ai sign-in). */
export const fakeSignInEnds = new Map<string, string>()

export const definition = (
  id: string,
  signedOut: ReadonlyArray<string> = [],
  perUse: ReadonlyArray<string> = [],
  /** Agents whose sign-in every folder shares, which have their one account. */
  oneAccount: ReadonlyArray<string> = [],
  /** Agents whose status can't tell a plan from a key, as Mistral Vibe's can't. */
  unsure: ReadonlyArray<string> = [],
): AgentDefinition => ({
  id: id as AgentId,
  name: `Fake ${id}`,
  source: 'bundled',
  launch: () => ({ command: 'bun', args: [fakeAgentMain] }),
  modes: { ask: 'ask', readOnly: 'read-only', reader: 'read-only' },
  options: { mode: 'mode', model: 'model', effort: 'effort' },
  // Claude Code's runs on Anthropic's and Codex on OpenAI's, as the registry says; OpenCode on whichever the person picks.
  ...(id === 'claude-code' ? { service: { name: 'Anthropic', url: 'https://api.anthropic.test' } } : {}),
  ...(id === 'codex' ? { service: { name: 'OpenAI', url: 'https://api.openai.test' } } : {}),
  // Its status says the workspace it ran in: signed out, or paid per use, where the test names the agent or that workspace.
  signIn: {
    status: () => ({ command: 'sh', args: ['-c', 'printf %s "$FAKE_HOME"'] }),
    read: (output) => !signedOut.includes(id) && !signedOut.includes(output.trim()),
    // On a plan, unless the test says it is paid per use, or that its status can't tell.
    paidBy: (output) => (unsure.includes(id) ? undefined : perUse.includes(id) || perUse.includes(output.trim()) ? 'key' : 'plan'),
    endsAt: () => fakeSignInEnds.get(id),
    login: `fake-login ${id}`,
    // Says which workspace it signed out of, in the file the test names.
    logout: {
      // Fails where the test says so.
      run: () => ({
        command: 'sh',
        args: ['-c', '[ -z "$FAKE_SIGN_OUT_FAILS" ] && printf "%s\\n" "$FAKE_HOME" >> "${FAKE_SIGNED_OUT:-/dev/null}"'],
      }),
      line: 'fake-logout',
    },
  },
  // Shares everything in its usual folder but its sign-in, as OpenCode's data folder does.
  home: {
    variable: 'FAKE_HOME',
    usual: () => join(fakeHomes, id),
    shared: (names) => names.filter((name) => name !== 'auth.json'),
    ...(oneAccount.includes(id) ? { accounts: 'one' as const } : {}),
  },
  permissions: codexLikeMeanings,
  permissionJudge: { sessionMeta: { fake: { tools: [] } } },
  // One fake agent passes session options, as Claude Code's entry does.
  ...(id === 'claude-code'
    ? {
        sessionMeta: (role?: 'lead' | 'reader', options?: SessionOptions) => {
          // A session always says its options, if only whether it reaches the web; a models probe says none.
          if (options === undefined) probeMetas.push({ role })
          else sessionMetas.push({ role, options })
          // Given skills, with Claude Code's own session options beside its own, so the plugin they name reaches the session.
          return { ...(options?.skills === undefined ? {} : registry['claude-code'].sessionMeta?.(role, options)), fake: { asks: true } }
        },
        contains: () => fakeSandbox.contains,
        ready: () => fakeSandbox.ready(),
        upFront: true as const,
      }
    : {}),
  // Given a run's skills as the registry's agents of the same id are, by their own entries: in its session (Claude Code's
  // options, above), as an added directory, in its environment (`launched` below); the rest none.
  skills: registry[id as AgentId]?.skills ?? null,
  // Each may lead a review of a pull request, as the registry's agents may.
  reviewing: {},
  knownGaps: [],
  ownHelpers: { off: true, how: 'nothing of its own', kept: 'none' },
  // Where agents differ, as the registry's agent of the same id says it, so the runtime takes each one's ways as it would
  // that agent's; an id the registry hasn't has none.
  strategy: registry[id as AgentId]?.strategy ?? PLAIN_STRATEGY,
})

/**
 * Agents for tests: the fake agent, in this process, under any id, on the
 * runtime's clock. The id `process` runs it as a real process with Bun, on
 * the system's, and `process-temp` too, with a temp folder of its own as
 * Antigravity's launch asks (`privateTemp`); `missing` names a command that
 * doesn't exist.
 */
export const fakeAgents = (
  options: FakeAgentOptions = {},
  signedOut: ReadonlyArray<string> = [],
  /** Options for one agent, over the ones for all. */
  each: Readonly<Record<string, FakeAgentOptions>> = {},
  perUse: ReadonlyArray<string> = [],
  oneAccount: ReadonlyArray<string> = [],
  unsure: ReadonlyArray<string> = [],
) => {
  const entry =
    (clock: Clock.Clock) =>
    (agentId: string): AgentEntry => ({
      definition: definition(agentId, signedOut, perUse, oneAccount, unsure),
      transport: (cwd, env = {}, session) => {
        launches.push({ agentId, cwd, env, options: session, launched: launchedEnv(agentId, cwd, env, session) })
        // As a real process, it carries whose work it is, as every agent does (kit/machine/machine.ts).
        const work = env[WORK]
        return agentId === 'process' || agentId === 'process-temp'
          ? {
              _tag: 'Process',
              spec: {
                command: 'bun',
                args: [fakeAgentMain],
                ...(work === undefined ? {} : { env: { [WORK]: work } }),
                ...(agentId === 'process-temp' ? { privateTemp: true as const } : {}),
              },
              cwd,
            }
          : agentId === 'missing'
            ? { _tag: 'Process', spec: { command: 'althar-no-such-agent', args: [] }, cwd }
            : // An account's own options, by its home's folder name (`codex@work`), or `@usual` for the agent's usual folder.
              {
                _tag: 'InProcess',
                agent: fakeAgent({
                  now: () => clock.currentTimeMillisUnsafe(),
                  sessionAsked: (params) => void sessionsAsked.push({ agentId, params }),
                  promptAsked: (text) => void promptsGot.push({ agentId, at: new Date().toISOString(), text }),
                  ...options,
                  ...each[agentId],
                  ...each[`${agentId}@${env.FAKE_HOME === undefined ? 'usual' : basename(env.FAKE_HOME)}`],
                }),
              }
      },
    })
  return Layer.effect(
    Agents,
    Clock.clockWith((clock) =>
      Effect.succeed(
        Agents.of({
          list: ['claude-code', 'codex', 'opencode'].map(entry(clock)),
          get: (agentId) => Effect.succeed(entry(clock)(agentId)),
        }),
      ),
    ),
  )
}

/**
 * Code hosts and trackers for tests: GitHub and Linear, each answered by a
 * fake service, and sign-in endpoints answered by `fetch`, a stand-in.
 */
/** Linear, through one fake, or through the workspace's a connection's token signs in to. */
const linearOf = (linear: FakeService | Readonly<Record<string, FakeService>> | undefined) => {
  if (linear === undefined) return { ...products.linear, make: () => ({}), access: null }
  if ('product' in linear && typeof linear.product === 'string') {
    const one = linear as FakeService
    return { ...products.linear, make: () => ({ tracker: one }), access: one.access }
  }
  const routed = byToken(linear as Readonly<Record<string, FakeService>>)
  return { ...products.linear, make: (options: AdapterOptions) => ({ tracker: routed.tracker(options) }), access: routed.access }
}

export const fakeConnectors = (
  services: {
    readonly github?: FakeService
    /** Linear's fake, or one for each workspace, by the token that signs in to it. */
    readonly linear?: FakeService | Readonly<Record<string, FakeService>>
    readonly trello?: FakeService
    /** The other code hosts, each there only where a test gives its fake. */
    readonly gitlab?: FakeService
    readonly bitbucket_cloud?: FakeService
    readonly bitbucket_dc?: FakeService
  },
  more: {
    readonly fetch?: Fetch
    readonly clientIds?: Readonly<Record<string, string>>
    readonly callbackPort?: number
    readonly cliToken?: (tool: 'gh' | 'glab', host: string) => Effect.Effect<string | null, CliUnanswered>
  } = {},
) =>
  Layer.succeed(
    Connectors,
    Connectors.of({
      products: [
        {
          ...products.github,
          make: () => (services.github === undefined ? {} : { host: services.github, tracker: services.github }),
          access: services.github?.access ?? null,
        },
        linearOf(services.linear),
        {
          ...products.trello,
          make: () => (services.trello === undefined ? {} : { tracker: services.trello }),
          access: services.trello?.access ?? null,
        },
        ...(['gitlab', 'bitbucket_cloud', 'bitbucket_dc'] as const).flatMap((product) => {
          const service = services[product]
          return service === undefined ? [] : [{ ...products[product], make: () => ({ host: service }), access: service.access }]
        }),
      ],
      fetch: more.fetch ?? (() => Promise.reject(new Error('No network in tests'))),
      clientIds: more.clientIds ?? {},
      callbackPort: more.callbackPort ?? 0,
      cliToken: more.cliToken ?? (() => Effect.succeed(null)),
    }),
  )

/** The runtime over a database, with worktrees in a temporary folder and fake agents, and a plan's countdown of a moment. */
export const runtime = (
  database = ':memory:',
  options: FakeAgentOptions = {},
  more: {
    readonly signedOut?: ReadonlyArray<string>
    readonly agents?: Layer.Layer<Agents>
    /** A plan's countdown; null leaves it to the person's setting (policy/plansAndReviews.ts). */
    readonly countdown?: Duration.Duration | null
    /** How long a drafted task waits for its plan before it is the person's: five minutes unless a test says. */
    readonly drafting?: Duration.Duration
    readonly connectors?: Layer.Layer<Connectors>
    readonly listenEvery?: Duration.Duration
    readonly externalWaitEvery?: Duration.Duration
    /** How often the merge line is swept by itself; never, with an infinite one, where a test sweeps it. */
    readonly mergeLineEvery?: Duration.Duration
    /** How long a pull request may show no checks before it counts as having none; none at all unless a test says. */
    readonly checksAppear?: Duration.Duration
    /** How long a change's checks may run before it is the person's; 45 minutes unless a test says. */
    readonly checksStuck?: Duration.Duration
    readonly checksTold?: Duration.Duration
    /** How long a lead holds back from failed checks while another agent is at work on its pull request; 20 minutes unless a test says. */
    readonly othersWait?: Duration.Duration
    /** How long a publish step that may pass waits before it is tried again; none at all unless a test says. */
    readonly publishAgain?: Duration.Duration
    /** How long a task is under way after its agent went or its lead's turn ended; none at all unless a test says. */
    readonly betweenAgents?: Duration.Duration
    /** How a start waits for an agent's own program that isn't there yet: a moment unless a test says. */
    readonly programWait?: { readonly every: Duration.Duration; readonly within: Duration.Duration }
    /** Where Althar keeps the agents it downloads; none unless a test says. */
    readonly agentsRoot?: string
    /** What Althar's own downloads reach (an agent's program); nothing unless a test says. */
    readonly download?: Fetch
    /** How a start asks its agent again for a model it listed lately and doesn't now: a moment unless a test says. */
    readonly modelWait?: { readonly every: Duration.Duration; readonly within: Duration.Duration }
    /** How long cards are kept between reads at most, until their task moves: none unless a test says, as most write the store by hand. */
    readonly keptFor?: Duration.Duration
    readonly each?: Readonly<Record<string, FakeAgentOptions>>
    /** Agents signed in on a key, paid per use, rather than a plan: by id, or by an account's home. */
    readonly perUse?: ReadonlyArray<string>
    /** Agents whose status can't tell a plan from a key. */
    readonly unsure?: ReadonlyArray<string>
    /** Agents whose sign-in every folder shares, which have their one account. */
    readonly oneAccount?: ReadonlyArray<string>
    readonly stalls?: StallOptions
    readonly stopGrace?: Duration.Duration
    readonly permissionJudgeTimeout?: Duration.Duration
    /** Where what is known of models comes from; nothing is fetched without it. */
    readonly modelFacts?: ModelFactsOptions
    /** The editors a task's files open in, and what opening one does. */
    readonly editors?: RuntimeOptions['editors']
    /** Where the artifact store keeps bytes; a folder of its own unless a test says (null: nowhere). */
    readonly artifactsRoot?: string | null
    /** How worktrees are set up: in sh, rather than the person's own shell and its profile, unless a test says. */
    readonly setups?: SetupOptions
    /** How this computer's load is read. */
    readonly load?: LoadOptions
    /** How often the search index looks for what changed, once it has caught up: every 300 milliseconds unless a test says. */
    readonly finderEvery?: Duration.Duration
    /** How plan usage is read from each agent. */
    readonly usage?: PlanUsageOptions
    /** When a lead that ended its turn counts as done, and how long a round waits for one that isn't. */
    readonly idle?: IdleOptions
    /** The device outside a sandbox, as for a Flatpak. */
    readonly onDevice?: RuntimeOptions['onDevice']
    /** The skills store; no run has Althar-selected skills without it. */
    readonly skills?: RuntimeOptions['skills']
    /** The person's agents' settings, in a workspace of the test's own: none is read without it. */
    readonly agentConfigs?: RuntimeOptions['agentConfigs']
    /** The machine how many agents are at work at once comes from; a large one unless a test says, so no test waits on the Mac it runs on. */
    readonly busy?: BusyOptions
    /** The keychain, kept across runtimes given the same one; else each its own. */
    readonly keychain?: Map<string, string>
    /** How a screenshot is taken, where a test takes one; without, none can be. */
    readonly screenshot?: RuntimeOptions['screenshot']
    /** How the page beside a conversation is reached, where a test drives one; without, none can be. */
    readonly page?: RuntimeOptions['page']
    /** How this computer's native apps are used, and what hears that a task's turn ended with it; without, the computer tool isn't served. */
    readonly computer?: RuntimeOptions['computer']
    readonly computerEnded?: RuntimeOptions['computerEnded']
    /** The clock and zone automations are read by, and how often they are looked at. */
    readonly automations?: AutomationOptions
    /** The zone leads and the coordinator are told the person's local time in; the computer's unless a test says. */
    readonly zone?: RuntimeOptions['zone']
    /** The disk finished tasks' folders are on; a roomy one unless a test says, so no test removes them for the Mac it runs on being full. */
    readonly disk?: RuntimeOptions['disk']
    readonly room?: RuntimeOptions['room']
    /** Which device a path is on; the system's own unless a test says. */
    readonly device?: RuntimeOptions['device']
    /** Whether agents' services answer, and how long a step waits to try one again; no service answers any test unless it says. */
    readonly connectivity?: RuntimeOptions['connectivity']
    /** When finished tasks' folders are first swept: as Althar does, two minutes in, unless a test says. */
    readonly foldersFirst?: Duration.Duration
    /** When what settled tasks left running is first looked for, and how often after; not within a test unless it says. */
    readonly leftFirst?: Duration.Duration
    readonly leftEvery?: Duration.Duration
    /** How often what waits for a checkout is looked at again (ADR-091): every 100 milliseconds unless a test says. */
    readonly localEvery?: Duration.Duration
    /** Told each look for where something an agent left running answers from its port, to say what a test saw. */
    readonly serving?: RuntimeOptions['serving']
    /** The workspace's workers, where a test places work on one; none unless it says. */
    readonly workers?: RuntimeOptions['workers']
    /** A release, as a packaged app starts it: a move its lifecycle forbids made, not refused. */
    readonly release?: boolean
    /** Where Althar keeps its worktrees, as an earlier launch left it; an empty folder of its own unless a test says. */
    readonly worktreeRoot?: string
    /** This computer as the person's own, which keeps a place for their chats with no project; none unless a test says. */
    readonly ownComputer?: RuntimeOptions['ownComputer']
  } = {},
) =>
  Runtime.layer({
    database,
    worktreeRoot: more.worktreeRoot ?? mkdtempSync(join(tmpdir(), 'althar-worktrees-')),
    accountsRoot: mkdtempSync(join(tmpdir(), 'althar-accounts-')),
    ...(more.artifactsRoot === null ? {} : { artifactsRoot: more.artifactsRoot ?? mkdtempSync(join(tmpdir(), 'althar-artifacts-')) }),
    // Nothing opens on the Mac running the tests: what would have is kept.
    openTerminal: (line) => Effect.sync(() => void opened.push(line)).pipe(Effect.as(false)),
    appVersion: '0.0.0-test',
    deviceName: 'Test Mac',
    agents: more.agents ?? fakeAgents(options, more.signedOut, more.each, more.perUse, more.oneAccount, more.unsure),
    ...(more.countdown === null ? {} : { countdown: more.countdown ?? Duration.millis(300) }),
    ...(more.drafting === undefined ? {} : { drafting: more.drafting }),
    secrets: Secrets.memory(more.keychain),
    connectors: more.connectors ?? fakeConnectors({}),
    ...(more.listenEvery === undefined ? {} : { listenEvery: more.listenEvery }),
    ...(more.externalWaitEvery === undefined ? {} : { externalWaitEvery: more.externalWaitEvery }),
    ...(more.mergeLineEvery === undefined ? {} : { mergeLineEvery: more.mergeLineEvery }),
    checksAppear: more.checksAppear ?? Duration.zero,
    ...(more.checksStuck === undefined ? {} : { checksStuck: more.checksStuck }),
    ...(more.checksTold === undefined ? {} : { checksTold: more.checksTold }),
    ...(more.othersWait === undefined ? {} : { othersWait: more.othersWait }),
    publishAgain: more.publishAgain ?? Duration.zero,
    ...(more.agentConfigs === undefined ? {} : { agentConfigs: more.agentConfigs }),
    betweenAgents: more.betweenAgents ?? Duration.zero,
    programWait: more.programWait ?? { every: Duration.millis(10), within: Duration.millis(100) },
    ...(more.agentsRoot === undefined ? {} : { agentsRoot: more.agentsRoot }),
    ...(more.download === undefined ? {} : { fetch: more.download }),
    modelWait: more.modelWait ?? { every: Duration.millis(10), within: Duration.millis(50) },
    // Cards worked out afresh on every read, as most tests write the store by hand; `ALTHAR_TEST_KEEP_CARDS=1` keeps them as
    // Althar does, to run any test on the cache production reads through.
    keptFor: more.keptFor ?? (process.env.ALTHAR_TEST_KEEP_CARDS === '1' ? KEPT_FOR : Duration.zero),
    ...(more.stalls === undefined ? {} : { stalls: more.stalls }),
    ...(more.stopGrace === undefined ? {} : { stopGrace: more.stopGrace }),
    ...(more.permissionJudgeTimeout === undefined ? {} : { permissionJudgeTimeout: more.permissionJudgeTimeout }),
    ...(more.modelFacts === undefined ? {} : { modelFacts: more.modelFacts }),
    ...(more.editors === undefined ? {} : { editors: more.editors }),
    setups: { shell: '/bin/sh', ...more.setups },
    ...(more.load === undefined ? {} : { load: more.load }),
    ...(more.finderEvery === undefined ? {} : { finderEvery: more.finderEvery }),
    // No test reads a real sign-in: a provider's usage endpoint answers that there is none, unless a test says.
    usage: { readEndpoint: () => Promise.resolve({ kind: 'none' as const }), ...more.usage },
    // A round waits a moment, not two seconds, for its lead to report what it left running after its turn: the fake
    // agents report it within the turn, but where a test says.
    idle: { reports: Duration.millis(300), ...more.idle },
    ...(more.serving === undefined ? {} : { serving: more.serving }),
    ...(more.onDevice === undefined ? {} : { onDevice: more.onDevice }),
    ...(more.screenshot === undefined ? {} : { screenshot: more.screenshot }),
    ...(more.page === undefined ? {} : { page: more.page }),
    ...(more.computer === undefined ? {} : { computer: more.computer }),
    ...(more.computerEnded === undefined ? {} : { computerEnded: more.computerEnded }),
    ...(more.skills === undefined ? {} : { skills: more.skills }),
    ...(more.workers === undefined ? {} : { workers: more.workers }),
    busy: { machine: ROOMY, pressure: false, ...more.busy },
    ...(more.automations === undefined ? {} : { automations: more.automations }),
    ...(more.zone === undefined ? {} : { zone: more.zone }),
    disk: more.disk ?? (() => Effect.succeed(ROOMY_DISK)),
    // Room for every new folder unless a test says, whatever the Mac it runs on has free.
    room: more.room ?? (() => Effect.succeed(ROOMY_DISK.free)),
    ...(more.device === undefined ? {} : { device: more.device }),
    // No test reaches a real service: one asked about answers, as it would online, unless the test says.
    connectivity: { answers: () => Effect.succeed(true), ...more.connectivity },
    ...(more.foldersFirst === undefined ? {} : { foldersFirst: more.foldersFirst }),
    leftFirst: more.leftFirst ?? Duration.hours(1),
    ...(more.leftEvery === undefined ? {} : { leftEvery: more.leftEvery }),
    local: { every: more.localEvery ?? Duration.millis(100) },
    ...(more.release === undefined ? {} : { release: more.release }),
    ...(more.ownComputer === undefined ? {} : { ownComputer: more.ownComputer }),
  })

/** A disk with half of its 1 TB free: room enough that no finished task's folder goes for want of space. */
export const ROOMY_DISK = { total: 1024 ** 4, free: 1024 ** 4 / 2, used: 1024 ** 4 / 2 }

/** A machine with room for as many agents at once as Althar runs: 64 cores and 256 GB. */
export const ROOMY = { cores: 64, memory: 256 * 1024 ** 3 }

/** A GitHub instance that never answers: `.test` names nothing, so git's fetches fail at once, and the fake service stands in for its API. */
export const HOST = 'https://github.test'

/**
 * A repository whose origin is on a GitHub instance, as far as its remote
 * says, and a bare repository on disk that takes what is pushed to it.
 */
export const hosted = (path: ReadonlyArray<string> = ['meridian', 'api']) => {
  const working = repository()
  execFileSync('git', ['remote', 'add', 'origin', `${HOST}/${path.join('/')}.git`], { cwd: working })
  const bare = mkdtempSync(join(tmpdir(), 'althar-remote-'))
  // Seed the local remote without a push to the protected default branch.
  execFileSync('git', ['clone', '-q', '--bare', '--', working, bare])
  return { working, bare }
}

/** Opens a new repository as a project, asking about more than what can't be undone, and creates a task in it. */
export const task = (title = 'Retry checkout') =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    // Asking about more than what can't be undone, as these tests of asking were written for; a project allows everything else
    // by default (ADR-097), which a test of that says itself.
    yield* (yield* Policies).set(project.projectId, { allowEverything: false }, (yield* Instance).personId)
    const created = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', { title }),
      projectId: project.projectId,
      title,
    })
    return { project, task: created }
  })

/**
 * A reset two minutes off, for a test on its clock (`onTestClock`): the test moves the clock to it (`atReset`) once
 * what comes before it has, as another task's lead taking the one place, however long getting there took. Further
 * than any test takes to get there, and nearer than what else the runtime does by the clock meanwhile, which the move
 * brings on too: a quiet turn's stall at ten minutes, a plan's countdown at five.
 */
export const later = () => Date.now() + 2 * 60_000

/**
 * A reset two weeks off, for a test on the real clock that reads when the reset is in what the thread says
 * (`whenWords`): that far off it is said as its date whatever the time is now, so a notice said before midnight
 * reads the same to an assertion made after it (#1246). One nearer gains a weekday as the day turns.
 */
export const weeksAway = () => Date.now() + 14 * 24 * 60 * 60_000

/** The test's clock moved on to a reset as an agent's error gives it, to the second, and no further: nothing due after it comes yet. */
export const atReset = (at: number) => TestClock.setTime(Math.ceil(at / 1000) * 1000)

/** Waits until a query returns rows that pass the check, as long as its test may take (@althar/testing). */
export { until } from '@althar/testing/effect'

/** Waits until no turn runs in a thread: a pull request that couldn't open is tried again only once its task's lead rests. */
export const leadRests = (threadId: string) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    const at = Effect.map(sessions.running(threadId), (one) => Option.exists(one, (running) => running.turnRunning))
    yield* until(at, (runs) => !runs)
  })

/**
 * Runs a test on its TestClock (`it.effect`), set to now and kept going with real time: what the runtime waits a
 * moment for, as a plan's countdown or a git process, comes as it would, and the test moves the clock on at once
 * (`TestClock.adjust`, `TestClock.setTime`) to what it would wait minutes or hours for, as a reset or a sweep. The
 * runtime and the fake agents in this process read that clock, so what waits for a time goes on exactly when the test
 * moves the clock past it: never before, on a slow machine, and never later.
 */
export const onTestClock = <A, E, R>(test: Effect.Effect<A, E, R>) =>
  TestClock.testClockWith((clock) =>
    Effect.gen(function* () {
      let last = Date.now()
      yield* clock.setTime(last)
      // Forked from the test, it ends with it.
      yield* Effect.forkChild(
        Effect.forever(
          Effect.andThen(
            clock.withLive(Effect.sleep(Duration.millis(10))),
            Effect.suspend(() => {
              const passed = Date.now() - last
              last += passed
              return clock.adjust(passed)
            }),
          ),
        ),
      )
      return yield* test
    }),
  )

/** Where in a test a helper of this file was asked for: the first frame outside it, the testing package and dependencies. */
const askedFrom = () => {
  const frames = (new Error().stack ?? '').split('\n').slice(1)
  const outside = frames.find(
    (frame) =>
      /:\d+:\d+\)?$/.test(frame) && !/[\\/]tests[\\/]support\.ts:|[\\/](packages[\\/]testing[\\/]src|node_modules)[\\/]/.test(frame),
  )
  return outside === undefined ? undefined : (/\((.+)\)$/.exec(outside)?.[1] ?? outside.trim().replace(/^at /, ''))
}

/**
 * `waiting` on the runtime's background work, given until its test's own time is nearly up (@althar/testing's
 * `deadline`), told by a real timer, so a test on a TestClock it doesn't move gives up too. Giving up, it says what it
 * waited for, where the test asked, and what the registry knew then.
 */
const inTime = <A, E>(waiting: Effect.Effect<A, E>, what: string, where: string | undefined) =>
  Effect.flatMap(Background, (background) =>
    Effect.raceFirst(
      waiting,
      Effect.callback<never>((resume) => {
        const late = Effect.flatMap(background.running, (running) =>
          Effect.die(
            new Error(`Timed out waiting for ${what}${where === undefined ? '' : ` (at ${where})`}; last saw ${JSON.stringify(running)}`),
          ),
        )
        // The test's own time is the real clock's, which a TestClock doesn't move.
        const timer = setTimeout(() => resume(late), Math.max(0, deadline() - Date.now()))
        return Effect.sync(() => clearTimeout(timer))
      }),
    ),
  )

/**
 * Waits until nothing the runtime's registry knows (kit/background/background.ts) is in a round: a loop's rounds, each with the
 * moment a woken loop gathers in, and what a round hands on through `fork`. What a round forks any other way isn't
 * waited for (`runtime-unnamed-forks` counts it): a test waits for what that work does instead. A gather sleeps on the
 * Clock: on the test's clock, a test that woke a loop moves the clock on (`TestClock.adjust`) or ticks the loop, or
 * this waits to its deadline.
 */
export const settle = () => {
  const where = askedFrom()
  return inTime(
    Effect.flatMap(Background, (background) => background.settled),
    'background work to settle',
    where,
  )
}

/**
 * Runs the named loop's next round now, cutting its sleep short (between rounds, or the moment a woken round gathers
 * in), and waits until that round is over. It fails as that round failed, or as the loop ended before it.
 */
export const tick = (name: string) => {
  const where = askedFrom()
  return inTime(
    Effect.flatMap(Background, (background) => background.tick(name)),
    `a round of ${name}`,
    where,
  )
}

/**
 * Until the test's scope closes, each round of the runtime's background work begins only some turns of the scheduler
 * after it is asked for, as on a machine busy with other work. A loop that takes its wake through the registry
 * (`loop.take`, `loop.listen`, `loop.stream`) holds it meanwhile, and `settle` waits for the round; one woken past it
 * looks idle until then, so a test that settles reads before the round has run, every time rather than now and again.
 */
export const late = (turns = 12) => Effect.flatMap(Background, (background) => background.late(turns))

/** How many rounds the runtime's background work of that name has been through, all of it alike. */
export const roundsOf = (name: string) =>
  Effect.flatMap(Background, (background) =>
    Effect.map(background.running, (running) => running.reduce((sum, work) => (work.name === name ? sum + work.rounds : sum), 0)),
  )

/**
 * A turn's end no agent ran, as a session says one (sessions/turns/turns.ts): what follows from it owed in a transaction of its
 * own, then given as Live says the turn ended, in one step. A test settles for what follows.
 */
export const endTurn = (turn: Omit<TurnEnd, '_tag'>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const followUps = yield* FollowUps
    const live = yield* Live
    const [thread] = yield* sql<{ projectId: ProjectId }>`SELECT project_id FROM threads WHERE id = ${turn.threadId}`
    if (thread === undefined) return yield* Effect.die(new Error(`No thread ${turn.threadId} to end a turn on.`))
    const ended: TurnEnd = { _tag: 'TurnEnded', ...turn }
    const owed = yield* sql.withTransaction(followUps.owe(thread.projectId, ended))
    yield* Effect.uninterruptible(Effect.andThen(followUps.release(owed), live.publish(ended)))
  })

/** The thread's items, oldest first, with their content parsed. */
export const items = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{
      kind: string
      content: string
      toolCallId: string | null
    }>`SELECT kind, content, tool_call_id FROM thread_items WHERE thread_id = ${threadId} ORDER BY sequence`
    return rows.map((row) => ({ kind: row.kind, content: JSON.parse(row.content) as Record<string, unknown>, toolCallId: row.toolCallId }))
  })

/** The thread's turns, oldest first. */
export const turns = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{
      id: string
      state: string
      stopReason: string | null
      errorClass: string | null
      usage: string | null
      providerSessionId: string
      prompt: string | null
      inputs: number
    }>`
      SELECT t.id, t.state, t.stop_reason, t.error_class, t.usage, t.provider_session_id, t.prompt,
        (SELECT count(*) FROM turn_delivery_inputs i WHERE i.delivery_id = t.id) AS inputs
      FROM turn_deliveries t WHERE t.thread_id = ${threadId} ORDER BY t.requested_at, t.id`
  })

/** The notices on a thread, as their titles and descriptions, oldest first. */
export const notices = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{
      content: string
    }>`SELECT content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'notice' ORDER BY sequence`
    return rows.map((row) => JSON.parse(row.content) as Readonly<Record<string, string>>)
  })

/** The names of the tools a session is given, as its agent lists them. */
export const listTools = (access: ToolAccess) =>
  Effect.gen(function* () {
    const granted = yield* (yield* ToolServer).grant(access)
    const server = granted.server
    if (server.type !== 'http') return []
    return yield* Effect.promise(async () => {
      const client = new Client({ name: 'test', version: '1.0.0' })
      const transport = new StreamableHTTPClientTransport(new URL(server.url), { requestInit: { headers: server.headers } })
      await client.connect(transport as Parameters<typeof client.connect>[0])
      try {
        return (await client.listTools()).tools.map((tool) => tool.name).toSorted()
      } finally {
        await client.close()
      }
    })
  })

/** The tools an agent with this access is offered, as it reads them: each one's name, description and input. */
export const toolsOf = (access: ToolAccess) =>
  Effect.gen(function* () {
    const granted = yield* (yield* ToolServer).grant(access)
    const server = granted.server
    if (server.type !== 'http') return []
    return yield* Effect.promise(async () => {
      const client = new Client({ name: 'test', version: '1.0.0' })
      const transport = new StreamableHTTPClientTransport(new URL(server.url), { requestInit: { headers: server.headers } })
      await client.connect(transport as Parameters<typeof client.connect>[0])
      try {
        return (await client.listTools()).tools.map((tool) => ({
          name: tool.name,
          description: tool.description ?? '',
          properties: Object.keys(tool.inputSchema.properties ?? {}),
        }))
      } finally {
        await client.close()
      }
    })
  })

/** The tools an agent with this access is offered, each with the description it reads. */
export const toolDescriptions = (access: ToolAccess) =>
  Effect.map(toolsOf(access), (tools): Record<string, string> => Object.fromEntries(tools.map((tool) => [tool.name, tool.description])))

/**
 * A test task's description, with `[lead:edit]` where its plan has a review and it doesn't say otherwise: a task
 * with nothing built runs no review, so a test about a review builds something first unless it asks for `[lead:nothing]`.
 */
export const withWork = (description: string, review: boolean) =>
  review && !description.includes('[lead:edit]') && !description.includes('[lead:commit]') && !description.includes('[lead:nothing]')
    ? `${description} [lead:edit]`
    : description

/** Calls one of Althar's tools as an agent with this access would: over MCP, with the session's token. */
/**
 * A session for a thread's tool calls, as the store keeps one, and a way to
 * start its turns: each a live turn with one message in it, the person's from
 * the window (`person`) or news's, which gives that message's id, as read_turn
 * would. Every earlier turn of the thread ends first.
 */
export const turnsFor = (access: ToolAccess) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    // The thread's live session where it has one: a thread has one at a time.
    const [live] = yield* sql<{ id: string }>`SELECT id FROM provider_sessions WHERE thread_id = ${access.threadId} AND state = 'active'`
    const sessionId = live?.id ?? (yield* newId(Ids.providerSession))
    if (live === undefined)
      yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: sessionId, projectId: access.projectId, threadId: access.threadId, agentId: 'codex', state: 'active', startedAt: yield* timestamp })}`
    const turn = (body: string, origin: 'person' | 'news' = 'person') =>
      Effect.gen(function* () {
        yield* sql`UPDATE turn_deliveries SET state = 'completed', ended_at = ${yield* timestamp} WHERE thread_id = ${access.threadId} AND state = 'delivered'`
        const accepted = yield* (yield* Sessions).send({
          envelope: yield* Runtime.envelope('thread.send', {}),
          threadId: access.threadId,
          body,
          sender: origin === 'person' ? { kind: 'window' } : { kind: 'internal' },
          origin: origin === 'person' ? 'system' : 'news',
        })
        const turnId = yield* newId(Ids.turnDelivery)
        yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: turnId, projectId: access.projectId, threadId: access.threadId, providerSessionId: sessionId, controllerGeneration: 1, state: 'delivered', origin, requestedAt: yield* timestamp, deliveredAt: yield* timestamp })}`
        yield* sql`INSERT INTO turn_delivery_inputs ${sql.insert({ projectId: access.projectId, deliveryId: turnId, userInputId: accepted.inputId, position: 1 })}`
        return accepted.inputId
      })
    return { access: { ...access, sessionId } satisfies ToolAccess, turn }
  })

export const callTool = (access: ToolAccess, name: string, args?: Record<string, unknown>) =>
  Effect.map(callToolAtOnce(access, name, [args]), (said) => said[0] ?? '')

/** Calls one of Althar's tools, and gives back all it answered: its words, and any picture, as the agent gets them. */
export const callToolWhole = (access: ToolAccess, name: string, args?: Record<string, unknown>) =>
  Effect.gen(function* () {
    const granted = yield* (yield* ToolServer).grant(access)
    const server = granted.server
    if (server.type !== 'http') return { isError: true, content: [] as ReadonlyArray<Record<string, unknown>> }
    return yield* Effect.promise(async () => {
      const client = new Client({ name: 'test', version: '1.0.0' })
      const transport = new StreamableHTTPClientTransport(new URL(server.url), { requestInit: { headers: server.headers } })
      await client.connect(transport as Parameters<typeof client.connect>[0])
      try {
        const result = await client.callTool(args === undefined ? { name } : { name, arguments: args })
        return {
          isError: result.isError === true,
          content: (Array.isArray(result.content) ? result.content : []) as ReadonlyArray<Record<string, unknown>>,
        }
      } finally {
        await client.close()
      }
    })
  })

/** Calls one of Althar's tools several times at once over one connection, as an agent's parallel calls reach it: what each said. */
export const callToolAtOnce = (access: ToolAccess, name: string, calls: ReadonlyArray<Record<string, unknown> | undefined>) =>
  Effect.gen(function* () {
    const toolServer = yield* ToolServer
    const granted = yield* toolServer.grant(access)
    const server = granted.server
    if (server.type !== 'http') return calls.map(() => '')
    return yield* Effect.promise(async () => {
      const client = new Client({ name: 'test', version: '1.0.0' })
      const transport = new StreamableHTTPClientTransport(new URL(server.url), { requestInit: { headers: server.headers } })
      await client.connect(transport as Parameters<typeof client.connect>[0])
      try {
        return await Promise.all(
          calls.map(async (args) => {
            const result = await client.callTool(args === undefined ? { name } : { name, arguments: args })
            const content = Array.isArray(result.content) ? result.content : []
            return content.map((part) => (typeof part === 'object' && part !== null && 'text' in part ? String(part.text) : '')).join('')
          }),
        )
      } finally {
        await client.close()
      }
    })
  })

/**
 * The repositories that took a push, in the order they took them, each by the name given it: a hook in each bare repository
 * writes it down as it takes one. A host's push target alone doesn't say, as Althar fetches from it too.
 */
export const pushLog = () => {
  const file = slashPath(join(mkdtempSync(join(tmpdir(), 'althar-pushes-')), 'pushes'))
  return {
    /** Writes `name` down each time `bare` takes a push. */
    watch: (bare: string, name: string) =>
      writeFileSync(join(bare, 'hooks', 'pre-receive'), `#!/bin/sh\ncat >/dev/null\necho '${name}' >> '${file}'\n`, {
        mode: 0o755,
      }),
    pushedTo: (): ReadonlyArray<string> =>
      existsSync(file)
        ? readFileSync(file, 'utf8')
            .split('\n')
            .filter((line) => line !== '')
        : [],
  }
}
