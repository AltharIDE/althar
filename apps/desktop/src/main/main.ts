import { windowFolderOf } from './windowFolder'
import { readFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { join } from 'node:path'

import { locations as locationsOf } from './locations'
import { startHomeConnections } from './homes/main'

import { FIRST_CHROME_WAIT } from './desktopChrome'
import { keepingAwake } from './awake'
import { openFromEdge } from './bringForward'
import { startDictation } from './dictation'
import { isEdgePlace } from './edge'
import { type Edge, startEdge } from './edgeWindows'
import { startAtLogin, startedAtLogin, startLaunch } from './launch'
import { startLogs } from './logs'
import { setAppMenu } from './menu'
import { dockCount, notificationsShown, soundOf, tells } from './notify'
import { idle, isQuitAnswer, type QuitAnswer, type QuitQuestion, type Work, workIn } from './quitWork'
import { writeAppPreference } from './preferences'
import { holdPreferences } from './heldPreferences'
import { followAppearance } from './appearance'
import { PICTURE_SCHEME } from './pictureAddress'
import { CANVAS_SCHEME, type AttentionEvent, WORKER_PREVIEW_SCHEME } from '@althar/contracts'
import { downloadBoard, downloadCanvas } from './canvases/download'
import { handleCanvases } from './canvases/ipc'
import { canvasTokens } from './canvases/tokens'
import { computerChannel, handleComputerWindow } from './computer/ipc'
import { displayInputProblem } from './computer/display'
import { computerSessions } from './computer/sessions'
import { computerWorker } from './computer/worker'
import { testComputerWorker } from './computer/testNative'
import { type Canvases, reachesAlthar, startCanvases } from './canvases/views'
import type { Shot } from '@althar/runtime'
import { pageWindow } from './screenshotWindow'
import { takeScreenshot } from './screenshots'
import { startReports } from './report/reports'
import { checkNow, startUpdates } from './updater'
import type { UpdateGlance, Updates } from './updates'
import { startUsage } from './usage'
import { startCrashReports } from './crashes'
import { answerFolders } from './folders'
import { answerPlaces, taskFoldersAtStart } from './places'
import { answerSeals } from './sealing'
import { answerSystem } from './system'
import { workerHome } from './workerHome'
import { ownersIn, type RuntimeMessage, runtimeProcess } from './runtimeProcess'
import { outsideOf } from './browser/addresses'
import { browserAgent } from './browser/devices'
import { type Bridge, bridgeOf } from './browser/bridge'
import { handlePages } from './browser/ipc'
import { ownersOnDisk, partitionsIn, type Pages, startPages } from './browser/pages'

import {
  app,
  BrowserWindow,
  crashReporter,
  Menu,
  globalShortcut,
  Notification,
  powerMonitor,
  powerSaveBlocker,
  protocol,
  safeStorage,
  screen,
  shell,
  systemPreferences,
  type UtilityProcess,
} from 'electron'

import { appMenu } from './windowOptions'
import { startWindows } from './windows'
import { answer, hear, hearOnce, stopHearing, tell } from './ipc'
import { protectConnectionCredential, passwordStore, sealsWithPortal, withPortalFeature } from './keyring'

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

/** The profile and worktrees, as the command-line client has them: a Flatpak's home is a fresh empty one each run, so it keeps worktrees beside its profile (locations.ts). */
const locations = () => locationsOf(process.env, process.platform, homedir())

/* Where new tasks' folders go, read from the profile as Althar starts, before the runtime does (places.ts). */
const taskFolders = taskFoldersAtStart(locations)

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
const launch = startLaunch(logs, () => runtime.post({ type: 'first-screen' }))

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

/* Light, dark or as the system is, and on Linux the desktop's scheme followed for it (appearance.ts). */
const appearance = followAppearance(
  () => preferences.now().appearance,
  () => locations().profile,
)

/* The app's own preferences, read from the profile, and acted on as they are read and as the person changes one (heldPreferences.ts). */
const preferences = holdPreferences({
  profile: () => locations().profile,
  read: (kept) => {
    keepingOn = kept.keepWorkingOnClose
    awake.wants(kept)
    appearance.apply()
    // A count the runtime gave before the file was read is shown again as the person has it.
    if (waiting > 0) app.setBadgeCount(dockCount(waiting, kept))
  },
  changed: (key, now) => {
    if (key === 'openAtLogin') startAtLogin(now.openAtLogin)
    if (key === 'keepWorkingOnClose') keepingOn = now.keepWorkingOnClose
    awake.wants(now)
    if (key === 'appearance') appearance.apply()
    if (key === 'showLoad') runtime.meter()
    app.setBadgeCount(dockCount(waiting, now))
  },
})

/* Anonymous usage data from this launch, while the person's switch is on (usage.ts). */
const usage = startUsage({
  target: usageTarget,
  profile: () => locations().profile,
  ready,
  preferences,
  mineLocal: (contents) => windows.mineLocal(contents),
})

/* Crash reports from this launch, while their own switch is on (crashes.ts). */
const crashes = startCrashReports({
  target: usageTarget,
  profile: () => locations().profile,
  install: usage.install,
  ready,
  preferences,
  askNames: () => (runtime.current() === undefined ? undefined : runtime.ask('names', null)),
  isPage: (contents) => pages?.has(contents) === true,
  quitting: () => quitting,
})
/** Lets crash reports and usage data on their way go, a few seconds at most. */
const sendersStopped = () =>
  Promise.race([Promise.all([usage.stop(), crashes.stop()]), new Promise((resolve) => setTimeout(resolve, 4_000))]).catch(() => undefined)

/* Althar's own windows, apart from the edge's pages (windows.ts). */
const windows = startWindows({
  here,
  quiet,
  profile: () => locations().profile,
  homeOf: (id) => homes.state(id).current,
  register: (window, home) => homes.register(window, home),
  readPicture: (homeId, digest) => homes.readPicture(homeId, digest),
  connect: (window) => runtime.connect(window),
  hidePages: (window) => pages?.hideIn(window),
  // Off a Mac, closing Althar's last window quits, as it did before the edge kept pages of its own open, unless the person chose to keep working in the background.
  lastClosed: () => {
    if (process.platform !== 'darwin' && !keepingOn) quitWhenNoneLeft()
  },
  opened: usage.windowOpened,
  preview: (window, url) => worker.preview(window, url),
})
let edge: Edge | undefined

/* The pages beside the conversations (browser/pages.ts), once the app is ready. */
let pages: Pages | undefined
let canvases: Canvases | undefined
/* How the runtime's tools reach them (browser/bridge.ts): the runtime's own process alone. */
let bridge: Bridge | undefined

const homes = startHomeConnections({
  protect: (sealing, value) => protectConnectionCredential(sealing, value, safeStorage, process.platform, portal),
  profile: locations().profile,
  entry: join(here, '../connection/connection.js'),
  mine: windows.mine,
  open: windows.openHome,
  log: (message) => logs.error(message),
  logs,
  usage: usage.record,
})
/** Whether a window's home, by its web contents' id, is this computer's. */
const onThisComputer = (id: number) => homes.state(id).current.kind === 'local'

/* The runtime's utility process, and each window's port to it (runtimeProcess.ts). */
const runtime = runtimeProcess({
  entry: join(here, '../runtime/runtime.js'),
  profile: () => locations().profile,
  taskRoot: taskFolders.root,
  logs,
  mark: launch.mark,
  firstScreenDrawn: launch.drawn,
  preferences,
  nudged: (event) => nudged(event),
  usage: usage.record,
  crashed: crashes.report,
  sendersStopped: () => sendersStopped(),
  quitting: () => quitting,
  windows: windows.all,
  mineLocal: windows.mineLocal,
  onThisComputer,
  connectHome: homes.connect,
})

const computers = computerSessions({
  worker: () => (__ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_TEST_COMPUTER === '1' ? testComputerWorker() : computerWorker(here)),
  available: () =>
    // The tests' stand-in drives no display, so it runs where there is none, as on Linux headless (scripts/display.ts).
    (__ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_TEST_COMPUTER === '1') ||
    process.platform === 'darwin' ||
    process.platform === 'win32' ||
    (process.platform === 'linux' && Boolean(process.env.DISPLAY || process.env.WAYLAND_DISPLAY)),
  canAsk: () => !quitting && windows.local().size > 0,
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
    const inFront = focused !== null && windows.mine(focused.webContents)
    const { bounds, workArea } = screen.getPrimaryDisplay()
    // macOS keeps the menu bar above the work area; elsewhere a top panel there is the system’s too.
    const menuBar = { x: bounds.x, y: bounds.y, width: bounds.width, height: Math.max(0, workArea.y - bounds.y) }
    return displayInputProblem(action, frame, bounds, protectedWindows, inFront, menuBar)
  },
  changed: (state) => {
    for (const window of windows.local()) tell(window.webContents, 'althar:computer-state', state)
    if (state.phase === 'asking') windows.openThread(state.threadId, true)
  },
})
const computerConnection = computerChannel(computers)
for (const type of ['computer', 'computer-cancel', 'computer-turn-ended'])
  runtime.hear(type, (message, child) => {
    if (runtime.current() === child)
      computerConnection.handle(message, (requestId, done) => {
        if (runtime.current() === child) child.postMessage({ type: 'computer-done', requestId, ...done })
      })
  })
