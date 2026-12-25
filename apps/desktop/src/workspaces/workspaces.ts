import type { HttpsWorkspaceTarget } from '@althar/transport-node'
import type { ClientIdentity, PermissionApproval, SyncedAgent } from '@althar/contracts'

/**
 * Connection settings only. Credentials stay with system OpenSSH, and the key the window signs with as the workspace's
 * owner with its other connection keys, sealed (main/workspaces/credentials.ts): none is kept here.
 */
export interface SshWorkspaceTarget {
  readonly target: string
  readonly profile?: string
  readonly launcher?: string
  readonly configFile?: string
  readonly port?: number
}
/**
 * A workspace in a WSL distro on this PC: the distro, by its name, and the Linux user it runs as where that isn't the
 * distro's default (`althar`, which setup makes where the default is root). WSL itself is the way in: no key, no address.
 */
export interface WslWorkspaceTarget {
  readonly distro: string
  readonly user?: string
}
export type RemoteWorkspace = {
  readonly id: string
  readonly name: string
  readonly workspaceId: string
} & (
  | { readonly ssh: SshWorkspaceTarget; readonly https?: never; readonly wsl?: never }
  | { readonly https: HttpsWorkspaceTarget; readonly ssh?: never; readonly wsl?: never }
  | { readonly wsl: WslWorkspaceTarget; readonly ssh?: never; readonly https?: never }
)
export type SshRemoteWorkspace = Extract<RemoteWorkspace, { readonly ssh: SshWorkspaceTarget }>
export type WslRemoteWorkspace = Extract<RemoteWorkspace, { readonly wsl: WslWorkspaceTarget }>
/** How a window reaches its workspace: this computer's own runtime, or another's over SSH, the network or WSL. */
export type WorkspaceKind = 'ssh' | 'https' | 'wsl'
export type WindowWorkspace = { readonly kind: 'local' } | { readonly kind: WorkspaceKind; readonly workspace: RemoteWorkspace }
/** How a saved workspace is reached, by which of its connections it has. */
export const kindOf = (workspace: RemoteWorkspace): WorkspaceKind =>
  workspace.wsl !== undefined ? 'wsl' : workspace.https !== undefined ? 'https' : 'ssh'
/** Where a workspace is set up or checked: a server over SSH, or a distro in WSL. */
export type SetupTarget = SshWorkspaceTarget | WslWorkspaceTarget
export const isWslTarget = (target: SetupTarget): target is WslWorkspaceTarget => 'distro' in target
/** What a setup or a check says it is at: the SSH target as typed, or the distro's name. */
export const targetName = (target: SetupTarget) => (isWslTarget(target) ? target.distro : target.target)
/**
 * A distro WSL has on this PC, as main reads it from the registry: its name, its WSL version (a workspace needs 2),
 * whether it's running now, and whether it's the one `wsl` opens.
 */
export interface WslDistro {
  readonly name: string
  readonly version: 1 | 2
  readonly running: boolean
  readonly default: boolean
}
/** WSL on this PC: whether it's installed, and its distros, the default first; tools' own (Docker's, Rancher's) left out. */
export interface WslLook {
  readonly installed: boolean
  readonly distros: ReadonlyArray<WslDistro>
}
/**
 * A folder the person picked or dropped that is in a WSL distro, reached through Windows (\\wsl.localhost\Ubuntu\…):
 * by an id main holds its path by, the distro, its name, and where it is in the distro as the person knows the place.
 */
export interface WslFolder {
  readonly id: string
  readonly distro: string
  readonly name: string
  readonly where: string
}
export interface WorkspaceState {
  readonly current: WindowWorkspace
  readonly connection: 'local' | 'connecting' | 'connected' | 'disconnected'
  readonly identity?: ClientIdentity
  readonly problem?: string
}
/** What a pairing code says before it's used: where its workspace is, and whether it's reached away from there too. */
export interface PairingInfo {
  readonly origin: string
  readonly workspaceId: string
  readonly expiresAt: number
  /** It came with the workspace's relay names: away from its network, it's reached through Althar's relay. Older windows' mains don't say. */
  readonly relayed?: boolean
}
export interface CheckedWorkspace {
  readonly checkId: string
  readonly workspaceId: string
  readonly hostDeviceId: string
  readonly apiVersion: number
  readonly version: string
  /** Where it was found: the SSH target as typed, or the distro's name. */
  readonly target: string
}
/** One of this computer's MCP servers, as a window on a workspace is told of it: its name, and the variables it reads where it runs. */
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
/** A project on a workspace, as a window on that workspace last read it: what Manage workspaces draws it by. */
export interface WorkspaceProject {
  readonly id: string
  readonly name: string
  /** Its ink, one of the contracts' `Inks`. */
  readonly ink: string
  /** Tasks under way there; known only while a window on the workspace is connected, else 0. */
  readonly working: number
  /** What waits on the person there, as its board counts it; the same. */
  readonly yours: number
  /**
   * Where its repositories' code is, by each one's page on its code host and the host, where it has one: what a window on
   * another workspace clones it from. Told by this computer's own window only, and only while it's open; never kept.
   */
  readonly remotes?: ReadonlyArray<WorkspaceProjectRemote>
}
/**
 * A project's repository on its code host, as Althar knows it there: the host's address and the repository's path on it
 * (git.acme.com, PLATFORM/site), which a workspace connected to that host clones it by; the product, where Althar knows it; and
 * its page (https://github.com/acme/site), which is its git address too on GitHub, GitLab and Bitbucket Cloud, but not on
 * Bitbucket Data Center.
 */
