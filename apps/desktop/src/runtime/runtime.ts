import { execFile } from 'node:child_process'
import { existsSync, mkdirSync, statSync } from 'node:fs'
import { homedir, hostname } from 'node:os'
import { isAbsolute, join } from 'node:path'

import type { Fetch } from '@althar/connectors'
import { type EndpointRead, probeClaudeSandbox } from '@althar/provider-adapters'
import type { PageDone } from '@althar/runtime/pageBridge'
import { AfterOpen, Secrets, signInsOf, startup, lagLogged, watchLag } from '@althar/runtime'
import { backupsIn, databaseIn, taskRoot } from '@althar/runtime/locations'
import { type Host, startHost } from '@althar/runtime/host'
import { Cause, Clock, Deferred, Duration, Effect, Exit, Fiber, Logger, Queue, Stream } from 'effect'
import { keepCompiledNow } from '../startup/compileCache'
import { handledOf, watchCrashes } from './crashes'
import { editorsHere, openInEditor } from './editors'
import { runtimeFacts, runtimeNames } from './facts'
import { agentsLog, stdoutLogger } from './logging'
import { type Device, deviceHere } from './onDevice'
import { phonesIn, phonesTls } from './phones'
import { localSocket } from './localSocket'
import { relayCloudOf, relayIn } from './relay'
import { lastOpenedBy, openedBy } from './profile/openedBy'
import { profileInUse } from './profile/profileInUse'
import { pagesWith } from './pages'
import { computerWith } from './computer'
import type { ComputerDone, ComputerOwner } from '@althar/runtime/computerBridge'
import type { Work } from '../main/quit/quitWork'
import { canvasTokens } from '../main/canvases/tokens'
import { screenshotsWith, type Taken } from './screenshots'
import { sealingWith } from './sealing'
import { openInBrowser, openInTerminal } from './terminal'
import { type ParentClient, parentHere } from './parent/parent'
import { workersForProfile } from './workers'
// The worker release built from the same commit as this app (apps/host's package): the one its workers run.
import hostPackage from '../../../host/package.json'
import { said, sayIn } from '../startup/language'

/*
 * The runtime, in Electron's utility process (ADR-003). It opens the profile,
 * reconciles what an earlier launch left, and serves the API to each window
 * over the port the main process hands it. What comes to need the person, it
 * tells the main process, which notifies them. Asked to shut down, it stops
 * every session, records it, and exits. Its secrets are kept sealed in the
 * profile; the main process seals and opens them. If an update couldn't move
 * the store (it couldn't be copied first, or a migration didn't finish), it
 * tells the main process what stopped it and where the copy is, serves
 * nothing, and waits to be shut down: a restart would only stop the same way.
 * What usage data says happened goes to the main process too, which sends it
 * only while the person allows it, and so does what it couldn't handle, for
 * a crash report (crashes.ts).
 */

/** What a fake usage endpoint answers: nothing, or one five-hour window at the share used a test names. */
const fakePlan = (used: string | undefined): EndpointRead => {
  const usedPercent = Number(used)
  if (used === undefined || used === '' || !Number.isFinite(usedPercent)) return { kind: 'none' }
  const now = Date.now()
  return {
    kind: 'usage',
    stale: false,
    usage: {
      source: 'endpoint',
      observedAt: new Date(now).toISOString(),
      windows: [{ kind: 'five_hour', minutes: 300, usedPercent, resetsAt: new Date(now + 2 * 3_600_000).toISOString() }],
    },
  }
}

/* Electron's main process, over the parent port, or the native app, over its pipe (parent/parent.ts). */
const parent = parentHere()

/* A harness's hold on the runtime, where one started it: its clock, its ids and what it asks (testing/testControl.ts). Packaged builds leave this out. */
const testing =
  __ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_TEST_CONTROL !== undefined
    ? (await import('./testing/testControl')).testControl(process.env.ALTHAR_TEST_CONTROL, (message) => parent.post(message))
    : undefined

/* What the runtime couldn't handle goes to the main process, from the start, for a crash report (crashes.ts). */
const crashes = watchCrashes((message) => parent.post(message))

/** The main process says where the profile and worktrees are; without them there is nothing to open. */
const required = (name: string) => {
  const value = process.env[name]
  if (value === undefined || value === '') throw new Error(`The runtime needs ${name}`)
  return value
}

