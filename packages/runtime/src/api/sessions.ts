import { type ApiHandlers, codedError } from '@althar/contracts'
import type { Commands, Ledger } from '@althar/persistence-sqlite'
import { Effect, Option } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'

import { pauseGoal } from '../sessions/threadGoals'
import { Automations } from '../workflow/tasks/automations'
import { Changes } from '../workflow/changes/changes'
import { RetryRefused } from '../kit/errors/errors'
import type { Instance } from '../store/instance/instance'
import { Permissions } from '../policy/permissions/permissions'
import { answerTold, Questions } from '../policy/permissions/questions'
import { Busy } from '../workflow/busy/busy'
import { Coordinator } from '../coordinator/coordinator'
import { Runs } from '../workflow/runs/runs'
import { Tasks } from '../workflow/tasks/tasks'
import { Sessions } from '../sessions/sessions'
import { Queries } from '../read/queries/queries'
import { FollowUps } from '../store/records/followUps'
import { askToFix } from '../agents/installs/startCause'
import { cancelWaitingTurn } from '../workflow/busy/upNextMoves'
import type { ApiKit } from './kit'

/**
 * A thread's agent session and its turns: starting and stopping it, interrupting, trying again, compacting, undoing a turn.
 * The answers the person gives an agent: permissions, questions, a stuck step, a held step, a checkout.
 */