export interface WorkspaceProjectRemote {
  readonly url: string
  readonly product: string | null
  readonly host: string
  readonly path: string
}
/** Where a workspace's projects stand: read now by a connected window on it (live), or as one last read them. */
export interface WorkspaceProjects {
  readonly live: boolean
  readonly list: ReadonlyArray<WorkspaceProject>
}
/**
 * What main knows of every workspace, for the chip's menu and Manage workspaces: the
 * saved ones, each workspace's open window and how it stands, the projects on
 * each, and when each saved workspace was last opened. Windows and projects are
 * by `local` or a workspace's identity (`workspaceId`); `opened` by a saved workspace's id.
 */
export interface WorkspacesOverview {
  readonly workspaces: ReadonlyArray<RemoteWorkspace>
  readonly windows: Readonly<Record<string, WorkspaceState['connection']>>
  readonly projects: Readonly<Record<string, WorkspaceProjects>>
  readonly opened: Readonly<Record<string, number>>
}
/**
 * Setting a workspace up over SSH, or in a WSL distro, as main runs it ([bootstrap/README.md](../../../host/bootstrap/README.md)):
 * its steps in order, each said as it goes. One at a time for the whole app, kept across a restart of Althar.
 */
export const SETUP_STEPS = ['reach', 'look', 'get', 'setup', 'start', 'identity'] as const
export type SetupStep = (typeof SETUP_STEPS)[number]
/** Going, waiting on the person's word for its host key, stopped on a trouble, paused, reconnecting, or set up. */
export type SetupPhase = 'running' | 'trust' | 'failed' | 'stopped' | 'reconnecting' | 'done'
export interface WorkspaceSetup {
  /**
   * Where it's being set up, now: `althar@host` once Althar made that user for a root login, or a distro, with `althar` as
   * its user once Althar made that user where the distro's default is root.
   */
  readonly target: SetupTarget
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
  /** Logged in as root: Althar made the workspace its own user, althar. */
  readonly madeUser: boolean
  /** The command that keeps it running after the last logout, where lingering is off and needs the server's administrator. */
  readonly linger?: string
  /** The distro was restarted with systemd on, as the person asked: told once, in What it ran. */
  readonly systemd?: boolean
  /** The release it installs, once found. */
  readonly version?: string
  /** The workspace it made, as the server said once it was done: what the window's own check must find there. */
  readonly identity?: { readonly workspaceId: string; readonly hostDeviceId: string }
  /** What it ran and what the server said, to show. */
  readonly log: ReadonlyArray<string>
}
/**
 * What the person does to a setup: trust a server's key, stop, resume, send althar-host from here, dismiss it, or, in a
 * distro without systemd, turn systemd on and start the distro again.
 */
export type SetupAction = 'trust' | 'stop' | 'resume' | 'upload' | 'dismiss' | 'systemd'
export const SETUP_ACTIONS: ReadonlyArray<SetupAction> = ['trust', 'stop', 'resume', 'upload', 'dismiss', 'systemd']
/** Handed to a window that can't set a workspace up (the Flatpak: main/workspaces/setup.ts's canSetUp), so it doesn't offer it. */
export const NO_SETUP_ARG = '--althar-no-home-setup'
/**
 * Handed to every window: this app's version, which a window on another computer's workspace can't read from its runtime (that
 * says the workspace's own), for what the window says of the app itself (what's new, About).
 */
export const APP_VERSION_ARG = '--althar-version='
/** The app's version a window was handed in `APP_VERSION_ARG`; undefined where it wasn't, or isn't one. */
export const appVersionFromArgs = (argv: ReadonlyArray<string>): string | undefined => {
  const value = argv.find((one) => one.startsWith(APP_VERSION_ARG))?.slice(APP_VERSION_ARG.length)
  return value !== undefined && /^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$/.test(value) ? value : undefined
}

