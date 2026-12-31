import { Effect, Option, Schema } from 'effect'
import { SqlClient, type SqlError } from 'effect/sql'

/*
 * Which words of a draft the person typed themselves. What an agent wrote is
 * cleaned as it goes outside (`forHost`), and the person's own words go as
 * they wrote them, so each change of a draft says in its fact which of its
 * parts are the person's by then (`typed`): its latest change has them all. A
 * draft drafted again is its agent's, and one changed before facts said so is
 * cleaned.
 */

/** What a change of a draft says in its fact, or what reads it. */
export type Said =
  | Readonly<Record<string, unknown>>
  | Effect.Effect<Readonly<Record<string, unknown>>, SqlError.SqlError, SqlClient.SqlClient>

const Typed = Schema.fromJsonString(Schema.Struct({ typed: Schema.optional(Schema.Array(Schema.String)) }))

/** The parts of a draft that are the person's own, by name. */
export const typedParts = (aggregate: 'review_draft' | 'issue_draft', draftId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [last] = yield* sql<{ payload: string }>`
      SELECT payload FROM record_events WHERE aggregate_type = ${aggregate} AND aggregate_id = ${draftId}
        AND type IN ('review_draft.changed', 'review_draft.redrafted', 'issue_draft.changed')
      ORDER BY sequence DESC LIMIT 1`
    const said = last === undefined ? undefined : Option.getOrUndefined(Schema.decodeUnknownOption(Typed)(last.payload))
    return new Set(said?.typed ?? [])
  })

/** What a change of a draft says of them: those that were, and those whose words it changes; nothing where there are none. */
export const typedNow = (were: ReadonlySet<string>, changed: ReadonlyArray<readonly [part: string, was: string, now: string]>) => {
  const typed = [...new Set([...were, ...changed.filter(([, was, now]) => was !== now).map(([part]) => part)])]
  return typed.length === 0 ? {} : { typed }
}
