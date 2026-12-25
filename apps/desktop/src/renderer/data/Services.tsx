import type { StartupStage } from '../../startup/startup'
import type { WorkspacesHost, WslFolder } from '../../workspaces/workspaces'
import type { WorkersHost } from '../../workspaces/workers'
import { type QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { createContext, type ReactNode, useContext, useEffect, useEffectEvent } from 'react'

import type { AppLink, CanvasDownload, CanvasDownloaded, LinkHunt, WatchEvent } from '@althar/contracts'
import type { ComputerDecision, ComputerState } from '@althar/runtime/computerBridge'

import type { AppPreferences, PreferenceKey, TaskFolders, TaskFoldersRefusal } from '../../main/preferences/appPreferences'
import type { FeatureFlag, FeatureFlags } from '../../main/preferences/featureFlags'
import type { Viewport } from '../../main/browser/devices'
import type { PageKey, PageMove, PagePin, PageRun, PageState, Pointed } from '../../main/browser/page'
import type { CanvasGroundNews, CanvasPointed } from '../../main/canvases/boards'
import type { GroundChange, GroundPin } from '../../overlay/ground'
import type { DesktopChrome } from '../../main/windows/desktop'
import type { PictureSaved } from '../../main/places/savePicture'
import type { Opened, ReportChoices, ReportContext, ReportPreview, Sent } from '../../main/report/bundle'
import type { UpdateGlance } from '../../main/updates/updates'
import type { NotificationsState } from '../../main/attention/notify'

import type { Attached } from '../shared/items/files'
import type { SlowFrames } from '../shared/window/frames'
import type { Client } from './client'
import type { Feed } from './feed'
import type { Synced } from './synced'

/*
 * What the view models reach through React: the runtime's client, the
 * window's cache of what it read and its watch on what changes, and the few
 * things only the host can do, such as opening the folder picker. Tests give
 * fakes of the client and the host.
 */

/** Where dictation stands, as the main process reads it. */
export interface DictationState {
  /** The system it runs on, for the words that name its settings. */
  readonly platform: string
  /** Whether the system lets Althar use the microphone: yes, it would ask first (macOS, once), or it said no. */
  readonly microphone: 'granted' | 'ask' | 'denied'
  /** The speech model: all here and checked, or how much of it is, in bytes; and whether it is coming down now. */
  readonly model: {
    readonly name: string
    readonly ready: boolean
    readonly got: number
    readonly size: number
    readonly downloading: boolean
  }
  /** Whether the system has settings Althar can open (macOS and Windows). */
  readonly settings: boolean
}

/** Why the model's download stopped short. */
export type DownloadStop =
  | { readonly reason: 'network' }
  | { readonly reason: 'corrupt' }
  | { readonly reason: 'space'; readonly need: number; readonly free: number }

/** How the model's download goes, as every window hears it. */
export type DictationEvent =
  | { readonly type: 'progress'; readonly got: number; readonly size: number }
  | { readonly type: 'downloaded' }
  | { readonly type: 'stopped'; readonly stop: DownloadStop; readonly got: number; readonly size: number }
  | { readonly type: 'cancelled' }
  /** The model was removed from this computer. */
  | { readonly type: 'removed' }

/** Dictation, through the main process: the microphone's permission, the speech model, and writing down what was said (ADR-017). */
export interface DictationHost {
  readonly state: () => Promise<DictationState>
  /** Asks the system for the microphone where it asks; whether it may be used. */
  readonly allow: () => Promise<boolean>
  /** Starts bringing the model down, or carries on from where it stopped. How it goes comes as events. */
  readonly download: () => Promise<void>
  /** Stops the download and keeps nothing of it. */
  readonly cancel: () => Promise<void>
  /** Removes the model from this computer, to free its space; the next dictation brings it down again. */
  readonly remove: () => Promise<void>
  /** Loads the model, so the first words are written down without the wait. */
  readonly prepare: () => Promise<void>
  /** What was said, as text: 16 kHz mono samples, or whatever rate they were recorded at. */
  readonly transcribe: (samples: Float32Array, sampleRate: number) => Promise<string>
  /** Opens the system's microphone privacy or sound settings; false where there are none to open. */
  readonly openSettings: (pane: 'privacy' | 'sound') => Promise<boolean>
  readonly onEvent: (listener: (event: unknown) => void) => () => void
}

/** Whether the system shows Althar's notifications, through the main process (DEV-142), for Settings › Notifications. */
export interface NotificationsHost {
  /** As far as the system has said: each notification says whether it was shown, since no system lets Althar ask. */
  readonly state: () => Promise<NotificationsState>
  /** Shows a notification now, as Althar's would: what becomes of it says whether they're on. */
  readonly test: () => Promise<void>
  /** Opens the system's notification settings; false where there are none to open. */
  readonly openSettings: () => Promise<boolean>
  /** Calls `listener` as what the system said changes, until the returned function is called. */
  readonly onChange: (listener: (state: NotificationsState) => void) => () => void
}

/** Updates, through the main process (ADR-024): an update ready to install, and restarting into it. */
export interface UpdateHost {
  /** What the window shows of the update; null where the app doesn't update, as in development. */
  readonly glance: () => Promise<UpdateGlance | null>
  /** Restarts into the update, at the person's word; false where it won't, as while work runs. */
  readonly restart: () => Promise<boolean>
  /** Checks for a newer version now, as the app menu's Check for Updates… does: a dialog says what it found. */
  readonly check?: () => Promise<void>
  /** Calls `listener` with the update as it changes, until the returned function is called. */
  readonly onChange: (listener: (glance: unknown) => void) => () => void
}

/** Keeping this computer awake while work runs: whether the system refused it, for the line beside the setting. */
export interface AwakeHost {
  /** Whether the system refused to hold this computer awake when last asked; false until it does. */
  readonly refused: () => Promise<boolean>
  /** Calls `listener` as that changes, until the returned function is called. */
  readonly onRefused: (listener: (refused: boolean) => void) => () => void
}

/** Quit with work under way (DEV-118): the main process asks what to do, and hears the answer. */
export interface QuitHost {
  /** Calls `listener` with what quitting would stop, or null once it is answered, until the returned function is called. */
  readonly onAsk: (listener: (question: unknown) => void) => () => void
  readonly answer: (answer: 'quit' | 'background' | 'cancel') => void
}

/**
 * What the window's own buttons ask the main process to do where the system draws none (window-chrome); and `back`, a
 * workspace's window giving its place back to the window parked behind it, the one it came from, or closing where none is
 * (main/windows/windowPlaces.ts).
 */
export type WindowAction = 'close' | 'minimize' | 'toggle-maximize' | 'back'

/**
 * What only the app's main process can do. The window never handles a path:
 * the main process shows the picker, or is told what was dropped, and hands
 * back a grant the runtime knows the folder by.
 */
/** The repositories found on this computer, as main reads them: each by an id it grants by, never by its path. */
export interface FoundRepositories {
  /** The places looked in, as the person knows them: ~/Projects. */
  readonly lookedIn: ReadonlyArray<string>
  readonly repositories: ReadonlyArray<{
    readonly id: string
    readonly name: string
    /** Where it is, as the person knows the place: ~/Projects/kestrel. */
    readonly where: string
    readonly branch: string | null
    /** When it was last worked on, in ms since the epoch. */
    readonly worked: number
  }>
}

/**
 * A store the runtime can't serve, as main says: an update that couldn't move it (what stopped, and the copy from before it where the
 * person knows the place), or a profile another Althar or the command line has open (`held`); and what was said.
 */
export type StoreFailure =
  | {
      readonly stopped: 'moving' | 'copying'
      /** `~/Library/Application Support/Althar/backups/…`; null where no copy was made. */
      readonly backup: string | null
      readonly reason: string
    }
  | { readonly stopped: 'held'; readonly backup: null; readonly reason: string }

/**
 * What a problem the person reports is about, so the report carries it: an
 * update that couldn't move the store, with what stopped it; asked for from
 * the menu or Settings, about wherever they are; or a step or task that
 * couldn't go on, by its ids and in a few words.
 */
export type ProblemAbout =
  | { readonly kind: 'update'; readonly reason: string }
  | { readonly kind: 'asked'; readonly from: 'menu' | 'settings' }
  | {
      readonly kind: 'failed'
      readonly taskId: string
      readonly projectId: string | null
      readonly threadId: string | null
      /** In a few words: "Stuck: Implement". */
      readonly what: string
    }

/** Report a problem, through the main process (DEV-61): it takes the screenshot, gathers what goes, and sends or saves it. */
export interface ReportHost {
  /** Opens a report from where the person is, taking the window's picture before the dialog draws over it. */
  readonly open: (context: ReportContext) => Promise<Opened>
  /** What goes with it, once gathered, for See what's sent. */
  readonly preview: (reportId: string) => Promise<ReportPreview>
  readonly send: (reportId: string, choices: ReportChoices) => Promise<Sent>
  /** The report is done with: what was gathered for it goes. */
  readonly close: (reportId: string) => void
  /** Calls `listener` with what each report asked for is about, from `reportProblem` or the menu, until the returned function is called. */
  readonly onAsked: (listener: (about: ProblemAbout) => void) => () => void
}

/** An error the page didn't handle, for main's log. */
export interface WindowError {
  readonly kind: 'error' | 'rejection'
  readonly message: string
  readonly stack: string
  readonly source?: string
}

/** A place Althar keeps data, by id. */
export type StoragePlace = 'profile' | 'logs' | 'worktrees'

export interface StorageHost {
  /** The path of each place. */
  readonly places: () => Promise<Record<StoragePlace, string>>
  /** Opens it in the system's file manager. */
  readonly show: (place: StoragePlace) => Promise<void>
}

/** Where new tasks' folders go (main's taskFolders.ts): as it is now, another folder from the system's picker, the default again, and shown. */
export interface TaskFoldersHost {
  readonly read: () => Promise<TaskFolders>
  /** The state once a folder is chosen, why it was refused, or null where the person cancelled the picker. */
  readonly choose: () => Promise<TaskFolders | TaskFoldersRefusal | null>
  readonly useDefault: () => Promise<TaskFolders>
  /** Opens it in the system's file manager; fails with what the system said. */
  readonly show: () => Promise<void>
}

/** The feature flags as main holds them (`main/preferences/featureFlags`). */
export interface FeaturesHost {
  readonly now: () => FeatureFlags
  /** Calls `listener` as one changes, in any window, until the returned function is called. */
  readonly onChange: (listener: (flags: FeatureFlags) => void) => () => void
  /** Turns one on or off, kept for the next launch: only in a build from source; a packaged app has no way to. */
  readonly set?: (flag: FeatureFlag, on: boolean) => Promise<FeatureFlags>
}

/** The welcome's own milestones passed to main. */
export type WelcomeMilestone =
  | [action: 'step', step: import('@althar/ui/screens').WelcomeStep]
  | [action: 'project', source: 'folder' | 'clone' | 'new', outcome: 'created' | 'not_created']
  | [action: 'completed']

export interface Host {
  readonly computer?: {
    readonly states: () => Promise<ReadonlyArray<ComputerState>>
    readonly allow: (task: string, decision: ComputerDecision) => Promise<boolean>
    readonly control: (task: string, action: 'pause' | 'resume' | 'stop') => Promise<boolean>
    readonly subscribe: (listener: (state: ComputerState) => void) => () => void
  }
  readonly workspaces?: WorkspacesHost
  /** Adding workers over SSH, and signing their agents in; none where this build can't, as a browser's can't. */
  readonly workers?: WorkersHost
  readonly saveWorkerSnapshot?: (request: { readonly projectId: string; readonly taskId: string }) => Promise<void>
  readonly onStartupStage?: (listener: (stage: StartupStage) => void) => () => void
  readonly startup?: (stage: string, duration?: number) => void
  readonly welcomeUsage?: (...milestone: WelcomeMilestone) => void
  /** The system Althar runs on: darwin, win32, linux; off a Mac the window's chrome is the app's own. */
  readonly platform: string
  /** This app's version: on another computer's workspace, its runtime says the workspace's own, not this. */
  readonly appVersion?: string
  /** Opens the licences of what Althar is made with; absent where this app carries none, as a build from source. */
  readonly licences?: () => Promise<void>
  /** The locale the main process chose for the words, which the page puts in use as it loads; English without. */
  readonly language?: () => string
  /** The languages the person can choose, by tag, as main offers them; the locales there are without. */
  readonly languages?: () => ReadonlyArray<string>
  /** DO_NOT_TRACK is set where Althar started: usage data is off, whatever its switch says. */
  readonly doNotTrack?: boolean
  /** Work on main that isn't released yet, each off until it is (`main/preferences/featureFlags`); absent, all off. */
  readonly features?: FeaturesHost
  /** The desktop the window sits on, and what it says of the window's own buttons and accent (`main/desktop`); absent where main said nothing, as on an edge page. */
  readonly chrome?: () => DesktopChrome | undefined
  /** Calls `listener` as the desktop changes them, until the returned function is called. */
  readonly onChrome?: (listener: (chrome: DesktopChrome) => void) => () => void
  /** Closes, minimizes, or maximizes and restores the window itself. */
  readonly window: (action: WindowAction) => void
  /** Whether the window is maximized now, for the buttons' maximize or restore. */
  readonly maximized: () => Promise<boolean>
  /** Calls `listener` as the window is maximized or restored, until the returned function is called. */
  readonly onMaximized: (listener: (maximized: boolean) => void) => () => void
  /** Whether the window is in full screen now; absent where the host can't say, as on an edge page. */
  readonly fullScreen?: () => Promise<boolean>
  /** Calls `listener` as the window enters or leaves full screen, until the returned function is called. */
  readonly onFullScreen?: (listener: (full: boolean) => void) => () => void
  /** Asks the person for a folder, for a project or an agent's account; its grant, or null when they cancel. */
  readonly pickFolder: (purpose?: 'project' | 'account') => Promise<string | null>
  /** Asks the person for folders for a new project, several at once; a grant for each, none when they cancel. */
  readonly pickFolders: () => Promise<ReadonlyArray<string>>
  /** Asks the person where a new repository named `name` goes; the grant of the folder it goes in, or null when they cancel. */
  readonly pickPlace: (name: string) => Promise<string | null>
  /** A grant for a folder dropped on the window; null when it isn't a folder on disk. */
  readonly grantDropped: (file: File) => Promise<string | null>
  /**
   * The folder a grant is for, where it's in a WSL distro (\\wsl.localhost\Ubuntu\…): its distro, its name and where it
   * is there, by an id main holds its path by; null for any other. Only on Windows, in this PC's own window.
   */
  readonly wslFolder?: (grant: string) => Promise<WslFolder | null>
  /** A dropped file's path on disk; '' for one the page made. */
  readonly pathOfFile?: (file: File) => string
  /** Pastes the clipboard where the window's focus is, as the Edit menu does. */
  readonly paste?: () => void
  /** A file or folder added to a message, measured and granted: its grant, name and size, or why it can't go; null for one with no file behind it, as a pasted picture. */
  readonly attach: (file: File) => Promise<Attached | null>
  /** The files copied in the file manager, as the clipboard names them, each as `attach` says it; none where what was copied isn't files. */
  readonly attachPasted: () => Promise<ReadonlyArray<Attached>>
  /** The git repositories where people usually keep code on this computer, newest work first, and where it looked; a new project offers them too. */
  readonly findRepositories: () => Promise<FoundRepositories>
  /** A grant for a repository it found, by its id; null for one it didn't. */
  readonly grantFound: (id: string) => Promise<string | null>
  /**
   * Where a repository cloned for a new project goes, unless the person
   * chooses: the folder most of their repositories are in, as they know the
   * place, and a grant for it; null where there's nowhere usual.
   */
  readonly clonePlace: () => Promise<{ readonly grant: string; readonly where: string } | null>
  /** Opens where the system lets Althar into folders it keeps closed; false where there's no such place, off a Mac. */
  readonly openFolderAccess: () => Promise<boolean>
  /** Asks the person where to clone it; as above, or null when they cancel. */
  readonly pickClonePlace: () => Promise<{ readonly grant: string; readonly where: string } | null>
  /** The icon the person gave the app, by name (see `shared/appIcons`), or null where there is no Dock to show one. */
  readonly appIcon: () => Promise<string | null>
  /** Gives the app another icon, kept and shown on the Dock at once. */
  readonly setAppIcon: (icon: string) => Promise<void>
  /** The app's own preferences (`main/appPreferences`), as the main process keeps them. */
  readonly preferences: () => Promise<AppPreferences>
  /** Changes one, kept and acted on at once; all of them as they now stand. */
  readonly setPreference: <K extends PreferenceKey>(key: K, value: AppPreferences[K]) => Promise<AppPreferences>
  /** Told of them all as each change is kept, whichever window made it, until what it gives is called. */
  readonly onPreferences: (listener: (now: AppPreferences) => void) => () => void
  /** Workspaces are still experimental: true for the one dialog in the profile, in any window, that says it first (main's claimOnce). */
  readonly claimHomesExperimental?: () => Promise<boolean>
  /** An editor's icon as a picture's address, by its id (`ListEditors`); null where it can't be drawn. */
  readonly editorPicture: (id: string) => Promise<string | null>
  /** Saves a picture in a thread, its full-size original by its address (`althar-picture://`, or its own bytes as `data:image/…`), where the person chooses on this computer. */
  readonly savePicture?: (address: string, name: string) => Promise<PictureSaved>
  /** The Mac's alert sounds a notification can play, by name; none off a Mac. */
  readonly sounds: () => Promise<ReadonlyArray<string>>
  /** Plays one of them once, so the person hears it. */
  readonly playSound: (name: string) => Promise<void>
  /** Calls `listener` if the store can't be served (an update couldn't move it, or the profile is open elsewhere), once main knows, even if it knew before the page listened, until the returned function is called. */
  readonly onStoreFailed: (listener: (failure: StoreFailure) => void) => () => void
  /** Shows the copy from before that update in the system's file manager. */
  readonly showBackup: () => Promise<void>
  /** Where Althar keeps its data and where each is and a way to open it (About › Storage); the sizes are the runtime's (`getStorageSize`). */
  readonly storage: StorageHost
  /** Where new tasks' folders go, on this computer; left out where a window can't choose it, as a test's. */
  readonly taskFolders?: TaskFoldersHost
  /** Starts the runtime again on a profile that was open elsewhere, once the person has closed that; the window reloads. */
  readonly tryAgain: () => Promise<void>
  /**
   * Calls `listener` with the thread a notification the person clicked is about, until the returned function is called; `asked`
   * where the thread raised a prompt itself, rather than the person clicking.
   */
  readonly onOpen: (listener: (threadId: string, asked: boolean) => void) => () => void
  /**
   * Calls `listener` with each link that opens Althar (althar://new drafts a task in a project, althar://task opens a task), as
   * main read it, or why it can't be followed, until the returned function is called: one that came before, as the window
   * opened on it, too. A task's comes with where it was looked for, once another home's window is asked. Left out where no
   * link reaches the window, as on the edge's pages and in a test's.
   */
  readonly onLink?: (listener: (link: AppLink, hunt?: LinkHunt) => void) => () => void
  /**
   * The task a link names isn't on this window's home (or it couldn't say, or this home can't look a task up): main asks the
   * window of the next home, or says it is nowhere. `hunt` numbers the look, as main gave it.
   */
  readonly linkMissed?: (
    hunt: number,
    task: string,
    project: string | null,
    tried: ReadonlyArray<string>,
    unreached: boolean,
    unsearched: boolean,
  ) => void
  /** This window has the task a link names: whether main has it as the look being made, and so brings the window forward. */
  readonly linkFound?: (hunt: number) => Promise<boolean>
  /**
   * Where Althar shows while the person is in another app (`shared/edge`): the place chosen, whether a screen has a notch to
   * choose the island by, the system, and whether it has a tray to put the mark in; null before the main process knows.
   */
  readonly edge: () => Promise<{
    readonly place: string
    readonly notch: boolean
    readonly platform: string
    readonly tray: boolean
  } | null>
  /** Shows it there instead, and keeps the choice. */
  readonly setEdge: (place: string) => Promise<void>
  /** From the island: where it draws in its page, so the main process can tell when the pointer is on it. */
  readonly edgeDrawn: (rect: { readonly x: number; readonly y: number; readonly width: number; readonly height: number }) => void
  /** For the island: calls `listener` as the pointer comes onto it or leaves, until the returned function is called. */
  readonly onEdgePointed: (listener: (on: boolean) => void) => () => void
  /** From the menu bar's sheet: how tall it draws. */
  readonly edgeSize: (height: number) => void
  /** From the edge: brings Althar's window forward, on a thread, or as it was. */
  readonly openInWindow: (threadId?: string) => void
  /** Dictation; absent where a page can't dictate. */
  readonly dictation?: DictationHost
  /** Whether the system shows Althar's notifications, a test, and the system's settings for them; absent where a window can't reach them, as a test's. */
  readonly notifications?: NotificationsHost
  /**
   * What is on the clipboard, only where it looks like a code host's or
   * tracker's token (`main/clipboard`); null for anything else. Asked only
   * while a step of connecting waits for a token, as the window comes back.
   */
  readonly clipboardToken: () => Promise<string | null>
  /** Updates; absent where the page has no way to them, as the edge's. */
  readonly update?: UpdateHost
  /** Keeping this computer awake; absent where the page can't say, as a test's. */
  readonly awake?: AwakeHost
  /** Reports a problem, with what it is about (DEV-61): the window's Report a problem dialog opens. Absent where it can't: nothing offers to then. */
  readonly reportProblem?: (about: ProblemAbout) => void
  /** How the dialog reaches the main process; absent with `reportProblem`. */
  readonly report?: ReportHost
  /** Quit with work under way asks the person; absent where the page can't be asked, as the edge's. */
  readonly quit?: QuitHost
  /** Keeps an error the page didn't handle in main's log. */
  readonly logError?: (error: WindowError) => void
  /** Keeps the page's long frames and slow presses in main's log (`shared/window/frames.ts`). */
  readonly logFrames?: (frames: SlowFrames) => void
  /** The pages beside the conversations (ADR-100); absent where a page can't have them, as the edge's. */
  readonly pages?: PagesHost
  /** The HTML canvases beside the conversations (ADR-104); absent where a page can't have them, as the edge's. */
  readonly canvases?: CanvasesHost
}

/**
 * The HTML canvases beside the conversations (ADR-104), as the main process
 * holds them (`main/canvases`): each by the thread it is beside, a view of
 * its own in its project's canvas partition, at one version's address.
 */
export interface CanvasesHost {
  /** Lays a version over the window where it keeps its place, in the window's pixels; null takes it off. */
  readonly show: (
    threadId: string,
    target: {
      readonly projectId: string
      readonly canvasId: string
      readonly version: number
      readonly manifest: string
      /** A canvas of boards, drawn on Althar's ground. */
      readonly boards?: boolean
    },
    panel: { x: number; y: number; width: number; height: number } | null,
  ) => void
  /** Takes the thread's canvas view away. */
  readonly close: (threadId: string) => void
  /** Loads the version shown again, as it was published. */
  readonly reload: (threadId: string) => void
  /** A picture of the canvas as it shows, for the window to draw in its place while something of its own is over it; null where there is none. */
  readonly still: (threadId: string) => Promise<string | null>
  /** Hides the view while something of the window's is over it (ADR-100), and shows it again after. */
  readonly cover: (threadId: string, covered: boolean) => Promise<void>
  /** A canvas of boards: changes how it shows (its view, page, board, zoom or tool). */
  readonly ground?: (threadId: string, change: GroundChange) => void
  /**
   * Beside a conversation, what a canvas of boards or a page draws in its own view of what it is: its name, and whether it
   * takes a comment on all of it there (null for none); its Open, close and Comment come back as the ground's keys.
   */
  readonly chip?: (threadId: string, chip: { readonly title: string; readonly comment: boolean } | null) => void
  /** Draws the comments' pins on their parts; the numbers of those found, or null where it isn't shown. */
  readonly pins?: (threadId: string, pins: ReadonlyArray<GroundPin>) => Promise<ReadonlyArray<number> | null>
  /** A part found again, outlined, with a picture to write its comment over; null where it isn't there. */
  readonly find?: (threadId: string, part: { page: string; board: string; selector: string }) => Promise<CanvasPointed | null>
  /** Takes the outline off a part pointed at. */
  readonly clear?: (threadId: string) => void
  /** The picture kept of a version as drawn (a page, or a canvas of boards), by its manifest; null where none was kept. */
  readonly picture?: (manifest: string) => Promise<string | null>
  /** Hears what a canvas of boards' ground says, for every thread's; returns how to stop. */
  readonly onGround?: (listener: (threadId: string, news: CanvasGroundNews) => void) => () => void
  /** Saves the chosen version in the format the person picked. */
  readonly download?: (request: CanvasDownload) => Promise<CanvasDownloaded>
  /** Clears what a deleted canvas's page kept in this app. */
  readonly forget?: (projectId: string, canvasId: string) => void
}

/**
 * The pages beside the conversations, as the main process holds them
 * (`main/browser`): each by its owner, the task or project whose
 * conversation it is beside, in that owner's own session.
 */
export interface PagesHost {
  /**
   * Opens an address beside the owner's conversation (typed, a link, a run's); how the page then stands, or null for an
   * owner that can't have one. A run on a worker comes with what the window knows of it, which main keeps beside the page.
   */
  readonly open: (owner: string, address: string, run?: Omit<PageRun, 'projectId'>) => Promise<PageState | null>
  /** How each page open stands, for a window that opened after them. */
  readonly states: () => Promise<ReadonlyArray<PageState>>
  /**
   * Lays the page over the window where it keeps its place, in the window's pixels; null takes it off. Sent each frame of a
   * drag. `where` says whether the window shows it beside the conversation or in a tab of its own, for an agent asking where it is.
   */
  readonly show: (owner: string, panel: { x: number; y: number; width: number; height: number } | null, where?: 'beside' | 'tab') => void
  readonly move: (owner: string, move: PageMove) => Promise<void>
  readonly viewport: (owner: string, viewport: Viewport) => Promise<void>
  /** Points at the page: the element pressed, with its crop and a picture of the page; null where pointing stopped. */
  readonly point: (owner: string) => Promise<Pointed | null>
  readonly stopPointing: (owner: string) => Promise<void>
  /** The comments' pins, each drawn on the page it was made on. */
  readonly pins: (owner: string, pins: ReadonlyArray<PagePin>) => Promise<{ address: string; found: ReadonlyArray<number> } | null>
  /** An element found again on its page and brought into view, to write its comment again over; null where it is gone. */
  readonly find: (owner: string, selector: string, address: string) => Promise<Pointed | null>
  /** A picture of the page as it shows, for the window to show in its place while something of its own is over it. */
  readonly still: (owner: string) => Promise<string | null>
  /** Hides the page while something of the window's is over it, and shows it again. */
  readonly cover: (owner: string, covered: boolean) => Promise<void>
  /** The page, or the download it was refused, in the person's browser. */
  readonly outside: (owner: string, what: 'page' | 'download') => Promise<void>
  /** Takes away the line under the page's bar. */
  readonly dismiss: (owner: string) => Promise<void>
  /** Closes the owner's page; its cookies go where they are kept only until it closes. */
  readonly close: (owner: string) => Promise<void>
  /** The owner's cookies and storage, gone. */
  readonly clear: (owner: string) => Promise<void>
  /** Every page's cookies and storage, gone. */
  readonly clearAll: () => Promise<void>
  /** Calls `listener` as any page's state changes, until the returned function is called. */
  readonly onState: (listener: (state: PageState) => void) => () => void
  /** Calls `listener` as the person presses, in a page, a key the window acts on. */
  readonly onKey: (listener: (owner: string, key: PageKey) => void) => () => void
  /** Calls `listener` as a lead opens a page that no window shows yet, so the window can place it beside the conversation. */
  readonly onOpened: (listener: (owner: string) => void) => () => void
  /** Calls `listener` as a page closes of itself, its task done or its project removed. */
  readonly onClosed: (listener: (owner: string) => void) => () => void
}

export interface Services {
  readonly client: Client
  readonly host: Host
  /** What the window has read, by key (`reads.ts`). */
  readonly cache: QueryClient
  readonly feed: Feed
  /** What the window keeps of its workspace, current with it: what a board, Home and a thread show (`synced.ts`). */
  readonly synced: Synced
}

const ServicesContext = createContext<Services | null>(null)

export function ServicesProvider({ value, children }: { value: Services; children: ReactNode }) {
  return (
    <ServicesContext.Provider value={value}>
      <QueryClientProvider client={value.cache}>{children}</QueryClientProvider>
    </ServicesContext.Provider>
  )
}

export const useServices = (): Services => {
  const services = useContext(ServicesContext)
  if (services === null) throw new Error('useServices needs a ServicesProvider')
  return services
}

/** Calls `listener` with every change the window hears while the component is mounted. */
export const useWatch = (listener: (event: WatchEvent) => void) => {
  const { feed } = useServices()
  const onEvent = useEffectEvent(listener)
  useEffect(() => feed.listen((event) => onEvent(event)), [feed])
}
