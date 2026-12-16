import { isStartupStage, type StartupStage } from '../startup/startup'
import {
  isHomeSetup,
  isHomesOverview,
  NO_SETUP_ARG,
  appVersionFromArgs,
  isHomeState,
  type HomeProject,
  type HomeSetup,
  type HomesOverview,
  type HomeState,
  type SetupAction,
  type SshHomeTarget,
} from '../homes/homes'
import { contextBridge, webUtils } from 'electron'
import { isWorkerSetup, type WorkerSetup, type WorkerSetupAction, type WorkerSignInEvent, type WorkersHost } from '../homes/workers'

import type { AppLink, CanvasDownload, CanvasDownloaded, LinkHunt, PermissionApproval, SyncedAgent } from '@althar/contracts'
import type { ComputerDecision, ComputerState } from '@althar/runtime/computerBridge'

import { type AppPreferences, doNotTrack, type PreferenceKey } from '../main/preferences/appPreferences'
import type { Viewport } from '../main/browser/devices'
import { chromeFromArgs, type DesktopChrome, isDesktopChrome } from '../main/windows/desktop'
import { type FeatureFlag, type FeatureFlags, featuresIn, flagsIn } from '../main/preferences/featureFlags'
import type { QuitAnswer } from '../main/quit/quitWork'
import type { ReportChoices, ReportContext } from '../main/report/bundle'
import type { Host, ProblemAbout, StoragePlace, StoreFailure, WelcomeMilestone, WindowAction } from '../renderer/data/Services'
import type { SlowFrames } from '../renderer/shared/window/frames'
import type { PageKey, PageMove, PagePin, PageRun, PageState } from '../main/browser/page'
import type { CanvasGroundNews, CanvasPointed } from '../main/canvases/boards'
import type { GroundChange, GroundPin } from '../overlay/ground'
import { ask, askNow, hear, say } from './ipc'

/*
 * The window's bridge to the main process, and nothing more: the port to the
 * runtime, handed on to the page, folders the person chose, by the picker or
 * a drop or among the repositories main found, each as a grant, and files and folders added to a message, each
 * as a grant with its name and size, the thread a notification they clicked opens,
 * the icon they gave the app, the app's own preferences, where Althar
 * shows at the edge of the screen, which platform the window runs on, and the window's own buttons
 * (close, minimize, maximize), with the desktop they're drawn for. The edge's own pages say through it where they draw, and what to
 * open in the window, and hear whether the pointer is on the island. And
 * dictation: where the speech model and the microphone stand, the model's
 * download, and what was said, sent to be written down. A token on the
 * clipboard, while connecting a service asks for one. An update ready to
 * install, and restarting into it. An update that couldn't move the
 * store, with where its copy is as the person knows the place, which main
 * shows in the file manager when asked. Quit with work under way, asking what to do. Whether DO_NOT_TRACK is set, which
 * keeps usage data off. And reporting a problem, and the page's own errors
 * and slow frames, for the log. And the pages beside the conversations (ADR-100): opening,
 * placing and pointing at one, as main holds it, and how each stands. The page never sees or sends a path. It gets no Node, no
 * file system, no shell. Each channel it uses is one ../channels/channels.ts names, through its end of them (ipc.ts), and what it
 * hands the page is the window's `Host`.
 */

hear('althar:port', (event) => {
  window.postMessage('althar:port', '*', event.ports)
})

let startupStage: StartupStage = 'data'
const startupStages = new Set<(stage: StartupStage) => void>()
hear('althar:startup-stage', (_event, stage: unknown) => {
  if (!isStartupStage(stage)) return
  startupStage = stage
  for (const listener of startupStages) listener(stage)
})

/* Whether the pointer is on the island, as the main process watches it. */
const pointing = new Set<(on: boolean) => void>()
hear('althar:edge-pointed', (_event, on: unknown) => {
  if (typeof on === 'boolean') for (const listener of pointing) listener(on)
})

