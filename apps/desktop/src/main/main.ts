import { homedir } from 'node:os'
import { join } from 'node:path'

import { CANVAS_SCHEME, WORKER_PREVIEW_SCHEME } from '@althar/contracts'
import { locale, words } from '@althar/words'
import { app, BrowserWindow, crashReporter, Notification, protocol, safeStorage } from 'electron'

import { followAppearance } from './windows/appearance'
import { startAttention } from './attention/attention'
import { startBrowser } from './browser/main'
import { showCanvases } from './canvases/main'
import { startComputerUse } from './computer/main'
import { startCrashReports } from './diagnostics/crashes'
import { FIRST_CHROME_WAIT } from './windows/desktopChrome'
import { startDictation } from './system/dictation'
import { holdEdge } from './edge/edgeWindows'
import { answerFolders } from './places/folders'
import { wslFolders } from './workspaces/wsl/paths'
import { holdFeatureFlags } from './preferences/heldFeatureFlags'
import { holdPreferences } from './preferences/heldPreferences'
import { languagesOffered, putLanguageInUse, reloadWindowsForLanguage } from './preferences/language'
import { startWorkspaceConnections } from './workspaces/main'
import { answerNow, tell } from './ipc/ipc'
import { passwordStore, protectConnectionCredential, sealsWithPortal, withPortalFeature } from './system/keyring'
import { startAtLogin, startedAtLogin, startLaunch } from './diagnostics/launch'
import { locations as locationsOf } from './places/locations'
import { startLogs } from './diagnostics/logs'
import { showMenu } from './windows/menu'
import { FILE_SCHEME, VIEWER_SCHEME } from './files/fileAddress'
import { homePictures } from './workspaces/pictures'
import { PICTURE_SCHEME } from './places/pictureAddress'
import { answerLicences } from './places/licences'
import { answerPlaces, taskFoldersAtStart } from './places/places'
import { askingToQuit } from './quit/quit'
import { holdsProfile, quits } from './quit/takingOver'
import { startReports } from './report/reports'
import { runtimeProcess } from './runtimeProcess/runtimeProcess'
import { answerSeals } from './system/sealing'
import { answerSystem } from './system/system'
import { leavesTheFiles, startsOver } from './system/unpacked'
import { holdLinks } from './windows/appLinks'
import { holdUpdates } from './updates/updater'
import type { UpdateGlance } from './updates/updates'
import { startUsage } from './diagnostics/usage'
import { windowFolderOf } from './places/windowFolder'
import { startWindows } from './windows/windows'
import { workerWorkspace } from './workspaces/workerWorkspace'

/*
 * Electron's main process (docs/architecture/02): windows, the app's
 * lifecycle, and a narrow bridge. It holds no workflow rules and no project
 * state. This file only puts its parts together, in the order they start:
 * the process as it must be before the app is ready (its name, the keyring
 * it asks for, its folder, Crashpad, one Althar to a profile, the schemes it
 * serves), then each part, what each does once the app is ready, and
 * quitting. Each part is a module that holds its own, takes what it uses and
 * answers its own channels to the window, every one through ipc/ipc.ts, as
 * ../channels/channels.ts names them (ARCHITECTURE.md, "The main process"): this
 * launch's log and first screen (diagnostics/launch.ts); the app's own preferences
 * (preferences/heldPreferences.ts) and its appearance; what needs the person, outside
 * the window, and the Mac kept awake while work runs (attention/attention.ts); usage
 * data and crash reports, each behind its switch (diagnostics/usage.ts, diagnostics/crashes.ts);
 * Althar's own windows (windows/windows.ts); workspaces on other computers (workspaces/); the
 * runtime's utility process, which starts and restarts as it crashes, and
 * each window's port to it (runtimeProcess/runtimeProcess.ts); computer use, the pages and
 * the canvases beside the conversations (computer/, browser/, canvases/);
 * what the runtime and the window ask of this computer: seals, folders,
 * places, the system's bits and a worker's workspace; updates, the edge of the
 * screen, the menu, dictation and Report a problem; and Quit with work
 * under way (quit/quit.ts).
 */

