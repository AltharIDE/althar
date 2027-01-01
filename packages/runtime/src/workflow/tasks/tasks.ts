import { pauseTaskGoal } from '../../sessions/threadGoals'
import { type CommandEnvelope, Ids, newId, type ProjectId, RunState, TaskState, taskLifecycle, transition } from '@althar/domain'
import type { OnePressAction } from '@althar/contracts'
import type { Ledger } from '@althar/persistence-sqlite'
import { Context, Effect, Layer, Option, Schema } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'

import { moveAttention } from '../../store/records/attentionRequests'
import { touchCard } from '../../store/threads/cards'
import { addItem } from '../../store/threads/threads'
import { shelve } from '../../workspace/tasks/scratch'
import { Changes } from '../changes/changes'
import { NotFound, TaskRefused } from '../../kit/errors/errors'
import { bringBack as bringFoldersBack } from '../../workspace/worktrees/bringBack'
import { Instance } from '../../store/instance/instance'
import { makeKeyedLock } from '../../kit/background/keyedLock'
import { answeredIn, issueCardsWaiting, keepWaitsIn, quickIn, quietChat, undraftedIn } from '../../workspace/tasks/kinds'
import { Launches } from '../../workspace/launches/launches'
import { moveAttempt } from '../../store/records/nodeAttempts'
import { Plans } from '../plans/plans'
import { touchQuestion } from '../../policy/permissions/questions'
import { change, fact, timestamp } from '../../store/records/records'
import { repliedAt } from './replied'
import { movePlanFrom } from '../../store/records/planStates'
import { moveTask } from '../../store/records/taskStates'
import { retitleTask } from '../../store/threads/taskTitle'
import { Runs } from '../runs/runs'
import type { Lead } from '../runs/runRecords'
import { moveRun } from '../../store/records/runStates'
import { PlanParameters } from '../../store/plans/parameters'
import { Sessions } from '../../sessions/sessions'
import { LeftBehind } from './leftBehind'
import { reopenedSpot, spotsOf } from '../../workspace/worktrees/local'
import type { RuntimeConfig } from '../../store/instance/config'
import { Setups } from '../../workspace/launches/setups'

/*
 * A task's course as the person steers it (docs/architecture/05, "Task and
 * run lifecycle"): start its plan now, stop it, resume it, abandon it, and
 * reopen it once abandoned. What applies is worked out once, in `actionsOf`,
 * for the task's menu and for the commands alike; a command that no longer
 * applies does nothing, so two presses are one.
 *
 * Stopping suspends the run: the step it was on is cut short, the call a
 * step waited on is withdrawn, and every agent on the task stops. Resuming
 * carries that step on (`Runs.resume`). Abandoning settles the task as it
 * stands: its plan is declined, its calls withdrawn, its run suspended rather
 * than ended, and its agents stop. Its worktree and branch stay where they
 * are, until its folder's wait is up (folderCleanup.ts, ADR-056).
 * Reopening opens it on them again, putting back a worktree whose folder
 * went, removed or by hand, which Althar sets up again (a plain task's that never had a branch
 * with none still, where it started; a review's copy at the head its lead
 * read, set up with nothing): a run that was cut short resumes like a
 * stopped one, a run that passed is ready again, and a plan that never
 * started waits, held. A merged task is done for good, but for commits
 * after its pull requests that are in none yet (ADR-034): the person opens a
 * new pull request for them, from the task, or abandons them, which leaves
 * them out, and it settles without them, merged still. Their branch and
 * worktree stay, as abandoning keeps them, and only what is committed after
 * counts again. Its menu says Abandon for both: the person has one way to
 * take a task off their plate, and Althar keeps a merged one merged.
 */

/** What the person can do to a task as a whole, in its menu's order. `leaveOut` is abandoning a merged task: its menu says Abandon. */
export type TaskAction = 'start' | 'stop' | 'resume' | 'leaveOut' | 'abandon' | 'reopen'

/** Where a task stands, as far as its course goes. */
export interface Standing {
  readonly taskId: string
  readonly projectId: ProjectId
  readonly state: TaskState
  /** Its plan still waiting to start. */
  readonly planId: string | null
  /** Its latest run's state. */
  readonly runState: RunState | null
  /** Its threads: its own, and its steps'. */
  readonly threads: ReadonlyArray<string>
  /** An agent is on one of them, or starting. */
  readonly working: boolean
  /** One of them is mid-turn, or starting: not only there, between turns. */
  readonly busy: boolean
  /**
   * Commits after its last pull request merged or closed, in none yet
   * (ADR-034): read from git, by the caller that has them.
   */
  readonly unshipped?: boolean
  /** Every pull request of it merged, each repository's latest: read from its links, by the caller that has them. */
  readonly merged?: boolean
}

/**
 * What applies where a task stands. Abandoned, reopening. Merged, nothing,
 * but leaving out commits after its pull requests that are in none yet,
 * which put it before the person again, once nothing is at work on it; an
 * open task whose pull requests all merged leaves them out the same way.
 * Otherwise abandoning, always; starting its plan while it waits to start;
 * stopping while its run runs or an agent is on it; resuming while its run is
 * suspended. Leaving out stands in for abandoning, never beside it: the
 * menu says Abandon for either.
 */
export const actionsOf = (
  standing: Pick<Standing, 'state' | 'planId' | 'runState' | 'working' | 'busy' | 'unshipped' | 'merged'>,
): ReadonlyArray<TaskAction> => {
  // Not while a round of work, or an agent's turn, may still add to them.
  const leaves = standing.unshipped === true && standing.runState !== 'running' && !standing.busy
  switch (standing.state) {
    case 'done':
      return leaves ? ['leaveOut'] : []
    case 'abandoned':
      return ['reopen']
    case 'draft':
    case 'open': {
      const actions: Array<TaskAction> = []
      if (standing.planId !== null) actions.push('start')
      if (standing.runState === 'running' || standing.working) actions.push('stop')
      if (standing.runState === 'suspended') actions.push('resume')
      // Merged, with only commits after it to settle, it stays merged: abandoning would say its change never went in.
      actions.push(leaves && standing.merged === true ? 'leaveOut' : 'abandon')
      return actions
    }
  }
}