/* Report a problem, asked from the page or from Help in the app's menu: the page opens the dialog, with what it is about. */
const reporting = new Set<(about: ProblemAbout) => void>()
const reportAsked = (about: ProblemAbout) => {
  for (const listener of reporting) listener(about)
}
hear('althar:report', () => reportAsked({ kind: 'asked', from: 'menu' }))
/* Whether the window is maximized, on the window's own buttons' account. */
const maximized = new Set<(maximized: boolean) => void>()
hear('althar:maximized', (_event, on: unknown) => {
  if (typeof on === 'boolean') for (const listener of maximized) listener(on)
})
/* Whether the window is in full screen, where macOS draws no traffic lights. */
const fullScreen = new Set<(full: boolean) => void>()
hear('althar:full-screen', (_event, on: unknown) => {
  if (typeof on === 'boolean') for (const listener of fullScreen) listener(on)
})

/* The desktop the window sits on and what it says of the window's own buttons and accent: as main handed it, then as it changes. */
let chrome = chromeFromArgs(process.argv)
const chromes = new Set<(chrome: DesktopChrome) => void>()
hear('althar:chrome', (_event, next: unknown) => {
  if (!isDesktopChrome(next)) return
  chrome = next
  for (const listener of chromes) listener(next)
})

/*
 * The feature flags, as main holds them as this page loads, and then as one changes (main/preferences/featureFlags.ts):
 * read at once, so the first frame shows only what is on now, a reload after a change included. All off, with no way to
 * change them, where main can't say.
 */
const handedFeatures = (() => {
  try {
    return featuresIn(askNow('althar:features-now'))
  } catch {
    return featuresIn(null)
  }
})()
let featureFlags = handedFeatures.flags
const featureListeners = new Set<(flags: FeatureFlags) => void>()
hear('althar:feature-flags', (_event, next: unknown) => {
  featureFlags = flagsIn(next)
  for (const listener of featureListeners) listener(featureFlags)
})

/* A thread to open, because the person clicked its notification or because it raised a prompt itself (`asked`): held until the page listens, as a window that just opened doesn't yet. */
let pending: { threadId: string; asked: boolean } | undefined
const opening = new Set<(threadId: string, asked: boolean) => void>()
hear('althar:open', (_event, threadId: unknown, asked: unknown) => {
  if (typeof threadId !== 'string') return
  if (opening.size === 0) pending = { threadId, asked: asked === true }
  for (const listener of opening) listener(threadId, asked === true)
})

/* A link that opens Althar (althar://new, althar://task), as main read it: held until the page listens, as a window just opened on one doesn't yet. */
const linksHeld: Array<[AppLink, LinkHunt | undefined]> = []
const linking = new Set<(link: AppLink, hunt?: LinkHunt) => void>()
const isAppLink = (value: unknown): value is AppLink => {
  if (typeof value !== 'object' || value === null) return false
  const link = value as Record<string, unknown>
  if (link.kind === 'draft') return typeof link.project === 'string' && typeof link.text === 'string'
  if (link.kind === 'task') return typeof link.task === 'string' && (link.project === null || typeof link.project === 'string')
  return link.kind === 'refused' || link.kind === 'task-refused'
}
const huntOf = (value: unknown): LinkHunt | undefined => {
  if (typeof value !== 'object' || value === null) return undefined
  const { hunt, tried, nowhere, unreached, unsearched } = value as Record<string, unknown>
  return typeof hunt === 'number' && Array.isArray(tried) && tried.every((one) => typeof one === 'string')
    ? { hunt, tried, nowhere: nowhere === true, unreached: unreached === true, unsearched: unsearched === true }
    : undefined
}
hear('althar:link', (_event, link: unknown, hunt: unknown) => {
  if (!isAppLink(link)) return
  if (linking.size === 0) linksHeld.push([link, huntOf(hunt)])
  for (const listener of linking) listener(link, huntOf(hunt))
})

/* A store the runtime can't serve (an update that couldn't move it, a profile in use), as the main process says: held for a page that listens later. */
let storeFailure: StoreFailure | undefined
const storeFailed = new Set<(failure: StoreFailure) => void>()
hear('althar:store-failed', (_event, failure) => {
  storeFailure = failure
  for (const listener of storeFailed) listener(failure)
})

/* Where dictation's speech engine (sherpa-onnx) has a binary; elsewhere the page gets no dictation, and shows no microphone. */
const SPEECH = new Set(['darwin-arm64', 'darwin-x64', 'linux-x64', 'linux-arm64', 'win32-x64', 'win32-ia32'])

