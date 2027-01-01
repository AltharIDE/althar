import { ConnectorFailed } from '@althar/connectors'
import type { MessageSender } from '@althar/contracts'
import {
  type ActorId,
  type CommandEnvelope,
  Ids,
  type InvalidTransition,
  type NodeAttemptId,
  type NodeAttemptState,
  type ProjectId,
  type RunState,
  newId,
  nodeAttemptLifecycle,
} from '@althar/domain'
import type { CommandIdReused, Ledger, RevisionConflict, RowNotFound } from '@althar/persistence-sqlite'
import { Cause, Clock, Duration, Effect, Option, Queue, type Schema } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient, type SqlError } from 'effect/sql'
import type { Artifacts } from '../../store/artifacts/artifacts'
import { moveAttention } from '../../store/records/attentionRequests'
import type { Busy, Order } from '../busy/busy'
import { touchCard } from '../../store/threads/cards'
import type { Changes } from '../changes/changes'
import { NotConnected } from '../../connections/connections'
import type { Connectivity } from '../../connections/connectivity'
import { type DecisionSender, decidedFrom, envelope } from '../../store/records/envelope'
import { causeGone, causeKnown } from '../../agents/installs/startCause'
import {
  AttentionClosed,
  type GitFailed,
  type NoRoom,
  NotFound,
  NotHeld,
  NothingToWaitFor,
  SessionFailed,
  type SessionRunning,
  type TaskRefused,
  type UnknownAgent,
} from '../../kit/errors/errors'
import { answerCommand, answerKept, askedAgain, asPicked, couldNotStart, onAccountsThere, pickedBy } from './keptAnswers'
import { type ExternalWait, type Observation, externalWaitOf, observeExternal, undecided, waitOutcome, waitTime } from './externalWaits'
import { backoff, contained } from '../../store/instance/failures'
import { isAgentOff } from '../../agents/models/preferences'
import { wallWait } from '../../kit/time/wallWait'
import { NO_REPORT } from '../../agents/models/missedReports'
import type { Instance, InstanceInfo } from '../../store/instance/instance'
import { type Limits, type Out, capitalized, outStep, whenWords } from '../../agents/accounts/limits'
import { moveAttempt, moveAttemptFrom, reopenAttempt } from '../../store/records/nodeAttempts'
import type { PlanParameters, PlanStep, TaskEnd } from '../../store/plans/parameters'
import { answerEnvelope, tellAnswer, type Questions } from '../../policy/permissions/questions'
import { change, fact, refusedOr, timestamp } from '../../store/records/records'
import type { LimitedStep } from './capacity'
import {
  type Finding,
  type Hold,
  type Lead,
  type PickedLead,
  type Place,
  CAUSE_GONE,
  RECONNECTED,
  RESTART_GRACE,
  type RoundBack,
  type RoundInput,
  type RunRow,
  type RunStopped,
  type Store,
  type StuckAnswer,
  type StuckInfo,
  type StuckWhy,
  type Waiting,
  decodeHold,
  everLed,
} from './runRecords'
import { moveRun } from '../../store/records/runStates'
import { mendStrandedShips } from './strandedShips'
import { stoppedIn } from '../../sessions/input/waiting'
import type { Sessions } from '../../sessions/sessions'
import { standInOf, whenBack } from '../../sessions/standIn'
import { addItem } from '../../store/threads/threads'
import type { WorkerExecutionPlatform } from '../../store/plans/workerExecution'
import { workerChoiceFor } from '../../workspace/workers/workerOpening'
import { ToolRefused } from '../../kit/errors/toolErrors'
import { summarize } from '../../store/words/words'

/**
 * Where an attempt a step carries on may still stand to be ended: anywhere
 * but where its report (`succeeded`) or a switch (`superseded`) ended it.
 */
const UNENDED = (Object.keys(nodeAttemptLifecycle.edges) as ReadonlyArray<NodeAttemptState>).filter(
  (state) => state !== 'succeeded' && state !== 'superseded',
)

/** A step a restart stopped, to carry on once the launch is up. */
interface Interrupted {
  readonly current: RunRow
  readonly attemptId: string
  readonly nodeId: string
  readonly nodeKey: string
  readonly iteration: number
  readonly ranOn: string | null
  readonly ranModel: string | null
}

/** A step waiting for a place, including its node's configuration. */
export interface Placed extends Omit<Interrupted, 'current'> {
  readonly taskId: string
  readonly config: string
}

interface RunRecoveryDependencies {
  readonly workers: WorkerExecutionPlatform | undefined
  readonly admit: (
    run: RunRow,
    key: 'implement' | 'review' | 'settle' | 'publish',
    iteration: number,
    config: unknown,
    input?: unknown,
  ) => Effect.Effect<
    { nodeId: string; attemptId: NodeAttemptId },
    SqlError.SqlError | Schema.SchemaError | RowNotFound | RevisionConflict | RunStopped,
    SqlClient.SqlClient | SecureRandom.SecureRandom | Ledger
  >
  readonly asking: (threadId: string) => Effect.Effect<boolean, SqlError.SqlError, SqlClient.SqlClient>
  readonly atWork: (taskId: string) => Effect.Effect<boolean, SqlError.SqlError, SqlClient.SqlClient>
  readonly backWhereItWas: (
    run: RunRow,
    back: RoundBack,
    why?: 'nothing_new' | 'abandoned',
    committed?: boolean,
  ) => Effect.Effect<
    void,
    SqlError.SqlError | Schema.SchemaError | RowNotFound | RevisionConflict | InvalidTransition,
    SqlClient.SqlClient | Ledger
  >
  readonly begin: (
    run: RunRow,
    attemptId: string,
    sessionId: string,
    threadId: string,
    fresh?: boolean,
  ) => Effect.Effect<boolean, SqlError.SqlError | Schema.SchemaError | RowNotFound | RevisionConflict, SqlClient.SqlClient | Ledger>
  readonly busy: Busy['Service']
  readonly changes: Changes['Service']
  readonly conclude: (run: RunRow) => Effect.Effect<void, unknown, SqlClient.SqlClient | Instance | SecureRandom.SecureRandom | Ledger>
  readonly connectivity: Connectivity['Service']
  readonly currentRun: (taskId: string) => Effect.Effect<RunRow | undefined, SqlError.SqlError, SqlClient.SqlClient>
  readonly externalEvery: number
  readonly toldByPerson: (threadId: string) => Effect.Effect<{ total: number; queued: number }, SqlError.SqlError, SqlClient.SqlClient>
  readonly holdPastStep: (run: RunRow) => Effect.Effect<void, unknown, SqlClient.SqlClient>
  readonly finish: (run: RunRow, state: 'succeeded' | 'failed' | 'cancelled') => Effect.Effect<void, unknown, SqlClient.SqlClient | Ledger>
  readonly going: (run: RunRow) => Effect.Effect<boolean, SqlError.SqlError, SqlClient.SqlClient>
  readonly holdsChanged: Queue.Queue<void, never>
  readonly instance: InstanceInfo
  readonly keptAnswers: (taskId: string) => Effect.Effect<readonly { id: string }[], SqlError.SqlError, SqlClient.SqlClient>
  readonly leadOn: (
    run: RunRow,
    agentId?: string,
    model?: string | null,
    said?: string,
    effort?: string | null,
    accountId?: string,
    about?: 'limit' | 'stall',
    attemptId?: string | null,
  ) => Effect.Effect<
    string,
    | SessionRunning
    | NotFound
    | UnknownAgent
    | SessionFailed
    | GitFailed
    | NoRoom
    | TaskRefused
    | SqlError.SqlError
    | Schema.SchemaError
    | CommandIdReused
    | RowNotFound
    | RevisionConflict,
    SqlClient.SqlClient | SecureRandom.SecureRandom | Ledger
  >
  readonly limits: Limits['Service']
  readonly modelOnStep: (
    taskId: string,
    step: StuckInfo['step'],
    agentId: string,
  ) => Effect.Effect<string | null, SqlError.SqlError, SqlClient.SqlClient>
  readonly openToSettle: (
    run: RunRow,
  ) => Effect.Effect<
    { line?: number; file?: string; claim: string; title?: string; id: string; severity: 'major' | 'blocking' | 'minor' | 'nit' }[],
    SqlError.SqlError,
    SqlClient.SqlClient
  >
  readonly outOfUsage: (
    on: LimitedStep,
    agentId: string,
    accountId: string | null,
  ) => Effect.Effect<void, unknown, SqlClient.SqlClient | Instance | SecureRandom.SecureRandom | Ledger | Artifacts>
  /** Places a step carried on whose task never was (runCheckouts.ts): whether it is, for its lead to start. */
  readonly placeAgain: (run: RunRow, attemptId: string, lead?: PickedLead) => Effect.Effect<boolean, unknown>
  readonly provide: <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.Effect<A, E>
  readonly questions: Questions['Service']
  readonly quietly: (
    run: RunRow,
    attempt: { readonly id: string; readonly nodeId: string; readonly nodeKey: string; readonly input: string },
    turnId?: string,
  ) => Effect.Effect<
    boolean,
    SqlError.SqlError | Schema.SchemaError | RowNotFound | RevisionConflict | InvalidTransition,
    SqlClient.SqlClient | Ledger
  >
  readonly rest: (taskId: string) => Effect.Effect<void, never, SqlClient.SqlClient>
  readonly review: (
    run: RunRow,
    round: number,
    settled?: string,
    reviewer?: string,
    model?: string | null,
    accountId?: string,
    resumed?: Lead,
    order?: Order,
    effort?: string | null,
  ) => Effect.Effect<
    void | { nodeId: string; attemptId: NodeAttemptId },
    unknown,
    SqlClient.SqlClient | Instance | SecureRandom.SecureRandom | Ledger | Artifacts
  >
  readonly roundStartOf: (run: RunRow) => Effect.Effect<RoundInput | undefined, SqlError.SqlError, SqlClient.SqlClient>
  readonly sayOut: (
    threadId: string,
    projectId: ProjectId,
    title: string,
    about?: 'limit' | 'stall',
    handover?: boolean,
  ) => Effect.Effect<string, SqlError.SqlError | Schema.SchemaError, SqlClient.SqlClient | SecureRandom.SecureRandom | Ledger>
  readonly serviceOf: (agentId: string) => Effect.Effect<{ readonly name: string; readonly url: string } | undefined>
  readonly sessions: Sessions['Service']
  readonly shipAgain: (run: RunRow, actorId: ActorId) => Effect.Effect<boolean, unknown>
  readonly settledBefore: (run: RunRow) => Effect.Effect<string | undefined, SqlError.SqlError, SqlClient.SqlClient>
  readonly settling: (findings: ReadonlyArray<Finding & { readonly id: string }>) => string
  readonly startOf: (
    taskId: string,
  ) => Effect.Effect<
    { heads: Record<string, string>; uncommitted: Record<string, readonly string[]>; digest: string },
    SqlError.SqlError,
    SqlClient.SqlClient
  >
  readonly stepOf: (key: string) => StuckInfo['step']
  readonly stepsOf: (run: RunRow) => Effect.Effect<
    {
      implement: PlanStep | undefined
      review: PlanStep | undefined
      end: TaskEnd | null
      here: boolean
      publishes: boolean
      ships: PlanParameters['ships']
    },
    Schema.SchemaError
  >
  readonly stuck: (
    run: RunRow,
    attempt: { readonly id: string } | null,
    asked: StuckInfo,
  ) => Effect.Effect<
    void,
    SqlError.SqlError | Schema.SchemaError | RowNotFound | RevisionConflict,
    SqlClient.SqlClient | SecureRandom.SecureRandom | Ledger
  >
  readonly unstuck: (
    run: RunRow,
  ) => Effect.Effect<void, SqlError.SqlError | Schema.SchemaError | RowNotFound | RevisionConflict, SqlClient.SqlClient | Ledger>
  readonly waitForPlace: (
    run: Pick<RunRow, 'projectId'>,
    attemptId: string,
    place: Place,
    since?: string,
  ) => Effect.Effect<void, SqlError.SqlError | Schema.SchemaError | RowNotFound | RevisionConflict, SqlClient.SqlClient | Ledger>
}