const profile = required('ALTHAR_PROFILE')
mkdirSync(profile, { recursive: true })

/* What agents' processes write to stderr, in agents.log, where the main process keeps the app's logs (DEV-61). */
const agents = agentsLog(process.env.ALTHAR_LOGS)

/**
 * The public ids of Althar's own apps on code hosts and trackers, for their browser sign-in, and its GitHub App's slug, for
 * its install page: as the build baked them, unless the environment says otherwise. A service without one offers gh's or
 * glab's sign-in and a pasted token.
 */
const signIns = signInsOf(__ALTHAR_SIGN_IN__, process.env)

/* Secrets the main process is sealing or opening (sealing.ts). */
const { ask: askMain, answer: answerSealed } = sealingWith((message) => parent.post(message))

const secrets = Secrets.sealed(join(profile, 'secrets'), {
  seal: (value) => askMain('seal', value),
  open: (sealed) => askMain('open', sealed),
})

/* Screenshots agents ask for, which the main process draws, with Chromium (screenshots.ts). */
const screenshots = screenshotsWith((message) => parent.post(message))

/* What the lead and the coordinator ask of the page beside their conversation, which the main process answers (pages.ts). */
const pages = pagesWith((message) => parent.post(message))
const computer = computerWith((message) => parent.post(message))

/**
 * Code hosts and trackers are called over the network the parent gives: Chromium's under Electron (appFetch.ts), the
 * native app's own client under it (parent/pipeFetch.ts).
 */
const firstScreen = Deferred.makeUnsafe<void>()
const opened = Effect.runPromise(Deferred.await(firstScreen))

/*
 * Whether Claude Code's sandbox can start here, worked out off the thread once the first screen is drawn (on Linux it
 * starts bubblewrap): a Claude Code session started sooner waits for it, and starts it if it hasn't (registry.ts).
 */
void opened.then(() => probeClaudeSandbox())

/* What this launch compiled is kept for the next (startup/compileCache.ts), a while after the first screen, so it doesn't compete with its reads. */
void opened.then(() => void setTimeout(keepCompiledNow, 5_000).unref())
const fetchNow = parent.fetch
const appFetch: Fetch = async (input, init) => {
  await opened
  return Effect.runPromise(
    startup('network-fetch', Effect.tryPromise({ try: () => fetchNow(input, init), catch: (error) => error })).pipe(
      Effect.provide(Logger.layer([stdoutLogger])),
    ),
  )
}

/*
 * What the person calls this computer, for the place their chats with no project go: on a Mac, the name System Settings
 * gives it, else its host name, as elsewhere. Read off the thread from the moment the runtime starts.
 */
const computerName = new Promise<string>((resolve) => {
  if (process.platform !== 'darwin') return resolve(hostname())
  execFile('scutil', ['--get', 'ComputerName'], { timeout: 2_000 }, (error, stdout) => {
    const name = error === null ? stdout.trim() : ''
    resolve(name === '' ? hostname() : name)
  })
})

/** OpenRouter's public list of models, with each one's scores and prices (ADR-015). */
const MODEL_LIST = 'https://openrouter.ai/api/v1/models'

/* The device outside a Flatpak, once its reach is measured at startup; everything is local until then, and anywhere but a Flatpak (onDevice.ts). */
let device: Device | undefined
/*
 * The end-to-end tests' update that can't move the store: a migration after
 * every real one that always fails, so it is never recorded. Packaged builds
 * leave this out.
 */
const failingUpdate =
  __ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_FAIL_MIGRATION === '1'
    ? { extraMigrations: [{ key: '9999_fails_on_purpose', statements: ['INSERT INTO no_such_table VALUES (1)'] }] }
    : {}

/*
 * Where new tasks' folders go (DEV-145): the folder the person chose in Settings while it can be used, else ALTHAR_WORKTREES, which the
 * main process sets to the default. Checked here, each time a task's folder is made, so a drive taken out or put back counts whether
 * or not Settings is open, an automation's task too; main only says when the person chooses another. Folders already made stay where
 * they are: the store holds their paths. Read through `liveRoot` on the config the services are given, never copied out of it.
 */
