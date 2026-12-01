import { isStartupStage, type StartupStage } from '../startup'
import { keepCompiledNow } from '../compileCache'
import { compiledIn, windowFolderOf } from './windowFolder'
import { randomUUID } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { realpath, stat } from 'node:fs/promises'
import { homedir, hostname, userInfo } from 'node:os'
import { dirname, join } from 'node:path'

import { chosenWorktrees, taskRoot as taskRootOf } from '@althar/runtime/locations'

import { outsideAddress, threadLinkAddress } from './externalLink'
import { locations as locationsOf } from './locations'
import { checkPick, earlierWith, makeFolder, stateOf } from './taskFolders'
import { APP_VERSION_ARG, NO_SETUP_ARG, type WindowHome } from '../homes'
import { askText, shownOf } from './homes/servers'
import { startHomeConnections } from './homes/main'
import { canSetUp } from './homes/setup'
import { homePartition, localServicesUnavailable, remoteExternalUrl } from './homes/policy'

import { type AppIcon, DEFAULT_APP_ICON, isAppIcon, readAppIcon, writeAppIcon } from './appIcon'
import { type AppPreferences, DEFAULT_PREFERENCES, doNotTrack, isPreferenceKey, OWN_CONTROL, type TaskFolders } from './appPreferences'
import { FIRST_SCHEME_WAIT, followDesktopScheme, keptSchemeIn, openingScheme, type Scheme, themeSourceFor } from './colorScheme'
import { CHROME_ARG, decideChrome, type DesktopChrome, parseHexAccent } from './desktop'
import { chromeOf, FIRST_CHROME_WAIT, type FollowedChrome, followDesktopChrome, systemSources } from './desktopChrome'
import { keepingAwake } from './awake'
import { availableWindows, bringForward as raiseWindow, focusedLast, openFromEdge } from './bringForward'
import { attachedOf, clipboardPaths, pastedOf, rawFormat } from './attachments'
import { tokenIn } from './clipboard'
import { childKind, type CrashReports, crashReports, goneBadly, type HiddenNames, namesLearned, newDumps } from './crashReports'
import { crashConsent } from './crashConsent'
import { startDictation } from './dictation'
import { isEdgePlace } from './edge'
import { type Edge, startEdge } from './edgeWindows'
import { loginItemOf, openedAtLogin, opensAtLogin } from './loginItem'
import { watchLag } from './lag'
import { startLogs } from './logs'
import { isPlace, showPlace } from './storage'
import { setAppMenu } from './menu'
import { dockCount, notificationsShown, soundOf, tells } from './notify'
import { idle, isQuitAnswer, type QuitAnswer, type QuitQuestion, type Work, workIn } from './quitWork'
import { readAppPreferences, writeAppPreference } from './preferences'
import { claimOnce } from './claimOnce'
import { PICTURE_SCHEME } from './pictureAddress'
import { Option, Schema } from 'effect'
import {
  CANVAS_SCHEME,
  emitterPort,
  NewServer,
  type SyncedAgent,
  THREAD_LINK_FEATURE,
  type AttentionEvent,
  WORKER_PREVIEW_SCHEME,
} from '@althar/contracts'
import { watchRuntimeAttention } from './runtimeAttention'
import { downloadBoard, downloadCanvas } from './canvases/download'
import { handleCanvases } from './canvases/ipc'
import { canvasTokens } from './canvases/tokens'
import { computerChannel, handleComputerWindow } from './computer/ipc'
import { displayInputProblem } from './computer/display'
import { computerSessions } from './computer/sessions'
import { computerWorker } from './computer/worker'
import { testComputerWorker } from './computer/testNative'
import { type Canvases, reachesAlthar, startCanvases } from './canvases/views'
import { type Resize, servePicture } from './pictures'
import type { Shot } from '@althar/runtime'
import { pageWindow } from './screenshotWindow'
import { takeScreenshot } from './screenshots'
import { storeFacts } from './report/mainFacts'
import { factsIn, type RuntimeFacts } from './report/facts'
import { factsAsker, startReports } from './report/reports'
import { clonePlaceFor, findRepositories, foundIds, forWindow, placesFor, shownAt, stillFound } from '@althar/runtime/repositories'
import { watchOnline } from './online'
import { afterExit } from './restarts'
import { alertSounds, playSound } from './sounds'
import { failureForWindow, type StoreFailure, storeFailureOf } from './storeFailure'
import { checkNow, startUpdates } from './updater'
import type { UpdateGlance, Updates } from './updates'
import { installOf, usageData, WELCOME_STEPS } from './usageData'
import { masker } from '../logs/mask'
import { outsideOf } from './browser/addresses'
import { browserAgent } from './browser/devices'
import { type Bridge, bridgeOf } from './browser/bridge'
import { handlePages } from './browser/ipc'
import { ownersOnDisk, partitionsIn, type Pages, startPages } from './browser/pages'
import { workerPreviews } from './browser/workerPreview'
import { saveWorkerSnapshot } from './workerSnapshot'
// Where each editor is, from the runtime's list of them, so its icon can be drawn here.
import { bundleOf } from '../runtime/editors'

import {
  app,
  BrowserWindow,
  clipboard,
  crashReporter,
  dialog,
  ipcMain,
  Menu,
  MessageChannelMain,
  nativeImage,
  globalShortcut,
  nativeTheme,
  net,
  Notification,
  powerMonitor,
  powerSaveBlocker,
  protocol,
  safeStorage,
  screen,
  shell,
  systemPreferences,
  type UtilityProcess,
  utilityProcess,
  type IpcMainInvokeEvent,
  type WebContents,
} from 'electron'

import { appMenu, PAGE, windowOptions } from './windowOptions'
import {
  keyringIsSafe,
  protectConnectionCredential,
  keyringUnavailable,
  passwordStore,
  sealFailure,
  sealWithPortal,
  sealsWithPortal,
  withPortalFeature,
} from './keyring'

/*
 * Electron's main process (docs/architecture/02): windows, the app's
 * lifecycle, and a narrow bridge. It holds no workflow rules and no project
 * state. It starts the runtime in a utility process and restarts it if it
 * crashes, gives each window a message port to it, and on quit asks the
 * runtime to stop its sessions before the app goes. Folders reach the runtime
 * from here, never from the window, which gets a grant for each: one the
 * person picked or dropped, or one of the repositories it found where people
 * keep code (repositories.ts), for the first screen and a new project to
 * offer. It seals and opens the runtime's secrets, such as a code host's
 * token, with Electron's safeStorage; in a Flatpak it prefers the app-specific
 * Secret portal key and falls back only to a safe session keyring. The runtime keeps secrets sealed and never
 * holds the key. It gives the Dock the icon the
 * person chose, and puts Althar at the edge of the screen (edgeWindows.ts):
 * round the notch, or in the menu bar. It keeps the app's own preferences
 * (appPreferences.ts) and acts on them: the Mac kept awake while work runs
 * (awake.ts), and which notifications show, with a sound or not, and the
 * Dock's count (notify.ts).
 * Dictation's microphone, model and speech process are in dictation.ts.
 * The pages beside a conversation are in browser/ (ADR-100): each in its
 * owner's own session, with none of Althar's bridge.
 * A packaged app updates itself (updater.ts): it never restarts into an
 * update while work runs, and only when the person asks, or as they quit.
 * Anonymous usage data goes from here alone (usageData.ts): what the runtime
 * says happened, Althar opening and an update installed, each only while
 * the person's switch is on. So do crash reports (crashReports.ts), behind a
 * switch of their own: what main, the window and the runtime couldn't
 * handle, a process that stopped, and a native crash, masked.
 */

const here = import.meta.dirname

const SHUTDOWN_GRACE = 20_000
/** How long focus settles, moving between Althar's windows, before the edge hears whether Althar is in front. */
const FOCUS_SETTLE = 120

let runtime: UtilityProcess | undefined
let quitting = false
/* The person has said Quit, or nothing is at work: the runtime may be asked to stop. */
let quitConfirmed = false
/* Quit asked what it stops and is waiting on the person: another Quit meanwhile is their yes. */
let quitAsking: { readonly settle: (answer: QuitAnswer) => void } | undefined
/* The person chose to keep working in the background: closing the last window doesn't quit, even after reopening it. */
let keepingOn = false
let dictation: ReturnType<typeof startDictation> | undefined

/*
 * The end-to-end tests' stand-ins for dictation: a fake speech model
 * (ALTHAR_FAKE_SPEECH), and a microphone the system is never asked about
 * (ALTHAR_FAKE_MICROPHONE, and with the fake model), Chromium's own.
 */
/* The end-to-end tests show the window's failure screen: the runtime isn't started, so no port ever comes. Packaged builds leave this out. */
const noRuntime = __ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_NO_RUNTIME === '1'
const fakeSpeech = __ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_FAKE_SPEECH === '1'
const fakeMicrophone = fakeSpeech || (__ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_FAKE_MICROPHONE === '1')
if (fakeMicrophone) {
  app.commandLine.appendSwitch('use-fake-device-for-media-stream')
  app.commandLine.appendSwitch('use-fake-ui-for-media-stream')
}
/*
 * The end-to-end tests run quietly (ALTHAR_QUIET), so a person can carry on
 * at their desk while agents run them: no Dock icon, and nothing becomes the
 * active app or takes focus. The window and the island are there but drawn
 * clear and let the pointer through; the tests drive the pages directly,
 * which need neither. No notification reaches the system; a test that wants
 * them puts its own catcher in.
 */
const quiet = __ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_QUIET === '1'
/*
 * The end-to-end tests close the app with work still running, which Quit would ask about and wait on: they quit without
 * asking, unless a spec of Quit's own says otherwise (ALTHAR_QUIT_WITHOUT_ASKING=0).
 */
const quitWithoutAsking = __ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_QUIT_WITHOUT_ASKING === '1'
if (quiet) Notification.isSupported = () => false
/* The end-to-end tests' PostHog, on this computer (ALTHAR_FAKE_POSTHOG): usage data goes there, under a key of its own. Packaged builds leave this out. */
const fakePostHog = __ALTHAR_TEST_HOOKS__ ? (process.env.ALTHAR_FAKE_POSTHOG ?? '') : ''
const usageTarget = fakePostHog === '' ? __ALTHAR_USAGE__ : { key: 'phc_fake', host: fakePostHog }
let restarts: ReadonlyArray<number> = []
/* The store an update couldn't move, or a profile another Althar has open, once the runtime says so: every window shows it, and no runtime starts again. */
let storeFailure: StoreFailure | undefined
/* The person asked to try a profile again: the runtime that found it open is stopped, and a new one starts in its place. */
let retrying = false

/** The profile and worktrees, as the command-line client has them: a Flatpak's home is a fresh empty one each run, so it keeps worktrees beside its profile (locations.ts). */
const locations = () => locationsOf(process.env, process.platform, homedir())

/* Where new tasks' folders go (DEV-145, taskFolders.ts): ALTHAR_WORKTREES, else the folder chosen in Settings where it can be used now, else
 * where the platform keeps them. The Flatpak keeps them beside its profile, the only place both sides of it share (ADR-027), and offers no
 * other. Read from the profile as Althar starts, before the runtime does; the runtime is told each time it changes. */
const sandboxed = process.env.FLATPAK_ID !== undefined
const envTaskFolders = process.env.ALTHAR_WORKTREES === '' ? undefined : process.env.ALTHAR_WORKTREES
const defaultTaskFolders = () => locationsOf({ ...process.env, ALTHAR_WORKTREES: '' }, process.platform, homedir()).worktrees
const taskRoot = taskRootOf(
  sandboxed ? locations().worktrees : (envTaskFolders ?? defaultTaskFolders()),
  sandboxed || envTaskFolders !== undefined ? null : chosenWorktrees(locations().profile),
  () => performance.now(),
)

