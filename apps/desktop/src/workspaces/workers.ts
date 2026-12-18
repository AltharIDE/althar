import type { WorkerGrant } from '@althar/contracts'

import type { SshWorkspaceTarget } from './workspaces'

/*
 * Adding a worker over SSH, as main runs it (apps/host/bootstrap/README.md, Workers): the person's own OpenSSH reaches
 * the machine, looks it over, gives it the signed release (which carries the worker, its agents' ACP adapters and the
 * agents' own programs), and the release makes the worker's own key. The window has its workspace sign that key
 * (`AddWorker`); main hands what the workspace gave to the worker, which starts as a service of its own. One at a time for
 * the whole app. Each step is safe to run again, so Try again starts it over, keeping the worker's key and its release.
 */

export const WORKER_STEPS = ['reach', 'look', 'get', 'enroll', 'start', 'check'] as const
export type WorkerStep = (typeof WORKER_STEPS)[number]

/** An agent the worker has, from its release, and whether it is signed in there. */
export interface WorkerAgent {
  readonly id: string
  readonly name: string
  readonly signedIn: boolean
}

/**
 * The worker's check of itself, as its setup ends and after each sign-in (apps/host/src/worker/workerCheck.ts): whether its
 * agents' sandbox starts, and where not why with the command an administrator runs to let it; each signed-in agent
 * started once, or why it couldn't. `allowed`: what came of allowing the sandbox with sudo, where it was tried.
 */
export interface WorkerCheck {
  readonly sandbox: { readonly starts: true } | { readonly starts: false; readonly problem: string; readonly fix?: string }
  readonly agents: ReadonlyArray<WorkerAgent & { readonly started?: boolean; readonly message?: string }>
  readonly allowed?: 'NeedsAdministrator' | 'SandboxStillFails' | 'SandboxUnfixable'
}

/**
 * What one of the workspace's addresses gave the worker: its workspace took it; nothing answered; refused; no way there; an unknown
 * name; something other than its workspace there; its workspace, refusing this worker.
 */
export type WorkerReachResult = 'answered' | 'no-answer' | 'refused' | 'no-route' | 'no-name' | 'not-home' | 'rejected' | 'failed'

/**
 * Whether a worker reaches its workspace, as the worker found it (apps/host/src/worker/workerReach.ts): a worker calls its workspace, on
 * the addresses the workspace gave it, so only it can say. Each address with what came back, and its own network.
 */
export interface WorkerReach {
  readonly tried: ReadonlyArray<{ readonly address: string; readonly result: WorkerReachResult; readonly detail?: string }>
  readonly own: { readonly addresses: ReadonlyArray<string>; readonly tailscale: boolean }
}

/**
 * What asking a worker over SSH whether it reaches its workspace came to: what it found; `unknown`, its release can't say
 * (one from before it could); `off`, SSH can't reach it from here either, so it may be off or off this network;
 * `elsewhere`, the computer there is enrolled as another worker now, so nothing it finds is this worker's.
 */
export type WorkerReachFound =
  | { readonly kind: 'reach'; readonly reach: WorkerReach }
  | { readonly kind: 'unknown' }
  | { readonly kind: 'off' }
  /** The computer there is enrolled as another worker now, as with another workspace: nothing there is this worker's. */
  | { readonly kind: 'elsewhere' }

/**
 * What came of taking a removed worker off its computer, as found over SSH once its uninstall ran there
 * (apps/worker/src/uninstall.rs): `done`, what stays of it (its folders, its unit files), none where it is all gone, and
 * whether the sandbox's AppArmor rule stays (`rule`), which only root takes away, the window saying the line that does;
 * `elsewhere`, the computer there is enrolled as another worker now, which nothing touched; `off`, SSH can't reach it
 * from here, so it may be off or off this network; `unknown`, it couldn't be found out, nor whose its files there are.
 */
export type WorkerUninstall =
  | { readonly kind: 'done'; readonly stays: ReadonlyArray<string>; readonly rule: boolean }
  | { readonly kind: 'elsewhere' }
  | { readonly kind: 'off' }
  | { readonly kind: 'unknown' }

export interface WorkerSetup {
  /** Where it is reached: as the person gave it, then as the worker's own user where Althar made one. */
  readonly target: SshWorkspaceTarget
  /** As the person knows it: the host they gave. */
  readonly name: string
  /**
   * `running` a step; `trust`, its SSH host key seen for the first time, the person's to trust; `enroll`, its key made,
   * for the window's workspace to sign; `failed`; `done`, started as a service.
   */
  readonly phase: 'running' | 'trust' | 'enroll' | 'failed' | 'done'
  /** The step it is at, as `WORKER_STEPS` has them. */
  readonly at: number
  readonly progress?: { readonly bytes: number; readonly total: number }
  readonly hostKey?: { readonly host: string; readonly type: string; readonly fingerprint: string }
  /** What stopped it, by its code; with SSH's or the worker's own last words where it said. */
  readonly problem?: { readonly code: string; readonly said?: string }
  /** The worker's own public key, SPKI DER, base64url: what its workspace signs. */
  readonly publicKey?: string
  /** What it found looking the machine over: Linux · arm64 · 62 GB free. */
  readonly facts?: string
  /** The release is sent from here, as the machine couldn't download it. */
  readonly sending?: boolean
  /** The release it was given. */
  readonly version?: string
  /** The worker it became, once its workspace signed it and it started. */
  readonly workerId?: string
  readonly agents?: ReadonlyArray<WorkerAgent>
  /** What its check found, once it ran; none from a release that doesn't check itself. */
  readonly check?: WorkerCheck
  /** Its check runs now, again or after allowing the sandbox. */
  readonly checking?: boolean
  /** Once it should have connected and hasn't: whether it reaches its workspace, as it found over SSH. */
  readonly reach?: WorkerReachFound
  /** That is being found out now. */
  readonly reaching?: boolean
  /** What ran, a line each, for What it ran. */
  readonly log: ReadonlyArray<string>
}

