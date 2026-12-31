import type { AppLink, CanvasDownload, CanvasDownloaded, LinkHunt, PermissionApproval, SyncedAgent } from '@althar/contracts'
import type { ComputerDecision, ComputerState } from '@althar/runtime/computerBridge'

import type {
  CheckedWorkspace,
  WorkspaceProject,
  WorkspaceSetup,
  WorkspacesOverview,
  WorkspaceState,
  WorkspaceUpdateCheck,
  WorkspaceUpdated,
} from '../workspaces/workspaces'
import type {
  HostReleaseNews,
  OwnSkill,
  PairingInfo,
  RemoteWorkspace,
  ServerHere,
  SetupAction,
  SetupTarget,
  SshWorkspaceTarget,
  WslFolder,
  WslLook,
} from '../workspaces/workspaces'
import type { AppPreferences, PreferenceKey, TaskFolders, TaskFoldersRefusal } from '../main/preferences/appPreferences'
import type { FeatureFlag, FeatureFlags, FeaturesHanded } from '../main/preferences/featureFlags'
import type { Rect, Viewport } from '../main/browser/devices'
import type { PageKey, PageMove, PagePin, PageRun, PageState, Pointed } from '../main/browser/page'
import type { CanvasGroundNews, CanvasPointed } from '../main/canvases/boards'
import type { CanvasTarget } from '../main/canvases/views'
import type { PictureSaved } from '../main/places/savePicture'
import type { DesktopChrome } from '../main/windows/desktop'
import type { SpeechMessage } from '../main/system/dictation'
import type { NotificationsState } from '../main/attention/notify'
import type { QuitAnswer, QuitQuestion } from '../main/quit/quitWork'
import type { Opened, ReportChoices, ReportContext, ReportPreview, Sent } from '../main/report/bundle'
import type { UpdateGlance } from '../main/updates/updates'
import type { GroundChange, GroundPin } from '../overlay/ground'
import type { DictationState, FoundRepositories, StoragePlace, StoreFailure } from '../renderer/data/Services'
import type { WelcomeMilestone, WindowAction, WindowError } from '../renderer/data/Services'
import type { Attached } from '../renderer/shared/items/files'
import type { SlowFrames } from '../renderer/shared/window/frames'
import type { StartupStage } from '../startup/startup'
import type { WorkerCheck, WorkerReachFound, WorkerReleaseState, WorkerSetup, WorkerSetupAction } from '../workspaces/workers'
import type { WorkerSignInEvent } from '../workspaces/workers'

/*
 * Every channel between the window and the main process, one entry each: its
 * name, what it carries and what it answers. The preload sends and hears on
 * them only through its end (preload/ipc.ts), and main only through its own
 * (main/ipc/ipc.ts), so a channel this doesn't name can't be used, nor one used
 * with the wrong shape, nor answered with one. Main receives what a window
 * sends unchecked, as anything from another process is, and reads each
 * argument itself; the window trusts main's. tests/channels/channels.test.ts holds
 * both sides to it. The edge's pages share the window's preload, so they
 * share its channels too.
 */

/** What the window asks of the main process, and what main answers (`invoke`, `handle`). */
export interface Asks {
  // Adding a worker over SSH, from Settings › Computers (workspaces/workerMain.ts).
  'althar:workers-release': (fresh: boolean) => WorkerReleaseState
  'althar:workers-setup': () => WorkerSetup | null
  'althar:workers-set-up': (target: SshWorkspaceTarget, here: boolean) => void
  'althar:workers-setup-act': (action: WorkerSetupAction) => void
  'althar:workers-agents': (ssh: string) => WorkerCheck['agents']
  'althar:workers-check': (ssh: string) => WorkerCheck['sandbox'] | null
  'althar:workers-reach': (ssh: string, workerId: string, addresses?: ReadonlyArray<string>) => WorkerReachFound
  'althar:workers-sign-in': (ssh: string, agent: string, way: 'browser' | 'device') => void
  'althar:workers-sign-in-act': (action: { readonly paste: string } | { readonly cancel: true }) => void

