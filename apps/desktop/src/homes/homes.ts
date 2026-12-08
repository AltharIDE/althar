import type { HttpsHomeTarget } from '@althar/transport-node'
import type { ClientIdentity, PermissionApproval, SyncedAgent } from '@althar/contracts'

/** Connection settings only. Credentials stay with system OpenSSH; these are never person-authority device keys. */
export interface SshHomeTarget {
  readonly target: string
  readonly profile?: string
  readonly launcher?: string
  readonly configFile?: string
  readonly port?: number
}
export type RemoteHome = {
  readonly id: string
  readonly name: string
  readonly homeId: string
} & ({ readonly ssh: SshHomeTarget; readonly https?: never } | { readonly https: HttpsHomeTarget; readonly ssh?: never })
export type SshRemoteHome = Extract<RemoteHome, { readonly ssh: SshHomeTarget }>
export type WindowHome = { readonly kind: 'local' } | { readonly kind: 'ssh' | 'https'; readonly home: RemoteHome }
export interface HomeState {
  readonly current: WindowHome
  readonly connection: 'local' | 'connecting' | 'connected' | 'disconnected'
  readonly identity?: ClientIdentity
  readonly problem?: string
}
/** What a pairing code says before it's used: where its home is, and whether it's reached away from there too. */
export interface PairingInfo {
  readonly origin: string
  readonly homeId: string
  readonly expiresAt: number
  /** It came with the home's relay names: away from its network, it's reached through Althar's relay. Older windows' mains don't say. */
  readonly relayed?: boolean
}
export interface CheckedHome {
  readonly checkId: string
  readonly homeId: string
  readonly hostDeviceId: string
  readonly apiVersion: number
  readonly version: string
  readonly target: string
}
/** One of this computer's MCP servers, as a window on a home is told of it: its name, and the variables it reads where it runs. */
export interface ServerHere {
  readonly name: string
  readonly reads: ReadonlyArray<string>
}
/** A skill the person added on this computer from GitHub: by its name, where it came from, the commit they approved, and its files' hash then. */
export interface OwnSkill {
  readonly name: string
  readonly repo: string
  readonly subpath: string
  readonly sha: string
  readonly treeHash: string
}
/** A project on a home, as a window on that home last read it: what Manage homes draws it by. */
export interface HomeProject {
  readonly id: string
  readonly name: string
  /** Its ink, one of the contracts' `Inks`. */
  readonly ink: string
  /** Tasks under way there; known only while a window on the home is connected, else 0. */
  readonly working: number
  /** What waits on the person there, as its board counts it; the same. */
  readonly yours: number
  /**
   * Where its repositories' code is, by each one's page on its code host and the host, where it has one: what a window on
   * another home clones it from. Told by this computer's own window only, and only while it's open; never kept.
   */
  readonly remotes?: ReadonlyArray<HomeProjectRemote>
}
/**
 * A project's repository on its code host, as Althar knows it there: the host's address and the repository's path on it
 * (git.acme.com, PLATFORM/site), which a home connected to that host clones it by; the product, where Althar knows it; and
 * its page (https://github.com/acme/site), which is its git address too on GitHub, GitLab and Bitbucket Cloud, but not on
 * Bitbucket Data Center.
 */
export interface HomeProjectRemote {
  readonly url: string
  readonly product: string | null
  readonly host: string
  readonly path: string
}
/** Where a home's projects stand: read now by a connected window on it (live), or as one last read them. */
export interface HomeProjects {
  readonly live: boolean
  readonly list: ReadonlyArray<HomeProject>
}
/**
 * What main knows of every home, for the chip's menu and Manage homes: the
 * saved ones, each home's open window and how it stands, the projects on
 * each, and when each saved home was last opened. Windows and projects are
 * by `local` or a home's identity (`homeId`); `opened` by a saved home's id.
 */
export interface HomesOverview {
  readonly homes: ReadonlyArray<RemoteHome>
  readonly windows: Readonly<Record<string, HomeState['connection']>>
  readonly projects: Readonly<Record<string, HomeProjects>>
  readonly opened: Readonly<Record<string, number>>
}
/**
 * Setting a home up over SSH, as main runs it ([bootstrap/README.md](../../../host/bootstrap/README.md)): its steps in
 * order, each said as it goes. One at a time for the whole app, kept across a restart of Althar.
 */