// Althar is the name windows, window managers and the desktop see, whichever way the app was started.
app.setName('Althar')

// Off a Mac Electron draws the application menu's bar at the top of every window, frameless or not; the menu is kept for its accelerators (appMenu), and its bar is hidden here (windowOptions.ts, ADR-019).
if (process.platform !== 'darwin') app.on('browser-window-created', (_event, window) => window.setMenuBarVisibility(false))

// Playwright supplies a basic password store and a mock macOS keychain before main loads. Native credential tests must
// use the actual OS service; packaged builds contain neither this switch nor the test environment override.
if (__ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_NATIVE_KEYRING === '1') {
  app.commandLine.removeSwitch('password-store')
  app.commandLine.removeSwitch('use-mock-keychain')
}
// Off a Mac, ask for a secret service where Electron would fall back to plain text (keyring.ts).
const store = passwordStore(process.argv, process.env.XDG_CURRENT_DESKTOP, process.env.FLATPAK_ID !== undefined, process.platform)
if (store !== null) app.commandLine.appendSwitch('password-store', store)
// In any Linux Flatpak, sign-ins prefer the app-specific Secret portal key (keyring.ts).
const portal = sealsWithPortal(process.env.FLATPAK_ID !== undefined, process.platform)
if (portal) app.commandLine.appendSwitch('enable-features', withPortalFeature(app.commandLine.getSwitchValue('enable-features')))

/* Where the window keeps what it remembers, its tabs and pinned models (windowFolder.ts). */
const ownProfile = process.env.ALTHAR_PROFILE
app.setPath(
  'userData',
  windowFolderOf(ownProfile, () => app.getPath('appData')),
)

/*
 * Native crashes, in any of Althar's processes, as Crashpad's minidumps,
 * kept in the profile's window folder and never uploaded: the next launch
 * says only that one happened, where crash reports are on (crashReports.ts).
 */
crashReporter.start({ uploadToServer: false })

/*
 * One Althar to a profile. A second launch (the Dock, a shortcut, a link)
 * brings the first one's window forward and ends; it starts no runtime of
 * its own, which could not open the profile the first holds. The lock is
 * Electron's, kept per user data folder, which is set above from the
 * profile: Althars on profiles of their own, as the end-to-end tests give,
 * run side by side.
 */
const primary = app.requestSingleInstanceLock()
if (!primary) app.quit()
/** When the app is ready, in the instance that holds the lock; in a second, never: it quits without opening anything. */
const ready = primary ? app.whenReady() : new Promise<void>(() => {})

/*
 * The app's logs (logs.ts, DEV-61): where the system keeps an app's logs, or
 * in a profile of its own where one was given, so a test's stay with it.
 */
const logs = startLogs({
  dir: ownProfile !== undefined && ownProfile !== '' ? join(ownProfile, 'logs') : app.getPath('logs'),
  passOn: !app.isPackaged,
})
const startupMark = (stage: string, duration_ms?: number, window_id?: number) =>
  logs.info('Startup', { stage, elapsed_ms: Math.round(process.uptime() * 1000), duration_ms, pid: process.pid, window_id })
logs.info('Startup', { stage: 'process-start', elapsed_ms: 0, pid: process.pid })
startupMark('main-entry')
// Each few seconds in which this thread ran late, as the runtime's log says of its own (lag.ts).
watchLag((lag) => logs.warn('Event loop ran late', { max_ms: lag.maxMs, p99_ms: lag.p99Ms, mean_ms: lag.meanMs }))
let startupStage: StartupStage = 'data'
let firstScreenDrawn = false
/** How long after the first screen what was compiled is written, so it doesn't compete with the screen's first reads. */
const KEEP_COMPILED_AFTER = 5_000
let compiledKept = false
let releaseBackground: () => void = () => {}
const backgroundReady = new Promise<void>((resolve) => {
  releaseBackground = resolve
})
ipcMain.on('althar:startup', (event, stage: unknown, duration: unknown) => {
  if (typeof stage !== 'string' || !/^[a-z-]{1,60}$/.test(stage)) return
  startupMark(stage, typeof duration === 'number' && Number.isFinite(duration) ? duration : undefined, event.sender.id)
  if (stage === 'first-screen-drawn') {
    firstScreenDrawn = true
    releaseBackground()
    runtime?.postMessage({ type: 'first-screen' })
    // What this launch compiled is kept for the next, once the first screen is up (compileCache.ts): after an update, once.
    if (!compiledKept) setTimeout(keepCompiledNow, KEEP_COMPILED_AFTER).unref()
    compiledKept = true
  }
})

/* What reports ask the runtime (report/reports.ts). */
const facts = factsAsker()

/*
 * Pictures agents hand back reach the window at an address of Althar's own,
 * answered from the artifact store (pictures.ts): a standard, secure scheme,
 * registered before the app is ready, as Electron asks.
 */
protocol.registerSchemesAsPrivileged([
  { scheme: PICTURE_SCHEME, privileges: { standard: true, secure: true, supportFetchAPI: true, corsEnabled: true } },
  // An HTML canvas's files (ADR-104): an origin for each canvas, handled only in its project's canvas partition (canvases/views.ts).
  { scheme: CANVAS_SCHEME, privileges: { standard: true, secure: true, supportFetchAPI: true, codeCache: true } },
  { scheme: WORKER_PREVIEW_SCHEME, privileges: { standard: true, secure: true, supportFetchAPI: true, corsEnabled: true } },
])

/** A smaller copy of a picture, drawn by Chromium's own decoder: a JPEG stays one, anything else becomes a PNG, keeping its transparency. */
const resize: Resize = (bytes, type, width) => {
  const picture = nativeImage.createFromBuffer(bytes)
  if (picture.isEmpty() || picture.getSize().width <= width) return null
  const smaller = picture.resize({ width, quality: 'good' })
  return type === 'image/jpeg' ? { bytes: smaller.toJPEG(85), type } : { bytes: smaller.toPNG(), type: 'image/png' }
}

/** Grants the runtime has yet to confirm, by request. */
const granting = new Map<string, (grant: string | null) => void>()

interface RuntimeMessage {
  readonly type?: string
  readonly stage?: unknown
  readonly requestId?: string
  readonly grant?: string
  readonly value?: unknown
  /** A usage event, as the runtime says it; usageData.ts keeps only what it names. */
  readonly usage?: unknown
  readonly usageAt?: unknown
  /** What the runtime couldn't handle (runtime/crashes.ts); crashReports.ts reads it. */
  readonly crash?: unknown
  /** A screenshot an agent asked for (screenshots.ts). */
  readonly shot?: Shot
  /** A page call from a tool of the runtime's (browser/bridge.ts): whose page, and what is asked of it. */
  readonly call?: unknown
  /** Tasks over and projects removed (settled.ts), whose pages' cookies may go. */
  readonly owners?: unknown
  /** The ports the runtime listens on, which no canvas may reach (ADR-104). */
  readonly ports?: unknown
}

/* Notifications the person may still click: kept, so they aren't collected before then. */
const shown = notificationsShown<Notification>()

/* The Mac held awake while work runs, by the app-suspension blocker: the display may still sleep. */
const awake = keepingAwake({
  hold: () => powerSaveBlocker.start('prevent-app-suspension'),
  release: (id) => powerSaveBlocker.stop(id),
  onBattery: () => powerMonitor.isOnBatteryPower(),
})

/* Updates, in a packaged app only: its windows hear when one is ready to install. */
let updates: Updates | undefined

/* How many things wait, as the runtime last said, for the Dock's count as it is turned on and off. */
let waiting = 0
/* And on each home a window is open on, as it last said (homes/attention.ts): the Dock counts them with this computer's. */
const homesWaiting = new Map<string, number>()
const waitingEverywhere = () => [...homesWaiting.values()].reduce((sum, count) => sum + count, waiting)

/*
 * The app's own preferences: where each starts until the file is read, then
 * as kept. A change waits for that read, so the read can't undo it.
 */
let preferences: AppPreferences = DEFAULT_PREFERENCES
const crashPolicy = crashConsent(() => preferences.crashReports && !doNotTrack(process.env))
const usagePolicy = crashConsent(() => preferences.usageData && !doNotTrack(process.env))
let usageSince = 0

/*
 * Light, dark or as the system is (Settings › Appearance): Electron's nativeTheme is told, and every window's page
 * follows the scheme that gives, and its paper with it (paintPaper). On Linux, where Electron has no word of the
 * desktop's own setting, the Settings portal's is followed while Appearance is as the system is (themeSourceFor).
 */
let linuxScheme: Scheme | undefined
const applyAppearance = () => {
  nativeTheme.themeSource = themeSourceFor(preferences.appearance, process.platform, linuxScheme)
}
if (process.platform === 'linux') {
  const stop = followDesktopScheme((scheme) => {
    linuxScheme = scheme
    applyAppearance()
  })
  // On the process's exit, as the tray's watch: quitting ends in app.exit, which skips will-quit.
  process.once('exit', stop)
}

const preferencesRead = readAppPreferences(locations().profile).then((kept) => {
  preferences = kept
  keepingOn = kept.keepWorkingOnClose
  awake.wants(kept)
  applyAppearance()
  // A count the runtime gave before the file was read is shown again as the person has it.
  if (waitingEverywhere() > 0) app.setBadgeCount(dockCount(waitingEverywhere(), kept))
})

/*
 * Anonymous usage data, once the preferences are read, so an event never
 * goes before the person's switch is known (and the install is read after
 * them, so its first write can't race a damaged file's), and once the app
 * is ready, as its network needs: from a release build, while the switch is
 * on and DO_NOT_TRACK isn't set. Its first events: Althar opened,
 * and an update installed when it opens on another version than last time.
 */
const install = preferencesRead.then(() => installOf(locations().profile, app.getVersion()))
const startedAtLogin = () =>
  app.isPackaged &&
  openedAtLogin(process.platform, process.argv, process.platform === 'darwin' && app.getLoginItemSettings().wasOpenedAtLogin)
const usage = Promise.all([install, ready]).then(([install]) => {
  const sender = usageData({
    ...usageTarget,
    installId: install.id,
    app: { version: app.getVersion(), platform: process.platform, arch: process.arch },
    allowed: usagePolicy.allowed,
    generation: usagePolicy.generation,
    fetch: (url, options) => net.fetch(url, options),
  })
  sender.record({
    name: 'app_opened',
    properties: { launch: startedAtLogin() ? 'login' : 'foreground', install: install.first ? 'new' : 'returning' },
  })
  if (install.updatedFrom !== null) sender.record({ name: 'update_installed', properties: { from: install.updatedFrom } })
  return sender
})
const recordUsage = (said: unknown, at = Date.now()) => {
  if (!usagePolicy.allowed() || at <= usageSince) return
  const generation = usagePolicy.generation()
  void usage.then((sender) => {
    if (usagePolicy.generation() === generation) sender.record(said, at)
  })
}

let lastWindowDay: number | undefined
const windowOpenedForUsage = () => {
  if (!usagePolicy.allowed()) return
  const at = Date.now()
  if (at <= usageSince) return
  const day = Math.floor(at / 86_400_000)
  if (day === lastWindowDay) return
  lastWindowDay = day
  recordUsage({ name: 'app_window_opened' }, at)
}

