import { ActorId, AggregateType, CommandId, Ids, newId, now, ProjectId, RecordEventId, Timestamp } from '@althar/domain'
import { Context, Effect, Layer, PubSub, Schema, type Scope } from 'effect'
import { SecureRandom } from 'effect/crypto'
import { SqlClient, type SqlError, SqlSchema } from 'effect/sql'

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
     */
    notify(change: ChangeInput): Effect.Effect<void, SqlError.SqlError | Schema.SchemaError>
    /** Changes after `cursor`, oldest first, at most `limit` of them. A client resumes from the last cursor it saw. */
    changesSince(cursor: number, limit: number): Effect.Effect<ReadonlyArray<Change>, SqlError.SqlError | Schema.SchemaError>
    /**
     * Listens for the feed to grow, from now until the scope closes: the
     * effect it gives waits until something is added, or returns at once if
     * something was since it last returned. It wakes once what was added is
     * committed (a transaction's as it ends, and not at all where it is rolled
     * back), so a reader on any connection reads what woke it.
     */
    readonly listen: Effect.Effect<Effect.Effect<void>, never, Scope.Scope>
  }
>()('@althar/persistence-sqlite/Ledger') {
  static readonly layer: Layer.Layer<Ledger, never, SqlClient.SqlClient | SecureRandom.SecureRandom> = Layer.effect(
    Ledger,
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const crypto = yield* SecureRandom.SecureRandom
      // Each listener needs only to know something was added since it last looked, and is told once it is committed: as
      // its transaction ends, or at once outside one, or from a fiber a transaction left going as it ended, whose write
      // that end can't wait for.
      const grew = yield* PubSub.sliding<void>(1)
      const publish = Effect.asVoid(PubSub.publish(grew, undefined))
      const signal = sql.afterCommit(publish).pipe(Effect.catchDefect(() => publish))

      /*
       * A change on the feed, with its checkpoint made in the same statement:
       * the trigger that would set one after it (0086) is left nothing to do,
       * so a change costs one write, not a second to its row and index.
       */
      const feed = (change: ChangeInput, changedAt: string) =>
        sql`INSERT INTO change_log (project_id, aggregate_type, aggregate_id, aggregate_revision, changed_at, checkpoint)
          VALUES (${change.projectId ?? null}, ${change.aggregateType}, ${change.aggregateId}, ${change.aggregateRevision}, ${changedAt},
            lower(hex(randomblob(16))))`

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
        yield* feed(event, occurredAt)
        yield* signal
        return yield* Schema.decodeUnknownEffect(RecordedEvent)({ sequence: row?.sequence, id, occurredAt })
      }, sql.withTransaction)

      const notify = Effect.fn('Ledger.notify')(function* (input: ChangeInput) {
        const change = yield* Schema.decodeUnknownEffect(ChangeInput)(input)
        yield* feed(change, yield* now)
        yield* signal
      })

      const findChanges = SqlSchema.findAll({
        Request: Schema.Struct({ cursor: Schema.Int, limit: Schema.Int }),
        Result: Change,
        execute: ({ cursor, limit }) => sql`SELECT * FROM change_log WHERE cursor > ${cursor} ORDER BY cursor LIMIT ${limit}`,
      })

      const changesSince = Effect.fn('Ledger.changesSince')(function* (cursor: number, limit: number) {
        return yield* findChanges({ cursor, limit: Math.max(1, Math.min(limit, 1000)) })
      })

      const listen = Effect.map(PubSub.subscribe(grew), (subscription) => Effect.asVoid(PubSub.take(subscription)))

      return Ledger.of({ record, notify, changesSince, listen })
    }),
  )
}