const chosenRoot = process.env.ALTHAR_CHOSEN_WORKTREES
const roots = taskRoot(required('ALTHAR_WORKTREES'), chosenRoot !== undefined && isAbsolute(chosenRoot) ? chosenRoot : null, () =>
  performance.now(),
)
const liveRoot = <T extends object>(config: T): T =>
  Object.defineProperty(config, 'worktreeRoot', { get: () => roots.root(), enumerable: true, configurable: true })

const options = {
  database: databaseIn(profile),
  // Packaged, a release: a move a lifecycle forbids is logged and made, never refused, whatever the environment says.
  release: !__ALTHAR_TEST_HOOKS__,
  // A copy of the store before an update migrates it, the newest three.
  backups: backupsIn(profile),
  ...failingUpdate,
  ...(testing === undefined ? {} : { random: testing.random, harness: process.ppid }),
  worktreeRoot: required('ALTHAR_WORKTREES'),
  // About › Storage measures the profile and the logs beside the worktrees.
  ...(process.env.ALTHAR_LOGS === undefined || process.env.ALTHAR_LOGS === ''
    ? {}
    : { storage: { profile, logs: process.env.ALTHAR_LOGS } }),
  accountsRoot: join(profile, 'accounts'),
  // The person's Althar account, only where its feature flag is on, as the main process says (main/preferences/featureFlags.ts).
  accounts: process.env.ALTHAR_ACCOUNTS === '1',
  // Pictures agents hand back and what commands print, by digest; the main process serves the pictures from here.
  artifactsRoot: join(profile, 'artifacts'),
  // Agents the person asked Althar to download, kept in the profile, never on their PATH.
  agentsRoot: join(profile, 'agents'),
  // Skills a task's lead is given: the store in the profile, never in a project, of what the person added from GitHub. Althar ships none.
  skills: { root: join(profile, 'skills') },
  openTerminal: openInTerminal,
  openUrl: openInBrowser,
  screenshot: screenshots.ask,
  // What canvas_look serves beside a canvas's files, as the canvas view does (main/canvases/serve.ts).
  canvasTokens: canvasTokens(),
  page: pages.ask,
  computer: computer.ask,
  computerEnded: (owner: ComputerOwner) => parent.post({ type: 'computer-turn-ended', owner }),
  editors: {
    list: () =>
      device === undefined
        ? editorsHere()
        : editorsHere(homedir(), existsSync, process.platform, (known) =>
            known.cli === undefined ? null : (device?.onDevice.where(known.cli.name) ?? null),
          ),
    open: (editor: string, folder: string, file: string | null, line: number | null) =>
      device === undefined
        ? openInEditor(editor, folder, file, line)
        : openInEditor(editor, folder, file, line, process.platform, {
            find: (name) => device?.onDevice.where(name) ?? null,
            start: device.start,
            path: device.path,
          }),
  },
  // The person's own agents' settings, whose MCP servers and skills every role gets and sync keeps the same (ADR-097).
  // ALTHAR_AGENT_HOME names another home for them, as a demo or a screenshot does, so the person's own aren't touched.
  agentConfigs: { homeDir: process.env.ALTHAR_AGENT_HOME ?? homedir(), folder: join(profile, 'agent-sync') },
  appVersion: process.env.ALTHAR_APP_VERSION ?? '0.0.0',
  deviceName: hostname(),
  ...(agents === null ? {} : { agentStderr: agents.stderr }),
  // Althar itself, on the load meter, is the app's main process and what it started: its windows, its GPU and this runtime.
  load: { app: process.ppid },
}

/** A computer whose processor and memory are always as busy, `share` of them. */
const steady = (share: number) =>
  Effect.sync(() => ({
    at: Date.now(),
    cores: { busy: performance.now() * share, total: performance.now(), count: 1 },
    memory: { used: share * 16 * 1024 ** 3, total: 16 * 1024 ** 3 },
    pressure: null,
    processes: null,
  }))

/** The machine the end-to-end tests name in `ALTHAR_MACHINE`, as `cores,GB`; without one, a large one: 64 cores and 256 GB. */
const machineIn = (named: string | undefined) => {
  const [cores, memory] = (named ?? '').split(',').map(Number)
  return cores !== undefined && memory !== undefined && cores > 0 && memory > 0
    ? { cores, memory: memory * 1024 ** 3 }
    : { cores: 64, memory: 256 * 1024 ** 3 }
}

