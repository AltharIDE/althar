import type { CommandEnvelope, ProjectId } from '@althar/domain'
import type { Ledger } from '@althar/persistence-sqlite'
import { Context, Effect, Layer, Option } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'

import { Sessions } from '../../sessions/sessions'
import { Background } from '../../kit/background/background'
import { Instance } from '../../store/instance/instance'
import { Live } from '../../store/instance/live'
import { envelope } from '../../store/records/envelope'
import { type AsideMade, FollowUps, type Owed } from '../../store/records/followUps'
import { shelve } from '../../workspace/tasks/scratch'
import { Runs } from '../runs/runs'
import { callsToBeTask, MADE, oweMade } from '../runs/toBeTask'

/*
 * A task put on Scratch, or on the board, on the person's word. An aside whose lead waited only to be made a task
 * (`wait_for_person` with `make_it_a_task`; docs/decisions/tasks.md, "Asides") carries on by itself: what it waits for is read,
 * the task moved and its going on owed in one transaction, so neither a press as it asks nor a restart loses it. One that asks
 * the person something else still waits for their answer.
 */

type Store = SqlClient.SqlClient | Instance | Ledger | SecureRandom.SecureRandom

/**
 * What an aside's lead has waiting only to be made a task: its open call, where that is what it asks; else, between steps, that
 * it said so, with no turn, words of the person's or move on or off Scratch since.
 */
const waitOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [task] = yield* sql<{ threadId: string; projectId: ProjectId }>`
      SELECT t.id AS thread_id, k.project_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
      WHERE k.id = ${taskId} AND k.shelf = 'scratch' AND k.state = 'open'`
    if (task === undefined) return
    const [open] = yield* sql<{ id: string }>`
      SELECT id FROM attention_requests WHERE task_id = ${taskId} AND kind = 'stuck' AND state = 'open'`
    const [call] = yield* callsToBeTask('scratch', taskId)
    if (call !== undefined) return { ...task, attentionId: call.id }
    if (open !== undefined) return
    const [said] = yield* sql<{ sequence: number }>`
      SELECT e.sequence FROM record_events e
      WHERE e.aggregate_type = 'task' AND e.aggregate_id = ${taskId} AND e.type = 'task.waits_to_be_task'
        AND NOT EXISTS (SELECT 1 FROM record_events s WHERE s.aggregate_type = 'task' AND s.aggregate_id = ${taskId}
          AND s.type = 'task.shelved' AND s.sequence > e.sequence)
        AND NOT EXISTS (SELECT 1 FROM turn_deliveries d WHERE d.thread_id = ${task.threadId} AND d.requested_at > e.occurred_at)
        AND NOT EXISTS (SELECT 1 FROM user_inputs u WHERE u.thread_id = ${task.threadId} AND u.sender_kind <> 'internal'
          AND u.accepted_at > e.occurred_at)
      ORDER BY e.sequence DESC LIMIT 1`
    return said === undefined ? undefined : { ...task, attentionId: null }
  })

export class Shelves extends Context.Service<
  Shelves,
  {
    /** Puts a task on Scratch, or on the board with null, as the person or an agent on their word says. */
    shelve(input: {
      readonly taskId: string
      readonly shelf: 'scratch' | null
      readonly envelope: CommandEnvelope
    }): Effect.Effect<void, unknown>
    /** At launch: leads whose call asked only to be made a task, and whose task is one already, carry on. */
    readonly catchUp: Effect.Effect<void>
  }
>()('@althar/runtime/Shelves') {
  static readonly layer: Layer.Layer<Shelves, never, Store | Sessions | Runs | FollowUps | Live> = Layer.effect(
    Shelves,
    Effect.gen(function* () {
      const context = yield* Effect.context<Store>()
      const provide = <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.provideContext(effect, context)
      const instance = yield* Instance
      const sessions = yield* Sessions
      const runs = yield* Runs
      const followUps = yield* FollowUps
      const live = yield* Live

      /** Its lead told to carry on, by the press's own command: told once, however often this is given. */
      const carryOn = ({ threadId, commandId, attentionId }: AsideMade, afterRestart: boolean) =>
        Effect.gen(function* () {
          const said = yield* envelope('thread.send', { threadId, made: true }, commandId, instance.personId)
          if (attentionId !== null)
            return yield* runs
              .answerStuck({ envelope: said, attentionId, answer: { kind: 'tell', note: MADE, quiet: true }, afterRestart })
              .pipe(
                Effect.catchIf(
                  (error) => (error as { _tag?: string })._tag === 'AttentionClosed',
                  () =>
                    Effect.gen(function* () {
                      // Answered by the person's own words, it goes on with those. Answered by this, its step went on as Althar
                      // stopped, maybe before it was told: told now, by the same command, so once.
                      const sql = yield* SqlClient.SqlClient
                      const own = yield* sql`SELECT 1 FROM record_events WHERE aggregate_type = 'attention_request'
                        AND aggregate_id = ${attentionId} AND type = 'attention_request.answered' AND command_id = ${commandId}`
                      if (afterRestart && own.length > 0) yield* sessions.send({ envelope: said, threadId, body: MADE, quiet: true })
                    }),
                ),
              )
          if (Option.isNone(yield* sessions.running(threadId))) return yield* runs.answered({ envelope: said, threadId, body: MADE })
          yield* sessions.send({ envelope: said, threadId, body: MADE, quiet: true })
        })
      yield* followUps.after('Shelves.carryOn', ['AsideMade'], (made, { afterRestart }) => provide(carryOn(made, afterRestart)))

      const background = yield* Background
      const scope = yield* Effect.scope
      const catchUp = Effect.gen(function* () {
        for (const call of yield* callsToBeTask('board')) yield* oweMade(followUps, call)
      }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not look for leads whose aside is a task already', cause)))

      return Shelves.of({
        catchUp: Effect.asVoid(background.fork('Shelves.catchUp', provide(catchUp), scope)),
        shelve: ({ taskId, shelf, envelope: said }) =>
          provide(
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              let owed: Owed | undefined
              let made: AsideMade | undefined
              yield* sql
                .withTransaction(
                  Effect.gen(function* () {
                    const wait = shelf === null ? yield* waitOf(taskId) : undefined
                    yield* shelve(taskId, shelf, said.actorId)
                    if (wait === undefined) return
                    const { projectId, threadId, attentionId } = wait
                    made = { _tag: 'AsideMade', threadId, commandId: said.commandId, attentionId }
                    owed = yield* followUps.owe(projectId, made)
                  }),
                )
                .pipe(Effect.onError(() => (owed === undefined ? Effect.void : followUps.drop(owed))))
              if (owed !== undefined && made !== undefined)
                yield* Effect.uninterruptible(Effect.andThen(followUps.release(owed), live.publish(made)))
            }),
          ),
      })
    }),
  )
}
