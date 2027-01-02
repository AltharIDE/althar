import { randomUUID } from 'node:crypto'
import { existsSync } from 'node:fs'
import { mkdtemp, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { dirname, isAbsolute, join, posix } from 'node:path'
import { PassThrough, Readable } from 'node:stream'
import { AgentRequestFailed, AgentStartFailed, cleanUp } from '@althar/provider-adapters'
import {
  acceptWorkerPatch,
  heldCommits,
  changesIn,
  keepWorkerPatchAside,
  prepareWorkerRefs,
  prepareWorkerFolder,
  type WorkerGitState,
  type WorkerSendLimits,
} from './workerFolder'
import type {
  AssignedRepository,
  WorkerAdmin,
  WorkerFetchSource,
  WorkerExecution,
  WorkerExecutionPlatform,
  WorkerAway,
  WorkerOpening,
  WorkerOwned,
  WorkerSetAside,
  WorkerSetupOutcome,
} from '../../store/plans/workerExecution'
import { WorkerPushFailed } from '../../store/plans/workerExecution'
import { AgentRunOutcome } from '@althar/worker-protocol'
import {
  HELPER_GONE,
  isWorkerBusy,
  KEPT_RUN_GONE,
  MAX_WORKER_BUNDLE_BYTES,
  MAX_WORKER_SET_BYTES,
  type AgentRunAssignment,
  type AgentWorkerPool,
  unreadyOf,
  type WorkerAgentProcess,
  type BringingBack,
  type WorkerBrought,
  type WorkerManagedCommand,
  type WorkerManagedProcess,
  sendSizeWords,
  type WorkerSetup,
  type WorkerTeardown,
  type WorkerTorn,
  type WorkerSkillFile,
  KNOWN_MOST,
  setAsideRef,
  WORKER_UPDATE_UNSUPPORTED,
  WorkerGone,
} from '@althar/worker-protocol/agent-runs'
import { CANVASES_FOLDER, cantFetchWords, relayWorkerNamesOf } from '@althar/contracts'
import { Cause, Duration, Effect, Exit, Option, Result, Scope, Semaphore } from 'effect'

import type { GitFailed } from '../../kit/errors/errors'
import { homeCopyFile } from '../../kit/files/homeCopyFile'
import { git, gitOutcome, treeOf } from '../../kit/git/git'
import { keptFolderKnown } from '../../workspace/workers/workerPush'
import { updatePending, WorkerTaken } from '../../store/plans/workerWait'
import { bringCanvases, homeCanvasDigests, mirrorCanvases, readHomeCanvases, type CanvasDigests } from './canvasMirror'
import { WorkerWorkspaceError } from './errors'
import type { WorkerEnrollment } from './network'
import type { EnrolledWorker } from './store'

/** What a helper may say on a worker that the workspace hasn't read yet, before it is stopped for saying too much. */
const HELPER_BUFFER_BYTES = 128 * 1024
/** A lead's, beside its run's idle agent: as much as a busy workspace may leave unread of a long turn's output for a while. */
const LEAD_BUFFER_BYTES = 8 * 1024 * 1024

/**
 * How long a task's folder taken up again after the workspace restarted stays open with nothing using it: its lead, or a
 * command run again, joins it as it was, setup and builds and all, rather than a folder opened afresh.
 */
export const TAKEN_UP_FOR = Duration.minutes(10)
/** How long a move waits for what is starting in a task's folder to start, so it stops that too. */
const STARTS_FOR = Duration.seconds(30)
/** How long the task waits for a folder its worker kept to be taken up as the worker's stream comes back, before it opens one. */
const TAKING_UP_FOR = Duration.seconds(20)
/**
 * What a worker's send of a task's work says: the commit its checkout is at, whether its commits come as a bundle or the workspace
 * has them all already (`none`), and whether anything there isn't committed; the bundle follows, base64, to its end line.
 */
const SENT_LINE = /^althar-sent ([0-9a-f]{40}|[0-9a-f]{64}) (bundle|none)( dirty)?\r?$/mu
const SENT_END = /^althar-sent-end\r?$/mu
/** The most of a send's own words kept to show where it fails. */
const SEND_SAID_MOST = 16_384
/** The most a send may bring, base64 as it comes: a task's commits the workspace hasn't, not a repository's history. */
const SEND_MOST = Math.ceil((MAX_WORKER_BUNDLE_BYTES * 4) / 3) + 1_048_576
const COMMIT = /^[0-9a-f]{40}(?:[0-9a-f]{24})?$/u
/**
 * The script a worker sends a task's work back with, in the task's folder there (`pushIn`): its checkout's commits the
 * workspace doesn't have (`known` are what it has), as a git bundle, base64 so a terminal between carries it as it is; nothing
 * where the workspace has its head already. Nothing goes to the code host: what the person hasn't let go up stays between the
 * worker and the workspace, and the workspace publishes it after what holds it. `ref` sends another of its refs, under its name: what
 * the folder set aside as it opened again (`setAsideRef`).
 */
export const sendScript = (known: ReadonlyArray<string>, ref = 'HEAD') =>
  [
    'set -e',
    `h=$(git rev-parse --verify '${ref.replaceAll("'", '')}^{commit}')`,
    'd=$(git status --porcelain | head -c 1)',
    'not=""',
    `for c in ${known.filter((one) => COMMIT.test(one)).join(' ')}; do`,
    '  git cat-file -e "$c^{commit}" 2>/dev/null || continue',
    '  if git merge-base --is-ancestor "$h" "$c"; then echo "althar-sent $h none${d:+ dirty}"; exit 0; fi',
    '  not="$not ^$c"',
    'done',
    // Where the worker's own temporary folder is, as a sandboxed or macOS login has it: not always /tmp.
    't=$(mktemp -d "${TMPDIR:-/tmp}/althar-send.XXXXXX")',
    `trap 'rm -rf "$t"' EXIT`,
    `git bundle create "$t/b" '${ref.replaceAll("'", '')}' $not 2>"$t/e" || { cat "$t/e"; exit 1; }`,
    'echo "althar-sent $h bundle${d:+ dirty}"',
    'base64 < "$t/b"',
    'echo althar-sent-end',
  ].join('\n')
/** What git said of a push that didn't go, as the host said it where it did: its own lines, not its progress. */
const gitSaid = (said: string) => {
  const lines = said
    .split(/\r?\n/u)
    .map((line) => line.trim())
    .filter((line) => /^(?:fatal:|error:|remote:|!|hint: Updates were rejected)/u.test(line) && !/^remote:\s*$/u.test(line))
  const shown = (
    lines.length > 0
      ? lines
      : said
          .split(/\r?\n/u)
          .filter((line) => line.trim() !== '')
          .slice(-3)
  ).join(' ')
  return shown.length > 600 ? `${shown.slice(0, 599)}…` : shown
}
/** As many refs as the workspace keeps bringing to a task's folder, the latest: as many as one bring sets. */
const CARRIED_REFS = 16
/** How often a worker is told again which task folders to keep, where its connection went before it said which it let go, and how soon. */
const TOLD_AGAIN = 5
const TOLD_AGAIN_AFTER = Duration.seconds(1)

const OBJECT = /^[0-9a-f]{40}(?:[0-9a-f]{24})?$/
/** What the workspace keeps of a task's folder open on a worker, to take it up again after a restart (`WorkerLedger.folders`). */
interface FolderRecord {
  readonly projectId: string
  readonly folderId: string
  readonly entries: ReadonlyArray<{
    readonly worktree: string
    readonly directory: string
    readonly folderId?: string
    readonly base: WorkerGitState
    /**
     * What its sync was taking in as the workspace went, kept as it starts writing: landed already as far as its checkout here
     * now has the changes it makes (`changesIn`).
     */
    readonly pending?: { readonly head: string; readonly tree: string }
    /** Its last changes kept beside its checkout as its worker came back without the folder (`bringBack`): none to ask for. */
    readonly settled?: boolean
  }>
  /**
   * The canvases above a repository set's repositories as the workspace and its worker last agreed on them, each by its digest:
   * what tells, as the worker comes back without its run, which of the two changed one since (`bringCanvases`).
   */
  readonly canvases?: CanvasDigests
  /**
   * Let go while its worker was away, as when its task stopped or settled then: its run owes a stop. As the worker comes
   * back it is stopped there, not taken up, so what its lead did after its last checkpoint doesn't come into the task.
   */
  readonly letGo?: true
  /** All of its work was pushed, as the workspace last knew it: a folder taken up again without it stays open until a push. */
  readonly pushed?: true
}
/**
 * A record as the ledger keeps it, which a release before or after this one reads too: its folder's id under
 * `workspaceId` and the workspace's own tree under `home`, the keys every release has kept it by.
 */
type StoredEntry = Omit<FolderRecord['entries'][number], 'folderId' | 'base'> & {
  readonly workspaceId?: string
  readonly base: Omit<WorkerGitState, 'workspace'> & { readonly home?: string }
}
type StoredRecord = Omit<FolderRecord, 'folderId' | 'entries'> & {
  readonly workspaceId: string
  readonly entries: ReadonlyArray<StoredEntry>
}
const storedOf = ({ folderId, entries, ...record }: FolderRecord) =>
  JSON.stringify({
    ...record,
    workspaceId: folderId,
    entries: entries.map(({ folderId: id, base: { workspace, ...base }, ...entry }) => ({
      ...entry,
      ...(id === undefined ? {} : { workspaceId: id }),
      base: { ...base, ...(workspace === undefined ? {} : { home: workspace }) },
    })),
  } satisfies StoredRecord)
const recordOf = (text: string | undefined): FolderRecord | undefined => {
  if (text === undefined) return undefined
  try {
    const value = JSON.parse(text) as Partial<StoredRecord>
    const entries = value.entries
    if (
      typeof value.projectId !== 'string' ||
      typeof value.workspaceId !== 'string' ||
      !Array.isArray(entries) ||
      entries.length === 0 ||
      entries.some(
        (entry) =>
          typeof entry?.worktree !== 'string' ||
          !isAbsolute(entry.worktree) ||
          typeof entry.directory !== 'string' ||
          (entry.workspaceId !== undefined && typeof entry.workspaceId !== 'string') ||
          !OBJECT.test(entry.base?.head ?? '') ||
          !OBJECT.test(entry.base?.tree ?? '') ||
          (entry.base.home !== undefined && !OBJECT.test(entry.base.home)) ||
          (entry.pending !== undefined && (!OBJECT.test(entry.pending.head ?? '') || !OBJECT.test(entry.pending.tree ?? ''))) ||
          (entry.settled !== undefined && typeof entry.settled !== 'boolean'),
      )
    )
      return undefined
    const { workspaceId, ...record } = value as StoredRecord
    return {
      ...record,
      folderId: workspaceId,
      entries: record.entries.map(({ workspaceId: id, base: { home, ...base }, ...entry }) => ({
        ...entry,
        ...(id === undefined ? {} : { folderId: id }),
        base: { ...base, ...(home === undefined ? {} : { workspace: home }) },
      })),
    }
  } catch {
    return undefined
  }
}

const unavailable = (error: unknown): string => {
  // One with no words of its own is still named, never an empty reason.
  if (error instanceof Error) return error.message || error.name
  return typeof error === 'string' ? error : 'The worker connection was lost.'
}

/** A send that couldn't be made, in the words it gives where it gives any (what is too large, and what to do), not git's. */
/** Why Althar stopped an agent on a worker whose words came faster than the workspace took them in. */
const SAID_TOO_MUCH = 'It said more at once than the workspace could take in, so Althar stopped it.'
const saidPlainly = (error: GitFailed): Error | GitFailed => (error.reason === undefined ? error : new Error(error.reason))

const setupOutcome = (report: { exitCode: number; timedOut: boolean; outputTail: Uint8Array }): WorkerSetupOutcome => ({
  code: report.exitCode,
  timedOut: report.timedOut,
  output: Buffer.from(report.outputTail).toString('utf8'),
})

/** The workspace's ledger of its workers, as its listener keeps it open: who is enrolled, and taking one out. */
export interface WorkerLedger {
  readonly workers: () => ReadonlyArray<EnrolledWorker>
  readonly revoke: (workerId: string) => void
  /** Where a worker may reach the workspace now, `host:port`, best first. */
  readonly addresses?: () => ReadonlyArray<string>
  /**
   * The run a worker's reservation still holds, by the folder it holds: kept from its start until the worker says it
   * ended, through a dropped connection, so it holds the folder while it may still be at work there.
   */
  readonly outstanding?: (workerId: string) => ReadonlyArray<{ readonly runId: string; readonly folderId: string }>
  /**
   * What the workspace keeps of each task folder a worker holds for it, by its run, while the run is outstanding: what taking it
   * up again after a restart needs. Text it reads back as it kept it.
   */
  readonly folders?: {
    readonly keep: (runId: string, record: string) => boolean
    readonly drop: (runId: string) => void
    readonly of: (workerId: string, runId: string) => string | undefined
    /** Marks one its worker stopped keeping before the workspace took it up: kept past its run's end, to say so. */
    readonly lose?: (runId: string) => void
    /** Those marked so, with their workers, until the task's folder opens again (`forget`). */
    readonly lost?: () => ReadonlyArray<{ readonly runId: string; readonly workerId: string; readonly record: string }>
    readonly forget?: (runId: string) => void
  }
  /** Where the workspace is its own authority for its workers: adding them, and their projects. */
  readonly managed?: WorkerEnrollment
}

/**
 * Where a task's work runs when it runs on a worker, from the pool of workers connected now (`active`); with the
 * workspace's ledger (`ledger`), its own list of every worker it enrolled, connected or not, and taking one out.
 */
export const workerExecution = (
  activePool: () => AgentWorkerPool | undefined,
  ledger?: () => WorkerLedger | undefined,
  /** Opens the workspace's worker port, now, where it isn't open: where given, the workspace adds workers itself. */
  open?: () => Effect.Effect<WorkerLedger, string>,
  /** How long a folder taken up again after a restart stays open with nothing using it (`TAKEN_UP_FOR`). */
  takenUpFor: Duration.Duration = TAKEN_UP_FOR,
): WorkerExecutionPlatform => {
  /** What holds a worker's update back: a task the workspace readies there. It's told once that's let go (`retryUpdate`). */
  const updateHeld = (workerId: string) => readying(workerId).length > 0
  let told: AgentWorkerPool | undefined
  /** Its workers' pool, told what holds their updates back the first time the workspace reaches it. */
  const active = () => {
    const found = activePool()
    if (found !== undefined && found !== told) {
      found.holdUpdatesWhile(updateHeld)
      told = found
    }
    return found
  }
  /**
   * A task's folder open on a worker: the run the workspace started there for it, and everything of the task that works in it.
   * A worker on a release that starts agents beside its run's own (`shared`) keeps it open while anything of the task uses
   * it, its lead, its helpers or a command the person ran, each counted; its own agent stays idle, and the folder closes,
   * its work brought back first, once the last of them ends. On an older worker its lead is the run's own agent, and the
   * folder lasts as long as that lead does.
   */
  interface Hold {
    readonly workerId: string
    readonly projectId: string
    readonly folderId: string
    readonly agent: WorkerAgentProcess
    readonly shared: boolean
    /** Opened with no agent of its own, and kept by the worker through the workspace's absence, to take up again. */
    readonly kept: boolean
    readonly entries: ReadonlyArray<HoldEntry>
    /** What a lead's tool reads first of the folder, its canvases, brought into the workspace's: none of its other work comes. */
    readonly checkpoint: WorkerExecution['checkpoint']
    readonly toolPort: number
    readonly workspaceToolPort: number
    /** What a helper's copy sent to the worker may leave out: what its copy of the history held, and what this run sent it. */
    readonly limits: WorkerSendLimits
    /** What its opening found: the setup's outcome, and what went to the worker. */
    readonly opened: Pick<WorkerExecution, 'setup' | 'repositorySetup' | 'sent'>
    agents: number
    commands: number
    /** What runs in it, each by how it is stopped: what a move stops before its last sync, so nothing writes after it. */
    readonly running: Set<() => Promise<void>>
    /** How many are starting in it now: a move waits for them to start, and stops them too. */
    starting: number
    /** Taken up after a restart, held a while for its lead or a command to join: let go at once where its task settles. */
    lingering?: boolean
    /** Its last sync under way, with nothing using it: still open, and read from, until that lands. */
    closing: boolean
    /** Closed: its run stopped, or gone with the worker. */
    closed: boolean
    /**
     * Something ran in it since its work was last pushed (an agent, a command): the worker's checkout is the task's only copy
     * of what it did, so the folder stays open there, its work with it, until a push takes it all or its task settles.
     */
    unpushed: boolean
    /**
     * The repositories of it, by their worktree here, whose last push took all of their work, nothing running there: it is
     * pushed once each of its repositories is, not its first. Anything starting there empties it.
     */
    pushedClean: Set<string>
    /**
     * What ran in it was stopped by a move, each confirmed stopped by its worker, and nothing has started since: a push now
     * takes all of its work, whatever still counts as using it.
     */
    stilled?: boolean
    /** Pushes under way from it: it stays open for them. */
    pushing: number
    /** Its task settled, or moved off: it closes once nothing uses it, pushed or not. */
    settled?: boolean
    /** Its canvases above a repository set's repositories as the workspace and the worker last agreed on them (`FolderRecord`). */
    canvases?: CanvasDigests
    /** Some of the workspace's canvases didn't get there as it opened: one the worker hasn't isn't one it removed. */
    canvasesUnsent?: boolean
    scope?: Scope.Closeable
  }
  /** A repository of an open folder: its worktree here, its folder there, and what the workspace last took of it. */
  interface HoldEntry {
    readonly worktree: string
    readonly directory: string
    readonly folderId: string | undefined
    base: WorkerGitState
    /** What its sync is taking in now, kept as it starts writing, so a restart in between can tell how far it got. */
    pending?: { readonly head: string; readonly tree: string }
    /** The commit the folder last sent back of its checkout (`pushFrom`), which it has: kept while the workspace runs. */
    came?: string
  }
  /** Each worktree of a task whose folder is open on its worker, by the hold it is in, and its folder there. */
  const openFolders = new Map<string, { readonly hold: Hold; readonly directory: string; readonly folderId: string | undefined }>()
  /** Holds closing, by the task's own worktree: the task opening again there waits for it. */
  const closing = new Map<string, Promise<void>>()
  /** Where a folder closed without its last changes coming back, by worktree: whose, why, and what to say of the workspace's copy. */
  const behindAt = new Map<
    string,
    { readonly workerId: string; readonly why: 'offline' | 'kept' | 'lost' | 'stopped'; readonly words: string }
  >()
  const fellBehind = (
    worktree: string,
    workerId: string,
    why: 'offline' | 'kept' | 'lost' | 'stopped',
    words = behindWords(workerId, why),
  ) => behindAt.set(worktree, { workerId, why, words })
  /**
   * Runs whose folder's last changes come back as their worker reconciles them (`kept.bringBack`), each by when that try
   * is over: not lost unless they don't, and one try at a time.
   */
  const bringing = new Map<string, Promise<void>>()
  /**
   * Each worktree whose task's folder is opening on its worker now, or being taken up again, by when that is over: a ref
   * asked for meanwhile waits for it, then goes into the open folder, so nothing joins it before what it was asked to have.
   */
  const openingNow = new Map<string, Promise<void>>()
  const whileOpening = <A, E, R>(worktrees: ReadonlyArray<string>, effect: Effect.Effect<A, E, R>) =>
    Effect.suspend(() => {
      let over!: () => void
      const done = new Promise<void>((resolve) => {
        over = resolve
      })
      for (const worktree of worktrees) openingNow.set(worktree, done)
      return effect.pipe(
        Effect.ensuring(
          Effect.sync(() => {
            for (const worktree of worktrees) if (openingNow.get(worktree) === done) openingNow.delete(worktree)
            over()
          }),
        ),
      )
    })
  /**
   * Refs the workspace brought for a task's worktree, by name, at their commits: brought again each time its folder opens on its
   * worker, as a start carries only the task's own commit there, so its lead finds them whichever folder it works in.
   */
  const carried = new Map<string, Map<string, string>>()
  /** Task folders moving off a worker, by worker and worktree: nothing opens them there again until the move is done. */
  const barred = new Set<string>()
  /**
   * Where each worktree's task was last placed by a move here (a worker's id, or none for the workspace): a start that read its
   * place before the move doesn't open it where it no longer works.
   */
  const placedOn = new Map<string, string | null>()
  /** How many times each worktree's folder moved: an opening under way as one did doesn't take hold. */
  const moves = new Map<string, number>()
  const movesOf = (worktrees: ReadonlyArray<string>) => worktrees.reduce((sum, one) => sum + (moves.get(one) ?? 0), 0)
  const barKey = (workerId: string, worktree: string) => `${workerId}\0${worktree}`
  /** One opening at a time for each task: a lead and a command asking together share the one folder. Tasks open side by side. */
  const openings = new Map<string, Semaphore.Semaphore>()
  const openingOf = (worktree: string) => {
    const found = openings.get(worktree)
    if (found !== undefined) return found
    const made = Semaphore.makeUnsafe(1)
    openings.set(worktree, made)
    return made
  }
  /** Whether a worker runs tasks side by side, as its streams say: an older release runs one at a time. */
  const sideBySide = (workerId: string) => (active()?.connected() ?? []).some((one) => one.workerId === workerId && one.sideBySide === true)
  /**
   * Whether a worker keeps each task's folder for the task, not a run: the task's own there, made once and brought to the
   * workspace's send as each run opens it, its branch pushed from it, until the workspace no longer names it to keep (`tellKeeps`).
   */
  const keepsFolders = (workerId: string) =>
    (active()?.connected() ?? []).some((one) => one.workerId === workerId && one.keepsTaskFolders === true)
  /** How a task's folder opens on its worker, by its worktree, as the runtime finds it: given once by it (`openingOn`). */
  let openingBy: ((worktree: string) => Promise<WorkerOpening | null>) | undefined
  /** Who hears of what a task's folder set aside on its worker as it opened again: given once by the runtime (`setAsideOn`). */
  let setAsideBy: ((kept: WorkerSetAside) => Promise<void>) | undefined
  /** Who hears how the teardowns a worker ran as it let task folders go went: given once by the runtime (`tornOn`). */
  let tornBy: ((workerId: string, torn: ReadonlyArray<WorkerTorn>) => Promise<void>) | undefined
  /** The task folders each worker is to keep, as the runtime finds them: given once by it (`ownedOn`). */
  let ownedBy: ((workerId: string) => Promise<WorkerOwned>) | undefined
  /** What tells each worker which task folders to keep now, by worker: one at a time, and once more where asked meanwhile. */
  const telling = new Map<string, { again: boolean }>()
  /**
   * Tells a connected worker that keeps task folders which of them to keep: its tasks the runtime finds placed there and
   * not settled, and any it has open now or readies for this workspace. Each other of the workspace's projects there it lets go,
   * save one a run of its has open. Said in the log where it can't.
   */
  const tellKeeps = (workerId: string): void => {
    const pool = active()
    const find = ownedBy
    if (pool === undefined || find === undefined || !keepsFolders(workerId)) return
    const under = telling.get(workerId)
    if (under !== undefined) {
      under.again = true
      return
    }
    const state = { again: false }
    telling.set(workerId, state)
    const tell = async (): Promise<void> => {
      const owned = await find(workerId)
      const open = holdsOn(workerId).map((hold) => ({ projectId: hold.projectId, folderId: hold.folderId }))
      const folders = [...owned.folders, ...open]
      const { dropped, torn } = await pool.keepFolders(workerId, owned.projectIds, folders)
      if (dropped.length > 0) void Effect.runPromise(Effect.logInfo(`${nameOf(workerId, true)} let go ${dropped.length} task folders`))
      // Each torn down first, where it kept a teardown: one that didn't go through is said in its task's thread.
      if (torn.length > 0) await tornBy?.(workerId, torn)
    }
    const told = (lost = 0): Promise<void> =>
      tell().catch((error: unknown) =>
        // The stream it was told on may end first, as a run's does once it stopped there, another beside it.
        error instanceof WorkerGone && lost < TOLD_AGAIN
          ? Effect.runPromise(Effect.sleep(TOLD_AGAIN_AFTER)).then(() => told(lost + 1))
          : Effect.runPromise(Effect.logWarning('Could not tell a worker which task folders to keep', unavailable(error))),
      )
    const round = (): Promise<void> =>
      told().then(() => {
        if (!state.again) return
        state.again = false
        return round()
      })
    void round().finally(() => telling.delete(workerId))
  }
  /** Tells each connected worker that keeps task folders which to keep: once a task settles or moves, any of them may hold it. */
  const tellAllKeeps = () => {
    for (const { workerId } of active()?.connected() ?? []) tellKeeps(workerId)
  }
  /** Whether a worker opens a task's folder with no agent of its own, kept through the workspace's absence. */
  const opensFolders = (workerId: string, projectId: string) =>
    (active()?.list(projectId) ?? []).some((one) => one.workerId === workerId && one.capabilities.some((cap) => cap.folderRuns === true))
  /** The workspace's own tools' port, as the runtime said it: what a folder taken up after a restart reaches its tools by. */
  let workspaceToolPort: number | undefined
  /** The worker as the person named it, or in words that start a sentence (`start`) or go in one. */
  const nameOf = (workerId: string, start = false) => named().get(workerId) ?? (start ? 'The worker' : 'the worker')
  /** What the workspace's copy of a task is, where its folder on its worker ended or is away: as its branch was last pushed. */
  const behindWords = (workerId: string, why: 'offline' | 'kept' | 'lost' | 'stopping' | 'stopped') =>
    why === 'offline'
      ? `${nameOf(workerId, true)} went offline, and what was done in the task’s folder there since its branch was last pushed went with it. The task’s branch is as it was last pushed.`
      : why === 'stopping'
        ? `${nameOf(workerId, true)} isn’t connected, so what runs in the task’s folder there stops once it’s back. What wasn’t pushed from there doesn’t come into the task.`
        : why === 'stopped'
          ? `${nameOf(workerId, true)} wasn’t connected as the task’s folder there was let go, so what wasn’t pushed from there didn’t come into the task.`
          : why === 'kept'
            ? `${nameOf(workerId, true)} isn’t connected. It keeps the task’s folder there, with what was done since its branch was last pushed, which goes up once it’s back.`
            : `${nameOf(workerId, true)} stopped keeping the task’s folder before the workspace could take it up again, so what wasn’t pushed from there went with it.`
  /** A task's last changes on its worker that haven't come back yet, and why: they stay there until they do. */
  const shortWords = (workerId: string, why: string) =>
    `${nameOf(workerId, true)} came back without the task’s folder, and its last changes there haven’t come back yet: ${why} They stay on ${nameOf(workerId)}, and come back as it reconnects.`
  /** A task's last changes on its worker, kept beside its checkout here, which had moved on meanwhile. */
  const asideWords = (workerId: string, ref: string) =>
    `${nameOf(workerId, true)} came back without the task’s folder, and the task’s checkout here had changed meanwhile, so its last changes there are kept beside it, at ${ref} in its repository.`
  /** The open folder of a worktree, for this worker and project, while its run is still the worker's. */
  const holdAt = (input: { readonly worktree: string; readonly workerId: string; readonly projectId: string }) => {
    const found = openFolders.get(input.worktree)
    if (found === undefined || found.hold.closed || found.hold.workerId !== input.workerId || found.hold.projectId !== input.projectId)
      return undefined
    // Away, as when the connection to its worker dropped, it is still the task's: the worker keeps it, and its lead in it.
    return found.hold.agent.ownsRun() || found.hold.agent.away?.() === true ? found : undefined
  }
  /** Whether a worker starts agents beside its run's own for a project: what a shared folder needs. */
  const shares = (workerId: string, projectId: string, providerId: string, skills: boolean) =>
    (active()?.list(projectId) ?? []).some(
      (one) =>
        one.workerId === workerId &&
        one.capabilities.some(
          (cap) =>
            cap.providerId === providerId &&
            cap.helperAgents === true &&
            cap.managedCommands === true &&
            (!skills || cap.helperSkillFiles === true),
        ),
    )
  const forget = (hold: Hold) => {
    for (const entry of hold.entries) if (openFolders.get(entry.worktree)?.hold === hold) openFolders.delete(entry.worktree)
    releaseIdle(hold.workerId)
  }
  /** Keeps what taking a kept folder up again needs, as its last sync left it: nothing for one the worker doesn't keep. */
  const save = (hold: Hold) => {
    const folders = ledger?.()?.folders
    if (!hold.kept || folders === undefined) return
    const record: FolderRecord = {
      projectId: hold.projectId,
      folderId: hold.folderId,
      entries: hold.entries.map(({ worktree, directory, folderId, base, pending }) => ({
        worktree,
        directory,
        ...(folderId === undefined ? {} : { folderId }),
        base,
        ...(pending === undefined ? {} : { pending }),
      })),
      ...(hold.canvases === undefined ? {} : { canvases: hold.canvases }),
      ...(hold.unpushed ? {} : { pushed: true as const }),
    }
    folders.keep(hold.agent.runId, storedOf(record))
  }
  /**
   * A kept folder let go while its worker is away: its stop can't reach the worker, which keeps its run going, so the stop
   * is owed, kept with the folder's record. As the worker comes back, its run is stopped there rather than taken up
   * (`kept.wants`), through a restart of the workspace too, so what its lead did after the stop doesn't come into the task.
   * Whether it was: one whose worker has it now is stopped as asked.
   */
  const oweStop = (hold: Hold) => {
    const folders = ledger?.()?.folders
    if (!hold.kept || folders === undefined || hold.agent.ownsRun()) return false
    const record = recordOf(folders.of(hold.workerId, hold.agent.runId))
    if (record === undefined) return false
    folders.keep(hold.agent.runId, storedOf({ ...record, letGo: true }))
    for (const entry of hold.entries) fellBehind(entry.worktree, hold.workerId, 'stopped')
    return true
  }
  /**
   * A worktree's folder that a worker keeps for the workspace, by its durable record, where nothing has it open here now: its
   * worker's id, and whether the worker has since stopped keeping it before the workspace took it up (`lost`).
   */
  const keptAt = (worktree: string): { readonly workerId: string; readonly lost: boolean; readonly stopping?: true } | undefined => {
    const listing = ledger?.()
    const folders = listing?.folders
    if (listing === undefined || folders === undefined || openFolders.has(worktree)) return undefined
    for (const { workerId } of listing.workers())
      for (const run of listing.outstanding?.(workerId) ?? []) {
        const record = recordOf(folders.of(workerId, run.runId))
        if (record?.entries.some((entry) => entry.worktree === worktree) === true)
          return { workerId, lost: false, ...(record.letGo === true ? { stopping: true as const } : {}) }
      }
    for (const lost of folders.lost?.() ?? [])
      if (recordOf(lost.record)?.entries.some((entry) => entry.worktree === worktree) === true)
        return { workerId: lost.workerId, lost: true }
    return undefined
  }
  /**
   * A task's folder its worker stopped keeping before the workspace took it up, as after it restarted, without its last changes:
   * kept past its run's end to say so, through a restart too, until it opens again. One let go while its worker was away,
   * and gone from it since, stopped all the same, its work there not come back.
   */
  const lostFolder = (workerId: string, runId: string) => {
    const folders = ledger?.()?.folders
    const record = recordOf(folders?.of(workerId, runId))
    // Its worktree still here: what it says of the workspace's copy is kept, through a restart too, until it opens again.
    if (record === undefined || !record.entries.some((entry) => existsSync(entry.worktree))) return
    if (record.letGo === true) {
      for (const entry of record.entries) if (!openFolders.has(entry.worktree)) fellBehind(entry.worktree, workerId, 'stopped')
      return
    }
    folders?.lose?.(runId)
    for (const entry of record.entries) if (!openFolders.has(entry.worktree)) fellBehind(entry.worktree, workerId, 'lost')
  }
  /**
   * What of a run's folder comes back as its worker comes back without the run (`kept.bringBack`): each repository asked
   * for from where its copy here stands, and how what came lands. None where nothing of it was kept, its task's worktree
   * here is gone, or it was let go while its worker was away.
   */
  const bringBackNow = (workerId: string, runId: string): Promise<BringingBack | undefined> | undefined => {
    const folders = ledger?.()?.folders
    const record = recordOf(folders?.of(workerId, runId))
    const [first] = record?.entries ?? []
    // Nothing kept of it, its task's worktree here is gone, or it was let go while its worker was away, its stop owed:
    // nothing to bring back to, or nothing its lead did after the stop to bring. All of it pushed workspace: nothing more to bring.
    if (
      folders === undefined ||
      record === undefined ||
      record.letGo === true ||
      record.pushed === true ||
      first === undefined ||
      record.entries.some((entry) => !existsSync(entry.worktree))
    )
      return undefined
    // The task opening again there waits for it, as for a folder closing: its lead then starts from all its work.
    let landed = () => {}
    const done = new Promise<void>((resolve) => {
      landed = resolve
    })
    closing.set(first.worktree, done)
    bringing.set(runId, done)
    const settle = () => {
      bringing.delete(runId)
      if (closing.get(first.worktree) === done) closing.delete(first.worktree)
      landed()
    }
    return Effect.runPromise(
      Effect.gen(function* () {
        // Each repository from where its copy here stands: a sync an earlier release was taking in as it went, as far as it landed.
        const entries: Array<FolderRecord['entries'][number]> = yield* Effect.forEach(record.entries, ({ pending, ...entry }) =>
          Effect.map(baseOf({ ...entry, ...(pending === undefined ? {} : { pending }) }), (base) => ({ ...entry, base })),
        )
        // Each repository's, as it comes back: where the next try starts from.
        const keep = () => {
          folders.keep(runId, storedOf({ ...record, entries }))
        }
        const asked = entries.filter((entry) => entry.settled !== true)
        const canvases = entries.length > 1
        if (asked.length === 0 && !canvases) {
          settle()
          return undefined
        }
        const take = (brought: WorkerBrought, permitted?: () => boolean) =>
          Effect.runPromise(
            Effect.gen(function* () {
              // A worker of a release that sends none, or one whose project no longer grants it the run: as before, the
              // workspace's copy is from its last checkpoint.
              if (brought.kind === 'older' || brought.kind === 'withdrawn') {
                lostFolder(workerId, runId)
                return true
              }
              if (brought.kind === 'short') {
                for (const entry of asked) fellBehind(entry.worktree, workerId, 'kept', shortWords(workerId, brought.why))
                return false
              }
              // Asked before each write: once the worker's project no longer grants it the run, nothing more of it lands.
              const allowed = () => permitted?.() !== false
              let whole = true
              for (const one of brought.checkouts) {
                const at = entries.findIndex((each) => (each.folderId ?? '') === one.folderId)
                const entry = entries[at]
                if (entry === undefined || entry.settled === true) continue
                if (!allowed()) {
                  whole = false
                  break
                }
                // Into the task's checkout, where it still stands where the worker's changes start from.
                const into = openFolders.has(entry.worktree)
                  ? undefined
                  : yield* Effect.result(acceptWorkerPatch(entry.worktree, entry.base, one, allowed))
                if (into !== undefined && Result.isSuccess(into)) {
                  entries[at] = { ...entry, base: { head: one.head, tree: one.tree, workspace: into.success } }
                  behindAt.delete(entry.worktree)
                  keep()
                  continue
                }
                if (!allowed()) {
                  whole = false
                  break
                }
                // Not landed, though its checkout here still stands where they start from (a git error, a disk that's full):
                // they stay on the worker, and come again on the next try.
                if (into !== undefined && !(yield* movedFrom(entry))) {
                  whole = false
                  fellBehind(
                    entry.worktree,
                    workerId,
                    'kept',
                    shortWords(workerId, `The workspace couldn’t take them in. ${unavailable(into.failure)}`),
                  )
                  yield* Effect.logWarning('A task’s last changes on its worker couldn’t land').pipe(
                    Effect.annotateLogs({ worker: workerId, run: runId, cause: unavailable(into.failure) }),
                  )
                  continue
                }
                // Else, its checkout having moved meanwhile, or open again, beside it in its repository, where nothing is lost.
                const ref = `refs/althar/kept/${runId}`
                const aside = yield* Effect.exit(keepWorkerPatchAside(entry.worktree, entry.base, one, ref))
                if (aside._tag === 'Success') {
                  entries[at] = { ...entry, settled: true }
                  fellBehind(entry.worktree, workerId, 'lost', asideWords(workerId, ref))
                  keep()
                  continue
                }
                whole = false
                fellBehind(entry.worktree, workerId, 'kept', shortWords(workerId, 'The workspace couldn’t keep them.'))
                yield* Effect.logWarning('A task’s last changes on its worker couldn’t come back').pipe(
                  Effect.annotateLogs({ worker: workerId, run: runId, cause: Cause.pretty(aside.cause) }),
                )
              }
              // A repository set's canvases, above its repositories: added and updated, the workspace's own since kept.
              if (brought.canvases !== undefined && whole && !allowed()) whole = false
              else if (brought.canvases !== undefined) {
                const files = new Map([...brought.canvases].map(([path, bytes]) => [`${CANVASES_FOLDER}/${path}`, bytes] as const))
                const put = yield* Effect.exit(Effect.tryPromise(() => bringCanvases(dirname(first.worktree), files, record.canvases)))
                if (put._tag === 'Failure') whole = false
                else if (put.value.length > 0)
                  yield* Effect.logInfo('A worker’s copy of canvases changed on the workspace too was kept beside them').pipe(
                    Effect.annotateLogs({ worker: workerId, run: runId, beside: put.value.join(', ') }),
                  )
              }
              // All of it back: nothing is said of its folder any more, as an earlier try may have.
              if (whole) folders.forget?.(runId)
              return whole
            }).pipe(
              Effect.ensuring(
                Effect.sync(() => {
                  if (brought.kind === 'whole') {
                    for (const one of brought.checkouts) one.release()
                    brought.release?.()
                  }
                  settle()
                }),
              ),
            ),
          )
        // What the workspace holds of each stays out of what comes back, as the main its lead merged in there.
        const holds = yield* Effect.forEach(asked, (entry) => heldCommits(entry.worktree))
        return {
          asked: asked.map((entry, at) => ({
            folderId: entry.folderId ?? '',
            directory: entry.directory,
            baseTree: entry.base.tree,
            baseHead: entry.base.head,
            holds: holds[at] ?? [],
          })),
          ...(canvases ? { canvases: true } : {}),
          take,
        }
      }).pipe(Effect.tapError(() => Effect.sync(settle))),
    )
  }
  /** Whether a repository's checkout here moved from where the worker's changes start, as an edit here since would. */
  const movedFrom = (entry: FolderRecord['entries'][number]) =>
    Effect.gen(function* () {
      const head = yield* git(entry.worktree, 'rev-parse', '--verify', 'HEAD').pipe(Effect.option)
      const now = yield* treeOf(entry.worktree).pipe(Effect.option)
      // Unreadable now: not known to have moved, so tried again.
      if (Option.isNone(head) || Option.isNone(now)) return false
      return head.value !== entry.base.head || now.value !== (entry.base.workspace ?? entry.base.tree)
    })
  /** What to say of a worktree's workspace copy: behind its open folder, or one its worker keeps or stopped keeping. */
  const behindOf = (worktree: string) => {
    // Open there, its work is there, the task's own copy of it: nothing is behind.
    if (openFolders.has(worktree)) return undefined
    const kept = keptAt(worktree)
    // Let go while its worker was away: what runs there stops once it's back, which is said until it has.
    if (kept?.stopping === true) return behindWords(kept.workerId, 'stopping')
    const recorded = behindAt.get(worktree)
    if (recorded !== undefined) return recorded.words
    return kept === undefined ? undefined : behindWords(kept.workerId, kept.lost ? 'lost' : 'kept')
  }
  /** Whose work of a worktree's task the workspace's copy may not have, and why: what `behindOf` says, as what it is. */
  const awayOf = (worktree: string): WorkerAway | undefined => {
    const open = openFolders.get(worktree)
    if (open !== undefined) return { workerId: open.hold.workerId, why: 'open' }
    const recorded = behindAt.get(worktree)
    if (recorded !== undefined) return { workerId: recorded.workerId, why: recorded.why }
    const kept = keptAt(worktree)
    return kept === undefined
      ? undefined
      : { workerId: kept.workerId, why: kept.stopping === true ? 'stopped' : kept.lost ? 'lost' : 'kept' }
  }
  /**
   * The folder above a repository set's repositories, where its lead works and its canvases are, on the workspace: none for a
   * task of one repository, whose canvases are in its checkout.
   */
  const rootOf = (hold: Hold) => {
    const [first] = hold.entries
    return hold.entries.length > 1 && first !== undefined ? dirname(first.worktree) : undefined
  }
  /**
   * Where a folder's canvases are, here and there: above a repository set's repositories, where the worker lists its files, else in the
   * checkout, which carries none to the workspace by itself, as git ignores them.
   */
  const canvasPlaces = (hold: Hold) => {
    const root = rootOf(hold)
    if (root === undefined) return hold.entries.map((entry) => ({ folder: entry.worktree, folderId: entry.folderId ?? '' }))
    return hold.agent.listFiles === undefined ? [] : [{ folder: root, folderId: '' }]
  }
  /** A folder's canvases come back: the workspace's made what the worker's are. */
  const canvasesHome = (hold: Hold) =>
    Effect.gen(function* () {
      const { listFiles, readFile } = hold.agent
      if (listFiles === undefined || readFile === undefined) return
      for (const { folder, folderId } of canvasPlaces(hold)) {
        const listed = yield* Effect.tryPromise(() => listFiles(CANVASES_FOLDER, folderId)).pipe(Effect.option)
        // None there, or more than it lists: the workspace's stay as they are.
        if (Option.isNone(listed)) continue
        const files = new Map<string, Uint8Array>()
        // A file it lists but couldn't send keeps the workspace's bytes, and nothing goes that it didn't list whole, nor where the
        // workspace's never all got there.
        let whole = hold.canvasesUnsent !== true
        for (const { path } of listed.value) {
          const file = yield* Effect.tryPromise(() => readFile(`${CANVASES_FOLDER}/${path}`, folderId)).pipe(Effect.option)
          if (Option.isSome(file)) files.set(`${CANVASES_FOLDER}/${path}`, file.value.bytes)
          else whole = false
        }
        yield* Effect.tryPromise({
          try: () => mirrorCanvases(folder, files, whole),
          catch: (error) => new AgentRequestFailed({ method: 'workspace/checkpoint', failure: 'transient', message: unavailable(error) }),
        })
      }
      const root = rootOf(hold)
      if (root !== undefined) yield* agreeOnCanvases(hold, root)
    })
  /** The workspace and the worker have the same canvases now, as the workspace has them: kept, to tell later which changed one since. */
  const agreeOnCanvases = (hold: Hold, root: string) =>
    Effect.promise(() => homeCanvasDigests(root)).pipe(
      Effect.flatMap((digests) =>
        Effect.sync(() => {
          if (digests === undefined) return
          hold.canvases = digests
          save(hold)
        }),
      ),
    )
  /** The workspace's canvases go to the task's folder as it opens there: its checkouts carry none, as git ignores them. */
  const canvasesThere = (hold: Hold) =>
    Effect.gen(function* () {
      const write = hold.agent.writeFile
      if (write === undefined) return
      const root = rootOf(hold)
      const places = canvasPlaces(hold)
      let sent = true
      for (const { folder, folderId } of places) {
        const files = yield* Effect.promise(() => readHomeCanvases(folder).catch(() => []))
        for (const file of files)
          sent = (yield* Effect.tryPromise(() => write(file.path, file.bytes, folderId)).pipe(Effect.isSuccess)) && sent
      }
      if (!sent) hold.canvasesUnsent = true
      // Above a repository set's repositories, all of them there: the two agree on them.
      if (root !== undefined && places.length > 0 && sent) yield* agreeOnCanvases(hold, root)
    })
  /**
   * Lets a shared folder go once nothing uses it, its run stopped there, which removes the worker's checkout: only where all
   * of its work was pushed, or its task settled or moved off. Until then it stays open, idle, the worker's checkout being the
   * task's only copy of what was done there (`unpushed`), and closes once a push takes it all. A folder whose worker is away
   * as it is let go owes its stop, made once the worker is back.
   */
  const letGo = (hold: Hold) => {
    if (hold.closing || hold.closed || hold.agents + hold.commands + hold.pushing > 0) return
    if (hold.unpushed && hold.settled !== true) {
      // The update may have been requested before this last agent, command or push finished.
      // Give up only the stream. Stopping the run could discard the task's only copy of its work.
      releaseIdle(hold.workerId)
      return
    }
    hold.closing = true
    const done = Effect.runPromise(
      Effect.gen(function* () {
        hold.closing = false
        if (hold.agents + hold.commands + hold.pushing > 0 || hold.closed) return
        oweStop(hold)
        hold.closed = true
        forget(hold)
        if (hold.scope !== undefined) yield* Scope.close(hold.scope, Exit.void)
      }),
    ).catch(() => undefined)
    const key = taskOf(hold)
    closing.set(key, done)
    void done.finally(() => {
      if (closing.get(key) === done) closing.delete(key)
    })
  }
  /**
   * Brings refs into a repository of a folder its worker has open: a bundle thin against the commit the workspace last had of
   * its checkout, which the checkout holds, set there as the worker takes it. A ref the workspace has since moved goes at the
   * commit it was brought at, and one whose commit the workspace no longer has is left out. Fails with words to show.
   */
  const bringInto = (
    at: { readonly workerId: string; readonly agent: WorkerAgentProcess },
    entry: Pick<HoldEntry, 'worktree' | 'folderId' | 'base'>,
    refs: ReadonlyArray<{ readonly name: string; readonly commit: string }>,
    /** Commits the checkout holds, which the bundle needn't carry: what the workspace last had of it, where none is said. */
    has: ReadonlyArray<string> = [entry.base.head],
  ) =>
    Effect.scoped(
      Effect.gen(function* () {
        const bring = at.agent.bringRefs
        if (bring === undefined)
          return yield* Effect.fail(
            `${nameOf(at.workerId, true)} runs an older release that can’t take a branch from its workspace. Update it in Settings › Computers.`,
          )
        const bundle = yield* prepareWorkerRefs(entry.worktree, refs, has).pipe(
          Effect.mapError((error) => error.reason ?? 'The workspace couldn’t package the refs for the worker.'),
        )
        yield* Effect.tryPromise({ try: () => bring(bundle.refs, bundle, entry.folderId ?? ''), catch: unavailable })
      }),
    ).pipe(Effect.mapError((message) => new AgentRequestFailed({ method: 'workspace/refs', failure: 'transient', message })))
  /**
   * Brings what the workspace carries for each of a folder's repositories, as it opens or is taken up again, before anything of
   * the task can use it there: one that doesn't go is said in the log.
   */
  const bringCarried = (
    at: { readonly workerId: string; readonly agent: WorkerAgentProcess },
    entries: ReadonlyArray<Pick<HoldEntry, 'worktree' | 'folderId' | 'base'>>,
  ) =>
    Effect.forEach(entries, (entry) => {
      const refs = [...(carried.get(entry.worktree) ?? [])].map(([name, commit]) => ({ name, commit }))
      return refs.length === 0
        ? Effect.void
        : bringInto(at, entry, refs).pipe(
            Effect.catch((error) => Effect.logWarning('Could not bring refs to a task’s folder on its worker', error.message)),
          )
    })
  /** The task a hold is of, by its own worktree: the first repository's where it has several. */
  const taskOf = (hold: Hold) => hold.entries[0]?.worktree ?? hold.folderId
  /** Counts a push of the task's branch from a folder while the scope it is asked in lasts: it stays open for it. */
  const pushingFrom = (hold: Hold) =>
    Effect.acquireRelease(
      Effect.sync(() => {
        hold.pushing += 1
      }),
      () =>
        Effect.sync(() => {
          hold.pushing -= 1
          letGo(hold)
        }),
    )
  /** Counts a use of a shared folder for as long as the scope it is asked in lasts. */
  const using = (hold: Hold, kind: 'agents' | 'commands') =>
    Effect.acquireRelease(
      Effect.sync(() => {
        hold[kind] += 1
        // What runs there may change its work: the worker's copy of it is the task's only one until it is pushed.
        hold.stilled = false
        hold.pushedClean.clear()
        if (!hold.unpushed) {
          hold.unpushed = true
          save(hold)
        }
      }),
      () =>
        Effect.sync(() => {
          hold[kind] -= 1
          letGo(hold)
        }),
    )

  /**
   * A hold of a run open on a worker: its repositories, each brought back from what the workspace last took of it, and the
   * work it holds, counted. Registered for its worktrees as long as the scope it is made in.
   */
  const holdOf = (input: {
    readonly workerId: string
    readonly projectId: string
    readonly folderId: string
    readonly agent: WorkerAgentProcess
    readonly entries: ReadonlyArray<HoldEntry>
    readonly limits: WorkerSendLimits
    readonly workspaceToolPort: number
    readonly shared: boolean
    readonly kept: boolean
    readonly opened: Hold['opened']
    /** Taken up again with work there that wasn't pushed. */
    readonly unpushed?: boolean
  }) =>
    Effect.gen(function* () {
      const { agent, entries, workerId } = input
      if (agent.toolPort === undefined)
        return yield* new AgentStartFailed({ command: 'worker', reason: 'The worker did not open the Althar tools connection.' })
      const scope = yield* Effect.scope
      const runs = live.get(workerId) ?? new Set()
      runs.add(agent)
      live.set(workerId, runs)
      yield* Scope.addFinalizer(
        scope,
        Effect.sync(() => {
          live.get(workerId)?.delete(agent)
          if (live.get(workerId)?.size === 0) live.delete(workerId)
        }),
      )
      let hold: Hold | undefined
      const made: Hold = {
        workerId,
        projectId: input.projectId,
        folderId: input.folderId,
        agent,
        shared: input.shared,
        kept: input.kept,
        entries,
        // A lead's tool reads its canvases as the worker has them: they come back as its files do, nothing more of its work.
        checkpoint: Effect.suspend(() => (hold === undefined ? Effect.void : Effect.ignore(canvasesHome(hold)))),
        toolPort: agent.toolPort,
        workspaceToolPort: input.workspaceToolPort,
        limits: input.limits,
        opened: input.opened,
        agents: 0,
        commands: 0,
        running: new Set(),
        starting: 0,
        closing: false,
        closed: false,
        // Opened from the workspace's copy, it has nothing more yet; taken up again, it has what was done there unless pushed since.
        unpushed: input.unpushed ?? false,
        pushedClean: new Set(),
        pushing: 0,
      }
      hold = made
      // Open again here: what was said of a folder its worker stopped keeping is past.
      for (const lost of ledger?.()?.folders?.lost?.() ?? [])
        if (recordOf(lost.record)?.entries.some((entry) => made.entries.some((one) => one.worktree === entry.worktree)) === true)
          ledger?.()?.folders?.forget?.(lost.runId)
      for (const entry of made.entries) {
        // Sent the workspace's copy, or taken up as the workspace last took it, the worker's is that again.
        behindAt.delete(entry.worktree)
        openFolders.set(entry.worktree, { hold: made, directory: entry.directory, folderId: entry.folderId })
      }
      yield* Scope.addFinalizer(
        scope,
        Effect.sync(() => forget(made)),
      )
      save(made)
      return made
    })

  /**
   * Opens a task's folder on a worker: what the task's repositories hold sent there, its setup run, and the run's own agent
   * started, or, where the worker opens a folder with no agent of its own, none (`folder`), kept through the workspace's
   * absence; kept, with the run, as long as the scope it is opened in.
   */
  const openRunNow = (input: {
    readonly workerId: string
    readonly projectId: string
    readonly folderId: string
    readonly providerId: string
    readonly worktree: string
    readonly toolPort: number
    readonly setup?: WorkerSetup
    /** What undoes its setup, kept by a worker that keeps the task's folder, run just before it lets it go. */
    readonly teardown?: WorkerTeardown
    readonly repositories?: ReadonlyArray<AssignedRepository>
    readonly skills?: ReadonlyArray<WorkerSkillFile>
    readonly shared: boolean
    /** With no agent of its own, kept by the worker through the workspace's absence. */
    readonly folder?: boolean
    /** Opened for a lead: its agent must start there, as the worker's own check found. */
    readonly forLead?: boolean
    /** Said as it is sent there and set up, where it has a setup: what waits on it says so meanwhile. */
    readonly setupBegins?: Effect.Effect<void>
  }) =>
    Effect.gen(function* () {
      const { workerId, projectId, folderId, providerId, worktree, toolPort, setup, teardown, repositories, skills } = input
      const folder = input.folder === true
      const failed = (error: unknown) =>
        error instanceof AgentStartFailed || error instanceof WorkerTaken
          ? error
          : isWorkerBusy(error)
            ? new WorkerTaken({ workerId, reason: unavailable(error) })
            : new AgentStartFailed({ command: providerId, reason: unavailable(error) })
      const pool = active()
      if (pool === undefined) return yield* failed(new Error('The workspace’s worker listener is unavailable.'))
      const worktrees = [worktree, ...(repositories ?? []).map((one) => one.worktree)]
      if (worktrees.some((one) => barred.has(barKey(workerId, one))))
        return yield* failed(new Error(`This task is moving off ${nameOf(workerId)}: it carries on where it goes.`))
      // Placed elsewhere by a move since this start read where it works: not opened here.
      if (worktrees.some((one) => placedOn.has(one) && placedOn.get(one) !== workerId))
        return yield* failed(new Error(`This task moved off ${nameOf(workerId)}: run it again where it is now.`))
      // Moved off it while this opened there: it doesn't take hold, and its run there stops.
      const generation = movesOf(worktrees)
      // A folder with no agent of its own starts none: the lead it opens for is checked as the worker said it last.
      if (folder && input.forLead === true) {
        const unready = unreadyOf(pool.list(projectId).find((one) => one.workerId === workerId)?.readiness, providerId)
        if (unready !== undefined) return yield* failed(new Error(unready))
      }
      let starting: Promise<WorkerAgentProcess> | undefined
      const made = Effect.scoped(
        Effect.gen(function* () {
          // Reserved for this folder by its start (`reserve`), this open uses the reservation; else it takes it here. A
          // worker of an older release is the one task's while it readies it.
          yield* Effect.acquireRelease(
            Effect.suspend((): Effect.Effect<void, AgentStartFailed | WorkerTaken> => {
              // An older release readies one task at a time: what it readies, or is held for, is another's to wait for.
              const others = [...(preparing.get(workerId) ?? []), ...[...(reserved.get(workerId) ?? [])].filter((one) => one !== folderId)]
              if (!sideBySide(workerId) && others.length > 0)
                return Effect.fail(new WorkerTaken({ workerId, reason: 'This worker is preparing another task.' }))
              if (preparing.get(workerId)?.has(folderId) === true)
                return Effect.fail(new WorkerTaken({ workerId, reason: 'This task’s folder is opening on the worker already.' }))
              reserved.get(workerId)?.delete(folderId)
              const opening = preparing.get(workerId) ?? new Set()
              opening.add(folderId)
              preparing.set(workerId, opening)
              return Effect.void
            }),
            () =>
              Effect.sync(() => {
                preparing.get(workerId)?.delete(folderId)
                if (preparing.get(workerId)?.size === 0) preparing.delete(workerId)
                // Readied, or let go: an update asked meanwhile goes where nothing runs there now.
                if (readying(workerId).length === 0) active()?.retryUpdate(workerId)
              }),
          )
          const limits = limitsOf(workerId, projectId)
          // The task's own folder, where the worker keeps one: its work stays there between runs, the worker's.
          const keeping = folder && keepsFolders(workerId)
          const entries = yield* Effect.forEach(
            repositories ?? [{ folderId, directory: '', worktree }],
            (entry) =>
              // What the workspace has staged goes too, for a worker that stages it there again; of what its code host has, nothing.
              fetchingLimits(workerId, entry.worktree, limits).pipe(
                Effect.flatMap((fetching) => prepareWorkerFolder(entry.worktree, fetching, folder).pipe(Effect.mapError(saidPlainly))),
                // With what the workspace has of where a folder kept there may be: anything else there is set aside before it moves.
                Effect.flatMap((checkout) =>
                  keeping
                    ? Effect.map(keptFolderKnown(entry.worktree), (known) => ({
                        ...entry,
                        checkout: { ...checkout, known: known.slice(0, KNOWN_MOST) },
                      }))
                    : Effect.succeed({ ...entry, checkout }),
                ),
              ),
            { concurrency: 2 },
          )
          const [primary] = entries
          if (primary === undefined) return yield* failed('There are no task repositories to send to this worker.')
          const bytes = entries.reduce((sum, entry) => sum + entry.checkout.size, 0)
          // A worker on an older release takes a repository set's sends together only up to its own limit.
          if (limits.keeps !== true && repositories !== undefined && bytes > MAX_WORKER_SET_BYTES)
            return yield* failed(
              new Error(
                `The task’s repositories come to ${sendSizeWords(bytes)} together; the worker takes at most ${sendSizeWords(MAX_WORKER_SET_BYTES)} at once. Update the worker: it then keeps each project’s history, and later sends carry only what’s new. Or run this task on the workspace.`,
              ),
            )
          // What the workspace knows it needs there: the send staged, then taken into the worker's copy of the history, or, on an
          // older worker, into its checkout. The checkout a copy makes the worker checks itself, as it knows its copy's size.
          const free = pool.list(projectId).find((one) => one.workerId === workerId)?.capacity?.freeDiskMib
          if (free !== undefined && bytes * 2 > free * 1024 ** 2)
            return yield* failed(
              new Error(
                `The worker has ${sendSizeWords(free * 1024 ** 2)} free; this task’s send of ${sendSizeWords(bytes)} needs about ${sendSizeWords(bytes * 2)} there. Free space on the worker, or run this task on the workspace.`,
              ),
            )
          // Sent and set up there from now, which can take minutes: said, so its lead's card reads it rather than a start.
          if (setup !== undefined && input.setupBegins !== undefined) yield* input.setupBegins
          const agent = yield* Effect.tryPromise({
            try: (signal) =>
              (starting = pool.start(
                workerId,
                { projectId, folderId, providerId: folder ? '' : providerId },
                {
                  signal,
                  // Decided by the slot that receives it, as its own check found it there now.
                  requireReady: true,
                  ...(repositories === undefined ? { checkout: primary.checkout } : { repositories: entries }),
                  toolPort,
                  ...(setup === undefined ? {} : { setup }),
                  ...(teardown === undefined ? {} : { teardown }),
                  ...(skills === undefined || folder ? {} : { skills }),
                  ...(folder ? { keep: true } : {}),
                  ...(keeping ? { taskFolder: true } : {}),
                },
              )),
            catch: failed,
          })
          return {
            agent,
            limits,
            sent: { bytes, thin: entries.every((entry) => entry.checkout.thin), keeps: limits.keeps === true },
            entries: entries.map(({ worktree, folderId, directory, checkout }) => ({
              worktree,
              folderId: repositories === undefined ? undefined : folderId,
              directory,
              base: { head: checkout.head, tree: checkout.tree } as WorkerGitState,
              sent: [checkout.basis, checkout.head],
            })),
          }
        }),
      ).pipe(Effect.mapError(failed))
      const stop = (agent: WorkerAgentProcess) =>
        Effect.promise(() =>
          agent.stop().then(
            () => undefined,
            () => undefined,
          ),
        )
      // Its wait on the worker, minutes where it sets the folder up, is cut short by a stop: the start's abort reaches the
      // worker, which stops what it began, and an agent that came as it was cut short is stopped as it lands.
      const { agent, entries, limits, sent } = yield* Effect.acquireRelease(made, ({ agent }) => stop(agent), { interruptible: true }).pipe(
        Effect.onInterrupt(() => Effect.sync(() => void starting?.then((late) => late.stop()).catch(() => undefined))),
      )
      if (
        movesOf(worktrees) !== generation ||
        worktrees.some((one) => barred.has(barKey(workerId, one)) || (placedOn.has(one) && placedOn.get(one) !== workerId))
      )
        return yield* failed(new Error(`This task moved off ${nameOf(workerId)} as its folder opened there: it carries on where it went.`))
      // The refs the workspace brought the task go before the folder is anyone's to use: its lead finds them as it starts.
      yield* bringCarried({ workerId, agent }, entries)
      const hold = yield* holdOf({
        workerId,
        projectId,
        folderId,
        agent,
        entries: entries.map(({ worktree, directory, folderId, base }) => ({ worktree, directory, folderId, base })),
        // The worker added what it was sent to its copy of the history: a helper's copy needn't carry it again.
        limits: limits.keeps === true ? { ...limits, known: [...(limits.known ?? []), ...entries.flatMap(({ sent }) => sent)] } : limits,
        workspaceToolPort: toolPort,
        shared: input.shared,
        kept: folder,
        opened: {
          sent,
          ...(agent.setup === undefined
            ? {}
            : agent.setup.repositories.length === 0
              ? { setup: setupOutcome(agent.setup) }
              : {
                  repositorySetup: Object.fromEntries(agent.setup.repositories.map((report) => [report.workspaceId, setupOutcome(report)])),
                }),
        },
      }).pipe(Effect.mapError(failed))
      // Its canvases, which no checkout carries, go there too.
      yield* canvasesThere(hold)
      // What the folder there had that the workspace never did, set aside there as it opened: brought here, and said in the thread.
      if (agent.setAside !== undefined && agent.setAside.length > 0) yield* takeAside(hold, agent.setAside)
      // The worker is in use here again: what it keeps of tasks settled or moved off it meanwhile goes now.
      if (folder) tellKeeps(workerId)
      return hold
    })

  const openRun = (input: Parameters<typeof openRunNow>[0]) =>
    whileOpening([input.worktree, ...(input.repositories ?? []).map((one) => one.worktree)], openRunNow(input))

  /** Keeps a shared hold open, its work there the task's own, and closes it as its run ends, or the worker goes. */
  const watch = (hold: Hold, scope: Scope.Closeable) =>
    Effect.sync(() => {
      hold.scope = scope
      // Its own agent, where it has one, is never spoken to: what it may print is read and let go.
      hold.agent.output.resume()
      // Gone, as when the worker drops out, it is closed at once: what uses it hears so as its own processes end. A folder
      // the worker keeps is taken up again as it comes back, its work there with it; one it doesn't keep took with it what
      // wasn't pushed.
      const gone = () => {
        if (hold.closed) return
        hold.closed = true
        forget(hold)
        for (const entry of hold.entries) fellBehind(entry.worktree, hold.workerId, hold.kept ? 'kept' : 'offline')
        void Effect.runPromise(Scope.close(scope, Exit.void))
      }
      void hold.agent.exit.then(gone, gone)
    })

  /**
   * Takes up again a task's folder a worker kept going after the workspace's stream for it ended, as when the workspace restarted:
   * it stays open a while (`TAKEN_UP_FOR`) for its lead, or a command, to join as it was, and after that as long as it holds
   * work that wasn't pushed.
   */
  /**
   * Where a repository of a kept folder stands, by its record: what the workspace last took of it; or, where a sync was taking
   * something in as the workspace went, as far as that landed, by what its checkout here says. Its files go in first, then its
   * commits: nothing landed; its files only, the checkout still at its last commit (its commits come again); or all of it.
   */
  const baseOf = (entry: FolderRecord['entries'][number]) =>
    Effect.gen(function* () {
      const { base, pending } = entry
      if (pending === undefined) return base
      const head = yield* git(entry.worktree, 'rev-parse', '--verify', 'HEAD').pipe(Effect.option)
      const now = yield* treeOf(entry.worktree).pipe(Effect.option)
      if (Option.isNone(head) || Option.isNone(now)) return base
      const untouched = now.value === (base.workspace ?? base.tree) && head.value === base.head
      // Its files there as the worker sent them, not an edit here since, nor a sync refused before it wrote anything.
      const filesIn = yield* changesIn(entry.worktree, base.tree, pending.tree, now.value).pipe(Effect.orElseSucceed(() => false))
      if (untouched || !filesIn) return base
      if (head.value === pending.head) return { head: pending.head, tree: pending.tree, workspace: now.value }
      if (head.value === base.head) return { head: base.head, tree: pending.tree, workspace: now.value }
      return base
    })
  const takeUp = (workerId: string, run: AgentRunAssignment, agent: WorkerAgentProcess) => {
    const record = recordOf(ledger?.()?.folders?.of(workerId, run.runId))
    const pool = active()
    if (record === undefined || workspaceToolPort === undefined || pool === undefined) {
      void agent.stop().catch(() => undefined)
      return
    }
    const port = workspaceToolPort
    void Effect.runPromise(
      whileOpening(
        record.entries.map((entry) => entry.worktree),
        Effect.gen(function* () {
          const entries: Array<HoldEntry> = record.entries.map(({ worktree, directory, folderId, base }) => ({
            worktree,
            directory,
            folderId,
            base,
          }))
          // What the workspace brought the task while its worker kept it goes before the folder is taken up: a lead joining it then,
          // as one asked to resolve a conflict meanwhile, finds it.
          yield* bringCarried({ workerId, agent }, entries)
          const scope = yield* Scope.make()
          // Its run stops as its hold closes, as one opened here does.
          yield* Scope.addFinalizer(
            scope,
            Effect.promise(() =>
              agent.stop().then(
                () => undefined,
                () => undefined,
              ),
            ),
          )
          const made = yield* Effect.exit(
            holdOf({
              workerId,
              projectId: record.projectId,
              folderId: record.folderId,
              agent,
              entries,
              limits: limitsOf(workerId, record.projectId),
              workspaceToolPort: port,
              shared: true,
              kept: true,
              opened: {},
              // Its work there is the task's own copy of what was done since it was last pushed: it stays open until a push.
              unpushed: record.pushed !== true,
            }).pipe(Scope.provide(scope)),
          )
          if (made._tag === 'Failure') return yield* Scope.close(scope, made)
          const hold = made.value
          yield* watch(hold, scope)
          // Held for a while by its taking up, then let go where nothing else uses it, or at once where its task settles, or
          // its worker is asked to update, which it does before its next task.
          hold.agents += 1
          hold.lingering = true
          yield* Effect.forkIn(Effect.sync(() => endLinger(hold)).pipe(Effect.delay(takenUpFor)), scope)
          if (updateAsked(workerId)) endLinger(hold)
        }),
      ),
    ).catch(() => undefined)
  }
  /** Something starting in a folder, counted as starting until it runs there (`running`) or doesn't. */
  const startingIn = <A, E, R>(hold: Hold, effect: Effect.Effect<A, E, R>) =>
    Effect.suspend(() => {
      hold.starting += 1
      return effect.pipe(
        Effect.ensuring(
          Effect.sync(() => {
            hold.starting -= 1
          }),
        ),
      )
    })
  /** Refused in a folder moving off its worker: nothing more starts there once the move begins. */
  const moving = (hold: Hold, worktree: string) => barred.has(barKey(hold.workerId, worktree))
  /** The task folders open on a worker now. */
  const holdsOn = (workerId: string) =>
    [...new Set([...openFolders.values()].map(({ hold }) => hold))].filter((one) => one.workerId === workerId && !one.closed)
  /** Whether a worker was asked to update, and not yet told: it updates before its next task. */
  const updateAsked = (workerId: string) => updatePending(active()?.updateOf(workerId))
  const inUse = (hold: Hold) =>
    !hold.shared ||
    hold.agents + hold.commands + hold.pushing + hold.starting > 0 ||
    reserved.get(hold.workerId)?.has(hold.folderId) === true
  // Let idle streams go together. While another task has a terminal or agent, detaching just
  // one folder can't start the update and would strand that task until a stream takes it up.
  const releaseIdle = (workerId: string) => {
    if (!updateAsked(workerId)) return
    const holds = holdsOn(workerId)
    if (holds.some(inUse)) return
    for (const hold of holds) {
      if (!hold.closing && hold.settled !== true && hold.unpushed && hold.agent.ownsRun()) hold.agent.release?.()
    }
  }
  /**
   * What an update asked of a worker waits for of this workspace's, by the task folder's worktree: the work of an agent there
   * (`work`), a command the person runs there (`commands`), or its last changes there, which haven't come back (`unsent`).
   */
  const updateWaitsFor = (holds: ReadonlyArray<Hold>) =>
    holds.filter(inUse).map((hold) => ({
      worktree: taskOf(hold),
      why: hold.commands > 0 ? ('commands' as const) : ('work' as const),
    }))
  /** A folder taken up after a restart stops being held for its lead or a command to join. */
  const endLinger = (hold: Hold) => {
    if (hold.lingering !== true) return
    hold.lingering = false
    hold.agents -= 1
    letGo(hold)
  }
  /** Counts what runs in a folder as running, stopped by a move before its last sync, for as long as its scope lasts. */
  const running = (hold: Hold, stop: () => Promise<unknown>) =>
    Effect.acquireRelease(
      Effect.sync(() => {
        // Stopped, it runs no more: counted once. One its worker can't confirm stopped says so.
        const entry = async (): Promise<void> => {
          hold.running.delete(entry)
          await stop()
        }
        hold.running.add(entry)
        return entry
      }),
      (entry) => Effect.sync(() => void hold.running.delete(entry)),
    )
  /**
   * The task's folder open on its worker for something to use it now: the one open, or one opened for it, shared. Where the
   * worker opens a folder with no agent of its own, it is one, kept through the workspace's absence; else its run's own agent is
   * the opening's, left idle.
   */
  const sharedHold = (
    input: Omit<Parameters<typeof openRun>[0], 'shared' | 'folder' | 'forLead'> & {
      /** What uses it: an agent, a command, or a push of the task's branch from it, which changes nothing of its work. */
      readonly kind: 'agents' | 'commands' | 'pushing'
    },
  ) =>
    openingOf(input.worktree).withPermits(1)(
      Effect.gen(function* () {
        const use = (hold: Hold, kind: typeof input.kind) => (kind === 'pushing' ? pushingFrom(hold) : using(hold, kind))
        const open = holdAt(input)
        if (open?.hold.shared === true) {
          yield* use(open.hold, input.kind)
          return { hold: open.hold, joined: true }
        }
        // Its own folder closing there goes first: its last work comes back before it opens again.
        const before = closing.get(input.worktree)
        if (before !== undefined) yield* Effect.promise(() => before)
        // One the worker kept while the workspace was away, not yet taken up as its stream comes back: joined once it is.
        const keptThere = ledger?.()
          ?.outstanding?.(input.workerId)
          .some((run) => run.folderId === input.folderId && ledger()?.folders?.of(input.workerId, run.runId) !== undefined)
        if (keptThere === true) {
          const taken = yield* Effect.gen(function* () {
            for (let waited = 0; waited < Duration.toMillis(TAKING_UP_FOR); waited += 100) {
              const found = holdAt(input)
              if (found?.hold.shared === true) return found
              // Reconciled instead, as its worker came back without it: nothing will be taken up.
              if (
                ledger?.()
                  ?.outstanding?.(input.workerId)
                  .some((run) => run.folderId === input.folderId) !== true
              )
                return undefined
              yield* Effect.sleep(Duration.millis(100))
            }
            return undefined
          })
          if (taken !== undefined) {
            yield* use(taken.hold, input.kind)
            return { hold: taken.hold, joined: true }
          }
        }
        // Cut short as it opens, by a stop, it is closed all the same: what it reserved there, and began, is let go.
        return yield* Effect.uninterruptibleMask((restore) =>
          Effect.gen(function* () {
            const scope = yield* Scope.make()
            const opened = yield* Effect.exit(
              restore(
                openRun({
                  ...input,
                  shared: true,
                  folder: opensFolders(input.workerId, input.projectId),
                  forLead: input.kind === 'agents',
                }).pipe(Scope.provide(scope)),
              ),
            )
            if (opened._tag === 'Failure') {
              yield* Scope.close(scope, opened)
              return yield* Effect.failCause(opened.cause)
            }
            const hold = opened.value
            yield* watch(hold, scope)
            yield* use(hold, input.kind)
            return { hold, joined: false }
          }),
        )
      }),
    )

  /** Opens the task's folder for a command or terminal where nothing of the task holds it: as its lead's start would. */
  const openFor = (
    input: { readonly workerId: string; readonly projectId: string; readonly worktree: string },
    opening: Effect.Effect<WorkerOpening, AgentStartFailed> | undefined,
    failed: (reason: string) => AgentStartFailed,
  ) =>
    Effect.gen(function* () {
      if (opening === undefined)
        return yield* failed(`${nameOf(input.workerId, true)} has nothing of this task open, and Althar couldn’t say how to open it there.`)
      // What the folder opens with, as its lead's start would open it.
      const how = yield* opening
      if (!opensFolders(input.workerId, input.projectId) && !shares(input.workerId, input.projectId, how.providerId, false))
        return yield* failed(
          `Update ${nameOf(input.workerId)} to run this task’s commands while its lead isn’t running: its release runs them only beside its lead.`,
        )
      const { hold, joined } = yield* sharedHold({
        workerId: input.workerId,
        projectId: input.projectId,
        folderId: how.folderId,
        providerId: how.providerId,
        worktree: how.worktree,
        toolPort: how.toolPort,
        ...(how.setup === undefined ? {} : { setup: how.setup }),
        ...(how.teardown === undefined ? {} : { teardown: how.teardown }),
        ...(how.repositories === undefined ? {} : { repositories: how.repositories }),
        ...(how.begins === undefined ? {} : { setupBegins: how.begins }),
        kind: 'commands',
      }).pipe(Effect.onError(() => how.unfinished ?? Effect.void))
      if (!joined && how.record !== undefined) yield* how.record(hold.opened)
      const found = openFolders.get(input.worktree)
      if (found?.hold !== hold) return yield* failed(`This repository isn’t part of the task’s folder on ${nameOf(input.workerId)}.`)
      return found
    })

  /** An agent started in an open folder beside its run's own, in its checkout or a copy of its own. */
  const helperIn = (
    found: { readonly hold: Hold; readonly directory: string },
    input: {
      readonly providerId: string
      readonly directory: string
      readonly copy?: string
      readonly skills?: ReadonlyArray<WorkerSkillFile>
      /**
       * At the root of the run's folder, as its lead is, rather than in its repository's; and with room for what it says
       * while the workspace is busy, as the run's own agent has, rather than a helper's.
       */
      readonly root?: boolean
    },
  ) =>
    startingIn(
      found.hold,
      Effect.gen(function* () {
        const { hold } = found
        const failed = (reason: string) => new AgentStartFailed({ command: input.providerId, reason })
        if ([...openFolders].some(([worktree, open]) => open.hold === hold && moving(hold, worktree)))
          return yield* failed(`This task is moving off ${nameOf(hold.workerId)}: it carries on where it goes.`)
        const start = hold.agent.startHelper
        if (start === undefined) return yield* failed('Update this worker to start helper agents.')
        const limit = input.root === true ? LEAD_BUFFER_BYTES : HELPER_BUFFER_BYTES
        const output = new PassThrough({ highWaterMark: limit })
        output.on('error', () => undefined)
        let process: WorkerManagedProcess | undefined
        let starting: Promise<WorkerManagedProcess> | undefined
        let overflowed = false
        const stop = (child: WorkerManagedProcess) => Effect.tryPromise(() => child.stop()).pipe(Effect.catch(() => Effect.void))
        const commandId = `proc_${randomUUID().replaceAll('-', '')}`
        const folder = input.root === true ? input.directory : [found.directory, input.directory].filter(Boolean).join('/')
        const made = Effect.scoped(
          Effect.gen(function* () {
            const checkout =
              input.copy === undefined
                ? undefined
                : yield* fetchingLimits(hold.workerId, input.copy, hold.limits).pipe(
                    Effect.flatMap((fetching) => prepareWorkerFolder(input.copy!, fetching).pipe(Effect.mapError(saidPlainly))),
                    Effect.mapError((error) => failed(unavailable(error))),
                  )
            const child = yield* Effect.tryPromise({
              try: () =>
                (starting = start({
                  id: commandId,
                  directory: checkout === undefined ? folder : input.directory,
                  ...(checkout === undefined ? {} : { checkout }),
                  providerId: input.providerId,
                  ...(input.skills === undefined ? {} : { skills: input.skills }),
                  output: (chunk) => {
                    if (overflowed) return
                    if (output.readableLength + output.writableLength + chunk.byteLength <= limit) {
                      output.write(chunk)
                      return
                    }
                    overflowed = true
                    output.destroy(new Error('The worker helper exceeded its output buffer.'))
                    if (process !== undefined) void process.stop().catch(() => undefined)
                  },
                })),
              catch: (error) => failed(unavailable(error)),
            })
            return { child, base: checkout === undefined ? undefined : { head: checkout.head, tree: checkout.tree } }
          }),
        )
        // Cut short by a stop as it starts, it is let go at once: one the worker starts all the same is stopped as it comes.
        const { child, base } = yield* Effect.acquireRelease(
          made,
          ({ child }) =>
            stop(child).pipe(
              Effect.ensuring(
                Effect.sync(() => {
                  output.destroy()
                }),
              ),
            ),
          { interruptible: true },
        ).pipe(
          Effect.onInterrupt(() =>
            Effect.sync(() => {
              output.destroy()
              void starting?.then((late) => late.stop()).catch(() => undefined)
            }),
          ),
        )
        process = child
        yield* running(hold, child.stop)
        const write = child.write
        if (write === undefined || overflowed) return yield* failed('The worker did not open the helper’s agent connection.')
        void child.exit.then(
          () => output.end(),
          (error: unknown) => output.destroy(new Error(unavailable(error))),
        )
        const copy = input.copy
        const owns = child.ownsProcess
        if (copy !== undefined && (base === undefined || child.checkoutPath === undefined || owns === undefined))
          return yield* failed('The worker did not confirm its separate helper checkout.')
        let baseline: WorkerGitState | undefined = base
        // A helper's own copy, apart from the task's checkout, comes back to its copy here, one landing at a time.
        const writes = Semaphore.makeUnsafe(1)
        const checkpoint =
          copy === undefined || owns === undefined
            ? hold.checkpoint
            : writes.withPermits(1)(
                Effect.gen(function* () {
                  const previous = baseline
                  if (previous === undefined || !owns()) return yield* Effect.fail('The worker no longer owns this helper checkout.')
                  // What the workspace holds stays out of what comes, as the main a helper merged in.
                  const holds = yield* heldCommits(copy)
                  const changed = yield* Effect.tryPromise({
                    try: () => hold.agent.readPatch(previous.tree, previous.head, commandId, false, holds),
                    catch: unavailable,
                  })
                  const workspace = yield* acceptWorkerPatch(copy, previous, changed, owns).pipe(
                    Effect.ensuring(Effect.sync(() => changed.release?.())),
                  )
                  baseline = { head: changed.head, tree: changed.tree, workspace }
                }).pipe(
                  Effect.mapError(
                    (error) =>
                      new AgentRequestFailed({ method: 'workspace/checkpoint', failure: 'transient', message: unavailable(error) }),
                  ),
                ),
              )
        return {
          transport: {
            _tag: 'Remote',
            stdin: new WritableStream({ write }),
            stdout: Readable.toWeb(output) as ReadableStream<Uint8Array>,
            exited: Effect.promise(() =>
              child.exit.then(
                (result) => ({
                  code: result.exitCode ?? null,
                  signal: result.outcome === AgentRunOutcome.STOPPED ? 'SIGTERM' : null,
                  ...(overflowed ? { reason: SAID_TOO_MUCH } : {}),
                }),
                // Lost with the folder its worker kept through a dropped connection, or with the connection: said so, rather
                // than gone on its own.
                (error: unknown) => ({
                  code: null,
                  signal: null,
                  reason:
                    error instanceof Error && (error.message === KEPT_RUN_GONE || error.message === HELPER_GONE)
                      ? `${nameOf(hold.workerId, true)} came back without it after the connection dropped, as after a restart.`
                      : unavailable(error),
                }),
              ),
            ),
            stop: stop(child),
          },
          path:
            child.checkoutPath ?? (input.root === true ? hold.agent.workspacePath : posix.join(hold.agent.workspacePath, found.directory)),
          toolPort: hold.toolPort,
          checkpoint,
          ...(child.skillsPath === undefined ? {} : { skillsPath: child.skillsPath }),
          ...(hold.agent.localMcp === undefined ? {} : { localMcp: hold.agent.localMcp }),
        } satisfies WorkerExecution
      }),
    )

  /**
   * A command the person ran, in an open folder's repository, stopped with the scope it is started in. Not in a folder moving
   * off its worker, but for the push its move takes the task's work by (`whileMoving`).
   */
  const startIn = (
    found: { readonly hold: Hold; readonly directory: string },
    command: WorkerManagedCommand,
    failed: (reason: string) => AgentStartFailed,
    whileMoving = false,
  ) =>
    startingIn(
      found.hold,
      Effect.gen(function* () {
        if (!whileMoving && [...openFolders].some(([worktree, open]) => open.hold === found.hold && moving(found.hold, worktree)))
          return yield* failed(`This task is moving off ${nameOf(found.hold.workerId)}: it carries on where it goes.`)
        const process = yield* Effect.acquireRelease(
          Effect.tryPromise({
            try: () =>
              found.hold.agent.startCommand({ ...command, directory: [found.directory, command.directory].filter(Boolean).join('/') }),
            catch: (error) => failed(unavailable(error)),
          }),
          (started) => Effect.tryPromise(() => started.stop()).pipe(Effect.catch(() => Effect.void)),
        )
        yield* running(found.hold, process.stop)
        return process
      }),
    )
  /**
   * Has a folder on its worker send the task's work back: its checkout's commits the workspace doesn't have (`known`), as a git
   * bundle over the worker's own connection, written to a file here, which the workspace fetches from. Nothing goes to the code
   * host. What it sent, whether anything there isn't committed, which stays there, and the bundle, none where the workspace has
   * its head already; else why not, in what git said there.
   */
  const pushIn = (found: { readonly hold: Hold; readonly directory: string }, known: ReadonlyArray<string>, ref?: string) =>
    Effect.scoped(
      Effect.gen(function* () {
        const name = nameOf(found.hold.workerId, true)
        found.hold.pushing += 1
        yield* Effect.addFinalizer(() =>
          Effect.sync(() => {
            found.hold.pushing -= 1
            // What a folder set aside is sent as it opens, before what opened it uses it: that doesn't let it go.
            if (ref === undefined) letGo(found.hold)
          }),
        )
        const parts: Array<string> = []
        let size = 0
        let tooBig = false
        const decoder = new TextDecoder()
        const process = yield* startIn(
          found,
          {
            id: `proc_${randomUUID().replaceAll('-', '')}`,
            directory: '',
            command: sendScript(known, ref),
            output: (bytes) => {
              const text = decoder.decode(bytes, { stream: true })
              size += text.length
              if (size > SEND_MOST) tooBig = true
              else parts.push(text)
            },
          },
          (reason) => new AgentStartFailed({ command: 'git bundle', reason }),
          // A move bars the folder before it sends from there: the send is how the move takes the task's work along.
          true,
        ).pipe(
          Effect.mapError(
            (error) =>
              new WorkerPushFailed({
                why: /Update /u.test(error.reason) ? 'old' : 'refused',
                said: `${name} couldn’t run git in the task’s folder there: ${error.reason}`,
              }),
          ),
        )
        const exit = yield* Effect.promise(() => process.exit.catch(() => undefined))
        parts.push(decoder.decode())
        const said = parts.join('')
        if (exit === undefined || exit.outcome !== AgentRunOutcome.EXITED)
          return yield* new WorkerPushFailed({ why: 'away', said: `${name} stopped before it sent the task’s work.` })
        if (tooBig)
          return yield* new WorkerPushFailed({
            why: 'refused',
            said: `The task’s commits there are more than ${Math.round(MAX_WORKER_BUNDLE_BYTES / 1_048_576)} MB that this computer doesn’t have.`,
          })
        const sent = SENT_LINE.exec(said)
        if (exit.exitCode !== 0 || sent?.[1] === undefined)
          return yield* new WorkerPushFailed({ why: 'refused', said: gitSaid(said.slice(0, SEND_SAID_MOST)) })
        const commit = sent[1]
        const dirty = sent[3] !== undefined
        if (sent[2] === 'none') return { commit, dirty, bundle: null }
        const from = sent.index + sent[0].length
        const end = SENT_END.exec(said.slice(from))
        if (end === null)
          return yield* new WorkerPushFailed({ why: 'away', said: `${name} stopped before it sent all of the task’s work.` })
        const bytes = Buffer.from(said.slice(from, from + end.index), 'base64')
        const folder = yield* Effect.promise(() => mkdtemp(join(tmpdir(), 'althar-sent-')))
        const bundle = join(folder, 'work.bundle')
        yield* Effect.promise(() => writeFile(bundle, bytes, { mode: 0o600 }))
        return { commit, dirty, bundle }
      }),
    )
  /**
   * What a task's folder on its worker has set aside that the workspace hasn't taken yet (`setAside`): what it had that the
   * workspace never did as a run opened it (after a crash, or a stop before its work came back), this run's and any earlier
   * one's that never came. Each is sent here under the same ref (`setAsideRef`), into the repository's worktree, written
   * to disk, and only then deleted there (`dropThere`), so one a stop or a failure kept from coming is said again as the
   * folder next opens. The task's thread says where each is (`setAsideOn`), or why it stays there; one here already, as
   * where the worker stopped before it was deleted there, is only deleted there.
   */
  const takeAside = (hold: Hold, setAside: NonNullable<WorkerAgentProcess['setAside']>) =>
    Effect.forEach(
      setAside,
      ({ folderId, runId, commit }) =>
        Effect.gen(function* () {
          const entry = hold.entries.find((one) => one.folderId === folderId)
          if (entry === undefined) return
          const ref = setAsideRef(runId)
          const found = { hold, directory: entry.directory }
          const here = yield* gitOutcome(entry.worktree, 'rev-parse', '--verify', '--quiet', `${ref}^{commit}`)
          const had = here.code === 0 && here.stdout === commit
          const came = had
            ? (true as const)
            : yield* Effect.gen(function* () {
                const sent = yield* pushIn(found, [entry.base.head], ref)
                if (sent.commit !== commit) return { why: 'What it sent wasn’t what it set aside.' }
                // On disk before it goes there: deleted there, this is the only copy.
                if (sent.bundle === null) yield* git(entry.worktree, '-c', 'core.fsync=all', 'update-ref', ref, commit)
                else
                  yield* git(
                    entry.worktree,
                    '-c',
                    'core.fsync=all',
                    'fetch',
                    '--quiet',
                    '--no-tags',
                    '--no-write-fetch-head',
                    sent.bundle,
                    `+${ref}:${ref}`,
                  ).pipe(Effect.ensuring(cleanUp(dirname(sent.bundle), 'the bundle a worker sent')))
                return true as const
              }).pipe(
                Effect.catch((failed) =>
                  Effect.succeed({ why: 'said' in failed ? failed.said : (failed.reason ?? (failed.stderr.trim() || 'git failed')) }),
                ),
              )
          if (came === true) yield* dropThere(found, ref, commit)
          else yield* Effect.logWarning('What a task’s folder set aside on its worker stays there', came.why)
          const tell = setAsideBy
          if (!had && tell !== undefined)
            yield* Effect.promise(() =>
              tell({ workerId: hold.workerId, worktree: entry.worktree, directory: entry.directory, ref, came }).catch(() => undefined),
            )
        }),
      { discard: true },
    )
  /**
   * Deletes a ref a task's folder on its worker set aside, once the workspace has what it names: only where it still names that
   * commit. Where it can't, the folder says it again as it next opens, and the workspace, which has it, deletes it then.
   */
  const dropThere = (found: { readonly hold: Hold; readonly directory: string }, ref: string, commit: string) =>
    Effect.scoped(
      Effect.gen(function* () {
        const process = yield* startIn(
          found,
          {
            id: `proc_${randomUUID().replaceAll('-', '')}`,
            directory: '',
            command: `git update-ref -d '${ref.replaceAll("'", '')}' ${COMMIT.test(commit) ? commit : ''}`,
            output: () => undefined,
          },
          (reason) => new AgentStartFailed({ command: 'git update-ref', reason }),
          true,
        )
        yield* Effect.promise(() => process.exit.catch(() => undefined))
      }),
    ).pipe(Effect.ignore)
  /** What a send to a worker for a project may leave out and how large it may be, as the worker said it on its stream. */
  const limitsOf = (workerId: string, projectId: string): WorkerSendLimits => {
    const history = active()?.history(workerId, projectId)
    if (history === undefined) return { maxBytes: MAX_WORKER_BUNDLE_BYTES }
    return { maxBytes: history.maxBytes, keeps: history.keeps, known: history.commits, ...(history.fetches ? { fetches: true } : {}) }
  }
  /** Where a worker fetches a task's repository from, as the runtime finds it (`fetchesFrom`): none until it says. */
  let findSource: ((worktree: string) => Promise<WorkerFetchSource | null>) | undefined
  /**
   * A send's limits for a repository a worker fetches from its code host itself (a worker of version 2): where from, once
   * its check there says it can, and else a refusal saying how to sign it in. As they were where it takes all from the workspace.
   */
  const fetchingLimits = (workerId: string, worktree: string, limits: WorkerSendLimits) =>
    Effect.gen(function* () {
      const find = findSource
      if (limits.fetches !== true || find === undefined) return limits
      const source = yield* Effect.promise(() => find(worktree).catch(() => null))
      if (source === null) return limits
      const pool = active()
      // Its check, as the task starts there: one that doesn't answer in time lets the fetch itself say why.
      const access =
        pool === undefined
          ? undefined
          : yield* Effect.tryPromise(() => pool.checkRepository(workerId, source.url, source.header)).pipe(
              Effect.orElseSucceed(() => undefined),
            )
      if (access?.fetches === false)
        return yield* Effect.fail(new Error(cantFetchWords(nameOf(workerId, true), { ...source, problem: access.problem })))
      return {
        ...limits,
        remote: { url: source.url, name: source.remote, ...(source.header === undefined ? {} : { header: source.header }) },
      }
    })
  /** The folders each worker is being readied for, by worker: an older release is held to that one task meanwhile. */
  const preparing = new Map<string, Set<string>>()
  /** The folders held on each worker for a start that hasn't opened there yet (`reserve`): each used once, by its open. */
  const reserved = new Map<string, Set<string>>()
  /** What each worker is being readied for, or held for about to be. */
  const readying = (workerId: string) => [...(preparing.get(workerId) ?? []), ...(reserved.get(workerId) ?? [])]
  /** The runs each worker serves for this workspace now: one a worker holds with none here is no lead's any more. */
  const live = new Map<string, Set<WorkerAgentProcess>>()
  /** A worker at work, or being readied for a task: taking it out would cut its tasks off, so it waits. */
  const working = (workerId: string) =>
    readying(workerId).length > 0 ||
    live.has(workerId) ||
    (active()?.connected() ?? []).some((one) => one.workerId === workerId && (one.busy || (one.running ?? 0) > 0))
  const named = () => new Map((ledger?.()?.workers() ?? []).flatMap(({ workerId, name }) => (name === undefined ? [] : [[workerId, name]])))
  /** The workspace's names for its workers at Althar's relay, as the runtime gave them last: its worker pool's, as it opens. */
  let atRelay: ReadonlyArray<string> = []
  /** The workspace's managed enrollment, its worker port opened first where it isn't yet. */
  const managed = Effect.gen(function* () {
    let listening = ledger?.()
    if (listening === undefined && open !== undefined) {
      listening = yield* open()
      active()?.relayNames(atRelay)
    }
    if (listening?.managed === undefined) return yield* Effect.fail('This workspace takes workers by its operator’s certificates.')
    return listening.managed
  })
  const said = (error: unknown) =>
    error instanceof WorkerWorkspaceError || error instanceof Error ? error.message : 'The workspace couldn’t do that.'
  const admin: WorkerAdmin | undefined =
    open === undefined
      ? undefined
      : {
          // With the workspace's names at the relay as they are now, so a worker set up away from its network reaches it first time.
          add: (input) =>
            Effect.flatMap(managed, (enrollment) =>
              Effect.try({
                try: () => {
                  const grant = enrollment.enroll(input)
                  return atRelay.length === 0 ? grant : { ...grant, relays: [...atRelay] }
                },
                catch: said,
              }),
            ),
          code: (name) => Effect.flatMap(managed, (enrollment) => Effect.tryPromise({ try: () => enrollment.code(name), catch: said })),
          assign: (workerId, projectIds) =>
            Effect.flatMap(managed, (enrollment) => Effect.try({ try: () => enrollment.assign(workerId, projectIds), catch: said })),
        }
  return {
    ...(admin === undefined ? {} : { admin }),
    resumeOf: (workerId, folderId) => {
      const open = holdsOn(workerId).find((hold) => hold.folderId === folderId)
      // A detached run must reattach before it can take a helper. Never open a second copy over it.
      if (open?.agent.away?.() === true) return 'away'
      if (open !== undefined) return open.shared && !open.closing && open.agent.ownsRun() ? 'ready' : undefined
      return active()?.ranHere?.(workerId, folderId) ? 'ready' : undefined
    },
    reserve: (workerId, folderId) => {
      // An older release runs one task at a time; one that runs them side by side is held only in this folder.
      if (!sideBySide(workerId) && working(workerId)) return
      if (readying(workerId).includes(folderId)) return
      const held = reserved.get(workerId) ?? new Set()
      held.add(folderId)
      reserved.set(workerId, held)
      return () => {
        if (reserved.get(workerId)?.delete(folderId) !== true) return
        if (reserved.get(workerId)?.size === 0) reserved.delete(workerId)
        // A lead joining a shared folder reserves it until its start ends. If the last command
        // finished meanwhile and the lead didn't start, the idle folder can now let the update go.
        releaseIdle(workerId)
        // Held no longer, and not run after all: an update asked meanwhile goes now.
        if (readying(workerId).length === 0) active()?.retryUpdate(workerId)
      }
    },
    settle: (workerId) => {
      // Being readied, or run by a lead here, it is in use; else what it holds is no lead's. One that runs tasks side by
      // side holds nothing a start waits for.
      if (sideBySide(workerId) || readying(workerId).length > 0 || live.has(workerId)) return false
      return active()?.stopRun(workerId) ?? false
    },
    addresses: () => ledger?.()?.addresses?.() ?? null,
    release: () => active()?.release,
    adds: () => {
      const listening = ledger?.()
      return admin !== undefined && (listening === undefined || listening.managed !== undefined)
    },
    list: (projectId) => {
      const names = named()
      return (active()?.list(projectId) ?? []).map(({ workerId, busy, capabilities, capacity, signedIn, readiness }) => {
        const multiRepoProviders = capabilities.filter((one) => one.workspaceSets === true).map(({ providerId }) => providerId)
        const name = names.get(workerId)
        return {
          workerId,
          ...(name === undefined ? {} : { name }),
          providers: capabilities.map(({ providerId }) => providerId),
          ...(multiRepoProviders.length === 0 ? {} : { multiRepoProviders }),
          // An older release is busy with the task it is readied for; one that runs tasks side by side takes another.
          busy: busy || (!sideBySide(workerId) && readying(workerId).length > 0),
          ...(sideBySide(workerId) ? { sideBySide: true } : {}),
          ...(capacity === undefined ? {} : { capacity }),
          ...(signedIn === undefined ? {} : { signedIn: [...signedIn] }),
          ...(readiness === undefined ? {} : { readiness }),
        }
      })
    },
    wantAgents: (ids) => active()?.wantAgents(ids),
    wantServerPrograms: (programs) => active()?.wantServerPrograms(programs),
    serverPrograms: (workerId) => active()?.serverPrograms(workerId),
    // Its workers' door is its `w-` name in each region, where its API's is its `h-` name (apps/relay/PROTOCOL.md, section 1).
    relayNames: (names) => {
      atRelay = relayWorkerNamesOf(names)
      active()?.relayNames(atRelay)
    },
    enrolled: () => {
      const listing = ledger?.()
      if (listing === undefined) return null
      const live = new Map((active()?.connected() ?? []).map((worker) => [worker.workerId, worker]))
      const joinedWith = (workerId: string) => listing.managed?.joinedWith?.(workerId)
      return listing.workers().map(({ workerId, projectIds, name, ssh, seen }) => {
        const worker = live.get(workerId)
        // The folder its run holds, connected or not: one that dropped mid-run still holds it until it says it stopped.
        const folderId = listing.outstanding?.(workerId)[0]?.folderId ?? readying(workerId)[0]
        const holding = folderId === undefined ? {} : { folderId }
        const update = active()?.updateOf(workerId)
        const codes = joinedWith(workerId) ?? []
        const waitsFor = update?.state === 'waiting' ? updateWaitsFor(holdsOn(workerId).filter((hold) => hold.agent.ownsRun())) : []
        const known = {
          ...(name === undefined ? {} : { name }),
          ...(ssh === undefined ? {} : { ssh }),
          ...(update === undefined ? {} : { update }),
          ...(waitsFor.length === 0 ? {} : { updateWaitsFor: waitsFor }),
          ...(seen === undefined ? {} : { seen }),
          ...(codes.length === 0 ? {} : { joinedWith: codes }),
        }
        if (worker === undefined) {
          // Refused for the protocol it speaks: which of it and its workspace to update, so it connects.
          const refused = active()?.refusedFor(workerId)
          return {
            workerId,
            ...known,
            ...(refused === undefined ? {} : { behind: refused }),
            connected: false,
            busy: folderId !== undefined,
            providers: [],
            projectIds,
            ...holding,
          }
        }
        return {
          workerId,
          ...known,
          ...(worker.signedIn === undefined ? {} : { signedIn: worker.signedIn }),
          ...(worker.release === undefined ? {} : { release: worker.release }),
          ...(worker.updatesOnRequest === true ? { updatesOnRequest: true } : {}),
          ...(worker.takesNamedRelease === true ? { takesNamedRelease: true } : {}),
          ...(worker.behind === true ? { behind: 'worker' as const } : {}),
          ...(worker.readiness === undefined ? {} : { readiness: worker.readiness }),
          ...(worker.anyProject === undefined ? {} : { anyProject: worker.anyProject }),
          connected: true,
          busy: worker.busy || folderId !== undefined || (worker.running ?? 0) > 0,
          ...(worker.sideBySide === true ? { sideBySide: true } : {}),
          // Side by side, it is busy only while it updates.
          ...(worker.sideBySide === true && worker.busy ? { updating: true } : {}),
          ...(worker.capacity === undefined ? {} : { capacity: worker.capacity }),
          providers: [...new Set(worker.capabilities.map(({ providerId }) => providerId))],
          projectIds,
          ...holding,
        }
      })
    },
    revoke: (workerId) =>
      Effect.try({
        try: () => {
          const listing = ledger?.()
          if (listing === undefined) throw new Error('This workspace takes no workers.')
          if (working(workerId)) throw new Error('It runs a task. Remove it once that finishes.')
          // Gone mid-run, it holds its task's folder until it reconnects and says that run stopped. Taken out now, it
          // couldn't, and the folder would stay held for good.
          if ((listing.outstanding?.(workerId).length ?? 0) > 0)
            throw new Error('It went offline during a task. Start it again so it can stop that work, then remove it.')
          listing.revoke(workerId)
        },
        catch: (error) => (error instanceof Error ? error.message : 'Could not remove the worker.'),
      }),
    update: (workerId, anyway = false) =>
      Effect.try({
        try: () => {
          const workers = active()
          const listing = ledger?.()
          if (workers === undefined || listing === undefined) throw new Error('This workspace takes no workers.')
          if (!listing.workers().some((one) => one.workerId === workerId)) throw new Error('This workspace has no such worker.')
          // Not while the workspace readies it for a task: told once that's let go, or after the run, between runs; anyway, now.
          if (!workers.update(workerId, undefined, updateHeld, anyway)) throw new Error(WORKER_UPDATE_UNSUPPORTED)
          // It updates before its next task: a folder taken up again after a restart, held there only in case its lead or a
          // command joins it, is let go now, its work brought back first, so the update doesn't wait out that time.
          for (const hold of holdsOn(workerId)) endLinger(hold)
          releaseIdle(workerId)
        },
        catch: (error) => (error instanceof Error ? error.message : 'Could not ask the worker to update.'),
      }),
    cancelUpdate: (workerId) =>
      Effect.try({
        try: () => {
          if (active()?.cancelUpdate(workerId) !== true) throw new Error('Its update has started already, or wasn’t asked for.')
        },
        catch: (error) => (error instanceof Error ? error.message : 'Could not take the update back.'),
      }),
    held: (workerId) => {
      const [hold] = holdsOn(workerId)
      return hold === undefined ? undefined : { folderId: hold.folderId, agents: hold.agents, commands: hold.commands }
    },
    holds: (input) => holdAt(input) !== undefined,
    behind: behindOf,
    away: awayOf,
    closeFolder: (input) =>
      // Not while the task opens there: an opening under way finishes first, and then sees it moved.
      openingOf(input.worktree).withPermits(1)(
        Effect.gen(function* () {
          barred.add(barKey(input.workerId, input.worktree))
          moves.set(input.worktree, (moves.get(input.worktree) ?? 0) + 1)
          const found = openFolders.get(input.worktree)
          if (found === undefined || found.hold.workerId !== input.workerId || found.hold.closed) return { stopped: 0 }
          const { hold } = found
          // From its last push only while it is away, judged as each confirmation fails: one back meanwhile closes with all of
          // its work pushed, or not at all.
          const waived = () =>
            input.fromLastCheckpoint === true && !(active()?.connected() ?? []).some((one) => one.workerId === input.workerId)
          // Nothing writes there once it is brought back: what is starting in it starts, refused anything more, and then all
          // that runs in it stops, each confirmed stopped by the worker.
          for (let waited = 0; hold.starting > 0 && waited < Duration.toMillis(STARTS_FOR); waited += 50)
            yield* Effect.sleep(Duration.millis(50))
          const stopped = hold.running.size
          const stops = yield* Effect.forEach([...hold.running], (stop) => Effect.exit(Effect.tryPromise(stop)), {
            concurrency: 'unbounded',
          })
          const unconfirmed = hold.starting > 0 || stops.some((one) => one._tag === 'Failure')
          if (unconfirmed && !waived())
            return yield* new AgentRequestFailed({
              method: 'workspace/checkpoint',
              failure: 'transient',
              message: `${nameOf(input.workerId, true)} couldn’t confirm that what ran in the task’s folder stopped, so the folder stays there with it.`,
            })
          if (hold.unpushed && !waived()) {
            // Its work there pushed while something ran there, which may have changed it since: nothing runs there now, so a
            // push takes all of it. The folder stays open for it, and closes as the move asks again.
            if (hold.stilled !== true) {
              hold.stilled = true
              return { stopped, again: true }
            }
            // Its work there not all pushed: the folder stays there, with the work, unless the person said to move from its last push.
            return yield* new AgentRequestFailed({
              method: 'workspace/checkpoint',
              failure: 'transient',
              message: `${nameOf(input.workerId, true)} hasn’t pushed everything done in the task’s folder there, so its folder stays there with it. Push it from there first, or move from its last push.`,
            })
          }
          // Moved from its last checkpoint while its worker is away: its run there is stopped once it's back, never taken up.
          oweStop(hold)
          hold.closed = true
          forget(hold)
          if (hold.scope !== undefined) yield* Scope.close(hold.scope, Exit.void)
          return { stopped }
        }),
      ),
    settleFolders: (worktrees) => {
      for (const worktree of worktrees) {
        carried.delete(worktree)
        const found = openFolders.get(worktree)
        if (found === undefined) continue
        // Settled, it closes once nothing uses it, pushed or not (`letGo`).
        found.hold.settled = true
        endLinger(found.hold)
        letGo(found.hold)
      }
      // Closed, its run there stopped, the worker lets the task's folder go: it keeps those of tasks still at work alone.
      void Promise.all(worktrees.map((worktree) => closing.get(worktree) ?? Promise.resolve())).then(tellAllKeeps)
    },
    bar: (input) => {
      barred.add(barKey(input.workerId, input.worktree))
    },
    unbar: (input) => {
      barred.delete(barKey(input.workerId, input.worktree))
    },
    placed: (input) => {
      for (const worktree of input.worktrees) placedOn.set(worktree, input.workerId)
      // Its work is where it went: the worker it left lets its folder there go.
      tellAllKeeps()
    },
    putFiles: (input) =>
      Effect.gen(function* () {
        const found = holdAt(input)
        if (found === undefined) return
        const refused = (message: string) => new AgentRequestFailed({ method: 'workspace/file', failure: 'transient', message })
        const write = found.hold.agent.writeFile
        if (write === undefined)
          return yield* refused(`Update ${nameOf(input.workerId)} to put a canvas’s files in the task’s folder there.`)
        // Above a repository set's repositories: its own folder there, where the worker writes in one.
        if (input.root === true && found.folderId !== undefined && found.hold.agent.listFiles === undefined)
          return yield* refused(`Update ${nameOf(input.workerId)} to put a canvas’s files above the task’s repositories there.`)
        const folderId = input.root === true && found.folderId !== undefined ? '' : found.folderId
        // One at a time, as the worker takes them, each beneath the folder's .althar folder.
        for (const file of input.files)
          yield* Effect.tryPromise({
            try: () => write(file.path, file.bytes, folderId),
            catch: (error) => refused(unavailable(error)),
          })
      }),
    startCommand: (input) =>
      Effect.gen(function* () {
        const failed = (reason: string) => new AgentStartFailed({ command: input.command, reason })
        const { opening, ...command } = input
        let open = holdAt(input)
        // Its folder there kept while its stream comes back, as after one run's stream ended: the command waits for it, a
        // reconnect's time, rather than failing on a worker that is only between streams.
        for (let waited = 0; open?.hold.agent.away?.() === true && waited < Duration.toMillis(TAKING_UP_FOR); waited += 100) {
          yield* Effect.sleep(Duration.millis(100))
          open = holdAt(input)
        }
        if (open?.hold.agent.away?.() === true)
          return yield* failed(
            `${nameOf(input.workerId, true)} isn’t connected, so this can’t run in the task’s folder there now. Run it again once it’s back.`,
          )
        if (open !== undefined) {
          // Open in its lead's own run on an older worker, the command lasts as long as that lead; else as long as it runs.
          if (open.hold.shared) yield* using(open.hold, 'commands')
          return yield* startIn(open, command, failed)
        }
        return yield* startIn(yield* openFor(input, opening, failed), command, failed)
      }),
    openTerminal: (input) =>
      Effect.gen(function* () {
        const failed = (reason: string) => new AgentStartFailed({ command: 'terminal', reason })
        let found = holdAt(input)
        if (found?.hold.shared === true) yield* using(found.hold, 'commands')
        else if (found === undefined) found = yield* openFor(input, input.opening, failed)
        const start = found.hold.agent.startTerminal
        if (start === undefined) return yield* failed(`Update ${nameOf(input.workerId)} to open terminals in its task folders.`)
        if (moving(found.hold, input.worktree))
          return yield* failed(`This task is moving off ${nameOf(input.workerId)}: it carries on where it goes.`)
        const directory = [found.directory, input.directory].filter(Boolean).join('/')
        const hold = found.hold
        const process = yield* startingIn(
          hold,
          Effect.gen(function* () {
            const opened = yield* Effect.acquireRelease(
              Effect.tryPromise({
                try: () =>
                  start({
                    id: `proc_${randomUUID().replaceAll('-', '')}`,
                    directory,
                    cols: input.cols,
                    rows: input.rows,
                    output: input.output,
                    front: input.front,
                  }),
                catch: (error) => failed(unavailable(error)),
              }),
              (terminal) => Effect.tryPromise(() => terminal.stop()).pipe(Effect.ignore),
            )
            yield* running(hold, opened.stop)
            return opened
          }),
        )
        return { process, path: posix.join(hold.agent.workspacePath, directory) }
      }),
    fetchesFrom: (find) => {
      findSource = find
    },
    ownedOn: (find) => {
      ownedBy = find
    },
    openingOn: (find) => {
      openingBy = find
    },
    setAsideOn: (tell) => {
      setAsideBy = tell
    },
    tornOn: (tell) => {
      tornBy = tell
    },
    pushBranch: (input) =>
      Effect.scoped(
        Effect.gen(function* () {
          const name = nameOf(input.workerId, true)
          const refused = (said: string) => new WorkerPushFailed({ why: 'refused', said })
          // An older worker's folder is a run's: the workspace pushes its own copy, which has all of the task's work by now.
          if (!keepsFolders(input.workerId)) return 'here' as const
          let found = holdAt(input)
          if (found?.hold.agent.away?.() === true)
            return yield* new WorkerPushFailed({
              why: 'away',
              said: `${name} isn’t connected, so the task’s branch can’t go up from there now.`,
            })
          if (found !== undefined && found.hold.shared) yield* pushingFrom(found.hold)
          else if (found === undefined) {
            // Nothing of the task open there: its folder, which the worker keeps, opens for the push, as a command's would.
            const how = openingBy === undefined ? null : yield* Effect.promise(() => openingBy!(input.worktree).catch(() => null))
            if (how === null) return 'here' as const
            const opened = yield* sharedHold({
              workerId: input.workerId,
              projectId: input.projectId,
              folderId: how.folderId,
              providerId: how.providerId,
              worktree: how.worktree,
              toolPort: how.toolPort,
              ...(how.setup === undefined ? {} : { setup: how.setup }),
              ...(how.teardown === undefined ? {} : { teardown: how.teardown }),
              ...(how.repositories === undefined ? {} : { repositories: how.repositories }),
              kind: 'pushing',
            }).pipe(Effect.mapError((error) => refused(error.reason)))
            found = openFolders.get(input.worktree)
            if (found === undefined || found.hold !== opened.hold)
              return yield* refused(`${name} opened the task’s folder without this repository.`)
          }
          const { hold } = found
          const push = hold.agent.pushBranch
          const entry = hold.entries.find((one) => one.worktree === input.worktree)
          if (push === undefined || entry === undefined) return 'here' as const
          // What the workspace made of the work since it came (its commits credited) goes there first; what it has already, doesn't.
          const has = [entry.base.head]
          if (entry.came !== undefined && (yield* gitOutcome(input.worktree, 'cat-file', '-e', `${entry.came}^{commit}`)).code === 0)
            has.push(entry.came)
          const there = yield* Effect.forEach(has, (one) => gitOutcome(input.worktree, 'merge-base', '--is-ancestor', input.commit, one))
          if (there.every((one) => one.code !== 0))
            yield* bringInto(
              { workerId: input.workerId, agent: hold.agent },
              entry,
              [{ name: `refs/althar/pushing/${input.branch}`, commit: input.commit }],
              has,
            ).pipe(Effect.mapError((error) => refused(error.message)))
          yield* Effect.tryPromise({
            try: () =>
              push({
                ...(entry.folderId === undefined ? {} : { folderId: entry.folderId }),
                url: input.url,
                ...(input.header === undefined ? {} : { header: input.header }),
                commit: input.commit,
                branch: input.branch,
                ...(input.lease === undefined ? {} : { lease: input.lease }),
              }),
            catch: (error) => refused(unavailable(error)),
          })
          return 'pushed' as const
        }),
      ),
    checkRepository: (workerId, url, header) =>
      Effect.tryPromise({
        try: async () => {
          const pool = active()
          if (pool === undefined) throw new Error('The workspace’s worker listener is unavailable.')
          return await pool.checkRepository(workerId, url, header)
        },
        catch: (error) => unavailable(error),
      }),
    workspaceTools: (port) => {
      workspaceToolPort = port
    },
    kept: {
      wants: (workerId, run) => {
        // Not before the workspace has its ledger, which says what it kept of each folder: nothing is stopped meanwhile.
        const folders = ledger?.()?.folders
        if (folders === undefined) return 'wait'
        const record = recordOf(folders.of(workerId, run.runId))
        // None, or one let go while the worker was away, whose stop is owed: reconciled, so stopped.
        if (record === undefined || record.letGo === true) return undefined
        // Not yet: the workspace's tools' port isn't known as it starts. It is taken up once it is.
        if (workspaceToolPort === undefined) return 'wait'
        // A folder of a task the workspace still has, in a worktree that is still there, and not one moving off the worker.
        if (
          openFolders.has(record.entries[0]?.worktree ?? '') ||
          record.entries.some((entry) => !existsSync(entry.worktree) || barred.has(barKey(workerId, entry.worktree)))
        )
          return undefined
        const repositories = record.entries.flatMap((entry) => (entry.folderId === undefined ? [] : [entry.folderId]))
        return { toolPort: workspaceToolPort, ...(repositories.length === 0 ? {} : { repositories }) }
      },
      taken: takeUp,
      lost: (workerId, runId) => {
        if (!bringing.has(runId)) lostFolder(workerId, runId)
      },
      bringBack: (workerId, runId) => {
        // One try at a time: a worker back on another stream while the last try's changes still land is asked once that
        // try is over, from where it left the folder's record, rather than racing its writes.
        const before = bringing.get(runId)
        return before === undefined ? bringBackNow(workerId, runId) : before.then(() => bringBackNow(workerId, runId))
      },
    },
    readFile: (input) =>
      Effect.suspend(() => {
        const found = holdAt(input)
        const refused = (message: string) => new AgentRequestFailed({ method: 'workspace/file', failure: 'transient', message })
        if (found === undefined) return Effect.fail(refused('This task has nothing open on its worker now.'))
        const read = found.hold.agent.readFile
        // A worker that doesn't send single files: read from the workspace's copy, as its branch was last pushed.
        if (read === undefined)
          return Effect.gen(function* () {
            const file = yield* Effect.promise(() => homeCopyFile(input.worktree, input.path))
            return file ?? (yield* Effect.fail(refused(`The task has no file at ${input.path}.`)))
          })
        return Effect.tryPromise({ try: () => read(input.path, found.folderId), catch: (error) => refused(unavailable(error)) })
      }),
    readFilePart: ({ path, offset, length, ...input }) =>
      Effect.suspend(() => {
        const found = holdAt(input)
        const refused = (message: string) => new AgentRequestFailed({ method: 'workspace/file', failure: 'transient', message })
        if (found === undefined) return Effect.fail(refused('This task has nothing open on its worker now.'))
        const { readFilePart, readFile } = found.hold.agent
        const failing = <A>(read: () => Promise<A>) => Effect.tryPromise({ try: read, catch: (error) => refused(unavailable(error)) })
        if (readFilePart !== undefined) return failing(() => readFilePart(path, offset, length, found.folderId))
        // A worker from before parts sends a file whole, up to its limit, until the workspace has brought it to its own release.
        if (readFile === undefined) return Effect.fail(refused('Update this worker to show its files.'))
        return Effect.map(
          failing(() => readFile(path, found.folderId)),
          (file) => ({ bytes: file.bytes.subarray(offset, offset + length), total: file.bytes.length, version: file.sha256 }),
        )
      }),
    bringRefs: (input) =>
      Effect.gen(function* () {
        const kept = carried.get(input.worktree) ?? new Map<string, string>()
        for (const { name, commit } of input.refs) {
          kept.delete(name)
          kept.set(name, commit)
        }
        for (const name of [...kept.keys()].slice(0, Math.max(0, kept.size - CARRIED_REFS))) kept.delete(name)
        carried.set(input.worktree, kept)
        // Its folder opening there now: once it has, they go into it, as the open may have read what it carries before.
        const opening = openFolders.has(input.worktree) ? undefined : openingNow.get(input.worktree)
        if (opening !== undefined) yield* Effect.promise(() => opening)
        const found = holdAt(input)
        const entry = found?.hold.entries.find((one) => one.worktree === input.worktree)
        if (found === undefined || entry === undefined) return 'later' as const
        yield* bringInto(found.hold, entry, input.refs)
        return 'brought' as const
      }),
    pushFrom: (input) =>
      Effect.gen(function* () {
        const name = nameOf(input.workerId, true)
        const away = () =>
          new WorkerPushFailed({ why: 'away', said: `${name} isn’t connected, so the lead’s work there can’t be reached.` })
        let found = holdAt(input)
        // Kept there while its stream comes back, as after a dropped connection or a restart: waited for, a reconnect's time.
        for (let waited = 0; waited < Duration.toMillis(TAKING_UP_FOR); waited += 100) {
          if (found !== undefined && found.hold.agent.away?.() !== true) break
          if (found === undefined && keptAt(input.worktree) === undefined) break
          yield* Effect.sleep(Duration.millis(100))
          found = holdAt(input)
        }
        if (found === undefined) return keptAt(input.worktree) === undefined ? ('here' as const) : yield* away()
        if (found.hold.agent.away?.() === true) return yield* away()
        const pushed = yield* pushIn(found, input.known)
        const came = found.hold.entries.find((entry) => entry.worktree === input.worktree)
        if (came !== undefined) came.came = pushed.commit
        // All of it there is on its host now: the folder may close once nothing uses it. Held only by its taking up after a
        // restart (`lingering`), or all that ran there stopped by a move (`stilled`), nothing writes there: what went up is
        // all of it.
        const using = found.hold.stilled === true ? 0 : found.hold.agents - (found.hold.lingering === true ? 1 : 0) + found.hold.commands
        if (!pushed.dirty && using === 0) found.hold.pushedClean.add(input.worktree)
        else found.hold.pushedClean.delete(input.worktree)
        // Each of its repositories pushed, not only this one: the folder holds them all, and closing it removes them all.
        const all = found.hold.entries.every((entry) => found.hold.pushedClean.has(entry.worktree))
        if (all && found.hold.unpushed) {
          found.hold.unpushed = false
          save(found.hold)
          letGo(found.hold)
        }
        return pushed
      }),
    openHelper: (input) =>
      Effect.gen(function* () {
        const found = holdAt(input)
        const failed = (reason: string) => new AgentStartFailed({ command: input.providerId, reason })
        if (found === undefined || found.hold.workspaceToolPort !== input.toolPort)
          return yield* failed('Start the lead in this worker checkout before starting its helper.')
        // A helper keeps the folder open as long as it runs, as its lead does.
        if (found.hold.shared) yield* using(found.hold, 'agents')
        return yield* helperIn(found, {
          providerId: input.providerId,
          directory: input.directory,
          ...(input.copy === undefined ? {} : { copy: input.copy }),
          ...(input.skills === undefined ? {} : { skills: input.skills }),
        })
      }),
    openReviewer: (input) =>
      Effect.gen(function* () {
        const { skills, copy, directory, ...rest } = input
        const failed = (reason: string) => new AgentStartFailed({ command: input.providerId, reason })
        // Beside a run's own agent, as a helper starts: a worker that can't takes its reviews on the workspace.
        if (
          !opensFolders(input.workerId, input.projectId) &&
          !shares(input.workerId, input.projectId, input.providerId, skills !== undefined)
        )
          return yield* failed(`${nameOf(input.workerId, true)} can’t start a reviewer beside the task’s folder.`)
        const { hold, joined } = yield* sharedHold({ ...rest, kind: 'agents' })
        const primary = openFolders.get(hold.entries[0]?.worktree ?? input.worktree)
        if (primary === undefined || primary.hold !== hold)
          return yield* failed('The task’s folder on the worker closed as its review started.')
        const reviewer = yield* helperIn(primary, {
          providerId: input.providerId,
          directory,
          copy,
          ...(skills === undefined ? {} : { skills }),
        })
        // What opening the task's folder found, as a lead's start says it: one joined ran no setup.
        return { ...reviewer, ...(joined ? { joined: true } : hold.opened) } satisfies WorkerExecution
      }),
    open: (input) =>
      Effect.gen(function* () {
        const { skills, ...rest } = input
        // A worker that starts agents beside its run's own: the lead is one of them, in the task's folder shared with what else
        // of the task runs there, so a command the person ran goes on when the lead stops, and the lead joins one running.
        if (
          opensFolders(input.workerId, input.projectId) ||
          shares(input.workerId, input.projectId, input.providerId, skills !== undefined)
        ) {
          const { hold, joined } = yield* sharedHold({ ...rest, kind: 'agents' })
          const primary = openFolders.get(hold.entries[0]?.worktree ?? input.worktree)
          if (primary === undefined || primary.hold !== hold)
            return yield* new AgentStartFailed({
              command: input.providerId,
              reason: 'The task’s folder on the worker closed as its lead started.',
            })
          const lead = yield* helperIn(primary, {
            providerId: input.providerId,
            directory: '',
            root: true,
            ...(skills === undefined ? {} : { skills }),
          })
          // What opening it found is said by the start that opened it: one joining a folder open already ran no setup.
          return { ...lead, ...(joined ? { joined: true } : hold.opened) } satisfies WorkerExecution
        }
        // An older worker: the lead is the run's own agent, and the folder lasts as long as it does.
        const hold = yield* openRun({ ...input, shared: false })
        const { agent } = hold
        return {
          transport: {
            _tag: 'Remote',
            stdin: new WritableStream({ write: (bytes: Uint8Array) => agent.write(bytes) }),
            stdout: Readable.toWeb(agent.output) as ReadableStream<Uint8Array>,
            exited: Effect.promise(() =>
              agent.exit.then(
                (result) => ({
                  code: result.exitCode ?? null,
                  signal: result.outcome === AgentRunOutcome.STOPPED ? 'SIGTERM' : null,
                  // What the worker said of it, as where it couldn't launch the agent once the run was ready.
                  ...(result.problem ? { reason: result.problem } : {}),
                }),
                () => ({ code: null, signal: null }),
              ),
            ),
            stop: Effect.promise(() =>
              agent.stop().then(
                () => undefined,
                () => undefined,
              ),
            ),
          },
          path: agent.workspacePath,
          toolPort: hold.toolPort,
          ...(agent.skillsPath === undefined ? {} : { skillsPath: agent.skillsPath }),
          ...(agent.localMcp === undefined ? {} : { localMcp: agent.localMcp }),
          ...hold.opened,
          checkpoint: hold.checkpoint,
        } satisfies WorkerExecution
      }),
  }
}
