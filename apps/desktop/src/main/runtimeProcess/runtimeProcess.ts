import { randomUUID } from 'node:crypto'
import { homedir } from 'node:os'
import { join } from 'node:path'

import { type AttentionEvent, emitterPort } from '@althar/contracts'
import type { Shot } from '@althar/runtime'
import { words } from '@althar/words'
import { locale } from '@althar/words'
import { app, BrowserWindow, dialog, MessageChannelMain, net, shell, type UtilityProcess, utilityProcess, type WebContents } from 'electron'

import { isStartupStage, type StartupStage } from '../../startup/startup'
import type { CrashReports } from '../diagnostics/crashReports'
import type { HeldPreferences } from '../preferences/heldPreferences'
import { answerLocal, handPort, tell } from '../ipc/ipc'
import type { Logs } from '../diagnostics/logs'
import { watchOnline } from './online'
import { factsAsker } from '../report/reports'
import { afterExit, tryingAgain } from './restarts'
import { watchRuntimeAttention } from './runtimeAttention'
import { failureForWindow, type StoreFailure, storeFailureOf } from './storeFailure'
import { compiledIn } from '../places/windowFolder'

/*
 * The runtime's utility process, as main runs it (docs/architecture/02): it
 * starts with the profile and task folders in its environment, hears what
 * needs the person over a port of its own (runtimeAttention.ts), and is told
 * whether the computer is online. Each window's page load gets a fresh port
 * to it. What it says goes to the part of main it is for, by its type; what
 * main asked it is answered with nothing once it goes. If it crashes it
 * starts again, and every window on this computer reloads and reconnects;
 * more than three crashes in a minute end the app instead (restarts.ts). A
 * store it can't serve (an update that couldn't move it, a profile in use)
 * is kept and shown in every window in place of a port, and no runtime
 * starts again unless the person asks to try again.
 */

export interface RuntimeMessage {
  readonly type?: string
  readonly stage?: unknown
  readonly requestId?: string
  readonly grant?: string
  readonly value?: unknown
  /** A usage event, as the runtime says it; main/diagnostics/usageData.ts keeps only what it names. */
  readonly usage?: unknown
  readonly usageAt?: unknown
  /** What the runtime couldn't handle (runtime/crashes.ts); main/diagnostics/crashReports.ts reads it. */
  readonly crash?: unknown
  /** A screenshot an agent asked for (main/browser/screenshots.ts). */
  readonly shot?: Shot
  /** A page call from a tool of the runtime's (main/browser/bridge.ts): whose page, and what is asked of it. */
  readonly call?: unknown
  /** Tasks over and projects removed (settled.ts), whose pages' cookies may go. */
  readonly owners?: unknown
  /** The ports the runtime listens on, which no canvas may reach (ADR-104). */
  readonly ports?: unknown
}

/** What a part of main does with a message of the runtime's: the message, and the process it came from. */
export type Heard = (message: RuntimeMessage, child: UtilityProcess) => void

export interface RuntimeOptions {
  /** The runtime's entry, runtime/runtime.js in the build. */
  readonly entry: string
  readonly profile: () => string
  /** Where new tasks' folders go: the default, and the folder the person chose, which the runtime checks as each is made. */
  readonly taskRoot: { readonly fallback: string; readonly chosen: string | null }
  readonly logs: Pick<Logs, 'dir' | 'info' | 'error' | 'keepOutput'>
  /** Puts a step of the launch's start in the log (main/diagnostics/launch.ts). */
  readonly mark: (stage: string, duration?: number, windowId?: number) => void
  /** Whether the first screen is up, or none will be: a runtime that starts after it is told so. */
  readonly firstScreenDrawn: () => boolean
  /** Whether it reads the computer for the meter's trace while no window asks, and lets the command line in, once they are read. */
  readonly preferences: Pick<HeldPreferences, 'read' | 'now'>
  /** Whether the person's Althar account is on, as its feature flag says: always off in a packaged app (preferences/featureFlags.ts). */
  readonly accounts: () => boolean
  /** What the runtime says needs the person, as it says it. */
  readonly nudged: (event: AttentionEvent) => void
  /** What it says happened, for usage data, and when. */
  readonly usage: (said: unknown, at: number) => void
  /** Reports a crash, as crash reports do (main/diagnostics/crashes.ts). */
  readonly crashed: (report: (sender: CrashReports) => void) => void
  /** Lets crash reports and usage data on their way go, as a runtime that keeps stopping ends the app. */
  readonly sendersStopped: () => Promise<unknown>
  readonly quitting: () => boolean
  /** Althar's own windows: each hears how the runtime starts. */
  readonly windows: () => Iterable<BrowserWindow>
  /** Whether web contents are one of Althar's own windows, on this computer's workspace. */
  readonly mineLocal: (contents: WebContents) => boolean
  /** Whether a window's workspace, by its web contents' id, is this computer's. */
  readonly onThisComputer: (id: number) => boolean
  /** Gives a window on another computer's workspace its port there; whether it was one (main/workspaces/main.ts). */
  readonly connectWorkspace: (window: BrowserWindow) => boolean
}