  // Workspaces, and the window's own (workspaces/main.ts).
  'althar:workspaces-state': () => WorkspaceState
  'althar:workspaces-list': () => ReadonlyArray<RemoteWorkspace>
  'althar:workspaces-pairing-info': (code: string) => PairingInfo
  'althar:workspaces-pair': (code: string, name: string) => void
  'althar:workspaces-answer-permission': (answer: PermissionApproval) => void
  'althar:workspaces-enroll-approval-key': () => void
  'althar:workspaces-overview': () => WorkspacesOverview
  'althar:workspaces-inspect': (target: SetupTarget) => CheckedWorkspace
  /** A checked workspace, saved and opened: on New project with a WSL folder picked there, by its id, where one is given. */
  'althar:workspaces-connect': (checkId: string, name: string, folder?: string) => void
  /** WSL on this PC and its distros, read afresh where asked: on Windows alone. */
  'althar:workspaces-wsl': (fresh: boolean) => WslLook
  'althar:workspaces-save': (checkId: string, name: string) => void
  /** A workspace's window, opened or brought forward: on one of its projects, or on New project (`fresh`). */
  /** A workspace, in the place of the window that asks, or `apart` in a window of its own (main/windows/windows.ts). */
  /** On New project with a WSL folder picked there, by its id, where one is given: in its distro's workspace only. */
  'althar:workspaces-open': (id: string, projectId?: string, fresh?: boolean, apart?: boolean, folder?: string) => void
  'althar:workspaces-rename': (id: string, name: string) => void
  // The window's workspace's relay names, as it said them connecting: kept with it, to reach it from anywhere.
  'althar:workspaces-relays': (names: ReadonlyArray<string>) => void
  'althar:workspaces-change': (id: string, checkId: string) => void
  'althar:workspaces-forget': (id: string) => void
  'althar:workspaces-restore': (id: string) => void
  'althar:workspaces-cancel': () => void
  'althar:workspaces-setup': () => WorkspaceSetup | null
  'althar:workspaces-set-up': (target: SetupTarget) => void
  'althar:workspaces-setup-act': (action: SetupAction) => void
  'althar:workspaces-reconnect': () => void
  'althar:workspaces-update': (accept?: string) => WorkspaceUpdated
  'althar:workspaces-update-check': () => WorkspaceUpdateCheck
  'althar:workspaces-release': (fresh: boolean) => HostReleaseNews
  /**
   * This computer's own MCP servers, by name and the variables each reads, and the skills the person added here from
   * GitHub, for a window on another workspace to offer there; main adds the servers itself, once the person says so in a
   * dialog of the system's (workspaces/servers.ts), and says what went wrong with any, or that they said no.
   */
  'althar:workspaces-this-computer-servers': () => ReadonlyArray<ServerHere>
  'althar:workspaces-add-this-computer-servers': (
    names: ReadonlyArray<string>,
    agents: ReadonlyArray<SyncedAgent>,
  ) => { readonly cancelled?: boolean; readonly failed: ReadonlyArray<string> }
  'althar:workspaces-this-computer-skills': () => ReadonlyArray<OwnSkill>
  /**
   * This computer's editors that open a folder over SSH, for a window on a workspace reached over SSH; none otherwise. Opening
   * one on a place on the home (`PlaceInTask`, `PlaceOfCode`) at a line, through the workspace's SSH: whether it went.
   */
  'althar:workspaces-editors': () => ReadonlyArray<{ readonly id: string; readonly name: string }>
  'althar:workspaces-open-in-editor': (editor: string, folder: string, file: string | null, line: number | null) => boolean

  /**
   * A window has the task a link names, in the look numbered `hunt`: whether that look is still the one being made, and so the
   * window is brought forward and opens it. A newer link's look has taken over where it isn't.
   */
  'althar:link-found': (hunt: number) => boolean

  // The window itself.
  'althar:maximized': () => boolean
  /** Whether the window is in full screen, where macOS draws no traffic lights. */
  'althar:full-screen': () => boolean