runtime.gone(() => computerConnection.stop('The task runtime stopped.'))
// Nothing runs without the runtime; a new one says again.
runtime.gone(() => {
  awake.working(false)
  updates?.working(false)
})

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
    return void app.setBadgeCount(dockCount(waiting, preferences.now()))
  }
  if (event._tag !== 'Nudge' || typeof event.title !== 'string' || typeof event.body !== 'string' || typeof event.threadId !== 'string')
    return
  const focused = BrowserWindow.getFocusedWindow()
  if (
    !tells(event.kind, preferences.now()) ||
    (focused !== null && homes.state(focused.webContents.id).current.kind === 'local') ||
    !Notification.isSupported()
  )
    return
  const { threadId } = event
  const notification = new Notification({ title: event.title, body: event.body, ...soundOf(preferences.now()) })
  notification.on('click', () => {
    shown.drop(threadId, notification)
    windows.openThread(threadId)
  })
  notification.on('close', () => shown.drop(threadId, notification))
  shown.add(threadId, notification)
  notification.show()
}

/** Takes a screenshot an agent asked for, offscreen, and answers with it or why not (screenshots.ts). */
const screenshot = (message: RuntimeMessage, child: UtilityProcess) => {
  const { requestId, shot } = message
  if (requestId === undefined || shot === undefined) return
  void takeScreenshot(shot, pageWindow, undefined, (url) => reachesAlthar(url, runtime.listening)).then(
    (value) => child.postMessage({ type: 'screenshot-taken', requestId, value }),
    (error: unknown) =>
      child.postMessage({ type: 'screenshot-taken', requestId, error: error instanceof Error ? error.message : String(error) }),
  )
}
/** A call from a tool of the runtime's on the page beside a conversation, answered in words (browser/bridge.ts). */
const pageCall = (message: RuntimeMessage, child: UtilityProcess) => {
  if (bridge?.handle(child, message) === true) return
  if (typeof message.requestId === 'string' && bridge === undefined && message.type === 'page')
    child.postMessage({ type: 'page-done', requestId: message.requestId, error: 'Althar’s pages aren’t ready yet.' })
}
answerSeals(runtime, portal)
runtime.hear('screenshot', screenshot)
runtime.hear('page', pageCall)
runtime.hear('page-cancel', pageCall)
runtime.hear('settled', (message) => {
  const owners = ownersIn(message.owners)
  for (const owner of owners) computers.stop(owner, 'The task ended.')
  void pages?.moment('settled', owners).catch(() => undefined)
})
// What pages kept for tasks that were settled while Althar wasn't running goes now, where the person keeps it only that long.
runtime.hear('runtime-ready', () => {
  void ownersOnDisk(partitionsIn(app.getPath('userData')))
    .then((owners) => runtime.settledAmong(owners.map((owner) => owner.id)))
    .then((settled) => pages?.moment('settled', settled))
    .catch(() => undefined)
})
/* The end-to-end tests drive a page as a tool of the runtime's does, through the same bridge. Packaged builds leave this out. */
if (__ALTHAR_TEST_HOOKS__)
  (globalThis as unknown as { drivePage: (owner: string, call: unknown) => Promise<unknown> }).drivePage = (owner, call) =>
    bridge === undefined ? Promise.resolve({ error: 'Althar’s pages aren’t ready yet.' }) : bridge.request(owner, call)