/* The projects' and repositories' names to hide, all those learned this launch: the runtime holds the store while it runs, so it is asked; without one, main reads it. */
const names = factsAsker('names')
/* What Quit would stop, asked of the runtime as the person quits. */
const works = factsAsker('work')
/* The person's own MCP servers here, and the skills they added from GitHub, asked of the runtime for a window on another home to add there. */
const ownServers = factsAsker('own-servers')
const ownSkills = factsAsker('own-skills')
let namesKnown: HiddenNames = { projects: [], repositories: [] }
const namesNow = async () => {
  let read: Pick<RuntimeFacts, 'projects' | 'repositories'> | null = null
  try {
    read =
      runtime === undefined
        ? storeFacts(locations().profile)
        : factsIn(await Promise.race([names.ask(runtime, null), new Promise((resolve) => setTimeout(() => resolve(null), 2_000))]))
  } catch {
    read = null
  }
  // Added to what was learned, never in its place: a name renamed or removed is hidden still. A store that couldn't be read, or a runtime that couldn't say, adds none.
  namesKnown = namesLearned(namesKnown, read)
  return namesKnown
}

/** What hides the person in a crash report, as Report a problem does: their home, who they are, this computer, and every project's and repository's name learned this launch. */
const maskHere = async () => {
  const known = await namesNow()
  let user: string | undefined
  try {
    user = userInfo().username
  } catch {
    user = undefined
  }
  return masker({
    // The end-to-end tests give a home of their own, as the repositories found do; packaged builds leave this out.
    home: (__ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_CODE_HOME) || homedir(),
    ...(user === undefined ? {} : { user }),
    device: hostname(),
    names: { project: known.projects, repository: known.repositories },
  })
}

/*
 * Crash reports, as usage data: once the preferences and the install are
 * read and the app is ready, from a release build, while their own switch
 * is on and DO_NOT_TRACK isn't set. What fails before then waits for it.
 * Their first: a native crash since the last launch, once each.
 */
const crashes = Promise.all([install, ready]).then(([install]) => {
  const sender = crashReports({
    ...usageTarget,
    installId: install.id,
    app: { version: app.getVersion(), platform: process.platform, arch: process.arch },
    allowed: crashPolicy.allowed,
    generation: crashPolicy.generation,
    fetch: (url, options) => net.fetch(url, options),
    mask: maskHere,
  })
  void newDumps(app.getPath('crashDumps'), locations().profile)
    .then((dumps) => {
      for (const dump of dumps) sender.native(dump)
    })
    .catch(() => undefined)
  return sender
})
/** Reports a crash once the sender is there; reporting never fails into what failed. */
const reportCrash = (report: (sender: CrashReports) => void) => {
  if (!crashPolicy.allowed()) return
  const accepted = crashPolicy.generation()
  void crashes
    .then((sender) => {
      if (crashPolicy.allowed() && crashPolicy.generation() === accepted) report(sender)
    })
    .catch(() => undefined)
}
/** Lets crash reports and usage data on their way go, a few seconds at most. */
const sendersStopped = () =>
  Promise.race([
    Promise.all([usage.then((sender) => sender.stop()), crashes.then((sender) => sender.stop())]),
    new Promise((resolve) => setTimeout(resolve, 4_000)),
  ]).catch(() => undefined)

// Watched, not handled, as the log does (logs.ts): what Electron does with them stays as it was.
process.on('uncaughtExceptionMonitor', (thrown) => reportCrash((sender) => sender.thrown(thrown, 'main', 'uncaught')))
process.on('unhandledRejection', (reason) => reportCrash((sender) => sender.thrown(reason, 'main', 'rejection')))
// The window's own, as it sends them for the log (renderer/shared/windowErrors.ts).
ipcMain.on('althar:window-error', (_event, report: unknown) => reportCrash((sender) => sender.fromWindow(report)))
// A window's page, or a process of Althar's, that crashed or failed; nothing Althar stopped itself, nor anything as it quits.
app.on('render-process-gone', (_event, contents, details) => {
  // A page beside a conversation is the web's, not Althar's: its line under its bar says it stopped.
  if (pages?.has(contents) === true) return
  if (goneBadly(details.reason) && !quitting) reportCrash((sender) => sender.gone('window', details))
})
app.on('child-process-gone', (_event, details) => {
  if (goneBadly(details.reason) && !quitting) reportCrash((sender) => sender.gone(childKind(details), details))
})

/* Althar's own windows, apart from the edge's pages. */
const windows = new Set<BrowserWindow>()
const closingWindows = new WeakSet<BrowserWindow>()
let edge: Edge | undefined

/* The pages beside the conversations (browser/pages.ts), once the app is ready. */
let pages: Pages | undefined
let canvases: Canvases | undefined
/** The ports Althar's runtime listens on, as it says once it is ready: no canvas reaches them (ADR-104). */
const listening = new Set<number>()
/* How the runtime's tools reach them (browser/bridge.ts): the runtime's own process alone. */
let bridge: Bridge | undefined
/** Whether web contents are one of Althar's own windows: only they reach its bridge's calls. */
const mine = (contents: WebContents) => [...windows].some((window) => !window.isDestroyed() && window.webContents === contents)

const homes = startHomeConnections({
  attention: { heard: (homeId, event) => homeNudged(homeId, event), gone: (homeId) => homeGone(homeId) },
  protect: (sealing, value) => protectConnectionCredential(sealing, value, safeStorage, process.platform, portal),
  profile: locations().profile,
  entry: join(here, '../connection/connection.js'),
  mine,
  open: (home, projectId, fresh) => {
    const existing = [...windows].find((window) => {
      if (window.isDestroyed()) return false
      const current = homes.state(window.webContents.id).current
      return home.kind === 'local' ? current.kind === 'local' : current.kind !== 'local' && current.home.id === home.home.id
    })
    if (existing !== undefined) {
      existing.show()
      if (!quiet) existing.focus()
      if (projectId !== undefined) existing.webContents.send('althar:homes-project', projectId)
      if (fresh === true) existing.webContents.send('althar:homes-new-project')
      return
    }
    const opened = openWindow(home)
    // Its preload holds the project, or New project, until the page listens, once the window has drawn its first projects.
    if (projectId !== undefined)
      opened.webContents.once('did-finish-load', () => opened.webContents.send('althar:homes-project', projectId))
    if (fresh === true) opened.webContents.once('did-finish-load', () => opened.webContents.send('althar:homes-new-project'))
  },
  log: (message) => logs.error(message),
  logs,
  usage: recordUsage,
})
const mineLocal = (contents: WebContents) => mine(contents) && homes.state(contents.id).current.kind === 'local'
const welcomeSeen = new Set<string>()
ipcMain.on('althar:welcome-usage', (event, action: unknown, value: unknown, outcome: unknown) => {
  if (!mineLocal(event.sender) || event.senderFrame !== event.sender.mainFrame || !usagePolicy.allowed()) return
  if (
    action === 'project' &&
    (value === 'folder' || value === 'clone' || value === 'new') &&
    (outcome === 'created' || outcome === 'not_created')
  ) {
    recordUsage({ name: 'onboarding_project_attempt', properties: { source: value, outcome } })
  }
  if (action === 'step') {
    const step = WELCOME_STEPS.find((one) => one === value)
    if (step === undefined || welcomeSeen.has(step)) return
    welcomeSeen.add(step)
    recordUsage({ name: 'onboarding_step_seen', properties: { step } })
  }
  if (action === 'completed' && !welcomeSeen.has(action)) {
    welcomeSeen.add(action)
    recordUsage({ name: 'onboarding_completed' })
  }
})
const localWindows = () =>
  new Set([...windows].filter((window) => !window.isDestroyed() && homes.state(window.webContents.id).current.kind === 'local'))
const handleLocal: typeof ipcMain.handle = (channel, listener) =>
  ipcMain.handle(channel, (event, ...args) => {
    if (homes.state(event.sender.id).current.kind !== 'local') throw new Error(localServicesUnavailable)
    return listener(event, ...args)
  })
const showHomes = () => {
  const focused = BrowserWindow.getFocusedWindow()
  const window = focused !== null && mine(focused.webContents) ? focused : bringForward().window
  window.webContents.send('althar:homes-open')
}

/* What the runtime is asked of which tasks and projects are over, by request. */
const settling = new Map<string, (owners: ReadonlyArray<string>) => void>()
const askSettled = (owners: ReadonlyArray<string>) =>
  new Promise<ReadonlyArray<string>>((resolve) => {
    if (runtime === undefined || owners.length === 0) return resolve([])
    const requestId = randomUUID()
    settling.set(requestId, resolve)
    runtime.postMessage({ type: 'settled-among', requestId, owners })
  })
const ownersIn = (said: unknown): ReadonlyArray<string> =>
  Array.isArray(said) ? said.filter((one): one is string => typeof one === 'string') : []

/** Brings Althar's window forward, a window there is or a new one, from wherever the person is. */
const bringForward = () => {
  return raiseWindow(availableWindows(localWindows(), closingWindows), openWindow, () => app.focus({ steal: true }), quiet)
}

/**
 * Brings the window forward on a thread, as a notification or the edge asks. `asked` is a prompt the thread raised itself: the
 * window comes forward, but stays where it was where the thread is an aside, whose prompt shows in place.
 */
const openThread = (threadId: string, asked = false) => {
  const { window, fresh } = bringForward()
  const send = () => window.webContents.send('althar:open', threadId, asked)
  if (fresh || window.webContents.isLoading()) window.webContents.once('did-finish-load', send)
  else send()
}

const computers = computerSessions({
  worker: () => (__ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_TEST_COMPUTER === '1' ? testComputerWorker() : computerWorker(here)),
  available: () =>
    // The tests' stand-in drives no display, so it runs where there is none, as on Linux headless (scripts/display.ts).
    (__ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_TEST_COMPUTER === '1') ||
    process.platform === 'darwin' ||
    process.platform === 'win32' ||
    (process.platform === 'linux' && Boolean(process.env.DISPLAY || process.env.WAYLAND_DISPLAY)),
  canAsk: () => !quitting && localWindows().size > 0,
  // The Linux driver can compose all monitors into one frame. A primary-display grant cannot expose that frame.
  canShareDisplay: () => process.platform !== 'linux' || screen.getAllDisplays().length === 1,
  // macOS lets Althar see and use other apps only once the person switches these on for it.
  ...(process.platform === 'darwin' && !(__ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_TEST_COMPUTER === '1')
    ? {
        grants: () => ({
          screen: systemPreferences.getMediaAccessStatus('screen') === 'granted',
          access: systemPreferences.isTrustedAccessibilityClient(false),
        }),
      }
    : {}),
  desktopInputProblem: (action, frame) => {
    const focused = BrowserWindow.getFocusedWindow()
    const protectedWindows = BrowserWindow.getAllWindows()
      .filter((window) => !window.isDestroyed() && window.isVisible() && !window.isMinimized())
      .map((window) => window.getBounds())
    const inFront = focused !== null && mine(focused.webContents)
    const { bounds, workArea } = screen.getPrimaryDisplay()
    // macOS keeps the menu bar above the work area; elsewhere a top panel there is the system’s too.
    const menuBar = { x: bounds.x, y: bounds.y, width: bounds.width, height: Math.max(0, workArea.y - bounds.y) }
    return displayInputProblem(action, frame, bounds, protectedWindows, inFront, menuBar)
  },
  changed: (state) => {
    for (const window of localWindows()) window.webContents.send('althar:computer-state', state)
    if (state.phase === 'asking') openThread(state.threadId, true)
  },
})
const computerConnection = computerChannel(computers)

/**
 * What the runtime says needs the person: a notification of each kind they
 * want told, unless they are looking at the window, where it shows already;
 * and how many things wait, on the Dock while its count is on. Never for
 * progress. And whether any work runs, to keep the Mac awake by.
 */