/**
 * The pressure the end-to-end tests name in `ALTHAR_FAKE_PRESSURE`, read as this computer's own would be: `memory`,
 * critical, so one agent works at a time at once; `cpu`, every core busy with work waiting for them, so the number comes
 * down a place every little while. Without one, none is read: the machine running the tests is never theirs. Under test
 * control it is read as often as a computer's own, by the clock the harness moves: twice at one time, it would say nothing.
 */
const pressureIn = (named: string | undefined) => {
  if (named !== 'memory' && named !== 'cpu') return false as const
  const read = Effect.map(Clock.currentTimeMillis, (at) => ({
    at,
    // Readings that move on, as a computer's do: CPU time spent, and of it, busy.
    cores: { busy: named === 'cpu' ? at * 4 : at, total: at * 4, count: 4 },
    memory: { used: 50, total: 100 },
    pressure: named === 'memory' ? ('critical' as const) : ('normal' as const),
    contention: named === 'cpu' ? 2 : 0.5,
  }))
  return process.env.ALTHAR_TEST_CONTROL === undefined ? { read, every: Duration.seconds(1) } : { read }
}

/* Ports and folders that arrive before the runtime is ready wait here. */
const early: Array<ParentClient> = []
let accept = (client: ParentClient) => void early.push(client)
/* Whether the command line's socket is open, as the main process says, once the runtime can open it (localSocket.ts). */
let socketReady: (change: (on: boolean) => Effect.Effect<void>) => void = () => {}
const socket = new Promise<(on: boolean) => Effect.Effect<void>>((resolve) => {
  socketReady = resolve
})
/* The runtime as its host has it, for the main process's requests to reach. */
let isReady: (host: Host) => void = () => {}
let readyNow = false
const ready = new Promise<Host>((resolve) => {
  isReady = (host) => {
    readyNow = true
    resolve(host)
  }
})

/** The store an update couldn't move: what stopped, the copy from before (if one was made), and what was said. */
const storeStopped = (stopped: 'moving' | 'copying', backup: string | null, reason: string) =>
  Effect.andThen(
    Effect.sync(() => parent.post({ type: 'store-failed', stopped, backup, reason })),
    Effect.never,
  )

/** The store is a newer Althar's than this: which one opened it last, where that is known. */
const storeNewer = (applied: number, supported: number) =>
  Effect.andThen(
    Effect.sync(() =>
      parent.post({
        type: 'store-failed',
        stopped: 'newer',
        backup: null,
        reason: `The store is at migration ${applied}, and this Althar knows ${supported}`,
        version: lastOpenedBy(profile),
      }),
    ),
    Effect.never,
  )