  // Folders and files, each handed back as a grant the runtime knows it by; the window never handles a path.
  'althar:pick-folder': (purpose: 'project' | 'account') => string | null
  'althar:pick-folders': () => ReadonlyArray<string>
  'althar:pick-place': (name: string) => string | null
  /** A folder dropped on the window, by the path the preload read from the drop. */
  'althar:grant-dropped': (path: string) => string | null
  /**
   * A folder picked or dropped in a WSL distro, by the grant it was given: its distro, name and where it is there, for New
   * project to offer as a project in that distro; null for one that isn't in a distro.
   */
  'althar:wsl-folder': (grant: string) => WslFolder | null
  /** A file or folder added to a message, by the path the preload read from it. */
  'althar:attach': (path: string) => Attached | null
  'althar:attach-pasted': () => ReadonlyArray<Attached>
  'althar:find-repositories': () => FoundRepositories
  'althar:grant-found': (id: string) => string | null
  'althar:clone-place': () => { readonly grant: string; readonly where: string } | null
  'althar:pick-clone-place': () => { readonly grant: string; readonly where: string } | null
  'althar:open-folder-access': () => boolean
  /** A picture in a thread, its full-size original by its address (`althar-picture://`, or its own bytes as `data:image/…`), saved where the person chooses, on a name made from `name` (places/savePicture.ts). */
  'althar:save-picture': (address: string, name: string) => PictureSaved

  // A store the runtime can't serve, and where Althar keeps its data and new tasks' folders.
  'althar:try-again': () => void
  'althar:show-backup': () => void
  'althar:storage-places': () => Record<StoragePlace, string>
  'althar:storage-show': (place: StoragePlace) => void
  /** Opens the licences of what Althar is made with, in a package, which carries them (places/licences.ts). */
  'althar:licences': () => void
  'althar:task-folders': () => TaskFolders
  'althar:choose-task-folders': () => TaskFolders | TaskFoldersRefusal | null
  'althar:default-task-folders': () => TaskFolders
  'althar:show-task-folders': () => void

  // The app's own preferences, its icon, its sounds and the clipboard.
  'althar:preferences': () => AppPreferences
  'althar:set-preference': (key: PreferenceKey, value: AppPreferences[PreferenceKey]) => AppPreferences
  'althar:claim-homes-experimental': () => boolean
  /** Whether the system refused to keep this computer awake when last asked, said beside the setting (attention/awake.ts). */
  'althar:awake-refused': () => boolean
  /** A feature flag turned on or off, from the Feature flags menu: answered only in a build from source (featureFlags.ts). */
  'althar:set-feature-flag': (flag: FeatureFlag, on: boolean) => FeatureFlags
  'althar:app-icon': () => string | null
  'althar:set-app-icon': (icon: string) => void
  'althar:editor-picture': (id: string) => string | null
  'althar:sounds': () => ReadonlyArray<string>
  'althar:play-sound': (name: string) => void
  'althar:clipboard-token': () => string | null
  'althar:save-worker-snapshot': (request: { readonly projectId: string; readonly taskId: string }) => void

  // Updates, and the edge of the screen.
  'althar:update': () => UpdateGlance | null
  'althar:update-restart': () => boolean
  'althar:update-check': () => void
  'althar:edge': () => { readonly place: string; readonly notch: boolean; readonly platform: string; readonly tray: boolean } | null
  'althar:set-edge': (place: string) => void

  // Notifications, for Settings (attention/attention.ts): whether the system shows them, a test, and its settings for them.
  'althar:notifications-state': () => NotificationsState
  'althar:notifications-test': () => void
  'althar:notifications-settings': () => boolean

  // Dictation (dictation.ts).
  'althar:dictation-state': () => DictationState
  'althar:dictation-allow': () => boolean
  'althar:dictation-download': () => void
  'althar:dictation-cancel': () => void
  'althar:dictation-remove': () => void
  'althar:dictation-prepare': () => void
  'althar:dictation-transcribe': (samples: Float32Array, sampleRate: number) => string
  'althar:dictation-settings': (pane: 'privacy' | 'sound') => boolean

  // Report a problem (report/reports.ts).
  'althar:report-open': (context: ReportContext) => Opened
  'althar:report-preview': (reportId: string) => ReportPreview
  'althar:report-send': (reportId: string, choices: ReportChoices) => Sent

