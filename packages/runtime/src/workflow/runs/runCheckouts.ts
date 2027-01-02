import type { CheckoutAnswer, CheckoutAsk, CheckoutWait, WorksIn } from '@althar/contracts'
import { type ActorId, type CommandEnvelope, Ids, type ProjectId, newId } from '@althar/domain'
import type { Ledger, RevisionConflict, RowNotFound } from '@althar/persistence-sqlite'
import { Cause, Deferred, Duration, Effect, Exit, Option, Queue, type Schema } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient, type SqlError } from 'effect/sql'
import { moveAttention, openAttention } from '../../store/records/attentionRequests'
import type { Busy } from '../busy/busy'
import { touchCard } from '../../store/threads/cards'
import type { Changes } from '../changes/changes'
import { RuntimeConfig } from '../../store/instance/config'
import { envelope } from '../../store/records/envelope'
import { AttentionClosed, NotFound, NothingToWaitFor } from '../../kit/errors/errors'
import type { InstanceInfo } from '../../store/instance/instance'
import {
  type CheckoutConsent,
  type CheckoutSeen,
  type MoveConsent,
  type Moved,
  type Spot,
  checkoutsHeld,
  dropMove,
  giveBackSpot,
  leaveCheckouts,
  moveToLocal,
  moveToWorktree,
  movesWaiting,
  place,
  settledHolding,
  spotsOf,
  tasksHolding,
  waitMove,
} from '../../workspace/worktrees/local'
import { moveAttempt } from '../../store/records/nodeAttempts'
import type { PlanParameters, PlanStep, TaskEnd } from '../../store/plans/parameters'
import { change, fact, timestamp } from '../../store/records/records'
import {
  type CheckoutHold,
  everLed,
  type PickedLead,
  type Place,
  planWaits,
  type RunRow,
  type Store,
  type StuckInfo,
  waitingOf,
} from './runRecords'
import type { Sessions } from '../../sessions/sessions'
import { setUpOf, Setups } from '../../workspace/launches/setups'
import { localRefusal, makeTaskPlaces, placementRefused, placesWaiting } from '../../workspace/workers/taskPlaces'
import { summarize, toolRefusalWords, words } from '../../store/words/words'
import { ToolRefused } from '../../kit/errors/toolErrors'
import { addItem } from '../../store/threads/threads'
import { saidOf } from '../../kit/errors/errorCodes'

/** Why a change didn't move to the branch it was asked to work toward, for the person: a refusal's own words, else git's or the host's. */
const whyNot = (cause: Cause.Cause<unknown>, slug: string) => {
  const error = Cause.findErrorOption(cause)
  if (Option.isSome(error) && error.value instanceof ToolRefused) return error.value.message
  // One the person can put right, in the window's words for it, without the tool's "Nothing changed for …" before them.
  if (Option.isSome(error) && toolRefusalWords(error.value, slug) !== undefined) return words(error.value, (agentId) => agentId).message
  return summarize(cause) || 'something went wrong in Althar.'
}

interface RunCheckoutsDependencies {
  readonly busy: Busy['Service']
  readonly changes: Changes['Service']
  readonly currentRun: (taskId: string) => Effect.Effect<RunRow | undefined, SqlError.SqlError, SqlClient.SqlClient>
  readonly instance: InstanceInfo
  readonly notYetStopped: Effect.Effect<Set<string>>
  readonly sessions: Sessions['Service']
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
    carriedOn?: boolean,
  ) => Effect.Effect<
    void,
    SqlError.SqlError | Schema.SchemaError | RowNotFound | RevisionConflict,
    SqlClient.SqlClient | SecureRandom.SecureRandom | Ledger
  >
  readonly waitForPlace: (
    run: Pick<RunRow, 'projectId'>,
    attemptId: string,
    place: Place,
    since?: string,
  ) => Effect.Effect<void, SqlError.SqlError | Schema.SchemaError | RowNotFound | RevisionConflict, SqlClient.SqlClient | Ledger>
}

