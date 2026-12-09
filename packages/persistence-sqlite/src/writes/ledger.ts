import { ActorId, AggregateType, CommandId, Ids, newId, now, ProjectId, RecordEventId, Timestamp } from '@althar/domain'
import { Context, Effect, Layer, Queue, Schema, type Scope } from 'effect'
import { SecureRandom } from 'effect/crypto'
import { SqlClient, type SqlError, SqlSchema } from 'effect/sql'

import { keepWhatChangesAreOf } from './changeOf'

/** A fact to add to the operational record. */
export const RecordEventInput = Schema.Struct({
  /** The project the fact belongs to; absent only for facts about a device, such as an agent installation. */
  projectId: Schema.optional(ProjectId),
  aggregateType: AggregateType,
  aggregateId: Schema.String,
  aggregateRevision: Schema.Int.check(Schema.isGreaterThanOrEqualTo(1)),
  type: Schema.String.check(Schema.isPattern(/^[a-z][a-z_]*(\.[a-z_]+)+$/)),
  /** The version of the payload's shape. Events are kept for good, so a reader can tell old shapes from new. */
  schemaVersion: Schema.optional(Schema.Int.check(Schema.isGreaterThanOrEqualTo(1))),
  payload: Schema.Unknown,
  actorId: ActorId,
  commandId: Schema.optional(CommandId),
})
export type RecordEventInput = typeof RecordEventInput.Type

export const RecordedEvent = Schema.Struct({
  sequence: Schema.Int,
  id: RecordEventId,
  occurredAt: Timestamp,
})
export type RecordedEvent = typeof RecordedEvent.Type

/** A change to put on the client feed. */
export const ChangeInput = Schema.Struct({
  projectId: Schema.optional(ProjectId),
  aggregateType: AggregateType,
  aggregateId: Schema.String,
  aggregateRevision: Schema.Int.check(Schema.isGreaterThanOrEqualTo(1)),
})
export type ChangeInput = typeof ChangeInput.Type

/** One entry of the client change feed: which aggregate changed, and its revision since. */
export const Change = Schema.Struct({
  cursor: Schema.Int,
  projectId: Schema.NullOr(ProjectId),
  aggregateType: AggregateType,
  aggregateId: Schema.String,
  aggregateRevision: Schema.Int,
  changedAt: Timestamp,
})
export type Change = typeof Change.Type

/**
 * What a change being made now is caused by: the actor making it, and the command it answers, where one is. Set where a
 * command is answered (the runtime's API, around each command's handler); a change made under it names both, beside it
 * (0122). A fact's own actor and command come first; a change made with none set, Althar's own work, names nobody.
 * What a fiber the command started writes once it has answered (an agent's turn it sent, say) is that work's own, not
 * the command's: its handler closes it (`open`) as it answers.
 */
export interface ChangeCause {
  readonly actorId: string
  readonly commandId?: string | undefined
  /** Whether the command is still being answered; absent, it is. */
  open?: boolean
}

/** The cause a change made now names, where it names one: none once the command it was set for has answered. */
const causeNow = (cause: ChangeCause | null) => (cause === null || cause.open === false ? null : cause)
export const ChangeCause = Context.Reference<ChangeCause | null>('@althar/persistence-sqlite/ChangeCause', {
  defaultValue: () => null,
})

/**
 * The operational record and the client change feed (docs/architecture/07).
 * Recording a fact also tells clients the aggregate changed, in the same
 * transaction as the caller's write.
 */
export class Ledger extends Context.Service<
  Ledger,
  {
    record(input: RecordEventInput): Effect.Effect<RecordedEvent, SqlError.SqlError | Schema.SchemaError>
    /**
     * Tells clients an aggregate changed without adding a fact to the record,
     * for changes that are not facts a person would look up, such as a thread
     * item growing as an agent streams its message (docs/architecture/02).
     * Its cursor: what an object made of it is made at, at least.
     */
    notify(change: ChangeInput): Effect.Effect<number, SqlError.SqlError | Schema.SchemaError>
    /** Changes after `cursor`, oldest first, at most `limit` of them. A client resumes from the last cursor it saw. */
    changesSince(cursor: number, limit: number): Effect.Effect<ReadonlyArray<Change>, SqlError.SqlError | Schema.SchemaError>
    /**
     * Keeps the task and thread of up to `limit` more of the feed's changes from before the ledger kept them as it
     * added each (0112), the newest of them first, as they are worked out now (`changeOf.ts`). Whether any are left.
     */
    fillHistory(limit: number): Effect.Effect<boolean, SqlError.SqlError>
    /**
     * Listens for the feed to grow, from now until the scope closes: the
     * queue it gives holds one wake once something is added, however much
     * was since it was last taken from. It is offered the wake once what was
     * added is committed (a transaction's as it ends, and not at all where it
     * is rolled back), so a reader on any connection reads what woke it; and
     * in that step, so the wake waits in the queue until it is taken, where
     * the runtime's registry of background work sees it (`loop.listen`).
     */
    readonly listen: Effect.Effect<Queue.Dequeue<void>, never, Scope.Scope>
  }
