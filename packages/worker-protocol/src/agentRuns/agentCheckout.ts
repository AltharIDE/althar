/** The most a worker that doesn't keep history (one set up before it did) takes in one send: its whole bundle. */
export const MAX_WORKER_BUNDLE_BYTES = 128 * 1024 * 1024
/**
 * The most a worker that keeps each project's history takes in one send, as the protocol's 32-bit size allows. Only its
 * first send for a project carries the history; later ones carry what its copy lacks.
 */
export const MAX_WORKER_HISTORY_BYTES = 2 ** 32 - 1
/** The most commits of one project's history a worker says it holds, newest first. */
export const MAX_WORKER_HISTORY_COMMITS = 32
/** The most projects whose history a worker says it holds. */
export const MAX_WORKER_HISTORIES = 64
/** A size for the person: 12 KB, 3.4 MB, 81 MB, 1.2 GB. */
export const sendSizeWords = (bytes: number): string => {
  const units = [
    [1024 ** 3, 'GB'],
    [1024 ** 2, 'MB'],
    [1024, 'KB'],
  ] as const
  for (const [size, unit] of units) {
    if (bytes < size) continue
    const value = bytes / size
    return `${value < 10 ? Number(value.toFixed(1)) : Math.round(value)} ${unit}`
  }
  return `${bytes} bytes`
}

export const gitObjectId = /^(?:[a-f0-9]{40}|[a-f0-9]{64})$/

export interface WorkerCheckout {
  readonly size: number
  readonly sha256: Uint8Array
  readonly head: string
  /** The commit of the files it carries, which the worker keeps in its copy of the history as it takes it in. */
  readonly basis?: string
  /** The commit, in the bundle, whose tree is what the workspace has staged: staged on the worker too. */
  readonly staged?: string
  /**
   * Where the worker fetches the repository from first, with its own sign-in (a worker of version 2), and the commits of
   * it the bundle builds on, each one the host has. With it, a send of nothing (`size` 0) is the checkout at `head`.
   */
  readonly remote?: WorkerRemote
  /**
   * For a task's folder its worker keeps: the commits the workspace has of what it may be at there, its own head and the last
   * it took from it. A kept folder at none of them nor at a commit the send builds on, or with its files or what it staged
   * neither what the workspace last brought it to nor what the send brings it to, has what it holds set aside before it is
   * brought to the send (`WorkerAgentProcess.setAside`), never overwritten.
   */
  readonly known?: ReadonlyArray<string>
  readonly contents: (signal: AbortSignal) => AsyncIterable<Uint8Array>
}

/** The most commits a workspace names as holding as it asks for a checkpoint (apps/worker's agent_workspace.rs, `MOST_HELD`). */
export const MOST_HELD = 64

/**
 * Of the commits a workspace holds, those it names as it asks a worker for a checkpoint against `baseHead`: commits of
 * the same kind, at most `MOST_HELD`. The worker leaves them and their history out of the commits it sends, so a branch
 * that merged the project's main in brings home only what the workspace lacks (`AgentSnapshotRequest.holds`).
 */
export const heldFor = (holds: ReadonlyArray<string> | undefined, baseHead: string): Array<string> =>
  [...new Set(holds ?? [])].filter((commit) => gitObjectId.test(commit) && commit.length === baseHead.length).slice(0, MOST_HELD)

/**
 * Whether a checkpoint's commits agree with its head: none where its head is its base's, and some where it's new, but
 * where the workspace named commits it holds, one of which the head may be, or be in the history of.
 */
export const commitsAgree = (head: string, baseHead: string, commitsSize: number, holds: boolean): boolean =>
  head === baseHead ? commitsSize === 0 : commitsSize > 0 || holds

/** The most commits a workspace names it has of a kept folder's work (apps/worker's agent_workspace.rs, `KNOWN_MOST`). */
export const KNOWN_MOST = 16

/** Where a task's folder kept on its worker keeps what it had that its workspace didn't, as the run `runId` opened it. */
export const setAsideRef = (runId: string) => `refs/althar/set-aside/${runId}`

/** The most a task's folder says it has set aside, for each of its repositories (apps/worker's `SET_ASIDE_MOST`). */
export const SET_ASIDE_MOST = 16

/**
 * What a task's folder kept on its worker has set aside that its workspace hasn't taken yet, as a run opens it: in which
 * repository (none for a folder of one), by the run that set it aside, under `setAsideRef(runId)`, at its commit. It
 * stays there until its workspace has it and deletes that ref in the folder, so one a worker's stop or the workspace's failure
 * kept from coming back is said again as the folder next opens.
 */
export interface WorkerSetAside {
  readonly folderId?: string
  readonly runId: string
  readonly commit: string
}