const nudged = (event: AttentionEvent) => {
  if (event._tag === 'Working' && typeof event.working === 'boolean') {
    // Nothing restarts into an update while work runs.
    updates?.working(event.working)
    return awake.working(event.working)
  }
  if (event._tag === 'Waiting' && typeof event.count === 'number') {
    waiting = event.count
    edge?.waiting(event.count)
    return void app.setBadgeCount(dockCount(waitingEverywhere(), preferences))
  }
  notify(event, 'local', openThread)
}

/**
 * A notification of what a runtime says needs the person, of a kind they want told: unless they are looking at a window
 * on that runtime's home, where it shows already. Pressed, it opens the thread there.
 */
const notify = (event: AttentionEvent, home: string, open: (threadId: string) => void) => {
  if (event._tag !== 'Nudge' || typeof event.title !== 'string' || typeof event.body !== 'string' || typeof event.threadId !== 'string')
    return
  const focused = BrowserWindow.getFocusedWindow()
  if (!tells(event.kind, preferences) || (focused !== null && homeKeyOf(focused) === home) || !Notification.isSupported()) return
  const { threadId } = event
  const notification = new Notification({ title: event.title, body: event.body, ...soundOf(preferences) })
  notification.on('click', () => {
    shown.drop(threadId, notification)
    open(threadId)
  })
  notification.on('close', () => shown.drop(threadId, notification))
  shown.add(threadId, notification)
  notification.show()
}

/** Which home a window is on: `local`, or the home's identity. */
const homeKeyOf = (window: BrowserWindow) => {
  const { current } = homes.state(window.webContents.id)
  return current.kind === 'local' ? 'local' : current.home.homeId
}

/**
 * What a home a window is open on says needs the person, as this computer's runtime's is told (homes/attention.ts): its
 * notifications, opening the thread in the home's window, and its count on the Dock beside this computer's. Its work
 * runs on the home, so it keeps nothing here awake.
 */
const homeNudged = (homeId: string, event: AttentionEvent) => {
  if (event._tag === 'Waiting' && typeof event.count === 'number') {
    homesWaiting.set(homeId, event.count)
    return void app.setBadgeCount(dockCount(waitingEverywhere(), preferences))
  }
  notify(event, homeId, (threadId) => {
    const window = [...availableWindows(windows, closingWindows)].findLast((one) => homeKeyOf(one) === homeId)
    if (window === undefined) return
    raiseWindow(
      new Set([window]),
      () => window,
      () => app.focus({ steal: true }),
      quiet,
    )
    window.webContents.send('althar:open', threadId, false)
  })
}

/** A home no longer heard: what it said waits isn't known, so the Dock counts it no more. */
const homeGone = (homeId: string) => {
  if (!homesWaiting.delete(homeId)) return
  app.setBadgeCount(dockCount(waitingEverywhere(), preferences))
}

/** Seals a secret for the runtime, or opens one it kept, and answers with the result or why not. */
const seal = (child: UtilityProcess, message: RuntimeMessage) => {
  if (message.requestId === undefined || typeof message.value !== 'string') return
  const { requestId, value } = message
  if (portal)
    return void sealWithPortal(message.type === 'seal', value, safeStorage, process.platform).then((reply) =>
      child.postMessage({ type: 'sealed', requestId, ...reply }),
    )
  // On Linux a keyring may be missing: Electron would fall back to plain text (basic_text), which is no seal at all, so it fails like a missing keychain would.
  const backend = process.platform === 'linux' ? safeStorage.getSelectedStorageBackend() : 'keychain'
  if (!safeStorage.isEncryptionAvailable() || !keyringIsSafe(process.platform, backend)) {
    // Marked: these words are the person's — the window shows them verbatim, and nothing else from here (words.ts).
    return child.postMessage({ type: 'sealed', requestId, error: keyringUnavailable(process.platform), keyring: true })
  }
  try {
    child.postMessage({
      type: 'sealed',
      requestId,
      value:
        message.type === 'seal'
          ? safeStorage.encryptString(value).toString('base64')
          : safeStorage.decryptString(Buffer.from(value, 'base64')),
    })
  } catch (error) {
    child.postMessage({ type: 'sealed', requestId, ...sealFailure(message.type === 'seal' ? 'seal' : 'open', error) })
  }
}

/** Takes a screenshot an agent asked for, offscreen, and answers with it or why not (screenshots.ts). */
const screenshot = (child: UtilityProcess, message: RuntimeMessage) => {
  const { requestId, shot } = message
  if (requestId === undefined || shot === undefined) return
  void takeScreenshot(shot, pageWindow, undefined, (url) => reachesAlthar(url, listening)).then(
    (value) => child.postMessage({ type: 'screenshot-taken', requestId, value }),
    (error: unknown) =>
      child.postMessage({ type: 'screenshot-taken', requestId, error: error instanceof Error ? error.message : String(error) }),
  )
}
/** A call from a tool of the runtime's on the page beside a conversation, answered in words (browser/bridge.ts). */
const pageCall = (child: UtilityProcess, message: RuntimeMessage) => {
  if (bridge?.handle(child, message) === true) return
  if (typeof message.requestId === 'string' && bridge === undefined && message.type === 'page')
    child.postMessage({ type: 'page-done', requestId: message.requestId, error: 'Althar’s pages aren’t ready yet.' })
}
/* The end-to-end tests drive a page as a tool of the runtime's does, through the same bridge. Packaged builds leave this out. */
if (__ALTHAR_TEST_HOOKS__)
  (globalThis as unknown as { drivePage: (owner: string, call: unknown) => Promise<unknown> }).drivePage = (owner, call) =>
    bridge === undefined ? Promise.resolve({ error: 'Althar’s pages aren’t ready yet.' }) : bridge.request(owner, call)
/* The end-to-end tests take one as an agent would, straight from the main process (e2e/screenshots.spec.ts). Packaged builds leave this out. */
if (__ALTHAR_TEST_HOOKS__)
  Object.assign(globalThis, {
    takeScreenshot: (shot: Shot) => takeScreenshot(shot, pageWindow, undefined, (url) => reachesAlthar(url, listening)),
    // A port Althar's runtime listens on, as it says once ready, for a spec without the runtime (e2e/screenshots.spec.ts).
    listenAs: (port: number) => void listening.add(port),
  })

/** Tells the runtime whether the meter is on (`showLoad`), so it reads the computer in the background for its trace only then. */
const meterLoad = (child: UtilityProcess | undefined) => child?.postMessage({ type: 'load', on: preferences.showLoad })

const startRuntime = () => {
  const { profile } = locations()
  startupMark('runtime-start')
  const child = utilityProcess.fork(join(here, '../runtime/runtime.js'), [], {
    serviceName: 'Althar runtime',
    // What it writes goes to runtime.log, and in development on to the terminal too.
    stdio: 'pipe',
    env: {
      ...process.env,
      ALTHAR_PROFILE: profile,
      // Where new tasks' folders go: the default, and the folder the person chose, which the runtime checks as each is made.
      ALTHAR_WORKTREES: taskRoot.fallback,
      ALTHAR_CHOSEN_WORKTREES: taskRoot.chosen ?? '',
      ALTHAR_APP_VERSION: app.getVersion(),
      ALTHAR_LOGS: logs.dir,
      // Where it keeps V8's compiled code between launches, as this process does (compileCache.ts).
      ALTHAR_COMPILE_CACHE: compiledIn(app.getPath('userData')),
      // The runtime says in its log when its thread ran late, and which calls took long (lag.ts): packaged or not, so a
      // slowness a person reports has its evidence in the logs on their computer.
      ALTHAR_LAG_LOG: '1',
      // The Node the agent adapters run on (ADR-033): the packaged app's own, as its binary doesn't run as Node; in dev, Electron's.
      ...(app.isPackaged
        ? { ALTHAR_NODE: join(process.resourcesPath, 'node', 'bin', process.platform === 'win32' ? 'node.exe' : 'node') }
        : {}),
    },
  })
  logs.keepOutput(child)
  const attention = new MessageChannelMain()
  const stopAttention = watchRuntimeAttention(emitterPort(attention.port1), nudged, (reason) => {
    if (runtime === child && !quitting) logs.error('Runtime attention connection failed', { reason })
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
      for (const window of windows) if (!window.isDestroyed()) window.webContents.send('althar:startup-stage', startupStage)
      return
    }
    if (message.type === 'runtime-ready') {
      startupStage = 'screen'
      for (const window of windows) if (!window.isDestroyed()) window.webContents.send('althar:startup-stage', startupStage)
      startupMark('runtime-ready')
      // What pages kept for tasks that were settled while Althar wasn't running goes now, where the person keeps it only that long.
      void ownersOnDisk(partitionsIn(app.getPath('userData')))
        .then((owners) => askSettled(owners.map((owner) => owner.id)))
        .then((settled) => pages?.moment('settled', settled))
        .catch(() => undefined)
      return
    }
    if (message.type === 'listening') {
      for (const port of Array.isArray(message.ports) ? message.ports : []) if (Number.isInteger(port)) listening.add(port as number)
      return
    }
    if (message.type === 'settled') {
      const owners = ownersIn(message.owners)
      for (const owner of owners) computers.stop(owner, 'The task ended.')
      return void pages?.moment('settled', owners).catch(() => undefined)
    }
    if (message.type === 'settled-among') {
      if (message.requestId !== undefined) settling.get(message.requestId)?.(ownersIn(message.value))
      if (message.requestId !== undefined) settling.delete(message.requestId)
      return
    }
    if (message.type === 'seal' || message.type === 'open') return seal(child, message)
    if (message.type === 'screenshot') return screenshot(child, message)
    if (message.type === 'page' || message.type === 'page-cancel') return pageCall(child, message)
    if ((message.type === 'computer' || message.type === 'computer-cancel' || message.type === 'computer-turn-ended') && runtime === child)
      return computerConnection.handle(message, (requestId, done) => {
        if (runtime === child) child.postMessage({ type: 'computer-done', requestId, ...done })
      })
    if (message.type === 'facts') return facts.answer(message)
    if (message.type === 'names') return names.answer(message)
    if (message.type === 'work') return works.answer(message)
    if (message.type === 'own-servers') return ownServers.answer(message)
    if (message.type === 'own-skills') return ownSkills.answer(message)
    if (message.type === 'usage') {
      const at = message.usageAt
      if (typeof at === 'number' && Number.isSafeInteger(at) && at > 0 && at <= Date.now()) recordUsage(message.usage, at)
      return
    }
    if (message.type === 'crash') return reportCrash((sender) => sender.fromRuntime(message.crash))
    if (message.type === 'store-failed' || message.type === 'profile-in-use') {
      storeFailure = storeFailureOf(message)
      // What stopped it goes in main's log too, so a report of it carries it. A profile in use is the person's to put right, not an error.
      if (storeFailure?.stopped === 'held')
        logs.info('Profile is open in another Althar or the command line', { reason: storeFailure.reason })
      else if (storeFailure !== undefined)
        logs.error('Update couldn’t move the store', { stopped: storeFailure.stopped, reason: storeFailure.reason })
      // Althar's own windows: a preview's isn't one.
      for (const window of BrowserWindow.getAllWindows())
        if (mine(window.webContents) && homes.state(window.webContents.id).current.kind === 'local') connect(window)
      return
    }
    if (message.type !== 'folder-allowed' || message.requestId === undefined) return
    granting.get(message.requestId)?.(message.grant ?? null)
    granting.delete(message.requestId)
  })
  child.once('exit', (code) => {
    stopAttention()
    stopWatchingOnline()
    runtime = undefined
    computerConnection.stop('The task runtime stopped.')
    if (quitting) logs.info('Runtime exited', { code })
    else logs.error('Runtime exited', { code })
    // Nothing runs without the runtime; a new one says again.
    awake.working(false)
    facts.gone()
    names.gone()
    works.gone()
    ownServers.gone()
    ownSkills.gone()
    updates?.working(false)
    for (const [requestId, settle] of granting) {
      settle(null)
      granting.delete(requestId)
    }
    for (const [requestId, settle] of settling) {
      settle([])
      settling.delete(requestId)
    }
    // A crash is survivable: reconciliation makes a restart safe, and each window reconnects when it reloads.
    const after = afterExit({ quitting, stopped: storeFailure !== undefined, retrying, restarts, now: Date.now() })
    restarts = after.restarts
    if (after.next === 'stay') return
    if (after.next === 'start') {
      retrying = false
      storeFailure = undefined
      startRuntime()
      for (const window of BrowserWindow.getAllWindows())
        if (mine(window.webContents) && homes.state(window.webContents.id).current.kind === 'local') window.webContents.reload()
      return
    }
    logs.error('Runtime keeps stopping; quitting', { restarts: restarts.length })
    reportCrash((sender) => sender.keepsStopping(restarts.length, code))
    dialog.showErrorBox('Althar stopped', `Althar's runtime keeps stopping (code ${code}). Open Althar again to carry on.`)
    // Its report gets a moment to go.
    void sendersStopped().finally(() => app.quit())
  })
  runtime = child
  // Whether to read the computer for the meter's trace while no window asks, once the preferences are known.
  void preferencesRead.then(() => (runtime === child ? meterLoad(child) : undefined))
  if (firstScreenDrawn) child.postMessage({ type: 'first-screen' })
}