export const SETUP_STEPS = ['reach', 'look', 'get', 'setup', 'start', 'identity'] as const
export type SetupStep = (typeof SETUP_STEPS)[number]
/** Going, waiting on the person's word for its host key, stopped on a trouble, paused, reconnecting, or set up. */
export type SetupPhase = 'running' | 'trust' | 'failed' | 'stopped' | 'reconnecting' | 'done'
export interface HomeSetup {
  /** Where it's being set up, now: `althar@host` once Althar made that user for a root login. */
  readonly target: SshHomeTarget
  readonly phase: SetupPhase
  /** The step it's on, by its index in SETUP_STEPS: those before it are done. */
  readonly at: number
  /** althar-host coming over, in bytes, where that's known. */
  readonly progress?: { readonly bytes: number; readonly total: number }
  /** Sent from this computer, as the server couldn't download it. */
  readonly upload: boolean
  /** The server's key, seen for the first time, for the person to trust. */
  readonly hostKey?: { readonly host: string; readonly type: string; readonly fingerprint: string }
  /** What stopped it: a code the window words (bootstrap/README.md's, and the desktop's own). */
  readonly problem?: string
  /** What the server is, as looked over. */
  readonly facts?: { readonly arch: string; readonly freeKiB: number; readonly git: boolean }
  /** Logged in as root: Althar made the home its own user, althar. */
  readonly madeUser: boolean
  /** The command that keeps it running after the last logout, where lingering is off and needs the server's administrator. */
  readonly linger?: string
  /** The release it installs, once found. */
  readonly version?: string
  /** The home it made, as the server said once it was done: what the window's own check must find there. */
  readonly identity?: { readonly homeId: string; readonly hostDeviceId: string }
  /** What it ran and what the server said, to show. */
  readonly log: ReadonlyArray<string>
}
export type SetupAction = 'trust' | 'stop' | 'resume' | 'upload' | 'dismiss'
/** Handed to a window that can't set a home up (the Flatpak: main/homes/setup.ts's canSetUp), so it doesn't offer it. */
export const NO_SETUP_ARG = '--althar-no-home-setup'
/**
 * Handed to every window: this app's version, which a window on another computer's home can't read from its runtime (that
 * says the home's own), for what the window says of the app itself (what's new, About).
 */
export const APP_VERSION_ARG = '--althar-version='
/** The app's version a window was handed in `APP_VERSION_ARG`; undefined where it wasn't, or isn't one. */
export const appVersionFromArgs = (argv: ReadonlyArray<string>): string | undefined => {
  const value = argv.find((one) => one.startsWith(APP_VERSION_ARG))?.slice(APP_VERSION_ARG.length)
  return value !== undefined && /^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$/.test(value) ? value : undefined
}

export const isHomeSetup = (value: unknown): value is HomeSetup | null => {
  if (value === null) return true
  if (typeof value !== 'object') return false
  const setup = value as Partial<HomeSetup>
  return (
    typeof setup.target?.target === 'string' &&
    typeof setup.at === 'number' &&
    Array.isArray(setup.log) &&
    ['running', 'trust', 'failed', 'stopped', 'reconnecting', 'done'].includes(setup.phase ?? '')
  )
}

/**
 * What updating the window's home to the newest release changes, by what the home says it runs (its `release-info`) and
 * what the newest release's signed manifest says: `none`, the same API and data; `data`, the same API as this app but
 * its data moves to a new format, which the home can't come back from to its old release; `api`, an API this app
 * doesn't speak, so the window doesn't update it.
 */
export interface HomeUpdateCheck {
  /** The release the home runs, and the newest published. */
  readonly from: string
  readonly to: string
  readonly change: 'none' | 'data' | 'api'
}

/**
 * A home updated from its window: the release it runs now, where it said; or, where the newest moves its data to a
 * new format and that wasn't accepted yet, nothing done, with what it changes, to ask first.
 */
export type HomeUpdated =
  | { readonly state: 'applied'; readonly version?: string }
  | { readonly state: 'confirm'; readonly check: HomeUpdateCheck }

