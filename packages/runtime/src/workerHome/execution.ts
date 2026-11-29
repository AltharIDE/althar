import { randomUUID } from 'node:crypto'
import { posix } from 'node:path'
import { PassThrough, Readable } from 'node:stream'
import { AgentRequestFailed, AgentStartFailed } from '@althar/provider-adapters'
import {
  acceptWorkerPatch,
  prepareWorkerWorkspace,
  sendSizeWords,
  verifyWorkerIndex,
  type WorkerGitState,
  type WorkerSendLimits,
} from '../workerWorkspace'
import type {
  AssignedRepository,
  CapturedWorkerCheckout,
  WorkerAdmin,
  WorkerExecution,
  WorkerExecutionPlatform,
  WorkerSetupOutcome,
} from '../workerExecution'
import { AgentRunOutcome } from '@althar/worker-protocol'
import {
  isWorkerBusy,
  MAX_WORKER_BUNDLE_BYTES,
  MAX_WORKER_SET_BYTES,
  type AgentWorkerPool,
  type WorkerAgentProcess,
  type WorkerManagedCommand,
  type WorkerManagedProcess,
  type WorkerSetup,
  type WorkerSkillFile,
  WORKER_UPDATE_UNSUPPORTED,
} from '@althar/worker-protocol/agent-runs'
import { Cause, Duration, Effect, Exit, Option, Schedule, Scope, Semaphore } from 'effect'

import type { GitFailed } from '../errors'
import { git } from '../git'
import { homeCopyFile } from '../homeCopyFile'
import { WorkerTaken } from '../workerWait'
import { WorkerHomeError } from './errors'
import type { WorkerEnrollment } from './network'
import type { EnrolledWorker } from './store'

/** What a helper may say on a worker that the home hasn't read yet, before it is stopped for saying too much. */
const HELPER_BUFFER_BYTES = 128 * 1024
/** A lead's, beside its run's idle agent: as much as a busy home may leave unread of a long turn's output for a while. */
const LEAD_BUFFER_BYTES = 8 * 1024 * 1024

/** How often a task's folder open on a worker brings its work home while it is open. */
export const SYNC_EVERY = Duration.seconds(15)

const unavailable = (error: unknown): string => {
  if (error instanceof Error) return error.message
  return typeof error === 'string' ? error : 'The worker connection was lost.'
}

/** A send that couldn't be made, in the words it gives where it gives any (what is too large, and what to do), not git's. */
const saidPlainly = (error: GitFailed): Error | GitFailed => (error.reason === undefined ? error : new Error(error.reason))

const setupOutcome = (report: { exitCode: number; timedOut: boolean; outputTail: Uint8Array }): WorkerSetupOutcome => ({
  code: report.exitCode,
  timedOut: report.timedOut,
  output: Buffer.from(report.outputTail).toString('utf8'),
})

/** The home's ledger of its workers, as its listener keeps it open: who is enrolled, and taking one out. */
export interface WorkerLedger {
  readonly workers: () => ReadonlyArray<EnrolledWorker>
  readonly revoke: (workerId: string) => void
  /**
   * The run a worker's reservation still holds, by the workspace it holds: kept from its start until the worker says it
   * ended, through a dropped connection, so it holds the workspace while it may still be at work there.
   */
  readonly outstanding?: (workerId: string) => { readonly workspaceId: string } | undefined
  /** Where the home is its own authority for its workers: adding them, and their projects. */
  readonly managed?: WorkerEnrollment
}

/**
 * Where a task's work runs when it runs on a worker, from the pool of workers connected now (`active`); with the
 * home's ledger (`ledger`), its own list of every worker it enrolled, connected or not, and taking one out.
 */