/** Tells the runtime a folder the person chose, and returns the grant the window opens it by. */
const allowFolder = (path: string): Promise<string | null> =>
  new Promise((resolve) => {
    if (runtime === undefined) return resolve(null)
    const requestId = randomUUID()
    granting.set(requestId, resolve)
    runtime.postMessage({ type: 'allow-folder', requestId, path })
  })

/** Gives a window a port to the runtime: once per page load, so a reload gets a fresh connection. */
const connect = (window: BrowserWindow) => {
  if (homes.connect(window)) return
  window.webContents.send('althar:startup-stage', startupStage)
  if (storeFailure !== undefined) return window.webContents.send('althar:store-failed', failureForWindow(storeFailure, homedir()))
  if (runtime === undefined) return
  const { port1, port2 } = new MessageChannelMain()
  runtime.postMessage({ type: 'connect' }, [port1])
  window.webContents.postMessage('althar:port', null, [port2])
  startupMark('port-handed-over', undefined, window.webContents.id)
}

const workerHomePort = async (window: BrowserWindow, signal: AbortSignal) => {
  const id = window.webContents.id
  if (homes.state(id).current.kind !== 'local') return homes.previewPort(id, signal)
  if (runtime === undefined) throw new Error('Start the local home before connecting to the worker.')
  const { port1, port2 } = new MessageChannelMain()
  runtime.postMessage({ type: 'connect' }, [port1])
  return port2
}
const showWorkerPreview = workerPreviews(workerHomePort)
const copyWorkerSnapshot = saveWorkerSnapshot(workerHomePort)
ipcMain.handle('althar:save-worker-snapshot', async (event, value: unknown) => {
  if (!mine(event.sender)) throw new Error('Select the task from the Althar window.')
  const window = BrowserWindow.fromWebContents(event.sender)
  if (window === null) return
  await copyWorkerSnapshot(window, value)
})

/**
 * Shows the icon on the Dock, where there is one: while Althar runs, the Dock
 * shows this rather than the app's own. A missing picture reads as an empty
 * image, which would blank the Dock, so it fails instead.
 */
const showIcon = (icon: AppIcon) => {
  const picture = nativeImage.createFromPath(join(here, '../../resources/icons', `${icon}.png`))
  if (picture.isEmpty()) throw new Error(`Althar has no picture for the icon ${icon}.`)
  app.dock?.setIcon(picture)
}

/** The chosen icon on the Dock at start; where its picture is gone, the default's; where that is too, the app's own. */
const showChosenIcon = async () => {
  const chosen = await readAppIcon(locations().profile)
  for (const icon of [chosen, DEFAULT_APP_ICON]) {
    try {
      return showIcon(icon)
    } catch {
      // The next one.
    }
  }
}

/** Opens a link from the window in the person's browser: web pages only, never a file or another app's scheme. */
const openOutside = (url: string, address = outsideAddress(url)) => {
  if (address !== null) void shell.openExternal(address)
}

/** Althar's picture for the window's icon on Linux, at the size X11 takes: the full-size file would silently overflow the property and leave the window iconless. */
const windowIcon = () => nativeImage.createFromPath(join(here, '../../resources/icons/cobalt.png')).resize({ width: 128, height: 128 })

/** The paper under every window's page, in the scheme's shade: what shows as it resizes, or before the page draws. */
const paintPaper = () => {
  const paper = nativeTheme.shouldUseDarkColors ? PAGE.dark : PAGE.light
  for (const window of windows) if (!window.isDestroyed()) window.setBackgroundColor(paper)
}
nativeTheme.on('updated', paintPaper)

/*
 * The desktop the windows sit on, and how they are dressed for it (desktopChrome.ts, ADR-098): read once the app is ready, handed
 * to each window as it opens so its first frame draws its buttons where they go, and sent to every window as the desktop changes.
 * On Linux every window is frameless with Althar's own bar, but where an X11 window manager can't move a frameless one (desktop.ts):
 * that is decided as the first window opens, from what is known then, since a window's frame can't change once it is open, and
 * every window of a run has the same.
 */
let desktopLook: FollowedChrome | undefined
let framed: boolean | undefined
const chromeNow = (): DesktopChrome | undefined =>
  desktopLook === undefined ? undefined : chromeOf(desktopLook.current(), framed === true)
const accentOffLinux = () => ({
  systemAccent: () => parseHexAccent(systemPreferences.getAccentColor()),
  onSystemAccent: (listener: () => void) => {
    if (process.platform === 'darwin') {
      const id = systemPreferences.subscribeNotification('AppleColorPreferencesChangedNotification', listener)
      return () => systemPreferences.unsubscribeNotification(id)
    }
    systemPreferences.on('accent-color-changed', listener)
    return () => void systemPreferences.off('accent-color-changed', listener)
  },
})
const startDesktopLook = () => {
  desktopLook ??= followDesktopChrome(
    systemSources({
      platform: process.platform,
      env: process.env,
      home: homedir(),
      profile: locations().profile,
      ...(process.platform === 'linux' ? {} : accentOffLinux()),
    }),
  )
  desktopLook.follow(() => {
    const chrome = chromeNow()
    for (const window of windows) if (!window.isDestroyed()) window.webContents.send('althar:chrome', chrome)
  })
  process.once('exit', () => desktopLook?.stop())
  return desktopLook
}

/** Whether the windows of this run have the window manager's frame: decided once, as the first opens. */
const framedNow = () => {
  framed ??= process.platform === 'linux' && desktopLook !== undefined && decideChrome(desktopLook.current().facts).kind === 'frame'
  return framed
}

const chromeArgs = () => {
  const chrome = chromeNow()
  return [
    ...(chrome === undefined ? [] : [CHROME_ARG + JSON.stringify(chrome)]),
    ...(canSetUp() ? [] : [NO_SETUP_ARG]),
    APP_VERSION_ARG + app.getVersion(),
  ]
}

/* The home sessions that serve pictures already: a scheme is handled once in a session. */
const pictureSessions = new Set<string>()

/**
 * A window on a home draws the pictures its threads show by the same address a local one does; its session answers them
 * from a store of that home's own here, fetching what it doesn't hold from the home (homes/pictures.ts).
 */
const servePicturesOf = (window: BrowserWindow, home: WindowHome) => {
  const partition = homePartition(home)
  if (partition === undefined || home.kind === 'local' || pictureSessions.has(partition)) return
  pictureSessions.add(partition)
  const homeId = home.home.homeId
  window.webContents.session.protocol.handle(
    PICTURE_SCHEME,
    servePicture(join(locations().profile, 'home-pictures', homeId), resize, (digest) => homes.readPicture(homeId, digest)),
  )
}

const openWindow = (home: WindowHome = { kind: 'local' }) => {
  const partition = homePartition(home)
  const window = new BrowserWindow({
    width: 1280,
    height: 840,
    minWidth: 880,
    minHeight: 600,
    show: false,
    // Off a Mac the window is frameless, its own strip is the chrome (windowOptions.ts), but where an X11 window manager couldn't
    // move it so (desktop.ts); there the system's frame carries Althar's icon.
    ...windowOptions(process.platform, windowIcon(), nativeTheme.shouldUseDarkColors, framedNow()),
    webPreferences: {
      preload: join(here, '../preload/preload.cjs'),
      ...(partition === undefined ? {} : { partition }),
      // What the desktop says of the window's buttons, for its first frame (desktop.ts); changes come as althar:chrome.
      additionalArguments: chromeArgs(),
      sandbox: true,
      contextIsolation: true,
      nodeIntegration: false,
      // Drawn clear, it would otherwise count as hidden and be slowed down.
      backgroundThrottling: !quiet,
    },
  })
  if (quiet) {
    window.setOpacity(0)
    window.setIgnoreMouseEvents(true)
  }
  windows.add(window)
  homes.register(window, home)
  servePicturesOf(window, home)
  window.on('focus', () => focusedLast(windows, window))
  window.on('close', () => closingWindows.add(window))
  // The window's own buttons say maximize or restore by what the window is (windowOptions.ts).
  window.on('maximize', () => window.webContents.send('althar:maximized', true))
  window.on('unmaximize', () => window.webContents.send('althar:maximized', false))
  window.on('closed', () => {
    windows.delete(window)
    // The pages it showed stay, hidden, for a window opened after to show again.
    pages?.hideIn(window)
    // Off a Mac, closing Althar's last window quits, as it did before the edge kept pages of its own open, unless the person chose to keep working in the background.
    if (windows.size === 0 && process.platform !== 'darwin' && !keepingOn) quitWhenNoneLeft()
  })
  // As its document is parsed, its scripts run and listening for the port (main.tsx), not once its fonts and pictures are in too.
  window.webContents.on('dom-ready', () => connect(window))
  // A document of the window's gone, as it reloads when the runtime restarts, takes with it what said where its pages show: they hide until the new one says.
  window.webContents.on('did-navigate', () => pages?.hideIn(window))
  window.once('ready-to-show', () => (quiet ? window.showInactive() : window.show()))
  window.on('show', windowOpenedForUsage)
  window.on('focus', windowOpenedForUsage)
  // The window shows Althar and nothing else: links open in the browser, and the window never goes anywhere.
  window.webContents.setWindowOpenHandler(({ url, features }) => {
    if (showWorkerPreview(window, url)) return { action: 'deny' }
    const remote = homes.state(window.webContents.id).current.kind !== 'local'
    const allowed = remote ? remoteExternalUrl(url) : url
    // Only a thread's link, which Settings › Browser sends out, may be plain http to the web; every other caller keeps the narrower rule.
    const thread = !remote && features.split(',').includes(THREAD_LINK_FEATURE)
    if (allowed !== null) openOutside(allowed, thread ? threadLinkAddress(allowed) : outsideAddress(allowed))
    return { action: 'deny' }
  })
  window.webContents.on('will-navigate', (event, url) => {
    event.preventDefault()
    const remote = homes.state(window.webContents.id).current.kind !== 'local'
    const allowed = remote ? remoteExternalUrl(url) : url
    if (allowed !== null) openOutside(allowed)
  })
  void window.loadFile(join(here, '../renderer/index.html'))
  return window
}