/**
 * The newest host release published, by its version: null where none is. The window offers a home's update by it,
 * and the home's own updater still authenticates whatever it takes.
 */
export interface HostReleaseNews {
  readonly newest: string | null
}

/**
 * The newest host release that can't make projects from a window: #1150 brought that after it. An older home's update
 * helps only once a release past it is out.
 */
export const LAST_WITHOUT_MAKING_PROJECTS = '0.1.0'
/**
 * The newest host release whose window can't set it up: sign its agents in or connect its code hosts from here. A home
 * on it, or older, is offered its update for that once a release past it is out.
 */
export const LAST_WITHOUT_SETTING_UP = '0.2.0'
/**
 * The newest host release whose window can't change the home's own settings (how its tasks go, its pull requests, its
 * presets, its agents at once, its task folders): a home on it, or older, is offered its update once a release past it is out.
 */
export const LAST_WITHOUT_HOME_SETTINGS = '0.2.1'
/**
 * The newest host release whose window can't change a project's settings (its rules, how its tasks go, its repositories
 * and their setup, its tracker, its name and notes): a home on it, or older, is offered its update once a release past it
 * is out.
 */
export const LAST_WITHOUT_PROJECT_SETTINGS = '0.3.3'
/**
 * The newest host release without the person's instructions: a home on it, or older, is offered its update for them
 * once a release past it is out.
 */
export const LAST_WITHOUT_INSTRUCTIONS = '0.3.4'

/** Whether release `left` is newer than `right`, by their major, minor and patch. */
export const newer = (left: string, right: string) => {
  const a = left.split('.').map(Number)
  const b = right.split('.').map(Number)
  for (let index = 0; index < 3; index++) if ((a[index] ?? 0) !== (b[index] ?? 0)) return (a[index] ?? 0) > (b[index] ?? 0)
  return false
}
/** Whether a published release brings what the last release without it (`since`) lacked: one past it. */
export const releaseBrings = (news: HostReleaseNews, since: string) => news.newest !== null && newer(news.newest, since)
/** Whether a published release brings making projects from a window: one past the last without it. */
export const releaseMakesProjects = (news: HostReleaseNews) => releaseBrings(news, LAST_WITHOUT_MAKING_PROJECTS)

