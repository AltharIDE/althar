import { existsSync } from 'node:fs'
import { homedir } from 'node:os'
import { dirname, join, posix, relative, sep } from 'node:path'
import { workerName, workerNameOf } from '@althar/contracts'
import { Ids, type RecordEventId, type Timestamp, newId } from '@althar/domain'
import type { Ledger } from '@althar/persistence-sqlite'
import { REMOTE_FETCH_MS } from '@althar/worker-protocol/agent-runs'
import {
  AgentRequestFailed,
  AgentExited,
  AgentStartFailed,
  OptionUnavailable,
  type Question,
  type SessionEvent,
  type SessionOptions,
  type StopReport,
  adapterNode,
  connect,
  inFlatpakSandbox,
  skillsIn,
  type AgentDefinition,
} from '@althar/provider-adapters'
import { Cause, Clock, Data, Deferred, Duration, Effect, Exit, Option, Queue, type Schema, Scope, Semaphore, Stream } from 'effect'
import { SqlClient, type SqlError } from 'effect/sql'
import type { Account, Accounts } from '../agents/accounts/accounts'
import { heldSkillsFor, serversFor } from '../agents/tools/agentTools'
import { touchCard } from '../store/threads/cards'
import { type AgentEntry, RuntimeConfig, type RuntimeOptions, SIGNED_OUT_GIT_CONFIG } from '../store/instance/config'
import { redact } from '../store/artifacts/diagnostics'
import { SessionFailed } from '../kit/errors/errors'
import type { FailuresService } from '../store/instance/failures'
import type { FollowUps, Owed, SessionEnd } from '../store/records/followUps'
import type { InstanceInfo } from '../store/instance/instance'
import { type LeftRunning, stillBusy } from '../workspace/launches/leftRunning'
import type { Limits } from '../agents/accounts/limits'
import type { Live } from '../store/instance/live'
import { composeEnvOf, WORK, workOf } from '../kit/machine/machine'
import { type Permissions, type RequestContext, moveSession } from '../policy/permissions/permissions'
import type { Policies } from '../policy/policies'
import { processes, treeOf } from '../kit/machine/ports'
import { guardEnv, guardHolds } from '../policy/rules/pushGuard'
import type { Questions } from '../policy/permissions/questions'
import type { Setups } from '../workspace/launches/setups'
import { change, fact, timestamp } from '../store/records/records'
import {
  type Brief,
  LEFT_STOPS_WITHIN,
  type Running,
  SESSION_START_TIMEOUT,
  StartTimedOut,
  type StopRequest,
  type Store,
  type ThreadContext,
  agentLost,
  cwdOf,
  foldersOf,
  heardContext,
  heldFor,
  offSwitchedOff,
  onlyReads,
  optionValue,
  ownPlacesOf,
  settleEffort,
  skillsSaid,
  toolRoleOf,
  upFrontSaid,
} from './state'
import { type RunSkills, refusalOf, runSkills } from '../agents/tools/skills'
import { blockGoalAfterDisconnect } from './threadGoals'
import {
  joinedLine,
  joinedWithout,
  type SettingsHold,
  settingsHoldFor,
  settingsLine,
  withoutSettings,
} from '../policy/rules/repositoryTrust'
import { addItem, betweenTurns, recorder, sayMissingMcp } from '../store/threads/threads'
import { contentOf } from '../store/threads/itemContent'
import type { ToolServer } from '../agents/tools/toolServer'
import { ToolRefused } from '../kit/errors/toolErrors'
import type { InstallFailed } from '../agents/installs/installs'
import { taskWorker, type WorkerExecution } from '../store/plans/workerExecution'
import { WorkerTaken } from '../store/plans/workerWait'
import { workerSkillFiles } from '../agents/tools/workerSkills'
import { type LeftOut, workerStdioMcp } from '../agents/tools/workerMcp'
import { startsAgain } from '../agents/installs/startAgain'
import { workerOpeningOf, workerRefusal } from '../workspace/workers/workerOpening'
import { folderGoneWords, modelGoneWords, modelMissingWords, sentWords, signInEndedWords, summarize } from '../store/words/words'

/**
 * How long an agent may take to start on a worker: a quarter of an hour, and the hour the worker gives a fetch from the
 * code host (`REMOTE_FETCH_MS`) for each that may run first: each of the task's repositories as its folder opens there, and
 * a reviewer's own copy of each besides. Never shorter than the worker's own deadlines, so a fetch still within them, on a
 * connection that is well, never times the start out here.
 */
export const workerStartWithin = (thread: { readonly role: string; readonly repositories?: ReadonlyArray<unknown> }) => {
  const repositories = Math.max(1, thread.repositories?.length ?? 1)
  const fetches = thread.role === 'reviewer' ? 2 * repositories : repositories
  return Duration.millis(15 * 60_000 + fetches * REMOTE_FETCH_MS)
}

export interface SessionConnectionsDependencies {
  readonly accounts: Accounts['Service']
  readonly asideState: (
    taskId: string,
  ) => Effect.Effect<{ aside: boolean; brought: boolean; unsaid: boolean }, SqlError.SqlError, SqlClient.SqlClient>
  readonly betweenAgents: Duration.Duration
  readonly deliveries: (running: Running) => Effect.Effect<never, SqlError.SqlError, Store>
  readonly failures: FailuresService
  /** What follows from a session's end, owed as it is recorded and given as Live says so. */
  readonly followUps: FollowUps['Service']
  readonly heardBackground: (running: Running, event: SessionEvent) => Effect.Effect<void>
  readonly heardPlan: (running: Running, event: SessionEvent) => Effect.Effect<void>
  readonly heardWork: (running: Running, event: SessionEvent) => Effect.Effect<void>
  readonly instance: InstanceInfo
  readonly limits: Limits['Service']
  readonly live: Live['Service']
  readonly permissions: Permissions['Service']
  readonly policies: Policies['Service']
  readonly questions: Questions['Service']
  /** Forgets what Althar holds of an agent, its sign-in as last checked and the models it offers, so both are read again. */
  readonly refreshAgent: (agentId: string) => Effect.Effect<void>
  /**
   * Downloads the agent's own program where Althar can (`Installs.install`): at its first use, a session's start, where
   * it isn't on this computer yet. True once it is there; false where nothing here downloads programs.
   */
  readonly install?: (definition: AgentDefinition) => Effect.Effect<boolean, InstallFailed>
  /** Whether Althar knows the agent to have offered the model lately, as the pickers and list_models show it (Models' catalog). */
  readonly listedLately: (agentId: string, model: string) => Effect.Effect<boolean>
  /** A start found the account no longer lists the model, after asking it again: the pickers leave it out there a while. */
  readonly modelGone: (accountId: string, model: string) => Effect.Effect<void>
  readonly quietFor: Duration.Duration
  readonly run: <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.Effect<A, E>
  readonly runtimeConfig: RuntimeOptions
  readonly sessionFact: (
    thread: ThreadContext,
    sessionId: string,
    revision: number,
    type: string,
    payload?: unknown,
  ) => Effect.Effect<
    { readonly sequence: number; readonly id: RecordEventId; readonly occurredAt: Timestamp },
    SqlError.SqlError | Schema.SchemaError,
    Ledger
  >
  readonly sessionsScope: Scope.Closeable
  readonly sessionsSql: SqlClient.SqlClient
  readonly setups: Setups['Service']
  /** Whether the account's usage was last read as needing its sign-in again (PlanUsage). */
  readonly signInFault: (accountId: string) => Effect.Effect<boolean>
  readonly skillsConfig: RuntimeOptions['skills']
  readonly stopGrace: Duration.Duration
  readonly stopTrees: (running: Running, trees: ReadonlyArray<ReadonlyArray<number>>) => Effect.Effect<void>
  readonly threads: Map<string, Running>
  readonly toolServer: ToolServer['Service']
  readonly treeOfLeft: (running: Running, left: LeftRunning) => Effect.Effect<readonly number[]>
  readonly wakeFor: Duration.Duration
}

/** A first start that failed in a way that may pass: started again, once, afresh (`connectSession`). */
class StartAgain extends Data.TaggedError('StartAgain')<{}> {}

/** A first start whose agent's own program isn't there yet, or is of another version: looked for again a while (`connectSession`). */
class ProgramArriving extends Data.TaggedError('ProgramArriving')<{ readonly check: () => string | undefined }> {}

/** A start whose agent doesn't list its model just now, where it listed it lately: asked again a while (`connectSession`). */
class ModelMissing extends Data.TaggedError('ModelMissing')<{}> {}

/** A start its thread's stop called off as it went, whatever it was waiting on: its worker's folder opening and setup too. */
class StartCalledOff extends Data.TaggedError('StartCalledOff')<{}> {}

/** What a start cut short by a stop says: no agent starts, and nothing is said as a start that failed. */
const STOPPED_STARTING = 'Stopped before it started.'
export const stoppedStart = (agentId: string, reason = STOPPED_STARTING) =>
  new SessionFailed({ agentId, reason, summary: reason, stopped: true })

/** A start its thread's stop calls off (`startCall`): done as it stops, whether its thread was stopped since it was asked for. */
interface StartCall {
  readonly calledOff: Deferred.Deferred<void>
  readonly stopped: () => boolean
  readonly done: () => void
}

/**
 * How long a start asks its agent again for a model it listed lately and doesn't list now, and how often. An agent's list
 * can come back short for a while: Codex, whose list from OpenAI briefly left out GPT-6.2 Sol and GPT-6.1 Terra, keeps what it
 * fetched for 5 minutes (`~/.codex/models_cache.json`). Each try is a new process of the agent, which reads its list afresh.
 */
const MODEL_WAIT = { every: Duration.seconds(30), within: Duration.minutes(6) }

/** A while, as a person reads it: `6 minutes`, `90 seconds`. */
const whileWords = (span: Duration.Duration) => {
  const seconds = Math.max(1, Math.round(Duration.toSeconds(span)))
  if (seconds >= 120 && seconds % 60 === 0) return `${seconds / 60} minutes`
  if (seconds === 60) return 'a minute'
  return seconds === 1 ? 'a second' : `${seconds} seconds`
}

/** Whether a start failed because the agent doesn't offer the model it was put on. */
const modelRefused = (cause: Cause.Cause<unknown>, definition: AgentEntry['definition']) => {
  const error = Cause.findErrorOption(cause)
  return Option.isSome(error) && error.value instanceof OptionUnavailable && error.value.configId === definition.options.model
}

/**
 * How long a start waits for the program Althar brings for its agent, and
 * how often it looks: an install of Althar unpacks Claude Code's 364 MB in
 * minutes, and one under way when a start comes is usually done well within
 * a minute of it. A start never waits on it longer; a broken install is said
 * then, as it stands.
 */
const PROGRAM_WAIT = { every: Duration.seconds(3), within: Duration.minutes(1) }

/** How much of what an exited agent wrote goes with why it didn't start. */
const STDERR_KEPT = 2_000