handleLocal('althar:pick-folder', async (event, purpose: unknown) => {
  const window = BrowserWindow.fromWebContents(event.sender)
  // An account's folder is often hidden, as ~/.codex-work is: those show too.
  const options =
    purpose === 'account'
      ? {
          properties: ['openDirectory' as const, 'showHiddenFiles' as const],
          message: 'Choose the folder the agent keeps this account’s sign-in in',
          defaultPath: homedir(),
        }
      : { properties: ['openDirectory' as const], message: 'Choose a folder in a git repository' }
  const result = window === null ? await dialog.showOpenDialog(options) : await dialog.showOpenDialog(window, options)
  const path = result.canceled ? undefined : result.filePaths[0]
  return path === undefined ? null : allowFolder(path)
})

// Whether the window is maximized, as its own buttons ask.
ipcMain.handle('althar:maximized', (event) => BrowserWindow.fromWebContents(event.sender)?.isMaximized() ?? false)
// A terminal's paste key (Ctrl+V on Windows, Ctrl+Shift+V on Linux): the clipboard pasted where the window's focus is, as the Edit menu's Paste does.
ipcMain.on('althar:paste', (event) => {
  if (mine(event.sender)) event.sender.paste()
})

// The window's own buttons, from its strip: close, minimize, or maximize and back (windowOptions.ts names the chrome).
ipcMain.on('althar:window', (event, action: unknown) => {
  const window = BrowserWindow.fromWebContents(event.sender)
  if (window === null) return
  if (action === 'close') window.close()
  else if (action === 'minimize') window.minimize()
  else if (action === 'toggle-maximize') {
    if (window.isMaximized()) window.unmaximize()
    else window.maximize()
  }
})

// Folders for a new project, several at once: a grant for each, in the order chosen.
handleLocal('althar:pick-folders', async (event) => {
  const window = BrowserWindow.fromWebContents(event.sender)
  const options = { properties: ['openDirectory' as const, 'multiSelections' as const], message: 'Choose the project’s folders' }
  const result = window === null ? await dialog.showOpenDialog(options) : await dialog.showOpenDialog(window, options)
  if (result.canceled) return []
  const grants = await Promise.all(result.filePaths.map(allowFolder))
  return grants.filter((grant) => grant !== null)
})

// Where a new project's new repository goes: the folder it is made in, named after the project, and a grant for that folder.
handleLocal('althar:pick-place', async (event, name: unknown) => {
  const window = BrowserWindow.fromWebContents(event.sender)
  const options = {
    properties: ['openDirectory' as const, 'createDirectory' as const],
    title: 'Choose where to make the repository',
    message: typeof name === 'string' && name !== '' ? `Choose the folder ${name} goes in` : 'Choose the folder the repository goes in',
    buttonLabel: 'Make it here',
    defaultPath: homedir(),
  }
  const result = window === null ? await dialog.showOpenDialog(options) : await dialog.showOpenDialog(window, options)
  const path = result.canceled ? undefined : result.filePaths[0]
  return path === undefined ? null : allowFolder(path)
})

// A folder dropped on the window, by the path the preload read from the drop: only a folder on disk gets a grant.
handleLocal('althar:grant-dropped', async (_event, path: unknown) => {
  if (typeof path !== 'string' || path === '') return null
  const found = await stat(path).catch(() => undefined)
  return found?.isDirectory() === true ? allowFolder(path) : null
})

// A file or folder added to a message, by the path the preload read from the drop or the picker: measured, and granted where a message may carry it.
handleLocal('althar:attach', async (_event, path: unknown) => {
  if (typeof path !== 'string' || path === '') return null
  return attachedOf(path, allowFolder)
})

// The files copied in the file manager and pasted into a message, as the clipboard names them: each as one dropped.
handleLocal('althar:attach-pasted', async () => {
  const paths = await clipboardPaths(async (format, raw) => {
    const type = raw ? rawFormat(format) : format
    for (const item of await clipboard.read()) {
      if (!item.types.includes(type)) continue
      const got = await item.getType(type)
      if (got instanceof Blob) return Buffer.from(await got.arrayBuffer())
    }
    return null
  }, process.platform)
  return Promise.all(paths.map((path) => pastedOf(path, allowFolder)))
})

/* The repositories the first screen and a new project offer, by the id the window has for each: only these are granted by id. */
const foundHere = foundIds()

// The repositories where people keep code on this computer, for the first screen and a new project: each by an id, never by its path.
handleLocal('althar:find-repositories', async () => {
  // The end-to-end tests give a home of their own, so what the tester keeps isn't offered.
  const home = process.env.ALTHAR_CODE_HOME || homedir()
  const found = await findRepositories(placesFor(home, process.platform))
  return forWindow(found, home, foundHere.idOf)
})

// Where the person lets Althar into a folder the system keeps closed, as macOS keeps Documents and Desktop: false off a Mac, where there's no such place.
ipcMain.handle('althar:open-folder-access', async () => {
  if (process.platform !== 'darwin') return false
  await shell.openExternal('x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders').catch(() => undefined)
  return true
})

// Where a clone for a new project goes, as the person knows the place, and a grant for it; null where there is nowhere usual, and the person is asked.
ipcMain.handle('althar:clone-place', async () => {
  const home = process.env.ALTHAR_CODE_HOME || homedir()
  const places = placesFor(home, process.platform)
  const path = await clonePlaceFor(await findRepositories(places), places)
  const grant = path === null ? null : await allowFolder(path)
  // The place is read with its links followed, as the home may not be (a Mac's /var is /private/var): each is shown from ~.
  const real = await realpath(home).catch(() => home)
  return path === null || grant === null ? null : { grant, where: shownAt(path, path.startsWith(real) ? real : home) }
})

// Another place for it, chosen by the person: as above, or null where they cancel.
ipcMain.handle('althar:pick-clone-place', async (event) => {
  const window = BrowserWindow.fromWebContents(event.sender)
  const home = process.env.ALTHAR_CODE_HOME || homedir()
  const options = {
    properties: ['openDirectory' as const, 'createDirectory' as const],
    title: 'Choose where to clone it',
    message: 'Choose the folder the repository is cloned into',
    buttonLabel: 'Clone here',
    defaultPath: home,
  }
  const result = window === null ? await dialog.showOpenDialog(options) : await dialog.showOpenDialog(window, options)
  const path = result.canceled ? undefined : result.filePaths[0]
  const grant = path === undefined ? null : await allowFolder(path)
  return path === undefined || grant === null ? null : { grant, where: shownAt(path, home) }
})

// A grant for one of them, once the person ticks or adds it: one main found, still where it was found, and nothing else.
handleLocal('althar:grant-found', async (_event, id: unknown) => {
  const repository = typeof id === 'string' ? foundHere.found(id) : undefined
  const path = repository === undefined ? null : await stillFound(repository)
  return path === null ? null : allowFolder(path)
})

// The person closed whatever had the profile open and asks Althar to try it again: the runtime that found it held stops, and a new one starts.
handleLocal('althar:try-again', () => {
  if (storeFailure?.stopped !== 'held' || retrying) return
  retrying = true
  runtime?.postMessage({ type: 'shutdown' })
})

// Shows the copy of the store from before an update that couldn't move it, in the system's file manager.
handleLocal('althar:show-backup', () => {
  const backup = storeFailure?.backup
  if (typeof backup === 'string') shell.showItemInFolder(backup)
})

// About › Storage (DEV-147): where Althar keeps its data, and the system's file manager opened on one. How big each is, the runtime measures. The window names a place by id, never by path.
const storagePlaces = () => ({ profile: locations().profile, logs: logs.dir, worktrees: taskRoot.root() })
ipcMain.handle('althar:storage-places', () => storagePlaces())
ipcMain.handle('althar:storage-show', async (_event, place: unknown) => {
  if (!isPlace(place)) throw new Error(`Althar keeps nothing in ${String(place)}.`)
  await showPlace(storagePlaces(), place, (path) => shell.openPath(path))
})

/*
 * Where new tasks' folders go (DEV-145): the state as it is now, read each time the window asks (as Settings opens and the window
 * comes back to the front), so a drive taken out or put back shows. Reading changes nothing: the runtime checks the chosen folder
 * itself as it makes each task's folder, and is told only when the person chooses another. Folders already made stay where they are.
 */
const stateNow = async (): Promise<TaskFolders> => {
  await preferencesRead
  return stateOf({
    chosen: taskRoot.chosen,
    env: envTaskFolders,
    fallback: taskRoot.fallback,
    earlier: preferences.taskFoldersEarlier,
    sandboxed,
    home: homedir(),
    platform: process.platform,
  })
}

/* One change of place at a time, in the order asked: each kept, then told to the runtime, before the next begins. A read waits for
 * the changes asked before it, so it never answers with a place already left. */
let changing: Promise<unknown> = Promise.resolve()
const taskFolders = () => changing.then(stateNow)

/** Keeps the person's choice, null for the default, with the place left among the earlier ones; then the state as it now stands. */
const keepTaskFolders = (chosen: string | null) => {
  const kept = changing.then(async () => {
    await preferencesRead
    const earlier = earlierWith(preferences.taskFoldersEarlier, taskRoot.root(), chosen ?? taskRoot.fallback)
    const keptEarlier = await writeAppPreference(locations().profile, 'taskFoldersEarlier', earlier)
    const keptChosen = await writeAppPreference(locations().profile, 'taskFolders', chosen)
    preferences = { ...preferences, taskFolders: keptChosen, taskFoldersEarlier: keptEarlier }
    taskRoot.choose(keptChosen)
    runtime?.postMessage({ type: 'task-root', chosen: keptChosen })
    logs.info('Task folders chosen', { chosen: keptChosen })
    return stateNow()
  })
  changing = kept.catch(() => undefined)
  return kept
}

ipcMain.handle('althar:task-folders', () => taskFolders())

// Another folder, from the system's picker: checked, made with Althar's mark, kept. A refusal says why in a line; a cancel is null.
handleLocal('althar:choose-task-folders', async (event) => {
  if (envTaskFolders !== undefined || sandboxed) return { refused: 'Where task folders go is set outside Althar here.' }
  const window = BrowserWindow.fromWebContents(event.sender)
  const options = {
    properties: ['openDirectory' as const, 'createDirectory' as const],
    title: 'Choose where task folders go',
    message: 'Althar makes a folder named Althar in the one you choose.',
    buttonLabel: 'Choose',
    defaultPath: dirname(taskRoot.root()),
  }
  const result = window === null ? await dialog.showOpenDialog(options) : await dialog.showOpenDialog(window, options)
  const picked = result.canceled ? undefined : result.filePaths[0]
  if (picked === undefined) return null
  await preferencesRead
  const known = [
    taskRoot.fallback,
    taskRoot.root(),
    ...preferences.taskFoldersEarlier,
    ...(preferences.taskFolders === null ? [] : [preferences.taskFolders]),
  ]
  const checked = await checkPick(picked, { home: homedir(), profile: locations().profile, known, platform: process.platform })
  if ('refused' in checked) return checked
  await makeFolder(checked.folder)
  return keepTaskFolders(checked.folder)
})

// Back to where the platform keeps them.
ipcMain.handle('althar:default-task-folders', () => keepTaskFolders(null))

// Opens the folder in the system's file manager; fails with what the system said, as where a drive isn't connected.
ipcMain.handle('althar:show-task-folders', async () => {
  const { folder } = await taskFolders()
  const failed = await shell.openPath(folder)
  if (failed !== '') throw new Error(failed)
})

