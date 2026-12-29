import { Commands } from '@althar/persistence-sqlite'
import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { linkQueuedAnswers } from '../../../src/policy/permissions/questions'
import * as Runtime from '../../../src/runtime'
import { Instance } from '../../../src/store/instance/instance'
import { runtime, task } from '../../support/support'

/** Every question here is asked and answered in the same words, at the same time: only its command tells one from another. */
const AT = '2026-01-01T00:00:00.000Z'
const PAYLOAD = JSON.stringify({ fields: [{ id: 'go', question: 'Proceed?', options: [] }], answers: { go: { values: [], words: 'Yes' } } })

interface On {
  readonly projectId: ProjectId
  readonly threadId: string
}

const answered = ({ projectId, threadId }: On, n: number) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const id = `attn_${String(n).padStart(32, '0')}`
    yield* sql`INSERT INTO attention_requests ${sql.insert({ id, projectId, threadId, kind: 'question', payload: PAYLOAD, state: 'answered', createdAt: AT, answeredAt: AT })}`
    return id
  })

/** A message put in the thread's queue by a command that carried `payload`, as an earlier release's `Sessions.send` did. */
const queued = ({ projectId, threadId }: On, n: number, payload: object, state = 'queued') =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const commands = yield* Commands
    const instance = yield* Instance
    const id = `input_${String(n).padStart(32, '0')}`
    const envelope = yield* Runtime.envelope('thread.send', payload)
    yield* commands.execute({
      envelope,
      projectId,
      result: Schema.Void,
      handle: Effect.asVoid(
        sql`INSERT INTO user_inputs ${sql.insert({ id, projectId, threadId, sequence: 1_000 + n, commandId: envelope.commandId, disposition: 'after_current', body: 'Proceed? Yes', authorActorId: instance.systemId, state, acceptedAt: AT })}`,
      ),
    })
    return id
  })

describe('answers an earlier release left in the queue', () => {
  it.live('are each given the question their command named, once for a store, whatever others were answered in the same words', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { project, task: created } = yield* task()
      const { threadId } = created
      const on = { projectId: project.projectId as ProjectId, threadId }
      const first = yield* answered(on, 1)
      const direct = yield* answered(on, 2)
      const third = yield* answered(on, 3)
      const delivered = yield* answered(on, 4)
      const one = yield* queued(on, 1, { threadId, answered: first }, 'noted')
      const three = yield* queued(on, 2, { threadId, answered: third })
      yield* queued(on, 3, { threadId, answered: delivered }, 'delivered')
      // One of Althar's own that tells no answer.
      yield* queued(on, 4, { threadId })
      const told = Effect.gen(function* () {
        yield* linkQueuedAnswers
        const rows = yield* sql<{ id: string; toldAs: string | null }>`
          SELECT id, payload ->> '$.toldAs' AS told_as FROM attention_requests WHERE kind = 'question' ORDER BY id`
        return Object.fromEntries(rows.map((row) => [row.id, row.toldAs]))
      })
      const kept = sql`SELECT key FROM settings WHERE key = 'questions.queued_answers_linked'`
      assert.lengthOf(yield* kept, 0, 'a new store, with nothing to look for as it was opened')
      assert.deepStrictEqual(yield* told, { [first]: one, [direct]: null, [third]: three, [delivered]: null })
      assert.lengthOf(yield* kept, 1)
      // Looked for once: a store opened again isn't read through again.
      yield* sql`UPDATE attention_requests SET payload = json_remove(payload, '$.toldAs')`
      assert.deepStrictEqual(yield* told, { [first]: null, [direct]: null, [third]: null, [delivered]: null })
    }).pipe(Effect.provide(runtime())),
  )
})