/* The end-to-end tests take one as an agent would, straight from the main process (e2e/screenshots.spec.ts). Packaged builds leave this out. */
if (__ALTHAR_TEST_HOOKS__)
  Object.assign(globalThis, {
    takeScreenshot: (shot: Shot) => takeScreenshot(shot, pageWindow, undefined, (url) => reachesAlthar(url, runtime.listening)),
    // A port Althar's runtime listens on, as it says once ready, for a spec without the runtime (e2e/screenshots.spec.ts).
    listenAs: (port: number) => void runtime.listening.add(port),
  })

/* A worker's preview and a copy of its files, through the window's home (workerHome.ts). */
const worker = workerHome({
  onThisComputer,
  homePort: (id, signal) => homes.previewPort(id, signal),
  localPort: runtime.port,
  mine: windows.mine,
})

/* Folders and files the window hands the runtime, each as a grant (folders.ts). */
answerFolders({ onThisComputer, allow: runtime.allowFolder })

/* Where Althar keeps its data, and where new tasks' folders go (places.ts). */
answerPlaces({
  profile: () => locations().profile,
  logs,
  taskFolders,
  preferences,
  told: (chosen) => runtime.post({ type: 'task-root', chosen }),
  onThisComputer,
})

/* What the window asks of the system around it: the Dock's icon, an editor's, alert sounds, a token on the clipboard (system.ts). */
const system = answerSystem({ here, profile: () => locations().profile, onThisComputer })