  // Computer use (computer/ipc.ts).
  'althar:computer-states': () => ReadonlyArray<ComputerState>
  'althar:computer-allow': (task: string, decision: ComputerDecision) => boolean
  'althar:computer-control': (task: string, action: 'pause' | 'resume' | 'stop') => boolean

  // The pages beside the conversations, each by its owner (browser/ipc.ts).
  'althar:page-open': (owner: string, address: string, run?: Omit<PageRun, 'projectId'>) => PageState | null
  'althar:pages-states': () => ReadonlyArray<PageState>
  'althar:page-move': (owner: string, move: PageMove) => void
  'althar:page-viewport': (owner: string, viewport: Viewport) => void
  'althar:page-point': (owner: string) => Pointed | null
  'althar:page-stop-pointing': (owner: string) => void
  'althar:page-pins': (
    owner: string,
    pins: ReadonlyArray<PagePin>,
  ) => { readonly address: string; readonly found: ReadonlyArray<number> } | null
  'althar:page-find': (owner: string, selector: string, address: string) => Pointed | null
  'althar:page-still': (owner: string) => string | null
  'althar:page-cover': (owner: string, covered: boolean) => void
  'althar:page-outside': (owner: string, what: 'page' | 'download') => void
  'althar:page-dismiss': (owner: string) => void
  'althar:page-close': (owner: string) => void
  'althar:page-clear': (owner: string) => void
  'althar:pages-clear': () => void

  // The canvases beside the conversations, each by the thread it is beside (canvases/ipc.ts).
  'althar:canvas-still': (threadId: string) => string | null
  'althar:canvas-cover': (threadId: string, covered: boolean) => void
  'althar:canvas-pins': (threadId: string, pins: ReadonlyArray<GroundPin>) => ReadonlyArray<number> | null
  'althar:canvas-find': (threadId: string, part: { page: string; board: string; selector: string }) => CanvasPointed | null
  'althar:canvas-picture': (manifest: string) => string | null
  'althar:canvas-download': (request: CanvasDownload) => CanvasDownloaded
}

/**
 * What the preload reads of the main process at once as each page loads, before its first frame (`sendSync`, `on` with
 * `returnValue`): only what that frame must have right, and main answers from what it holds, never waiting.
 */
export interface Reads {
  /** The feature flags as they stand now, and whether this is a build from source, which may change them (featureFlags.ts). */
  'althar:features-now': () => FeaturesHanded
  /** The locale the main process's words are in, for the page's own (preferences/language.ts). */
  'althar:language-now': () => string
  /** The languages the person can choose, by tag: Settings lists them once there are two (preferences/language.ts). */
  'althar:languages-now': () => ReadonlyArray<string>
}

/** What the window tells the main process, which answers nothing (`send`, `on`). */
export interface Says {
  /** A step of the window's start, for main's log; how long it took, where it says. */
  'althar:startup': (stage: string, duration?: number) => void
  'althar:welcome-usage': (...milestone: WelcomeMilestone) => void
  /** The window's own buttons. */
  'althar:window': (action: WindowAction) => void
  /** A terminal's paste key: the clipboard pasted where the window's focus is. */
  'althar:paste': () => void
  'althar:workspaces-report': (projects: ReadonlyArray<WorkspaceProject>) => void
  /** A task a link names isn't on the workspace the window is on: main asks the window of the next workspace, with the workspaces already asked. */
  'althar:link-missed': (
    hunt: number,
    task: string,
    project: string | null,
    tried: ReadonlyArray<string>,
    unreached: boolean,
    unsearched: boolean,
  ) => void
  // From the edge's pages: where the island draws, how tall the menu bar's sheet is, and what to open in the window.
  'althar:edge-drawn': (rect: Rect) => void
  'althar:edge-size': (height: number) => void
  'althar:edge-open': (threadId: string | null) => void
  'althar:report-close': (reportId: string) => void
  'althar:quit-answer': (answer: QuitAnswer) => void
  /** Sent every frame while the person drags the workbench's edge. */
  'althar:page-show': (owner: string, panel: Rect | null, where?: 'beside' | 'tab') => void
  'althar:canvas-show': (threadId: string, target: CanvasTarget, panel: Rect | null) => void
  'althar:canvas-close': (threadId: string) => void
  'althar:canvas-reload': (threadId: string) => void
  'althar:canvas-ground': (threadId: string, change: GroundChange) => void
  'althar:canvas-chip': (threadId: string, chip: { readonly title: string; readonly comment: boolean } | null) => void
  'althar:canvas-clear': (threadId: string) => void
  'althar:canvas-forget': (projectId: string, canvasId: string) => void
  // For main's log, and crash reports: what the page couldn't handle, and what made it slow.
  'althar:window-error': (error: WindowError) => void
  'althar:window-frames': (frames: SlowFrames) => void
}