const program = Effect.gen(function* () {
  yield* Effect.logInfo('Startup').pipe(
    Effect.annotateLogs({ stage: 'runtime-entry', elapsed_ms: Math.round(process.uptime() * 1000), pid: process.pid }),
  )
  // In a Flatpak, the person's own agents and editors live outside the sandbox: where they are, and how to run them there.
  parent.post({ type: 'startup-stage', stage: 'device' })
  device = yield* startup('device', deviceHere())
  // The Codex its adapter drives, out on the device, where Codex's own sandbox works (flatpak/codex-host.sh says why, and what to do without one).
  if (process.env.FLATPAK_ID !== undefined) process.env.CODEX_PATH = '/app/bin/althar-host-codex'
  // The end-to-end tests drive the app against a scripted agent and a fake code host, keeping tokens in memory. Packaged builds leave this out.
  // A real agent against the fake GitHub, for a test of what a real lead does on a pull request (e2e/realTools.spec.ts).
  const fakeHost =
    __ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_FAKE_AGENTS !== '1' && process.env.ALTHAR_FAKE_CONNECTORS === 'github'
      ? {
          connectors: (yield* Effect.promise(() => import('./fakeConnectors'))).fakeConnectors,
          secrets: Secrets.memory(),
        }
      : undefined
  const fakeCompactionIdle = Number(process.env.ALTHAR_FAKE_COMPACTION_IDLE_MS)
  const fake =
    __ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_FAKE_AGENTS === '1'
      ? {
          agents: (yield* Effect.promise(() => import('./fakeAgents'))).fakeAgents,
          // Every service, on a demo profile; else the end-to-end tests' GitHub.
          connectors: yield* Effect.promise(() =>
            import('./fakeConnectors').then((loaded) =>
              process.env.ALTHAR_FAKE_CONNECTORS === 'demo' ? loaded.demoConnectors : loaded.fakeConnectors,
            ),
          ),
          secrets: Secrets.memory(),
          // A computer as busy at every reading, for what is counted while nothing on show changes: its share, 0 to 1.
          ...(process.env.ALTHAR_FAKE_LOAD === undefined
            ? {}
            : { load: { app: process.ppid, read: steady(Number(process.env.ALTHAR_FAKE_LOAD)) } }),
          // Althar Cloud, faked by a test where it names one (e2e/fakeCloud.ts); else none is reached.
          ...(process.env['ALTHAR_CLOUD_ORIGIN'] ? { cloudOrigin: process.env['ALTHAR_CLOUD_ORIGIN'] } : {}),
          // The root its phones' attestations end in, in Google's place, where a harness's phone enrolls an approval key (ADR-119).
          ...(process.env.ALTHAR_FAKE_ATTESTATION_ROOT
            ? { approvals: { roots: { android: [Buffer.from(process.env.ALTHAR_FAKE_ATTESTATION_ROOT, 'base64')] } } }
            : {}),
          // Nothing opens in Terminal while the tests drive the app.
          openTerminal: () => Effect.succeed(false),
          // The person's agents' settings are a home of the profile's own, never this computer's.
          agentConfigs: {
            homeDir: process.env.ALTHAR_AGENT_HOME ?? join(profile, 'agent-home'),
            folder: join(profile, 'agent-sync'),
            env: {},
          },
          openUrl: () => Effect.succeed(false),
          // How many agents work at once comes from the machine a test names (`cores,GB`), else a large one, never the one running them.
          // Its pressure is none, unless a test names some (`ALTHAR_FAKE_PRESSURE`): memory that is critical, or the CPU busy.
          busy: { machine: machineIn(process.env.ALTHAR_MACHINE), pressure: pressureIn(process.env.ALTHAR_FAKE_PRESSURE) },
          ...(fakeCompactionIdle > 0 ? { idle: { compaction: Duration.millis(fakeCompactionIdle) } } : {}),
          // No sign-in of the person's is read for its usage: every provider's endpoint answers that there is none,
          // or, where a test names a share used (`ALTHAR_FAKE_PLAN`), each plan's five hours at that, resetting in two hours.
          usage: { readEndpoint: () => Promise.resolve(fakePlan(process.env.ALTHAR_FAKE_PLAN)) },
          // The person's own agents are looked for on the PATH the test gives alone (e2e/support.ts): not in the usual places
          // outside it, such as Homebrew's, which are this computer's.
          agentSearch: { env: process.env, dirs: [] },
        }
      : undefined
  parent.post({ type: 'startup-stage', stage: 'data' })
  const workerWorkspace = yield* workersForProfile(
    // Its workers, brought to the worker release built beside this app as they connect: one release for both.
    { profile, worktrees: options.worktreeRoot, release: hostPackage.version },
    (outcome) => {
      parent.post({ type: 'usage', usage: { name: 'worker_connection', properties: { outcome } }, usageAt: Date.now() })
    },
    // Opened once the person adds a worker: one more of the runtime's own ports, which no canvas may reach (ADR-104).
    (port) => parent.post({ type: 'listening', ports: [port] }),
  )
  const workerOptions = { workers: workerWorkspace.execution }
  // This computer is the person's own, theirs alone: its home keeps a place for their chats with no project. The end-to-end
  // tests' is named as a test says, else Test Mac, never the computer running them.
  const ownComputer = {
    name: fake === undefined ? yield* Effect.promise(() => computerName) : (process.env.ALTHAR_COMPUTER_NAME ?? 'Test Mac'),
  }
  const host = yield* startup(
    'services',
    startHost(
      liveRoot(
        fake === undefined
          ? {
              ...(device === undefined ? options : { ...options, onDevice: device.onDevice, probeRoot: join(profile, 'probe') }),
              ...workerOptions,
              ownComputer,
              ...signIns,
              secrets,
              fetch: appFetch,
              // Phones' approval keys (ADR-119): a development build's only where this app is one too, and Google's revocation list read as the rest of the network is.
              approvals: { development: process.env.ALTHAR_DEVELOPMENT === '1', fetch: appFetch },
              // What is known of models, for the coordinator to weigh (ADR-015): fetched as the runtime starts, kept in the profile.
              modelFacts: { url: MODEL_LIST, cache: join(profile, 'model-facts.json'), fetch: appFetch },
              // Althar Cloud, where this computer signs in to the person's account: althar.ai, or another a developer names.
              ...(process.env['ALTHAR_CLOUD_ORIGIN'] ? { cloudOrigin: process.env['ALTHAR_CLOUD_ORIGIN'] } : {}),
              ...fakeHost,
            }
          : { ...options, ...fake, ...workerOptions, ownComputer },
      ),
      testing?.beside,
    ).pipe(
      Effect.catchTags({
        MigrationFailed: (failure) => storeStopped('moving', failure.backup, failure.reason),
        ForeignKeyViolations: (failure) => storeStopped('moving', failure.backup, said().store.rowsMissing(failure.tables)),
        BackupFailed: (failure) => storeStopped('copying', null, failure.reason),
        DatabaseSchemaTooNew: ({ applied, supported }) => storeNewer(applied, supported),
        DatabaseInUse: () => profileInUse((message) => parent.post(message)),
      }),
    ),
  )
  yield* Effect.try(() => openedBy(profile, options.appVersion)).pipe(
    Effect.catch((error) => Effect.logWarning('Which version opened the store could not be kept', String(error))),
  )
  const size = yield* host.size
  yield* Effect.logInfo('Startup profile').pipe(Effect.annotateLogs({ ...size, database_bytes: statSync(databaseIn(profile)).size }))
  const workerPort = yield* workerWorkspace
    .listen(host.workspaceId)
    .pipe(Effect.catch((error) => Effect.as(Effect.logWarning('The worker listener could not start', error.message), undefined)))
  // Phones reach This Mac's workspace once the person lets them in (Settings › Computers), and again after a restart.
  // Both answer with the one certificate, made again from the same key before it ends, and serve it as it is.
  const tls = yield* phonesTls(profile)
  yield* phonesIn(profile, host, tls).pipe(Effect.catch((error) => Effect.logWarning('Phones could not be let in', String(error))))
  // Reached from anywhere, through Althar's relay, once someone is signed in here: its pass from their account.
  const relay = yield* relayIn(profile, host, relayCloudOf(host.cloud), tls.here, `Althar ${options.appVersion}`, workerWorkspace.inject)
  yield* tls.serving(relay.serving)
  isReady(host)
  parent.post({ type: 'runtime-ready' })
  // The ports the runtime listens on, which no canvas may reach (ADR-104).
  parent.post({
    type: 'listening',
    ports: [host.toolPort, ...(workerPort === undefined ? [] : [workerPort])],
  })
  yield* Effect.logInfo('Runtime ready').pipe(Effect.annotateLogs({ version: options.appVersion, pid: process.pid }))
  // The log says when the runtime's thread ran late, and which window's calls took long (lag.ts), packaged or not.
  if (lagLogged()) yield* watchLag()
  // The command line's private socket, open unless the person turned it off, as the main process says (localSocket.ts).
  socketReady(yield* localSocket(profile, host))
  yield* Effect.forkScoped(
    Stream.runForEach(host.usage, ({ event, at }) => Effect.sync(() => parent.post({ type: 'usage', usage: event, usageAt: at }))),
  )
  // Tasks over and projects removed, for the main process to clear what their pages kept, where the person keeps it that long (ADR-100).
  yield* Effect.forkScoped(Stream.runForEach(host.settling, (owners) => Effect.sync(() => parent.post({ type: 'settled', owners }))))
  // What the runtime kept to what it belonged to and carried on past goes too, as a handled crash report (crashes.ts, ADR-047).
  yield* Effect.forkScoped(
    Stream.runForEach(host.failures, (failure) => Effect.sync(() => parent.post({ type: 'crash', crash: handledOf(failure) }))),
  )
  // The calls a test has refused (refusals.ts).
  const refuses = __ALTHAR_TEST_HOOKS__ ? process.env.ALTHAR_REFUSES : undefined
  const refusing = refuses === undefined ? undefined : (yield* Effect.promise(() => import('./refusals'))).refusing
  const ports = yield* Queue.unbounded<ParentClient>()
  accept = (client) => void Queue.offerUnsafe(ports, client)
  for (const client of early.splice(0)) accept(client)
  for (;;) {
    const client = yield* Queue.take(ports)
    const { port, role } = client
    // Each window's connection lives until its port closes, as when it reloads.
    yield* Effect.forkScoped(
      testing?.served(client) ?? host.serve(refusing === undefined || refuses === undefined ? port : refusing(port, refuses), role),
    )
  }
})