// An update ready to install, as a window shows it (null where the app doesn't update, as in development); and restarting into it, at the person's word, only while no work runs.
answer('althar:update', () => updates?.glance() ?? null)
answer('althar:update-restart', () => updates?.restart() ?? false)
// About's Check for updates: the app menu's check, whose dialog says what it found.
answer('althar:update-check', async () => {
  if (updates !== undefined) await checkNow(updates)
})

// Where Althar shows while the person is in another app, and what this computer has room for: a notch to choose the island by, a tray.
answer('althar:edge', () => edge?.state() ?? null)
answer('althar:set-edge', async (_event, place: unknown) => {
  if (!isEdgePlace(place)) throw new Error(`Althar can't show at ${String(place)}.`)
  await edge?.choose(place)
})
// From an edge page: where the island draws, how tall the menu bar's sheet is, and what to open in the window.
hear('althar:edge-drawn', (event, rect: unknown) => {
  const window = BrowserWindow.fromWebContents(event.sender)
  if (window === null || typeof rect !== 'object' || rect === null) return
  const { x, y, width, height } = rect as Record<string, unknown>
  if ([x, y, width, height].every((n) => typeof n === 'number' && Number.isFinite(n)))
    edge?.drawn(window, { x: x as number, y: y as number, width: width as number, height: height as number })
})
hear('althar:edge-size', (event, height: unknown) => {
  const window = BrowserWindow.fromWebContents(event.sender)
  if (window !== null && typeof height === 'number') edge?.sized(window, height)
})
hear('althar:edge-open', (_event, threadId: unknown) => {
  openFromEdge(
    () => {
      if (typeof threadId === 'string' && threadId !== '') windows.openThread(threadId)
      else windows.bringForward()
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
    mine: windows.mine,
    fakeModel: fakeSpeech,
    fakeMicrophone,
  })
  // The pictures agents handed back, from the artifact store the runtime keeps in the profile, by digest.
  windows.servePictures()
  // The pages beside the conversations, each in its own session (ADR-100); what a quit cut short of clearing goes first.
  const overlay = readFileSync(join(here, '../overlay/overlay.js'), 'utf8')
  pages = startPages({
    overlay: () => overlay,
    keep: () => preferences.now().browserCookies,
    partitions: partitionsIn(app.getPath('userData')),
    // A page's own address goes out as it is, plain http: on another host too, where a link from the window's own page wouldn't.
    outside: (address) => {
      const out = outsideOf(address)
      if (out !== null) void shell.openExternal(out)
    },
    tell: (state) => {
      for (const window of windows.local()) if (!window.isDestroyed()) tell(window.webContents, 'althar:page', state)
    },
    pressed: (owner, key) => {
      for (const window of windows.local()) if (!window.isDestroyed()) tell(window.webContents, 'althar:page-key', owner, key)
    },
    closed: (owner) => {
      for (const window of windows.local()) if (!window.isDestroyed()) tell(window.webContents, 'althar:page-closed', owner)
    },
    chrome: process.versions.chrome,
    agent: browserAgent(app.userAgentFallback),
    // A page a lead opened, or woke, with no window showing it: the windows place it beside its conversation.
    opened: (owner) => {
      for (const window of windows.local()) if (!window.isDestroyed()) tell(window.webContents, 'althar:page-opened', owner)
    },
    windows: () => [...windows.all()].filter((window) => !window.isDestroyed()).length,
    quitting: () => quitting,
  })
  handlePages(pages, windows.mineLocal)
  handleComputerWindow(computers, windows.mineLocal)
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
      if (!window.isDestroyed()) tell(window.webContents, 'althar:canvas-ground', key, news)
    },
    listening: () => runtime.listening,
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
  handleCanvases(canvases, windows.mineLocal, downloadCanvas(artifacts, canvases))
  bridge = bridgeOf({
    pages,
    isRuntime: (from) => from !== undefined && from === runtime.current(),
    reply: (to, requestId, done) => {
      try {
        ;(to as UtilityProcess).postMessage({ type: 'page-done', requestId, ...done })
      } catch {
        // The runtime went with the question: nothing is left to hear the answer.
      }
    },
  })
  void preferences.read.then(() => pages?.moment('started')).catch(() => undefined)
  void system.showChosenIcon()
  // Plugged in or on battery changes whether the Mac is held awake.
  powerMonitor.on('on-battery', awake.powerChanged)
  powerMonitor.on('on-ac', awake.powerChanged)
  // Linux may not say when the power source changes, so there it is looked at again each minute too.
  if (process.platform === 'linux') setInterval(awake.powerChanged, 60_000).unref()
  if (!noRuntime) runtime.start()
  // A packaged app looks for updates, and tells every window as one is ready.
  // electron-updater supports the Mac's zip, Windows' NSIS installer and the Linux AppImage; deb/rpm use their package managers.
  if (
    app.isPackaged &&
    (process.platform === 'darwin' || process.platform === 'win32' || (process.platform === 'linux' && process.env.APPIMAGE !== undefined))
  )
    updates = startUpdates(
      (glance: UpdateGlance) => {
        for (const window of BrowserWindow.getAllWindows()) if (!window.isDestroyed()) tell(window.webContents, 'althar:update', glance)
      },
      launch.background,
      launch.mark,
    )
  // macOS keeps its system menu with the updater command, and Help → Report a Problem…, which opens the dialog in Althar's window, brought forward (report/reports.ts).
  // Elsewhere the hidden app menu keeps zoom, full screen, quit and dev tools' accelerators; Report a problem is at the quick settings' foot and in Settings' About there.
  if (process.platform === 'darwin') {
    const checking = updates
    setAppMenu({
      name: app.name,
      ...(checking === undefined ? {} : { checkForUpdates: () => void checkNow(checking) }),
      report: () => tell(windows.bringForward().window.webContents, 'althar:report'),
      homes: windows.showHomes,
    })
  } else {
    const menu = appMenu(process.platform, !app.isPackaged, windows.showHomes)
    if (menu !== null) Menu.setApplicationMenu(Menu.buildFromTemplate(menu))
  }
  // Opened at login, it starts in the background, with no window: the runtime and its automations run, and a window opens as the person asks.
  const background = startedAtLogin()
  if (background) launch.firstScreen()
  // Once the preferences are read, so the first window opens in the scheme the person chose, never the other one first;
  // on Linux, matching the desktop, in the scheme it said last time, or once it has said it (a moment at most) on a first
  // launch, since Electron can't tell it. And where the desktop said its window buttons go, last time or now, so they don't
  // move as the window opens. What the desktop says after that, the windows follow.
  const look = windows.followDesktop()
  void preferences.read
    .catch(() => undefined)
    .then(() => Promise.all([appearance.first(), look.first(FIRST_CHROME_WAIT)]))
    .then(() => {
      if (!background && windows.count() === 0) windows.open()
    })
  startReports({
    profile: () => locations().profile,
    // The install's one id, the one usage data keeps (usageData.ts), whether or not its switch is on.
    installId: () => usage.install.then((kept) => kept.id),
    logs: logs.dir,
    askRuntime: (threadId) => runtime.ask('facts', threadId),
    mine: windows.mineLocal,
    address: process.env.ALTHAR_REPORT_URL ?? __ALTHAR_REPORT_URL__,
    email: process.env.ALTHAR_REPORT_EMAIL ?? __ALTHAR_REPORT_EMAIL__,
    sent: () => usage.record({ name: 'problem_reported' }),
  })
  edge = startEdge({
    profile: () => locations().profile,
    connect: runtime.connect,
    open: () => void windows.bringForward(),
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
      edge?.front(windows.inFront())
    }, FOCUS_SETTLE)
  }
  app.on('browser-window-focus', focusChanged)
  app.on('browser-window-blur', focusChanged)
  focusChanged()
  app.on('activate', () => {
    if (windows.available().size === 0) windows.open()
  })
})