/** Handed to every window of a packaged app, which carries the licences of what it is made with (main/places/licences.ts). */
export const LICENCES_ARG = '--althar-licences'

export const isWorkspaceSetup = (value: unknown): value is WorkspaceSetup | null => {
  if (value === null) return true
  if (typeof value !== 'object') return false
  const setup = value as Partial<WorkspaceSetup>
  return (
    (typeof (setup.target as Partial<SshWorkspaceTarget> | undefined)?.target === 'string' ||
      typeof (setup.target as Partial<WslWorkspaceTarget> | undefined)?.distro === 'string') &&
    typeof setup.at === 'number' &&
    Array.isArray(setup.log) &&
    ['running', 'trust', 'failed', 'stopped', 'reconnecting', 'done'].includes(setup.phase ?? '')
  )
}

/**
 * What updating the window's workspace to the newest release changes, by what the workspace says it runs (its `release-info`) and
 * what the newest release's signed manifest says: `none`, the same API and data; `data`, the same API as this app but
 * its data moves to a new format, which the workspace can't come back from to its old release; `api`, an API this app
 * doesn't speak, so the window doesn't update it.
 */
export interface WorkspaceUpdateCheck {
  /** The release the workspace runs, and the newest published. */
  readonly from: string
  readonly to: string
  readonly change: 'none' | 'data' | 'api'
}

/**
 * A workspace updated from its window: the release it runs now, where it said; or, where the newest moves its data to a
 * new format and that wasn't accepted yet, nothing done, with what it changes, to ask first.
 */
export type WorkspaceUpdated =
  | { readonly state: 'applied'; readonly version?: string }
  | { readonly state: 'confirm'; readonly check: WorkspaceUpdateCheck }

/**
 * The newest host release published, by its version: null where none is. The window offers a workspace's update by it,
 * and the workspace's own updater still authenticates whatever it takes.
 */
export interface HostReleaseNews {
  readonly newest: string | null
}

/**
 * The newest host release that can't make projects from a window: #1150 brought that after it. An older workspace's update
 * helps only once a release past it is out.
 */
export const LAST_WITHOUT_MAKING_PROJECTS = '0.1.0'
/**
 * The newest host release whose window can't set it up: sign its agents in or connect its code hosts from here. A workspace
 * on it, or older, is offered its update for that once a release past it is out.
 */
export const LAST_WITHOUT_SETTING_UP = '0.2.0'
/**
 * The newest host release whose window can't change the workspace's own settings (how its tasks go, its pull requests, its
 * presets, its agents at once, its task folders): a workspace on it, or older, is offered its update once a release past it is out.
 */
export const LAST_WITHOUT_HOME_SETTINGS = '0.2.1'
/**
 * The newest host release whose window can't change a project's settings (its rules, how its tasks go, its repositories
 * and their setup, its tracker, its name and notes): a workspace on it, or older, is offered its update once a release past it
 * is out.
 */
