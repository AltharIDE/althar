import { Ids, newId } from '@althar/domain'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import type { ToolAccess } from '../../src/agents/tools/toolServer'
import * as Runtime from '../../src/runtime'
import { Sessions } from '../../src/sessions/sessions'
import { timestamp } from '../../src/store/records/records'

type From = 'window' | 'socket' | 'news'

/**
 * A turn of the coordinator's, with what it carries in order: the person's messages from the window, a socket's, which
 * give none of their word, or Althar's news, with the origin the runtime gives the turn. The ids of its messages.
 */
export const turn = (access: ToolAccess, ...said: ReadonlyArray<readonly [body: string, from: From]>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`UPDATE turn_deliveries SET state = 'completed', ended_at = ${yield* timestamp} WHERE thread_id = ${access.threadId} AND state = 'delivered'`
    const ids: Array<string> = []
    for (const [body, from] of said) {
      const accepted = yield* (yield* Sessions).send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: access.threadId,
        body,
        sender: from === 'news' ? { kind: 'internal' } : { kind: from },
        origin: from === 'news' ? 'news' : 'system',
      })
      ids.push(accepted.inputId)
    }
    const turnId = yield* newId(Ids.turnDelivery)
    const froms = said.map(([, from]) => from)
    const origin = froms.includes('window') ? 'person' : froms.includes('news') ? 'news' : 'system'
    yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: turnId, projectId: access.projectId, threadId: access.threadId, providerSessionId: access.sessionId, controllerGeneration: 1, state: 'delivered', origin, requestedAt: yield* timestamp, deliveredAt: yield* timestamp })}`
    for (const [index, userInputId] of ids.entries())
      yield* sql`INSERT INTO turn_delivery_inputs ${sql.insert({ projectId: access.projectId, deliveryId: turnId, userInputId, position: index + 1 })}`
    return ids
  })