// A second launch of Althar on this profile: the first one comes forward.
app.on('second-instance', () => void ready.then(windows.bringForward))

// Closing the last window isn't quitting on macOS: the runtime and its work carry on.
app.on('window-all-closed', () => {
  computerConnection.stop('The Althar window closed.')
  // With no window left to draw, macOS still carries on with its background work.
  launch.firstScreen()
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
    : Promise.race([runtime.ask('work', null), new Promise<null>((resolve) => setTimeout(() => resolve(null), QUIT_ASK_WAIT))])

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
  const { window, fresh } = windows.bringForward()
  const send = () => tell(window.webContents, 'althar:quit-ask', question)
  if (fresh || window.webContents.isLoading()) window.webContents.once('did-finish-load', send)
  else send()
  return new Promise<QuitAnswer>((resolve) => {
    const gone = () => resolve('cancel')
    window.once('closed', gone)
    hearOnce('althar:quit-answer', (_event, answer: unknown) => resolve(isQuitAnswer(answer) ? answer : 'cancel'))
    void settle.then((answer) => {
      window.removeListener('closed', gone)
      resolve(answer)
    })
  }).finally(() => {
    stopHearing('althar:quit-answer')
    if (!window.isDestroyed()) tell(window.webContents, 'althar:quit-ask', null)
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
    const unknown = work === null && runtime.current() !== undefined
    let answer: QuitAnswer
    if (early !== undefined) answer = early
    else if (!unknown && (work === null || idle(work))) answer = 'quit'
    else {
      const place = await edge?.state()
      const background = place !== undefined && (place.place === 'island' || place.tray)
      answer = await askInWindow({ work: work ?? NOT_COUNTED, background, update: updates?.glance().ready ?? null }, asked)
    }
    if (answer === 'quit') {
      preferences.hold({ keepWorkingOnClose: false })
      await writeAppPreference(locations().profile, 'keepWorkingOnClose', false).catch((error: unknown) =>
        logs.error('Could not remember the close choice', { error: String(error) }),
      )
      quitConfirmed = true
      app.quit()
    } else if (answer === 'background') {
      keepingOn = true
      preferences.hold({ keepWorkingOnClose: true })
      for (const window of windows.all()) window.close()
      await writeAppPreference(locations().profile, 'keepWorkingOnClose', true).catch((error: unknown) =>
        logs.error('Could not remember the close choice', { error: String(error) }),
      )
    } else if (windows.count() === 0 && process.platform !== 'darwin') {
      // The window that asked was closed, which is a Cancel; with no edge page either, Althar would be left with nothing to see.
      windows.bringForward()
    }
  } finally {
    quitAsking = undefined
  }
}

// Quitting asks the runtime to stop every session and record it, then waits for it, within a limit.
app.on('before-quit', (event) => {
  if (quitting) return
  const child = runtime.current()
  if (child === undefined) {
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