export type WorkerSetupAction =
  | { readonly kind: 'trust' }
  /** What the window's workspace gave once it signed the worker's key. */
  | { readonly kind: 'enroll'; readonly grant: WorkerGrant }
  | { readonly kind: 'stop' }
  | { readonly kind: 'again' }
  /** The window's workspace didn't sign the worker's key: its words, for main to keep in the log. */
  | { readonly kind: 'unsigned'; readonly said?: string | undefined }
  | { readonly kind: 'dismiss' }
  /** Its check again, once added. */
  | { readonly kind: 'check' }
  /** What only root may do to let its sandbox start, with sudo over SSH, where its login may without a password. */
  | { readonly kind: 'sandbox' }
  /** Added and checked, but not connected: whether it reaches its workspace, found out over SSH, given the workspace's addresses now. */
  | { readonly kind: 'reach'; readonly addresses?: ReadonlyArray<string> }

/** An agent's sign-in on a worker, as its steps come: the sign-in flow's own, and a page to open in the browser here. */
export type WorkerSignInEvent =
  | { readonly kind: 'browser'; readonly link: string | null; readonly paste: boolean }
  /** The agent's own program, downloading to the worker before its sign-in starts; its whole where it is known. */
  | { readonly kind: 'getting'; readonly bytes: number; readonly totalBytes?: number }
  /** Its sign-in is its own command, run in a terminal here: this line reaches the worker over SSH and runs it there. */
  | { readonly kind: 'terminal'; readonly command: string }
  | { readonly kind: 'device'; readonly code: string; readonly page: string; readonly minutes: number }
  | { readonly kind: 'open'; readonly url: string }
  | { readonly kind: 'refused'; readonly message: string }
  | { readonly kind: 'done'; readonly who: string | null; readonly plan: string | null }
  | { readonly kind: 'failed'; readonly message: string }
  /** Checked again once it ended: the worker's agents, and whether it started again to say so. */
  | { readonly kind: 'agents'; readonly agents: ReadonlyArray<WorkerAgent> }
  /** Its check after the sign-in: the agent signed in, started once. */
  | { readonly kind: 'checked'; readonly check: WorkerCheck }

/**
 * Whether the newest host release can add a worker: `ready`, with its version and where its files are (the code's line
 * takes them from there); `none`, with the newest release's version where there is one.
 */
export type WorkerReleaseState =
  | { readonly kind: 'ready'; readonly version: string; readonly base: string }
  | { readonly kind: 'none'; readonly newest: string | null }

export interface WorkersHost {
  /** Whether a release can add a worker, found out once in a while, or afresh with `fresh`; it throws where it can't be found out. */
  readonly release: (fresh?: boolean) => Promise<WorkerReleaseState>
  readonly setup: () => Promise<WorkerSetup | null>
  /** Starts adding the worker at `target`; `here`: the window's workspace is this computer, so the address SSH came from reaches it. */
  readonly setUp: (target: SshWorkspaceTarget, here: boolean) => Promise<void>
  readonly act: (action: WorkerSetupAction) => Promise<void>
  readonly onSetup: (listener: (setup: WorkerSetup | null) => void) => () => void
  /** An agent's sign-in on the worker at `ssh`, its steps told to `onSignIn`. */
  readonly signIn: (ssh: string, agent: string, way: 'browser' | 'device') => Promise<void>
  readonly signInAct: (action: { readonly paste: string } | { readonly cancel: true }) => Promise<void>
  readonly onSignIn: (listener: (event: WorkerSignInEvent) => void) => () => void
  /**
   * The worker's agents and their sign-ins, by its whole check now over SSH: each signed in started once, as a task would,
   * and whether it did, with why where not. It fails where the check couldn't run.
   */
  readonly agents: (ssh: string) => Promise<WorkerCheck['agents']>
  /**
   * Whether the worker's sandbox starts, by its check run now over SSH, as Check again runs it: said as soon as the check
   * sees it, as an administrator's fix left it. Null from a release that doesn't say it; it fails where the check couldn't run.
   */
  readonly check: (ssh: string) => Promise<WorkerCheck['sandbox'] | null>
  /**
   * Whether the worker at `ssh` reaches its workspace, as it finds now: each address its workspace gave it, and its own network.
   * `addresses`: where the workspace asks workers to reach it now, given it first, as a workspace that moved since needs.
   */
  readonly reach: (ssh: string, workerId: string, addresses?: ReadonlyArray<string>) => Promise<WorkerReachFound>
  /**
   * What came of the removed worker `workerId` at `ssh` taking itself off its computer, its uninstall waited for, or
   * started there where the computer is still enrolled as that worker.
   */
  readonly uninstall: (ssh: string, workerId: string) => Promise<WorkerUninstall>
}

const isObject = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null

export const isWorkerSetup = (value: unknown): value is WorkerSetup | null =>
  value === null ||
  (isObject(value) &&
    isObject(value.target) &&
    typeof value.target.target === 'string' &&
    typeof value.name === 'string' &&
    typeof value.phase === 'string' &&
    typeof value.at === 'number' &&
    Array.isArray(value.log))