const here = import.meta.dirname

const SHUTDOWN_GRACE = 20_000

let quitting = false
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
if (quiet) Notification.isSupported = () => false
/* The end-to-end tests' PostHog, on this computer (ALTHAR_FAKE_POSTHOG): usage data goes there, under a key of its own. Packaged builds leave this out. */
const fakePostHog = __ALTHAR_TEST_HOOKS__ ? (process.env.ALTHAR_FAKE_POSTHOG ?? '') : ''
const usageTarget = fakePostHog === '' ? __ALTHAR_USAGE__ : { key: 'phc_fake', host: fakePostHog }

/** The profile and worktrees, as the command-line client has them: a Flatpak's workspace is a fresh empty one each run, so it keeps worktrees beside its profile (places/locations.ts). */
const locations = () => locationsOf(process.env, process.platform, homedir())

/* Where new tasks' folders go, read from the profile as Althar starts, before the runtime does (places/places.ts). */
const taskFolders = taskFoldersAtStart(locations)

// Althar is the name windows, window managers and the desktop see, whichever way the app was started.
app.setName('Althar')

// Off a Mac Electron draws the application menu's bar at the top of every window, frameless or not; the menu is kept for its accelerators (appMenu), and its bar is hidden here (windows/windowOptions.ts, ADR-019).
if (process.platform !== 'darwin') app.on('browser-window-created', (_event, window) => window.setMenuBarVisibility(false))

// Playwright supplies a basic password store and a mock macOS keychain before main loads. Native credential tests must
// use the actual OS service; packaged builds contain neither this switch nor the test environment override.
if (__ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_NATIVE_KEYRING === '1') {
  app.commandLine.removeSwitch('password-store')
  app.commandLine.removeSwitch('use-mock-keychain')
}
// Off a Mac, ask for a secret service where Electron would fall back to plain text (system/keyring.ts).
const store = passwordStore(process.argv, process.env.XDG_CURRENT_DESKTOP, process.env.FLATPAK_ID !== undefined, process.platform)
if (store !== null) app.commandLine.appendSwitch('password-store', store)
// In any Linux Flatpak, sign-ins prefer the app-specific Secret portal key (system/keyring.ts).
const portal = sealsWithPortal(process.env.FLATPAK_ID !== undefined, process.platform)
if (portal) app.commandLine.appendSwitch('enable-features', withPortalFeature(app.commandLine.getSwitchValue('enable-features')))

/* Where the window keeps what it remembers, its tabs and pinned models (places/windowFolder.ts). */
const ownProfile = process.env.ALTHAR_PROFILE
app.setPath(
  'userData',
  windowFolderOf(ownProfile, () => app.getPath('appData')),
)

/*
 * Native crashes, in any of Althar's processes, as Crashpad's minidumps,
 * kept in the profile's window folder and never uploaded: the next launch
 * says only that one happened, where crash reports are on (diagnostics/crashReports.ts).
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
const holds = holdsProfile(() => app.requestSingleInstanceLock(), app.getPath('userData'), SHUTDOWN_GRACE + 10_000)
if (holds === 'after' && startsOver()) {
  // The one it started waits for this one to go.
  quits(app.getPath('userData'))
  app.exit(0)
}
const primary = holds !== false
if (!primary) {
  leavesTheFiles()
  app.quit()
}
/** When the app is ready, in the instance that holds the lock; in a second, never: it quits without opening anything. */
const ready = primary ? app.whenReady() : new Promise<void>(() => {})

/*
 * Links that open Althar (windows/appLinks.ts), heard before the app is
 * ready, as macOS hands one over as Althar starts, and held until the first
 * window is open; a second launch, on a link or not, brings the window
 * forward through them.
 */
const links = holdLinks(
  app,
  { argv: primary ? process.argv : [], platform: process.platform },
  // Quitting, it opens nothing: the launch that asks waits for it to go (quit/takingOver.ts).
  (link) => (quitting ? undefined : windows.openDraft(link)),
  () => (quitting ? undefined : void windows.bringForward()),
)