export const runtimeProcess = (options: RuntimeOptions) => {
  const { logs } = options
  let runtime: UtilityProcess | undefined
  let restarts: ReadonlyArray<number> = []
  /* The store an update couldn't move, or a profile another Althar has open, once the runtime says so: every window shows it, and no runtime starts again. */
  let storeFailure: StoreFailure | undefined
  /* The person asked to try a profile again: the runtime that found it open is stopped, and a new one starts in its place. */
  let retrying = false
  let startupStage: StartupStage = 'data'
  /** The ports Althar's runtime listens on, as it says once it is ready: no canvas reaches them (ADR-104). */
  const listening = new Set<number>()

  /*
   * What reports ask the runtime (main/report/reports.ts), the names a crash report hides, what Quit would stop, and the
   * person's own MCP servers and skills here, which a window on another workspace offers to add there (main/workspaces/servers.ts).
   */
  const askers = {
    facts: factsAsker(),
    names: factsAsker('names'),
    work: factsAsker('work'),
    'own-servers': factsAsker('own-servers'),
    'own-skills': factsAsker('own-skills'),
  }
  /** Grants the runtime has yet to confirm, by request. */
  const granting = new Map<string, (grant: string | null) => void>()
  /* What the runtime is asked of which tasks and projects are over, by request. */
  const settling = new Map<string, (owners: ReadonlyArray<string>) => void>()

  /* What other parts of main hear of it: its messages by type, and its going. */
  const hearing = new Map<string, Array<Heard>>()
  const going: Array<() => void> = []
  const heard = (message: RuntimeMessage, child: UtilityProcess) => {
    for (const listener of hearing.get(message.type ?? '') ?? []) listener(message, child)
  }

  const tellStage = () => {
    for (const window of options.windows()) if (!window.isDestroyed()) tell(window.webContents, 'althar:startup-stage', startupStage)
  }
  /** Tells the runtime whether the meter is on (`showLoad`), so it reads the computer in the background for its trace only then. */
  const meter = (child: UtilityProcess | undefined) => child?.postMessage({ type: 'load', on: options.preferences.now().showLoad })
  /** Tells the runtime whether the command line reaches it (`commandLine`), so it opens its private socket or shuts it. */
  const commandLine = (child: UtilityProcess | undefined) =>
    child?.postMessage({ type: 'command-line', on: options.preferences.now().commandLine })
  /** Every window of Althar's on this computer's workspace: a preview's isn't one. */
  const localWindows = () => BrowserWindow.getAllWindows().filter((window) => options.mineLocal(window.webContents))

  const start = () => {
    const profile = options.profile()
    options.mark('runtime-start')
    const child = utilityProcess.fork(options.entry, [], {
      serviceName: 'Althar runtime',
      // What it writes goes to runtime.log, and in development on to the terminal too.
      stdio: 'pipe',
      env: {
        ...process.env,
        ALTHAR_PROFILE: profile,
        // Where new tasks' folders go: the default, and the folder the person chose, which the runtime checks as each is made.
        ALTHAR_WORKTREES: options.taskRoot.fallback,
        ALTHAR_CHOSEN_WORKTREES: options.taskRoot.chosen ?? '',
        ALTHAR_APP_VERSION: app.getVersion(),
        // The language this process chose, for what the runtime's process says to the person (runtime/said.ts).
        ALTHAR_LOCALE_IN_USE: locale,
        ALTHAR_LOGS: logs.dir,
        // Where it keeps V8's compiled code between launches, as this process does (startup/compileCache.ts).
        ALTHAR_COMPILE_CACHE: compiledIn(app.getPath('userData')),
        // The runtime says in its log when its thread ran late, and which calls took long (`kit/background/lag.ts` in the runtime): packaged or not, so a
        // slowness a person reports has its evidence in the logs on their computer.
        ALTHAR_LAG_LOG: '1',
        // A development build of the app, unpackaged: its workspace takes a development build of the phone's app (ADR-119). Said either way.
        ALTHAR_DEVELOPMENT: app.isPackaged ? '0' : '1',
        // The person's Althar account, on only where its feature flag is: said either way, so nothing inherited turns it on.
        ALTHAR_ACCOUNTS: options.accounts() ? '1' : '0',
        // The Node the agent adapters run on (ADR-033): the packaged app's own, as its binary doesn't run as Node; in dev, Electron's.
        ...(app.isPackaged
          ? { ALTHAR_NODE: join(process.resourcesPath, 'node', 'bin', process.platform === 'win32' ? 'node.exe' : 'node') }
          : {}),
      },
    })
    logs.keepOutput(child)
    const attention = new MessageChannelMain()
    const stopAttention = watchRuntimeAttention(emitterPort(attention.port1), options.nudged, (reason) => {
      if (runtime === child && !options.quitting()) logs.error('Runtime attention connection failed', { reason })
    })
    child.postMessage({ type: 'connect', role: 'internal' }, [attention.port2])
    child.once('spawn', () => logs.info('Runtime started', { pid: child.pid }))
    // Whether the computer is online, so work waits out a lost connection rather than fail on it (ADR-060).
    const stopWatchingOnline = watchOnline(
      () => net.isOnline(),
      (online) => {
        logs.info(online ? 'Online' : 'Offline')
        child.postMessage({ type: 'online', online })
      },
    )
    child.on('message', (message: RuntimeMessage) => {
      if (message.type === 'startup-stage' && isStartupStage(message.stage)) {
        startupStage = message.stage
        return tellStage()
      }
      if (message.type === 'runtime-ready') {
        startupStage = 'screen'
        tellStage()
        options.mark('runtime-ready')
        return heard(message, child)
      }
      if (message.type === 'listening') {
        for (const port of Array.isArray(message.ports) ? message.ports : []) if (Number.isInteger(port)) listening.add(port as number)
        return
      }
      if (message.type === 'settled-among') {
        if (message.requestId !== undefined) settling.get(message.requestId)?.(ownersIn(message.value))
        if (message.requestId !== undefined) settling.delete(message.requestId)
        return
      }
      if (
        message.type === 'facts' ||
        message.type === 'names' ||
        message.type === 'work' ||
        message.type === 'own-servers' ||
        message.type === 'own-skills'
      )
        return askers[message.type].answer(message)
      if (message.type === 'usage') {
        const at = message.usageAt
        if (typeof at === 'number' && Number.isSafeInteger(at) && at > 0 && at <= Date.now()) options.usage(message.usage, at)
        return
      }
      if (message.type === 'crash') return options.crashed((sender) => sender.fromRuntime(message.crash))
      if (message.type === 'store-failed' || message.type === 'profile-in-use') {
        storeFailure = storeFailureOf(message)
        // What stopped it goes in main's log too, so a report of it carries it. A profile in use is the person's to put right, not an error.
        if (storeFailure?.stopped === 'held')
          logs.info('Profile is open in another Althar or the command line', { reason: storeFailure.reason })
        else if (storeFailure?.stopped === 'newer')
          logs.info('The store is a newer Althar’s', { reason: storeFailure.reason, version: storeFailure.version ?? 'unknown' })
        else if (storeFailure !== undefined)
          logs.error('Update couldn’t move the store', { stopped: storeFailure.stopped, reason: storeFailure.reason })
        for (const window of localWindows()) connect(window)
        return
      }
      if (message.type === 'folder-allowed') {
        if (message.requestId === undefined) return
        granting.get(message.requestId)?.(message.grant ?? null)
        granting.delete(message.requestId)
        return
      }
      heard(message, child)
    })
    child.once('exit', (code) => {
      stopAttention()
      stopWatchingOnline()
      runtime = undefined
      // Nothing it was doing goes on without it; a new one says again.
      for (const gone of going) gone()
      if (options.quitting()) logs.info('Runtime exited', { code })
      else logs.error('Runtime exited', { code })
      for (const asker of Object.values(askers)) asker.gone()
      for (const [requestId, settle] of granting) {
        settle(null)
        granting.delete(requestId)
      }
      for (const [requestId, settle] of settling) {
        settle([])
        settling.delete(requestId)
      }
      // A crash is survivable: reconciliation makes a restart safe, and each window reconnects when it reloads.
      const after = afterExit({ quitting: options.quitting(), stopped: storeFailure !== undefined, retrying, restarts, now: Date.now() })
      restarts = after.restarts
      if (after.next === 'stay') return
      if (after.next === 'start') return startAgain()
      logs.error('Runtime keeps stopping; quitting', { restarts: restarts.length })
      options.crashed((sender) => sender.keepsStopping(restarts.length, code))
      dialog.showErrorBox(words.main.app.runtime.stoppedTitle, words.main.app.runtime.stopped(code))
      // Its report gets a moment to go.
      void options.sendersStopped().finally(() => app.quit())
    })
    runtime = child
    // Once the preferences are known: whether to read the computer for the meter's trace while no window asks, and to let the command line in.
    void options.preferences.read.then(() => {
      if (runtime !== child) return
      meter(child)
      commandLine(child)
    })
    if (options.firstScreenDrawn()) child.postMessage({ type: 'first-screen' })
  }

  /** Starts a runtime in place of one that has gone, and has each window connect to it. */
  const startAgain = () => {
    retrying = false
    storeFailure = undefined
    start()
    for (const window of localWindows()) window.webContents.reload()
  }

  /** Gives a window a port to the runtime: once per page load, so a reload gets a fresh connection. */
  const connect = (window: BrowserWindow) => {
    if (options.connectWorkspace(window)) return
    tell(window.webContents, 'althar:startup-stage', startupStage)
    if (storeFailure !== undefined) return tell(window.webContents, 'althar:store-failed', failureForWindow(storeFailure, homedir()))
    if (runtime === undefined) return
    const { port1, port2 } = new MessageChannelMain()
    runtime.postMessage({ type: 'connect' }, [port1])
    handPort(window.webContents, port2)
    options.mark('port-handed-over', undefined, window.webContents.id)
  }

  // The person closed whatever had the profile open and asks Althar to try it again: the runtime that found it held stops, and a new one starts.
  answerLocal(options.onThisComputer, 'althar:try-again', () => {
    const does = tryingAgain({ held: storeFailure?.stopped === 'held', retrying, running: runtime !== undefined })
    if (does === 'start') return startAgain()
    if (does === 'nothing') return
    retrying = true
    runtime?.postMessage({ type: 'shutdown' })
  })

  // Shows the copy of the store from before an update that couldn't move it, in the system's file manager.
  answerLocal(options.onThisComputer, 'althar:show-backup', () => {
    const backup = storeFailure?.backup
    if (typeof backup === 'string') shell.showItemInFolder(backup)
  })

  return {
    start,
    /** The runtime's process, while one runs. */
    current: () => runtime,
    /** Whether it couldn't open the store: it runs, and nothing of the person's runs in it, nor will. */
    unopened: () => storeFailure !== undefined,
    /** Tells the runtime something, while one runs. */
    post: (message: unknown) => runtime?.postMessage(message),
    /** Has `listener` hear each message of the runtime's of `type`, after main's own reading of it. */
    hear: (type: string, listener: Heard) => {
      hearing.set(type, [...(hearing.get(type) ?? []), listener])
    },
    /** Has `listener` hear that the runtime went, before it is started again. */
    gone: (listener: () => void) => {
      going.push(listener)
    },
    /** Asks the runtime for its facts about a thread (`facts`), the names to hide (`names`), or what Quit would stop (`work`); null where none answers. */
    ask: (type: keyof typeof askers, threadId: string | null) => askers[type].ask(runtime, threadId),
    connect,
    /** A port to the runtime, for a worker's preview of this computer's workspace; it fails where none runs. */
    port: () => {
      if (runtime === undefined) throw new Error(words.main.app.runtime.startLocalFirst)
      const { port1, port2 } = new MessageChannelMain()
      runtime.postMessage({ type: 'connect' }, [port1])
      return port2
    },
    /** Tells the runtime a folder the person chose, and returns the grant the window opens it by. */
    allowFolder: (path: string): Promise<string | null> =>
      new Promise((resolve) => {
        if (runtime === undefined) return resolve(null)
        const requestId = randomUUID()
        granting.set(requestId, resolve)
        runtime.postMessage({ type: 'allow-folder', requestId, path })
      }),
    /** Which of these tasks and projects are over, as the runtime says; none without it. */
    settledAmong: (owners: ReadonlyArray<string>) =>
      new Promise<ReadonlyArray<string>>((resolve) => {
        if (runtime === undefined || owners.length === 0) return resolve([])
        const requestId = randomUUID()
        settling.set(requestId, resolve)
        runtime.postMessage({ type: 'settled-among', requestId, owners })
      }),
    /** Tells the runtime whether the meter is on, as the person just switched it. */
    meter: () => meter(runtime),
    /** Tells the runtime whether the person's Althar account is on, as its feature flag was just switched. */
    accounts: () => runtime?.postMessage({ type: 'accounts', on: options.accounts() }),
    /** Tells the runtime whether the command line reaches it, as the person just switched it. */
    commandLine: () => commandLine(runtime),
    listening,
  }
}

/** The tasks and projects in a message of the runtime's, by their ids. */
export const ownersIn = (said: unknown): ReadonlyArray<string> =>
  Array.isArray(said) ? said.filter((one): one is string => typeof one === 'string') : []

export type RuntimeProcess = ReturnType<typeof runtimeProcess>