// The icon the person chose, or null where there is no Dock to show one; and a new one, shown on the Dock, then kept. Anything else fails, and the window says so.
ipcMain.handle('althar:app-icon', () => (app.dock === undefined ? null : readAppIcon(locations().profile)))
ipcMain.handle('althar:set-app-icon', async (_event, icon: unknown) => {
  if (!isAppIcon(icon)) throw new Error(`Althar has no icon ${String(icon)}.`)
  showIcon(icon)
  await writeAppIcon(locations().profile, icon)
})

/*
 * Althar opening at login, in the background, as the person's switch says (loginItem.ts): told to the system as it
 * changes, only from a packaged app, since a development build would open Electron itself at every login.
 */
const startAtLogin = (on: boolean) => {
  if (app.isPackaged && opensAtLogin(process.platform)) app.setLoginItemSettings(loginItemOf(on, process.platform))
}

// The app's own preferences, as kept; and a change to one, kept, then acted on at once. Anything a key can't hold fails, and the window says so.
// Homes are still experimental: said once for the profile, claimed here so windows asking together never both say it.
const claimHomesExperimental = claimOnce(
  async () => {
    await preferencesRead
    return preferences.homesExperimentalSaid
  },
  async () => {
    const kept = await writeAppPreference(locations().profile, 'homesExperimentalSaid', true)
    preferences = { ...preferences, homesExperimentalSaid: kept }
  },
)
ipcMain.handle('althar:claim-homes-experimental', () => claimHomesExperimental())
ipcMain.handle('althar:preferences', async () => {
  await preferencesRead
  return preferences
})
ipcMain.handle('althar:set-preference', async (_event, key: unknown, value: unknown) => {
  if (!isPreferenceKey(key)) throw new Error(`Althar has no preference ${String(key)}.`)
  if (OWN_CONTROL.includes(key)) throw new Error(`Althar changes ${key} only from its own control.`)
  // Pause reporting before any asynchronous work, including the preference's disk write.
  const changingUsage = key === 'usageData' && typeof value === 'boolean'
  const finish = changingUsage
    ? usagePolicy.changing()
    : key === 'crashReports' && typeof value === 'boolean'
      ? crashPolicy.changing()
      : undefined
  try {
    await preferencesRead
    // Merged into the preferences as they stand once it is kept, so changes made together each stay.
    const kept = await writeAppPreference(locations().profile, key, value)
    preferences = { ...preferences, [key]: kept }
  } finally {
    if (changingUsage) usageSince = Date.now()
    finish?.()
  }
  if (key === 'openAtLogin') startAtLogin(preferences.openAtLogin)
  if (key === 'keepWorkingOnClose') keepingOn = preferences.keepWorkingOnClose
  awake.wants(preferences)
  if (key === 'appearance') applyAppearance()
  if (key === 'showLoad') meterLoad(runtime)
  app.setBadgeCount(dockCount(waitingEverywhere(), preferences))
  return preferences
})

// An editor's icon, as Finder draws it, by its id; null for one not found. Only editors Althar knows are drawn.
handleLocal('althar:editor-picture', async (_event, id: unknown) => {
  const path = typeof id === 'string' ? bundleOf(id) : null
  if (path === null) return null
  const picture = await nativeImage
    .createThumbnailFromPath(path, { width: 128, height: 128 })
    .catch(() => app.getFileIcon(path, { size: 'normal' }))
  return picture.isEmpty() ? null : picture.toDataURL()
})

// The Mac's alert sounds a notification can play, and one played once, as Settings offers them.
ipcMain.handle('althar:sounds', () => alertSounds())
ipcMain.handle('althar:play-sound', (_event, name: unknown) => playSound(name, undefined, () => shell.beep()))

/*
 * This computer's own MCP servers, and the skills the person added here from GitHub, for a window on another computer's
 * home, which offers to add those it hasn't there; only to Althar's own windows on a home. A server reaches the window
 * by its name and the variables it reads, never what its settings write out: main adds it to the home itself, once the
 * person says so in a dialog of the system's (homes/servers.ts). A skill is public, by where it came from and its commit.
 */
const homeOf = (event: IpcMainInvokeEvent) => {
  if (!mine(event.sender)) return null
  const { current } = homes.state(event.sender.id)
  return current.kind === 'local' ? null : current.home
}
const ownServersHere = async (): Promise<ReadonlyArray<NewServer>> => {
  const value = await ownServers.ask(runtime, null)
  return Schema.decodeUnknownOption(Schema.Array(NewServer))(value).pipe(Option.getOrElse((): ReadonlyArray<NewServer> => []))
}
ipcMain.handle('althar:homes-this-computer-servers', async (event) => (homeOf(event) === null ? [] : shownOf(await ownServersHere())))
ipcMain.handle('althar:homes-this-computer-skills', async (event) => {
  if (homeOf(event) === null) return []
  const value = await ownSkills.ask(runtime, null)
  return Array.isArray(value) ? value : []
})
ipcMain.handle('althar:homes-add-this-computer-servers', async (event, names: unknown, agents: unknown) => {
  const home = homeOf(event)
  const window = BrowserWindow.fromWebContents(event.sender)
  if (home === null || window === null || !Array.isArray(names) || !Array.isArray(agents)) return { failed: [] }
  const chosen = (await ownServersHere()).filter((server) => names.includes(server.name))
  const to = agents.filter((agent): agent is SyncedAgent => agent === 'claude' || agent === 'codex' || agent === 'opencode')
  if (chosen.length === 0 || to.length === 0) return { failed: [] }
  const words = askText(
    chosen.map((server) => server.name),
    home.name,
  )
  const { response } = await dialog.showMessageBox(window, {
    type: 'question',
    message: words.message,
    detail: words.detail,
    buttons: [words.add, words.cancel],
    defaultId: 0,
    cancelId: 1,
  })
  if (response !== 0) return { cancelled: true, failed: [] }
  return { failed: await homes.addServers(event.sender.id, chosen, to) }
})

// A token on the clipboard, while connecting a service waits for one; anything else stays on the clipboard alone. Only this
// computer's own windows read it: a window on a home draws what the home sends, and the person pastes there.
handleLocal('althar:clipboard-token', async () => tokenIn(await clipboard.readText()))

// An update ready to install, as a window shows it (null where the app doesn't update, as in development); and restarting into it, at the person's word, only while no work runs.
ipcMain.handle('althar:update', () => updates?.glance() ?? null)
ipcMain.handle('althar:update-restart', () => updates?.restart() ?? false)
// About's Check for updates: the app menu's check, whose dialog says what it found.
ipcMain.handle('althar:update-check', async () => {
  if (updates !== undefined) await checkNow(updates)
})

// Where Althar shows while the person is in another app, and what this computer has room for: a notch to choose the island by, a tray.
ipcMain.handle('althar:edge', () => edge?.state() ?? null)
ipcMain.handle('althar:set-edge', async (_event, place: unknown) => {
  if (!isEdgePlace(place)) throw new Error(`Althar can't show at ${String(place)}.`)
  await edge?.choose(place)
})
// From an edge page: where the island draws, how tall the menu bar's sheet is, and what to open in the window.
ipcMain.on('althar:edge-drawn', (event, rect: unknown) => {
  const window = BrowserWindow.fromWebContents(event.sender)
  if (window === null || typeof rect !== 'object' || rect === null) return
  const { x, y, width, height } = rect as Record<string, unknown>
  if ([x, y, width, height].every((n) => typeof n === 'number' && Number.isFinite(n)))
    edge?.drawn(window, { x: x as number, y: y as number, width: width as number, height: height as number })
})
ipcMain.on('althar:edge-size', (event, height: unknown) => {
  const window = BrowserWindow.fromWebContents(event.sender)
  if (window !== null && typeof height === 'number') edge?.sized(window, height)
})
ipcMain.on('althar:edge-open', (_event, threadId: unknown) => {
  openFromEdge(
    () => {
      if (typeof threadId === 'string' && threadId !== '') openThread(threadId)
      else bringForward()
    },
    () => edge?.settle(),
  )
})

