import { Effect, Option, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../store/instance/instance'

/** What the record keeps of a definition: which number it is, and where the automation stands with it, where that moved. */
const saidOf = Schema.decodeUnknownOption(
  Schema.fromJsonString(
    Schema.Struct({
      definition: Schema.optional(Schema.Int),
      state: Schema.optional(Schema.String),
      on: Schema.optional(Schema.Boolean),
    }),
  ),
)

/**
 * The definitions the person said yes to, by number, the latest last: one they made themselves, wrote while it was on or
 * paused, or turned on; and what the coordinator made of one of those where it reached no further, so it didn't wait for
 * them. One the coordinator proposed or widened is none until they turn it on. An earlier Althar had the coordinator turn one
 * on as the person said to, and that was their yes to it as it stood: its record says no definition, which every one since
 * does.
 */
export const approvedOf = (automationId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const { coordinatorId, systemId } = yield* Instance
    const events = yield* sql<{ type: string; actorId: string; payload: string }>`
      SELECT type, actor_id, payload FROM record_events
      WHERE aggregate_type = 'automation' AND aggregate_id = ${automationId}
        AND type IN ('automation.made', 'automation.changed', 'automation.turned_on')
      ORDER BY sequence`
    const approved: Array<number> = []
    let number = 1
    // Whether it waits for the person to turn it on.
    let waits = false
    for (const event of events) {
      const said = Option.getOrUndefined(saidOf(event.payload))
      const theirs = event.actorId !== coordinatorId && event.actorId !== systemId
      const had = approved.at(-1) === number
      if (event.type === 'automation.made') waits = said?.on !== true
      else if (event.type === 'automation.turned_on') waits = false
      else {
        number = said?.definition ?? number + 1
        if (said?.state !== undefined) waits = said.state === 'proposed'
      }
      const before = event.type === 'automation.made' ? said?.on === true : said?.definition === undefined
      const yes =
        event.type !== 'automation.changed' ? theirs || before : said?.state !== 'proposed' && (theirs ? had || !waits : had && !waits)
      if (yes && approved.at(-1) !== number) approved.push(number)
    }
    return approved
  })

/** Whether an automation was paused, by the person or by itself, since the change that made one of its definitions. */
export const pausedSince = (automationId: string, number: number) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const events = yield* sql<{ type: string; payload: string }>`
      SELECT type, payload FROM record_events
      WHERE aggregate_type = 'automation' AND aggregate_id = ${automationId}
        AND type IN ('automation.changed', 'automation.paused', 'automation.paused_itself')
      ORDER BY sequence`
    const made = events.findLastIndex(
      (event) => event.type === 'automation.changed' && Option.getOrUndefined(saidOf(event.payload))?.definition === number,
    )
    return events.slice(made + 1).some((event) => event.type !== 'automation.changed')
  })