>()('@althar/persistence-sqlite/Ledger') {
  static readonly layer: Layer.Layer<Ledger, never, SqlClient.SqlClient | SecureRandom.SecureRandom> = Layer.effect(
    Ledger,
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const crypto = yield* SecureRandom.SecureRandom
      // Each listener needs only to know something was added since it last looked, and is told once it is committed: as
      // its transaction ends, or at once outside one. A fiber a transaction left going can't add once it ended: the
      // client refuses its statement there. Each has a queue of its own, offered in the step that tells it, rather than
      // a PubSub's subscription, which hands the wake straight to a fiber waiting on it, out of sight until it runs.
      const listening = new Set<Queue.Queue<void>>()
      // Offered to every listener before any is woken, as one woken may run there and then and listen anew.
      const signal = sql.afterCommit(
        Effect.sync(() => {
          const now = [...listening]
          for (const one of now) Queue.offerUnsafe(one, undefined)
          for (const one of now) Queue.flushUnsafe(one)
        }),
      )

      /*
       * A change on the feed, with its checkpoint made in the same statement:
       * the trigger that would set one after it (0086) is left nothing to do,
       * so a change costs one write to its row and index, not two. What it is
       * of, its task and its thread, is kept beside it, in a row of its own
       * worked out from the rows it names as they stand now (`changeOf.ts`):
       * one a reader meets before that row is worked out as it reads it. Its
       * place in its log, its project's or, where it is of none, the workspace's
       * own, the one after the log's last, is taken in the same statement, by
       * the trigger that keeps them (0121).
       */
      const feed = (change: ChangeInput, changedAt: string, by?: ChangeCause) =>
        Effect.gen(function* () {
          const [added] = yield* sql<{ cursor: number }>`
            INSERT INTO change_log (project_id, aggregate_type, aggregate_id, aggregate_revision, changed_at, checkpoint)
            VALUES (${change.projectId ?? null}, ${change.aggregateType}, ${change.aggregateId}, ${change.aggregateRevision}, ${changedAt},
              lower(hex(randomblob(16))))
            RETURNING cursor`
          const cursor = added?.cursor ?? null
          yield* sql.unsafe(keepWhatChangesAreOf('c.cursor = ?'), [cursor])
          // Who made it and why, where anyone did: Althar's own work, as an agent's message streams, writes nothing more.
          const cause = by ?? causeNow(yield* ChangeCause)
          if (cause !== null)
            yield* sql`INSERT INTO change_log_causes (cursor, actor_id, command_id) VALUES (${cursor}, ${cause.actorId}, ${cause.commandId ?? null})`
          return cursor ?? 0
        })

      const record = Effect.fn('Ledger.record')(function* (input: RecordEventInput) {
        const event = yield* Schema.decodeUnknownEffect(RecordEventInput)(input)
        const id = yield* Effect.provideService(newId(Ids.recordEvent), SecureRandom.SecureRandom, crypto)
        const occurredAt = yield* now
        const [row] = yield* sql<{ sequence: number }>`
          INSERT INTO record_events ${sql.insert({
            id,
            projectId: event.projectId ?? null,
            aggregateType: event.aggregateType,
            aggregateId: event.aggregateId,
            aggregateRevision: event.aggregateRevision,
            type: event.type,
            schemaVersion: event.schemaVersion ?? 1,
            payload: JSON.stringify(event.payload ?? {}),
            actorId: event.actorId,
            commandId: event.commandId ?? null,
            occurredAt,
          })}
          RETURNING sequence`
        // A fact names who made it; its command, or the one being answered where the same actor answers it.
        const answering = causeNow(yield* ChangeCause)
        const commandId = event.commandId ?? (answering?.actorId === event.actorId ? answering.commandId : undefined)
        yield* feed(event, occurredAt, { actorId: event.actorId, commandId })
        yield* signal
        return yield* Schema.decodeUnknownEffect(RecordedEvent)({ sequence: row?.sequence, id, occurredAt })
      }, sql.withTransaction)

      const notify = Effect.fn('Ledger.notify')(function* (input: ChangeInput) {
        const change = yield* Schema.decodeUnknownEffect(ChangeInput)(input)
        // The change, what it is of and its cause land together, a savepoint in a caller's transaction: a watch never
        // reads the change without who caused it.
        const cursor = yield* sql.withTransaction(feed(change, yield* now))
        yield* signal
        return cursor
      })

      const findChanges = SqlSchema.findAll({
        Request: Schema.Struct({ cursor: Schema.Int, limit: Schema.Int }),
        Result: Change,
        execute: ({ cursor, limit }) => sql`SELECT * FROM change_log WHERE cursor > ${cursor} ORDER BY cursor LIMIT ${limit}`,
      })

      const changesSince = Effect.fn('Ledger.changesSince')(function* (cursor: number, limit: number) {
        return yield* findChanges({ cursor, limit: Math.max(1, Math.min(limit, 1000)) })
      })

      // A batch is the `limit` changes below where the fill stands, found by their cursors, kept in one statement with
      // where it stands now; once none is left below, so is the row that says where.
      const fillHistory = Effect.fn('Ledger.fillHistory')(function* (limit: number) {
        const [history] = yield* sql<{ unfilledBefore: number }>`SELECT unfilled_before FROM change_log_history`
        if (history === undefined) return false
        const before = history.unfilledBefore
        const [last] = yield* sql<{ cursor: number }>`
            SELECT cursor FROM change_log WHERE cursor < ${before} ORDER BY cursor DESC LIMIT 1 OFFSET ${Math.max(1, limit) - 1}`
        const from = last?.cursor ?? 0
        yield* sql.unsafe(keepWhatChangesAreOf('c.cursor >= ? AND c.cursor < ?'), [from, before])
        if (last === undefined) yield* sql`DELETE FROM change_log_history`
        else yield* sql`UPDATE change_log_history SET unfilled_before = ${from}`
        return last !== undefined
      }, sql.withTransaction)

      const listen = Effect.acquireRelease(
        Effect.tap(Queue.sliding<void>(1), (one) => Effect.sync(() => void listening.add(one))),
        (one) =>
          Effect.andThen(
            Effect.sync(() => void listening.delete(one)),
            Queue.shutdown(one),
          ),
      )

      return Ledger.of({ record, notify, changesSince, fillHistory, listen })
    }),
  )
}