/* How the speech model's download goes, as the main process says. */
const dictating = new Set<(event: unknown) => void>()
hear('althar:dictation', (_event, message: unknown) => {
  for (const listener of dictating) listener(message)
})

/* An update ready to install, as the main process says it changes. */
const updating = new Set<(glance: unknown) => void>()
hear('althar:update', (_event, glance: unknown) => {
  for (const listener of updating) listener(glance)
})

/* Quit with work under way asks the person what to do (DEV-118): held for a page that listens later, and cleared when main says it is answered. */
let quitQuestion: unknown = null
const quitAsked = new Set<(question: unknown) => void>()
hear('althar:quit-ask', (_event, question: unknown) => {
  quitQuestion = question
  for (const listener of quitAsked) listener(question)
})

/* How each page beside a conversation stands, and what the person pressed in one that the window acts on, as main says. */
const paging = new Set<(state: PageState) => void>()
const computerStates = new Set<(state: ComputerState) => void>()
hear('althar:computer-state', (_event, state: ComputerState) => {
  for (const listener of computerStates) listener(state)
})
hear('althar:page', (_event, state: PageState) => {
  for (const listener of paging) listener(state)
})
const pageKeys = new Set<(owner: string, key: PageKey) => void>()
hear('althar:page-key', (_event, owner: string, key: PageKey) => {
  for (const listener of pageKeys) listener(owner, key)
})
const pagesClosed = new Set<(owner: string) => void>()
hear('althar:page-closed', (_event, owner: string) => {
  for (const listener of pagesClosed) listener(owner)
})
/* What a canvas of boards' ground said: how it stands, a part pointed at, a pin or a key pressed (ADR-104). */
const canvasGround = new Set<(threadId: string, news: CanvasGroundNews) => void>()
hear('althar:canvas-ground', (_event, threadId: string, news: CanvasGroundNews) => {
  for (const listener of canvasGround) listener(threadId, news)
})
/* A page a lead opened (or woke) that no window shows yet: the window places it beside the conversation. */
const pagesOpened = new Set<(owner: string) => void>()
hear('althar:page-opened', (_event, owner: string) => {
  for (const listener of pagesOpened) listener(owner)
})

const homeStates = new Set<(state: HomeState) => void>()
const homeDialogs = new Set<() => void>()
hear('althar:home-state', (_event, value: unknown) => {
  if (isHomeState(value)) for (const listener of homeStates) listener(value)
})
hear('althar:homes-open', () => {
  for (const listener of homeDialogs) listener()
})
/* A home being set up over SSH, as it goes: for Connect a home and the chip. */
const setups = new Set<(setup: HomeSetup | null) => void>()
hear('althar:home-setup', (_event, value: unknown) => {
  if (isHomeSetup(value)) for (const listener of setups) listener(value)
})
/* A worker being added over SSH, as it goes, and an agent's sign-in on one: for Settings › Computers. */
const workerSetupListeners = new Set<(setup: WorkerSetup | null) => void>()
hear('althar:worker-setup', (_event, value: unknown) => {
  if (isWorkerSetup(value)) for (const listener of workerSetupListeners) listener(value)
})
const workerSignIns = new Set<(event: WorkerSignInEvent) => void>()
hear('althar:worker-sign-in', (_event, value: unknown) => {
  if (typeof value === 'object' && value !== null && 'kind' in value)
    for (const listener of workerSignIns) listener(value as WorkerSignInEvent)
})
/* What main knows of every home, as it changes: for the chip's menu and Manage homes. */
const overviews = new Set<(overview: HomesOverview) => void>()
hear('althar:homes-overview', (_event, value: unknown) => {
  if (isHomesOverview(value)) for (const listener of overviews) listener(value)
})
/* A project to show, from another window's Manage homes: held until the page listens, as a window that just opened doesn't yet. */
let pendingProject: string | undefined
const projectShown = new Set<(projectId: string) => void>()
hear('althar:homes-project', (_event, projectId: unknown) => {
  if (typeof projectId !== 'string') return
  if (projectShown.size === 0) pendingProject = projectId
  for (const listener of projectShown) listener(projectId)
})
/* New project, asked from another window's Manage homes: held as a project to show is. */
let pendingNew = false
const newShown = new Set<() => void>()
hear('althar:homes-new-project', () => {
  if (newShown.size === 0) pendingNew = true
  for (const listener of newShown) listener()
})