export const makeRunRecovery = (dependencies: RunRecoveryDependencies) =>
  Effect.gen(function* () {
    const {
      admit,
      asking,
      atWork,
      backWhereItWas,
      begin,
      busy,
      changes,
      conclude,
      connectivity,
      currentRun,
      externalEvery,
      toldByPerson,
      finish,
      holdPastStep,
      going,
      holdsChanged,
      instance,
      keptAnswers,
      leadOn,
      limits,
      modelOnStep,
      openToSettle,
      outOfUsage,
      placeAgain,
      provide,
      questions,
      quietly,
      rest,
      review,
      roundStartOf,
      sayOut,
      serviceOf,
      sessions,
      settledBefore,
      settling,
      shipAgain,
      startOf,
      stepOf,
      stepsOf,
      stuck,
      unstuck,
      waitForPlace,
    } = dependencies

    /**
     * The person's answer to a step that needs them. Telling sends their
     * words to the step's agent, started again if it went. Handing the step
     * over runs it again on that agent, on the account and model picked
     * where one was: the lead's steps in its thread, a review as a new
     * round. Waiting holds a step a usage limit stopped until the reset.
     * Abandoning stops the run; for a review, the task goes on without it
     * and is ready.
     */
    const checkWorkerRetry = (projectId: string, taskId: string, step: StuckInfo['step'], answer: StuckAnswer) =>
      Effect.gen(function* () {
        if (answer.kind !== 'retry' || (step !== 'implement' && step !== 'settle')) return
        const worker = yield* workerChoiceFor(dependencies.workers, projectId, taskId)
        const message = worker?.refuses({ agentId: answer.agentId, model: answer.model ?? null })
        if (message !== undefined) return yield* new ToolRefused({ message })
      })

    /**
     * Refuses an answer about a pull request that couldn't open while its task's lead is at work: going on without it would finish
     * a task whose work hasn't stopped, and trying again would send it half done. A Ship has what it sends in its run, so it is
     * tried again all the same.
     */
    const whileLeadRests = (taskId: string, answer: StuckAnswer) =>
      Effect.gen(function* () {
        if (answer.kind !== 'abandon') {
          const sql = yield* SqlClient.SqlClient
          const ships = yield* sql`
            SELECT 1 FROM runs WHERE task_id = ${taskId} AND state = 'running' AND json_type(parameters, '$.ships') IS NOT NULL LIMIT 1`
          if (ships.length > 0) return
        }
        if (yield* atWork(taskId))
          return yield* new ToolRefused({
            message: 'Its lead is still at work, so the task isn’t finished: the pull request opens when the lead’s work is done.',
          })
      })

    const answerStuck = (input: {
      readonly envelope: CommandEnvelope
      readonly attentionId: string
      readonly answer: StuckAnswer
      readonly sender?: MessageSender | undefined
      readonly afterRestart?: boolean
      readonly from?: DecisionSender
    }) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const { answer } = input
        const call = yield* sql.withTransaction(
          Effect.gen(function* () {
            const [row] = yield* sql<{ projectId: ProjectId; taskId: string; attemptId: string | null; payload: string; state: string }>`
                SELECT project_id, task_id, node_attempt_id AS attempt_id, payload, state FROM attention_requests
                WHERE id = ${input.attentionId} AND kind = 'stuck'`
            if (row === undefined) return yield* new NotFound({ kind: 'attention_request', id: input.attentionId })
            if (row.state !== 'open') {
              // Answered by this very command as Althar stopped, before its step went on: it goes on now.
              const [cut] =
                input.afterRestart === true
                  ? yield* sql<{ id: string }>`
                    SELECT a.id FROM node_attempts a JOIN record_events e ON e.aggregate_type = 'attention_request'
                      AND e.aggregate_id = ${input.attentionId} AND e.type = 'attention_request.answered'
                      AND e.command_id = ${input.envelope.commandId}
                    WHERE a.id = ${row.attemptId} AND a.state = 'waiting_attention' LIMIT 1`
                  : []
              if (cut !== undefined) return row
              return yield* new AttentionClosed({ attentionId: input.attentionId })
            }
            if ((JSON.parse(row.payload) as StuckInfo).step === 'publish') yield* whileLeadRests(row.taskId, answer)
            // Only a reset that is known can be waited for.
            if (answer.kind === 'wait' && (JSON.parse(row.payload) as StuckInfo).limit?.resetsAt == null)
              return yield* new NothingToWaitFor({ attentionId: input.attentionId })
            // An account picked is one of the agent's own, still there; otherwise the call stays open.
            if (answer.kind === 'retry' && answer.accountId !== undefined) {
              const [owner] = yield* sql<{ agentId: string }>`
                  SELECT agent_id FROM agent_accounts WHERE id = ${answer.accountId} AND removed_at IS NULL`
              if (owner?.agentId !== answer.agentId) return yield* new NotFound({ kind: 'account', id: answer.accountId })
            }
            yield* checkWorkerRetry(row.projectId, row.taskId, (JSON.parse(row.payload) as StuckInfo).step, answer)
            const at = yield* timestamp
            const revision = yield* moveAttention(input.attentionId, {
              to: 'answered',
              set: { answeredAt: at },
              by: 'runRecovery.answerStuck',
            })
            yield* fact({
              projectId: row.projectId,
              aggregateType: 'attention_request',
              aggregateId: input.attentionId,
              revision,
              type: 'attention_request.answered',
              payload: answer,
              actorId: input.envelope.actorId,
              commandId: input.envelope.commandId,
            })
            const decisionId = yield* newId(Ids.decision)
            yield* sql`INSERT INTO decisions ${sql.insert({
              id: decisionId,
              projectId: row.projectId,
              attentionRequestId: input.attentionId,
              outcome: 'answer',
              reason:
                answer.kind === 'tell'
                  ? answer.note
                  : answer.kind === 'retry'
                    ? `Hand the step to ${answer.agentId}`
                    : answer.kind === 'wait'
                      ? 'Wait for the reset'
                      : 'Abandon',
              decidedByActorId: input.envelope.actorId,
              ...decidedFrom(input.from ?? input.sender, input.envelope),
              decidedAt: at,
            })}`
            yield* fact({
              projectId: row.projectId,
              aggregateType: 'decision',
              aggregateId: decisionId,
              revision: 1,
              type: 'decision.made',
              payload: answer,
              actorId: input.envelope.actorId,
              commandId: input.envelope.commandId,
            })
            return row
          }),
        )
        const current = yield* currentRun(call.taskId)
        if (current === undefined) return
        const info = JSON.parse(call.payload) as StuckInfo
        // Not half applied: where carrying on, or waiting, fails before the step does either, the call is open again, to answer anew.
        yield* (
          answer.kind === 'wait'
            ? waitForReset(current, call.attemptId, info, input.envelope)
            : carryOnPlaced(current, call.attemptId, info, answer, input.envelope, input.sender)
        ).pipe(
          Effect.tapCause(() =>
            reopenStuck(current, call.attemptId, input.attentionId, info).pipe(
              Effect.catchCause((cause) => refusedOr(cause, Effect.logWarning('Could not reopen a stuck call whose answer failed', cause))),
            ),
          ),
        )
      })

    /**
     * A stuck call whose answer failed to carry on, open again with its step waiting on it, and the window told: a
     * review the hand-over had ended is waiting again. Left alone where the step is under way, or its run stopped.
     */
    const reopenStuck = (run: RunRow, attemptId: string | null, attentionId: string, info: StuckInfo) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const reopened = yield* sql.withTransaction(
          Effect.gen(function* () {
            if (!(yield* going(run))) return false
            const [call] = yield* sql<{ state: string }>`SELECT state FROM attention_requests WHERE id = ${attentionId}`
            if (call?.state !== 'answered') return false
            if (attemptId !== null) {
              const [attempt] = yield* sql<{ state: string }>`SELECT state FROM node_attempts WHERE id = ${attemptId}`
              if (attempt === undefined) return false
              if (attempt.state === 'failed') {
                // Ended by the hand-over: open again, unless another attempt of its step took its place.
                const revision = yield* reopenAttempt(attemptId, 'runRecovery.reopenStuck')
                if (revision === undefined) return false
                yield* fact({
                  projectId: run.projectId,
                  aggregateType: 'node_attempt',
                  aggregateId: attemptId,
                  revision,
                  type: 'node_attempt.waiting_attention',
                  payload: info,
                  actorId: instance.systemId,
                })
              } else if (attempt.state !== 'waiting_attention') return false
            }
            const revision = yield* moveAttention(attentionId, { to: 'open', set: { answeredAt: null }, by: 'runRecovery.reopenStuck' })
            yield* fact({
              projectId: run.projectId,
              aggregateType: 'attention_request',
              aggregateId: attentionId,
              revision,
              type: 'attention_request.opened',
              payload: info,
              actorId: instance.systemId,
            })
            return true
          }),
        )
        if (!reopened) return
        yield* touchCard(run.taskId)
        if (info.why === 'local_cause') yield* Queue.offer(holdsChanged, undefined)
      })

    /**
     * Carries on a lead's step that needed the person, as they answered,
     * once its lead has a place among the agents at work on this machine
     * (workflow/busy/busy.ts): without one, the step is held with the answer, and carries
     * on as answered once one frees, after a restart too. A review asks for
     * its place as it starts again; abandoning, and publishing, which is
     * Althar's own, take none.
     */
    const carryOnPlaced = (
      current: RunRow,
      attemptId: string | null,
      info: StuckInfo,
      answer: Exclude<StuckAnswer, { readonly kind: 'wait' }>,
      envelope: CommandEnvelope,
      sender?: MessageSender,
    ) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        if (attemptId === null || answer.kind === 'abandon' || (info.step !== 'implement' && info.step !== 'settle'))
          return yield* carryOn(current, attemptId, info, answer, envelope, undefined, undefined, undefined, 'person', sender)
        yield* busy.enter(
          current.taskId,
          (room) =>
            room
              ? Effect.succeed(true)
              : sql.withTransaction(
                  Effect.gen(function* () {
                    // Stopped since the answer, the step is the person's to resume, not to carry on.
                    const [still] = yield* sql<{ state: string }>`SELECT state FROM node_attempts WHERE id = ${attemptId}`
                    if (still?.state !== 'waiting_attention' || !(yield* going(current))) return false
                    yield* waitForPlace(current, attemptId, { how: 'answered', info, answer, sender })
                    return false
                  }),
                ),
          // As the person answered: at once.
          {
            order: 'person',
            next: (room) =>
              room
                ? provide(carryOn(current, attemptId, info, answer, envelope, undefined, undefined, undefined, 'person', sender))
                : Effect.void,
          },
        )
        yield* touchCard(current.taskId)
      })

    /**
     * A step a usage limit stopped, held until the reset as the person said:
     * at it, the same agent carries it on, as for a project that waits. A
     * reset already past by the answer carries it on now.
     */
    const waitForReset = (current: RunRow, attemptId: string | null, info: StuckInfo, envelope: CommandEnvelope) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const until = info.limit?.resetsAt
        if (attemptId === null || info.agentId === null || until == null) return
        if (Date.parse(until) <= Date.parse(yield* timestamp))
          return yield* carryOnPlaced(current, attemptId, info, { kind: 'retry', agentId: info.agentId }, envelope)
        const agentId = info.agentId
        const model = yield* modelOnStep(current.taskId, info.step, agentId)
        const held = yield* sql.withTransaction(
          Effect.gen(function* () {
            // Stopped since the answer, the step waits for the person to resume it, not for the reset.
            const [still] = yield* sql<{ state: string }>`SELECT state FROM node_attempts WHERE id = ${attemptId}`
            if (still?.state !== 'waiting_attention' || !(yield* going(current))) return false
            const revision = yield* moveAttempt(attemptId, {
              to: 'held',
              set: {
                holdReason: 'usage_limit',
                output: JSON.stringify({
                  heldFor: agentId,
                  until,
                  account: info.limit?.accountId ?? null,
                  model,
                  why: 'asked',
                  // Who could take it over still, so the person can change their mind before the reset.
                  ...(info.limit === undefined ? {} : { choices: info.limit.choices }),
                } satisfies typeof Hold.Encoded),
              },
              by: 'runRecovery.waitForReset',
            })
            yield* fact({
              projectId: current.projectId,
              aggregateType: 'node_attempt',
              aggregateId: attemptId,
              revision,
              type: 'node_attempt.held',
              payload: { reason: 'usage_limit', agentId, until },
              actorId: envelope.actorId,
            })
            return true
          }),
        )
        if (!held) return
        // The person's doing, so not one the workspace lists as the loop's.
        yield* addItem({ projectId: current.projectId, threadId: current.threadId }, 'notice', {
          source: 'runtime',
          severity: 'info',
          title: `${capitalized(info.step === 'publish' ? 'the step waits' : `${outStep[info.step].work} ${outStep[info.step].waits}`)} until ${whenWords(until, yield* Clock.currentTimeMillis)}.`,
        })
        yield* touchCard(current.taskId)
        yield* Queue.offer(holdsChanged, undefined)
      })

    /**
     * The person hands a step held for a usage limit to another agent, on
     * the account and model they picked, without waiting for the reset: as
     * answering its call would, had the project asked. Its hold ends where
     * it is read, so the reset doesn't bring it back too. A lead's step
     * takes a place among the agents at work on this machine as the work
     * of a task under way: without one it waits its turn in Up next, after
     * a restart too, and carries on as handed once one frees. A review
     * starts its new round on the agent picked, asking for its place so.
     * A lead's step that can't start then needs the person.
     */
    const handOverHeld = (input: {
      readonly envelope: CommandEnvelope
      readonly taskId: string
      readonly answer: Extract<StuckAnswer, { readonly kind: 'retry' }>
    }) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const { answer } = input
        const current = yield* currentRun(input.taskId)
        const heldOn = () =>
          current === undefined
            ? Effect.succeed(undefined)
            : Effect.map(
                sql<{ attemptId: string; nodeKey: string; iteration: number; output: string | null }>`
                    SELECT a.id AS attempt_id, n.node_key, n.iteration, a.output FROM node_attempts a JOIN nodes n ON n.id = a.node_id
                    WHERE n.execution_id = ${current.executionId} AND a.state = 'held' AND a.hold_reason = 'usage_limit'
                    ORDER BY a.admitted_at DESC LIMIT 1`,
                ([row]) => row,
              )
        const held = yield* heldOn()
        if (current === undefined || held === undefined) return yield* new NotHeld({ taskId: input.taskId })
        // An account picked is one of the agent's own, still there.
        if (answer.accountId !== undefined) {
          const [owner] = yield* sql<{ agentId: string }>`
              SELECT agent_id FROM agent_accounts WHERE id = ${answer.accountId} AND removed_at IS NULL`
          if (owner?.agentId !== answer.agentId) return yield* new NotFound({ kind: 'account', id: answer.accountId })
        }
        const hold = yield* decodeHold(held.output ?? '').pipe(Effect.orElseSucceed(() => undefined))
        const info: StuckInfo = {
          step: stepOf(held.nodeKey),
          why: 'usage_limit',
          detail: null,
          agentId: hold?.heldFor ?? null,
          round: held.iteration,
          open: 0,
        }
        yield* checkWorkerRetry(current.projectId, current.taskId, info.step, answer)
        /** Its hold ends, read where it is written: false where the reset, or the person's stop, came first. */
        const release = <R>(then: Effect.Effect<void, unknown, R>) =>
          sql.withTransaction(
            Effect.gen(function* () {
              const [still] = yield* sql<{ state: string; holdReason: string | null }>`
                  SELECT state, hold_reason FROM node_attempts WHERE id = ${held.attemptId}`
              if (
                still?.state !== 'held' ||
                still.holdReason !== 'usage_limit' ||
                resumingOnWorker.has(held.attemptId) ||
                !(yield* going(current))
              )
                return false
              // Who it goes to stays with it until they have started, so a restart hands it on still.
              const place = { how: 'handed', info, answer } as const satisfies Place
              const output = info.step === 'review' ? null : JSON.stringify({ place, since: yield* timestamp } satisfies Waiting)
              const revision = yield* moveAttempt(held.attemptId, {
                to: 'admitted',
                set: { holdReason: null, output },
                by: 'runRecovery.handOverHeld',
              })
              yield* fact({
                projectId: current.projectId,
                aggregateType: 'node_attempt',
                aggregateId: held.attemptId,
                revision,
                type: 'node_attempt.admitted',
                payload: { node: held.nodeKey, iteration: held.iteration, handedTo: answer },
                actorId: input.envelope.actorId,
                commandId: input.envelope.commandId,
              })
              yield* then
              return true
            }),
          )
        /** Carried on as handed; a lead that can't start leaves the step needing the person, as when a plan starts. */
        const carry = Effect.gen(function* () {
          const carried = yield* Effect.exit(
            carryOn(
              current,
              held.attemptId,
              info,
              answer,
              input.envelope,
              undefined,
              undefined,
              undefined,
              'underway',
              undefined,
              undefined,
              undefined,
              false,
            ),
          )
          if (carried._tag === 'Failure')
            yield* refusedOr(carried.cause, stuck(current, { id: held.attemptId }, couldNotStart(info, answer, carried.cause)))
        })
        if (info.step === 'review') {
          // A review asks for its own place as its new round starts.
          if (!(yield* release(Effect.void))) return yield* new NotHeld({ taskId: input.taskId })
          yield* carry
          return yield* touchCard(current.taskId)
        }
        const released = yield* busy.enter(
          current.taskId,
          (room) =>
            release(
              room
                ? Effect.void
                : // Admitted only to be held again at once, for a place this time, in the same transaction.
                  waitForPlace(current, held.attemptId, { how: 'handed', info, answer }),
            ).pipe(Effect.map((done) => (done ? (room ? ('now' as const) : ('waits' as const)) : ('gone' as const)))),
          { order: 'underway', next: (how) => (how === 'now' ? provide(carry) : Effect.void) },
        )
        if (released === 'gone') return yield* new NotHeld({ taskId: input.taskId })
        yield* touchCard(current.taskId)
      })

    /**
     * Carries a step on that stopped: told what to do, handed to another
     * agent (on a model, where one is chosen), or abandoned; as the person
     * answered its call, or as Althar does when an agent is out of usage.
     */
    const carryOn = (
      current: RunRow,
      attemptId: string | null,
      call: StuckInfo,
      answered: Exclude<StuckAnswer, { readonly kind: 'wait' }>,
      envelope: CommandEnvelope,
      model?: string | null,
      /** Why it carries on so, where Althar says: in place of the thread's own line for a switch. */
      said?: string,
      /** How hard the agent it is handed to thinks, where the person picked. */
      effort?: string | null,
      /** Whose doing it is: the person's (their answer, their resume), or Althar's own, as for a usage limit or a restart (ADR-037). */
      by: Order = 'underway',
      sender?: MessageSender,
      /** What the thread's line for `said` says Althar dealt with: a usage limit, or a step without its report. */
      about: 'limit' | 'stall' = 'limit',
      /**
       * The record of a step handed on as its agent ended without its report (`node_attempt.no_report`), kept with the
       * attempt's end where the hand-over ends it, so only a hand-over that ended it records one.
       */
      missed?: Readonly<Record<string, unknown>>,
      /** Althar's own doing, at no word of the person's: what it ends is ended by Althar. */
      itself = by !== 'person',
    ) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const [attempt] =
          attemptId === null
            ? []
            : yield* sql<{
                id: string
                nodeId: string
                state: string
              }>`SELECT id, node_id, state FROM node_attempts WHERE id = ${attemptId}`
        const accounts = yield* sql<{ id: string }>`SELECT id FROM agent_accounts WHERE removed_at IS NULL`
        // Tried again on an agent that couldn't start, it goes on what was picked for it then, but for an account removed since.
        const { info, answer } = onAccountsThere(call, asPicked(call, answered), new Set(accounts.map((account) => account.id)))
        // The account and model the person picked, where they did; a model Althar chose comes first.
        const accountId = answer.kind === 'retry' ? answer.accountId : undefined
        const on = model ?? (answer.kind === 'retry' ? answer.model : undefined)
        /**
         * Whether the step is still its attempt's, unended in a run going on: not where its report was kept first, which carried
         * the run on itself, nor where its run stopped, which cut it short.
         */
        const stillOpen = Effect.gen(function* () {
          if (attempt === undefined) return true
          const [now] = yield* sql<{ state: string }>`SELECT state FROM node_attempts WHERE id = ${attempt.id}`
          return now !== undefined && (UNENDED as ReadonlyArray<string>).includes(now.state) && (yield* going(current))
        })
        /** The waiting attempt runs again, reminded afresh; whether it does, its run not stopped nor its step reported meanwhile. */
        const resume = (sessionId: string) =>
          attempt === undefined
            ? Effect.succeed(true)
            : Effect.flatMap(begin(current, attempt.id, sessionId, current.threadId, true), (begun) =>
                begun ? stillOpen : Effect.succeed(false),
              )
        /** Whether the step is still the attempt's to carry on: false where its report was kept first, or its run stopped. */
        const endAttempt = (state: 'failed' | 'cancelled', output: unknown) =>
          attempt === undefined
            ? Effect.succeed(true)
            : sql.withTransaction(
                Effect.gen(function* () {
                  // Stopped just before, its attempt was cut short with its run, and stays so: nothing is carried on.
                  if (!(yield* going(current))) return false
                  const at = yield* timestamp
                  // One held for a limit and handed on ends with its hold; one that ended meanwhile, as its agent's report
                  // came in as it was handed on, stays as it ended.
                  const revision = yield* moveAttemptFrom(attempt.id, {
                    from: UNENDED,
                    to: state,
                    set: { holdReason: null, output: JSON.stringify(output), endedAt: at },
                    by: 'runRecovery.carryOn',
                  })
                  if (revision === undefined) return false
                  yield* change('nodes', attempt.nodeId, { state })
                  if (missed !== undefined)
                    yield* fact({
                      projectId: current.projectId,
                      aggregateType: 'node_attempt',
                      aggregateId: attempt.id,
                      revision,
                      type: NO_REPORT,
                      payload: missed,
                      actorId: instance.systemId,
                    })
                  yield* fact({
                    projectId: current.projectId,
                    aggregateType: 'node_attempt',
                    aggregateId: attempt.id,
                    revision,
                    type: `node_attempt.${state}`,
                    payload: output,
                    actorId: itself ? instance.systemId : envelope.actorId,
                  })
                  return true
                }),
              )
        if (info.step === 'publish') {
          // Gone on without its ending, the task is ready on its branch; otherwise Althar tries again.
          yield* whileLeadRests(current.taskId, answer)
          if (answer.kind === 'abandon') {
            // Before its attempt ends: where it can't be held, the call is open again.
            yield* holdPastStep(current)
            if (!(yield* endAttempt('cancelled', { skipped: true }))) return
            yield* addItem({ projectId: current.projectId, threadId: current.threadId }, 'notice', {
              source: 'runtime',
              severity: 'info',
              title: 'Gone on without opening the pull request: the task is ready on its branch.',
            })
            return yield* finish(current, 'succeeded')
          }
          // What it was to send may not go any more, its lead having mended the branch since: then what waits now does.
          if (by === 'person' && (yield* shipAgain(current, envelope.actorId))) return
          if (!(yield* endAttempt('failed', { again: true }))) return
          return yield* conclude(current)
        }
        if (info.step === 'review') {
          if (answer.kind === 'abandon') {
            // Gone on without the review, the task is ready, with what was found left open.
            if (!(yield* endAttempt('cancelled', { skipped: true }))) return
            yield* addItem({ projectId: current.projectId, threadId: current.threadId }, 'notice', {
              source: 'runtime',
              severity: 'info',
              title: 'The review stopped: gone on without it, with what it found left open.',
            })
            return yield* conclude(current)
          }
          if (!(yield* endAttempt('failed', { handedTo: answer.kind === 'retry' ? answer.agentId : info.agentId }))) return
          // A review starts on its own thread, so why it moved is said in the task's.
          if (said !== undefined)
            yield* sayOut(
              current.threadId,
              current.projectId,
              said,
              about,
              // Another agent takes the review over; the same on another of its accounts goes on quietly.
              answer.kind !== 'retry' || answer.agentId !== info.agentId,
            )
          const [last] = yield* sql<{ summary: string }>`
              SELECT json_extract(content, '$.summary') AS summary FROM thread_items
              WHERE thread_id = ${current.threadId} AND kind = 'step_result' AND step = 'settle'
              ORDER BY sequence DESC LIMIT 1`
          const round = yield* review(
            current,
            info.round,
            // A round after the first reads what the lead settled before it.
            info.round > 0 ? last?.summary : undefined,
            answer.kind === 'retry' ? answer.agentId : undefined,
            on,
            accountId,
            // As the person said, or as Althar carries it on: a place of its own, not the lead's.
            yield* lastLead(current),
            by,
            effort ?? (answer.kind === 'retry' ? answer.effort : undefined),
          )
          if (answer.kind === 'tell') {
            const [thread] = yield* sql<{
              id: string
            }>`SELECT id FROM threads WHERE task_id = ${current.taskId} AND kind = 'step' AND node_key = 'review'`
            if (thread !== undefined && round !== undefined)
              yield* sessions.send({
                envelope: envelope,
                threadId: thread.id,
                body: answer.note,
                sender: sender ?? { kind: 'internal' },
                ...(answer.quiet === true ? { quiet: true } : {}),
              })
          }
          return
        }
        if (answer.kind === 'abandon') {
          // Given up, a round of work after the plan leaves the task where it was before it (ADR-034); what it committed stays.
          const round = info.step === 'implement' ? yield* roundStartOf(current) : undefined
          if (round !== undefined) {
            if (!(yield* endAttempt('cancelled', { abandoned: true }))) return
            const now = yield* startOf(current.taskId)
            const committed = Object.entries(now.heads).some(([path, head]) => round.start.heads[path] !== head)
            yield* sql.withTransaction(backWhereItWas(current, round.round, 'abandoned', committed))
            yield* rest(current.taskId)
            yield* Effect.ignore(changes.settleIfMerged(current.taskId))
            return yield* touchCard(current.taskId)
          }
          if (!(yield* endAttempt('cancelled', { abandoned: true }))) return
          return yield* finish(current, 'cancelled')
        }
        // The lead's step: its agent (or the one picked) on the task's thread, told again what the step is. Not where it reported
        // as it was handed on: the agent that reported stays its lead, and isn't told to carry on with what it finished.
        if (!(yield* stillOpen)) return
        const first = yield* firstLead(current, info, answer, model, effort)
        const { kept } = first
        const lead = first.lead ?? (answer.kind === 'tell' ? info.picked : undefined)
        // Never placed, its lead starts nowhere yet: what it is told waits for it in its thread.
        if (info.step === 'implement' && attemptId !== null && !(yield* placeAgain(current, attemptId, kept))) {
          if (answer.kind === 'tell')
            yield* sessions.send({
              envelope: envelope,
              threadId: current.threadId,
              body: answer.note,
              sender: sender ?? { kind: 'internal' },
              ...(answer.quiet === true ? { quiet: true } : {}),
            })
          return yield* touchCard(current.taskId)
        }
        const sessionId = yield* leadOn(
          current,
          lead?.agentId ?? (answer.kind === 'retry' ? answer.agentId : undefined),
          lead === undefined ? on : lead.model,
          said,
          lead === undefined ? (effort ?? (answer.kind === 'retry' ? answer.effort : undefined)) : lead.effort,
          accountId ?? lead?.accountId,
          about,
          attemptId,
        )
        if (sessionId === '') {
          const message = 'The agent is waiting for its worker.'
          return yield* new SessionFailed({ agentId: answer.kind === 'retry' ? answer.agentId : '', reason: message, summary: message })
        }
        // The words before the step says it runs, which is when it stops keeping them.
        if (answer.kind === 'tell' && (yield* stillOpen))
          yield* sessions.send({
            envelope: envelope,
            threadId: current.threadId,
            body: answer.note,
            sender: sender ?? { kind: 'internal' },
            ...(answer.quiet === true ? { quiet: true } : {}),
          })
        if (!(yield* resume(sessionId))) return
        if (answer.kind !== 'tell')
          yield* sessions.send({
            envelope: envelope,
            threadId: current.threadId,
            body:
              info.step === 'settle'
                ? settling(yield* openToSettle(current))
                : current.planId === null && info.step === 'implement'
                  ? "Carry on with the task from where it stands: what the person asked you last. When it's done, call Althar's finish_step tool with your summary."
                  : "Carry on with the task from where it stands. When it's done, call Althar's finish_step tool with your summary.",
            quiet: true,
          })
        yield* sessions.wake(current.threadId)
        yield* touchCard(current.taskId)
      })

    /**
     * Who a first step no agent was on yet is carried on with: who was picked now, on what they were picked with, or on what its
     * call names, picked before; else the plan's own, on what the plan says, none where it is told rather than handed to anyone.
     * `kept` is that lead where it isn't as the plan says: what a step that waits again keeps.
     */
    const firstLead = (
      run: RunRow,
      info: StuckInfo,
      answer: Exclude<StuckAnswer, { readonly kind: 'wait' | 'abandon' }>,
      model?: string | null,
      effort?: string | null,
    ) =>
      Effect.gen(function* () {
        const none: { readonly lead?: PickedLead; readonly kept?: PickedLead } = {}
        if (info.step !== 'implement' || (yield* everLed(run.executionId))) return none
        const { implement } = yield* stepsOf(run)
        const retry = answer.kind === 'retry' ? answer : undefined
        const agentId = retry?.agentId ?? info.agentId
        if (agentId === null) return none
        if (retry === undefined && agentId === implement?.agentId && info.model === undefined && info.picked === undefined) return none
        const before = info.agentId === agentId ? info : undefined
        // The plan's model and effort are for its lead, and only where no session on the thread has its own.
        const sql = yield* SqlClient.SqlClient
        const [held] = yield* sql<{ one: number }>`SELECT 1 AS one FROM provider_sessions WHERE thread_id = ${run.threadId} LIMIT 1`
        const planned = implement?.agentId === agentId && held === undefined ? implement : undefined
        const asked = model === undefined ? retry?.model : model
        const thinks = effort === undefined ? retry?.effort : effort
        const accountId = retry === undefined ? info.picked?.accountId : retry.accountId
        const lead: PickedLead = {
          agentId,
          model: asked === undefined ? (before?.model ?? planned?.model ?? null) : asked,
          effort: thinks === undefined ? (before?.effort ?? planned?.effort ?? null) : thinks,
          ...(accountId === undefined ? {} : { accountId }),
        }
        const asPlanned =
          agentId === implement?.agentId &&
          lead.accountId === undefined &&
          lead.model === (implement.model ?? null) &&
          lead.effort === (implement.effort ?? null)
        return asPlanned ? { lead } : { lead, kept: lead }
      })

    /** Who leads the task's thread: the last agent on it, on its model and effort, else the plan's lead. */
    const lastLead = (run: RunRow) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const [last] = yield* sql<{ agentId: string; model: string | null; effort: string | null }>`
            SELECT agent_id, model, effort FROM provider_sessions WHERE thread_id = ${run.threadId} ORDER BY started_at DESC, rowid DESC LIMIT 1`
        if (last !== undefined) return last satisfies Lead
        const { implement } = yield* stepsOf(run)
        return { agentId: implement?.agentId ?? 'claude-code', model: implement?.model ?? null, effort: implement?.effort ?? null }
      })

    /**
     * Carries on a run its task's stop suspended (docs/architecture/05,
     * "Task and run lifecycle"): it runs again, on an attempt of its own,
     * from the step stopping cut short. The lead's step runs again on the
     * lead given, or its last, told to carry on (or to settle what is still
     * open); a review starts its round again on its reviewer; publishing is
     * tried again. Stopped between two steps, the lead carries its own on.
     * What the person said meanwhile waits in the lead's thread: beside a
     * review or publishing the lead starts too, so it is read now.
     */
    /**
     * Tells an answer to a question whose agent has gone since it asked
     * (DEV-13): queued for the thread, quietly, and read by the agent on it,
     * or by one started for it. A run's lead step that waited on the answer
     * carries on, its lead started as a stuck step's is when told what to do;
     * otherwise the agent last on the thread starts again.
     */
    const answered = (input: {
      readonly envelope: CommandEnvelope
      readonly threadId: string
      readonly body: string
      readonly answers?: string
    }) =>
      Effect.gen(function* () {
        // Queued first, so the agent that starts reads it in its first turn.
        yield* sessions.send({
          envelope: input.envelope,
          threadId: input.threadId,
          body: input.body,
          quiet: true,
          ...(input.answers === undefined ? {} : { answers: input.answers }),
        })
        yield* readAnswer(input.threadId)
      })

    /**
     * Starts the lead on a thread to read the answer that waits there, as `answered` says. Told so by a launch after the one
     * the answer was given to (`owed`), it leaves a run that carries on by itself, or waits on the person still, to that.
     */
    const readAnswer = (threadId: string, owed = false) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        if (Option.isSome(yield* sessions.running(threadId))) return
        const [step] = yield* sql<{ taskId: string; attemptId: string; state: string }>`
            SELECT r.task_id, a.id AS attempt_id, a.state FROM threads t
            JOIN runs r ON r.task_id = t.task_id AND r.state = 'running'
            JOIN workflow_executions e ON e.run_id = r.id
            JOIN nodes n ON n.execution_id = e.id AND n.node_key IN ('implement', 'settle')
            JOIN node_attempts a ON a.node_id = n.id AND a.state IN ('running', 'waiting_attention')
            WHERE t.id = ${threadId} AND t.kind = 'task'
            ORDER BY a.admitted_at DESC LIMIT 1`
        if (owed) {
          const [left] = yield* sql<{ asks: number }>`
              SELECT EXISTS (SELECT 1 FROM attention_requests q WHERE q.task_id = r.task_id AND q.kind IN ('question', 'stuck') AND q.state = 'open') AS asks
              FROM threads t JOIN runs r ON r.task_id = t.task_id AND r.state IN ('running', 'suspended') WHERE t.id = ${threadId} LIMIT 1`
          if (left !== undefined && (step?.state !== 'waiting_attention' || left.asks === 1)) return
        }
        const current = step === undefined ? undefined : yield* currentRun(step.taskId)
        if (step !== undefined && current !== undefined) {
          const sessionId = yield* leadOn(current)
          yield* begin(current, step.attemptId, sessionId, current.threadId, true)
          return
        }
        // One started meanwhile reads it too.
        yield* sessions.startLast(threadId).pipe(Effect.catchTag('SessionRunning', () => Effect.void))
      })

    /** The lead's step a resume carries on, on the lead given, told to carry on; a lead that can't start leaves it needing the person, as when a plan starts. */
    const resumeLead = (
      current: RunRow,
      attemptId: string,
      key: 'implement' | 'settle',
      iteration: number,
      lead: Lead,
      said: CommandEnvelope,
    ) =>
      Effect.gen(function* () {
        const info: StuckInfo = { step: key, why: 'restarted', detail: null, agentId: lead.agentId, round: iteration, open: 0 }
        const carried = yield* Effect.exit(
          carryOn(current, attemptId, info, { kind: 'retry', agentId: lead.agentId }, said, lead.model, undefined, lead.effort, 'person'),
        )
        if (carried._tag === 'Failure')
          yield* refusedOr(
            carried.cause,
            stuck(current, { id: attemptId }, { ...info, why: 'failed_to_start', detail: summarize(carried.cause) || null }),
          )
      })

    /**
     * Carries on the run a stop suspended: it runs again, its lead's step admitted; none where there is none to carry on. What
     * this gives is what goes on from there, its agent starting or its work going up, for its caller to run once a stop can
     * come between again.
     */
    const resume = (input: { readonly envelope: CommandEnvelope; readonly taskId: string; readonly lead?: Lead }) => {
      const stays = Effect.tapCause(() => stoppedStill(input.taskId, input.envelope))
      return stays(resuming(input)).pipe(Effect.map((goesOn) => goesOn && stays(goesOn)))
    }

    /**
     * A run carried on whose step couldn't begin is stopped as it was, or it would read as going on with nothing under way, and
     * couldn't be carried on again. Not where a step is under way: that one goes on, or asks the person itself.
     */
    const stoppedStill = (taskId: string, said: CommandEnvelope) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const current = yield* currentRun(taskId)
        if (current === undefined) return
        yield* sql.withTransaction(
          Effect.gen(function* () {
            const [left] = yield* sql<{ one: number }>`
                SELECT 1 AS one FROM node_attempts a JOIN nodes n ON n.id = a.node_id
                WHERE n.execution_id = ${current.executionId} AND a.ended_at IS NULL LIMIT 1`
            if (left !== undefined || !(yield* going(current))) return
            const at = yield* timestamp
            const active = yield* sql<{ id: string }>`SELECT id FROM run_attempts WHERE run_id = ${current.runId} AND state = 'active'`
            for (const attempt of active) yield* change('run_attempts', attempt.id, { state: 'interrupted', endedAt: at })
            const revision = yield* moveRun(current.runId, { to: 'suspended', by: 'runRecovery.resume' })
            yield* fact({
              projectId: current.projectId,
              aggregateType: 'run',
              aggregateId: current.runId,
              revision,
              type: 'run.suspended',
              payload: { why: 'stopped' },
              actorId: said.actorId,
              commandId: said.commandId,
            })
          }),
        )
        yield* touchCard(taskId)
      }).pipe(
        Effect.catchCause((cause) => refusedOr(cause, Effect.logWarning('Could not stop a run again whose step couldn’t begin', cause))),
      )

    const resuming = (input: { readonly envelope: CommandEnvelope; readonly taskId: string; readonly lead?: Lead }) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const resumed = yield* sql.withTransaction(
          Effect.gen(function* () {
            const [last] = yield* sql<{ id: string; projectId: ProjectId; state: RunState }>`
                SELECT id, project_id, state FROM runs WHERE task_id = ${input.taskId} ORDER BY created_at DESC, rowid DESC LIMIT 1`
            if (last === undefined || last.state !== 'suspended') return false
            // Read where it is written: a task abandoned meanwhile stays as it is.
            const [task] = yield* sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${input.taskId}`
            if (task?.state !== 'open' && task?.state !== 'draft') return false
            const at = yield* timestamp
            const [attempts] = yield* sql<{ n: number }>`SELECT max(attempt_number) AS n FROM run_attempts WHERE run_id = ${last.id}`
            // A new attempt at the run: the one stopping interrupted stays as it ended.
            yield* sql`INSERT INTO run_attempts ${sql.insert({
              id: yield* newId(Ids.runAttempt),
              projectId: last.projectId,
              runId: last.id,
              attemptNumber: (attempts?.n ?? 0) + 1,
              deviceId: instance.deviceId,
              controllerGeneration: 1,
              controllerInstanceId: instance.id,
              state: 'active',
              startedAt: at,
            })}`
            const revision = yield* moveRun(last.id, { to: 'running', by: 'runRecovery.resume' })
            yield* fact({
              projectId: last.projectId,
              aggregateType: 'run',
              aggregateId: last.id,
              revision,
              type: 'run.resumed',
              actorId: input.envelope.actorId,
              commandId: input.envelope.commandId,
            })
            return true
          }),
        )
        if (!resumed) return undefined
        const current = yield* currentRun(input.taskId)
        if (current === undefined) return undefined
        // An answer kept for a place when the task stopped is the lead's to read as it carries on, as anything said meanwhile.
        for (const kept of yield* keptAnswers(input.taskId)) {
          const told = yield* questions.tell(kept.id)
          if (!told.told)
            yield* tellAnswer(
              kept.id,
              told,
              sessions.send({
                envelope: yield* answerEnvelope(told.threadId, kept.id),
                threadId: told.threadId,
                body: told.body,
                quiet: true,
                answers: kept.id,
              }),
            )
        }
        // The run's latest attempt: the one stopping cut short, unless it stopped between two steps; with the agent it ran on,
        // where it started one, since a step handed to another agent keeps its node's first.
        const [latest] = yield* sql<{
          nodeKey: string
          iteration: number
          config: string
          input: string
          state: string
          stopped: number | null
          attemptId: string
          output: string | null
          ranOn: string | null
          ranModel: string | null
        }>`
            SELECT n.node_key, n.iteration, n.config, a.input, a.state, json_extract(a.output, '$.stopped') AS stopped,
              a.id AS attempt_id, a.output, s.agent_id AS ran_on, s.model AS ran_model
            FROM node_attempts a JOIN nodes n ON n.id = a.node_id LEFT JOIN provider_sessions s ON s.id = a.provider_session_id
            WHERE n.execution_id = ${current.executionId} ORDER BY a.admitted_at DESC, a.rowid DESC LIMIT 1`
        const cut = latest !== undefined && latest.state === 'cancelled' && latest.stopped === 1 ? latest : undefined
        const step = cut === undefined ? undefined : stepOf(cut.nodeKey)
        // An answer it still waited to start with is its lead's too: what they said, and who they picked.
        const answered = cut === undefined ? undefined : answerKept(cut.output)
        if (cut !== undefined && answered !== undefined) yield* keepWords(current, cut.attemptId, answered)
        const lead =
          input.lead ??
          (answered === undefined ? undefined : pickedBy(answered.place.info, answered.place.answer)) ??
          (yield* lastLead(current))
        const config = JSON.parse(cut?.config ?? '{}') as { agentId?: string; model?: string | null }
        // A review a stop cut short on a branch with nothing built isn't carried on: its lead does the work instead, and the
        // thread says why the review didn't start.
        const empty =
          cut !== undefined && step === 'review' && (yield* changes.nothingBuilt(current.taskId).pipe(Effect.orElseSucceed(() => false)))
        if (empty)
          yield* addItem({ projectId: current.projectId, threadId: current.threadId }, 'notice', {
            source: 'runtime',
            severity: 'info',
            title: 'The review waits: the branch has nothing built yet. Its lead carries on with the work.',
          })
        if (cut === undefined || empty || (step !== 'review' && step !== 'publish')) {
          // The lead's step: the one cut short, else the lead's latest, else Implement.
          const leadCut = empty ? undefined : cut
          const [own] =
            leadCut === undefined
              ? yield* sql<{ nodeKey: string; iteration: number; config: string; input: string }>`
                    SELECT n.node_key, n.iteration, n.config, a.input FROM node_attempts a JOIN nodes n ON n.id = a.node_id
                    WHERE n.execution_id = ${current.executionId} AND n.node_key IN ('implement', 'settle')
                    ORDER BY a.admitted_at DESC, a.rowid DESC LIMIT 1`
              : [leadCut]
          const { implement } = yield* stepsOf(current)
          const key = own?.nodeKey === 'settle' ? 'settle' : 'implement'
          const iteration = own?.iteration ?? 0
          // It takes a place among the agents at work on this machine, or waits for one.
          // As the person resumed it: at once.
          const admitted = yield* busy.enter(
            current.taskId,
            (room) =>
              sql.withTransaction(
                Effect.gen(function* () {
                  const admission = yield* admit(
                    current,
                    key,
                    iteration,
                    JSON.parse(own?.config ?? JSON.stringify(implement ?? {})),
                    JSON.parse(own?.input ?? '{}'),
                  )
                  if (!room) yield* waitForPlace(current, admission.attemptId, { how: 'resume', lead })
                  return { ...admission, room }
                }),
              ),
            { order: 'person' },
          )
          return Effect.gen(function* () {
            if (admitted.room) yield* resumeLead(current, admitted.attemptId, key, iteration, lead, input.envelope)
            yield* touchCard(current.taskId)
          })
        }
        return Effect.gen(function* () {
          if (step === 'review') {
            // Its round again, on its reviewer, with what the lead settled before it, after the first: once it has a place.
            const settled = cut.iteration > 0 ? yield* settledBefore(current) : undefined
            const reviewer =
              cut.ranOn === null ? { agentId: config.agentId, model: config.model ?? null } : { agentId: cut.ranOn, model: cut.ranModel }
            yield* review(current, cut.iteration, settled, reviewer.agentId, reviewer.model, undefined, lead)
          } else yield* conclude(current)
          // Beside a review or publishing, what the person said is read now: the lead starts for it, unless the task was
          // stopped again meanwhile.
          const [waiting] = yield* sql<{ id: string }>`
            SELECT i.id FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
            WHERE i.thread_id = ${current.threadId} AND i.state = 'queued' AND a.kind = 'person'
              AND NOT EXISTS (SELECT 1 FROM runs WHERE id = ${current.runId} AND state = 'suspended') LIMIT 1`
          if (waiting !== undefined && Option.isNone(yield* sessions.running(current.threadId)))
            yield* Effect.ignore(leadOn(current, lead.agentId, lead.model, undefined, lead.effort))
          yield* touchCard(current.taskId)
        })
      })

    /** The last line in the task's thread that said Althar carried the step on by itself, keyed so; and whether a crash came before it. */
    const lastCarried = (current: RunRow, key: '$.restarted' | '$.startedAgain', value: string) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const [carried] = yield* sql<{ createdAt: string; crashed: number | null }>`
            SELECT created_at, json_extract(content, '$.crashed') AS crashed FROM thread_items
            WHERE thread_id = ${current.threadId} AND kind = 'notice' AND json_extract(content, ${key}) = ${value}
            ORDER BY sequence DESC LIMIT 1`
        return carried === undefined ? undefined : { createdAt: carried.createdAt, crashed: carried.crashed === 1 }
      })

    /**
     * Whether Althar crashed on the step twice in a row: this launch follows
     * a crash, and so did the one that last carried the step on, and the
     * last sign of life in the task's thread or its review's, the line that
     * said it carried on at least, came within RESTART_GRACE of that line.
     * Quitting or restarting Althar in between never counts.
     */
    const restartedAgain = (current: RunRow, step: { readonly nodeId: string }) =>
      instance.afterCrash ? soonAgain(current, '$.restarted', step.nodeId, true) : Effect.succeed(false)

    /**
     * Whether a step Althar carried on by itself, as its notice keyed so in
     * the task's thread says, stopped again soon after: nothing of the task's
     * thread or its review's came RESTART_GRACE after that notice. `crashed`,
     * only where that notice followed a crash.
     */
    const soonAgain = (current: RunRow, key: '$.restarted' | '$.startedAgain', value: string, crashed = false) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const carried = yield* lastCarried(current, key, value)
        if (carried === undefined || (crashed && !carried.crashed)) return false
        const grace = new Date(Date.parse(carried.createdAt) + Duration.toMillis(RESTART_GRACE)).toISOString()
        const [alive] = yield* sql<{ later: number }>`
            SELECT count(*) AS later FROM thread_items i JOIN threads t ON t.id = i.thread_id
            WHERE t.task_id = ${current.taskId} AND (t.kind = 'task' OR (t.kind = 'step' AND t.node_key = 'review'))
              AND i.created_at >= ${grace}`
        return alive?.later === 0
      })

    /**
     * What the person told a step that isn't started with it after all: theirs in the task's thread, where whichever agent
     * leads it next reads it first.
     */
    const keepWords = (current: RunRow, attemptId: string, { place, since }: NonNullable<ReturnType<typeof answerKept>>) =>
      Effect.gen(function* () {
        if (place.answer.kind !== 'tell') return
        yield* sessions.send({
          envelope: yield* envelope('thread.send', { placed: attemptId }, answerCommand(attemptId, since)),
          threadId: current.threadId,
          body: place.answer.note,
          sender: (place.how === 'answered' ? place.sender : undefined) ?? { kind: 'internal' },
          ...(place.answer.quiet === true ? { quiet: true } : {}),
        })
      }).pipe(Effect.catchCause((cause) => refusedOr(cause, Effect.logWarning('Could not keep what a step was told', cause))))

    /**
     * A step running when Althar stopped carries on by itself, as the
     * person's resume would carry it on, and the thread says so in a line.
     * A lead that asked the person a question still waits on them. A step
     * Althar crashed on twice, the second time before its agent had been at
     * it for RESTART_GRACE, needs the person instead, so it doesn't start
     * over forever; quitting or restarting Althar never counts. After a
     * clean quit, a step an earlier version paused for restarts, which
     * couldn't tell them from crashes, carries on too, its call withdrawn;
     * one paused for crashes waits on the person. A step on
     * an agent takes a place among the agents at work on this machine like
     * any other (workflow/busy/busy.ts): each waits for one, in the order they were first
     * admitted, so those that were working go before what waited behind
     * them, and as many carry on at once as there are places. Publishing,
     * which is Althar's own, takes none and carries on at once.
     */
    const interrupted = yield* provide(
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        yield* mendStrandedShips(instance).pipe(
          Effect.catchCause((cause) => Effect.logWarning('Could not mend what older Ships left', cause)),
        )
        const left = yield* sql<{
          taskId: string
          nodeKey: string
          nodeId: string
          attemptId: string
          iteration: number
          ranOn: string | null
          ranModel: string | null
          admittedAt: string
          input: string
          state: string
          output: string | null
        }>`
            SELECT r.task_id, n.node_key, n.id AS node_id, a.id AS attempt_id, n.iteration, a.admitted_at, a.input, a.state, a.output,
              -- The agent it ran on, on its model; one not started yet, the plan's for the step (Althar's own, none).
              coalesce(s.agent_id, json_extract(n.config, '$.agentId')) AS ran_on,
              CASE WHEN s.id IS NULL THEN json_extract(n.config, '$.model') ELSE s.model END AS ran_model
            FROM runs r JOIN workflow_executions e ON e.run_id = r.id JOIN nodes n ON n.execution_id = e.id
            JOIN node_attempts a ON a.node_id = n.id LEFT JOIN provider_sessions s ON s.id = a.provider_session_id
            WHERE r.state = 'running' AND (a.state IN ('admitted', 'running') OR (${instance.afterCrash ? 0 : 1} = 1
              AND a.state = 'waiting_attention' AND EXISTS (SELECT 1 FROM attention_requests q WHERE q.node_attempt_id = a.id
                AND q.kind = 'stuck' AND q.state = 'open' AND json_extract(q.payload, '$.why') = 'restarted')))`
        /** Marks one: what is Althar's own to publish, to carry on. */
        const mark = (step: (typeof left)[number]) =>
          Effect.gen(function* () {
            const current = yield* currentRun(step.taskId)
            if (current === undefined) return undefined
            // Paused for restarts: by crashes, it still waits on the person; by restarts an earlier version counted, it carries on.
            if (step.state === 'waiting_attention') {
              if ((yield* lastCarried(current, '$.restarted', step.nodeId))?.crashed === true) return undefined
              yield* sql.withTransaction(unstuck(current))
            }
            // Let into its place as the person had answered, but stopped before its agent had started: it goes on with that answer.
            const answered = step.state === 'admitted' ? answerKept(step.output) : undefined
            if (answered !== undefined) {
              if (yield* restartedAgain(current, step)) {
                yield* keepWords(current, step.attemptId, answered)
                const { info, answer } = answered.place
                yield* stuck(current, { id: step.attemptId }, askedAgain(info, answer, { why: 'restarted', detail: null }))
              } else
                yield* sql.withTransaction(waitForPlace(current, step.attemptId, { ...answered.place, restarted: true }, answered.since))
              return undefined
            }
            // A lead that asked the person a question still waits on them: their answer carries the step on.
            if (step.nodeKey !== 'review' && (yield* asking(current.threadId))) {
              const revision = yield* moveAttempt(step.attemptId, { to: 'waiting_attention', by: 'runRecovery.interrupted' })
              yield* fact({
                projectId: current.projectId,
                aggregateType: 'node_attempt',
                aggregateId: step.attemptId,
                revision,
                type: 'node_attempt.waiting_attention',
                payload: { question: true },
                actorId: instance.systemId,
              })
              return undefined
            }
            // A round of work whose lead's last turn had completed as Althar stopped waited on the person: as that turn's end would
            // have, it ends where it made nothing new (ADR-034). One cut short by the stop is carried on, as any step.
            if (current.planId === null && step.nodeKey === 'implement') {
              const [turn] = yield* sql<{ state: string }>`
                SELECT state FROM turn_deliveries WHERE thread_id = ${current.threadId} ORDER BY requested_at DESC, rowid DESC LIMIT 1`
              if (
                turn?.state === 'completed' &&
                (yield* quietly(current, { id: step.attemptId, nodeId: step.nodeId, nodeKey: step.nodeKey, input: step.input }))
              )
                return undefined
            }
            if (yield* restartedAgain(current, step)) {
              yield* stuck(
                current,
                { id: step.attemptId },
                { step: stepOf(step.nodeKey), why: 'restarted', detail: null, agentId: step.ranOn, round: step.iteration, open: 0 },
              )
              return undefined
            }
            if (step.nodeKey === 'publish') return { ...step, current }
            yield* sql.withTransaction(waitForPlace(current, step.attemptId, { how: 'restart' }, step.admittedAt))
            return undefined
          })
        const carrying: Array<Interrupted> = []
        for (const step of left) {
          // One that can't be marked is left as it stands, the others marked all the same.
          const marked = yield* mark(step).pipe(
            Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not mark a step a restart stopped', cause), undefined)),
          )
          if (marked !== undefined) carrying.push(marked)
        }
        return carrying
      }).pipe(
        Effect.catchCause((cause) =>
          Effect.as(Effect.logWarning('Could not read the steps a restart stopped', cause), [] as ReadonlyArray<Interrupted>),
        ),
      ),
    )

    /** Said first, so a crash while the step starts counts as one soon after; after a crash, it says so for the next. */
    const sayRestarted = ({ current, nodeId }: Interrupted) =>
      addItem({ projectId: current.projectId, threadId: current.threadId }, 'notice', {
        source: 'runtime',
        severity: 'info',
        title: 'Carried on after Althar restarted.',
        restarted: nodeId,
        ...(instance.afterCrash ? { crashed: true } : {}),
      })

    /**
     * Carries on a step a restart stopped, as the person's resume does: the
     * lead's step on the lead, its model and effort, told to carry on; a
     * review's round again on its reviewer; publishing tried again. An
     * agent out of usage goes the way a limit takes it, held or handed on;
     * a lead that can't start needs the person.
     */
    const carryOnAfterRestart = (step: Interrupted) =>
      Effect.gen(function* () {
        const { current } = step
        const kind = stepOf(step.nodeKey)
        // The lead's steps on the lead, as it last was; a review on its reviewer.
        const { agentId, model, effort } =
          kind === 'implement' || kind === 'settle' ? yield* lastLead(current) : { agentId: step.ranOn, model: step.ranModel, effort: null }
        const info: StuckInfo = { step: kind, why: 'restarted', detail: null, agentId, round: step.iteration, open: 0 }
        // Out of usage on what the project runs it on, it goes the way a limit takes it, with the account that is out.
        const out = agentId === null ? Option.none() : yield* limits.out(agentId, current.projectId)
        const carried = yield* Effect.exit(
          Option.isSome(out)
            ? outOfUsage(
                { ...step, taskId: current.taskId, output: null, input: '{}', run: current, step: kind },
                out.value.agentId,
                out.value.accountId,
              )
            : Effect.gen(function* () {
                yield* sayRestarted(step)
                const carrying = yield* envelope('thread.send', { threadId: current.threadId, restarted: step.attemptId })
                yield* carryOn(
                  current,
                  step.attemptId,
                  info,
                  // Publishing, which is Althar's own, is tried again whoever is named.
                  { kind: 'retry', agentId: agentId ?? 'althar' },
                  carrying,
                  model,
                  undefined,
                  effort,
                )
              }),
        )
        // A lead that can't start, or one handed on for a limit that can't, leaves its step needing the person, as when a plan starts.
        if (carried._tag === 'Failure')
          yield* refusedOr(
            carried.cause,
            stuck(current, { id: step.attemptId }, { ...info, why: 'failed_to_start', detail: summarize(carried.cause) || null }),
          )
      })

    /**
     * Starts a step again whose agent went on its own (DEV-173), as a restart
     * carries one on: the lead's steps on the lead, its model and effort, told
     * to carry on; a review's round again on its reviewer. Said in the task's
     * thread keyed by the step, so going again soon after needs the person
     * (`soonAgain`); one that can't start needs them too.
     */
    const startAgain = (on: LimitedStep, key: string, info: (why: StuckWhy, detail: string | null) => StuckInfo) =>
      Effect.gen(function* () {
        const asked = info('session_ended', null)
        const lead = on.step === 'implement' || on.step === 'settle'
        const { agentId, model, effort } = lead
          ? yield* lastLead(on.run)
          : {
              agentId: asked.agentId,
              model: asked.agentId === null ? null : yield* modelOnStep(on.run.taskId, on.step, asked.agentId),
              effort: null,
            }
        if (agentId === null) return yield* stuck(on.run, { id: on.attemptId }, asked)
        yield* addItem({ projectId: on.run.projectId, threadId: on.run.threadId }, 'notice', {
          source: 'runtime',
          severity: 'info',
          title: 'Started again after its agent stopped on its own.',
          startedAgain: key,
        })
        const starting = yield* envelope('thread.send', { threadId: on.run.threadId, startedAgain: on.attemptId })
        const carried = yield* Effect.exit(
          carryOn(on.run, on.attemptId, asked, { kind: 'retry', agentId }, starting, model, undefined, effort),
        )
        if (carried._tag === 'Failure')
          yield* refusedOr(
            carried.cause,
            stuck(on.run, { id: on.attemptId }, { ...asked, why: 'failed_to_start', detail: summarize(carried.cause) || null }),
          )
      })

    /**
     * A step held for a usage limit runs again at the reset, on the agent,
     * account and model it was held for, once it has a place among the
     * agents at work on this machine; until then it waits for one.
     * `placed`, it waited for a place after its reset, and has one now.
     * One held for the connection (`connection`, ADR-060) goes the same
     * way, its turn sent again in the session it was in, told quietly to
     * carry on; started again as after a reset where that session went.
     */
    const resumingOnWorker = new Set<string>()
    const resumeHeld = (
      held: {
        readonly taskId: string
        readonly attemptId: string
        readonly nodeKey: string
        readonly iteration: number
        readonly agentId: string
        readonly accountId: string | null
        readonly model: string | null
      },
      placed = false,
      /** Held for the connection, rather than a reset: how often its service had failed in a row; or held for a local cause now gone. */
      connection?: { readonly tries: number; readonly local?: true },
    ) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const current = yield* currentRun(held.taskId)
        if (current === undefined) return
        const reason = connection === undefined ? 'usage_limit' : 'agent_unavailable'
        const worker =
          !placed && connection === undefined && held.nodeKey !== 'review'
            ? yield* workerChoiceFor(dependencies.workers, current.projectId, current.taskId)
            : undefined
        // The held row is still visible to the reset loop while the worker starts. Only one start owns it.
        if (worker !== undefined && resumingOnWorker.has(held.attemptId)) return
        if (worker !== undefined) resumingOnWorker.add(held.attemptId)
        yield* Effect.gen(function* () {
          const resumed = yield* busy.enter(
            held.taskId,
            (room) =>
              sql.withTransaction(
                Effect.gen(function* () {
                  // Stopped meanwhile, it waits for the person to resume it, not for the reset.
                  // Handed to another agent by the person meanwhile, it isn't held for the reset any more, though it may wait for a place.
                  const [still] = yield* sql<{ state: string; holdReason: string | null; output: string | null }>`
                    SELECT state, hold_reason, output FROM node_attempts WHERE id = ${held.attemptId}`
                  if (!(yield* going(current))) return false
                  if (still === undefined || (placed ? still.state !== 'admitted' : still.state !== 'held' || still.holdReason !== reason))
                    return false
                  const usageHold =
                    worker === undefined || still.output === null
                      ? undefined
                      : yield* decodeHold(still.output).pipe(Effect.orElseSucceed(() => undefined))
                  if (!room) {
                    yield* waitForPlace(current, held.attemptId, {
                      how: 'reset',
                      agentId: held.agentId,
                      accountId: held.accountId,
                      model: held.model,
                      ...(connection === undefined ? {} : { connection }),
                      ...(usageHold === undefined ? {} : { usageHold }),
                    })
                    return false
                  }
                  if (worker !== undefined) return true
                  // Back from the connection, it keeps how often its service failed, so one that keeps failing comes to the person.
                  const revision = yield* moveAttempt(held.attemptId, {
                    to: 'running',
                    set: {
                      holdReason: null,
                      output: connection === undefined || connection.tries === 0 ? null : JSON.stringify({ tries: connection.tries }),
                    },
                    by: 'runRecovery.resumeHeld',
                  })
                  yield* fact({
                    projectId: current.projectId,
                    aggregateType: 'node_attempt',
                    aggregateId: held.attemptId,
                    revision,
                    type: 'node_attempt.resumed',
                    actorId: instance.systemId,
                  })
                  return true
                }),
              ),
            // Back from a usage limit, or the connection: the work of a task under way.
            { review: held.nodeKey === 'review', order: 'underway' },
          )
          if (!resumed) return yield* touchCard(held.taskId)
          // Its agent turned off since, it starts where its work goes now, whatever the worker says of that agent.
          const unavailable = (yield* isAgentOff(held.agentId)) ? undefined : worker?.refuses(held)
          if (unavailable !== undefined)
            return yield* new SessionFailed({ agentId: held.agentId, reason: unavailable, summary: unavailable })
          const resuming = yield* envelope('thread.send', { threadId: current.threadId, resumed: held.attemptId })
          /** Its turn again, in the session it was in, where that is still there on the agent it was on: whether it is. */
          const goesOnThere = Effect.gen(function* () {
            if (connection === undefined) return false
            const [review] =
              held.nodeKey === 'review'
                ? yield* sql<{
                    id: string
                  }>`SELECT id FROM threads WHERE task_id = ${held.taskId} AND kind = 'step' AND node_key = 'review'`
                : []
            const threadId = review?.id ?? current.threadId
            const live = Option.filter(yield* sessions.running(threadId), (session) => !session.stopping)
            if (Option.isSome(live) && live.value.agentId === held.agentId) {
              yield* addItem({ projectId: current.projectId, threadId: current.threadId }, 'notice', {
                source: 'runtime',
                severity: 'info',
                title: connection.local === true ? 'What stopped it is gone: carrying on.' : 'The connection is back.',
              })
              yield* sessions.send({
                envelope: resuming,
                threadId,
                body: connection.local === true ? CAUSE_GONE : RECONNECTED,
                quiet: true,
              })
              yield* sessions.wake(threadId)
              yield* touchCard(held.taskId)
              return true
            }
            return false
          })
          const info: StuckInfo = {
            step: stepOf(held.nodeKey),
            why: connection === undefined ? 'usage_limit' : 'transient',
            detail: null,
            agentId: held.agentId,
            round: held.iteration,
            open: 0,
          }
          const again = {
            kind: 'retry',
            agentId: held.agentId,
            ...(held.accountId === null ? {} : { accountId: held.accountId }),
            ...(held.model === null ? {} : { model: held.model }),
          } as const
          const carrying = Effect.flatMap(goesOnThere, (there) =>
            there ? Effect.void : carryOn(current, held.attemptId, info, again, resuming),
          )
          // One a worker is still to start stays held, and is tried again.
          if (worker !== undefined) return yield* carrying
          // Its hold is over, so nothing tries it again: an agent that can't start, or be told, leaves the step needing the person.
          const carried = yield* Effect.exit(carrying)
          if (carried._tag === 'Failure')
            yield* refusedOr(carried.cause, stuck(current, { id: held.attemptId }, couldNotStart(info, again, carried.cause)))
        }).pipe(
          Effect.ensuring(
            Effect.gen(function* () {
              if (worker === undefined) return
              resumingOnWorker.delete(held.attemptId)
              if (placed) yield* Queue.offer(holdsChanged, undefined)
            }),
          ),
        )
      })

    /**
     * A step held for the connection, due (ADR-060): where its service
     * answers, it carries on; where it doesn't yet, though the computer says
     * it is online, it waits for the connection, and asks again a while
     * later.
     */
    const backOnline = (
      step: { readonly taskId: string; readonly attemptId: string; readonly nodeKey: string; readonly iteration: number },
      hold: typeof Hold.Type,
    ) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const service = yield* serviceOf(hold.heldFor)
        const tries = hold.tries ?? 0
        if (yield* connectivity.answers(service?.url))
          return yield* resumeHeld({ ...step, agentId: hold.heldFor, accountId: hold.account ?? null, model: hold.model ?? null }, false, {
            tries,
          })
        const until = new Date(Date.parse(yield* timestamp) + Duration.toMillis(connectivity.every)).toISOString()
        const waited = yield* sql.withTransaction(
          Effect.gen(function* () {
            const [still] = yield* sql<{ state: string; holdReason: string | null }>`
                SELECT state, hold_reason FROM node_attempts WHERE id = ${step.attemptId}`
            if (still?.state !== 'held' || still.holdReason !== 'agent_unavailable') return false
            yield* change('node_attempts', step.attemptId, {
              output: JSON.stringify({ ...hold, until, offline: true } satisfies typeof Hold.Encoded),
            })
            return true
          }),
        )
        // It waits for the connection now, rather than for a try again: its card says so.
        if (waited && hold.offline !== true) yield* touchCard(step.taskId)
      })

    /**
     * A step that waits on the local cause another task's card asks about (DEV-285): it goes on once the cause is gone,
     * as the checkout shows, or once that card is answered, by the person or the coordinator; else it looks again a
     * while later.
     */
    const afterCause = (
      step: {
        readonly taskId: string
        readonly projectId: string
        readonly attemptId: string
        readonly nodeKey: string
        readonly iteration: number
      },
      hold: typeof Hold.Type,
      local: NonNullable<typeof Hold.Type.local>,
    ) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const gone = yield* causeGone(local.key, local.path)
        const [card] = yield* sql<{ id: string }>`
            SELECT id FROM attention_requests WHERE project_id = ${step.projectId} AND kind = 'stuck' AND state = 'open'
              AND json_extract(payload, '$.cause.key') = ${local.key} LIMIT 1`
        if (gone || card === undefined)
          return yield* resumeHeld({ ...step, agentId: hold.heldFor, accountId: hold.account ?? null, model: hold.model ?? null }, false, {
            tries: 0,
            local: true,
          })
        const until = new Date(Date.parse(yield* timestamp) + Duration.toMillis(connectivity.every)).toISOString()
        yield* sql.withTransaction(
          Effect.gen(function* () {
            const [still] = yield* sql<{ state: string; holdReason: string | null }>`
                SELECT state, hold_reason FROM node_attempts WHERE id = ${step.attemptId}`
            if (still?.state !== 'held' || still.holdReason !== 'agent_unavailable') return
            yield* change('node_attempts', step.attemptId, { output: JSON.stringify({ ...hold, until } satisfies typeof Hold.Encoded) })
          }),
        )
      })

    /* When each card for a local cause was last looked at, so the checkout is looked at as often as a lost connection is. */
    const causeLooked = new Map<string, number>()

    /**
     * A card for a local cause whose path is no longer in the way, such as the stray file someone removed: the step is
     * tried again on its agent, as its card's "Try again" would, and the thread says so (DEV-285).
     */
    const lookAtCause = (card: { readonly id: string; readonly agentId: string; readonly key: string; readonly path: string }) =>
      Effect.gen(function* () {
        causeLooked.set(card.id, yield* Clock.currentTimeMillis)
        if (!(yield* causeGone(card.key, card.path))) return
        yield* answerStuck({
          envelope: yield* envelope('attention.answer_stuck', { attentionId: card.id, causeGone: true }, undefined, instance.systemId),
          attentionId: card.id,
          answer: { kind: 'retry', agentId: card.agentId },
        })
      })

    /**
     * A message that waited for an agent's reset goes to it then: to its session, or, after a restart, to one started for it as
     * the last was, on the model and effort the person picked.
     */
    const deliverWaiting = (waiting: { readonly threadId: string; readonly agentId: string }) =>
      Effect.gen(function* () {
        const live = yield* sessions.running(waiting.threadId)
        if (Option.isNone(live)) return void (yield* sessions.startLast(waiting.threadId))
        // Another agent the person picked since has the message already.
        if (live.value.agentId === waiting.agentId) yield* sessions.wake(waiting.threadId)
      })

    /*
     * Stand-ins whose lead couldn't be queued back just now (it was being handed over, or stopping): each waits a while
     * before the next try, so the loop never spins on it.
     */
    const notYetBack = new Map<string, number>()

    /**
     * The lead a stand-in stands in for is back (its usage, or the step it failed over): it leads the thread again from its
     * next turn, queued in one move with the checks that nothing newer was chosen (Sessions' `giveBack`), and the thread says
     * so as it takes over. Until it has, the stand-in stays one, so a stop, a restart or a lead that couldn't start tries again.
     */
    const giveBack = (one: { readonly sessionId: string; readonly threadId: string }) =>
      Effect.gen(function* () {
        if (yield* sessions.giveBack(one)) return void notYetBack.delete(one.sessionId)
        notYetBack.set(one.sessionId, (yield* Clock.currentTimeMillis) + Duration.toMillis(Duration.seconds(30)))
      })

    /* The turns whose waiting message was given back this launch, so one that fails again waits for its own reset. */
    const given = new Set<string>()

    /* What waited for a usage limit and couldn't go on at its reset, each waiting a while before it is tried again. */
    const tries = backoff()

    /** At most how long between two looks at what can't be read. */
    const UNREAD_AT_MOST = 15 * 60_000
    /** How long a wait past its deadline is still looked at while it can't be read, before the person is asked. */
    const READ_WITHIN = 60 * 60_000

    /** Polls only while the hold is still the one read. Host I/O is always outside the transaction. */
    const pollExternal = (
      step: { taskId: string; attemptId: string; nodeKey: string; iteration: number; output: string },
      wait: ExternalWait,
    ) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const current = yield* currentRun(step.taskId)
        if (current === undefined) return
        const live = yield* sessions.running(current.threadId)
        const now = yield* Clock.currentTimeMillis
        const stillHeld = Effect.gen(function* () {
          if (wait.wordsRead !== undefined && (yield* toldByPerson(current.threadId)).total !== wait.wordsRead) return false
          const [still] = yield* sql<{
            state: string
            output: string | null
          }>`SELECT state, output FROM node_attempts WHERE id = ${step.attemptId}`
          return still?.state === 'held' && still.output === step.output && (yield* going(current))
        })
        const keep = (after: ExternalWait) =>
          sql.withTransaction(
            Effect.gen(function* () {
              if (!(yield* stillHeld)) return
              yield* change('node_attempts', step.attemptId, { output: JSON.stringify({ externalWait: after }) })
              yield* touchCard(current.taskId)
            }),
          )
        // The tool records the wait in its turn. Never start another turn before that one has yielded.
        if (Option.isSome(live) && live.value.turnRunning) return yield* keep({ ...wait, nextCheck: waitTime(now + 1000) })
        const info: StuckInfo = {
          step: stepOf(step.nodeKey),
          why: 'waiting_on_person',
          detail: null,
          agentId: Option.isSome(live) ? live.value.agentId : (yield* lastLead(current)).agentId,
          round: step.iteration,
          open: 0,
        }
        const needsPerson = (detail: string) =>
          sql.withTransaction(
            Effect.gen(function* () {
              if (yield* stillHeld) yield* stuck(current, { id: step.attemptId }, { ...info, detail })
            }),
          )
        // An any-mode timer is independent of a code host's retry time. Once due, it needs no host read at all.
        const timeReached =
          wait.mode === 'any' && wait.conditions.some((one) => one.target.kind === 'time' && Date.parse(one.target.at) <= now)
        const observations = yield* Effect.forEach(wait.conditions, (one) =>
          (timeReached && one.target.kind !== 'time' ? Effect.succeed<Observation>({ met: false }) : observeExternal(one)).pipe(
            Effect.map((observed): Observation => observed),
            Effect.catch((error) => {
              const message =
                error instanceof ConnectorFailed || error instanceof ToolRefused
                  ? error.message
                  : error instanceof NotFound || error instanceof NotConnected
                    ? 'The saved connection is no longer available.'
                    : 'The code host could not be read.'
              const blocked =
                error instanceof ToolRefused ||
                error instanceof NotFound ||
                error instanceof NotConnected ||
                (error instanceof ConnectorFailed && ['unauthorized', 'forbidden', 'not_found'].includes(error.reason))
              return Effect.succeed<Observation>({
                met: false,
                error: message,
                ...(blocked
                  ? { blocked: `The wait cannot read its target: ${message}. Restore access or tell the lead what to do instead.` }
                  : {}),
                ...(error instanceof ConnectorFailed && error.retryAt !== undefined ? { retryAt: error.retryAt } : {}),
              })
            }),
          ),
        )
        const outcome = waitOutcome(wait.mode, observations)
        if (outcome === 'blocked')
          return yield* needsPerson(
            observations.find((one) => one.blocked !== undefined)?.blocked ?? `The wait cannot continue: ${wait.reason}.`,
          )
        if (outcome === 'waiting') {
          const errors = observations.flatMap((one) => (one.error === undefined ? [] : [one.error]))
          const error = errors.length === 0 ? null : errors.join('; ').slice(0, 1000)
          const late = now >= Date.parse(wait.deadline)
          const unread = late && undecided(wait.mode, observations)
          // Expired only as what it waits for was just seen not to be so: the computer may have slept, or Althar been closed,
          // as it came to be, and a time within the wait was reached.
          if (late && !unread)
            return yield* needsPerson(
              `Wait expired: ${wait.reason}. Check what is blocking it, then tell the lead whether to keep waiting or change the task.${error === null ? '' : ` Last check: ${error}`}`,
            )
          // One that can't be read past its deadline is looked at for an hour more: a computer that just woke has no network yet.
          // The hour starts over where Althar slept through its next look.
          const slept = now - Date.parse(wait.nextCheck) > UNREAD_AT_MOST
          const unreadSince = wait.unreadSince === undefined || slept ? now : Date.parse(wait.unreadSince)
          if (unread && now >= unreadSince + READ_WITHIN)
            return yield* needsPerson(
              `Wait over, but Althar couldn’t read whether it was met: ${wait.reason}. Check it, then tell the lead whether to go on, keep waiting or change the task.${error === null ? '' : ` Last check: ${error}`}`,
            )
          const failures = errors.length === 0 ? 0 : wait.failures + 1
          const delay = errors.length === 0 ? externalEvery : Math.min(UNREAD_AT_MOST, externalEvery * 2 ** Math.min(failures, 8))
          const remote = wait.conditions.some((one) => one.target.kind !== 'time')
          const times = wait.conditions.flatMap((one) =>
            one.target.kind === 'time' && Date.parse(one.target.at) > now ? [Date.parse(one.target.at)] : [],
          )
          const retryAt = Math.max(
            0,
            ...observations.map((one) => (one.retryAt === undefined ? 0 : Date.parse(one.retryAt))).filter(Number.isFinite),
          )
          const remoteReady = wait.conditions.every((one, index) => one.target.kind === 'time' || observations[index]?.met === true)
          const due = Math.min(
            unread ? unreadSince + READ_WITHIN : Date.parse(wait.deadline),
            ...(remote ? [Math.max(now + delay, retryAt)] : []),
            ...(wait.mode === 'any' || remoteReady ? times : []),
          )
          yield* keep({
            ...wait,
            conditions: wait.conditions.map((one, index) => ({
              ...one,
              seen: observations[index]?.seen ?? one.seen,
              met: observations[index]?.met ?? false,
            })),
            ...(unread ? { unreadSince: waitTime(unreadSince) } : {}),
            lastCheck: waitTime(now),
            nextCheck: waitTime(due),
            failures,
            error,
          })
          return
        }
        const note = `Carry on with the task from where it stands. The external wait resolved: ${wait.reason}\n${observations.flatMap((one) => (one.summary === undefined ? [] : [one.summary])).join('\n')}\nCarry on toward the task’s goal. Read current host state before writing; this wake-up does not approve any push or merge, and an uncertain earlier write must be checked before retrying.`
        // Althar's words for the lead, not the person's: it reads them quietly, and the thread says the wait is over in a line.
        const answer = { kind: 'tell' as const, note, quiet: true }
        const take = (room: boolean) =>
          sql.withTransaction(
            Effect.gen(function* () {
              if (!(yield* stillHeld)) return false
              // The notice is durable even if Althar stops between admitting the step and delivering its next turn.
              yield* addItem({ projectId: current.projectId, threadId: current.threadId }, 'notice', {
                source: 'runtime',
                severity: 'info',
                title: `Done waiting: ${wait.reason}`,
              })
              if (!room) {
                yield* waitForPlace(current, step.attemptId, { how: 'answered', info, answer })
                return false
              }
              const revision = yield* moveAttempt(step.attemptId, {
                to: 'admitted',
                set: { holdReason: null, output: JSON.stringify({ externalResume: note }) },
                by: 'runRecovery.pollExternal',
              })
              yield* fact({
                projectId: current.projectId,
                aggregateType: 'node_attempt',
                aggregateId: step.attemptId,
                revision,
                type: 'node_attempt.external_ready',
                actorId: instance.systemId,
              })
              return true
            }),
          )
        const resuming = yield* envelope('thread.send', { threadId: current.threadId, externalWait: step.attemptId })
        yield* busy.enter(step.taskId, take, {
          order: 'underway',
          next: (taken) =>
            !taken
              ? Effect.void
              : provide(
                  carryOn(current, step.attemptId, info, answer, resuming, undefined, undefined, undefined, 'underway').pipe(
                    Effect.catchCause((cause) =>
                      Cause.hasInterruptsOnly(cause)
                        ? Effect.interrupt
                        : refusedOr(
                            cause,
                            stuck(current, { id: step.attemptId }, { ...info, why: 'failed_to_start', detail: summarize(cause) || null }),
                          ),
                    ),
                  ),
                ),
        })
        yield* touchCard(current.taskId)
      })

    /**
     * A look that kept nothing of its step's wait, the person's words being on their way to releasing it, say, left it due as it
     * was: it is looked at again a while later, never at once, so the loop goes on with the rest.
     */
    const restUnkept = (step: { attemptId: string; output: string }) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const [same] = yield* sql<{ id: string }>`
          SELECT id FROM node_attempts WHERE id = ${step.attemptId} AND state = 'held' AND hold_reason = 'external' AND output = ${step.output}`
        if (same !== undefined) tries.rest(step.attemptId, (yield* Clock.currentTimeMillis) + externalEvery)
      })

    /*
     * What waits for a usage limit to reset runs again then, the soonest
     * first, or sooner if something new waits; after a restart too. A step
     * held for it, and what the person said to the coordinator or a lead
     * outside a step. Each is its own: one whose hold can't be read is left
     * out, and one that can't go on waits a while, as the rest go on.
     */
    const holds = Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      for (;;) {
        const held = yield* sql<{
          taskId: string
          projectId: string
          attemptId: string
          nodeKey: string
          iteration: number
          output: string
          holdReason: string
        }>`
            SELECT r.task_id, r.project_id, a.id AS attempt_id, n.node_key, n.iteration, a.output, a.hold_reason
            FROM runs r JOIN workflow_executions e ON e.run_id = r.id JOIN nodes n ON n.execution_id = e.id
            JOIN node_attempts a ON a.node_id = n.id
            JOIN tasks k ON k.id = r.task_id JOIN projects p ON p.id = r.project_id
            WHERE r.state = 'running' AND a.state = 'held' AND a.hold_reason IN ('usage_limit', 'agent_unavailable', 'external')
              AND k.state IN ('draft', 'open') AND p.archived_at IS NULL`
        // Offline, nothing waiting for the connection is due: the computer coming back says so.
        const online = yield* connectivity.online
        // Any retained input waits where the thread's last turn reached the limit, outside a step, including quiet news. None
        // where the person stopped it since, or stopped the one that was to take it over as it started.
        const messages = yield* sql<{ threadId: string; turnId: string; agentId: string; accountId: string | null }>`
            SELECT t.id AS thread_id, d.id AS turn_id, s.agent_id, s.account_id FROM threads t
            JOIN turn_deliveries d ON d.id = (SELECT id FROM turn_deliveries WHERE thread_id = t.id ORDER BY requested_at DESC LIMIT 1)
            JOIN provider_sessions s ON s.id = d.provider_session_id
            WHERE t.kind IN ('coordinator', 'task') AND d.error_class = 'usage_limit'
              AND NOT EXISTS (SELECT 1 FROM record_events f
                WHERE f.aggregate_type = 'provider_session'
                  AND f.aggregate_id = (SELECT latest.id FROM provider_sessions latest WHERE latest.thread_id = t.id
                  ORDER BY (SELECT max(owner.sequence) FROM record_events owner WHERE owner.aggregate_type = 'provider_session' AND owner.aggregate_id = latest.id) DESC,
                    latest.started_at DESC, latest.rowid DESC LIMIT 1)
                  AND ((f.type = 'provider_session.stop_requested'
                      AND json_extract(f.payload, '$.state', '$.reason') IN ('["completed","stopped"]', '["completed","settled"]'))
                    OR (f.type = 'provider_session.failed' AND json_extract(f.payload, '$.stopped') = 1)))
              AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.task_id = t.task_id AND r.state IN ('running', 'suspended'))
              AND NOT EXISTS (SELECT 1 FROM tasks k WHERE k.id = t.task_id AND k.state IN ('done', 'abandoned'))
              AND EXISTS (SELECT 1 FROM user_inputs i
                WHERE i.thread_id = t.id AND i.state IN ('queued', 'noted') AND NOT ${sql.unsafe(stoppedIn('i'))})`
        const due: Array<{ readonly key: string; readonly at: number; readonly run: Effect.Effect<void, unknown, Store> }> = []
        for (const step of held) {
          if (step.holdReason === 'external') {
            const wait = externalWaitOf(step.output)
            if (wait === undefined) {
              const current = yield* currentRun(step.taskId)
              if (current !== undefined)
                yield* stuck(
                  current,
                  { id: step.attemptId },
                  {
                    step: stepOf(step.nodeKey),
                    why: 'waiting_on_person',
                    detail: 'The saved wait could not be read. Tell the lead what it should wait for again.',
                    agentId: (yield* lastLead(current)).agentId,
                    round: step.iteration,
                    open: 0,
                  },
                )
              continue
            }
            due.push({
              key: step.attemptId,
              at: Date.parse(wait.nextCheck),
              run: Effect.andThen(pollExternal(step, wait), restUnkept(step)),
            })
            continue
          }
          const hold = yield* decodeHold(step.output).pipe(contained('Runs.held', () => undefined))
          if (hold === undefined) continue
          const connection = step.holdReason === 'agent_unavailable'
          // Waiting on a local cause, whatever the connection: looked at again when it is due.
          if (connection && hold.local !== undefined) {
            due.push({ key: step.attemptId, at: Date.parse(hold.until), run: afterCause(step, hold, hold.local) })
            continue
          }
          if (connection && !online) continue
          // Waiting for a reset, it goes on at once if its agent's account is not out of usage any more: the person reset it,
          // or a fresh reading shows room (Limits). A new step held for being nearly out waits for its time. Held for an agent the
          // person turned off since, it goes on at once, where its work goes now (`route`). One held only while another agent takes
          // it over, its hold saying no why, waits for its time whatever comes: that one has it.
          const back =
            !connection &&
            hold.why !== undefined &&
            ((yield* isAgentOff(hold.heldFor).pipe(contained('Runs.held', () => false))) ||
              (hold.left === undefined &&
                Option.isNone(
                  yield* (hold.account != null ? limits.outAccount(hold.account) : limits.out(hold.heldFor, step.projectId)).pipe(
                    contained('Runs.held', () =>
                      Option.some<Out>({ agentId: hold.heldFor, accountId: '', resetsAt: null, until: hold.until }),
                    ),
                  ),
                )))
          due.push({
            key: step.attemptId,
            at: back ? 0 : Date.parse(hold.until),
            run: connection
              ? backOnline(step, hold)
              : resumeHeld({ ...step, agentId: hold.heldFor, accountId: hold.account ?? null, model: hold.model ?? null }),
          })
        }
        for (const message of messages) {
          if (given.has(message.turnId)) continue
          // One whose agent's limit can't be read waits, left out until it can be.
          const out = yield* (message.accountId === null ? limits.out(message.agentId) : limits.outAccount(message.accountId)).pipe(
            contained('Runs.held', () => undefined),
          )
          if (out === undefined) continue
          // Waiting on an agent the person turned off since, it goes now: its start goes where its work goes (`route`).
          const off = yield* isAgentOff(message.agentId).pipe(contained('Runs.held', () => false))
          due.push({
            key: message.turnId,
            at: Option.isSome(out) && !off ? Date.parse(out.value.until) : 0,
            // Only once it went: an agent that couldn't start is tried again a while later, as `tries` has it.
            run: Effect.andThen(
              deliverWaiting(message),
              Effect.sync(() => given.add(message.turnId)),
            ),
          })
        }
        // A card for a local cause whose path the checkout can show: looked at now and then, and tried again once it's gone.
        const causes = yield* sql<{ id: string; createdAt: string; agentId: string | null; key: string | null; path: string | null }>`
            SELECT id, created_at, json_extract(payload, '$.agentId') AS agent_id, json_extract(payload, '$.cause.key') AS key,
              json_extract(payload, '$.cause.path') AS path
            FROM attention_requests WHERE kind = 'stuck' AND state = 'open' AND json_extract(payload, '$.why') = 'local_cause'
              AND json_extract(payload, '$.cause.path') IS NOT NULL`
        for (const card of causes)
          if (card.agentId !== null && card.key !== null && card.path !== null && causeKnown(card.key))
            due.push({
              key: `cause:${card.id}`,
              // One just asked about was in the way as it was asked: first looked at a while later.
              at: (causeLooked.get(card.id) ?? Date.parse(card.createdAt)) + Duration.toMillis(connectivity.every),
              run: lookAtCause({ id: card.id, agentId: card.agentId, key: card.key, path: card.path }),
            })
        for (const id of causeLooked.keys()) if (!causes.some((card) => card.id === id)) causeLooked.delete(id)
        // A lead standing in for the one a usage limit stopped gives the thread back once that one has usage again (sessions/standIn.ts).
        const standing = yield* sql<{ sessionId: string; threadId: string; projectId: ProjectId }>`
            SELECT s.id AS session_id, s.thread_id, s.project_id FROM provider_sessions s
            JOIN threads t ON t.id = s.thread_id
            WHERE s.state IN ('active', 'waiting_approval') AND t.kind IN ('coordinator', 'task')
              AND EXISTS (SELECT 1 FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id
                AND f.type = 'provider_session.starting' AND json_extract(f.payload, '$.standsIn') IS NOT NULL)`
        for (const one of standing) {
          // Queued back already, it waits for its next turn; one that couldn't start comes back here with its choice cleared.
          const live = yield* sessions.running(one.threadId)
          if (Option.isNone(live) || live.value.sessionId !== one.sessionId || live.value.stopping || live.value.nextLead !== undefined)
            continue
          const standsIn = yield* standInOf(one.sessionId, limits.sameModel).pipe(contained('Runs.held', () => Option.none()))
          if (Option.isNone(standsIn)) continue
          const at = yield* whenBack(standsIn.value, (given) => limits.spent(given, one.projectId)).pipe(
            contained('Runs.held', () => Option.none<number>()),
          )
          if (Option.isNone(at)) continue
          due.push({ key: one.sessionId, at: Math.max(at.value, notYetBack.get(one.sessionId) ?? 0), run: giveBack(one) })
        }
        for (const sessionId of notYetBack.keys()) if (!standing.some((one) => one.sessionId === sessionId)) notYetBack.delete(sessionId)
        // A turn given back that no longer waits, its thread's latest turn now another, never waits again.
        const waitingTurns = new Set(messages.map((message) => message.turnId))
        for (const turnId of given) if (!waitingTurns.has(turnId)) given.delete(turnId)
        const next = due.map((one) => ({ ...one, at: Math.max(one.at, tries.until(one.key)) })).toSorted((a, b) => a.at - b.at)[0]
        if (next === undefined) {
          yield* Queue.take(holdsChanged)
          continue
        }
        if (next.at > (yield* Clock.currentTimeMillis)) {
          // By the wall clock: a reset that came while the computer slept is seen as it wakes.
          yield* Effect.raceFirst(Queue.take(holdsChanged), wallWait().until(next.at))
          continue
        }
        yield* tries.attempt(next.key, 'Runs.resume', next.run)
      }
    })

    return {
      answerStuck,
      answered,
      readAnswer,
      carryOn,
      carryOnAfterRestart,
      keepWords,
      sayRestarted,
      handOverHeld,
      holds,
      interrupted,
      resume,
      resumeHeld,
      resumeLead,
      soonAgain,
      startAgain,
    }
  })