export const workerExecution = (
  active: () => AgentWorkerPool | undefined,
  ledger?: () => WorkerLedger | undefined,
  /** Opens the home's worker port, now, where it isn't open: where given, the home adds workers itself. */
  open?: () => Effect.Effect<WorkerLedger, string>,
  /** How often an open folder's work comes home while it is open, so the task's changes read as they are there. */
  syncEvery: Duration.Duration = SYNC_EVERY,
): WorkerExecutionPlatform => {
  /**
   * A task's folder open on a worker: the run the home started there for it, and everything of the task that works in it.
   * A worker on a release that starts agents beside its run's own (`shared`) keeps it open while anything of the task uses
   * it, its lead, its helpers or a command the person ran, each counted; its own agent stays idle, and the folder closes,
   * its work brought home first, once the last of them ends. On an older worker its lead is the run's own agent, and the
   * folder lasts as long as that lead does.
   */
  interface Hold {
    readonly workerId: string
    readonly projectId: string
    readonly workspaceId: string
    readonly agent: WorkerAgentProcess
    readonly shared: boolean
    readonly entries: ReadonlyArray<{ readonly worktree: string; readonly directory: string; readonly workspaceId: string | undefined }>
    readonly checkpoint: WorkerExecution['checkpoint']
    readonly capture: Effect.Effect<ReadonlyMap<string, CapturedWorkerCheckout>, AgentRequestFailed>
    readonly writes: Semaphore.Semaphore
    readonly toolPort: number
    readonly homeToolPort: number
    /** What a helper's copy sent to the worker may leave out: what its copy of the history held, and what this run sent it. */
    readonly limits: WorkerSendLimits
    /** What its opening found: the setup's outcome, and what went to the worker. */
    readonly opened: Pick<WorkerExecution, 'setup' | 'repositorySetup' | 'sent'>
    agents: number
    commands: number
    /** Its last sync under way, with nothing using it: still open, and read from, until that lands. */
    closing: boolean
    /** Closed: its run stopped, or gone with the worker. */
    closed: boolean
    /** Why its last sync didn't land: it stays open, the worker's copy with it, until a sync does. */
    problem?: string
    scope?: Scope.Closeable
  }
  /** Each worktree of a task whose folder is open on its worker, by the hold it is in, and its folder there. */
  const workspaces = new Map<string, { readonly hold: Hold; readonly directory: string; readonly workspaceId: string | undefined }>()
  /** Holds closing, by worker: one opening there waits for it, as the worker runs one at a time. */
  const closing = new Map<string, Promise<void>>()
  /** Where a folder closed without its last changes coming home, by worktree: what to say of the home's copy. */
  const behindAt = new Map<string, string>()
  /** Task folders moving off a worker, by worker and worktree: nothing opens them there again until the move is done. */
  const barred = new Set<string>()
  const barKey = (workerId: string, worktree: string) => `${workerId}\0${worktree}`
  /** One opening at a time on each worker: a lead and a command asking together share the one folder. */
  const openings = new Map<string, Semaphore.Semaphore>()
  const openingOn = (workerId: string) => {
    const found = openings.get(workerId)
    if (found !== undefined) return found
    const made = Semaphore.makeUnsafe(1)
    openings.set(workerId, made)
    return made
  }
  /** The worker as the person named it, or in words that start a sentence (`start`) or go in one. */
  const nameOf = (workerId: string, start = false) => named().get(workerId) ?? (start ? 'The worker' : 'the worker')
  const behindWords = (workerId: string, why: 'offline' | 'unsent') =>
    why === 'offline'
      ? `${nameOf(workerId, true)} went offline before the task’s last changes there came home, so the home’s copy is from its last checkpoint.`
      : `${nameOf(workerId, true)} couldn’t send the task’s last changes home as its folder closed, so the home’s copy is from its last checkpoint.`
  /** The open folder of a worktree, for this worker and project, while its run is still the worker's. */
  const holdAt = (input: { readonly worktree: string; readonly workerId: string; readonly projectId: string }) => {
    const found = workspaces.get(input.worktree)
    if (found === undefined || found.hold.closed || found.hold.workerId !== input.workerId || found.hold.projectId !== input.projectId)
      return undefined
    return found.hold.agent.ownsRun() ? found : undefined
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
    for (const entry of hold.entries) if (workspaces.get(entry.worktree)?.hold === hold) workspaces.delete(entry.worktree)
  }
  /** The last of the task's work there brought home, with what its lead staged there as the home's own staging. */
  const bringHome = (hold: Hold) =>
    Effect.gen(function* () {
      const captured = yield* Effect.exit(hold.capture)
      // A worker that can't send its staged files: its files and commits, without them.
      if (captured._tag === 'Failure') return yield* hold.checkpoint
      for (const [worktree, { index }] of captured.value)
        yield* git(worktree, 'read-tree', index).pipe(
          Effect.mapError(
            () =>
              new AgentRequestFailed({
                method: 'workspace/checkpoint',
                failure: 'transient',
                message: 'The home couldn’t keep what was staged.',
              }),
          ),
        )
    })
  /**
   * Lets a shared folder go once nothing uses it: its work brought home, then its run stopped. Open, and read from, until
   * that lands; taken up again meanwhile, it stays. Where it can't land, the folder stays open, the worker's copy of the work
   * with it, and the steady sync tries again (`problem`): the worker removes a run's copy once its run has stopped.
   */
  const letGo = (hold: Hold) => {
    if (hold.closing || hold.closed || hold.agents + hold.commands > 0) return
    hold.closing = true
    const done = Effect.runPromise(
      Effect.gen(function* () {
        const saved = yield* Effect.exit(bringHome(hold))
        hold.closing = false
        if (hold.agents + hold.commands > 0 || hold.closed) return
        if (saved._tag === 'Failure' && hold.agent.ownsRun()) {
          const why = Cause.findErrorOption(saved.cause)
          hold.problem = `${behindWords(hold.workerId, 'unsent')} Its folder there stays open, with the work, until they do.${Option.isSome(why) ? ` ${why.value.message}` : ''}`
          return
        }
        if (saved._tag === 'Failure') for (const entry of hold.entries) behindAt.set(entry.worktree, behindWords(hold.workerId, 'offline'))
        hold.closed = true
        forget(hold)
        if (hold.scope !== undefined) yield* Scope.close(hold.scope, Exit.void)
      }),
    ).catch(() => undefined)
    closing.set(hold.workerId, done)
    void done.finally(() => {
      if (closing.get(hold.workerId) === done) closing.delete(hold.workerId)
    })
  }
  /** Counts a use of a shared folder for as long as the scope it is asked in lasts. */
  const use = (hold: Hold, kind: 'agents' | 'commands') =>
    Effect.acquireRelease(
      Effect.sync(() => {
        hold[kind] += 1
      }),
      () =>
        Effect.sync(() => {
          hold[kind] -= 1
          letGo(hold)
        }),
    )

  /**
   * Opens a task's folder on a worker: what the task's repositories hold sent there, its setup run, and the run's own agent
   * started; kept, with the run, as long as the scope it is opened in.
   */
  const openRun = (input: {
    readonly workerId: string
    readonly projectId: string
    readonly workspaceId: string
    readonly providerId: string
    readonly worktree: string
    readonly toolPort: number
    readonly setup?: WorkerSetup
    readonly repositories?: ReadonlyArray<AssignedRepository>
    readonly skills?: ReadonlyArray<WorkerSkillFile>
    readonly shared: boolean
  }) =>
    Effect.gen(function* () {
      const { workerId, projectId, workspaceId, providerId, worktree, toolPort, setup, repositories, skills } = input
      const failed = (error: unknown) =>
        error instanceof AgentStartFailed || error instanceof WorkerTaken
          ? error
          : isWorkerBusy(error)
            ? new WorkerTaken({ workerId, reason: unavailable(error) })
            : new AgentStartFailed({ command: providerId, reason: unavailable(error) })
      const pool = active()
      if (pool === undefined) return yield* failed(new Error('The home’s worker listener is unavailable.'))
      if ([worktree, ...(repositories ?? []).map((one) => one.worktree)].some((one) => barred.has(barKey(workerId, one))))
        return yield* failed(new Error(`This task is moving off ${nameOf(workerId)}: it carries on where it goes.`))
      const made = Effect.scoped(
        Effect.gen(function* () {
          // Reserved for this workspace by its start (`reserve`), this open uses the reservation; else it takes the worker here.
          yield* Effect.acquireRelease(
            Effect.suspend(() => {
              if (preparing.has(workerId) || (reserved.has(workerId) && reserved.get(workerId) !== workspaceId))
                return Effect.fail(new WorkerTaken({ workerId, reason: 'This worker is preparing another task.' }))
              reserved.delete(workerId)
              preparing.set(workerId, workspaceId)
              return Effect.void
            }),
            () =>
              Effect.sync(() => {
                preparing.delete(workerId)
                // Readied, or let go: an update asked meanwhile goes where nothing runs there now.
                if (readying(workerId) === undefined) active()?.retryUpdate(workerId)
              }),
          )
          const limits = limitsOf(workerId, projectId)
          const entries = yield* Effect.forEach(
            repositories ?? [{ workspaceId, directory: '', worktree }],
            (entry) =>
              prepareWorkerWorkspace(entry.worktree, limits).pipe(
                Effect.map((checkout) => ({ ...entry, checkout })),
                Effect.mapError(saidPlainly),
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
                `The task’s repositories come to ${sendSizeWords(bytes)} together; the worker takes at most ${sendSizeWords(MAX_WORKER_SET_BYTES)} at once. Update the worker: it then keeps each project’s history, and later sends carry only what’s new. Or run this task on the home.`,
              ),
            )
          // What the home knows it needs there: the send staged, then taken into the worker's copy of the history, or, on an
          // older worker, into its checkout. The checkout a copy makes the worker checks itself, as it knows its copy's size.
          const free = pool.list(projectId).find((one) => one.workerId === workerId)?.capacity?.freeDiskMib
          if (free !== undefined && bytes * 2 > free * 1024 ** 2)
            return yield* failed(
              new Error(
                `The worker has ${sendSizeWords(free * 1024 ** 2)} free; this task’s send of ${sendSizeWords(bytes)} needs about ${sendSizeWords(bytes * 2)} there. Free space on the worker, or run this task on the home.`,
              ),
            )
          const agent = yield* Effect.tryPromise({
            try: (signal) =>
              pool.start(
                workerId,
                { projectId, workspaceId, providerId },
                {
                  signal,
                  // Decided by the slot that receives it, as its own check found it there now.
                  requireReady: true,
                  ...(repositories === undefined ? { checkout: primary.checkout } : { repositories: entries }),
                  toolPort,
                  ...(setup === undefined ? {} : { setup }),
                  ...(skills === undefined ? {} : { skills }),
                },
              ),
            catch: failed,
          })
          return {
            agent,
            limits,
            sent: { bytes, thin: entries.every((entry) => entry.checkout.thin), keeps: limits.keeps === true },
            entries: entries.map(({ worktree, workspaceId, directory, checkout }) => ({
              worktree,
              workspaceId: repositories === undefined ? undefined : workspaceId,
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
      const { agent, entries, limits, sent } = yield* Effect.acquireRelease(made, ({ agent }) => stop(agent))
      if (agent.toolPort === undefined) return yield* failed(new Error('The worker did not open the Althar tools connection.'))
      const scope = yield* Effect.scope
      live.set(workerId, agent)
      yield* Scope.addFinalizer(
        scope,
        Effect.sync(() => {
          if (live.get(workerId) === agent) live.delete(workerId)
        }),
      )
      const writes = yield* Semaphore.make(1)
      const sync = (captureIndex: boolean) =>
        writes.withPermits(1)(
          Effect.gen(function* () {
            const captured = new Map<string, CapturedWorkerCheckout>()
            for (const entry of entries) {
              const changed = yield* Effect.tryPromise({
                try: () => agent.readPatch(entry.base.tree, entry.base.head, entry.workspaceId, captureIndex),
                catch: unavailable,
              })
              // What came back is in files of its own until it is taken in, or refused.
              const home = yield* Effect.gen(function* () {
                const index =
                  captureIndex && changed.index === undefined
                    ? yield* Effect.fail('The worker did not return its staged files.')
                    : captureIndex && changed.index !== undefined
                      ? yield* verifyWorkerIndex(entry.worktree, entry.base.tree, changed.index)
                      : undefined
                const landed = yield* acceptWorkerPatch(entry.worktree, entry.base, changed, agent.ownsRun)
                // As the home's copy has it now, which a copy of the task is checked against.
                if (index !== undefined) captured.set(entry.worktree, { head: changed.head, tree: landed, index })
                return landed
              }).pipe(Effect.ensuring(Effect.sync(() => changed.release?.())))
              entry.base = { head: changed.head, tree: changed.tree, home }
              if (!agent.ownsRun()) return yield* Effect.fail('The worker no longer owns this run.')
            }
            return captured
          }).pipe(
            Effect.mapError(
              (error) => new AgentRequestFailed({ method: 'workspace/checkpoint', failure: 'transient', message: unavailable(error) }),
            ),
          ),
        )
      const hold: Hold = {
        workerId,
        projectId,
        workspaceId,
        agent,
        shared: input.shared,
        entries: entries.map(({ worktree, directory, workspaceId }) => ({ worktree, directory, workspaceId })),
        checkpoint: sync(false).pipe(Effect.asVoid),
        capture: sync(true),
        writes,
        toolPort: agent.toolPort,
        homeToolPort: toolPort,
        // The worker added what it was sent to its copy of the history: a helper's copy needn't carry it again.
        limits: limits.keeps === true ? { ...limits, known: [...(limits.known ?? []), ...entries.flatMap(({ sent }) => sent)] } : limits,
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
        agents: 0,
        commands: 0,
        closing: false,
        closed: false,
      }
      for (const entry of hold.entries) {
        // Sent the home's copy, the worker's is that again.
        behindAt.delete(entry.worktree)
        workspaces.set(entry.worktree, { hold, directory: entry.directory, workspaceId: entry.workspaceId })
      }
      yield* Scope.addFinalizer(
        scope,
        Effect.sync(() => forget(hold)),
      )
      return hold
    })

  /** The task's folder open on its worker for something to use it now: the one open, or one opened for it, shared. */
  const sharedHold = (input: Omit<Parameters<typeof openRun>[0], 'shared'> & { readonly kind: 'agents' | 'commands' }) =>
    openingOn(input.workerId).withPermits(1)(
      Effect.gen(function* () {
        const open = holdAt(input)
        if (open?.hold.shared === true) {
          yield* use(open.hold, input.kind)
          return { hold: open.hold, joined: true }
        }
        // One closing there goes first: the worker runs one at a time.
        const before = closing.get(input.workerId)
        if (before !== undefined) yield* Effect.promise(() => before)
        const scope = yield* Scope.make()
        const opened = yield* Effect.exit(openRun({ ...input, shared: true }).pipe(Scope.provide(scope)))
        if (opened._tag === 'Failure') {
          yield* Scope.close(scope, opened)
          return yield* Effect.failCause(opened.cause)
        }
        const hold = opened.value
        hold.scope = scope
        // Its own agent is never spoken to: what it may print is read and let go.
        hold.agent.output.resume()
        // Gone, as when the worker drops out, it is closed at once: what uses it hears so as its own processes end.
        const gone = () => {
          if (hold.closed) return
          hold.closed = true
          forget(hold)
          // What it did since its last checkpoint didn't come home.
          for (const entry of hold.entries) behindAt.set(entry.worktree, behindWords(hold.workerId, 'offline'))
          void Effect.runPromise(Scope.close(scope, Exit.void))
        }
        void hold.agent.exit.then(gone, gone)
        // Its work comes home as it goes, as a local task's is on its disk: what it changed reads there within moments.
        yield* Effect.forkIn(
          Effect.ignore(
            hold.checkpoint.pipe(
              // Landed at last, after a close that didn't: it closes now, where nothing uses it.
              Effect.tap(() =>
                Effect.sync(() => {
                  if (hold.problem === undefined) return
                  delete hold.problem
                  letGo(hold)
                }),
              ),
            ),
          ).pipe(Effect.repeat(Schedule.spaced(syncEvery)), Effect.delay(syncEvery)),
          scope,
        )
        yield* use(hold, input.kind)
        return { hold, joined: false }
      }),
    )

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
       * while the home is busy, as the run's own agent has, rather than a helper's.
       */
      readonly root?: boolean
    },
  ) =>
    Effect.gen(function* () {
      const { hold } = found
      const failed = (reason: string) => new AgentStartFailed({ command: input.providerId, reason })
      const start = hold.agent.startHelper
      if (start === undefined) return yield* failed('Update this worker to start helper agents.')
      const limit = input.root === true ? LEAD_BUFFER_BYTES : HELPER_BUFFER_BYTES
      const output = new PassThrough({ highWaterMark: limit })
      output.on('error', () => undefined)
      let process: WorkerManagedProcess | undefined
      let overflowed = false
      const stop = (child: WorkerManagedProcess) => Effect.tryPromise(() => child.stop()).pipe(Effect.catch(() => Effect.void))
      const commandId = `proc_${randomUUID().replaceAll('-', '')}`
      const folder = input.root === true ? input.directory : [found.directory, input.directory].filter(Boolean).join('/')
      const made = Effect.scoped(
        Effect.gen(function* () {
          const checkout =
            input.copy === undefined
              ? undefined
              : yield* prepareWorkerWorkspace(input.copy, hold.limits).pipe(
                  Effect.mapError((error) => failed(unavailable(saidPlainly(error)))),
                )
          const child = yield* Effect.tryPromise({
            try: () =>
              start({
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
              }),
            catch: (error) => failed(unavailable(error)),
          })
          return { child, base: checkout === undefined ? undefined : { head: checkout.head, tree: checkout.tree } }
        }),
      )
      const { child, base } = yield* Effect.acquireRelease(made, ({ child }) =>
        stop(child).pipe(
          Effect.ensuring(
            Effect.sync(() => {
              output.destroy()
            }),
          ),
        ),
      )
      process = child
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
      const checkpoint =
        copy === undefined || owns === undefined
          ? hold.checkpoint
          : hold.writes.withPermits(1)(
              Effect.gen(function* () {
                const previous = baseline
                if (previous === undefined || !owns()) return yield* Effect.fail('The worker no longer owns this helper checkout.')
                const changed = yield* Effect.tryPromise({
                  try: () => hold.agent.readPatch(previous.tree, previous.head, commandId),
                  catch: unavailable,
                })
                const home = yield* acceptWorkerPatch(copy, previous, changed, owns).pipe(
                  Effect.ensuring(Effect.sync(() => changed.release?.())),
                )
                baseline = { head: changed.head, tree: changed.tree, home }
              }).pipe(
                Effect.mapError(
                  (error) => new AgentRequestFailed({ method: 'workspace/checkpoint', failure: 'transient', message: unavailable(error) }),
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
              (result) => ({ code: result.exitCode ?? null, signal: result.outcome === AgentRunOutcome.STOPPED ? 'SIGTERM' : null }),
              () => ({ code: null, signal: null }),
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
    })

  /** A command the person ran, in an open folder's repository, stopped with the scope it is started in. */
  const startIn = (
    found: { readonly hold: Hold; readonly directory: string },
    command: WorkerManagedCommand,
    failed: (reason: string) => AgentStartFailed,
  ) =>
    Effect.acquireRelease(
      Effect.tryPromise({
        try: () => found.hold.agent.startCommand({ ...command, directory: [found.directory, command.directory].filter(Boolean).join('/') }),
        catch: (error) => failed(unavailable(error)),
      }),
      (process) => Effect.tryPromise(() => process.stop()).pipe(Effect.catch(() => Effect.void)),
    )
  /** What a send to a worker for a project may leave out and how large it may be, as the worker said it on its stream. */
  const limitsOf = (workerId: string, projectId: string): WorkerSendLimits => {
    const history = active()?.history(workerId, projectId)
    if (history === undefined) return { maxBytes: MAX_WORKER_BUNDLE_BYTES }
    return { maxBytes: history.maxBytes, keeps: history.keeps, known: history.commits }
  }
  /** The workers being readied for a task, each by the workspace it is readied for: it holds the worker as a run does. */
  const preparing = new Map<string, string>()
  /** The workers held for a start that hasn't opened there yet, each by its workspace (`reserve`): used once, by its open. */
  const reserved = new Map<string, string>()
  /** Being readied for a task, or held for one about to be. */
  const readying = (workerId: string) => preparing.get(workerId) ?? reserved.get(workerId)
  /** The agent each worker runs for a lead of this home now: a run a worker holds with none here is no lead's any more. */
  const live = new Map<string, WorkerAgentProcess>()
  /** A worker at work, or being readied for a task: taking it out would cut its task off, so it waits. */
  const working = (workerId: string) =>
    readying(workerId) !== undefined || (active()?.connected() ?? []).some((one) => one.workerId === workerId && one.busy)
  const named = () => new Map((ledger?.()?.workers() ?? []).flatMap(({ workerId, name }) => (name === undefined ? [] : [[workerId, name]])))
  /** The home's managed enrollment, its worker port opened first where it isn't yet. */
  const managed = Effect.gen(function* () {
    const listening = ledger?.() ?? (open === undefined ? undefined : yield* open())
    if (listening?.managed === undefined) return yield* Effect.fail('This home takes workers by its operator’s certificates.')
    return listening.managed
  })
  const said = (error: unknown) =>
    error instanceof WorkerHomeError || error instanceof Error ? error.message : 'The home couldn’t do that.'
  const admin: WorkerAdmin | undefined =
    open === undefined
      ? undefined
      : {
          add: (input) => Effect.flatMap(managed, (enrollment) => Effect.try({ try: () => enrollment.enroll(input), catch: said })),
          code: (name) => Effect.flatMap(managed, (enrollment) => Effect.tryPromise({ try: () => enrollment.code(name), catch: said })),
          assign: (workerId, projectIds) =>
            Effect.flatMap(managed, (enrollment) => Effect.try({ try: () => enrollment.assign(workerId, projectIds), catch: said })),
        }
  return {
    ...(admin === undefined ? {} : { admin }),
    reserve: (workerId, workspaceId) => {
      if (working(workerId)) return
      reserved.set(workerId, workspaceId)
      return () => {
        if (reserved.get(workerId) !== workspaceId) return
        reserved.delete(workerId)
        // Held no longer, and not run after all: an update asked meanwhile goes now.
        if (readying(workerId) === undefined) active()?.retryUpdate(workerId)
      }
    },
    settle: (workerId) => {
      // Being readied, or run by a lead here, it is in use; else what it holds is no lead's.
      if (readying(workerId) !== undefined || live.has(workerId)) return false
      return active()?.stopRun(workerId) ?? false
    },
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
          busy: busy || readying(workerId) !== undefined,
          ...(capacity === undefined ? {} : { capacity }),
          ...(signedIn === undefined ? {} : { signedIn: [...signedIn] }),
          ...(readiness === undefined ? {} : { readiness }),
        }
      })
    },
    enrolled: () => {
      const listing = ledger?.()
      if (listing === undefined) return null
      const live = new Map((active()?.connected() ?? []).map((worker) => [worker.workerId, worker]))
      return listing.workers().map(({ workerId, projectIds, name, ssh }) => {
        const worker = live.get(workerId)
        // The workspace its run holds, connected or not: one that dropped mid-run still holds it until it says it stopped.
        const workspaceId = listing.outstanding?.(workerId)?.workspaceId ?? readying(workerId)
        const holding = workspaceId === undefined ? {} : { workspaceId }
        const update = active()?.updateOf(workerId)
        const known = {
          ...(name === undefined ? {} : { name }),
          ...(ssh === undefined ? {} : { ssh }),
          ...(update === undefined ? {} : { update }),
        }
        if (worker === undefined)
          return { workerId, ...known, connected: false, busy: workspaceId !== undefined, providers: [], projectIds, ...holding }
        return {
          workerId,
          ...known,
          ...(worker.signedIn === undefined ? {} : { signedIn: worker.signedIn }),
          ...(worker.release === undefined ? {} : { release: worker.release }),
          ...(worker.updatesOnRequest === true ? { updatesOnRequest: true } : {}),
          ...(worker.readiness === undefined ? {} : { readiness: worker.readiness }),
          ...(worker.anyProject === undefined ? {} : { anyProject: worker.anyProject }),
          connected: true,
          busy: worker.busy || workspaceId !== undefined,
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
          if (listing === undefined) throw new Error('This home takes no workers.')
          if (working(workerId)) throw new Error('It runs a task. Remove it once that finishes.')
          // Gone mid-run, it holds its task's workspace until it reconnects and says that run stopped. Taken out now, it
          // couldn't, and the workspace would stay held for good.
          if (listing.outstanding?.(workerId) !== undefined)
            throw new Error('It went offline during a task. Start it again so it can stop that work, then remove it.')
          listing.revoke(workerId)
        },
        catch: (error) => (error instanceof Error ? error.message : 'Could not remove the worker.'),
      }),
    update: (workerId) =>
      Effect.try({
        try: () => {
          const pool = active()
          const listing = ledger?.()
          if (pool === undefined || listing === undefined) throw new Error('This home takes no workers.')
          if (!listing.workers().some((one) => one.workerId === workerId)) throw new Error('This home has no such worker.')
          // Not while the home readies it for a task: told once that's let go, or after the run, between runs.
          if (!pool.update(workerId, undefined, (id) => readying(id) !== undefined)) throw new Error(WORKER_UPDATE_UNSUPPORTED)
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
      const hold = [...new Set([...workspaces.values()].map(({ hold }) => hold))].find((one) => one.workerId === workerId)
      return hold === undefined ? undefined : { workspaceId: hold.workspaceId, agents: hold.agents, commands: hold.commands }
    },
    holds: (input) => holdAt(input) !== undefined,
    behind: (worktree) => workspaces.get(worktree)?.hold.problem ?? (workspaces.has(worktree) ? undefined : behindAt.get(worktree)),
    closeFolder: (input) =>
      Effect.gen(function* () {
        barred.add(barKey(input.workerId, input.worktree))
        const found = workspaces.get(input.worktree)
        if (found === undefined || found.hold.workerId !== input.workerId || found.hold.closed) return { stopped: 0 }
        const { hold } = found
        const stopped = hold.commands
        // What it did since the move's own checkpoint comes home as best it can: the person moved it, so it closes either way.
        yield* Effect.ignore(bringHome(hold))
        hold.closed = true
        forget(hold)
        if (hold.scope !== undefined) yield* Scope.close(hold.scope, Exit.void)
        return { stopped }
      }),
    unbar: (input) => {
      barred.delete(barKey(input.workerId, input.worktree))
    },
    putFiles: (input) =>
      Effect.gen(function* () {
        const found = holdAt(input)
        if (found === undefined) return
        const refused = (message: string) => new AgentRequestFailed({ method: 'workspace/file', failure: 'transient', message })
        const write = found.hold.agent.writeFile
        if (write === undefined)
          return yield* refused(`Update ${nameOf(input.workerId)} to put a canvas’s files in the task’s folder there.`)
        // One at a time, as the worker takes them, each beneath the folder's .althar folder.
        for (const file of input.files)
          yield* Effect.tryPromise({
            try: () => write(file.path, file.bytes, found.workspaceId),
            catch: (error) => refused(unavailable(error)),
          })
      }),
    startCommand: (input) =>
      Effect.gen(function* () {
        const failed = (reason: string) => new AgentStartFailed({ command: input.command, reason })
        const { opening, ...command } = input
        const open = holdAt(input)
        if (open !== undefined) {
          // Open in its lead's own run on an older worker, the command lasts as long as that lead; else as long as it runs.
          if (open.hold.shared) yield* use(open.hold, 'commands')
          return yield* startIn(open, command, failed)
        }
        if (opening === undefined)
          return yield* failed(
            `${nameOf(input.workerId, true)} has nothing of this task open, and Althar couldn’t say how to open it there.`,
          )
        // What the folder opens with, as its lead's start would open it.
        const how = yield* opening
        if (!shares(input.workerId, input.projectId, how.providerId, false))
          return yield* failed(
            `Update ${nameOf(input.workerId)} to run this task’s commands while its lead isn’t running: its release runs them only beside its lead.`,
          )
        const { hold, joined } = yield* sharedHold({
          workerId: input.workerId,
          projectId: input.projectId,
          workspaceId: how.workspaceId,
          providerId: how.providerId,
          worktree: how.worktree,
          toolPort: how.toolPort,
          ...(how.setup === undefined ? {} : { setup: how.setup }),
          ...(how.repositories === undefined ? {} : { repositories: how.repositories }),
          kind: 'commands',
        })
        if (!joined && how.record !== undefined) yield* how.record(hold.opened)
        const found = workspaces.get(input.worktree)
        if (found?.hold !== hold) return yield* failed(`This repository isn’t part of the task’s folder on ${nameOf(input.workerId)}.`)
        return yield* startIn(found, command, failed)
      }),
    readFile: (input) =>
      Effect.suspend(() => {
        const found = holdAt(input)
        const refused = (message: string) => new AgentRequestFailed({ method: 'workspace/file', failure: 'transient', message })
        if (found === undefined) return Effect.fail(refused('This task has nothing open on its worker now.'))
        const read = found.hold.agent.readFile
        // A worker that doesn't send single files: its folder comes home, and the file is read there.
        if (read === undefined)
          return Effect.gen(function* () {
            yield* found.hold.checkpoint
            const file = yield* Effect.promise(() => homeCopyFile(input.worktree, input.path))
            return file ?? (yield* Effect.fail(refused(`The task has no file at ${input.path}.`)))
          })
        return Effect.tryPromise({ try: () => read(input.path, found.workspaceId), catch: (error) => refused(unavailable(error)) })
      }),
    captureCheckouts: (input) =>
      Effect.suspend(() => {
        const found = holdAt(input)
        if (found !== undefined) return found.hold.capture
        return Effect.fail(
          new AgentRequestFailed({
            method: 'workspace/checkpoint',
            failure: 'transient',
            message: 'This task has nothing open on its worker now: the home’s copy is all of its work.',
          }),
        )
      }),
    checkpointWorktree: (input) =>
      Effect.suspend(() => {
        const found = holdAt(input)
        if (found !== undefined) return found.hold.checkpoint
        // Nothing open there: the home has all of it, unless the folder closed before its last changes came home.
        const behind = workspaces.has(input.worktree) ? undefined : behindAt.get(input.worktree)
        return behind === undefined
          ? Effect.void
          : Effect.fail(new AgentRequestFailed({ method: 'workspace/checkpoint', failure: 'transient', message: behind }))
      }),
    openHelper: (input) =>
      Effect.gen(function* () {
        const found = holdAt(input)
        const failed = (reason: string) => new AgentStartFailed({ command: input.providerId, reason })
        if (found === undefined || found.hold.homeToolPort !== input.toolPort)
          return yield* failed('Start the lead in this worker checkout before starting its helper.')
        // A helper keeps the folder open as long as it runs, as its lead does.
        if (found.hold.shared) yield* use(found.hold, 'agents')
        return yield* helperIn(found, {
          providerId: input.providerId,
          directory: input.directory,
          ...(input.copy === undefined ? {} : { copy: input.copy }),
          ...(input.skills === undefined ? {} : { skills: input.skills }),
        })
      }),
    open: (input) =>
      Effect.gen(function* () {
        const { skills, ...rest } = input
        // A worker that starts agents beside its run's own: the lead is one of them, in the task's folder shared with what else
        // of the task runs there, so a command the person ran goes on when the lead stops, and the lead joins one running.
        if (shares(input.workerId, input.projectId, input.providerId, skills !== undefined)) {
          const { hold, joined } = yield* sharedHold({ ...rest, kind: 'agents' })
          const primary = workspaces.get(hold.entries[0]?.worktree ?? input.worktree)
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