contextBridge.exposeInMainWorld('althar', {
  workers: {
    release: (fresh?: boolean) => ask('althar:workers-release', fresh === true),
    setup: () => ask('althar:workers-setup'),
    setUp: (target: SshHomeTarget, here: boolean) => ask('althar:workers-set-up', target, here),
    act: (action: WorkerSetupAction) => ask('althar:workers-setup-act', action),
    onSetup: (listener: (setup: WorkerSetup | null) => void) => {
      workerSetupListeners.add(listener)
      return () => {
        workerSetupListeners.delete(listener)
      }
    },
    agents: (ssh: string) => ask('althar:workers-agents', ssh),
    check: (ssh: string) => ask('althar:workers-check', ssh),
    reach: (ssh: string, workerId: string, addresses?: ReadonlyArray<string>) => ask('althar:workers-reach', ssh, workerId, addresses),
    signIn: (ssh: string, agent: string, way: 'browser' | 'device') => ask('althar:workers-sign-in', ssh, agent, way),
    signInAct: (action: { readonly paste: string } | { readonly cancel: true }) => ask('althar:workers-sign-in-act', action),
    onSignIn: (listener: (event: WorkerSignInEvent) => void) => {
      workerSignIns.add(listener)
      return () => {
        workerSignIns.delete(listener)
      }
    },
  } satisfies WorkersHost,
  homes: {
    state: () => ask('althar:homes-state'),
    list: () => ask('althar:homes-list'),
    pairingInfo: (code: string) => ask('althar:homes-pairing-info', code),
    pair: (code: string, name: string) => ask('althar:homes-pair', code, name),
    answerPermission: (answer: PermissionApproval) => ask('althar:homes-answer-permission', answer),
    enrollApprovalKey: () => ask('althar:homes-enroll-approval-key'),
    overview: () => ask('althar:homes-overview'),
    inspect: (target: SshHomeTarget) => ask('althar:homes-inspect', target),
    connect: (checkId: string, name: string) => ask('althar:homes-connect', checkId, name),
    save: (checkId: string, name: string) => ask('althar:homes-save', checkId, name),
    open: (id: string, projectId?: string) => ask('althar:homes-open', id, projectId),
    openApart: (id: string) => ask('althar:homes-open', id, undefined, false, true),
    openNew: (id: string) => ask('althar:homes-open', id, undefined, true),
    rename: (id: string, name: string) => ask('althar:homes-rename', id, name),
    relays: (names: ReadonlyArray<string>) => ask('althar:homes-relays', names),
    change: (id: string, checkId: string) => ask('althar:homes-change', id, checkId),
    forget: (id: string) => ask('althar:homes-forget', id),
    restore: (id: string) => ask('althar:homes-restore', id),
    report: (projects: ReadonlyArray<HomeProject>): void => say('althar:homes-report', projects),
    thisComputerServers: () => ask('althar:homes-this-computer-servers'),
    addThisComputerServers: (names: ReadonlyArray<string>, agents: ReadonlyArray<SyncedAgent>) =>
      ask('althar:homes-add-this-computer-servers', names, agents),
    thisComputerSkills: () => ask('althar:homes-this-computer-skills'),
    editors: () => ask('althar:homes-editors'),
    openInEditor: (editor: string, folder: string, file: string | null, line: number | null) =>
      ask('althar:homes-open-in-editor', editor, folder, file, line),
    cancelCheck: () => ask('althar:homes-cancel'),
    setup: () => ask('althar:homes-setup'),
    // Not where this build can't set a home up (the Flatpak): the dialog offers setting it up by hand instead.
    ...(process.argv.includes(NO_SETUP_ARG) ? {} : { setUp: (target: SshHomeTarget) => ask('althar:homes-set-up', target) }),
    setupAct: (action: SetupAction) => ask('althar:homes-setup-act', action),
    onSetup: (listener: (setup: HomeSetup | null) => void) => {
      setups.add(listener)
      return () => {
        setups.delete(listener)
      }
    },
    reconnect: () => ask('althar:homes-reconnect'),
    update: (accept?: string) => ask('althar:homes-update', accept),
    updateCheck: () => ask('althar:homes-update-check'),
    release: (fresh?: boolean) => ask('althar:homes-release', fresh === true),
    onState: (listener: (state: HomeState) => void) => {
      homeStates.add(listener)
      return () => {
        homeStates.delete(listener)
      }
    },
    onOpen: (listener: () => void) => {
      homeDialogs.add(listener)
      return () => {
        homeDialogs.delete(listener)
      }
    },
    onOverview: (listener: (overview: HomesOverview) => void) => {
      overviews.add(listener)
      return () => {
        overviews.delete(listener)
      }
    },
    onProject: (listener: (projectId: string) => void) => {
      projectShown.add(listener)
      if (pendingProject !== undefined) {
        listener(pendingProject)
        pendingProject = undefined
      }
      return () => {
        projectShown.delete(listener)
      }
    },
    onNewProject: (listener: () => void) => {
      newShown.add(listener)
      if (pendingNew) {
        listener()
        pendingNew = false
      }
      return () => {
        newShown.delete(listener)
      }
    },
  },
  // Which system it is, for the words the window uses (this Mac, this PC, this computer) and for its own chrome: on macOS the system draws the lights.
  platform: process.platform,
  // This app's version, as main handed it: what the window says of Althar itself, whichever home it's on.
  appVersion: appVersionFromArgs(process.argv),
  language: () => String(askNow('althar:language-now')),
  languages: (): ReadonlyArray<string> => {
    const offered = askNow('althar:languages-now')
    return Array.isArray(offered) ? offered.filter((one): one is string => typeof one === 'string') : []
  },
  startup: (stage: string, duration?: number): void => say('althar:startup', stage, duration),
  welcomeUsage: (...milestone: WelcomeMilestone): void => say('althar:welcome-usage', ...milestone),
  onStartupStage: (listener: (stage: StartupStage) => void): (() => void) => {
    startupStages.add(listener)
    listener(startupStage)
    return () => void startupStages.delete(listener)
  },
  // Usage data stays off while it is set, whatever its switch says; the switch shows so.
  doNotTrack: doNotTrack(process.env),
  // Work on main that isn't released yet, each off until it is; only a build from source can turn one on.
  features: {
    now: (): FeatureFlags => featureFlags,
    onChange: (listener: (flags: FeatureFlags) => void): (() => void) => {
      featureListeners.add(listener)
      return () => void featureListeners.delete(listener)
    },
    ...(handedFeatures.dev ? { set: (flag: FeatureFlag, on: boolean) => ask('althar:set-feature-flag', flag, on) } : {}),
  },
  window: (action: WindowAction): void => say('althar:window', action),
  // Which desktop, and where its window buttons go, in its own manner (ADR-098); absent on an edge page, which draws none.
  chrome: (): DesktopChrome | undefined => chrome,
  onChrome: (listener: (chrome: DesktopChrome) => void): (() => void) => {
    chromes.add(listener)
    return () => void chromes.delete(listener)
  },
  maximized: (): Promise<boolean> => ask('althar:maximized'),
  onMaximized: (listener: (maximized: boolean) => void): (() => void) => {
    maximized.add(listener)
    return () => void maximized.delete(listener)
  },
  fullScreen: (): Promise<boolean> => ask('althar:full-screen'),
  onFullScreen: (listener: (full: boolean) => void): (() => void) => {
    fullScreen.add(listener)
    return () => void fullScreen.delete(listener)
  },
  pickFolder: (purpose: 'project' | 'account' = 'project'): Promise<string | null> => ask('althar:pick-folder', purpose),
  pickFolders: (): Promise<ReadonlyArray<string>> => ask('althar:pick-folders'),
  pickPlace: (name: string): Promise<string | null> => ask('althar:pick-place', name),
  // Only a file the person dropped has a path; one the page made has none.
  grantDropped: (file: File): Promise<string | null> => {
    const path = webUtils.getPathForFile(file)
    return path === '' ? Promise.resolve(null) : ask('althar:grant-dropped', path)
  },
  // A file or folder added to a message: measured and granted by main; one the page made, as a pasted picture, has no path, and gets null.
  attach: (file: File) => {
    const path = webUtils.getPathForFile(file)
    return path === '' ? Promise.resolve(null) : ask('althar:attach', path)
  },
  // A dropped file's path on disk, which a terminal types; one the page made has none, and gets ''.
  pathOfFile: (file: File): string => webUtils.getPathForFile(file),
  // Pastes the clipboard where the window's focus is, as the Edit menu does: a terminal's own paste key. The page never reads the clipboard.
  paste: (): void => say('althar:paste'),
  // The files copied in the file manager, pasted into a message: as main reads them off the clipboard.
  attachPasted: () => ask('althar:attach-pasted'),
  appIcon: (): Promise<string | null> => ask('althar:app-icon'),
  setAppIcon: (icon: string): Promise<void> => ask('althar:set-app-icon', icon),
  preferences: () => ask('althar:preferences'),
  setPreference: <K extends PreferenceKey>(key: K, value: AppPreferences[K]): Promise<AppPreferences> =>
    ask('althar:set-preference', key, value),
  // Homes are still experimental: true for the one dialog in the profile that says it first.
  claimHomesExperimental: (): Promise<boolean> => ask('althar:claim-homes-experimental'),
  sounds: (): Promise<ReadonlyArray<string>> => ask('althar:sounds'),
  saveWorkerSnapshot: (request: { readonly projectId: string; readonly taskId: string }): Promise<void> =>
    ask('althar:save-worker-snapshot', request),
  editorPicture: (id: string): Promise<string | null> => ask('althar:editor-picture', id),
  savePicture: (address: string, name: string) => ask('althar:save-picture', address, name),
  findRepositories: () => ask('althar:find-repositories'),
  clonePlace: () => ask('althar:clone-place'),
  openFolderAccess: (): Promise<boolean> => ask('althar:open-folder-access'),
  pickClonePlace: () => ask('althar:pick-clone-place'),
  grantFound: (id: string): Promise<string | null> => ask('althar:grant-found', id),
  playSound: (name: string): Promise<void> => ask('althar:play-sound', name),
  edge: (): Promise<{ place: string; notch: boolean; platform: string; tray: boolean } | null> => ask('althar:edge'),
  setEdge: (place: string): Promise<void> => ask('althar:set-edge', place),
  edgeDrawn: (rect: { x: number; y: number; width: number; height: number }): void => say('althar:edge-drawn', rect),
  onEdgePointed: (listener: (on: boolean) => void): (() => void) => {
    pointing.add(listener)
    return () => void pointing.delete(listener)
  },
  edgeSize: (height: number): void => say('althar:edge-size', height),
  openInWindow: (threadId?: string): void => say('althar:edge-open', threadId ?? null),
  // Only text that looks like a token; anything else the person copied never reaches the page.
  clipboardToken: (): Promise<string | null> => ask('althar:clipboard-token'),
  update: {
    glance: () => ask('althar:update'),
    restart: (): Promise<boolean> => ask('althar:update-restart'),
    check: (): Promise<void> => ask('althar:update-check'),
    onChange: (listener: (glance: unknown) => void): (() => void) => {
      updating.add(listener)
      return () => void updating.delete(listener)
    },
  },
  ...(SPEECH.has(`${process.platform}-${process.arch}`)
    ? {
        dictation: {
          state: () => ask('althar:dictation-state'),
          allow: (): Promise<boolean> => ask('althar:dictation-allow'),
          download: (): Promise<void> => ask('althar:dictation-download'),
          cancel: (): Promise<void> => ask('althar:dictation-cancel'),
          remove: (): Promise<void> => ask('althar:dictation-remove'),
          prepare: (): Promise<void> => ask('althar:dictation-prepare'),
          transcribe: (samples: Float32Array, sampleRate: number): Promise<string> =>
            ask('althar:dictation-transcribe', samples, sampleRate),
          openSettings: (pane: 'privacy' | 'sound'): Promise<boolean> => ask('althar:dictation-settings', pane),
          onEvent: (listener: (event: unknown) => void): (() => void) => {
            dictating.add(listener)
            return () => void dictating.delete(listener)
          },
        },
      }
    : {}),
  onStoreFailed: (listener: (failure: StoreFailure) => void): (() => void) => {
    storeFailed.add(listener)
    if (storeFailure !== undefined) listener(storeFailure)
    return () => void storeFailed.delete(listener)
  },
  showBackup: (): Promise<void> => ask('althar:show-backup'),
  storage: {
    places: (): Promise<Record<string, string>> => ask('althar:storage-places'),
    show: (place: StoragePlace): Promise<void> => ask('althar:storage-show', place),
  },
  // Where new tasks' folders go (DEV-145): read, another from the system's picker, back to the default, and shown in the file manager.
  taskFolders: {
    read: () => ask('althar:task-folders'),
    choose: () => ask('althar:choose-task-folders'),
    useDefault: () => ask('althar:default-task-folders'),
    show: (): Promise<void> => ask('althar:show-task-folders'),
  },
  tryAgain: (): Promise<void> => ask('althar:try-again'),
  // Report a problem (DEV-61): the page's dialog opens, about what it was asked from; main takes the screenshot as it opens, gathers the rest, and sends or saves it.
  reportProblem: (about: ProblemAbout): void => reportAsked(about),
  report: {
    open: (context: ReportContext) => ask('althar:report-open', context),
    preview: (reportId: string) => ask('althar:report-preview', reportId),
    send: (reportId: string, choices: ReportChoices) => ask('althar:report-send', reportId, choices),
    close: (reportId: string): void => say('althar:report-close', reportId),
    onAsked: (listener: (about: ProblemAbout) => void): (() => void) => {
      reporting.add(listener)
      return () => void reporting.delete(listener)
    },
  },
  // Quit with work under way: what it would stop, as main asks; the answer is quit, background or cancel.
  quit: {
    onAsk: (listener: (question: unknown) => void): (() => void) => {
      quitAsked.add(listener)
      if (quitQuestion !== null) listener(quitQuestion)
      return () => void quitAsked.delete(listener)
    },
    answer: (answer: QuitAnswer): void => say('althar:quit-answer', answer),
  },
  // The pages beside the conversations: each by its owner, a task's id or a project's (ADR-100).
  computer: {
    states: (): Promise<ReadonlyArray<ComputerState>> => ask('althar:computer-states'),
    allow: (task: string, decision: ComputerDecision): Promise<boolean> => ask('althar:computer-allow', task, decision),
    control: (task: string, action: 'pause' | 'resume' | 'stop'): Promise<boolean> => ask('althar:computer-control', task, action),
    subscribe: (listener: (state: ComputerState) => void): (() => void) => {
      computerStates.add(listener)
      return () => void computerStates.delete(listener)
    },
  },
  pages: {
    open: (owner: string, address: string, run?: Omit<PageRun, 'projectId'>) =>
      run === undefined ? ask('althar:page-open', owner, address) : ask('althar:page-open', owner, address, run),
    states: () => ask('althar:pages-states'),
    show: (owner: string, panel: { x: number; y: number; width: number; height: number } | null, where?: 'beside' | 'tab'): void =>
      say('althar:page-show', owner, panel, where),
    move: (owner: string, move: PageMove): Promise<void> => ask('althar:page-move', owner, move),
    viewport: (owner: string, viewport: Viewport): Promise<void> => ask('althar:page-viewport', owner, viewport),
    point: (owner: string) => ask('althar:page-point', owner),
    stopPointing: (owner: string): Promise<void> => ask('althar:page-stop-pointing', owner),
    pins: (owner: string, pins: ReadonlyArray<PagePin>): Promise<{ address: string; found: ReadonlyArray<number> } | null> =>
      ask('althar:page-pins', owner, pins),
    find: (owner: string, selector: string, address: string) => ask('althar:page-find', owner, selector, address),
    still: (owner: string): Promise<string | null> => ask('althar:page-still', owner),
    cover: (owner: string, covered: boolean): Promise<void> => ask('althar:page-cover', owner, covered),
    outside: (owner: string, what: 'page' | 'download'): Promise<void> => ask('althar:page-outside', owner, what),
    dismiss: (owner: string): Promise<void> => ask('althar:page-dismiss', owner),
    close: (owner: string): Promise<void> => ask('althar:page-close', owner),
    clear: (owner: string): Promise<void> => ask('althar:page-clear', owner),
    clearAll: (): Promise<void> => ask('althar:pages-clear'),
    onState: (listener: (state: PageState) => void): (() => void) => {
      paging.add(listener)
      return () => void paging.delete(listener)
    },
    onKey: (listener: (owner: string, key: PageKey) => void): (() => void) => {
      pageKeys.add(listener)
      return () => void pageKeys.delete(listener)
    },
    onClosed: (listener: (owner: string) => void): (() => void) => {
      pagesClosed.add(listener)
      return () => void pagesClosed.delete(listener)
    },
    onOpened: (listener: (owner: string) => void): (() => void) => {
      pagesOpened.add(listener)
      return () => void pagesOpened.delete(listener)
    },
  },
  // The HTML canvases beside the conversations: each by the thread it is beside, at a version's address (ADR-104).
  canvases: {
    show: (
      threadId: string,
      target: { projectId: string; canvasId: string; version: number; manifest: string; boards?: boolean },
      panel: { x: number; y: number; width: number; height: number } | null,
    ): void => say('althar:canvas-show', threadId, target, panel),
    close: (threadId: string): void => say('althar:canvas-close', threadId),
    reload: (threadId: string): void => say('althar:canvas-reload', threadId),
    still: (threadId: string): Promise<string | null> => ask('althar:canvas-still', threadId),
    cover: (threadId: string, covered: boolean): Promise<void> => ask('althar:canvas-cover', threadId, covered),
    ground: (threadId: string, change: GroundChange): void => say('althar:canvas-ground', threadId, change),
    chip: (threadId: string, chip: { readonly title: string; readonly comment: boolean } | null): void =>
      say('althar:canvas-chip', threadId, chip),
    pins: (threadId: string, pins: ReadonlyArray<GroundPin>): Promise<ReadonlyArray<number> | null> =>
      ask('althar:canvas-pins', threadId, pins),
    find: (threadId: string, part: { page: string; board: string; selector: string }): Promise<CanvasPointed | null> =>
      ask('althar:canvas-find', threadId, part),
    clear: (threadId: string): void => say('althar:canvas-clear', threadId),
    picture: (manifest: string): Promise<string | null> => ask('althar:canvas-picture', manifest),
    forget: (projectId: string, canvasId: string): void => say('althar:canvas-forget', projectId, canvasId),
    onGround: (listener: (threadId: string, news: CanvasGroundNews) => void): (() => void) => {
      canvasGround.add(listener)
      return () => void canvasGround.delete(listener)
    },
    download: (request: CanvasDownload): Promise<CanvasDownloaded> => ask('althar:canvas-download', request),
  },
  // What the page couldn't handle, for main's log: its message and stack, nothing else.
  logError: (error: { kind: 'error' | 'rejection'; message: string; stack: string; source?: string }): void =>
    say('althar:window-error', error),
  // What made the page slow, for main's log: its long frames and slow presses, by what they were on, never what it shows.
  logFrames: (frames: SlowFrames): void => say('althar:window-frames', frames),
  onOpen: (listener: (threadId: string, asked: boolean) => void): (() => void) => {
    opening.add(listener)
    if (pending !== undefined) {
      listener(pending.threadId, pending.asked)
      pending = undefined
    }
    return () => void opening.delete(listener)
  },
  onLink: (listener: (link: AppLink, hunt?: LinkHunt) => void): (() => void) => {
    linking.add(listener)
    for (const [link, hunt] of linksHeld.splice(0)) listener(link, hunt)
    return () => void linking.delete(listener)
  },
  linkMissed: (
    hunt: number,
    task: string,
    project: string | null,
    tried: ReadonlyArray<string>,
    unreached: boolean,
    unsearched: boolean,
  ): void => say('althar:link-missed', hunt, task, project, tried, unreached, unsearched),
  linkFound: (hunt: number): Promise<boolean> => ask('althar:link-found', hunt),
} satisfies Host)