export const makeRunCheckouts = (dependencies: RunCheckoutsDependencies) =>
  Effect.gen(function* () {
    const { busy, changes, currentRun, instance, notYetStopped, sessions, stepsOf, stuck, waitForPlace } = dependencies
    // Moving a task between the workspace and its workers (workspace/workers/taskPlaces.ts): one that waits is tried again with the moves below.
    const places = makeTaskPlaces({ sessions })

    /* ---- Local tasks (ADR-091): a plan's first step takes its checkouts, or waits for them ---- */

    /** Settled tasks' checkouts Althar said stay on their branch, by folder: said once a launch. */
    const toldStays = new Set<string>()

    const toldOnce = (spot: Spot) => {
      if (toldStays.has(spot.id)) return true
      toldStays.add(spot.id)
      return false
    }

    const checkoutWakes = yield* Queue.sliding<void>(1)

    const checkoutsEvery = (yield* RuntimeConfig).local?.every ?? Duration.seconds(5)

    const worksInOf = (run: Pick<RunRow, 'parameters'>): WorksIn =>
      (JSON.parse(run.parameters) as { worksIn?: WorksIn }).worksIn ?? 'worktree'

    /** Holds a first step for its checkout, with what it waits for: inside the caller's transaction. */
    const holdForCheckout = (run: RunRow, attemptId: string, hold: CheckoutHold) =>
      Effect.gen(function* () {
        const revision = yield* moveAttempt(attemptId, {
          to: 'held',
          set: { holdReason: 'checkout', output: JSON.stringify(hold) },
          by: 'runCheckouts.holdForCheckout',
        })
        yield* fact({
          projectId: run.projectId,
          aggregateType: 'node_attempt',
          aggregateId: attemptId,
          revision,
          type: 'node_attempt.held',
          payload: { reason: 'checkout', waits: hold.waits ?? null },
          actorId: instance.systemId,
        })
      })

    /** Asks the person about a checkout before the task takes it, once, keeping what was seen, which the answer holds for: inside the caller's transaction. */
    const askCheckout = (run: RunRow, attemptId: string, ask: CheckoutAsk, seen: CheckoutSeen) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const [open] = yield* sql<{ id: string }>`
            SELECT id FROM attention_requests WHERE task_id = ${run.taskId} AND kind = 'checkout' AND state = 'open'`
        if (open !== undefined) return
        const id = yield* newId(Ids.attentionRequest)
        yield* openAttention(
          {
            id,
            projectId: run.projectId,
            taskId: run.taskId,
            nodeAttemptId: attemptId,
            kind: 'checkout',
            addresseeActorId: instance.personId,
            payload: JSON.stringify({ ...ask, seen }),
            createdAt: yield* timestamp,
          },
          'RunCheckouts.askCheckout',
        )
        yield* fact({
          projectId: run.projectId,
          aggregateType: 'attention_request',
          aggregateId: id,
          revision: 1,
          type: 'attention_request.opened',
          payload: ask,
          actorId: instance.systemId,
        })
      })

    /**
     * Places a plan's first step where its plan says it works, before its
     * lead starts (workspace/worktrees/local.ts): true where it is. Otherwise it is held for its
     * checkout, freeing its place among the agents at work, with what it
     * waits for, or asking the person; and it is looked at again
     * (`lookAtCheckouts`). A worktree that can't be made leaves the step
     * needing the person, as a lead that can't start does. The `lead` picked
     * for it, where not the plan's, is kept with what it waits for; `carriedOn`
     * says it needed the person and was let go on, so it asks them anew.
     */
    const placeFirst = (
      run: RunRow,
      attemptId: string,
      {
        hold,
        lead,
        carriedOn,
      }: { readonly hold?: CheckoutHold; readonly lead?: PickedLead | undefined; readonly carriedOn?: boolean } = {},
    ) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const placed = yield* Effect.exit(place(run.taskId, worksInOf(run), hold?.consents ?? [], toldOnce, notYetStopped))
        if (placed._tag === 'Failure') {
          const { implement } = yield* stepsOf(run)
          yield* stuck(
            run,
            { id: attemptId },
            {
              step: 'implement',
              why: 'failed_to_start',
              detail: summarize(placed.cause) || null,
              agentId: lead?.agentId ?? implement?.agentId ?? null,
              ...(lead?.model == null ? {} : { model: lead.model }),
              ...(lead?.effort == null ? {} : { effort: lead.effort }),
              round: 0,
              open: 0,
            },
            carriedOn,
          )
          return false
        }
        const where = placed.value
        if (where.kind === 'ready') return true
        const waits: CheckoutWait | undefined =
          where.kind === 'taken'
            ? { why: 'taken', by: where.by }
            : where.kind === 'changes'
              ? { why: 'changes', repository: where.repository, ...(where.midway === undefined ? {} : { midway: where.midway }) }
              : where.kind === 'overwrites'
                ? { why: 'changes', repository: where.repository, overwrites: where.files }
                : undefined
        const next: CheckoutHold = {
          place: { how: 'start', ...(lead === undefined ? {} : { lead }) },
          since: hold?.since ?? (yield* timestamp),
          ...(hold?.consents === undefined ? {} : { consents: hold.consents }),
          ...(waits === undefined ? {} : { waits }),
        }
        const changed = yield* sql.withTransaction(
          Effect.gen(function* () {
            const [now] = yield* sql<{ state: string; holdReason: string | null; output: string | null }>`
                SELECT state, hold_reason, output FROM node_attempts WHERE id = ${attemptId}`
            const held = now?.state === 'held' && now.holdReason === 'checkout'
            // Carried on after it stopped before it was placed, it may wait on the person, or run again already.
            if (now === undefined || (!['admitted', 'waiting_attention', 'running'].includes(now.state) && !held)) return false
            if (held && now.output === JSON.stringify(next) && where.kind !== 'asks') return false
            yield* holdForCheckout(run, attemptId, next)
            if (where.kind === 'asks') yield* askCheckout(run, attemptId, where.ask, where.seen)
            return true
          }),
        )
        if (changed) {
          yield* touchCard(run.taskId)
          // The place among the agents at work it had is another's meanwhile.
          yield* busy.wake
        }
        return false
      })

    /**
     * Places a step carried on (answered, resumed, or let go on) whose task was never placed, as where its folder couldn't be
     * made, or it was stopped while it waited for its checkout: its lead never starts in the person's checkout as it is. True
     * where it is placed; else it waits for its checkout, or on the person, as a first step does.
     */
    const placeAgain = (run: RunRow, attemptId: string, lead?: PickedLead) =>
      Effect.gen(function* () {
        // Once an agent was on a step of the run, its folder is where its work is, wherever its plan said, and moves with it.
        const led = yield* everLed(run.executionId)
        const unplaced = (yield* spotsOf(run.taskId)).some(
          (spot) => spot.kind === 'checkout' && (spot.state === 'preparing' || (!led && spot.state === 'ready')),
        )
        if (!unplaced) return true
        const placed = yield* placeFirst(run, attemptId, { lead, carriedOn: true })
        yield* Queue.offer(checkoutWakes, undefined)
        return placed
      })

    /** A first step held for its checkout, looked at again: placed now, it waits for a place among the agents at work, as any first step. */
    const lookAgain = (row: { readonly taskId: string; readonly attemptId: string; readonly output: string | null }) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const current = yield* currentRun(row.taskId)
        if (current === undefined) return
        const hold = waitingOf(row.output, yield* timestamp) as CheckoutHold
        const lead = hold.place.how === 'start' ? hold.place.lead : undefined
        if (!(yield* placeFirst(current, row.attemptId, { hold, lead }))) return
        const moved = yield* sql.withTransaction(
          Effect.gen(function* () {
            const [still] = yield* sql<{ state: string; holdReason: string | null }>`
                SELECT state, hold_reason FROM node_attempts WHERE id = ${row.attemptId}`
            if (still?.state !== 'held' || still.holdReason !== 'checkout') return false
            // From when it began waiting, so it keeps its place in the line.
            yield* waitForPlace(current, row.attemptId, { how: 'start', ...(lead === undefined ? {} : { lead }) }, hold.since)
            return true
          }),
        )
        if (moved) {
          yield* touchCard(row.taskId)
          yield* busy.wake
        }
      })

    /** Whether a task's first step still waits, its plan moved to a worktree: the checkouts it took are the person's again. */
    const leavesLocal = (taskId: string) =>
      Effect.gen(function* () {
        if (!(yield* planWaits(taskId))) return false
        const run = yield* currentRun(taskId)
        return run !== undefined && worksInOf(run) === 'worktree'
      })

    /**
     * What waits on a checkout, looked at: each checkout a settled task
     * still holds, given back where it can be now, and those a task took that
     * was moved to a worktree while it waited to start; then each first step held
     * for one, with nothing asked of the person, placed again, oldest first.
     * True while any of them is left, or any task holds a checkout here:
     * what is looked at again in a few seconds, as the person commits or a
     * task settles.
     */
    const lookAtCheckouts = Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      // Not while anything of its task is still at work: settling stops it first (workflow/tasks/leftBehind.ts), read again under the checkout's lock.
      const working = yield* notYetStopped
      for (const spot of (yield* settledHolding).filter((one) => !working.has(one.taskId)))
        yield* giveBackSpot(spot, toldOnce, notYetStopped).pipe(
          Effect.catchCause((cause) => Effect.logWarning('Could not give a checkout back', cause)),
        )
      for (const taskId of yield* tasksHolding)
        if (yield* leavesLocal(taskId))
          yield* leaveCheckouts(taskId, leavesLocal(taskId)).pipe(
            Effect.catchCause((cause) => Effect.logWarning('Could not move a task that waits to start out of the checkout', cause)),
          )
      const held = yield* sql<{ taskId: string; attemptId: string; output: string | null }>`
          SELECT r.task_id, a.id AS attempt_id, a.output FROM runs r JOIN workflow_executions e ON e.run_id = r.id
          JOIN nodes n ON n.execution_id = e.id JOIN node_attempts a ON a.node_id = n.id
          JOIN tasks k ON k.id = r.task_id JOIN projects p ON p.id = r.project_id
          WHERE r.state = 'running' AND a.state = 'held' AND a.hold_reason = 'checkout'
            AND k.state IN ('draft', 'open') AND p.archived_at IS NULL
            AND NOT EXISTS (SELECT 1 FROM attention_requests q WHERE q.task_id = r.task_id AND q.kind = 'checkout' AND q.state = 'open')
          ORDER BY a.admitted_at`
      for (const row of held)
        yield* lookAgain(row).pipe(
          Effect.catchCause((cause) => Effect.logWarning('Could not place a task waiting for its checkout', cause)),
        )
      // Moves that wait for a checkout to be free or clean, or for the lead's turn to end, are tried again.
      const moves = yield* movesWaiting
      for (const one of moves)
        yield* moving(one.taskId, one.movingTo, one.change, instance.systemId).pipe(
          Effect.catchCause((cause) => Effect.logWarning('Could not move a task between a worktree and its checkout', cause)),
        )
      // And moves between the workspace and its workers that wait for the lead's turn to end.
      const placing = yield* placesWaiting
      for (const one of placing)
        yield* places
          .place({
            taskId: one.taskId,
            to: one.movingTo.to,
            ...(one.movingTo.lead === undefined ? {} : { lead: one.movingTo.lead }),
            ...(one.movingTo.fromLastTurn === true ? { fromLastTurn: true } : {}),
            retry: true,
            actorId: instance.systemId,
          })
          .pipe(Effect.catchCause((cause) => Effect.logWarning('Could not move a task between the workspace and a worker', cause)))
      return held.length > 0 || moves.length > 0 || placing.length > 0 || (yield* checkoutsHeld)
    })

    /* ---- Pointing a task at another branch to work toward ---- */

    /** Wakes what moves a task asked to work toward another branch: as it is asked. */
    const towardWakes = yield* Queue.sliding<void>(1)

    /**
     * How long a call waits on its move where its lead isn't at work, so it can say how it went: a moment, never git's or the
     * host's slowest. Past it, the thread says.
     */
    const answerWithin = Duration.seconds(15)

    /** What a move toward another branch did. */
    type Retargeted = Effect.Success<ReturnType<Changes['Service']['retarget']>>

    /** The asks here not moved to yet, each change's latest once, with what was asked. */
    const towardsWaiting = Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      return yield* sql<{
        taskId: string
        change: string | null
        towardAsked: string
        ask: string
        threadId: string
        projectId: ProjectId
        slug: string
      }>`
          SELECT DISTINCT w.task_id, w.name AS change, w.toward_asked, w.toward_asked_id AS ask,
            t.id AS thread_id, k.project_id, k.slug
          FROM folders w JOIN tasks k ON k.id = w.task_id JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task'
          WHERE w.device_id = ${instance.deviceId} AND w.toward_asked_id IS NOT NULL`
    })

    /** Changes moved onto a fresh branch whose pull request into the new one hasn't opened yet, as a restart left them. */
    const openingsWaiting = Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      return yield* sql<{ id: string; taskId: string; threadId: string; projectId: ProjectId }>`
          SELECT w.id, w.task_id, t.id AS thread_id, w.project_id FROM folders w
          JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task'
          WHERE w.device_id = ${instance.deviceId} AND w.toward_opening = 1 AND w.toward_asked_id IS NULL`
    })

    /** Asks whose branch was fetched already, by id: once each, as it is asked. */
    const towardChecked = new Set<string>()

    /** Asks a call still waits on, by id: given how the move went, which is said nowhere else then. */
    const leadWaits = new Map<string, Deferred.Deferred<Retargeted, unknown>>()

    /**
     * An ask to work toward another branch, looked at: the branch fetched first, holding nothing, so one its host hasn't got
     * is said while its lead still works; then the change moved there, its lead's turns held from starting until it has, a
     * turn being delivered counting as under way (`holdForMove`, as a move between the workspace and a worker), and another move
     * of the task kept out (`alone`). Whoever asked, its lead too, it never moves under a turn. However that goes, the call
     * that waits on it, or else the task's thread, hears it, and the ask is let go, unless a later one took its place. True
     * while it waits.
     */
    const moveToward = (one: Effect.Success<typeof towardsWaiting>[number]) =>
      Effect.gen(function* () {
        if (!towardChecked.has(one.ask)) {
          const checked = yield* Effect.exit(changes.checkToward(one.taskId, one.change, one.ask))
          if (Exit.isFailure(checked)) return yield* towardDone(one, Exit.failCause(checked.cause))
          towardChecked.add(one.ask)
        }
        const held = yield* sessions.holdForMove(one.threadId)
        if (held === 'turn') return true
        // Committed first, as a work in progress, unless a call waits on it, whose caller can commit it and ask again.
        const commitLeft = !leadWaits.has(one.ask)
        const went = yield* Effect.exit(
          places
            .alone(one.taskId, changes.retarget(one.taskId, one.change, { ask: one.ask, commitLeft, fetched: true }))
            .pipe(Effect.ensuring(held === 'held' ? sessions.moveDone(one.threadId) : Effect.void)),
        )
        // A later ask took its place: that one is moved to next.
        if (Exit.isSuccess(went) && went.value.superseded) {
          towardChecked.delete(one.ask)
          return true
        }
        return yield* towardDone(one, went)
      })

    /**
     * An ask moved to, or given up: let go, unless a later one took its place, and said to the call that waits on it, else in
     * the thread, before its new pull request opens; then a conflict goes to its lead, and the pull request opens.
     */
    const towardDone = (one: Effect.Success<typeof towardsWaiting>[number], went: Exit.Exit<Retargeted, unknown>) =>
      Effect.gen(function* () {
        towardChecked.delete(one.ask)
        yield* changes.towardSettled(one.taskId, one.change, one.ask)
        const waiter = leadWaits.get(one.ask)
        leadWaits.delete(one.ask)
        if (waiter !== undefined) yield* Deferred.done(waiter, went)
        else {
          const where = one.towardAsked === '' ? 'its default branch' : one.towardAsked.replace(/^refs\/heads\//, '')
          const said = (severity: 'info' | 'warning', title: string) =>
            addItem({ projectId: one.projectId, threadId: one.threadId }, 'notice', { source: 'runtime', severity, title })
          if (Exit.isFailure(went)) yield* said('warning', `Didn’t move to work toward ${where}: ${whyNot(went.cause, one.slug)}`)
          else if (went.value.said.length === 0) yield* said('info', `Works toward ${where} already: nothing moved.`)
        }
        if (Exit.isSuccess(went)) yield* followToward(one.taskId, one, went.value, waiter !== undefined)
        yield* touchCard(one.taskId)
        return false
      })

    /** Each ask to work toward another branch, looked at, then each pull request a restart left to open: true while any waits. */
    const lookAtTowards = Effect.gen(function* () {
      let waits = false
      for (const one of yield* towardsWaiting)
        waits =
          (yield* moveToward(one).pipe(
            Effect.catchCause((cause) =>
              Effect.as(Effect.logWarning('Could not move a task toward the branch it was asked to', cause), true),
            ),
          )) || waits
      const openings = yield* openingsWaiting
      for (const taskId of new Set(openings.map((one) => one.taskId))) {
        const ones = openings.filter((one) => one.taskId === taskId)
        const [first] = ones
        if (first !== undefined)
          yield* openToward(
            taskId,
            first,
            ones.map((one) => one.id),
          ).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not open the pull request into the new branch', cause)))
      }
      // An ask made while this round moved another (a plan's choice, a later word) is looked at again in a few seconds.
      return waits || (yield* towardsWaiting).length > 0
    })

    /**
     * The pull request of each change moved onto a fresh branch, opened into the new one, and its mark let go once tried:
     * where it couldn't open, the task's thread says why.
     */
    const openToward = (taskId: string, task: { readonly projectId: ProjectId; readonly threadId: string }, ids: ReadonlyArray<string>) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const [run] = yield* sql<{ id: string }>`
            SELECT id FROM runs WHERE task_id = ${taskId} ORDER BY created_at DESC, rowid DESC LIMIT 1`
        if (run !== undefined) {
          const opened = yield* Effect.exit(changes.publish({ projectId: task.projectId, taskId, runId: run.id, end: 'draft', only: ids }))
          if (Exit.isFailure(opened))
            yield* addItem({ projectId: task.projectId, threadId: task.threadId }, 'notice', {
              source: 'runtime',
              severity: 'warning',
              title: `The pull request into the new branch didn’t open: ${summarize(opened.cause) || 'something went wrong in Althar.'}`,
            })
        }
        for (const id of ids) yield* sql`UPDATE folders SET toward_opening = 0 WHERE id = ${id}`
      })

    /** What follows a change moved toward another branch: a conflict to its lead, where no call heard it, and a new pull request opened. */
    const followToward = (
      taskId: string,
      task: { readonly projectId: ProjectId; readonly threadId: string },
      done: Retargeted,
      heard: boolean,
    ) =>
      Effect.gen(function* () {
        if (done.conflicts.length > 0 && !heard) {
          const body = `The task works toward another branch now (${done.said.join(' ')}) Resolve the conflicts in ${done.conflicts.join(', ')}, then carry on: where a rebase stopped, \`git add\` them and \`git rebase --continue\`.`
          yield* sessions
            .send({
              envelope: yield* envelope('thread.send', { threadId: task.threadId }),
              threadId: task.threadId,
              body,
              quiet: true,
            })
            .pipe(Effect.catchCause((cause) => Effect.logWarning('Could not tell the lead about a conflict on its new target', cause)))
        }
        if (done.opens.length > 0) yield* openToward(taskId, task, done.opens)
      })

    /**
     * Points a task's change at another branch to work toward, at whatever stage it is, answering within moments: the ask
     * is kept, reading nothing of the remote, and moved behind the call (`moveToward`), never under a turn of its lead's,
     * whoever asked. Where its lead is at work, its own word too, it answers at once and the thread says how it went. Where
     * it isn't, the call waits a moment for the move to say how it went, and past that, the thread says. A call that waited
     * for its lead's turn to end, or for git, could outlast its caller, who heard nothing.
     */
    const workToward = (input: {
      readonly taskId: string
      readonly toward: string | null
      readonly change?: string | null
      readonly byLead?: boolean
      readonly actorId?: ActorId
    }): Effect.Effect<ReadonlyArray<string>, unknown, Store> =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const [task] = yield* sql<{ projectId: ProjectId; threadId: string; state: string }>`
            SELECT k.project_id, t.id AS thread_id, k.state FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
            WHERE k.id = ${input.taskId}`
        if (task === undefined) return yield* new NotFound({ kind: 'task', id: input.taskId })
        const asked = yield* changes.askToward(input.taskId, input.toward, input.change ?? null, input.actorId ?? instance.personId)
        // Nothing new asked: what waits is looked at all the same, a pull request a restart left to open among it.
        if (asked === null) return yield* Effect.as(Queue.offer(towardWakes, undefined), [])
        const lead = yield* sessions.running(task.threadId)
        const atWork = Option.isSome(lead) && lead.value.turnRunning
        // Its lead's own word, between its turns (a test's, a call made as its turn ended): a moment's wait says how it went.
        if (input.byLead === true && !atWork) {
          const waiter = yield* Deferred.make<Retargeted, unknown>()
          leadWaits.set(asked.id, waiter)
          yield* Queue.offer(towardWakes, undefined)
          const done = yield* Deferred.await(waiter).pipe(Effect.timeoutOption(answerWithin))
          if (Option.isSome(done)) {
            yield* touchCard(input.taskId)
            return done.value.said
          }
          // Taken up meanwhile, it is a moment from done; else the thread says how it went.
          if (!leadWaits.delete(asked.id)) return (yield* Deferred.await(waiter)).said
        }
        const title = `Moving to work toward ${asked.branch}${atWork ? ` once ${input.byLead === true ? 'your' : 'its lead’s'} turn ends` : ''}.`
        yield* addItem({ projectId: task.projectId, threadId: task.threadId }, 'notice', { source: 'runtime', severity: 'info', title })
        yield* Queue.offer(towardWakes, undefined)
        yield* touchCard(input.taskId)
        return [`${title.slice(0, -1)}: the task’s thread says how it went.`]
      })

    /**
     * Moves a task's change where the person asked, between its lead's turns: its lead in one, the move waits for it to end.
     * Moved, its plan says where it works now, its lead's next turn starts afresh in the new folder, and a new worktree is set
     * up as any is.
     */
    const moving = (
      taskId: string,
      to: 'worktree' | 'checkout',
      change: string | null,
      actorId: ActorId,
      consent?: MoveConsent,
    ): Effect.Effect<Moved, unknown, Store> =>
      // One move of the task at a time, whichever: to Local and to a worker each read where it runs inside it, so they never
      // both pass on one reading and leave it Local and on a worker at once.
      places.alone(taskId, movingNow(taskId, to, change, actorId, consent))

    const movingNow = (
      taskId: string,
      to: 'worktree' | 'checkout',
      change: string | null,
      actorId: ActorId,
      consent?: MoveConsent,
    ): Effect.Effect<Moved, unknown, Store> =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const [thread] = yield* sql<{ id: string; projectId: ProjectId }>`
            SELECT id, project_id FROM threads WHERE task_id = ${taskId} AND kind = 'task'`
        if (thread === undefined) return yield* new NotFound({ kind: 'task', id: taskId })
        // On a worker, its work is in its folder there, and the person's checkout is here: it comes to the home first. A move
        // to Local that waited from before it went there is called off, said once.
        const onWorker = to === 'checkout' ? yield* localRefusal(taskId) : undefined
        if (onWorker !== undefined) {
          const waited = yield* sql<{ one: number }>`
              SELECT 1 AS one FROM folders WHERE task_id = ${taskId} AND moving_to = 'checkout' LIMIT 1`
          if (waited.length > 0) {
            yield* dropMove(taskId)
            yield* addItem({ projectId: thread.projectId, threadId: thread.id }, 'notice', {
              source: 'runtime',
              severity: 'warning',
              title: `Didn’t move to Local: ${saidOf({ _tag: 'PlacementRefused', ...onWorker })}`,
            })
            yield* touchCard(taskId)
          }
          return yield* placementRefused(onWorker)
        }
        const lead = yield* sessions.running(thread.id)
        if (Option.isSome(lead) && lead.value.turnRunning) {
          const why = to === 'checkout' ? 'Moves to Local once its lead’s turn ends.' : 'Moves to a worktree once its lead’s turn ends.'
          yield* waitMove(taskId, change, to, why)
          return { kind: 'waits', why } as Moved
        }
        // One that failed may have moved a folder, or given the checkout back: its lead starts afresh too, where its folder is
        // made again first. Told as soon as it moved, before its plan says so, as that may fail with the folder moved already.
        const moved = yield* (to === 'checkout' ? moveToLocal(taskId, change, consent) : moveToWorktree(taskId, change)).pipe(
          Effect.tapCause(() => sessions.moved(thread.id)),
        )
        if (moved.kind === 'moved') {
          yield* sessions.moved(thread.id)
          yield* sql.withTransaction(moveTo(taskId, to, actorId))
        }
        // A new worktree is set up; so is one torn down to move, which stays after all.
        const undone = yield* sql<{ setup: string | null }>`
            SELECT setup FROM folders WHERE task_id = ${taskId} AND state = 'ready' AND kind IS NULL`
        const stays = moved.kind !== 'moved' && undone.some(({ setup }) => setup !== null && setUpOf(setup) === null)
        if ((to === 'worktree' && moved.kind === 'moved') || stays) yield* (yield* Setups).begin(taskId)
        yield* touchCard(taskId)
        return moved
      })

    /** Where a task's plan and run say it works: as the person's answer moved it. Inside the caller's transaction. */
    const moveTo = (taskId: string, worksIn: WorksIn, actorId: ActorId) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const rows = yield* sql<{ table: 'runs' | 'task_plans'; id: string; projectId: ProjectId; parameters: string }>`
            SELECT 'runs' AS "table", id, project_id, parameters FROM runs WHERE task_id = ${taskId} AND state IN ('running', 'suspended')
            UNION ALL
            SELECT 'task_plans' AS "table", id, project_id, parameters FROM task_plans WHERE task_id = ${taskId} AND state = 'accepted'`
        for (const row of rows) {
          const parameters = JSON.stringify({ ...(JSON.parse(row.parameters) as object), worksIn, worksInWhy: null })
          const revision = yield* change(row.table, row.id, { parameters })
          yield* fact({
            projectId: row.projectId,
            aggregateType: row.table === 'runs' ? 'run' : 'task_plan',
            aggregateId: row.id,
            revision,
            type: row.table === 'runs' ? 'run.plan_changed' : 'task_plan.changed',
            payload: { worksIn },
            actorId,
          })
        }
      })

    const answerCheckout = (input: { readonly envelope: CommandEnvelope; readonly attentionId: string; readonly answer: CheckoutAnswer }) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const { answer } = input
        const call = yield* sql.withTransaction(
          Effect.gen(function* () {
            const [row] = yield* sql<{ projectId: ProjectId; taskId: string; attemptId: string | null; payload: string; state: string }>`
                SELECT project_id, task_id, node_attempt_id AS attempt_id, payload, state FROM attention_requests
                WHERE id = ${input.attentionId} AND kind = 'checkout'`
            if (row === undefined) return yield* new NotFound({ kind: 'attention_request', id: input.attentionId })
            if (row.state !== 'open') return yield* new AttentionClosed({ attentionId: input.attentionId })
            const ask = JSON.parse(row.payload) as CheckoutAsk & { readonly seen?: CheckoutSeen }
            // Only what fits what was asked: waiting is for changes not committed, the branch's two answers for a branch.
            const fits = answer === 'worktree' || (answer === 'wait' ? ask.holdup === 'changes' : ask.holdup === 'branch')
            if (!fits) return yield* new NothingToWaitFor({ attentionId: input.attentionId })
            const revision = yield* moveAttention(input.attentionId, {
              to: 'answered',
              set: { answeredAt: yield* timestamp, payload: JSON.stringify({ ...ask, answer }) },
              by: 'runCheckouts.answerCheckout',
            })
            yield* fact({
              projectId: row.projectId,
              aggregateType: 'attention_request',
              aggregateId: input.attentionId,
              revision,
              type: 'attention_request.answered',
              payload: { answer },
              actorId: input.envelope.actorId,
              commandId: input.envelope.commandId,
            })
            if (answer === 'worktree') yield* moveTo(row.taskId, 'worktree', input.envelope.actorId)
            else if (row.attemptId !== null && ask.seen !== undefined) {
              // For that checkout only, as it was when asked: another, or this one changed since, is asked about again (workspace/worktrees/local.ts).
              const consent: CheckoutConsent = { ...ask.seen, holdup: ask.holdup, answer }
              const [attempt] = yield* sql<{ output: string | null }>`SELECT output FROM node_attempts WHERE id = ${row.attemptId}`
              const hold = waitingOf(attempt?.output ?? null, yield* timestamp) as CheckoutHold
              const consents = [...(hold.consents ?? []).filter((one) => one.spotId !== consent.spotId), consent]
              yield* change('node_attempts', row.attemptId, { output: JSON.stringify({ ...hold, consents }) })
            }
            return row
          }),
        )
        yield* touchCard(call.taskId)
        // Placed again now, as answered.
        yield* Queue.offer(checkoutWakes, undefined)
      })

    return {
      answerCheckout,
      checkoutWakes,
      checkoutsEvery,
      lookAtCheckouts,
      lookAtTowards,
      moving,
      place: places.place,
      placeAgain,
      placeFirst,
      towardWakes,
      workToward,
      worksInOf,
    }
  })
