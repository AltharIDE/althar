import { bumpRevision } from '@althar/persistence-sqlite'
import { Deferred, Duration, Effect, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { COMPACT } from '../briefs/compact'
import { filesForTurn } from '../input/sentFiles'
import type { InstanceInfo } from '../../store/instance/instance'
import { change, fact } from '../../store/records/records'
import { type Running, type SteeredTurn, type Store, steeredFor } from '../state'
import type { SessionTurnsDependencies } from './turns'

/*
 * What the person sends now while an agent works is said in the turn it is at, where its agent takes words into a turn
 * (its strategy's `steers`, and its connection saying so): the turn goes on, and reads them at its next step, rather than
 * being stopped and told them in a new one. Everywhere else, and whenever the agent can't take them, it is stopped and
 * told them as before (sessions.ts). Althar's queue stays what decides (docs/architecture/01, "Interruption"): the words
 * go into the turn's own delivery, recorded as given before they are said, as a turn's prompt is, so a restart never says
 * them twice; where the agent says no turn could take them, or doesn't answer, they go back to wait, in their place.
 */

/** How long the agent has to say it took the words before they go back to wait and its turn is stopped. */
const STEER_WAIT = Duration.seconds(10)

export interface SteeringDependencies {
  readonly imagesFor: SessionTurnsDependencies['imagesFor']
  readonly instance: InstanceInfo
  readonly personsTurn: SessionTurnsDependencies['personsTurn']
  readonly shownWhereRead: SessionTurnsDependencies['shownWhereRead']
  readonly threads: Map<string, Running>
}

export const makeSteering = (dependencies: SteeringDependencies) => {
  const { imagesFor, instance, shownWhereRead, threads } = dependencies

  /** Whether the turn can still be told: running, its own, and nothing taking the session or its folder away. */
  const open = (running: Running, turn: SteeredTurn) =>
    running.steered === turn &&
    running.turnRunning &&
    !running.stopping &&
    running.handover === 'none' &&
    running.moving !== true &&
    !running.moved &&
    threads.get(running.thread.threadId) === running

  /**
   * What the agent didn't take goes back to wait as it was, a note a note, and is no longer the turn's: unless the turn's
   * end put it back already, as it does its own.
   */
  const giveBack = (running: Running, turn: SteeredTurn, given: ReadonlyArray<{ readonly id: string; readonly state: string }>) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { thread } = running
      yield* sql.withTransaction(
        Effect.gen(function* () {
          for (const input of given) {
            const [now] = yield* sql<{ state: string }>`SELECT state FROM user_inputs WHERE id = ${input.id}`
            if (now?.state !== 'delivered') continue
            yield* sql`DELETE FROM turn_delivery_inputs WHERE delivery_id = ${turn.turnId} AND user_input_id = ${input.id}`
            const revision = yield* change('user_inputs', input.id, { state: input.state === 'noted' ? 'noted' : 'queued' })
            yield* fact({
              projectId: thread.projectId,
              aggregateType: 'user_input',
              aggregateId: input.id,
              revision,
              type: 'user_input.requeued',
              actorId: instance.systemId,
            })
          }
        }),
      )
      for (const input of given) {
        const at = turn.inputs.findIndex((one) => one.id === input.id)
        if (at !== -1) turn.inputs.splice(at, 1)
      }
    })

  /**
   * Says what waits in the turn running, where the person sent it now and its agent takes it: true once it has it. False
   * where it can't, or didn't take it, which leaves the words waiting, for its turn to be stopped and the next to say them.
   */
  const steer = (running: Running): Effect.Effect<boolean, never, Store> =>
    Effect.gen(function* () {
      const turn = running.steered
      if (
        turn === undefined ||
        running.entry.definition.strategy.steers !== true ||
        !running.connection.info.steering ||
        // What waits for the person's own word, a goal's round, go as a turn says them.
        running.blockedInputs !== undefined ||
        running.goalRoundTurn !== undefined
      )
        return false
      // Only once its prompt has gone out: before, the agent has no turn of Althar's to take them in.
      const sent = running.promptSent
      if (sent !== null) yield* Effect.timeoutOption(Deferred.await(sent), Duration.seconds(5))
      if (!open(running, turn)) return false
      const sql = yield* SqlClient.SqlClient
      const { thread } = running
      const read = () => sql<{
        id: string
        body: string
        disposition: string
        dictated: number
        state: string
        author: string
        senderKind: string
        shown: number
        given: number
      }>`
        SELECT i.id, i.body, i.disposition, i.dictated, i.state, i.sender_kind, a.kind AS author,
          EXISTS (SELECT 1 FROM thread_items ti WHERE ti.user_input_id = i.id) AS shown,
          EXISTS (SELECT 1 FROM turn_delivery_inputs di JOIN turn_deliveries d ON d.id = di.delivery_id
            WHERE di.user_input_id = i.id AND d.delivered_at IS NOT NULL) AS given
        FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
        WHERE i.thread_id = ${thread.threadId} AND i.state IN ('queued', 'noted')
        ORDER BY i.sequence`
      // All that waits, in its order, as the next turn would take it: up to a compaction, which is a turn of its own. Only
      // what no agent was given before, so nothing is said again that a turn may have acted on.
      const waiting = yield* read()
      const compactAt = waiting.findIndex((input) => input.body === COMPACT)
      const inputs = compactAt === -1 ? waiting : waiting.slice(0, compactAt)
      if (
        !inputs.some((input) => input.state === 'queued' && input.disposition === 'interrupt_and_continue') ||
        inputs.some((input) => input.given !== 0)
      )
        return false
      const ids = inputs.map((input) => input.id)
      // Their images and files go after the words, as in a prompt. One the agent can't have is said in a turn, with why.
      const images = yield* imagesFor(ids, running.connection.info.images)
      const linked = yield* filesForTurn(ids)
      if (images.withheld.size > 0 || linked.gone.size > 0) return false
      const parts = inputs.flatMap((input) => [...(images.images.get(input.id) ?? []), ...(linked.files.get(input.id) ?? [])])
      // Given with the turn's delivery before they are said, as a turn's prompt is: after a crash, the turn may have read them.
      const claimed = yield* sql.withTransaction(
        Effect.gen(function* () {
          const still = yield* read()
          if (!open(running, turn) || still.length !== waiting.length || still.some((input, index) => input.id !== waiting[index]?.id))
            return false
          const [delivery] = yield* sql<{ revision: number; last: number }>`
            SELECT d.revision, COALESCE((SELECT max(position) FROM turn_delivery_inputs WHERE delivery_id = d.id), 0) AS last
            FROM turn_deliveries d WHERE d.id = ${turn.turnId} AND d.state = 'delivered'`
          if (delivery === undefined) return false
          for (const [index, input] of inputs.entries()) {
            yield* sql`INSERT INTO turn_delivery_inputs ${sql.insert({ projectId: thread.projectId, deliveryId: turn.turnId, userInputId: input.id, position: delivery.last + index + 1 })}`
            const revision = yield* change('user_inputs', input.id, { state: 'delivered' })
            yield* fact({
              projectId: thread.projectId,
              aggregateType: 'user_input',
              aggregateId: input.id,
              revision,
              type: 'user_input.delivered',
              payload: { steered: true },
              actorId: instance.systemId,
            })
          }
          yield* fact({
            projectId: thread.projectId,
            aggregateType: 'turn_delivery',
            aggregateId: turn.turnId,
            revision: yield* bumpRevision('turn_deliveries', turn.turnId, delivery.revision),
            type: 'turn_delivery.steered',
            payload: { inputs: ids },
            actorId: instance.systemId,
          })
          turn.inputs.push(...inputs.map(({ id, state, author, senderKind }) => ({ id, state, author, senderKind })))
          // Shown where the agent reads them, as a turn's are, and what it says next after them: how never stops the words going.
          yield* shownWhereRead(running, turn.turnId, inputs).pipe(
            Effect.catchCause((cause) => Effect.logWarning('Could not show what was said in a turn where it was read', cause)),
          )
          turn.split = true
          return true
        }),
      )
      if (!claimed) return false
      // Not answered in time, it is taken as not taken: stopped and told again, its turn may read them twice, never none.
      const took = yield* running.agent.steer(steeredFor(inputs), parts).pipe(
        Effect.timeoutOption(STEER_WAIT),
        Effect.map(Option.getOrElse(() => false)),
        Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not steer a turn', cause), false)),
      )
      if (!took) {
        yield* giveBack(running, turn, inputs).pipe(
          Effect.catchCause((cause) => {
            for (const one of turn.inputs) if (inputs.some((input) => input.id === one.id)) one.untaken = true
            return Effect.logWarning('Could not put back what an agent didn’t take', cause)
          }),
        )
        return false
      }
      // What the person said in the thread makes it their turn: where its worktrees stand is kept for Ship, as one begun so.
      if (thread.role === 'task' && !turn.persons && inputs.some((input) => input.shown === 1)) {
        turn.persons = true
        yield* dependencies
          .personsTurn({ taskId: thread.taskId, threadId: thread.threadId, sessionId: running.sessionId, deliveryId: turn.turnId })
          .pipe(Effect.catchCause((cause) => Effect.logWarning('Could not keep where the person’s turn began', cause)))
      }
      return true
    }).pipe(Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not say what was sent now in the turn running', cause), false)))

  return { steer }
}