// The runtime's own lines go to stdout, for the main process to keep in runtime.log.
const fiber = Effect.runFork(
  (testing === undefined ? Effect.scoped(program) : testing.on(Effect.scoped(program))).pipe(
    Effect.provide(Logger.layer([stdoutLogger])),
    Effect.provideService(AfterOpen, Deferred.await(firstScreen)),
  ),
)

fiber.addObserver((exit) => {
  if (Exit.isFailure(exit) && !Cause.hasInterruptsOnly(exit.cause)) {
    // What it stopped on is a defect of the runtime's: the main process hears of it before it exits.
    crashes.defect(Cause.squash(exit.cause))
    process.stderr.write(`${Cause.pretty(exit.cause)}\n`)
    process.exit(1)
  }
  process.exit(0)
})

/**
 * What a report needs from the runtime (facts.ts), for the main process:
 * whatever goes wrong reading it, an answer goes back, and at once while the
 * store isn't open, so main says what it can itself.
 */
const tellFacts = (requestId: string, threadId: string | null) => {
  if (!readyNow) return parent.post({ type: 'facts', requestId, error: 'The store isn’t open.' })
  void ready
    .then((host) => Effect.runPromise(runtimeFacts(host, threadId)))
    .then(
      (value) => parent.post({ type: 'facts', requestId, value }),
      (error: unknown) => parent.post({ type: 'facts', requestId, error: error instanceof Error ? error.message : String(error) }),
    )
}