/*
 * The app's logs (diagnostics/logs.ts, DEV-61): where the system keeps an app's logs, or
 * in a profile of its own where one was given, so a test's stay with it.
 */
const logs = startLogs({
  dir: ownProfile !== undefined && ownProfile !== '' ? join(ownProfile, 'logs') : app.getPath('logs'),
  passOn: !app.isPackaged,
})
const launch = startLaunch(logs, () => runtime.post({ type: 'first-screen' }))

/*
 * Pictures agents hand back reach the window at an address of Althar's own,
 * answered from the artifact store (places/pictures.ts): a standard, secure scheme,
 * registered before the app is ready, as Electron asks.
 */
protocol.registerSchemesAsPrivileged([
  { scheme: PICTURE_SCHEME, privileges: { standard: true, secure: true, supportFetchAPI: true, corsEnabled: true } },
  // The files a thread shows, as the window's viewer reads them, a video as it plays; and the viewer's own code, which runs apart.
  { scheme: FILE_SCHEME, privileges: { standard: true, secure: true, supportFetchAPI: true, corsEnabled: true, stream: true } },
  { scheme: VIEWER_SCHEME, privileges: { standard: true, secure: true, supportFetchAPI: true, corsEnabled: true, codeCache: true } },
  // An HTML canvas's files (ADR-104): an origin for each canvas, handled only in its project's canvas partition (canvases/views.ts).
  { scheme: CANVAS_SCHEME, privileges: { standard: true, secure: true, supportFetchAPI: true, codeCache: true } },
  { scheme: WORKER_PREVIEW_SCHEME, privileges: { standard: true, secure: true, supportFetchAPI: true, corsEnabled: true } },
])

/* Light, dark or as the system is, and on Linux the desktop's scheme followed for it (windows/appearance.ts). */
const appearance = followAppearance(
  () => preferences.now().appearance,
  () => locations().profile,
)

/** The app's menu, made again as the language changes; nothing until the app is ready and has made it once. */
let sayMenu = () => {}

/** The person's new language: the menu says it at once, the runtime's process is told, and the windows load again in it. */
const changeLanguage = (setting: string) => {
  const next = putLanguageInUse(setting)
  sayMenu()
  runtime.post({ type: 'language', locale: next })
  // A shot, a canvas export and a worker's preview are left as they are (preferences/language.ts).
  reloadWindowsForLanguage()
}

/* Each page reads the language as it loads, before anything draws (renderer/shared/window/language.ts). */
answerNow('althar:language-now', () => locale)
/* And the languages Settings lists, once there are two. */
answerNow('althar:languages-now', () => languagesOffered())

/* The app's own preferences, read from the profile, and acted on as they are read and as the person changes one (preferences/heldPreferences.ts). */
const preferences = holdPreferences({
  profile: () => locations().profile,
  read: (kept) => {
    quit.keepOn(kept.keepWorkingOnClose)
    attention.wants(kept)
    appearance.apply()
    // A count the runtime gave before the file was read is shown again as the person has it.
    if (attention.waiting() > 0) attention.count(kept)
  },
  changed: (key, now) => {
    if (key === 'openAtLogin') startAtLogin(now.openAtLogin)
    if (key === 'keepWorkingOnClose') quit.keepOn(now.keepWorkingOnClose)
    attention.wants(now)
    if (key === 'appearance') appearance.apply()
    if (key === 'language') changeLanguage(now.language)
    if (key === 'showLoad') runtime.meter()
    if (key === 'commandLine') runtime.commandLine()
    attention.count(now)
    // Every window shows it, whichever it was changed in: Settings open in another says what holds.
    for (const window of BrowserWindow.getAllWindows()) if (!window.isDestroyed()) tell(window.webContents, 'althar:preferences-kept', now)
  },
})

/*
 * Feature flags: all off in a packaged app, always; in a build from source, as the Feature flags menu left them
 * (preferences/heldFeatureFlags.ts). The end-to-end tests run it as a packaged app's where they ask
 * (ALTHAR_AS_PACKAGED), to show a release ignores flags a profile kept on. Packaged builds leave this out.
 */