/** A repository's code host, as a worker fetches it: its HTTPS address, and what of it a send builds on. */
export interface WorkerRemote {
  readonly url: string
  readonly have: ReadonlyArray<string>
  /**
   * The sign-in the workspace lends for this fetch alone, as git sends it (`http.extraHeader`, `Authorization: …`): its code
   * host connection's or its own git's. None where it has none to lend: the worker fetches with its own.
   */
  readonly header?: string
}

/** A header the workspace lends a worker's git: one line, `Name: value`, no longer than any host's token needs. */
export const validRemoteHeader = (header: string): boolean => header.length <= 8192 && /^[A-Za-z0-9-]+:[^\r\n\0]*$/u.test(header)

/** The most commits a send names as what it builds on. */
export const MAX_REMOTE_HAVE = 64

/** An address a worker may fetch from: HTTPS or SSH (or a folder of its own, `file://`, as tests use), never a credential in it, a line break or an option. */
export const validRemoteUrl = (url: string): boolean =>
  url.length > 0 &&
  url.length <= 2048 &&
  !/[\s\0]/u.test(url) &&
  !url.startsWith('-') &&
  (/^https:\/\/[^/@]+\//u.test(url) ||
    url.startsWith('file:///') ||
    /^ssh:\/\/[^/]+\//u.test(url) ||
    /^[A-Za-z0-9._-]+@[A-Za-z0-9.-]+:[^/]/u.test(url))

/** A branch a worker pushes a task to: a name git takes as one, and no option (`valid_branch` in the worker's agent_remote.rs). */
export const validBranchName = (branch: string): boolean =>
  branch.length > 0 &&
  branch.length <= 255 &&
  !/^[-/.]/u.test(branch) &&
  !/[/.]$/u.test(branch) &&
  !branch.endsWith('.lock') &&
  !branch.includes('..') &&
  !branch.includes('//') &&
  !branch.includes('@{') &&
  !branch.includes('/.') &&
  // eslint-disable-next-line no-control-regex -- A branch name has no control characters.
  !/[\x00-\x20\x7f~^:?*[\\]/u.test(branch)

const validRemote = (remote: WorkerRemote): boolean =>
  validRemoteUrl(remote.url) &&
  remote.have.length <= MAX_REMOTE_HAVE &&
  remote.have.every((commit) => gitObjectId.test(commit)) &&
  (remote.header === undefined || validRemoteHeader(remote.header))

/** What one send to a worker may be: whole and small for one that doesn't keep history, up to 4 GiB for one that does. */
export const sendLimitOf = (keepsHistory: boolean): number => (keepsHistory ? MAX_WORKER_HISTORY_BYTES : MAX_WORKER_BUNDLE_BYTES)

/** How much longer a send of `bytes` may take than a small one: as at 256 KiB a second, a slow link's pace. */
export const transferMsOf = (bytes: number): number => Math.ceil(bytes / (256 * 1024)) * 1_000

/**
 * How long a worker may take to fetch a repository from its code host before it takes its send in: a minute more than it
 * gives a repository's whole fetch (apps/worker's agent_remote.rs, an hour for its branches, a second try and the commits
 * it fetches by their ids together), so a large project's first fetch, still under way, never times its start out.
 */
export const REMOTE_FETCH_MS = 61 * 60_000

/** How long the fetches of a start's repositories may take, one after another: none where none fetches. */
export const fetchMsOf = (checkouts: ReadonlyArray<Pick<WorkerCheckout, 'remote'> | undefined>): number =>
  checkouts.filter((checkout) => checkout?.remote !== undefined).length * REMOTE_FETCH_MS

export const validCheckout = (checkout: WorkerCheckout, maxBytes = MAX_WORKER_BUNDLE_BYTES): boolean =>
  Number.isSafeInteger(checkout.size) &&
  // Nothing to send only where the worker fetches it all from the host.
  (checkout.size > 0 || checkout.remote !== undefined) &&
  (checkout.remote === undefined || validRemote(checkout.remote)) &&
  checkout.size <= maxBytes &&
  checkout.sha256.byteLength === 32 &&
  gitObjectId.test(checkout.head) &&
  (checkout.known === undefined || (checkout.known.length <= KNOWN_MOST && checkout.known.every((one) => gitObjectId.test(one))))

export const sourceOf = (checkout: WorkerCheckout) => ({
  size: checkout.size,
  sha256: checkout.sha256,
  head: checkout.head,
  ...(checkout.staged === undefined ? {} : { index: checkout.staged }),
  ...(checkout.remote === undefined
    ? {}
    : { remote: { url: checkout.remote.url, have: [...checkout.remote.have], header: checkout.remote.header ?? '' } }),
  ...(checkout.known === undefined ? {} : { known: [...checkout.known] }),
})