/** The projects' and repositories' names, for the main process to hide in a crash report; at once, with none, while the store isn't open. */
const tellNames = (requestId: string) => {
  if (!readyNow) return parent.post({ type: 'names', requestId, error: 'The store isn’t open.' })
  void ready
    .then((host) => Effect.runPromise(runtimeNames(host)))
    .then(
      (value) => parent.post({ type: 'names', requestId, value }),
      (error: unknown) => parent.post({ type: 'names', requestId, error: error instanceof Error ? error.message : String(error) }),
    )
}

/**
 * The person's own MCP servers on this computer (`Host.ownServers`), or the skills they added from GitHub
 * (`Host.ownSkills`), for a window on another computer's workspace to offer adding there; none, at once, while the store isn't open.
 */
const tellOwn = (type: 'own-servers' | 'own-skills', requestId: string) => {
  if (!readyNow) return parent.post({ type, requestId, value: [] })
  void ready
    .then((host) => Effect.runPromise<ReadonlyArray<unknown>, unknown>(type === 'own-servers' ? host.ownServers : host.ownSkills))
    .then(
      (value) => parent.post({ type, requestId, value }),
      (error: unknown) => parent.post({ type, requestId, error: error instanceof Error ? error.message : String(error) }),
    )
}

/** What Quit would stop (`Host.work`), for the main process to ask the person about; an error answer while the store isn't open, which main takes as nothing to ask. */
const tellWork = (requestId: string) => {
  if (!readyNow) return parent.post({ type: 'work', requestId, error: 'The store isn’t open.' })
  void ready
    .then((host) => Effect.runPromise<Work, unknown>(host.work))
    .then(
      (value) => parent.post({ type: 'work', requestId, value }),
      (error: unknown) => parent.post({ type: 'work', requestId, error: error instanceof Error ? error.message : String(error) }),
    )
}

/** Which of the tasks and projects whose pages kept something are over, for the main process to clear; none while the store isn't open. */
const tellSettled = (requestId: string, owners: ReadonlyArray<string>) => {
  if (!readyNow) return parent.post({ type: 'settled-among', requestId, value: [] })
  void ready
    .then((host) => Effect.runPromise(host.settledAmong(owners)))
    .then(
      (value) => parent.post({ type: 'settled-among', requestId, value }),
      () => parent.post({ type: 'settled-among', requestId, value: [] }),
    )
}