/** Where a task stands: its state, its plan waiting, its latest run, its threads, and whether an agent is on one. */
export const standingOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const sessions = yield* Sessions
    const [row] = yield* sql<{ projectId: ProjectId; state: string; planId: string | null; runState: string | null; starting: number }>`
      SELECT k.project_id, k.state,
        (SELECT id FROM task_plans WHERE task_id = k.id AND state = 'proposed' ORDER BY proposed_at DESC LIMIT 1) AS plan_id,
        (SELECT state FROM runs WHERE task_id = k.id ORDER BY created_at DESC, rowid DESC LIMIT 1) AS run_state,
        -- An agent on its way: starting, its lead about to be asked about a conflict once it has a place, or a turn of
        -- its lead or reviewer waiting for one (Busy.ts).
        (SELECT count(*) FROM provider_sessions s JOIN threads h ON h.id = s.thread_id
          WHERE h.task_id = k.id AND s.state = 'starting')
        + (SELECT count(*) FROM conflict_resolutions c WHERE c.task_id = k.id AND c.state = 'resolving' AND c.waiting IS NOT NULL)
        + (SELECT count(*) FROM threads h WHERE h.task_id = k.id AND h.waits_for_place IS NOT NULL)
          AS starting
      FROM tasks k WHERE k.id = ${taskId}`
    if (row === undefined) return yield* new NotFound({ kind: 'task', id: taskId })
    const threads = (yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${taskId} ORDER BY created_at`).map(
      (thread) => thread.id,
    )
    const live = yield* Effect.forEach(threads, (threadId) => sessions.running(threadId))
    return {
      taskId,
      projectId: row.projectId,
      // The store keeps only these words (each column refers to its vocabulary), so another is a bug, not an answer.
      state: yield* Effect.orDie(Schema.decodeUnknownEffect(TaskState)(row.state)),
      planId: row.planId,
      runState: row.runState === null ? null : yield* Effect.orDie(Schema.decodeUnknownEffect(RunState)(row.runState)),
      threads,
      working: row.starting > 0 || live.some(Option.isSome),
      busy: row.starting > 0 || live.some((session) => Option.exists(session, (one) => one.turnRunning)),
    } satisfies Standing
  })

/** What a stopped attempt kept of its output (the runtime's own JSON, or none), with the mark that stopping cut it short. */
const stoppedOutput = (output: string | null) =>
  JSON.stringify({ ...(JSON.parse(output ?? '{}') as Readonly<Record<string, unknown>>), stopped: true })

type Store =
  | SqlClient.SqlClient
  | Instance
  | Ledger
  | SecureRandom.SecureRandom
  | Sessions
  | Runs
  | Plans
  | Setups
  | Changes
  | LeftBehind
  | RuntimeConfig

export class Tasks extends Context.Service<
  Tasks,
  {
    /** Stops the task: its run is suspended, the step it was on cut short, and every agent on it stops. */
    stop(input: { readonly envelope: CommandEnvelope; readonly taskId: string }): Effect.Effect<void, unknown>
    /** Carries a stopped task on from the step it was on: with its last lead, or the one given. */
    resume(input: { readonly envelope: CommandEnvelope; readonly taskId: string; readonly lead?: Lead }): Effect.Effect<void, unknown>
    /**
     * Abandons a merged task's commits after its last pull requests that are
     * in none yet, leaving them out: it settles without them, done, and they
     * stay on its branch, in its worktree. Nothing, where it has none, its
     * lead may still add to them, or an open task has a pull request that
     * didn't merge.
     */
    leaveOut(input: { readonly envelope: CommandEnvelope; readonly taskId: string }): Effect.Effect<void, unknown>
    /** Settles the task without its change; its worktree and branch stay. Refused for a merged task. */
    abandon(input: { readonly envelope: CommandEnvelope; readonly taskId: string }): Effect.Effect<void, unknown>
    /** Opens an abandoned task again, on its worktree and branch. Refused for a merged task. */
    reopen(input: { readonly envelope: CommandEnvelope; readonly taskId: string }): Effect.Effect<void, unknown>
    /**
     * Gives the task another title, in any state, and records who did. Its slug, its branch, its worktree's
     * folder and an issue's title stay as they were made; each open pull request Althar opened for it takes the new
     * title, by the project's naming: `now`, saying what became of each, else `later`, in the background, or `none`.
     */
    rename(input: {
      readonly envelope: CommandEnvelope
      readonly taskId: string
      readonly title: string
      readonly follow?: 'now' | 'later' | 'none'
    }): Effect.Effect<ReadonlyArray<string>, unknown>
    /**
     * The person opened the task's screen: when, kept. Seeing a task moves
     * nothing: only the person settles one that finished (`markDone`) or
     * takes it out of Needs you (`keep`).
     */
    see(input: { readonly taskId: string }): Effect.Effect<void, unknown>
    /**
     * The person settled a card in Needs you with one press where it shows
     * (DEV-173): kept, with whether its task went unopened since the card
     * came in, by its call where it is a call's. A call no task waits on
     * isn't kept.
     */
    pressed(input: {
      readonly taskId?: string
      readonly attentionId?: string
      readonly action: OnePressAction
    }): Effect.Effect<void, unknown>
    /**
     * Settles a finished task that isn't a change as Done, as the person
     * said, on its card or to its lead: a quick task whose latest run passed,
     * or a review posted and answered since,
     * or is the round its lead is in, with no pull request, nothing waiting on
     * the person and no plan to start. What its agents left running, such as
     * a page, stops after, in the background, and its agents once their
     * turns end (leftBehind.ts); what wouldn't is said in its thread, and the
     * task is done all the same. Writing to its lead later opens it again
     * (ADR-034), and starts it again. With `clear`, the person's own press
     * on an aside (its pill's ×, or Done on it): one on Scratch settles
     * whatever it stands at, what waits on the person withdrawn. A lead's
     * or the coordinator's `settle_task` never clears so. Whether it settled.
     */
    markDone(input: {
      readonly envelope: CommandEnvelope
      readonly taskId: string
      readonly clear?: boolean
    }): Effect.Effect<boolean, unknown>
    /**
     * Puts away a chat with no project that has been quiet since `quietSince` (workflow/tasks/computerChats.ts): settled as
     * Done, as the person's Done settles a finished task, only where, read where it is written, it still is quiet, unpinned,
     * its lead at no turn nor one waiting to go to it, and nothing of it waiting on the person. It lets nothing go and stops no
     * agent: a chat said to, pinned or asking since it was found quiet stays as it is. Whether it was put away.
     */
    putAway(input: {
      readonly envelope: CommandEnvelope
      readonly taskId: string
      readonly quietSince: string
    }): Effect.Effect<boolean, unknown>
    /**
     * Keeps a finished task for later, as the person said: out of Needs you
     * as it is, with nothing stopped, not settled. Any kind, open, commits
     * held for Ship included: they stay held. Refused (`TaskRefused`,
     * `pull_open`) where a pull request of its own is open. The person
     * writing to it brings it back (`bringBack`). Whether it was kept now.
     */
    keep(input: { readonly envelope: CommandEnvelope; readonly taskId: string }): Effect.Effect<boolean, unknown>
    /**
     * The person wrote to a task kept for later: it is no longer, so what its
     * lead does next ends in Needs you. Or to a review whose review was posted,
     * which has no round to open again: it opens again here; and so does a chat
     * with no project that was put away, as it is one of the person's chats again.
     */
    bringBack(taskId: string): Effect.Effect<void, unknown>
    /**
     * The person writes to a task: it is brought back (`bringBack`), then `send` records what they said. A chat with no
     * project does both in its turn, so it is never put away (`putAway`) between, nor its agent stopped after, for being quiet.
     */
    writtenTo<A, E, R>(taskId: string, send: Effect.Effect<A, E, R>): Effect.Effect<A, unknown, R>
    /** Does something in the task's turn: never beside its stopping, resuming, abandoning or reopening. */
    inTurn<A, E, R>(taskId: string, effect: Effect.Effect<A, E, R>): Effect.Effect<A, E, R>
  }
>()('@althar/runtime/Tasks') {
  static readonly layer: Layer.Layer<Tasks, never, Store | Launches> = Layer.effect(
    Tasks,
    Effect.gen(function* () {
      const context = yield* Effect.context<Store>()
      const instance = yield* Instance
      const sessions = yield* Sessions
      const runs = yield* Runs
      const plans = yield* Plans
      const setups = yield* Setups
      const changes = yield* Changes
      const launches = yield* Launches
      const leftBehind = yield* LeftBehind
      const provide = <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.provideContext(effect, context)
      /*
       * A task's course changes one at a time, through stopping its agents
       * and starting them: a resume pressed while a stop still waits for its
       * agents to go runs once they have. Not through what a resume goes on
       * to, which a stop cuts short.
       */
      const inTurn = makeKeyedLock().withLock
      const oneAtATime = <A, E>(taskId: string, effect: Effect.Effect<A, E, Store>) => provide(inTurn(taskId, effect))

      /**
       * Every agent on the task stops: its lead's, and its steps', on the
       * threads it has now, a step's made since it was read too. Stopping one
       * that isn't there is nothing.
       */
      const stopAgents = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const threads = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${taskId}`
          yield* Effect.forEach(threads, (thread) => Effect.ignore(sessions.stop(thread.id, 'task_stop')), {
            concurrency: 'unbounded',
            discard: true,
          })
        })

      /**
       * Suspends the task's run, if it runs: each attempt it was on is cut
       * short, marked stopped, and its run attempt interrupted. The call a
       * step waited on, and a question an agent asked, are withdrawn, run or
       * no run. A run already suspended has whatever started since cut short
       * too. Publishing Althar had begun on the host says what it did there
       * when it ends, and the run waits all the same. Inside the caller's
       * transaction.
       */
      const suspend = (taskId: string, envelope: CommandEnvelope, why: 'stopped' | 'abandoned') =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          // Nothing runs, so no step waits on the person, and no agent's question does: an agent asking outside a run too.
          const calls = yield* sql<{ id: string; projectId: ProjectId }>`
            SELECT id, project_id FROM attention_requests WHERE task_id = ${taskId} AND kind IN ('stuck', 'question') AND state = 'open'`
          for (const call of calls) {
            const revision = yield* moveAttention(call.id, { to: 'withdrawn', by: 'Tasks.suspend' })
            yield* fact({
              projectId: call.projectId,
              aggregateType: 'attention_request',
              aggregateId: call.id,
              revision,
              type: 'attention_request.withdrawn',
              actorId: envelope.actorId,
              commandId: envelope.commandId,
            })
            yield* touchQuestion(call.id)
          }
          const [run] = yield* sql<{ id: string; projectId: ProjectId; state: string }>`
            SELECT id, project_id, state FROM runs WHERE task_id = ${taskId} AND state IN ('running', 'suspended')
            ORDER BY created_at DESC LIMIT 1`
          if (run === undefined) return
          const at = yield* timestamp
          const attempts = yield* sql<{ id: string; nodeId: string; output: string | null }>`
            SELECT a.id, a.node_id, a.output FROM node_attempts a JOIN nodes n ON n.id = a.node_id
            JOIN workflow_executions e ON e.id = n.execution_id
            WHERE e.run_id = ${run.id} AND a.state IN ('ready', 'admitted', 'running', 'waiting_attention', 'verifying', 'held', 'reconciling')`
          for (const attempt of attempts) {
            const revision = yield* moveAttempt(attempt.id, {
              to: 'cancelled',
              set: { holdReason: null, output: stoppedOutput(attempt.output), endedAt: at },
              by: 'Tasks.suspend',
            })
            yield* change('nodes', attempt.nodeId, { state: 'cancelled' })
            yield* fact({
              projectId: run.projectId,
              aggregateType: 'node_attempt',
              aggregateId: attempt.id,
              revision,
              type: 'node_attempt.cancelled',
              payload: { stopped: true, why },
              actorId: envelope.actorId,
              commandId: envelope.commandId,
            })
          }
          const active = yield* sql<{ id: string }>`SELECT id FROM run_attempts WHERE run_id = ${run.id} AND state = 'active'`
          for (const attempt of active) yield* change('run_attempts', attempt.id, { state: 'interrupted', endedAt: at })
          if (run.state !== 'running') return
          const revision = yield* moveRun(run.id, { to: 'suspended', by: 'Tasks.suspend' })
          yield* fact({
            projectId: run.projectId,
            aggregateType: 'run',
            aggregateId: run.id,
            revision,
            type: 'run.suspended',
            payload: { why },
            actorId: envelope.actorId,
            commandId: envelope.commandId,
          })
        })

      const stop = (input: { readonly envelope: CommandEnvelope; readonly taskId: string }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const standing = yield* standingOf(input.taskId)
          yield* pauseTaskGoal(input.taskId)
          // What its lead asked to ship once its turn ended starts no more; one admitted just before stops with the rest.
          yield* runs.dropKept(input.taskId)
          if (!actionsOf(standing).includes('stop')) return
          // Suspended first, so no step takes its agents stopping as one going.
          yield* sql.withTransaction(suspend(input.taskId, input.envelope, 'stopped'))
          yield* stopAgents(input.taskId)
          // A turn of its agents that waited for a place waits no more: what it would have delivered stays in its thread.
          yield* sql`UPDATE threads SET waits_for_place = NULL WHERE task_id = ${input.taskId} AND waits_for_place IS NOT NULL`
          yield* touchCard(input.taskId)
        })

      const resume = (input: { readonly envelope: CommandEnvelope; readonly taskId: string; readonly lead?: Lead }) =>
        Effect.gen(function* () {
          if (!actionsOf(yield* standingOf(input.taskId)).includes('resume')) return undefined
          return yield* runs.resume(input)
        })

      // Whether there is anything to leave out, and whether an open task's pull requests all merged, are git's and its host's to say:
      // Changes reads them again where it marks them, so a press is one.
      const leaveOut = (input: { readonly envelope: CommandEnvelope; readonly taskId: string }) =>
        Effect.gen(function* () {
          if (!actionsOf({ ...(yield* standingOf(input.taskId)), unshipped: true, merged: true }).includes('leaveOut')) return
          yield* changes.leaveOut(input)
        })

      // Counted as stopping from before it settles until LeftBehind has it: a Local task's checkout stays its own meanwhile (ADR-091).
      const abandon = (input: { readonly envelope: CommandEnvelope; readonly taskId: string }) =>
        leftBehind.stoppingWhile(input.taskId, abandoning(input))

      /**
       * Everything of a task that waits on it, let go as it settles with nothing more to do: its plans that haven't started
       * declined, its calls withdrawn, its run suspended. In the transaction that settles it.
       */
      const letGo = (taskId: string, projectId: ProjectId, envelope: CommandEnvelope, why: 'stopped' | 'abandoned') =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const at = yield* timestamp
          const said = { actorId: envelope.actorId, commandId: envelope.commandId }
          // Its plan doesn't start: declined, its countdown with it; and one its start had accepted, but made no run of yet.
          const proposed = yield* sql<{ id: string; state: 'proposed' | 'accepted' }>`
            SELECT id, state FROM task_plans p WHERE p.task_id = ${taskId}
              AND (p.state = 'proposed' OR (p.state = 'accepted' AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.plan_id = p.id)))`
          for (const plan of proposed)
            yield* movePlanFrom(
              plan.id,
              { from: plan.state, to: 'declined', set: { startsAt: null, decidedAt: at }, by: 'Tasks.letGo' },
              { projectId, type: 'task_plan.declined', ...said },
            )
          // Its calls go: there is nothing left to answer them for.
          const calls = yield* sql<{ id: string }>`SELECT id FROM attention_requests WHERE task_id = ${taskId} AND state = 'open'`
          for (const call of calls) {
            const revision = yield* moveAttention(call.id, { to: 'withdrawn', by: 'Tasks.letGo' })
            yield* fact({
              projectId,
              aggregateType: 'attention_request',
              aggregateId: call.id,
              revision,
              type: 'attention_request.withdrawn',
              ...said,
            })
            yield* touchQuestion(call.id)
          }
          yield* pauseTaskGoal(taskId)
          yield* suspend(taskId, envelope, why)
        })

      const abandoning = (input: { readonly envelope: CommandEnvelope; readonly taskId: string }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const standing = yield* standingOf(input.taskId)
          if (standing.state === 'done') return yield* new TaskRefused({ taskId: input.taskId, why: 'merged' })
          const abandoned = yield* sql.withTransaction(
            Effect.gen(function* () {
              // Read again where it is written: abandoned meanwhile, it stays so; merged meanwhile, the lifecycle refuses it.
              const [task] = yield* sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${input.taskId}`
              const now = yield* Schema.decodeUnknownEffect(TaskState)(task?.state)
              if (now === 'abandoned') return false
              const state = yield* transition(taskLifecycle, now, 'abandoned')
              const at = yield* timestamp
              const said = { actorId: input.envelope.actorId, commandId: input.envelope.commandId }
              yield* letGo(input.taskId, standing.projectId, input.envelope, 'abandoned')
              const revision = yield* moveTask(input.taskId, { to: state, set: { settledAt: at }, by: 'Tasks.abandon' })
              yield* fact({
                projectId: standing.projectId,
                aggregateType: 'task',
                aggregateId: input.taskId,
                revision,
                type: 'task.abandoned',
                ...said,
              })
              return true
            }),
          )
          if (!abandoned) return
          // What waited for Ship stays on its branch: nothing holds it any more.
          yield* changes.releaseHolds(input.taskId, 'left')
          // Its run is suspended, so no step answers an agent going: each one on it stops, and what it runs with them.
          yield* stopAgents(input.taskId)
          yield* launches.stopAll(standing.projectId, input.taskId)
          // What its agents left that outlived them, in the background.
          yield* leftBehind.settled(input.taskId)
          yield* touchCard(input.taskId)
        })

      const reopen = (input: { readonly envelope: CommandEnvelope; readonly taskId: string }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const standing = yield* standingOf(input.taskId)
          if (standing.state === 'done') return yield* new TaskRefused({ taskId: input.taskId, why: 'merged' })
          if (standing.state !== 'abandoned') return
          const [project] = yield* sql<{ id: string }>`
            SELECT id FROM projects WHERE id = ${standing.projectId} AND archived_at IS NULL`
          if (project === undefined) return yield* new NotFound({ kind: 'project', id: standing.projectId })
          // Its folders, removed to free the disk or deleted by hand, come back first, each on its branch, a plain task's that
          // never had one where it started (DEV-96), a review's copy at the head its lead read (ADR-056, workspace/worktrees/bringBack.ts): git
          // runs before the task is written. Each put back is set up again.
          const back = yield* bringFoldersBack(input.taskId, input.envelope.actorId)
          // Local, its checkout gone back as it was settled: it carries on in a worktree of its own, on its branch (ADR-091).
          for (const spot of yield* spotsOf(input.taskId)) yield* reopenedSpot(spot)
          yield* sql.withTransaction(
            Effect.gen(function* () {
              // Read again where it is written: reopened meanwhile, the lifecycle refuses it.
              const [task] = yield* sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${input.taskId}`
              const now = yield* Schema.decodeUnknownEffect(TaskState)(task?.state)
              // Abandoned before its plan started, its plan comes back held, and it is a draft again, which starts when the person
              // says. A run taken back as its plan was held, off its plan and cancelled, started nothing.
              const [ran] = yield* sql<{ id: string }>`
                SELECT id FROM runs WHERE task_id = ${input.taskId} AND (plan_id IS NOT NULL OR state <> 'cancelled') LIMIT 1`
              const [declined] =
                ran === undefined
                  ? yield* sql<{ parameters: string }>`
                      SELECT parameters FROM task_plans WHERE task_id = ${input.taskId} AND state = 'declined'
                      ORDER BY proposed_at DESC LIMIT 1`
                  : []
              // A review is never a draft: it is open from the start, its lead waiting for its plan (workflow/reviews/reviews.ts).
              const reads = declined !== undefined && (JSON.parse(declined.parameters) as { reads?: boolean }).reads === true
              const state = yield* transition(taskLifecycle, now, declined === undefined || reads ? 'open' : 'draft')
              const revision = yield* moveTask(input.taskId, { to: state, set: { settledAt: null }, by: 'Tasks.reopen' })
              yield* fact({
                projectId: standing.projectId,
                aggregateType: 'task',
                aggregateId: input.taskId,
                revision,
                type: 'task.reopened',
                actorId: input.envelope.actorId,
                commandId: input.envelope.commandId,
              })
              // Its plan with it: a task open again is never left a draft with none, whatever stops here.
              if (declined !== undefined) {
                const plan = yield* Schema.decodeUnknownEffect(Schema.fromJsonString(PlanParameters))(declined.parameters)
                yield* plans.propose({
                  projectId: standing.projectId,
                  taskId: input.taskId,
                  steps: plan.steps,
                  reason: plan.reason,
                  end: plan.end ?? null,
                  actorId: input.envelope.actorId,
                  held: true,
                  // A quick task's stays on this Mac, as it was started.
                  ...(plan.here === true ? { here: true } : {}),
                  ...(plan.workspaceOnly === undefined ? {} : { workspaceOnly: plan.workspaceOnly }),
                  ...(plan.reads === true ? { reads: true } : {}),
                })
              }
            }),
          )
          if (back) yield* setups.begin(input.taskId)
          yield* touchCard(input.taskId)
        })

      /*
       * Only the title changes: the slug, the branch and the worktree's folder
       * were made from the first one and other things find them by it. Each
       * open pull request Althar opened for it follows, by the project's
       * naming: at once, for the coordinator, which says what became of it;
       * in the background, for the person, whose thread hears what a host
       * refused. The event says who renamed it, and what it was, so the
       * person's rename and a later coordinator's or lead's are one command.
       */
      const rename = (input: {
        readonly envelope: CommandEnvelope
        readonly taskId: string
        readonly title: string
        readonly follow?: 'now' | 'later' | 'none'
      }) =>
        Effect.gen(function* () {
          const renamed = yield* retitleTask(input)
          if (!renamed || input.follow === 'none') return []
          if (input.follow === 'now') return yield* changes.followTitle(input.taskId)
          yield* changes.followTitleLater(input.taskId)
          return []
        })

      const see = (input: { readonly taskId: string }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const at = yield* timestamp
          const [task] = yield* sql<{ id: string }>`SELECT id FROM tasks WHERE id = ${input.taskId}`
          if (task === undefined) return yield* new NotFound({ kind: 'task', id: input.taskId })
          // A reply the person hadn't seen kept it in Needs you: seen, its card is read again (store/threads/cards.ts), as one kept says it still waits.
          const replied = yield* repliedAt(input.taskId)
          yield* sql`UPDATE tasks SET seen_at = ${at} WHERE id = ${input.taskId}`
          if (replied !== undefined) yield* touchCard(input.taskId)
        })

      const pressed = (input: { readonly taskId?: string; readonly attentionId?: string; readonly action: OnePressAction }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const at = yield* timestamp
          // The card came in when its call did, or else when its lead last ended a turn or its run ended, whichever came last.
          const [card] =
            input.attentionId === undefined
              ? yield* sql<{ taskId: string; projectId: ProjectId; seenAt: string | null; since: string | null }>`
                  SELECT k.id AS task_id, k.project_id, k.seen_at,
                    max(coalesce((SELECT max(ended_at) FROM runs WHERE task_id = k.id), ''),
                      coalesce((SELECT max(d.ended_at) FROM turn_deliveries d JOIN threads h ON h.id = d.thread_id WHERE h.task_id = k.id), '')) AS since
                  FROM tasks k WHERE k.id = ${input.taskId ?? ''}`
              : yield* sql<{ taskId: string; projectId: ProjectId; seenAt: string | null; since: string | null }>`
                  SELECT k.id AS task_id, k.project_id, k.seen_at, x.created_at AS since
                  FROM attention_requests x JOIN tasks k ON k.id = x.task_id WHERE x.id = ${input.attentionId}`
          if (card === undefined) return
          const unopened = card.seenAt === null || (card.since !== null && card.since !== '' && card.seenAt < card.since)
          yield* sql`INSERT INTO one_press_settles ${sql.insert({
            id: yield* newId(Ids.onePress),
            projectId: card.projectId,
            taskId: card.taskId,
            action: input.action,
            unopened: unopened ? 1 : 0,
            pressedAt: at,
          })}`
        })

      /**
       * Whether it can be settled as Done now: open, finished or its lead at work on it as the person told it, nothing waiting on
       * the person, and not a change that built something. A quick task, a review whose review was posted and that its lead
       * answered since, a review whose lead finished with nothing drafted to post (DEV-315), or a change whose lead built nothing.
       */
      const doneable = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          // A change whose lead built nothing has nothing to merge: Done settles it as it is, opening and merging nothing.
          // Only a change: a quick task or a review has its own way to settle.
          const built = yield* changes.nothingBuilt(taskId).pipe(Effect.orElseSucceed(() => false))
          const empty = `(${built ? 1 : 0} = 1 AND NOT ${quickIn('k')} AND NOT ${answeredIn('k')})`
          const [task] = yield* sql<{
            projectId: ProjectId
            state: string
            shelf: string | null
            run: string | null
            answered: number
            undrafted: number
            working: number
            empty: number
            open: number
          }>`
            SELECT k.project_id, k.state, k.shelf,
              (SELECT state FROM runs WHERE task_id = k.id ORDER BY created_at DESC, rowid DESC LIMIT 1) AS run,
              ${sql.unsafe(answeredIn('k'))} AS answered,
              ${sql.unsafe(undraftedIn('k'))} AS undrafted,
              -- Its lead at a turn, one waiting to go to it, or none had yet: a review with nothing drafted may yet draft.
              (EXISTS (SELECT 1 FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
                WHERE t.task_id = k.id AND t.kind = 'task' AND d.state IN ('pending', 'delivered'))
              OR NOT EXISTS (SELECT 1 FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
                WHERE t.task_id = k.id AND t.kind = 'task')) AS working,
              ${sql.unsafe(empty)} AS empty,
              (SELECT count(*) FROM attention_requests a WHERE a.task_id = k.id AND a.state = 'open')
              + ${sql.unsafe(issueCardsWaiting('k'))}
              + (SELECT count(*) FROM task_plans p WHERE p.task_id = k.id AND p.state = 'proposed')
              + (CASE WHEN ${sql.unsafe(empty)} THEN 0 ELSE (SELECT count(*) FROM external_links l WHERE l.task_id = k.id AND l.kind = 'change') END)
              -- A change, or made one since, or a review with a draft to post: not one to settle as Done.
              + (CASE WHEN ${sql.unsafe(empty)} OR ${sql.unsafe(quickIn('k'))} OR ${sql.unsafe(answeredIn('k'))} OR ${sql.unsafe(undraftedIn('k'))}
                THEN 0 ELSE 1 END) AS open
            FROM tasks k WHERE k.id = ${taskId}`
          // Its round under way is its lead's, told by the person: it ends where it settled. A review has no round.
          // A change that built nothing is settled once its lead is done, not while its round runs: it may yet build something.
          const finished =
            task?.run === 'succeeded' ||
            (task?.run === 'running' && task.empty === 0) ||
            task?.answered === 1 ||
            (task?.undrafted === 1 && task.working === 0)
          return task !== undefined && task.state === 'open' && finished && task.open === 0 ? task : undefined
        })

      // As abandoning: counted as stopping until LeftBehind has it.
      const markDone = (input: { readonly envelope: CommandEnvelope; readonly taskId: string; readonly clear?: boolean }) =>
        leftBehind.stoppingWhile(input.taskId, markingDone(input))

      const markingDone = (input: { readonly envelope: CommandEnvelope; readonly taskId: string; readonly clear?: boolean }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          // Settled already, in Needs you for a reply the person hadn't read: Done says they have, and it is settled again. Pressed
          // again, nothing more happens.
          const [standing] = yield* sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${input.taskId}`
          if (standing?.state === 'done') {
            if ((yield* repliedAt(input.taskId)) === undefined) return false
            yield* see({ taskId: input.taskId })
            yield* touchCard(input.taskId)
            return true
          }
          // An aside that hasn't begun, waiting for its checkout, its card asking or not, is held rather than cleared or settled.
          if (input.clear === true && (yield* holdingAside(input))) return false
          // An aside its lead is at work on, cleared, is let go of rather than settled as it stands: Done would leave its lead to end
          // its turn, at work on it until then, its pill back over the conversation.
          const atWork = (task: { readonly shelf: string | null; readonly working: number }) =>
            input.clear === true && task.shelf === 'scratch' && task.working === 1
          const ready = yield* doneable(input.taskId)
          // Only a press of Done clears an aside as it stands, from the person's window or any client of theirs (MarkTaskDone): an
          // agent's Done waits for what waits on the person.
          if (ready === undefined || atWork(ready)) return input.clear === true ? yield* clearing(input) : false
          const at = yield* timestamp
          const settled = yield* sql.withTransaction(
            Effect.gen(function* () {
              // Read again where it is written: a round opened, a call came or a pull request opened meanwhile, and it stays.
              const task = yield* doneable(input.taskId)
              if (task === undefined || atWork(task)) return false
              const revision = yield* moveTask(input.taskId, { to: 'done', set: { settledAt: at, keptAt: null }, by: 'Tasks.markDone' })
              yield* fact({
                projectId: task.projectId,
                aggregateType: 'task',
                aggregateId: input.taskId,
                revision,
                type: 'task.done',
                payload: { marked: true },
                actorId: input.envelope.actorId,
                commandId: input.envelope.commandId,
              })
              return true
            }),
          )
          // The person's clear still applies if something opened between the two eligibility reads.
          if (!settled) return input.clear === true ? yield* clearing(input) : false
          // Settled by the person, it is read: an answer of its lead's they hadn't opened doesn't bring it back to Needs you.
          yield* see({ taskId: input.taskId })
          // What waited for Ship stays on its branch, settled with it: nothing holds it any more.
          yield* changes.releaseHolds(input.taskId, 'left')
          // What it runs stops too: nothing is left to stop it from. What its agents left running stops in the background, then
          // they do once their turns end, and what wouldn't is said in its thread (leftBehind.ts).
          yield* launches.stopAll(ready.projectId, input.taskId)
          yield* leftBehind.settled(input.taskId)
          yield* touchCard(input.taskId)
          return true
        })

      /**
       * An aside cleared before it began, its first step held for its checkout (ADR-091): its card asking the person about
       * their changes or their branch there, or waiting, as they chose, for the task in it, or for a file git won't switch over.
       * Clearing it, or settling it as Done, would throw away work the person never saw start (DEV-322), so it is held instead,
       * what it asked withdrawn, and goes to the board, Up next, where it starts when they start it. Whether it was held so.
       */
      const holdingAside = (input: { readonly envelope: CommandEnvelope; readonly taskId: string }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [waiting] = yield* sql<{ planId: string; projectId: ProjectId; threadId: string }>`
            SELECT p.id AS plan_id, k.project_id, h.id AS thread_id FROM tasks k
            JOIN runs r ON r.task_id = k.id AND r.state = 'running'
            JOIN task_plans p ON p.id = r.plan_id AND p.state = 'accepted'
            JOIN threads h ON h.task_id = k.id AND h.kind = 'task'
            WHERE k.id = ${input.taskId} AND k.shelf = 'scratch' AND k.state IN ('draft', 'open')
              AND EXISTS (SELECT 1 FROM workflow_executions e JOIN nodes n ON n.execution_id = e.id
                JOIN node_attempts a ON a.node_id = n.id
                WHERE e.run_id = r.id AND a.state = 'held' AND a.hold_reason = 'checkout')`
          // Held by its plan's own Hold, as its row Up next would be: its run taken back, unless it began meanwhile.
          if (waiting === undefined || !(yield* plans.hold(waiting.planId, input.envelope.actorId))) return false
          yield* shelve(input.taskId, null, input.envelope.actorId)
          yield* addItem({ projectId: waiting.projectId, threadId: waiting.threadId }, 'notice', {
            source: 'runtime',
            severity: 'info',
            title: 'Held, Up next on the board',
            description: 'It starts when you start it.',
          })
          return true
        })

      /**
       * An aside cleared (docs/decisions/tasks.md, "Asides"), where Done wouldn't settle it as it stands: its lead stuck or its run
       * failed, a question, a call or a plan of its waiting on the person. It leaves the asides all the same, as the person's × said:
       * what waits on it let go and its lead stopped, as an abandoned task's are, but settled as Done, so ⌘K finds it with the
       * finished ones. Whether it settled: only an open task on Scratch does.
       */
      const clearing = (input: { readonly envelope: CommandEnvelope; readonly taskId: string }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const at = yield* timestamp
          const cleared = yield* sql.withTransaction(
            Effect.gen(function* () {
              const [task] = yield* sql<{ projectId: ProjectId; state: string; shelf: string | null }>`
                SELECT project_id, state, shelf FROM tasks WHERE id = ${input.taskId}`
              if (task === undefined || !['draft', 'open'].includes(task.state) || task.shelf !== 'scratch') return undefined
              // Cleared as it is made, before its run opens it: it opens to settle, and its run, finding it settled, never starts.
              if (task.state === 'draft') yield* moveTask(input.taskId, { to: 'open', by: 'Tasks.clear' })
              yield* letGo(input.taskId, task.projectId, input.envelope, 'stopped')
              const revision = yield* moveTask(input.taskId, { to: 'done', set: { settledAt: at, keptAt: null }, by: 'Tasks.clear' })
              yield* fact({
                projectId: task.projectId,
                aggregateType: 'task',
                aggregateId: input.taskId,
                revision,
                type: 'task.done',
                payload: { marked: true, cleared: true },
                actorId: input.envelope.actorId,
                commandId: input.envelope.commandId,
              })
              return task.projectId
            }),
          )
          if (cleared === undefined) return false
          yield* see({ taskId: input.taskId })
          yield* changes.releaseHolds(input.taskId, 'left')
          yield* stopAgents(input.taskId)
          yield* launches.stopAll(cleared, input.taskId)
          yield* leftBehind.settled(input.taskId)
          yield* touchCard(input.taskId)
          return true
        })

      const putAway = (input: { readonly envelope: CommandEnvelope; readonly taskId: string; readonly quietSince: string }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const at = yield* timestamp
          const away = yield* sql.withTransaction(
            Effect.gen(function* () {
              // Read where it is written: a message sent, a pin, a turn or a call since the sweep found it quiet, and it stays.
              const [chat] = yield* sql<{ projectId: ProjectId; state: string }>`
                SELECT k.project_id, k.state FROM tasks k JOIN projects p ON p.id = k.project_id AND p.kind = 'computer'
                WHERE k.id = ${input.taskId} AND k.shelf = 'scratch' AND k.state IN ('open', 'draft')
                  AND ${sql.unsafe(quietChat('k'))}
                  AND coalesce((SELECT max(i.created_at) FROM thread_items i JOIN threads t ON t.id = i.thread_id WHERE t.task_id = k.id),
                    k.created_at) < ${input.quietSince}`
              if (chat === undefined) return undefined
              if (chat.state === 'draft') yield* moveTask(input.taskId, { to: 'open', by: 'Tasks.putAway' })
              const revision = yield* moveTask(input.taskId, { to: 'done', set: { settledAt: at, keptAt: null }, by: 'Tasks.putAway' })
              yield* fact({
                projectId: chat.projectId,
                aggregateType: 'task',
                aggregateId: input.taskId,
                revision,
                type: 'task.done',
                payload: { marked: true },
                actorId: input.envelope.actorId,
                commandId: input.envelope.commandId,
              })
              return chat.projectId
            }),
          )
          if (away === undefined) return false
          yield* see({ taskId: input.taskId })
          yield* launches.stopAll(away, input.taskId)
          yield* leftBehind.settled(input.taskId)
          yield* touchCard(input.taskId)
          return true
        })

      const keep = (input: { readonly envelope: CommandEnvelope; readonly taskId: string }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const at = yield* timestamp
          const kept = yield* sql.withTransaction(
            Effect.gen(function* () {
              const [task] = yield* sql<{ projectId: ProjectId; state: string; keptAt: string | null; open: number }>`
                SELECT k.project_id, k.state, k.kept_at,
                  -- Any kind keeps, a prototype or a chat ending on its branch included, commits held for Ship too (they stay held,
                  -- and Ship is there when it is opened): only a pull request of its own still open waits on the person, on its host.
                  ${sql.unsafe(keepWaitsIn('k'))} AS open
                FROM tasks k WHERE k.id = ${input.taskId}`
              // Its pull request open, it waits there, on its host: refused, saying so, rather than nothing said.
              if (task !== undefined && task.state === 'open' && task.keptAt === null && task.open === 1)
                return yield* new TaskRefused({ taskId: input.taskId, why: 'pull_open' })
              if (task === undefined || task.state !== 'open' || task.keptAt !== null) return false
              const revision = yield* change('tasks', input.taskId, { keptAt: at })
              yield* fact({
                projectId: task.projectId,
                aggregateType: 'task',
                aggregateId: input.taskId,
                revision,
                type: 'task.kept',
                actorId: input.envelope.actorId,
                commandId: input.envelope.commandId,
              })
              return true
            }),
          )
          if (kept) yield* touchCard(input.taskId)
          return kept
        })

      const bringBack = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const back = yield* sql.withTransaction(
            Effect.gen(function* () {
              const [task] = yield* sql<{ projectId: ProjectId; state: string; keptAt: string | null; review: number; chat: number }>`
                SELECT k.project_id, k.state, k.kept_at,
                  EXISTS (SELECT 1 FROM external_links l WHERE l.task_id = k.id AND l.kind = 'review') AS review,
                  k.shelf = 'scratch' AND p.kind = 'computer' AS chat
                FROM tasks k JOIN projects p ON p.id = k.project_id WHERE k.id = ${taskId}`
              if (task === undefined) return false
              // A review posted has no round to open again (Runs.openRound does for any other): it opens here, and what its lead
              // drafts or says next waits on the person, in Needs you. A chat with no project, put away once it was quiet
              // (workflow/tasks/computerChats.ts), is back among the person's chats as they write to it.
              if (task.state === 'done' && (task.review === 1 || task.chat === 1)) {
                const revision = yield* moveTask(taskId, { to: 'open', set: { settledAt: null, keptAt: null }, by: 'Tasks.bringBack' })
                yield* fact({
                  projectId: task.projectId,
                  aggregateType: 'task',
                  aggregateId: taskId,
                  revision,
                  type: 'task.reopened',
                  actorId: instance.personId,
                })
                return true
              }
              if (task.keptAt === null) return false
              yield* sql`UPDATE tasks SET kept_at = NULL WHERE id = ${taskId}`
              return true
            }),
          )
          if (back) yield* touchCard(taskId)
        })

      const writtenTo = <A, E, R>(taskId: string, send: Effect.Effect<A, E, R>) =>
        Effect.gen(function* () {
          const [task] = yield* provide(
            Effect.flatMap(
              SqlClient.SqlClient,
              (sql) => sql<{ chat: number }>`
                SELECT k.shelf = 'scratch' AND p.kind = 'computer' AS chat FROM tasks k JOIN projects p ON p.id = k.project_id
                WHERE k.id = ${taskId}`,
            ),
          )
          const both = Effect.andThen(provide(bringBack(taskId)), send)
          return yield* task?.chat === 1 ? inTurn(taskId, both) : both
        })

      return Tasks.of({
        see: (input) => provide(see(input)),
        pressed: (input) => provide(pressed(input)),
        markDone: (input) => oneAtATime(input.taskId, markDone(input)),
        putAway: (input) => oneAtATime(input.taskId, putAway(input)),
        keep: (input) => oneAtATime(input.taskId, keep(input)),
        bringBack: (taskId) => provide(bringBack(taskId)),
        writtenTo,
        rename: (input) => provide(rename(input)),
        stop: (input) => oneAtATime(input.taskId, stop(input)),
        // What goes on once it runs again is done with its turn over: a stop while its lead starts, or its work goes up, waits for
        // neither.
        resume: (input) => Effect.flatMap(oneAtATime(input.taskId, resume(input)), (goesOn) => goesOn ?? Effect.void),
        leaveOut: (input) => oneAtATime(input.taskId, leaveOut(input)),
        abandon: (input) => oneAtATime(input.taskId, abandon(input)),
        reopen: (input) => oneAtATime(input.taskId, reopen(input)),
        inTurn,
      })
    }),
  )
}