const asPackaged = __ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_AS_PACKAGED === '1'
const features = holdFeatureFlags({
  dev: !app.isPackaged && !asPackaged,
  profile: () => locations().profile,
  changed: (flags) => {
    runtime.accounts()
    // Off, workspaces reached through Althar's relay are dialed again at their own address alone.
    if (!flags.accounts) workspaces.relaysOff()
    for (const window of BrowserWindow.getAllWindows()) if (!window.isDestroyed()) tell(window.webContents, 'althar:feature-flags', flags)
  },
})

/* What the runtime says needs the person, outside the window, and this computer kept awake while work runs (attention/attention.ts). */
const attention = startAttention({
  preferences,
  workspaceOf: (id) => workspaceKeyOf(id),
  openThread: (threadId) => windows.openThread(threadId),
  openWorkspaceThread: (workspaceId, threadId) => windows.openWorkspaceThread(workspaceId, threadId),
  workspaceName: (workspaceId) => windows.workspaceName(workspaceId),
  working: (now) => updates.working(now),
  waiting: (count) => edge.waiting(count),
  flatpak: process.platform === 'linux' && process.env.FLATPAK_ID !== undefined,
  logs,
  mine: (contents) => windows.mine(contents),
})

/* Anonymous usage data from this launch, while the person's switch is on (diagnostics/usage.ts). */
const usage = startUsage({
  target: usageTarget,
  profile: () => locations().profile,
  ready,
  preferences,
  mineLocal: (contents) => windows.mineLocal(contents),
})

/* Crash reports from this launch, while their own switch is on (diagnostics/crashes.ts). */
const crashes = startCrashReports({
  target: usageTarget,
  profile: () => locations().profile,
  install: usage.install,
  ready,
  preferences,
  askNames: () => (runtime.current() === undefined ? undefined : runtime.ask('names', null)),
  isPage: (contents) => browser.has(contents),
  quitting: () => quitting,
})
/** Lets crash reports and usage data on their way go, a few seconds at most. */
const sendersStopped = () =>
  Promise.race([Promise.all([usage.stop(), crashes.stop()]), new Promise((resolve) => setTimeout(resolve, 4_000))]).catch(() => undefined)

/* The files this computer's windows draw, read from its runtime over a connection of their own (workspaces/pictures.ts). */
const filesHere = homePictures(async () => runtime.port())

/* Althar's own windows, apart from the edge's pages (windows/windows.ts). */
const windows = startWindows({
  here,
  quiet,
  profile: () => locations().profile,
  workspaceOf: (id) => workspaces.state(id).current,
  register: (window, workspace) => workspaces.register(window, workspace),
  readPicture: (workspaceId, digest) => workspaces.readPicture(workspaceId, digest),
  readFile: (workspaceId, ...asked) => (workspaceId === null ? filesHere.piece('', ...asked) : workspaces.readPiece(workspaceId, ...asked)),
  connect: (window) => runtime.connect(window),
  hidePages: (window) => browser.hideIn(window),
  // Off a Mac, closing Althar's last window leaves it in the system tray where there is one, and otherwise quits, as it did
  // before the edge kept pages of its own open, unless the person chose to keep working in the background (quit/quit.ts).
  // Computer use stops with it: the tray's hidden sheet keeps window-all-closed from coming.
  lastClosed: () => {
    if (process.platform !== 'darwin') computers.stop(words.main.processes.computer.windowClosed)
    quit.lastClosed()
  },
  opened: usage.windowOpened,
  preview: (window, url) => worker.preview(window, url),
})