export interface HomesHost {
  /**
   * The newest host release published, as main last found it (a few minutes ago at most), or found afresh where
   * `fresh`; fails where it couldn't be found out.
   */
  readonly release?: (fresh?: boolean) => Promise<HostReleaseNews>
  /**
   * The window's home, reached over SSH, updated by its own managed updater: answers once the new release runs, or
   * fails with a line saying why. The window's connection drops while the home restarts. Where the newest release
   * moves the home's data to a new format, it goes only once `accept` names that release's version; otherwise it
   * answers `confirm`, having done nothing.
   */
  readonly update?: (accept?: string) => Promise<HomeUpdated>
  /** What updating the window's home, over SSH, would change: asked before it's offered, so a data change is asked about at once. */
  readonly updateCheck?: () => Promise<HomeUpdateCheck>
  /** A home being set up over SSH, or none; with the calls that start and steer it. */
  readonly setup?: () => Promise<HomeSetup | null>
  readonly setUp?: (target: SshHomeTarget) => Promise<void>
  readonly setupAct?: (action: SetupAction) => Promise<void>
  readonly onSetup?: (listener: (setup: HomeSetup | null) => void) => () => void
  readonly state: () => Promise<HomeState>
  readonly list: () => Promise<ReadonlyArray<RemoteHome>>
  readonly pairingInfo?: (code: string) => Promise<PairingInfo>
  readonly pair?: (code: string, name: string) => Promise<void>
  readonly answerPermission?: (answer: PermissionApproval) => Promise<void>
  readonly enrollApprovalKey?: () => Promise<void>
  readonly overview: () => Promise<HomesOverview>
  readonly inspect: (target: SshHomeTarget) => Promise<CheckedHome>
  readonly connect: (checkId: string, name: string) => Promise<void>
  /** A checked home saved beside the others, without opening it. */
  readonly save: (checkId: string, name: string) => Promise<void>
  /**
   * The home, in this window's place: its own window takes it, the window it was on parked behind, still on its home;
   * on one of its projects, where one is given. Where it's shown in another window already, that window comes forward.
   */
  readonly open: (id: string, projectId?: string) => Promise<void>
  /** The home in a window of its own, beside this one: opened, or brought forward. */
  readonly openApart?: (id: string) => Promise<void>
  /** The home in this window's place, on New project. */
  readonly openNew: (id: string) => Promise<void>
  readonly rename: (id: string, name: string) => Promise<void>
  /** The window's home's relay names, as it said them connecting: kept with it, so it's reached from anywhere next time. */
  readonly relays?: (names: ReadonlyArray<string>) => Promise<void>
  /** A saved home's connection, from a check that found the same home there. */
  readonly change: (id: string, checkId: string) => Promise<void>
  readonly forget: (id: string) => Promise<void>
  /** A home forgotten a moment ago, back where it was. */
  readonly restore: (id: string) => Promise<void>
  readonly cancelCheck: () => Promise<void>
  readonly reconnect: () => Promise<void>
  /** The projects this window reads on its home, for every window's Manage homes. */
  readonly report: (projects: ReadonlyArray<HomeProject>) => void
  /**
   * This computer's own MCP servers, for a window on another computer's home to offer there: each by its name and the
   * variables it reads, never what its settings write out; none in this computer's own window, or where its runtime can't say.
   */
  readonly thisComputerServers?: () => Promise<ReadonlyArray<ServerHere>>
  /**
   * Adds those of this computer's servers named to the window's home, into the agents given, once the person says so in a
   * dialog of the system's: main adds them through a connection of its own, so what their settings write out never reaches
   * the window. What went wrong with any, in words; `cancelled` where the person said no.
   */
  readonly addThisComputerServers?: (
    names: ReadonlyArray<string>,
    agents: ReadonlyArray<SyncedAgent>,
  ) => Promise<{ readonly cancelled?: boolean; readonly failed: ReadonlyArray<string> }>
  /** And the skills the person added here from GitHub, each at the commit they approved, the same way. */
  readonly thisComputerSkills?: () => Promise<ReadonlyArray<OwnSkill>>
  /**
   * This computer's editors that open a folder on the window's home over SSH (VS Code, Cursor, Windsurf, Zed), where the
   * window reaches it over SSH; none otherwise, nor in this computer's own window.
   */
  readonly editors?: () => Promise<ReadonlyArray<{ readonly id: string; readonly name: string }>>
  /** Opens a folder on the window's home, then a file in it at a line, in one of those: whether it went. */
  readonly openInEditor?: (editor: string, folder: string, file: string | null, line: number | null) => Promise<boolean>
  readonly onState: (listener: (state: HomeState) => void) => () => void
  readonly onOverview: (listener: (overview: HomesOverview) => void) => () => void
  readonly onOpen: (listener: () => void) => () => void
  /** A project to show, asked from another window's Manage homes: held until the window listens. */
  readonly onProject: (listener: (projectId: string) => void) => () => void
  /** New project, asked from another window's Manage homes: held until the window listens. */
  readonly onNewProject: (listener: () => void) => () => void
}

export const isHomeState = (value: unknown): value is HomeState => {
  if (typeof value !== 'object' || value === null) return false
  const state = value as Partial<HomeState>
  return (
    state.current !== undefined &&
    (state.current.kind === 'local' ||
      ((state.current.kind === 'ssh' || state.current.kind === 'https') && typeof state.current.home?.homeId === 'string')) &&
    ['local', 'connecting', 'connected', 'disconnected'].includes(state.connection ?? '')
  )
}

export const isHomesOverview = (value: unknown): value is HomesOverview => {
  if (typeof value !== 'object' || value === null) return false
  const overview = value as Partial<HomesOverview>
  return (
    Array.isArray(overview.homes) &&
    typeof overview.windows === 'object' &&
    overview.windows !== null &&
    typeof overview.projects === 'object' &&
    overview.projects !== null &&
    typeof overview.opened === 'object' &&
    overview.opened !== null
  )
}