void ready.then(() => {
  // Quiet, Althar is never the active app and has no place on the Dock or in the app switcher.
  if (quiet) app.setActivationPolicy?.('accessory')
  // The window asks for nothing but dictation's microphone and the clipboard token it requests while connecting; its notifications come from main.
  dictation = startDictation({
    script: join(here, '../speech/speech.js'),
    models: () => join(locations().profile, 'speech'),
    mine,
    fakeModel: fakeSpeech,
    fakeMicrophone,
  })
  // The pictures agents handed back, from the artifact store the runtime keeps in the profile, by digest.
  protocol.handle(PICTURE_SCHEME, servePicture(join(locations().profile, 'artifacts'), resize))
  // The pages beside the conversations, each in its own session (ADR-100); what a quit cut short of clearing goes first.
  const overlay = readFileSync(join(here, '../overlay/overlay.js'), 'utf8')
  pages = startPages({
    overlay: () => overlay,
    keep: () => preferences.browserCookies,
    partitions: partitionsIn(app.getPath('userData')),
    // A page's own address goes out as it is, plain http: on another host too, where a link from the window's own page wouldn't.
    outside: (address) => {
      const out = outsideOf(address)
      if (out !== null) void shell.openExternal(out)
    },
    tell: (state) => {
      for (const window of localWindows()) if (!window.isDestroyed()) window.webContents.send('althar:page', state)
    },
    pressed: (owner, key) => {
      for (const window of localWindows()) if (!window.isDestroyed()) window.webContents.send('althar:page-key', owner, key)
    },
    closed: (owner) => {
      for (const window of localWindows()) if (!window.isDestroyed()) window.webContents.send('althar:page-closed', owner)
    },
    chrome: process.versions.chrome,
    agent: browserAgent(app.userAgentFallback),
    // A page a lead opened, or woke, with no window showing it: the windows place it beside its conversation.
    opened: (owner) => {
      for (const window of localWindows()) if (!window.isDestroyed()) window.webContents.send('althar:page-opened', owner)
    },
    windows: () => [...windows].filter((window) => !window.isDestroyed()).length,
    quitting: () => quitting,
  })
  handlePages(pages, mineLocal)
  handleComputerWindow(computers, mineLocal)
  powerMonitor.on('lock-screen', () => computerConnection.stop('The screen locked.'))
  powerMonitor.on('suspend', () => computerConnection.stop('The computer went to sleep.'))
  powerMonitor.on('user-did-resign-active', () => computerConnection.stop('The graphical session changed.'))
  screen.on('display-added', () => computerConnection.stop('The screen layout changed.'))
  screen.on('display-removed', () => computerConnection.stop('The screen layout changed.'))
  screen.on('display-metrics-changed', () => computerConnection.stop('The screen layout changed.'))
  globalShortcut.register('CommandOrControl+Shift+Escape', () => computerConnection.stop('Computer access stopped by you.'))
  // The canvases beside the conversations, each in its project's canvas partition (ADR-104).
  // The ground a canvas of boards is drawn on, read once it is first wanted.
  let groundScript: string | null = null
  let chipScript: string | null = null
  const artifacts = join(locations().profile, 'artifacts')
  canvases = startCanvases({
    root: artifacts,
    tokens: () => canvasTokens(),
    ground: () => (groundScript ??= readFileSync(join(here, '../overlay/ground.js'), 'utf8')),
    chip: () => (chipScript ??= readFileSync(join(here, '../overlay/chip.js'), 'utf8')),
    stills: join(locations().profile, 'canvas-stills'),
    tell: (window, key, news) => {
      if (!window.isDestroyed()) window.webContents.send('althar:canvas-ground', key, news)
    },
    listening: () => listening,
    outside: (address) => {
      const out = outsideOf(address)
      if (out !== null) void shell.openExternal(out)
    },
    // Drawn with the views' own sessions, once they're made.
    download: (window, request) =>
      canvases === undefined
        ? Promise.resolve({ kind: 'failed', why: 'Couldn’t download this board.' })
        : downloadBoard(artifacts, canvases)(window, request),
  })
  handleCanvases(canvases, mineLocal, downloadCanvas(artifacts, canvases))
  bridge = bridgeOf({
    pages,
    isRuntime: (from) => from !== undefined && from === runtime,
    reply: (to, requestId, done) => {
      try {
        ;(to as UtilityProcess).postMessage({ type: 'page-done', requestId, ...done })
      } catch {
        // The runtime went with the question: nothing is left to hear the answer.
      }
    },
  })
  void preferencesRead.then(() => pages?.moment('started')).catch(() => undefined)
  void showChosenIcon()
  // Plugged in or on battery changes whether the Mac is held awake.
  powerMonitor.on('on-battery', awake.powerChanged)
  powerMonitor.on('on-ac', awake.powerChanged)
  // Linux may not say when the power source changes, so there it is looked at again each minute too.
  if (process.platform === 'linux') setInterval(awake.powerChanged, 60_000).unref()
  if (!noRuntime) startRuntime()
  // A packaged app looks for updates, and tells every window as one is ready.
  // electron-updater supports the Mac's zip, Windows' NSIS installer and the Linux AppImage; deb/rpm use their package managers.
  if (
    app.isPackaged &&
    (process.platform === 'darwin' || process.platform === 'win32' || (process.platform === 'linux' && process.env.APPIMAGE !== undefined))
  )
    updates = startUpdates(
      (glance: UpdateGlance) => {
        for (const window of BrowserWindow.getAllWindows()) if (!window.isDestroyed()) window.webContents.send('althar:update', glance)
      },
      backgroundReady,
      startupMark,
    )
  // macOS keeps its system menu with the updater command, and Help → Report a Problem…, which opens the dialog in Althar's window, brought forward (report/reports.ts).
  // Elsewhere the hidden app menu keeps zoom, full screen, quit and dev tools' accelerators; Report a problem is at the quick settings' foot and in Settings' About there.
  if (process.platform === 'darwin') {
    const checking = updates
    setAppMenu({
      name: app.name,
      ...(checking === undefined ? {} : { checkForUpdates: () => void checkNow(checking) }),
      report: () => bringForward().window.webContents.send('althar:report'),
      homes: showHomes,
    })
  } else {
    const menu = appMenu(process.platform, !app.isPackaged, showHomes)
    if (menu !== null) Menu.setApplicationMenu(Menu.buildFromTemplate(menu))
  }
  // Opened at login, it starts in the background, with no window: the runtime and its automations run, and a window opens as the person asks.
  const background = startedAtLogin()
  if (background) {
    firstScreenDrawn = true
    releaseBackground()
    runtime?.postMessage({ type: 'first-screen' })
  }
  // Once the preferences are read, so the first window opens in the scheme the person chose, never the other one first;
  // on Linux, matching the desktop, in the scheme it said last time, or once it has said it (a moment at most) on a first
  // launch, since Electron can't tell it. And where the desktop said its window buttons go, last time or now, so they don't
  // move as the window opens. What the desktop says after that, the windows follow.
  const look = startDesktopLook()
  void preferencesRead
    .catch(() => undefined)
    .then(() =>
      Promise.all([
        process.platform === 'linux' && preferences.appearance === 'system'
          ? openingScheme(followDesktopScheme, FIRST_SCHEME_WAIT, keptSchemeIn(locations().profile)).then((scheme) => {
              // What was kept, until the desktop says now.
              if (linuxScheme !== undefined || scheme === undefined) return
              linuxScheme = scheme
              applyAppearance()
            })
          : undefined,
        look.first(FIRST_CHROME_WAIT),
      ]),
    )
    .then(() => {
      if (!background && windows.size === 0) openWindow()
    })
  startReports({
    profile: () => locations().profile,
    // The install's one id, the one usage data keeps (usageData.ts), whether or not its switch is on.
    installId: () => install.then((kept) => kept.id),
    logs: logs.dir,
    askRuntime: (threadId) => facts.ask(runtime, threadId),
    mine: mineLocal,
    address: process.env.ALTHAR_REPORT_URL ?? __ALTHAR_REPORT_URL__,
    email: process.env.ALTHAR_REPORT_EMAIL ?? __ALTHAR_REPORT_EMAIL__,
    sent: () => recordUsage({ name: 'problem_reported' }),
  })
  edge = startEdge({
    profile: () => locations().profile,
    connect,
    open: () => void bringForward(),
    quit: () => app.quit(),
    preload: join(here, '../preload/preload.cjs'),
    page: join(here, '../renderer/edge.html'),
    pictures: join(here, '../../resources/tray'),
    quiet,
    headless: process.platform === 'linux' && app.commandLine.getSwitchValue('ozone-platform') === 'headless',
  })
  // The edge is for while the person is in another app: it steps aside while one of Althar's windows has focus, on any screen.
  // Moving between Althar's windows blurs one before the other has focus, so it settles first.
  let focusing: ReturnType<typeof setTimeout> | undefined
  const focusChanged = () => {
    clearTimeout(focusing)
    focusing = setTimeout(() => {
      const focused = BrowserWindow.getFocusedWindow()
      edge?.front(focused !== null && windows.has(focused))
    }, FOCUS_SETTLE)
  }
  app.on('browser-window-focus', focusChanged)
  app.on('browser-window-blur', focusChanged)
  focusChanged()
  app.on('activate', () => {
    if (availableWindows(windows, closingWindows).size === 0) openWindow()
  })
})

// A second launch of Althar on this profile: the first one comes forward.
app.on('second-instance', () => void ready.then(bringForward))

// Closing the last window isn't quitting on macOS: the runtime and its work carry on.
app.on('window-all-closed', () => {
  computerConnection.stop('The Althar window closed.')
  // With no window left to draw, macOS still carries on with its background work.
  firstScreenDrawn = true
  releaseBackground()
  runtime?.postMessage({ type: 'first-screen' })
  if (process.platform !== 'darwin' && !keepingOn) quitWhenNoneLeft()
})

/*
 * Quitting with work under way says what it will stop and asks (DEV-118): the
 * runtime counts the leads and reviews in a turn, the runs going, what
 * agents left running and the terminals running something, and the window asks the person to quit, to keep it all
 * working in the background (where the edge keeps Althar in reach), or to
 * carry on. A Quit asked again while the question is open is their yes. With
 * nothing at work it quits as it always did.
 */
const NOT_COUNTED: Work = { leads: 0, reviews: 0, runs: 0, left: 0, terminals: 0 }
const QUIT_ASK_WAIT = 4_000
/** A spec of Quit's own makes the runtime give no answer (ALTHAR_QUIT_UNANSWERED=1), which waiting out the time would only make slow. */
const quitUnanswered = __ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_QUIT_UNANSWERED === '1'

/** The runtime's answer, or nothing for it, if it doesn't give one in time. */
const askRuntimeWork = () =>
  quitUnanswered
    ? Promise.resolve(null)
    : Promise.race([works.ask(runtime, null), new Promise<null>((resolve) => setTimeout(() => resolve(null), QUIT_ASK_WAIT))])

/**
 * The last window closing quits off a Mac, and so does the last of the app's
 * windows when no edge page is left: two requests for one quit, which is not
 * the person saying yes to the question the first one asks.
 */
function quitWhenNoneLeft() {
  if (quitAsking === undefined) app.quit()
}

/** Asks in the window, and waits for the answer: the window closing is a Cancel. */
const askInWindow = (question: QuitQuestion, settle: Promise<QuitAnswer>) => {
  const { window, fresh } = bringForward()
  const send = () => window.webContents.send('althar:quit-ask', question)
  if (fresh || window.webContents.isLoading()) window.webContents.once('did-finish-load', send)
  else send()
  return new Promise<QuitAnswer>((resolve) => {
    const gone = () => resolve('cancel')
    window.once('closed', gone)
    ipcMain.once('althar:quit-answer', (_event, answer: unknown) => resolve(isQuitAnswer(answer) ? answer : 'cancel'))
    void settle.then((answer) => {
      window.removeListener('closed', gone)
      resolve(answer)
    })
  }).finally(() => {
    ipcMain.removeAllListeners('althar:quit-answer')
    if (!window.isDestroyed()) window.webContents.send('althar:quit-ask', null)
  })
}

const askToQuit = async () => {
  if (quitAsking !== undefined) return quitAsking.settle('quit')
  let settle: (answer: QuitAnswer) => void = () => undefined
  let early: QuitAnswer | undefined
  const asked = new Promise<QuitAnswer>((resolve) => {
    settle = (answer) => {
      early ??= answer
      resolve(answer)
    }
  })
  quitAsking = { settle }
  try {
    const work = workIn(await askRuntimeWork())
    // A runtime that is gone has nothing at work; one that doesn't answer may have, so the question is asked without counts.
    const unknown = work === null && runtime !== undefined
    let answer: QuitAnswer
    if (early !== undefined) answer = early
    else if (!unknown && (work === null || idle(work))) answer = 'quit'
    else {
      const place = await edge?.state()
      const background = place !== undefined && (place.place === 'island' || place.tray)
      answer = await askInWindow({ work: work ?? NOT_COUNTED, background, update: updates?.glance().ready ?? null }, asked)
    }
    if (answer === 'quit') {
      preferences = { ...preferences, keepWorkingOnClose: false }
      await writeAppPreference(locations().profile, 'keepWorkingOnClose', false).catch((error: unknown) =>
        logs.error('Could not remember the close choice', { error: String(error) }),
      )
      quitConfirmed = true
      app.quit()
    } else if (answer === 'background') {
      keepingOn = true
      preferences = { ...preferences, keepWorkingOnClose: true }
      for (const window of windows) window.close()
      await writeAppPreference(locations().profile, 'keepWorkingOnClose', true).catch((error: unknown) =>
        logs.error('Could not remember the close choice', { error: String(error) }),
      )
    } else if (windows.size === 0 && process.platform !== 'darwin') {
      // The window that asked was closed, which is a Cancel; with no edge page either, Althar would be left with nothing to see.
      bringForward()
    }
  } finally {
    quitAsking = undefined
  }
}

// Quitting asks the runtime to stop every session and record it, then waits for it, within a limit.
app.on('before-quit', (event) => {
  if (quitting) return
  if (runtime === undefined) {
    event.preventDefault()
    quitting = true
    void Promise.all([homes.stopAll(), sendersStopped()]).finally(() => app.exit(0))
    return
  }
  if (!quitConfirmed && !quitWithoutAsking) {
    event.preventDefault()
    void askToQuit()
    return
  }
  event.preventDefault()
  quitting = true
  computerConnection.stop('Althar is quitting.')
  dictation?.stop()
  // Pages whose cookies are kept only until Althar quits clear them as it goes, a few seconds at most.
  const cleared = Promise.race([pages?.moment('quit'), new Promise((resolve) => setTimeout(resolve, 4_000))]).catch(() => undefined)
  const remoteStopped = homes.stopAll()
  const child = runtime
  const timer = setTimeout(() => {
    child.kill()
    app.exit(0)
  }, SHUTDOWN_GRACE)
  child.once('exit', () => {
    clearTimeout(timer)
    // Usage data and crash reports on their way get a moment to go.
    void Promise.all([sendersStopped(), cleared, remoteStopped]).finally(() => app.exit(0))
  })
  child.postMessage({ type: 'shutdown' })
})