/* The WSL folders picked or dropped on New project, held for connecting their distro's workspace (workspaces/wsl/paths.ts). */
const wslPicked = wslFolders()
const workspaces = startWorkspaceConnections({
  wslFolders: wslPicked,
  // Through Althar's relay too only while the person's Althar account is on (its feature flag), as everything of it.
  relayed: () => features.on('accounts'),
  // Each workspace a window is open on says what needs the person here, as this computer's runtime does.
  attention: { heard: attention.workspaceHeard, gone: attention.workspaceGone },
  // This computer's own servers and skills, for a window on another workspace to offer there (workspaces/servers.ts).
  thisComputer: { servers: () => runtime.ask('own-servers', null), skills: () => runtime.ask('own-skills', null) },
  protect: (sealing, value) => protectConnectionCredential(sealing, value, safeStorage, process.platform, portal),
  profile: locations().profile,
  entry: join(here, '../connection/connection.js'),
  mine: windows.mine,
  open: windows.openWorkspace,
  log: (message) => logs.error(message),
  logs,
  usage: usage.record,
})
/** Whether a window's workspace, by its web contents' id, is this computer's. */
const onThisComputer = (id: number) => workspaces.state(id).current.kind === 'local'
/** Which workspace a window is on, by its web contents' id: `local`, or the workspace's identity. */
const workspaceKeyOf = (id: number) => {
  const { current } = workspaces.state(id)
  return current.kind === 'local' ? 'local' : current.workspace.workspaceId
}

/* The runtime's utility process, and each window's port to it (runtimeProcess/runtimeProcess.ts). */
const runtime = runtimeProcess({
  entry: join(here, '../runtime/runtime.js'),
  profile: () => locations().profile,
  taskRoot: taskFolders.root,
  logs,
  mark: launch.mark,
  firstScreenDrawn: launch.drawn,
  preferences,
  accounts: () => features.on('accounts'),
  nudged: attention.heard,
  usage: usage.record,
  crashed: crashes.report,
  sendersStopped: () => sendersStopped(),
  quitting: () => quitting,
  windows: windows.all,
  mineLocal: windows.mineLocal,
  onThisComputer,
  connectWorkspace: workspaces.connect,
})

/* Computer use, as the runtime's tools ask for it and Althar's window allows it (computer/main.ts). */
const computers = startComputerUse({ here, runtime, windows, quitting: () => quitting })
// Nothing runs without the runtime; a new one says again.
runtime.gone(attention.stopped)

/* The runtime's secrets, sealed and opened as it asks (system/sealing.ts). */
answerSeals(runtime, portal)

/* The pages beside the conversations, and the screenshots agents ask for (browser/main.ts). */
const browser = startBrowser({ here, runtime, windows, preferences, quitting: () => quitting })

/* A worker's preview and a copy of its files, through the window's workspace (workspaces/workerWorkspace.ts). */
const worker = workerWorkspace({
  onThisComputer,
  workspacePort: (id, signal) => workspaces.previewPort(id, signal),
  localPort: runtime.port,
  mine: windows.mine,
})

/* Folders and files the window hands the runtime, each as a grant (places/folders.ts). */
answerFolders({ onThisComputer, allow: runtime.allowFolder, wsl: wslPicked })

/* Where Althar keeps its data, and where new tasks' folders go (places/places.ts). */
answerPlaces({
  profile: () => locations().profile,
  logs,
  taskFolders,
  preferences,
  told: (chosen) => runtime.post({ type: 'task-root', chosen }),
  onThisComputer,
})

answerLicences(logs)

/* What the window asks of the system around it: the Dock's icon, an editor's, alert sounds, a token on the clipboard (system/system.ts). */
const system = answerSystem({ here, profile: () => locations().profile, onThisComputer })

/* Updates, in a packaged app only, once the app is ready (updates/updater.ts). */
const updates = holdUpdates()