export const LAST_WITHOUT_PROJECT_SETTINGS = '0.3.3'
/**
 * The newest host release without the person's instructions: a workspace on it, or older, is offered its update for them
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

export interface WorkspacesHost {
  /**
   * The newest host release published, as main last found it (a few minutes ago at most), or found afresh where
   * `fresh`; fails where it couldn't be found out.
   */
  readonly release?: (fresh?: boolean) => Promise<HostReleaseNews>
  /**
   * The window's workspace, reached over SSH or through WSL, updated by its own managed updater: answers once the new release runs, or
   * fails with a line saying why. The window's connection drops while the workspace restarts. Where the newest release
   * moves the workspace's data to a new format, it goes only once `accept` names that release's version; otherwise it
   * answers `confirm`, having done nothing.
   */
  readonly update?: (accept?: string) => Promise<WorkspaceUpdated>
  /** What updating the window's workspace, over SSH or through WSL, would change: asked before it's offered, so a data change is asked about at once. */
  readonly updateCheck?: () => Promise<WorkspaceUpdateCheck>
  /** A workspace being set up over SSH or in WSL, or none; with the calls that start and steer it. */
  readonly setup?: () => Promise<WorkspaceSetup | null>
  readonly setUp?: (target: SetupTarget) => Promise<void>
  readonly setupAct?: (action: SetupAction) => Promise<void>
  readonly onSetup?: (listener: (setup: WorkspaceSetup | null) => void) => () => void
  readonly state: () => Promise<WorkspaceState>
  readonly list: () => Promise<ReadonlyArray<RemoteWorkspace>>
  readonly pairingInfo?: (code: string) => Promise<PairingInfo>
  readonly pair?: (code: string, name: string) => Promise<void>
  readonly answerPermission?: (answer: PermissionApproval) => Promise<void>
  readonly enrollApprovalKey?: () => Promise<void>
  readonly overview: () => Promise<WorkspacesOverview>
  /**
   * WSL on this PC and its distros, as main last read them, or afresh where `fresh`: on Windows only, where it's the
   * quickest way to a workspace in Linux.
   */
  readonly wsl?: (fresh?: boolean) => Promise<WslLook>
  readonly inspect: (target: SetupTarget) => Promise<CheckedWorkspace>
  /** A checked workspace saved and opened in this window's place: on New project with a WSL folder picked there, where one is given. */
  readonly connect: (checkId: string, name: string, folder?: string) => Promise<void>
  /** A checked workspace saved beside the others, without opening it. */
  readonly save: (checkId: string, name: string) => Promise<void>
  /**
   * The workspace, in this window's place: its own window takes it, the window it was on parked behind, still on its workspace;
   * on one of its projects, where one is given. Where it's shown in another window already, that window comes forward.
   */
  readonly open: (id: string, projectId?: string) => Promise<void>
  /** The workspace in a window of its own, beside this one: opened, or brought forward. */
  readonly openApart?: (id: string) => Promise<void>
  /** The workspace in this window's place, on New project: with a WSL folder picked there, by its id, where one is given. */
  readonly openNew: (id: string, folder?: string) => Promise<void>
  readonly rename: (id: string, name: string) => Promise<void>
  /** The window's workspace's relay names, as it said them connecting: kept with it, so it's reached from anywhere next time. */
  readonly relays?: (names: ReadonlyArray<string>) => Promise<void>
  /** A saved workspace's connection, from a check that found the same workspace there. */
  readonly change: (id: string, checkId: string) => Promise<void>
  readonly forget: (id: string) => Promise<void>
  /** A workspace forgotten a moment ago, back where it was. */
  readonly restore: (id: string) => Promise<void>
  readonly cancelCheck: () => Promise<void>
  readonly reconnect: () => Promise<void>
  /** The projects this window reads on its workspace, for every window's Manage workspaces. */
  readonly report: (projects: ReadonlyArray<WorkspaceProject>) => void
  /**
   * This computer's own MCP servers, for a window on another computer's workspace to offer there: each by its name and the
   * variables it reads, never what its settings write out; none in this computer's own window, or where its runtime can't say.
   */
  readonly thisComputerServers?: () => Promise<ReadonlyArray<ServerHere>>
  /**
   * Adds those of this computer's servers named to the window's workspace, into the agents given, once the person says so in a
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
   * This computer's editors that open a folder on the window's workspace (VS Code, Cursor, Windsurf, Zed over SSH; the VS
   * Code family's own WSL remote in a distro), where the window reaches it over SSH or through WSL; none otherwise, nor in
   * this computer's own window.
   */
  readonly editors?: () => Promise<ReadonlyArray<{ readonly id: string; readonly name: string }>>
  /** Opens a folder on the window's workspace, then a file in it at a line, in one of those: whether it went. */
  readonly openInEditor?: (editor: string, folder: string, file: string | null, line: number | null) => Promise<boolean>
  readonly onState: (listener: (state: WorkspaceState) => void) => () => void
  readonly onOverview: (listener: (overview: WorkspacesOverview) => void) => () => void
  readonly onOpen: (listener: () => void) => () => void
  /** A project to show, asked from another window's Manage workspaces: held until the window listens. */
  readonly onProject: (listener: (projectId: string) => void) => () => void
  /**
   * New project, asked from another window's Manage workspaces, or by a WSL folder picked on this computer's New project:
   * with that folder's path in the distro, for the window to ask its workspace for. Held until the window listens.
   */
  readonly onNewProject: (listener: (folder?: string) => void) => () => void
}

export const isWorkspaceState = (value: unknown): value is WorkspaceState => {
  if (typeof value !== 'object' || value === null) return false
  const state = value as Partial<WorkspaceState>
  return (
    state.current !== undefined &&
    (state.current.kind === 'local' ||
      ((state.current.kind === 'ssh' || state.current.kind === 'https' || state.current.kind === 'wsl') &&
        typeof state.current.workspace?.workspaceId === 'string')) &&
    ['local', 'connecting', 'connected', 'disconnected'].includes(state.connection ?? '')
  )
}

export const isWorkspacesOverview = (value: unknown): value is WorkspacesOverview => {
  if (typeof value !== 'object' || value === null) return false
  const overview = value as Partial<WorkspacesOverview>
  return (
    Array.isArray(overview.workspaces) &&
    typeof overview.windows === 'object' &&
    overview.windows !== null &&
    typeof overview.projects === 'object' &&
    overview.projects !== null &&
    typeof overview.opened === 'object' &&
    overview.opened !== null
  )
}