/** A folder the person chose, from the main process: its grant goes back, for the window to open it by. */
const allowFolder = (requestId: string, path: string) =>
  void ready.then((host) =>
    Effect.runPromise(host.allowFolder(path)).then((grant) => parent.post({ type: 'folder-allowed', requestId, grant })),
  )

/** Whether the computer is online, as the main process reads it (ADR-060): the last said, once the store is open. */
const tellOnline = (online: boolean) => void ready.then((host) => Effect.runPromise(host.online(online)))

/** Whether the meter is on, as the main process keeps it (`showLoad`): only then does the runtime read the computer on its own, for the trace. */
const tellLoad = (on: boolean) => void ready.then((host) => Effect.runPromise(host.meter(on)))

/** Whether the person's Althar account is on, as its feature flag was just switched (main/preferences/featureFlags.ts). */
const tellAccounts = (on: boolean) => void ready.then((host) => Effect.runPromise(host.accounts(on)))
/** Whether the command line reaches this workspace (`commandLine`), as the main process keeps it: the socket opens or shuts. */
const tellCommandLine = (on: boolean) => void socket.then((change) => Effect.runPromise(change(on)))

/** What the parent says, each message as it comes. */
const hear = (message: unknown) => {
  if (testing?.heard(message)) return
  const data = message as {
    readonly type?: string
    readonly requestId?: string
    readonly path?: string
    readonly value?: string
    readonly error?: string
    readonly keyring?: boolean
    readonly unreadable?: boolean
    readonly threadId?: string
    readonly shot?: unknown
    readonly online?: boolean
    readonly on?: boolean
    readonly owners?: unknown
    readonly chosen?: unknown
    readonly locale?: unknown
  } | null
  if (data?.type === 'language' && typeof data.locale === 'string') sayIn(data.locale)
  if (data?.type === 'sealed' && data.requestId !== undefined) {
    answerSealed(data.requestId, data)
  }
  if (data?.type === 'screenshot-taken' && data.requestId !== undefined) screenshots.answer(data.requestId, data as Taken)
  if (data?.type === 'page-done' && data.requestId !== undefined) pages.answer(data.requestId, data as PageDone)
  if (data?.type === 'computer-done' && data.requestId !== undefined) computer.answer(data.requestId, data as unknown as ComputerDone)
  if (data?.type === 'first-screen') Effect.runSync(Deferred.succeed(firstScreen, undefined))
  if (data?.type === 'allow-folder' && data.requestId !== undefined && data.path !== undefined) allowFolder(data.requestId, data.path)
  if (data?.type === 'facts' && data.requestId !== undefined) tellFacts(data.requestId, data.threadId ?? null)
  if (data?.type === 'names' && data.requestId !== undefined) tellNames(data.requestId)
  if ((data?.type === 'own-servers' || data?.type === 'own-skills') && data.requestId !== undefined) tellOwn(data.type, data.requestId)
  if (data?.type === 'work' && data.requestId !== undefined) tellWork(data.requestId)
  if (data?.type === 'settled-among' && data.requestId !== undefined && Array.isArray(data.owners))
    tellSettled(
      data.requestId,
      (data.owners as ReadonlyArray<unknown>).filter((one): one is string => typeof one === 'string'),
    )
  if (data?.type === 'online' && typeof data.online === 'boolean') tellOnline(data.online)
  if (data?.type === 'load' && typeof data.on === 'boolean') tellLoad(data.on)
  if (data?.type === 'accounts' && typeof data.on === 'boolean') tellAccounts(data.on)
  if (data?.type === 'command-line' && typeof data.on === 'boolean') tellCommandLine(data.on)
  // Where new tasks' folders go from now on; only an absolute path, as the main process checked it.
  // The person chose another place for new tasks' folders, or the default again (null).
  if (data?.type === 'task-root' && (data.chosen === null || (typeof data.chosen === 'string' && isAbsolute(data.chosen))))
    roots.choose(data.chosen)
  // Interrupting the program closes its scope: every session is stopped and recorded first.
  if (data?.type === 'shutdown') {
    Effect.runFork(Effect.logInfo('Runtime stopping').pipe(Effect.provide(Logger.layer([stdoutLogger]))))
    Effect.runFork(Fiber.interrupt(fiber))
  }
}

// A client's port goes to be served with the rest, once the runtime is ready.
parent.listen({ said: hear, client: (client) => accept(client) })