/* Althar at the edge of the screen, once the app is ready (edge/edgeWindows.ts). */
const edge = holdEdge({
  openThread: (threadId) => windows.openThread(threadId),
  bringForward: () => void windows.bringForward(),
  inFront: windows.inFront,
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
  // The pictures agents handed back, from the artifact store the runtime keeps in the profile, by digest; and the files the viewer opens.
  windows.serveHere()
  // The pages beside the conversations, each in its own session (ADR-100); what a quit cut short of clearing goes first.
  browser.start()
  // Computer use answers Althar's window, and stops on what ends it: the screen locked, sleep, a change of screens.
  computers.ready(windows.mineLocal)
  // The canvases beside the conversations, each in its project's canvas partition (ADR-104).
  showCanvases({ here, profile: locations().profile, listening: () => runtime.listening, mineLocal: windows.mineLocal })
  void system.showChosenIcon()
  // Plugged in or on battery changes whether the Mac is held awake.
  attention.followPower()
  if (!noRuntime) runtime.start()
  // A packaged app looks for updates, and tells every window as one is ready.
  updates.start(
    (glance: UpdateGlance) => {
      for (const window of BrowserWindow.getAllWindows()) if (!window.isDestroyed()) tell(window.webContents, 'althar:update', glance)
    },
    launch.background,
    launch.mark,
    {
      left: (version, why) => logs.warn('Update left out', { version, why }),
      failed: (version, why) => crashes.report((sender) => sender.cantOpen(version, why)),
    },
  )
  sayMenu = () =>
    showMenu({
      name: app.name,
      dev: !app.isPackaged,
      checkForUpdates: updates.check(),
      // Only a window on this computer reports a problem (report/reports.ts): one is brought forward, a parked one taking its place back.
      report: () => tell(windows.bringForwardLocal().window.webContents, 'althar:report'),
      workspaces: windows.showWorkspaces,
    })
  sayMenu()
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
      // A link Althar was started on, and any that came as it started, go to the window now it is open.
      links.windowsOpen()
    })
  startReports({
    profile: () => locations().profile,
    // The install's one id, the one usage data keeps (diagnostics/usageData.ts), whether or not its switch is on.
    installId: () => usage.install.then((kept) => kept.id),
    logs: logs.dir,
    askRuntime: (threadId) => runtime.ask('facts', threadId),
    mine: windows.mineLocal,
    address: process.env.ALTHAR_REPORT_URL ?? __ALTHAR_REPORT_URL__,
    email: process.env.ALTHAR_REPORT_EMAIL ?? __ALTHAR_REPORT_EMAIL__,
    sent: () => usage.record({ name: 'problem_reported' }),
  })
  edge.start({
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
  app.on('activate', () => {
    if (windows.available().size === 0) windows.open()
  })
})

// Closing the last window isn't quitting on macOS, nor where Althar is in the system tray: the runtime and its work carry on.
app.on('window-all-closed', () => {
  computers.stop(words.main.processes.computer.windowClosed)
  // With no window left to draw, macOS still carries on with its background work.
  launch.firstScreen()
  quit.lastClosed()
})

/* Quit with work under way asks the person what to do (quit/quit.ts). */
const quit = askingToQuit({
  runtime,
  windows,
  edge: edge.state,
  update: updates.ready,
  preferences,
  profile: () => locations().profile,
  logs,
  quitting: () => quitting,
})

// Quitting asks the runtime to stop every session and record it, then waits for it, within a limit.
app.on('before-quit', (event) => {
  if (quitting) return
  const child = runtime.current()
  if (child === undefined) {
    event.preventDefault()
    quitting = true
    quits(app.getPath('userData'))
    void Promise.all([workspaces.stopAll(), sendersStopped()]).finally(() => app.exit(0))
    return
  }
  if (!quit.confirmed()) {
    event.preventDefault()
    void quit.ask()
    return
  }
  event.preventDefault()
  quitting = true
  quits(app.getPath('userData'))
  computers.stop(words.main.processes.computer.quitting)
  dictation?.stop()
  // Pages whose cookies are kept only until Althar quits clear them as it goes, a few seconds at most.
  const cleared = Promise.race([browser.quit(), new Promise((resolve) => setTimeout(resolve, 4_000))]).catch(() => undefined)
  const remoteStopped = workspaces.stopAll()
  const timer = setTimeout(() => {
    // Not asked to again: one that hangs may not hear that either, and would hold the profile with nobody left to end it.
    if (child.pid === undefined) child.kill()
    else process.kill(child.pid, 'SIGKILL')
    app.exit(0)
  }, SHUTDOWN_GRACE)
  child.once('exit', () => {
    clearTimeout(timer)
    // Usage data and crash reports on their way get a moment to go.
    void Promise.all([sendersStopped(), cleared, remoteStopped]).finally(() => app.exit(0))
  })
  child.postMessage({ type: 'shutdown' })
})