/** The agent's whole answer to the request that failed its start, with any credential in it taken out, for the log and the record. */
const answerOf = (cause: Cause.Cause<unknown>): string | undefined => {
  const found = Cause.findErrorOption(cause)
  if (Option.isNone(found)) return undefined
  const error = found.value
  if (error instanceof AgentRequestFailed) return error.raw === undefined ? undefined : redact(error.raw)
  // One that exited as it started answered only on its stderr: its end, which says why.
  if (error instanceof AgentExited) return error.stderr.trim() === '' ? undefined : redact(error.stderr).trim().slice(-STDERR_KEPT)
  return undefined
}

/** The variables a launch inherits from Althar's own environment, as `process.ts` hands them on. */
const inherited = (names: ReadonlyArray<string> | undefined): Record<string, string> =>
  Object.fromEntries((names ?? []).flatMap((name) => (process.env[name] === undefined ? [] : [[name, process.env[name]!]])))

export const makeSessionConnections = (dependencies: SessionConnectionsDependencies) => {
  const {
    accounts,
    betweenAgents,
    deliveries,
    failures,
    followUps,
    heardBackground,
    heardPlan,
    heardWork,
    instance,
    limits,
    listedLately,
    live,
    modelGone,
    permissions,
    policies,
    questions,
    quietFor,
    refreshAgent,
    install,
    run,
    runtimeConfig,
    sessionFact,
    sessionsScope,
    sessionsSql,
    setups,
    signInFault,
    skillsConfig,
    stopGrace,
    stopTrees,
    threads,
    toolServer,
    treeOfLeft,
    wakeFor,
  } = dependencies

  /** Starts waiting for their agent to list their model again, by thread: a stop calls each off (`callOffWaits`). */
  const modelWaits = new Map<string, Set<Deferred.Deferred<void>>>()
  /**
   * Starts under way, by thread, however far they got: a stop calls each off at once (`callOffWaits`), without the thread's
   * lock the start holds, so a stop never waits on what a start waits on, as a worker's setup that runs for minutes.
   */
  const startCalls = new Map<string, Set<Deferred.Deferred<void>>>()
  /**
   * Threads whose start holds their lock now, past finding nothing running there (`startCall` with `holding`): their stop
   * answers without waiting for the lock, and the start stops what it started itself (`activate`).
   */
  const holding = new Set<string>()

  /**
   * Whether a start failed because the agent doesn't offer the step's model while its account's usage reads as needing its
   * sign-in again: a signed-out Codex lists fewer models, and its `login status` may still say it is signed in, so the model
   * missing is how its ended sign-in shows. Said as the sign-in, whose call offers signing in again, not as the model.
   */
  const signedOutRefusal = (cause: Cause.Cause<unknown>, definition: AgentEntry['definition'], account: Account) =>
    modelRefused(cause, definition) ? signInFault(account.id) : Effect.succeed(false)

  /**
   * Ends a session: closes it and its process, and records how both ended.
   * However recording it goes, its process is closed, the thread hears it
   * ended and whoever waits on it stops waiting: nothing is left holding
   * the session, nor stopping it, for ever.
   */
  const supervise = (running: Running) => {
    let ended: string | undefined
    let interrupted = false
    // What follows from its end, owed with it and given as Live says it ended once it is recorded. Where the record failed,
    // nothing is owed, and it is given all the same, as Live says it ended. Ended as the runtime closes, nothing is owed or
    // given: its modules have stopped listening, and a restart carries it on itself (Busy starts the turn it waited to give).
    let owed: Owed | undefined
    let recorded = false
    let closing = false
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const outcome = yield* Effect.raceFirst(
        Effect.map(running.connection.closed, () => undefined),
        Deferred.await(running.stopRequest),
      )
      ended = outcome === undefined ? 'lost' : outcome.state
      closing = outcome?.state === 'completed' && outcome.reason === 'shutdown'
      running.stopping = true
      if (threads.get(running.thread.threadId) === running) threads.delete(running.thread.threadId)
      yield* running.revokeTools
      yield* permissions.withdrawAll(running.sessionId)
      // What it asked the person stays for them: the answer goes to the agent on the thread next.
      yield* questions.release(running.sessionId)
      yield* Scope.close(running.scope, Exit.void)
      const stop: StopReport | undefined = running.connection.process === undefined ? undefined : yield* running.connection.process.stopped
      const exit = yield* running.connection.closed.pipe(Effect.timeoutOption(Duration.seconds(3)))
      const state = outcome === undefined ? 'lost' : outcome.state
      yield* sql.withTransaction(
        Effect.gen(function* () {
          const at = yield* timestamp
          if (running.connection.process !== undefined) {
            const [process] = yield* sql<{
              id: string
            }>`SELECT id FROM processes WHERE provider_session_id = ${running.sessionId} ORDER BY launched_at DESC LIMIT 1`
            if (process !== undefined) {
              yield* change('processes', process.id, {
                state: stop !== undefined && stop.signal !== 'none' ? 'killed' : 'exited',
                exitCode: Option.isSome(exit) ? exit.value.code : null,
                signal: stop !== undefined && stop.signal !== 'none' ? stop.signal : Option.isSome(exit) ? exit.value.signal : null,
                endedAt: at,
              })
            }
          }
          // A turn cut short by the agent going leaves no end of its own.
          const open = yield* sql<{
            id: string
            state: string
          }>`SELECT id, state FROM turn_deliveries WHERE provider_session_id = ${running.sessionId} AND state IN ('pending', 'delivered')`
          // The prompt's exit handler may have recorded its failure before supervision got here.
          const [last] = yield* sql<{ state: string; errorClass: string | null }>`
                SELECT state, error_class FROM turn_deliveries WHERE provider_session_id = ${running.sessionId}
                ORDER BY requested_at DESC, rowid DESC LIMIT 1`
          interrupted = open.length > 0 || (last?.state === 'failed' && last.errorClass === 'agent_exited')
          for (const turn of open) {
            const stoppedBeforeDispatch = turn.state === 'pending' && outcome !== undefined
            // Interrupted by the person, its agent never answering: stopped with its session, it is their stop all the same.
            const stoppedBy = outcome !== undefined && running.stoppedBy === 'person' ? running.stoppedBy : undefined
            const cutByStop = stoppedBeforeDispatch || stoppedBy !== undefined
            const turnState = cutByStop ? 'interrupted' : 'failed'
            const errorClass = cutByStop ? null : 'agent_exited'
            yield* Effect.logWarning('Turn ended').pipe(
              Effect.annotateLogs({
                turn: turn.id,
                thread: running.thread.threadId,
                session: running.sessionId,
                agent: running.entry.definition.id,
                state: turnState,
                errorClass,
              }),
            )
            const revision = yield* change('turn_deliveries', turn.id, { state: turnState, errorClass, endedAt: at })
            yield* fact({
              projectId: running.thread.projectId,
              aggregateType: 'turn_delivery',
              aggregateId: turn.id,
              revision,
              type: `turn_delivery.${turnState}`,
              payload: { stoppedBy },
              actorId: instance.systemId,
            })
          }
          const revision = yield* moveSession(running.sessionId, state, {
            endedAt: at,
            ...(outcome?.state === 'superseded' ? { supersededBySessionId: outcome.by } : {}),
          })
          yield* sessionFact(running.thread, running.sessionId, revision, `provider_session.${state}`, {
            ...(stop === undefined ? {} : { stop }),
            ...(outcome?.state === 'completed' ? { reason: outcome.reason } : {}),
          })
          if (state === 'lost' && running.thread.role === 'task' && running.thread.helper === undefined)
            yield* blockGoalAfterDisconnect(running.thread.threadId, running.sessionId)
          if (!closing) owed = yield* followUps.owe(running.thread.projectId, endOf(running, state))
        }),
      )
      recorded = true
      // An idle disconnect lost no work. Only an interrupted turn needs a warning and a way out.
      if (state === 'lost' && interrupted)
        yield* addItem({ projectId: running.thread.projectId, threadId: running.thread.threadId, sessionId: running.sessionId }, 'notice', {
          source: 'runtime',
          severity: 'error',
          failure: 'agent_exited',
          // Where Althar knows why, as when its worker came back without it, it says so.
          title:
            Option.isSome(exit) && exit.value.reason !== undefined
              ? `${running.entry.definition.name} stopped: ${exit.value.reason}`
              : `${running.entry.definition.name} stopped on its own.`,
          description: {
            task: 'Start the lead again to carry on.',
            coordinator: 'Say something to start it again.',
            reviewer: 'The review waits until the task resumes.',
          }[running.thread.role],
        })
      yield* (state === 'lost' && interrupted ? Effect.logWarning : Effect.logInfo)('Agent stopped').pipe(
        Effect.annotateLogs({
          agent: running.entry.definition.id,
          session: running.sessionId,
          thread: running.thread.threadId,
          state,
          ...(Option.isSome(exit) ? { exitCode: exit.value.code ?? 'none', signal: exit.value.signal ?? 'none' } : {}),
        }),
      )
      // One that went on its own is reported (ADR-047), by its agent and how its process ended: never what it wrote.
      if (state === 'lost' && interrupted)
        yield* failures.report(Cause.die(agentLost(running.entry.definition.id, exit)), 'agent', running.entry.definition.id)
    }).pipe(
      Effect.ensuring(
        Effect.suspend(() => {
          const owing = owed
          owed = undefined
          const given =
            owing !== undefined && recorded
              ? followUps.release(owing)
              : Effect.andThen(
                  owing === undefined ? Effect.void : followUps.drop(owing),
                  ended === undefined || closing ? Effect.void : followUps.unowed(endOf(running, ended)),
                )
          return Effect.andThen(
            Effect.andThen(
              Scope.close(running.scope, Exit.void),
              ended === undefined
                ? given
                : Effect.andThen(
                    // Given as Live says it, in one step: nothing interrupts what ensures it.
                    Effect.andThen(given, live.publish(endOf(running, ended))),
                    // Its task is between agents a moment (`betweenAgents`), under way: once that is over, its card is read again.
                    running.thread.role === 'coordinator'
                      ? Effect.void
                      : Effect.forkIn(run(Effect.ignore(Effect.delay(touchCard(running.thread.taskId), betweenAgents))), sessionsScope),
                  ),
            ),
            Deferred.succeed(running.ended, undefined),
          )
        }),
      ),
    )
  }

  /** A session's end, as Live says it and what follows from it is given it. */
  const endOf = (running: Running, state: string): SessionEnd => ({
    _tag: 'SessionEnded',
    threadId: running.thread.threadId,
    sessionId: running.sessionId,
    state,
  })

  /**
   * Starts the agent and its session, in the mode that asks, and records
   * its process. The session stays `starting`: it takes over the thread
   * only when `activate` runs, so a failed start leaves the thread as it was.
   */
  const connectOnce = (
    thread: ThreadContext,
    sessionId: string,
    entry: AgentEntry,
    account: Account,
    model: string | undefined,
    effort: string | undefined,
    first: boolean,
    /**
     * Where it is asked again for a model its agent listed lately (`modelReturns`): the model's name as it was listed, which
     * the start keeps for the whole wait, whatever the agent's list says meanwhile; and at its last try, how long it was asked
     * again for, which a model still missing says.
     */
    again?: { readonly name: string; readonly last?: Duration.Duration },
    /** Done as its thread's stop calls the start off (`startCalls`): what it is waiting on then is let go, and it fails. */
    calledOff?: Deferred.Deferred<void>,
  ) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { definition } = entry
      // A review's lead only reads, as the coordinator and a reviewer do, and loads nothing of the repository's own settings,
      // hooks or plugins (the pull request's to write); offline, for a pull request from outside the project.
      const reads = onlyReads(thread)
      // Trusted fully, by the person's word or as the team's, it runs as the team's code does: no longer untrusted or offline.
      const untrusted = thread.role === 'task' && thread.review !== null && thread.trust !== 'full'
      const offline = thread.role === 'task' && thread.review?.outside === true && thread.trust !== 'full'
      const taskOn = thread.role === 'coordinator' ? null : yield* taskWorker(thread.taskId)
      // The worker as it is now, with what its own check found: whether its agents' sandbox starts there, and its tools.
      const placedOn = taskOn === null ? undefined : runtimeConfig.workers?.list(thread.projectId).find((one) => one.workerId === taskOn)
      // A task's reviewer reads its work where the work is, on its worker; where it can't there, on the workspace, saying why.
      const reviewsWorkspace =
        thread.role !== 'reviewer' || taskOn === null || thread.merged !== undefined
          ? undefined
          : runtimeConfig.workers?.openReviewer === undefined
            ? 'This workspace can’t start a reviewer on a worker.'
            : thread.leads?.length !== 1
              ? 'A task of several repositories is reviewed on the workspace.'
              : workerRefusal(placedOn, taskOn, definition.id, model ?? null)
      const selectedWorker =
        thread.role === 'task' || (thread.role === 'reviewer' && thread.merged === undefined && reviewsWorkspace === undefined)
          ? taskOn
          : null
      if (taskOn !== null && reviewsWorkspace !== undefined)
        yield* addItem({ projectId: thread.projectId, threadId: thread.threadId, sessionId }, 'notice', {
          source: 'runtime',
          severity: 'info',
          title: `Reviewing on the workspace, not on ${placedOn === undefined ? workerNameOf(taskOn) : workerName(placedOn)}.`,
          description: reviewsWorkspace,
        })
      const startWithin = selectedWorker === null ? SESSION_START_TIMEOUT : workerStartWithin(thread)
      // Local providers use the account's home. An enrolled worker uses its own provider sign-in.
      if (selectedWorker === null) yield* accounts.prepare(account)
      // The session's own scope, from here, so whatever it is given goes with it.
      const scope = yield* Scope.fork(sessionsScope, 'sequential')
      // Selected skills load in every ordinary role, on agents whose registry says how, in the session's own folder.
      // Offline outside reviews omit executable plugins. Nothing goes in the repository, the account's home or
      // the person's own folders. A failure here costs the session its skills, not its start: the thread says so once it has
      // started, and what Althar didn't expect is reported, by the agent (ADR-047).
      // The person's skills turned off for this role or this project (ADR-097): left out of Althar's selection, and held
      // back in the agent itself where it loads them from its own folders, its plugins or the repository.
      const turnedOff = yield* heldSkillsFor(toolRoleOf(thread), thread.projectId).pipe(
        Effect.provideService(RuntimeConfig, runtimeConfig),
        Effect.provideService(SqlClient.SqlClient, sessionsSql),
      )
      const heldSkills = turnedOff.agent.length === 0 ? {} : { heldSkills: turnedOff.agent }
      const workerCanLoadSkills = thread.role !== 'coordinator' && definition.skills?.via.kind !== 'env'
      const setUp: { readonly skills: RunSkills | undefined; readonly failed?: string } =
        !offline && skillsConfig !== undefined && definition.skills !== null
          ? yield* runSkills(skillsConfig, definition, sessionId, foldersOf(thread), turnedOff.names).pipe(
              Effect.tap((run) => (run === undefined ? Effect.void : Scope.addFinalizer(scope, run.release.pipe(Effect.ignore)))),
              Effect.map((run) => ({ skills: run })),
              Effect.catchCause((cause) =>
                Cause.hasInterruptsOnly(cause)
                  ? Effect.interrupt
                  : Effect.gen(function* () {
                      yield* Effect.logWarning('Could not set up skills for the session', cause)
                      const refused = refusalOf(cause)
                      if (refused === undefined) yield* failures.report(cause, 'skills', definition.id)
                      return { skills: undefined, failed: refused?.message ?? "Althar couldn't lay them out. Its log has the details." }
                    }),
              ),
            )
          : { skills: undefined }
      const { skills } = setUp
      // Whose work it is, in its environment, so all it starts is counted as that work's however it runs (read/usage/machineLoad.ts).
      const work = workOf({
        kind: thread.role === 'coordinator' ? 'coordinator' : 'task',
        projectId: thread.projectId,
        taskId: thread.role === 'coordinator' ? null : thread.taskId,
      })
      // A lead's git runs Althar's guard, which stops at git itself what can't be undone from the task (policy/rules/pushGuard.ts, ADR-071).
      const guarded =
        selectedWorker === null && thread.role === 'task' && !reads && guardHolds
          ? yield* guardEnv({
              sessionId,
              taskBranch: thread.branch,
              defaultBranches: [thread.defaultBranch, ...thread.repositories.map((repository) => repository.defaultBranch)],
              // The branches its work goes into too (ADR-093): a task never pushes straight onto those either.
              towards: thread.repositories.flatMap((repository) => (repository.toward === null ? [] : [repository.toward])),
              // Only the task's own repositories: a scratch one in its temp folder is the lead's to do with as it likes.
              repositories: [thread.cwd, ...thread.repositories.map((repository) => repository.worktree)],
              count: SIGNED_OUT_GIT_CONFIG,
            })
          : {}
      const web = !offline ? ((yield* policies.current(thread.projectId)).rules.leadsReachWeb ?? true) : false
      // A lead in a repository whose agent settings the person hasn't trusted, or whose branch changed them since, starts
      // without them where its agent can; its task says so once, quietly (DEV-280). Its agent reads them up from where it
      // starts, a folder in the repository where the project is of one, so the repository is the one that holds it, read
      // from its root down to there. Among several, it starts in the folder that holds them, where none of theirs load.
      // On a worker, the checkout it is sent is this worktree, so this one is read; what holds them back there is its
      // session's settings alone, and an agent that holds them back only through its environment doesn't start there.
      // Where it joins a folder open there already, nothing is sent, and what that folder has isn't read: none load (below).
      const startsIn = cwdOf(thread)
      const startingIn =
        thread.role === 'task'
          ? thread.repositories.find((repository) => repository.worktree === startsIn || startsIn.startsWith(repository.worktree + sep))
          : undefined
      const starting =
        startingIn?.bindingId === undefined
          ? undefined
          : {
              bindingId: startingIn.bindingId,
              name: startingIn.name,
              root: startingIn.worktree,
              within: relative(startingIn.worktree, startsIn),
            }
      const settingsHold: SettingsHold =
        thread.role === 'task' && !reads && thread.review === null && starting !== undefined
          ? yield* settingsHoldFor(definition, thread.projectId, starting, selectedWorker !== null).pipe(
              Effect.provideService(SqlClient.SqlClient, sessionsSql),
              Effect.catchCause((cause) =>
                Effect.as(Effect.logWarning('Could not read the repository’s agent settings', cause), {
                  // Unread, nothing of them is known to be trusted: it starts without them, as for one never seen.
                  ...withoutSettings(definition, starting, selectedWorker !== null),
                  offer: undefined,
                }),
              ),
            )
          : { options: {}, offer: undefined }
      const transportOptions: SessionOptions = {
        web,
        ...(definition.native !== undefined
          ? {
              nativeProcesses: {
                starting: (command: string) =>
                  Effect.runPromise(
                    run(
                      Effect.gen(function* () {
                        const id = yield* newId(Ids.process)
                        yield* sql`INSERT INTO processes ${sql.insert({
                          id,
                          projectId: thread.projectId,
                          deviceId: instance.deviceId,
                          runtimeInstanceId: instance.id,
                          providerSessionId: sessionId,
                          purpose: 'other',
                          executable: command,
                          argsRedacted: '[]',
                          controllerGeneration: 1,
                          state: 'launching',
                          launchedAt: yield* timestamp,
                        })}`
                        return id
                      }),
                    ),
                  ),
                started: (
                  id: string,
                  process: { readonly pid: number; readonly osStartedAt?: string; readonly environmentDigest: string },
                ) =>
                  Effect.runPromise(
                    run(
                      change('processes', id, {
                        pid: process.pid,
                        processGroupId: process.pid,
                        osStartedAt: process.osStartedAt ?? null,
                        environmentDigest: process.environmentDigest,
                        state: 'running',
                      }).pipe(Effect.asVoid),
                    ),
                  ),
                stopped: (id: string, report?: { readonly signal: string; readonly survivors: boolean }) =>
                  Effect.runPromise(
                    run(
                      Effect.gen(function* () {
                        yield* change('processes', id, {
                          state:
                            report === undefined
                              ? 'unknown'
                              : report.survivors
                                ? 'running'
                                : report.signal === 'none'
                                  ? 'exited'
                                  : 'killed',
                          endedAt: report?.survivors ? null : yield* timestamp,
                          signal: report?.signal ?? null,
                        })
                      }),
                    ),
                  ),
              },
            }
          : {}),
        ...(untrusted ? { untrusted } : {}),
        ...(untrusted && offline ? { offline } : {}),
        ...settingsHold.options,
        ...(skills === undefined ? {} : { skills: skills.folder }),
        ...heldSkills,
      }
      // A task's own folder names its Compose stack, as its setup, its runs and its teardown have it, a review's that runs the
      // pull request's code too; the person's checkout, Local, keeps Compose's own name.
      const stack =
        selectedWorker === null && thread.role === 'task'
          ? thread.repositories.find((repository) => repository.local === 0)?.worktree
          : undefined
      const transport = entry.transport(
        cwdOf(thread),
        {
          ...accounts.env(account),
          [WORK]: work,
          ...(stack === undefined ? {} : composeEnvOf(dirname(stack))),
          ...guarded,
          ALTHAR_WORKER: sessionId,
        },
        transportOptions,
      )
      const processId = selectedWorker === null && transport._tag === 'Process' ? yield* newId(Ids.process) : undefined
      if (transport._tag === 'Process' && processId !== undefined) {
        // Recorded before it is spawned, so a crash in between leaves a trace to reconcile.
        yield* sql`INSERT INTO processes ${sql.insert({
          id: processId,
          projectId: thread.projectId,
          deviceId: instance.deviceId,
          runtimeInstanceId: instance.id,
          providerSessionId: sessionId,
          purpose: 'agent',
          executable: transport.spec.command,
          argsRedacted: JSON.stringify(transport.spec.args),
          controllerGeneration: 1,
          state: 'launching',
          launchedAt: yield* timestamp,
        })}`
      }
      // Read again once the agent is spawned, before it asks anything: the rules then know its temp folder.
      let requestContext: RequestContext = {
        projectId: thread.projectId,
        threadId: thread.threadId,
        taskId: thread.role === 'coordinator' ? null : thread.taskId,
        sessionId,
        meanings: definition.permissions,
        rules:
          thread.role === 'coordinator'
            ? {
                role: 'task',
                context: {
                  worktree: thread.folder.folder,
                  defaultBranch: thread.folder.repositories[0]?.base ?? 'main',
                  defaultBranches: thread.folder.repositories.map((repository) => repository.base),
                  readOnly: true,
                },
              }
            : thread.role === 'task' && !reads
              ? {
                  role: 'task',
                  context: {
                    ...ownPlacesOf(thread),
                    defaultBranch: thread.defaultBranch,
                    // A fork's task bound for the repository it came from has that repository's default too, by whatever name
                    // its clone has that remote: a worktree's base is always on a remote, where it could be fetched.
                    defaultBranches: thread.repositories.flatMap((repository) => [
                      repository.defaultBranch,
                      ...(repository.baseRef.startsWith('upstream/')
                        ? [repository.baseRef.slice('upstream/'.length)]
                        : repository.local !== 1 && !repository.baseRef.startsWith('origin/') && repository.baseRef.includes('/')
                          ? [repository.baseRef.slice(repository.baseRef.indexOf('/') + 1)]
                          : []),
                      ...(repository.toward === null ? [] : [repository.toward]),
                    ]),
                    taskBranch: thread.branch,
                    // Its git stops what can't be undone whatever runs it, so a Never of only that needn't read the rest (policy/rules/rules.ts).
                    ...(selectedWorker === null && guardHolds ? { guarded: true } : {}),
                    // On a worker, running as root there asks the person first.
                    ...(selectedWorker === null
                      ? {}
                      : { worker: placedOn === undefined ? workerNameOf(selectedWorker) : workerName(placedOn) }),
                  },
                }
              : {
                  role: 'reader',
                  web,
                  cwd: cwdOf(thread),
                  ...(offline ? { offline } : {}),
                },
      }
      // What a lead's sandbox lets through from the start, as the rules stand now; nothing for a role that only reads.
      const upFront =
        selectedWorker === null &&
        requestContext.rules.role === 'task' &&
        definition.upFront === true &&
        definition.sessionMeta !== undefined
          ? yield* permissions
              .upFront(thread.projectId, thread.role === 'coordinator' ? null : thread.taskId, requestContext.rules.context)
              .pipe(Effect.orElseSucceed(() => undefined))
          : undefined
      const sessionOptions: SessionOptions = {
        web,
        ...(untrusted
          ? { untrusted, ...(offline ? { offline } : {}) }
          : thread.role === 'coordinator'
            ? {
                contained: { folder: thread.folder.folder, reads: thread.folder.reads },
                ...(upFront === undefined ? {} : { sandbox: upFront }),
              }
            : upFront === undefined
              ? {}
              : { sandbox: upFront }),
        ...settingsHold.options,
        ...(skills === undefined ? {} : { skills: skills.folder }),
        ...heldSkills,
        // On a worker, its sandbox is the worker's to say; one that hasn't found it starts takes no work (below).
        ...(selectedWorker === null ? {} : { sandboxStarts: placedOn?.readiness?.sandbox.starts === true }),
      }
      // A sandbox probe describes the machine running it. A worker starts its own provider process.
      const waiting = selectedWorker === null ? definition.ready?.() : undefined
      if (waiting !== undefined) yield* Effect.promise(() => waiting)
      // Where the session's sandbox holds its shell commands, what it holds runs without being read (ADR-071).
      const hold = selectedWorker === null ? definition.holds?.(reads ? 'reader' : 'lead', sessionOptions) : undefined
      let held: RequestContext = hold === undefined ? requestContext : { ...requestContext, sandbox: hold }
      // Althar's tools for the session's role: the coordinator's plan tasks; a lead's and a reviewer's report their step.
      let remote: WorkerExecution | undefined
      /**
       * Where it joined a folder on a worker open there already, or a helper its lead's: how it starts without the
       * repository's settings as that folder has them, which the workspace can't check (`joinedWithout`).
       */
      let joinedHold: ReturnType<typeof joinedWithout>
      /** What the thread was last told kept the worker's work from coming back before a tool: said once until it does. */
      let unsynced: string | undefined
      const noticeServices = yield* Effect.context<Effect.Services<ReturnType<typeof addItem>>>()
      const tools = yield* toolServer.grant(
        {
          role: toolRoleOf(thread),
          projectId: thread.projectId,
          threadId: thread.threadId,
          sessionId,
          taskId: thread.role === 'coordinator' ? null : thread.taskId,
        },
        // A reviewer's copy is its own: nothing of the task's work comes back before its tools.
        selectedWorker === null || thread.role === 'reviewer'
          ? undefined
          : Effect.suspend(() =>
              remote === undefined
                ? Effect.fail(new ToolRefused({ message: 'The worker is disconnected.' }))
                : // Its work brought back before each tool, so the tool acts on it. Where it can't be, the tool still runs, on
                  // the workspace's copy as its last checkpoint left it, and the thread says why, once: a sync that fails never
                  // leaves the lead's tools refused.
                  remote.checkpoint.pipe(
                    Effect.tap(() =>
                      Effect.sync(() => {
                        unsynced = undefined
                      }),
                    ),
                    Effect.catch((error) =>
                      error.message === unsynced
                        ? Effect.void
                        : Effect.gen(function* () {
                            unsynced = error.message
                            yield* addItem({ projectId: thread.projectId, threadId: thread.threadId, sessionId }, 'notice', {
                              source: 'runtime',
                              severity: 'warning',
                              title: `The workspace’s copy of this task may be behind ${placedOn === undefined ? workerNameOf(selectedWorker) : workerName(placedOn)}.`,
                              description: `${error.message} Althar’s tools act on the workspace’s copy as its last checkpoint left it.`,
                            }).pipe(Effect.provideContext(noticeServices), Effect.ignore)
                          }),
                    ),
                  ),
            ),
      )
      // What the launch's environment holds: whether it drives the person's own copy rather than the one Althar brings.
      const launchEnv = transport._tag === 'Process' ? { ...inherited(transport.spec.inheritEnv), ...transport.spec.env } : {}
      const drivenBy = definition.cli?.drivenBy
      // The person's own: one Althar downloaded is kept under its agents' folder, and is Althar's to put right.
      const driven = drivenBy === undefined ? undefined : launchEnv[drivenBy]
      const keptRoot = runtimeConfig.agentsRoot
      const ownCopy = driven !== undefined && (keptRoot === undefined || !driven.startsWith(keptRoot))
      // The program Althar brings for it, there and of the version its adapter needs, before it is spawned (bundledPrograms.ts).
      // Asked as a launch now would be: one that names a copy downloaded since (its `drivenBy`, which `usingLocated` sets once
      // it is found) is the one its adapter drives, so a look again while it arrives sees it as soon as it is there.
      const drivenNow = (): Readonly<Record<string, string>> => {
        if (drivenBy === undefined) return {}
        const named = definition.launch(adapterNode()).env?.[drivenBy]
        return named === undefined ? {} : { [drivenBy]: named }
      }
      const check =
        selectedWorker === null && definition.program !== undefined
          ? () => definition.program?.({ ...drivenNow(), ...launchEnv })
          : undefined
      const program = check?.()
      const started = yield* Effect.exit(
        Effect.gen(function* () {
          if (program !== undefined) return yield* new AgentStartFailed({ command: definition.name, reason: program })
          if (untrusted && definition.untrustedRepositories === false)
            return yield* new AgentRequestFailed({
              method: 'session/new',
              failure: 'invalid_request',
              message:
                'This custom agent has not been configured to ignore untrusted repository hooks and settings. Choose another agent for this review.',
            })
          // Its agent can't start here without its repository's settings the person hasn't trusted: it doesn't start.
          if (settingsHold.refused !== undefined)
            return yield* new AgentStartFailed({ command: definition.name, reason: settingsHold.refused })
          let agentCwd = cwdOf(thread)
          let workspaceWorktree: string | undefined
          if (selectedWorker !== null) {
            const refuse = (reason: string) => new AgentStartFailed({ command: definition.name, reason })
            const workerShown = placedOn === undefined ? workerNameOf(selectedWorker) : workerName(placedOn)
            const platform = runtimeConfig.workers
            if (
              platform === undefined ||
              thread.role === 'coordinator' ||
              (thread.role === 'task' && thread.review !== null) ||
              (transport._tag === 'InProcess' && definition.source !== 'bundled')
            )
              return yield* refuse('This agent or task can’t run on a worker.')
            const leads = thread.role === 'reviewer' ? (thread.leads ?? []) : thread.repositories
            if (leads.length === 0 || leads.some((repository) => repository.local === 1))
              return yield* refuse('A worker needs the task in a worktree of its own, not Local.')
            // It takes work only where its own check found its agents' sandbox starts, and this agent started there once;
            // a worker that hasn't said, or found otherwise, takes none, and says why, before anything opens there.
            // The worker that receives the run is checked again as it does (agentRuns.ts, `requireReady`), in case it was
            // replaced meanwhile.
            const refusal = workerRefusal(placedOn, selectedWorker, definition.id, model ?? null)
            if (refusal !== undefined) return yield* refuse(refusal)
            const assets =
              !workerCanLoadSkills || skills === undefined || skills.given.length === 0
                ? []
                : yield* Effect.tryPromise({
                    try: () => workerSkillFiles(skills.folder),
                    catch: () => refuse('Althar couldn’t read the skills chosen for it.'),
                  })
            const [lead] = leads
            const [copy] = thread.repositories
            if (thread.role === 'reviewer') {
              if (platform.openReviewer === undefined || lead === undefined || copy === undefined)
                return yield* refuse('This workspace can’t start a reviewer on a worker.')
              // Beside the task's folder there, opened as its lead's start opens it, in a copy of what this round reads.
              const opening = yield* workerOpeningOf({
                setups,
                taskId: thread.taskId,
                worktree: lead.worktree,
                repositories: leads,
                readiness: placedOn?.readiness,
                worker: placedOn === undefined ? workerNameOf(selectedWorker) : workerName(placedOn),
              }).pipe(Effect.provideService(SqlClient.SqlClient, sql), Effect.mapError(refuse))
              const directory = relative(copy.worktree, agentCwd).split(sep).join('/')
              remote = yield* platform
                .openReviewer({
                  workerId: selectedWorker,
                  projectId: thread.projectId,
                  folderId: opening.folderId,
                  providerId: definition.id,
                  worktree: lead.worktree,
                  toolPort: toolServer.port,
                  copy: copy.worktree,
                  directory,
                  ...(opening.setup === undefined ? {} : { setup: opening.setup }),
                  ...(opening.teardown === undefined ? {} : { teardown: opening.teardown }),
                  ...(opening.repositories === undefined ? {} : { repositories: opening.repositories }),
                  ...(assets.length === 0 ? {} : { skills: assets }),
                  setupBegins: opening.begins,
                })
                .pipe(Effect.onError(() => opening.unfinished))
              if (remote.joined !== true) yield* opening.record(remote)
              workspaceWorktree = copy.worktree
              agentCwd = posix.join(remote.path, directory)
            } else if (thread.helper !== undefined) {
              if (platform.openHelper === undefined) return yield* refuse('This workspace can’t start helpers on a worker.')
              const directory = relative(thread.worktree, agentCwd).split(sep).join('/')
              remote = yield* platform.openHelper({
                workerId: selectedWorker,
                projectId: thread.projectId,
                providerId: definition.id,
                worktree: thread.helper.copyOf ?? thread.worktree,
                ...(thread.helper.copyOf === undefined ? {} : { copy: thread.worktree }),
                toolPort: toolServer.port,
                directory,
                ...(assets.length === 0 ? {} : { skills: assets }),
              })
              workspaceWorktree = thread.worktree
              agentCwd = posix.join(remote.path, directory)
              // In its lead's folder there, as it is now, rather than a copy of the home's.
              if (thread.helper.copyOf === undefined && starting !== undefined)
                joinedHold = joinedWithout(definition, starting, workerShown)
            } else {
              const opening = yield* workerOpeningOf({
                setups,
                taskId: thread.taskId,
                worktree: thread.worktree,
                repositories: thread.repositories,
                readiness: placedOn?.readiness,
                worker: placedOn === undefined ? workerNameOf(selectedWorker) : workerName(placedOn),
              }).pipe(Effect.provideService(SqlClient.SqlClient, sql), Effect.mapError(refuse))
              const { root } = opening
              remote = yield* platform
                .open({
                  workerId: selectedWorker,
                  projectId: thread.projectId,
                  folderId: opening.folderId,
                  providerId: definition.id,
                  worktree: thread.worktree,
                  toolPort: toolServer.port,
                  ...(opening.setup === undefined ? {} : { setup: opening.setup }),
                  ...(opening.teardown === undefined ? {} : { teardown: opening.teardown }),
                  ...(opening.repositories === undefined ? {} : { repositories: opening.repositories }),
                  ...(assets.length === 0 ? {} : { skills: assets }),
                  // Sent and set up there, its thread and card say so as it goes: an install there can take minutes.
                  setupBegins: opening.begins,
                })
                .pipe(Effect.onError(() => opening.unfinished))
              // Joined a folder open there already, as beside a command the person ran: its setup ran as that opened.
              if (remote.joined !== true) yield* opening.record(remote)
              // Nothing of the workspace's copy went there as it joined: what that folder's settings are, it can't check.
              else if (starting !== undefined) joinedHold = joinedWithout(definition, starting, workerShown)
              workspaceWorktree = root
              agentCwd = posix.join(remote.path, ...relative(root, agentCwd).split(sep))
            }
          }
          if (joinedHold?.refused !== undefined)
            return yield* new AgentStartFailed({ command: definition.name, reason: joinedHold.refused })
          const activeWorker = remote
          const localRoot = workspaceWorktree
          const connection = yield* connect({
            transport: activeWorker?.transport ?? transport,
            ...(activeWorker === undefined ? {} : { checkpoint: activeWorker.checkpoint }),
            onPermission: (request) =>
              permissions.decide(
                held,
                activeWorker === undefined || localRoot === undefined
                  ? request
                  : {
                      ...request,
                      paths: request.paths.map((path) =>
                        path === activeWorker.path || path.startsWith(activeWorker.path + '/')
                          ? join(localRoot, ...path.slice(activeWorker.path.length).split('/').filter(Boolean))
                          : path,
                      ),
                    },
              ),
            permissions: definition.permissions,
            ...(definition.failsInText === undefined ? {} : { failsInText: definition.failsInText }),
            // The lead and the coordinator may ask the person; a reviewer is given no way to, and decides for itself.
            ...(thread.role === 'reviewer'
              ? {}
              : {
                  onQuestion: (question: Question) =>
                    questions.ask(
                      { projectId: thread.projectId, threadId: thread.threadId, taskId: requestContext.taskId, sessionId },
                      question,
                    ),
                }),
          })
          // The person's own servers ticked for this role, whichever of their agents' settings they were found in (ADR-097).
          // A repository's own `.mcp.json` is given only where the repository is the person's: an outside author's never loads its MCP config.
          const configured = yield* serversFor(
            toolRoleOf(thread),
            thread.projectId,
            connection.info.mcp.http,
            !(thread.role === 'task' && thread.review?.outside === true && thread.trust !== 'full'),
          ).pipe(Effect.provideService(RuntimeConfig, runtimeConfig), Effect.provideService(SqlClient.SqlClient, sessionsSql))
          const unavailableMcp: LeftOut[] = []
          // Where the worker has the programs they start, as its check last said; read once, as the session starts.
          const programs = selectedWorker === null ? undefined : runtimeConfig.workers?.serverPrograms?.(selectedWorker)
          const persons =
            activeWorker === undefined
              ? configured
              : (yield* Effect.forEach(configured, (server) =>
                  Effect.gen(function* () {
                    if (server.type === 'stdio') {
                      const given = workerStdioMcp(server, activeWorker.localMcp, programs)
                      if ('server' in given) return [given.server]
                      unavailableMcp.push(given.left)
                      return []
                    }
                    const mounted = yield* toolServer.mountWorkerServer(server, activeWorker.toolPort)
                    if (mounted === null) {
                      unavailableMcp.push({ name: server.name, why: 'unreachable' })
                      return []
                    }
                    yield* Scope.addFinalizer(scope, mounted.revoke)
                    return [mounted.server]
                  }),
                )).flat()
          const localTools = tools.server
          if (activeWorker !== undefined && localTools.type !== 'http')
            return yield* new AgentStartFailed({
              command: definition.name,
              reason: 'The workspace couldn’t give the worker Althar’s tools.',
            })
          const mcp =
            activeWorker === undefined || localTools.type !== 'http'
              ? localTools
              : { ...localTools, url: 'http://127.0.0.1:' + activeWorker.toolPort + '/mcp' }
          const effectiveSkills = activeWorker === undefined ? skills?.folder : activeWorker.skillsPath
          const { skills: _homeSkills, ...ownOptions } = sessionOptions
          const otherOptions: SessionOptions =
            ownOptions.withoutRepositorySettings === undefined && joinedHold?.options.withoutRepositorySettings !== undefined
              ? { ...ownOptions, withoutRepositorySettings: joinedHold.options.withoutRepositorySettings }
              : ownOptions
          // On a worker, the folders whose instructions it still reads are where the worker has them.
          const workerFolder = (folder: string) =>
            activeWorker === undefined || localRoot === undefined
              ? folder
              : posix.join(activeWorker.path, ...relative(localRoot, folder).split(sep).filter(Boolean))
          const effectiveSessionOptions = {
            ...otherOptions,
            ...(otherOptions.withoutRepositorySettings === undefined
              ? {}
              : { withoutRepositorySettings: { folders: otherOptions.withoutRepositorySettings.folders.map(workerFolder) } }),
            ...(effectiveSkills === undefined ? {} : { skills: effectiveSkills }),
          }
          const agent = yield* connection.newSession({
            cwd: agentCwd,
            // The coordinator, a reviewer and a review's lead only read: in the agent's read-only mode where that still lets it call
            // Althar's tools, offline where the agent lets Althar take its network away (the registry says what each is held to).
            mode: reads && thread.role !== 'coordinator' ? definition.modes.reader : definition.modes.ask,
            modeOptionId: definition.options.mode,
            // What would approve without asking stays off; and a role that only reads stays in its mode, whatever the agent does.
            ...heldFor(definition, reads && thread.role !== 'coordinator'),
            mcpServers: [mcp, ...persons],
            ...(definition.skills?.via.kind === 'directory' && effectiveSkills !== undefined
              ? { additionalDirectories: [effectiveSkills] }
              : {}),
            ...(definition.sessionMeta === undefined
              ? {}
              : { meta: definition.sessionMeta(reads ? 'reader' : 'lead', effectiveSessionOptions) }),
          })
          if (model !== undefined) yield* agent.setOption(definition.options.model, model)
          else
            yield* offSwitchedOff(
              definition,
              agent,
              limits.modelFor({ agentId: definition.id, projectId: thread.projectId }).pipe(Effect.orElseSucceed(() => null)),
            )
          // An effort the model doesn't offer is no reason not to start.
          yield* settleEffort(definition, agent, effort ?? null)
          return { connection, agent, unavailableMcp }
        }).pipe(
          Scope.provide(scope),
          Effect.timeoutOption(startWithin),
          Effect.flatMap((result) => {
            if (Option.isNone(result)) {
              return Effect.fail(new StartTimedOut({ agentId: definition.id, agentName: definition.name, after: startWithin }))
            }
            return Effect.succeed(result.value)
          }),
          // A stop as it starts: what it waits on, its worker's folder opening and setup too, is cut short, and it fails here.
          (starting) =>
            calledOff === undefined
              ? starting
              : Effect.raceFirst(starting, Effect.andThen(Deferred.await(calledOff), Effect.fail(new StartCalledOff()))),
        ),
      )
      if (Exit.isFailure(started)) {
        yield* Scope.close(scope, Exit.void)
        yield* tools.revoke
        // Called off by its thread's stop: it ends as a start that didn't happen, with nothing said as a failure.
        if (Option.getOrUndefined(Cause.findErrorOption(started.cause)) instanceof StartCalledOff) {
          yield* Effect.logInfo('A stop called off an agent’s start').pipe(
            Effect.annotateLogs({ agent: definition.id, session: sessionId, thread: thread.threadId }),
          )
          yield* sql.withTransaction(
            Effect.gen(function* () {
              if (processId !== undefined) yield* change('processes', processId, { state: 'unknown', endedAt: yield* timestamp })
              const revision = yield* moveSession(sessionId, 'failed', { endedAt: yield* timestamp })
              yield* sessionFact(thread, sessionId, revision, 'provider_session.failed', { reason: STOPPED_STARTING, stopped: true })
            }),
          )
          return yield* stoppedStart(definition.id)
        }
        // Its worker taken by another run between looking and asking: no failure to say. The start waits for it again (sessions.ts).
        const taken = Option.getOrUndefined(Cause.findErrorOption(started.cause))
        if (taken instanceof WorkerTaken) {
          yield* Effect.logInfo('The worker was taken before the agent could start there').pipe(
            Effect.annotateLogs({ agent: definition.id, session: sessionId, thread: thread.threadId, reason: taken.reason }),
          )
          yield* sql.withTransaction(
            Effect.gen(function* () {
              const revision = yield* moveSession(sessionId, 'failed', { endedAt: yield* timestamp })
              // Kept apart from a start that failed: what waits for it isn't unsent (read/queries/queries.ts).
              yield* sessionFact(thread, sessionId, revision, 'provider_session.failed', { reason: taken.reason, workerTaken: true })
            }),
          )
          return yield* taken
        }
        // The whole answer, its code and all its data (failures.ts' rawOf), is the log's and the record's; the person reads words.
        const answer = answerOf(started.cause)
        // An error's words may quote a command or a worker: no credential in them reaches the log or the record.
        const why = redact(Cause.pretty(started.cause))
        yield* Effect.logWarning(first ? 'Agent could not start' : 'Agent could not start again').pipe(
          Effect.annotateLogs({
            cause: why,
            agent: definition.id,
            session: sessionId,
            thread: thread.threadId,
            ...(selectedWorker === null ? {} : { worker: placedOn === undefined ? workerNameOf(selectedWorker) : workerName(placedOn) }),
            ...(answer === undefined ? {} : { answer }),
          }),
        )
        const reason = answer === undefined ? why : `${why}\nIt answered: ${answer}`
        // A folder gone from under it fails its start as a missing command would (ENOENT): said as the folder, never
        // that an agent that is there isn't installed.
        const folder = cwdOf(thread)
        const signInEnded = existsSync(folder) && (yield* signedOutRefusal(started.cause, entry.definition, account))
        // Its own program missing, or of another version, as while an install of Althar is still under way: looked for again a
        // while, before anything is said.
        if (first && program !== undefined && check !== undefined) return yield* new ProgramArriving({ check })
        // A model it listed lately and doesn't now, its sign-in not in question: its list may be short for a while, as Codex's
        // can be, so it is asked again a while before anything is said. One it never listed is said at once, as before.
        const missing =
          model !== undefined &&
          existsSync(folder) &&
          !signInEnded &&
          modelRefused(started.cause, entry.definition) &&
          (again !== undefined || (yield* listedLately(definition.id, model)))
        if (missing && again?.last === undefined) {
          if (processId !== undefined) yield* change('processes', processId, { state: 'unknown', endedAt: yield* timestamp })
          return yield* new ModelMissing()
        }
        // One that may pass starts again once, afresh, by itself: what Althar holds of the agent read again first.
        if (first && program === undefined && existsSync(folder) && !signInEnded && startsAgain(started.cause)) {
          if (processId !== undefined) yield* change('processes', processId, { state: 'unknown', endedAt: yield* timestamp })
          return yield* new StartAgain()
        }
        const gone = missing && again?.last !== undefined ? again : undefined
        if (gone !== undefined && model !== undefined) yield* modelGone(account.id, model)
        const summary = existsSync(folder)
          ? signInEnded
            ? signInEndedWords
            : gone?.last !== undefined
              ? modelGoneWords(gone.name, whileWords(gone.last))
              : // Whose copy to put right: Althar's, unless this launch drives the person's own (Codex's `CODEX_PATH`).
                summarize(started.cause, { bundled: definition.source === 'bundled' && !ownCopy })
          : folderGoneWords(folder)
        yield* sql.withTransaction(
          Effect.gen(function* () {
            if (processId !== undefined) yield* change('processes', processId, { state: 'unknown', endedAt: yield* timestamp })
            const revision = yield* moveSession(sessionId, 'failed', { endedAt: yield* timestamp })
            yield* sessionFact(thread, sessionId, revision, 'provider_session.failed', { reason })
          }),
        )
        // The thread says why nothing happened, as well as the call that asked.
        yield* addItem({ projectId: thread.projectId, threadId: thread.threadId, sessionId }, 'notice', {
          source: 'runtime',
          severity: 'error',
          title: `${definition.name} couldn't start.`,
          ...(summary === '' ? {} : { description: summary }),
          // What it was started on: what waits for it is unsent, and Try again starts it so again (read/queries/queries.ts, sessions.ts).
          startFailed: { agentId: definition.id, model: model ?? null, effort: effort ?? null },
        })
        return yield* new SessionFailed({
          agentId: definition.id,
          reason,
          summary,
          ...(gone !== undefined && model !== undefined ? { modelGone: model } : {}),
          // Refused its model, whether Althar knew it listed lately or not: handing on goes past it (sessions.ts).
          ...(model !== undefined && !signInEnded && modelRefused(started.cause, entry.definition) ? { modelRefused: model } : {}),
        })
      }
      const { connection, agent, unavailableMcp } = started.value
      yield* Effect.logInfo('Agent started').pipe(
        Effect.annotateLogs({
          agent: definition.id,
          session: sessionId,
          thread: thread.threadId,
          ...(connection.process === undefined ? {} : { pid: connection.process.pid }),
          adapter: `${connection.info.name} ${connection.info.version ?? ''}`.trim(),
        }),
      )
      if (processId !== undefined && connection.process !== undefined) {
        yield* change('processes', processId, {
          pid: connection.process.pid,
          processGroupId: connection.process.pid,
          osStartedAt: connection.process.osStartedAt ?? null,
          environmentDigest: connection.process.environmentDigest,
          state: 'running',
        })
      }
      // What went to the worker, and how much: only what's new to the history it keeps, or the history too.
      const sent = remote?.sent
      if (selectedWorker !== null && sent !== undefined) {
        yield* addItem({ projectId: thread.projectId, threadId: thread.threadId, sessionId }, 'notice', {
          source: 'runtime',
          severity: 'info',
          title: sentWords(sent, placedOn === undefined ? workerNameOf(selectedWorker) : workerName(placedOn)),
        })
      }
      // Servers the worker lacks are said as a quiet line, each with why, once: again only where the worker, the set or a why
      // changes.
      yield* sayMissingMcp(
        { projectId: thread.projectId, threadId: thread.threadId, sessionId },
        selectedWorker,
        selectedWorker === null ? '' : placedOn === undefined ? workerNameOf(selectedWorker) : workerName(placedOn),
        unavailableMcp,
      )
      const skillsUnable = selectedWorker !== null && !workerCanLoadSkills && (skills?.given.length ?? 0) > 0
      if (setUp.failed !== undefined || skillsUnable) {
        yield* addItem({ projectId: thread.projectId, threadId: thread.threadId, sessionId }, 'notice', {
          source: 'runtime',
          severity: 'warning',
          title: `${definition.name} started without its skills.`,
          // On a worker, an agent that takes its skills from an environment variable has none, whatever the worker's version.
          description:
            setUp.failed ?? 'It can’t load skills on a worker. To give it its skills, run it on the workspace, or choose another lead.',
        })
      }
      // Its repository's agent settings it started without, or loads untrusted, said once for what they are now, with Review.
      const settingsOffer = settingsHold.offer
      if (settingsOffer !== undefined && thread.role === 'task' && thread.helper === undefined) {
        const hashes = settingsOffer.files.map((file) => file.hash).join(',')
        // Read from the thread's notices themselves: a thread has few, and what a line says is no column to find them by.
        const notices = yield* sql<{ content: string }>`
          SELECT content FROM thread_items WHERE thread_id = ${thread.threadId} AND kind = 'notice'`
        const said = notices.some(({ content }) => contentOf('notice', content)?.settings?.said === hashes)
        if (!said)
          yield* addItem({ projectId: thread.projectId, threadId: thread.threadId, sessionId }, 'notice', {
            source: 'runtime',
            severity: 'info',
            role: 'aside',
            title: settingsLine(definition.name, settingsOffer),
            description: null,
            settings: { ...settingsOffer, said: hashes },
          })
      }
      // Started without its repository's settings it would have had, trusted, for joining its folder on a worker: said, once.
      if (
        joinedHold?.options.withoutRepositorySettings !== undefined &&
        settingsHold.options.withoutRepositorySettings === undefined &&
        settingsHold.found === true &&
        starting !== undefined &&
        thread.role === 'task' &&
        thread.helper === undefined
      ) {
        const title = joinedLine(
          definition.name,
          starting.name,
          placedOn === undefined ? workerNameOf(selectedWorker ?? '') : workerName(placedOn),
        )
        const notices = yield* sql<{ content: string }>`
          SELECT content FROM thread_items WHERE thread_id = ${thread.threadId} AND kind = 'notice'`
        if (!notices.some(({ content }) => contentOf('notice', content)?.title === title))
          yield* addItem({ projectId: thread.projectId, threadId: thread.threadId, sessionId }, 'notice', {
            source: 'runtime',
            severity: 'info',
            role: 'aside',
            title,
            description: null,
          })
      }
      // A skill this agent can't use is shown as a difference from the others, not hidden.
      if (skills !== undefined && skills.omitted.length > 0) {
        yield* addItem({ projectId: thread.projectId, threadId: thread.threadId, sessionId }, 'notice', {
          source: 'runtime',
          severity: 'info',
          title: `${definition.name} wasn't given ${skills.omitted.length === 1 ? 'a skill' : `${skills.omitted.length} skills`} it can't use.`,
          description: skills.omitted.map(({ id, missing }) => `${id} needs ${missing.join(', ')}`).join('; '),
        })
      }
      // Where its launch made it a temp folder of its own, the rules read `$TMPDIR` in its commands as that.
      const temp = connection.process?.temp
      if (temp !== undefined && held.rules.role === 'task')
        held = { ...held, rules: { ...held.rules, context: { ...held.rules.context, temp } } }
      // Where its agent records where its shell is, the rules read a relative path from there, not from where it started.
      if (definition.shellFolder !== undefined && held.rules.role === 'task')
        held = {
          ...held,
          shell: definition.shellFolder(
            accounts.env(account)[definition.home.variable] ?? definition.home.usual(process.env, homedir()),
            cwdOf(thread),
            agent.sessionId,
          ),
        }
      return {
        sessionId,
        entry,
        account,
        thread,
        connection,
        agent,
        scope,
        revokeTools: tools.revoke,
        requestContext: held,
        skills: skillsUnable ? undefined : skills,
        upFront,
      }
    })

  /**
   * Starts the agent and its session, as `connectOnce` does, and once more,
   * afresh, where its first start failed in a way that may pass: its adapter
   * stopped, or it failed for no reason Althar can act on. Before the second,
   * what Althar holds of the agent (its sign-in as last checked, the models it
   * offers) is forgotten, so both are read again, and the second start is a
   * new process of its adapter, with probes of its own. Nothing waits on the
   * person: a start that fails again says why, as any does.
   */
  const connectSession = (
    thread: ThreadContext,
    sessionId: string,
    entry: AgentEntry,
    account: Account,
    model: string | undefined,
    effort: string | undefined,
    /**
     * Whether its thread was stopped since its start was asked for: a wait for its model then ends, starting nothing more. Or
     * its start's call-off, where the start holds one for longer than its connection (`startCall`); else it has one of its own.
     */
    stopped: (() => boolean) | StartCall = () => false,
  ) =>
    typeof stopped !== 'function'
      ? connecting(thread, sessionId, entry, account, model, effort, stopped.stopped, stopped.calledOff)
      : Effect.flatMap(startCall(thread.threadId, stopped), ({ calledOff, done }) =>
          connecting(thread, sessionId, entry, account, model, effort, stopped, calledOff).pipe(Effect.ensuring(Effect.sync(done))),
        )

  /**
   * A start on a thread that its stop calls off from now, whatever it is waiting on (`callOffWaits`), until `done`: one stopped
   * already, at once. One that holds the thread's lock for it (`holds`) is under way for the stop too (`underWay`).
   */
  const startCall = (threadId: string, stopped: () => boolean, holds = false) =>
    Effect.gen(function* () {
      const calledOff = yield* Deferred.make<void>()
      const calls = startCalls.get(threadId) ?? new Set()
      calls.add(calledOff)
      startCalls.set(threadId, calls)
      if (holds) holding.add(threadId)
      if (stopped()) yield* Deferred.succeed(calledOff, undefined)
      const done = () => {
        calls.delete(calledOff)
        if (calls.size === 0 && startCalls.get(threadId) === calls) startCalls.delete(threadId)
        if (holds) holding.delete(threadId)
      }
      return { calledOff, stopped, done } satisfies StartCall
    })
  /** What a start waits on, as its brief, cut short as its stop calls it off (`startCall`): it fails as stopped before it started. */
  const unlessCalledOff =
    (call: StartCall, agentId: string) =>
    <A, E, R>(effect: Effect.Effect<A, E, R>) =>
      Effect.raceFirst(effect, Effect.andThen(Deferred.await(call.calledOff), stoppedStart(agentId)))
  /** Whether a start holds the thread's lock now (`startCall`): it stops what it starts itself, should its stop come. */
  const underWay = (threadId: string) => holding.has(threadId)

  /** A start, its retries included, which its thread's stop calls off as it goes (`calledOff`). */
  const connecting = (
    thread: ThreadContext,
    sessionId: string,
    entry: AgentEntry,
    account: Account,
    model: string | undefined,
    effort: string | undefined,
    stopped: () => boolean,
    calledOff: Deferred.Deferred<void>,
  ) =>
    connectOnce(thread, sessionId, entry, account, model, effort, true, undefined, calledOff).pipe(
      Effect.catchTag('ProgramArriving', ({ check }) =>
        Effect.gen(function* () {
          // Its first use: its own program, where Althar downloads it, brought now, before it starts. One already on its
          // way (another session's start, Settings' Download) is waited for below.
          if (install !== undefined && entry.definition.cli?.download !== undefined) {
            yield* Effect.logInfo('Downloading the agent’s own program, at its first use').pipe(
              Effect.annotateLogs({ agent: entry.definition.id, session: sessionId }),
            )
            // A stop doesn't wait for the download: what it fetched so far is cleared away, and the try below is called off.
            const brought = yield* Effect.exit(
              Effect.raceFirst(install(entry.definition), Effect.andThen(Deferred.await(calledOff), Effect.succeed(false))),
            )
            if (brought._tag === 'Failure')
              yield* Effect.logWarning('The agent’s own program couldn’t be downloaded', brought.cause).pipe(
                Effect.annotateLogs({ agent: entry.definition.id, session: sessionId }),
              )
            else if (brought.value) {
              // Brought: started again at once, a launch of its own, which names the copy just kept.
              yield* refreshAgent(entry.definition.id)
              return yield* connectOnce(thread, sessionId, entry, account, model, effort, false, undefined, calledOff).pipe(
                Effect.catchTags({ StartAgain: (again) => Effect.die(again), ProgramArriving: (again) => Effect.die(again) }),
              )
            }
          }
          const { every, within } = runtimeConfig.programWait ?? PROGRAM_WAIT
          yield* Effect.logInfo('Waiting for the agent’s own program, which isn’t there yet').pipe(
            Effect.annotateLogs({ agent: entry.definition.id, session: sessionId, problem: redact(check() ?? '') }),
          )
          // Looked for again every so often, for a bounded while; then started either way, and said as it stands.
          const tries = Math.max(1, Math.ceil(Duration.toMillis(within) / Math.max(1, Duration.toMillis(every))))
          for (let tried = 0; tried < tries && check() !== undefined && !(yield* Deferred.isDone(calledOff)); tried++)
            yield* Effect.raceFirst(Effect.sleep(every), Deferred.await(calledOff))
          return yield* connectOnce(thread, sessionId, entry, account, model, effort, false, undefined, calledOff).pipe(
            Effect.catchTags({ StartAgain: (again) => Effect.die(again), ProgramArriving: (again) => Effect.die(again) }),
          )
        }),
      ),
      Effect.catchTag('StartAgain', () =>
        Effect.gen(function* () {
          yield* Effect.logInfo('Starting the agent again, afresh').pipe(
            Effect.annotateLogs({ agent: entry.definition.id, session: sessionId, thread: thread.threadId }),
          )
          yield* refreshAgent(entry.definition.id)
          return yield* connectOnce(thread, sessionId, entry, account, model, effort, false, undefined, calledOff).pipe(
            Effect.catchTags({ StartAgain: (again) => Effect.die(again), ProgramArriving: (again) => Effect.die(again) }),
          )
        }),
      ),
      Effect.catchTag('ModelMissing', () => modelReturns(thread, sessionId, entry, account, model, effort, stopped, calledOff)),
    )

  /**
   * A start whose agent doesn't list its model just now, where it listed it lately: an agent's list can come back short for
   * a while, so it is asked again, a new process of it each time, what Althar holds of the agent read again first, every so
   * often for a bounded while (`MODEL_WAIT`). The thread says so once, as the start takes longer than a start does. Its last
   * try that still finds the model missing fails as `modelGone`, which hands the work to the same model on another agent
   * (sessions.ts), or else says what happened.
   */
  const modelReturns = (
    thread: ThreadContext,
    sessionId: string,
    entry: AgentEntry,
    account: Account,
    model: string | undefined,
    effort: string | undefined,
    stopped: () => boolean,
    /** Its start's call-off (`startCalls`): a try under way is cut short by it as a first start is. */
    startCalledOff?: Deferred.Deferred<void>,
  ) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { every, within } = runtimeConfig.modelWait ?? MODEL_WAIT
      // Its name as listed now, while what Althar holds of the agent still has it: the agent's next list may not.
      const named = yield* limits.named(entry.definition.id, model ?? null)
      const name = named.model ?? model ?? 'its model'
      yield* Effect.logInfo('The agent doesn’t list its model just now; asking it again').pipe(
        Effect.annotateLogs({ agent: entry.definition.id, session: sessionId, thread: thread.threadId, model: model ?? '' }),
      )
      yield* addItem({ projectId: thread.projectId, threadId: thread.threadId, sessionId }, 'notice', {
        source: 'runtime',
        severity: 'info',
        title: modelMissingWords(named.agent, name, whileWords(within)),
      })
      // A stop calls the wait off at once, without the thread's lock its start holds (`callOffWaits`).
      const calledOff = yield* Deferred.make<void>()
      const waits = modelWaits.get(thread.threadId) ?? new Set()
      waits.add(calledOff)
      modelWaits.set(thread.threadId, waits)
      const tries = Math.max(1, Math.ceil(Duration.toMillis(within) / Math.max(1, Duration.toMillis(every))))
      // Its last try says how long it was asked again for, and can't find it missing again: it fails, as any start does.
      const once = (last: boolean) =>
        connectOnce(thread, sessionId, entry, account, model, effort, false, last ? { name, last: within } : { name }, startCalledOff).pipe(
          Effect.map(Option.some),
          Effect.catchTags({
            StartAgain: (one) => Effect.die(one),
            ProgramArriving: (one) => Effect.die(one),
            ModelMissing: (one) => (last ? Effect.die(one) : Effect.succeed(Option.none())),
          }),
        )
      // Stopped as it waited: no agent starts again, here or elsewhere, and its session ends as one that didn't start.
      const stoppedWords = 'Stopped while it waited for its agent to list its model again.'
      const halt = Effect.gen(function* () {
        yield* sql.withTransaction(
          Effect.gen(function* () {
            const [row] = yield* sql<{ state: string }>`SELECT state FROM provider_sessions WHERE id = ${sessionId}`
            if (row?.state !== 'starting') return
            const revision = yield* moveSession(sessionId, 'failed', { endedAt: yield* timestamp })
            yield* sessionFact(thread, sessionId, revision, 'provider_session.failed', { reason: stoppedWords, stopped: true })
          }),
        )
        return yield* stoppedStart(entry.definition.id, stoppedWords)
      })
      // Called off by a stop at any point: one counted before the wait was registered is read from `stopped`, one after wakes it.
      const off = Effect.map(Deferred.isDone(calledOff), (done) => done || stopped())
      return yield* Effect.gen(function* () {
        for (let tried = 1; ; tried++) {
          if (yield* off) return yield* halt
          yield* refreshAgent(entry.definition.id)
          yield* Effect.raceFirst(Effect.sleep(every), Deferred.await(calledOff))
          if (yield* off) return yield* halt
          // Cut short by a stop, the try says the wait was stopped, as one stopped between tries does.
          const started = yield* once(tried >= tries).pipe(
            Effect.catchTag('SessionFailed', (failed) => Effect.flatMap(off, (stopped) => (stopped ? halt : Effect.fail(failed)))),
          )
          if (Option.isNone(started)) continue
          // Stopped while that try started: it never takes the thread.
          if (yield* off) {
            yield* discard(started.value, Cause.fail(stoppedWords))
            return yield* halt
          }
          return started.value
        }
      }).pipe(
        Effect.ensuring(
          Effect.sync(() => {
            waits.delete(calledOff)
            if (waits.size === 0 && modelWaits.get(thread.threadId) === waits) modelWaits.delete(thread.threadId)
          }),
        ),
      )
    })

  /** Calls off every start under way on the thread, one waiting for its agent to list its model again too; whether there was one. */
  const callOffWaits = (threadId: string) =>
    Effect.gen(function* () {
      const waits = [...(modelWaits.get(threadId) ?? []), ...(startCalls.get(threadId) ?? [])]
      for (const one of waits) yield* Deferred.succeed(one, undefined)
      return waits.length > 0
    })

  // What a start gives, its retries' included: read from one try, as a wait for its model lets go of a try it was stopped during.
  type Connected = Effect.Success<ReturnType<typeof connectOnce>>

  /**
   * Lets go of a session that started but never took over its thread, as
   * when its brief couldn't be written: its process stops, its tools are
   * taken back, and it is recorded as ended, so it holds no place.
   */
  const discard = (connected: Connected, cause: Cause.Cause<unknown>) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { sessionId, thread, connection, entry } = connected
      yield* Scope.close(connected.scope, Exit.void)
      yield* connected.revokeTools
      const stop = connection.process === undefined ? undefined : yield* connection.process.stopped
      yield* Effect.logWarning('Agent started but could not take over its thread', cause).pipe(
        Effect.annotateLogs({ agent: entry.definition.id, session: sessionId, thread: thread.threadId }),
      )
      yield* sql.withTransaction(
        Effect.gen(function* () {
          const at = yield* timestamp
          const [process] = yield* sql<{
            id: string
          }>`SELECT id FROM processes WHERE provider_session_id = ${sessionId} ORDER BY launched_at DESC LIMIT 1`
          if (process !== undefined)
            yield* change('processes', process.id, {
              state: stop !== undefined && stop.signal !== 'none' ? 'killed' : 'exited',
              endedAt: at,
            })
          const [session] = yield* sql<{ state: string }>`SELECT state FROM provider_sessions WHERE id = ${sessionId}`
          // Recorded as active already, it went; still starting, it failed.
          const state = session?.state === 'starting' ? 'failed' : session?.state === 'active' ? 'lost' : undefined
          if (state === undefined) return
          const revision = yield* moveSession(sessionId, state, { endedAt: at })
          yield* sessionFact(thread, sessionId, revision, `provider_session.${state}`, { reason: Cause.pretty(cause) })
        }),
      )
    }).pipe(Effect.catchCause((left) => Effect.logWarning('Could not let go of a session that never took over', left)))

  /** Runs what comes between a session starting and its taking over the thread; should it fail, the session is let go. */
  const beforeTakingOver =
    (connected: Connected) =>
    <A, E, R>(effect: Effect.Effect<A, E, R>) =>
      Effect.onError(effect, (cause) => discard(connected, cause))

  /** The session takes over the thread: it is recorded as active, and delivers the brief and any waiting input. */
  /**
   * `adopt` is told of the session as it takes the thread, before anything else can reach it: a switch gives it the lead the
   * person picked while it started, so its first turn runs on that.
   */
  /**
   * `call` is its start's (`startCall`): stopped before it is recorded as active, it never takes the thread; after, it is
   * stopped here before its first turn is woken. Not stopped, its stop is no longer the start's from here, in the same step.
   */
  const activate = (
    connected: Connected,
    brief: Brief,
    blockedInputs?: ReadonlySet<string>,
    adopt?: (running: Running) => void,
    call?: StartCall,
  ) => {
    const calledOff = () => call?.stopped() === true
    // Once it is supervised, ending it is supervise's: before, a failure lets it go here.
    let supervised = false
    const stoppedFirst = stoppedStart(connected.entry.definition.id)
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { sessionId, entry, account, thread, connection, agent, scope, revokeTools, requestContext, skills, upFront } = connected
      // How long it took to start, from its row to now: what its first turn counts as starting or handing over.
      const [made] = yield* sql<{ startedAt: string }>`SELECT started_at FROM provider_sessions WHERE id = ${sessionId}`
      const opened = made === undefined ? 0 : Math.max(0, (yield* Clock.currentTimeMillis) - Date.parse(made.startedAt))
      const { definition } = entry
      const options = yield* agent.options
      // An aside's lead, briefed lightly; started with + and nothing said yet, its brief waits for the person's first words.
      const asideNow = thread.role === 'task' ? yield* dependencies.asideState(thread.taskId) : { aside: false, unsaid: false }
      yield* sql.withTransaction(
        Effect.gen(function* () {
          if (calledOff()) return yield* stoppedFirst
          const revision = yield* moveSession(sessionId, 'active', {
            externalSessionId: agent.sessionId,
            model: optionValue(options, definition.options.model),
            effort: optionValue(options, definition.options.effort),
            config: JSON.stringify({ mode: yield* agent.mode, agent: connection.info, options }),
          })
          yield* sessionFact(thread, sessionId, revision, 'provider_session.active', {
            externalSessionId: agent.sessionId,
            mode: yield* agent.mode,
            // The skills it was given, fixed for the session: each by id and the version's tree hash (ADR-008).
            ...(skills === undefined ? {} : { skills: skills.given }),
          })
        }),
      )
      const openedAt = yield* Clock.currentTimeMillis
      // A lead is told what its sandbox lets through from the start, and how a command runs outside it, and of the
      // skills it was given.
      // An aside is told what its sandbox lets through once it becomes work, with a lead's whole brief: a quick word needs none.
      const given = [
        ...(upFront === undefined || asideNow.aside ? [] : [upFrontSaid(upFront)]),
        ...(skills === undefined || skills.given.length === 0 ? [] : [skillsSaid(skills.given)]),
      ]
      const running: Running = {
        sessionId,
        entry,
        account,
        thread,
        agent,
        connection,
        scope,
        wake: yield* Queue.sliding<void>(1),
        delivering: yield* Semaphore.make(1),
        stopRequest: yield* Deferred.make<StopRequest>(),
        stopRecorded: yield* Deferred.make<void>(),
        ended: yield* Deferred.make<void>(),
        brief: { ...brief, given, text: brief.carriesOn !== undefined ? '' : [brief.text, ...given].join('\n\n') },
        revokeTools,
        requestContext,
        turnRunning: false,
        deliveryHeld: null,
        blockedInputs,
        promptSent: null,
        stopping: false,
        context: null,
        recording: undefined,
        stoppedBy: undefined,
        settleBetween: Effect.void,
        listeningBefore: yield* Deferred.make<ReadonlySet<number>>().pipe(
          Effect.tap((before) => Deferred.succeed(before, new Set<number>())),
        ),
        background: new Map(),
        callsOpen: new Set(),
        workedAt: null,
        wakeAt: null,
        handover: 'none',
        turnStartedAt: null,
        turnEndedAt: null,
        openedAt,
        idleTouchedAt: openedAt,
        nextLead: undefined,
        leadLock: Semaphore.makeUnsafe(1),
        settingLead: false,
        leadHeld: false,
        moved: false,
        before: { session: opened, starting: brief.starting ?? 'start', place: 0 },
        ...(asideNow.aside ? { aside: { sandbox: upFront === undefined ? null : upFrontSaid(upFront) } } : {}),
        ...(asideNow.unsaid ? { waitsForWords: true } : {}),
      }
      adopt?.(running)
      threads.set(thread.threadId, running)
      // Stop descendants before the agent exits and they are reparented, including detached commands that never reported an output file.
      yield* Scope.addFinalizer(
        scope,
        Effect.gen(function* () {
          const pid = running.connection.process?.pid
          if (pid !== undefined && process.platform !== 'win32') {
            const descendants = [...treeOf(yield* processes(), [pid])].filter((child) => child !== pid)
            return yield* stopTrees(running, [descendants])
          }
          const open = [...running.background.values()].filter((left) => left.ended === null)
          yield* stopTrees(running, yield* Effect.forEach(open, (left) => treeOfLeft(running, left), { concurrency: 'unbounded' }))
        }).pipe(Effect.timeout(LEFT_STOPS_WITHIN), Effect.ignore),
      )
      yield* Effect.forkIn(run(deliveries(running)), scope)
      // What the agent says between turns, such as leaving plan mode, goes to the thread too.
      const between = recorder({
        projectId: thread.projectId,
        threadId: thread.threadId,
        sessionId,
        trail: (running.contextTrail ??= {}),
        folders: foldersOf(thread),
        sandboxed: requestContext.sandbox !== undefined,
        ...(thread.role === 'task' ? { lead: definition.name, leadId: definition.id } : {}),
      })
      const heard = yield* betweenTurns(between, scope)
      running.settleBetween = heard.close
      // A turn that already started records itself; between turns, this one does.
      running.recording ??= between
      // An agent that doesn't say what it could see: read where it reads, out on the device as a Flatpak's workspace is the device's by path (ADR-027). A review's lead loads none of the repository's.
      if (thread.role === 'task' && thread.review === null && definition.skillFolders !== undefined) {
        const launched = definition.launch(adapterNode())
        yield* between
          .record({
            _tag: 'SkillsSeen',
            skills: skillsIn(
              definition.skillFolders({
                env: launched.onDevice === undefined ? process.env : {},
                homeDir: homedir(),
                cwd: thread.cwd,
                inSandbox: inFlatpakSandbox(launched),
              }),
            ),
          })
          .pipe(Effect.catchCause((cause) => Effect.logWarning('Could not record the skills an agent could see', cause)))
      }
      yield* Effect.forkIn(
        run(
          Stream.runForEach(agent.events, (event) =>
            Effect.suspend(() => {
              if (event._tag === 'AgentFailure' && event.connectionLost === true && !running.turnRunning) {
                running.stopping = true
                return Effect.asVoid(Deferred.succeed(running.stopRequest, { state: 'lost' }))
              }
              return Effect.gen(function* () {
                heardContext(running, event)
                yield* Effect.andThen(heardPlan(running, event), heard.record(event)).pipe(
                  Effect.catchCause((cause) => Effect.logWarning('Could not record an agent event', cause)),
                )
                yield* Effect.andThen(heardWork(running, event), heardBackground(running, event))
                yield* live.publish({ _tag: 'Agent', threadId: thread.threadId, event })
              })
            }),
          ),
        ),
        scope,
      )
      yield* Effect.forkIn(run(supervise(running)), sessionsScope)
      supervised = true
      const model = optionValue(options, definition.options.model)
      yield* live.publish({
        _tag: 'SessionStarted',
        threadId: thread.threadId,
        sessionId,
        agentId: definition.id,
        ...(model === null ? {} : { model }),
      })
      if (calledOff()) {
        yield* stopRunning(running, { state: 'completed', reason: 'stopped' })
        return yield* stoppedFirst
      }
      call?.done()
      yield* Queue.offer(running.wake, undefined)
      return sessionId
    }).pipe(
      Effect.onError((cause) =>
        Effect.suspend(() => {
          if (supervised) return Effect.void
          if (threads.get(connected.thread.threadId)?.sessionId === connected.sessionId) threads.delete(connected.thread.threadId)
          return discard(connected, cause)
        }),
      ),
    )
  }

  /**
   * Ends the turn running, then the session. An agent that doesn't end its
   * turn when asked is stopped with its process, so stopping never waits
   * on it for ever; the turn it was on is recorded as cut short.
   */
  const stopRunning = (running: Running, request: StopRequest) =>
    Effect.gen(function* () {
      running.stopping = true
      if (running.stopIntent === undefined) {
        running.stopIntent = request
        yield* run(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            yield* sql.withTransaction(
              Effect.gen(function* () {
                const [session] = yield* sql<{ state: string }>`SELECT state FROM provider_sessions WHERE id = ${running.sessionId}`
                if (session === undefined) return
                const revision = yield* change('provider_sessions', running.sessionId, { state: session.state })
                yield* sessionFact(running.thread, running.sessionId, revision, 'provider_session.stop_requested', request)
              }),
            )
          }).pipe(
            Effect.catchCause((cause) => Effect.logError('Could not persist session stop intent', cause)),
            Effect.ensuring(Deferred.succeed(running.stopRecorded, undefined)),
            Effect.uninterruptible,
          ),
        )
      }
      yield* Deferred.await(running.stopRecorded)
      const intent = running.stopIntent
      // What it asked the person stays for them, though its turn ends now: the answer goes to the agent on the thread next.
      yield* questions.release(running.sessionId)
      const ended = yield* Effect.andThen(
        Effect.suspend(() => {
          const sent = running.promptSent
          return sent === null ? Effect.void : Effect.andThen(Deferred.await(sent), Effect.ignore(running.agent.interrupt))
        }),
        running.delivering.withPermits(1)(Deferred.succeed(running.stopRequest, intent)),
      ).pipe(Effect.timeoutOption(stopGrace))
      if (Option.isNone(ended)) {
        yield* Deferred.succeed(running.stopRequest, intent)
        yield* Scope.close(running.scope, Exit.void)
      }
      yield* Deferred.await(running.ended)
    })

  /** Whether a thread's agent is still at work, though its turn may have ended (`Sessions.busy`). */
  const busyNow = (threadId: string) =>
    Effect.gen(function* () {
      const running = threads.get(threadId)
      if (running === undefined) return false
      return stillBusy(
        {
          turnRunning: running.turnRunning,
          background: [...running.background.values()],
          callsOpen: running.callsOpen.size,
          workedAt: running.workedAt,
          wakeAt: running.wakeAt,
        },
        yield* Clock.currentTimeMillis,
        quietFor,
        wakeFor,
      )
    })

  return { activate, beforeTakingOver, busyNow, callOffWaits, connectSession, startCall, stopRunning, underWay, unlessCalledOff }
}