/** What the main process tells the window (`webContents.send`, `on`). */
export interface Tells {
  /** The window's port to its runtime, local or a workspace's, in the message's ports: once each page load. */
  'althar:port': () => void
  'althar:startup-stage': (stage: StartupStage) => void
  /** A store the runtime can't serve, in place of a port. */
  'althar:store-failed': (failure: StoreFailure) => void
  /** A thread to open: a notification clicked, or a prompt it raised itself (`asked`). */
  'althar:open': (threadId: string, asked: boolean) => void
  /**
   * A link that opens Althar, as main read it, or why it can't be opened: a project with a task drafted (althar://new), or a
   * task (althar://task). A task's, on a home, comes with where it has been looked for.
   */
  'althar:link': (link: AppLink, hunt?: LinkHunt) => void
  'althar:maximized': (maximized: boolean) => void
  'althar:full-screen': (full: boolean) => void
  /** The desktop the window sits on, as it changes; nothing where main doesn't know it yet. */
  'althar:chrome': (chrome: DesktopChrome | undefined) => void
  /** Report a problem, asked from Help in the app's menu. */
  'althar:report': () => void
  'althar:quit-ask': (question: QuitQuestion | null) => void
  'althar:update': (glance: UpdateGlance) => void
  /** Whether the system refused to keep this computer awake, as that changes. */
  'althar:awake-refused': (refused: boolean) => void
  /** The app's own preferences, as a change to one was kept, made in any window (preferences/heldPreferences.ts). */
  'althar:preferences-kept': (now: AppPreferences) => void
  /** The feature flags, as one changed in any window (featureFlags.ts): a build from source's only. */
  'althar:feature-flags': (flags: FeatureFlags) => void
  /** How the speech model's download goes, as the speech process says it. */
  'althar:dictation': (event: SpeechMessage) => void
  /** Whether the system shows Althar's notifications, as a notification says it changed. */
  'althar:notifications': (state: NotificationsState) => void
  /** Whether the pointer is on the island. */
  'althar:edge-pointed': (on: boolean) => void
  'althar:computer-state': (state: ComputerState) => void
  'althar:page': (state: PageState) => void
  'althar:page-key': (owner: string, key: PageKey) => void
  'althar:page-opened': (owner: string) => void
  'althar:page-closed': (owner: string) => void
  'althar:canvas-ground': (threadId: string, news: CanvasGroundNews) => void
  // Workspaces: the window's own, Manage workspaces asked from the menu, and every workspace as it changes.
  'althar:workspace-state': (state: WorkspaceState) => void
  'althar:workspaces-open': () => void
  'althar:workspaces-overview': (overview: WorkspacesOverview) => void
  'althar:workspaces-project': (projectId: string) => void
  /** With a folder of the workspace's computer picked there, by its path, where one is given (a WSL folder picked on this PC). */
  'althar:workspaces-new-project': (folder?: string) => void
  'althar:workspace-setup': (setup: WorkspaceSetup | null) => void
  'althar:worker-setup': (setup: WorkerSetup | null) => void
  'althar:worker-sign-in': (event: WorkerSignInEvent) => void
}

/** What a channel carries, as the side that sends it gives it. */
export type CarriedBy<Channel> = Channel extends (...args: infer Args) => unknown ? Args : never

/** What a channel answers. */
export type AnswerOf<Channel> = Channel extends (...args: never) => infer Answer ? Answer : never

/** What a channel carries as the main process receives it from a window: each argument as it came, unchecked. */
export type Unchecked<Channel> = Channel extends (...args: infer Args) => unknown ? { [K in keyof Args]?: unknown } : never