export const sessionsHandlers = ({ sender, callSender, callAnswersFrom, actorId, api, envelope, identity }: ApiKit) =>
  Effect.gen(function* () {
    const context = yield* Effect.context<Instance | SecureRandom.SecureRandom>()
    const sessions = yield* Sessions
    const permissions = yield* Permissions
    const questions = yield* Questions
    const runs = yield* Runs
    const tasks = yield* Tasks
    const coordinator = yield* Coordinator
    const sql = yield* SqlClient.SqlClient
    // What writes a project's notes needs, as the services have it.
    const store = yield* Effect.context<SqlClient.SqlClient | Ledger | Commands | SecureRandom.SecureRandom>()
    // What asking the coordinator to fix a step's local cause reads, as the services have it.
    const folderStore = yield* Effect.context<SqlClient.SqlClient | Ledger | Instance | SecureRandom.SecureRandom>()
    const pullRequests = yield* Changes
    const busy = yield* Busy
    const automations = yield* Automations
    const queries = yield* Queries
    const followUps = yield* FollowUps
    return {
      StartSession: ({ threadId, agentId, model, effort }) =>
        api(
          sessions.start({
            threadId,
            agentId,
            ...(model === undefined ? {} : { model }),
            ...(effort === undefined ? {} : { effort }),
            waitsAside: true,
          }),
        ),
      ListAgentCommands: ({ threadId, agentId }) => api(queries.agentCommands(threadId, agentId)),
      // Interrupted by the person, a conflict its lead was resolving is theirs (ADR-030): handed over first, so the turn's end doesn't ask the lead again.
      // A lead between turns, a turn Althar asked of it waiting for a place up next: that turn is let go (stop_task with turn).
      Interrupt: ({ threadId }) =>
        api(
          Effect.gen(function* () {
            yield* Effect.provideContext(pauseGoal(threadId), store)
            const live = yield* sessions.running(threadId)
            if (Option.isNone(live) || !live.value.turnRunning) {
              const [task] = yield* sql<{ taskId: string | null }>`SELECT task_id FROM threads WHERE id = ${threadId}`
              if (task?.taskId != null && (yield* cancelWaitingTurn(busy, sessions, sql)(task.taskId)) > 0) return
            }
            yield* pullRequests.leadStopped({ threadId }, 'interrupted')
            yield* sessions.interrupt(threadId, 'person', true)
          }),
        ),
      TryAgain: ({ threadId }) =>
        api(
          Effect.gen(function* () {
            // What goes again at a press counts as the person's word: a socket tries again only a failed turn with none of theirs
            // in it or waiting. Only the person's own Try again lets go what was held for them.
            if (identity.role === 'socket' && !(yield* sessions.retriesNothingOfTheirs(threadId)))
              return yield* codedError({ _tag: 'PersonRequired', why: 'socket' })
            if (!(yield* sessions.tryAgain(threadId, sender.kind === 'window' || sender.kind === 'paired_device')))
              return yield* new RetryRefused()
          }),
        ),
      CompactContext: ({ commandId, threadId }) =>
        api(Effect.flatMap(envelope('thread.compact', { threadId }, commandId), (made) => sessions.compact({ envelope: made, threadId }))),
      // Stopped by the person, a conflict its lead was resolving is theirs (ADR-030): the lead isn't started again for it.
      StopSession: ({ threadId }) =>
        api(
          Effect.andThen(
            Effect.provideContext(pauseGoal(threadId), store),
            Effect.andThen(sessions.stop(threadId), pullRequests.leadStopped({ threadId })),
          ),
        ),
      UndoTurn: ({ commandId, itemId }) =>
        api(Effect.flatMap(envelope('thread.undo_turn', { itemId }, commandId), (said) => sessions.undoTurn({ envelope: said, itemId }))),
      AnswerStuck: ({ commandId, attentionId, answer }) =>
        api(
          Effect.gen(function* () {
            yield* runs.answerStuck({
              envelope: yield* envelope('attention.answer_stuck', { attentionId, answer }, commandId),
              attentionId,
              answer,
              sender: yield* callSender,
              from: yield* callAnswersFrom,
            })
          }),
        ),
      FixWithCoordinator: ({ commandId, attentionId }) =>
        api(
          Effect.gen(function* () {
            const said = yield* envelope('attention.fix_with_coordinator', { attentionId }, commandId)
            const asked = yield* Effect.provideContext(askToFix(attentionId, said), folderStore)
            yield* coordinator.say({
              envelope: said,
              threadId: asked.threadId,
              body: asked.body,
              disposition: 'after_current',
              sender: { kind: 'internal' },
              origin: 'news',
              quiet: true,
            })
          }),
        ),
      AnswerCheckout: ({ commandId, attentionId, answer }) =>
        api(
          Effect.flatMap(envelope('attention.answer_checkout', { attentionId, answer }, commandId), (said) =>
            runs.answerCheckout({ envelope: said, attentionId, answer }),
          ),
        ),
      HandOverHeld: ({ commandId, taskId, agentId, accountId, model }) => {
        const answer = {
          kind: 'retry' as const,
          agentId,
          ...(accountId === undefined ? {} : { accountId }),
          ...(model === undefined ? {} : { model }),
        }
        return api(
          Effect.flatMap(envelope('task.hand_over_held', { taskId, answer }, commandId), (said) =>
            runs.handOverHeld({ envelope: said, taskId, answer }),
          ),
        )
      },
      AnswerQuestion: ({ commandId, attentionId, answers }) =>
        api(
          Effect.gen(function* () {
            const said = yield* envelope('attention.answer_question', { attentionId, answers }, commandId)
            const answersFrom = yield* callAnswersFrom
            const [on] = yield* sql<{ kind: string | null; automationId: string | null; state: string }>`
                SELECT t.kind, q.state, json_extract(q.payload, '$.automationId') AS automation_id FROM attention_requests q
                LEFT JOIN threads t ON t.id = q.thread_id
                WHERE q.id = ${attentionId}`
            // A task's lead or reviewer carries on with the answer once it has a place among the agents at work here (Runs).
            const answer =
              on?.kind === 'coordinator'
                ? Effect.gen(function* () {
                    // Althar asked, not the coordinator: "run it" runs the automation, which takes the question back, and says
                    // why where it still can't; any other answer closes it.
                    if (on.automationId !== null) {
                      // A call already closed, here or by a run that started since, starts nothing. The run that "Run it now"
                      // starts is the record of that answer, and takes the call back; "Leave it" answers it.
                      if (on.state !== 'open') return
                      if (answers.next?.values.includes('run') === true) return yield* automations.runNow(on.automationId, actorId)
                      yield* questions.answer({ envelope: said, sender: answersFrom, attentionId, answers })
                      return
                    }
                    const answered = yield* questions.answer({ envelope: said, sender: answersFrom, attentionId, answers })
                    if (answered.told) return
                    // The coordinator that asked has gone: the answer is told to the one on its thread next. Where that fails,
                    // it stays owed with the answer, for the next launch; with none to start now, it is kept in its thread.
                    const { owed } = answered
                    const told = owed === undefined ? Effect.void : followUps.forgo(owed)
                    yield* coordinator
                      .say({
                        envelope: yield* Effect.provideContext(answerTold(answered.threadId, attentionId), context),
                        threadId: answered.threadId,
                        body: answered.body,
                        disposition: 'after_current',
                        quiet: true,
                      })
                      .pipe(
                        Effect.andThen(told),
                        Effect.tapError((error) => ((error as { _tag?: string })._tag === 'CoordinatorUnavailable' ? told : Effect.void)),
                        Effect.onError(() => (owed === undefined ? Effect.void : followUps.drop(owed))),
                      )
                  })
                : runs.answer({ envelope: said, sender: answersFrom, attentionId, answers })
            // A task's question is answered in the task's turn: stopping it comes first, and the question is withdrawn, or
            // after, and the agent the answer started stops.
            const [asked] = yield* sql<{ taskId: string | null }>`SELECT task_id FROM attention_requests WHERE id = ${attentionId}`
            yield* asked === undefined || asked.taskId === null ? answer : tasks.inTurn(asked.taskId, answer)
          }),
        ),
      Answer: ({ commandId, attentionId, decision, reason, always }) =>
        api(
          Effect.gen(function* () {
            yield* permissions.answer({
              envelope: yield* envelope('attention.answer', { attentionId, decision, reason, always }, commandId),
              sender: yield* callAnswersFrom,
              attentionId,
              decision,
              ...(reason === undefined ? {} : { reason }),
              ...(always === undefined ? {} : { always }),
            })
          }),
        ),
    } satisfies Partial<ApiHandlers>
  })
