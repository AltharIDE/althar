import { Effect, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import type { ToolAccess } from '../agents/tools/toolServer'
import { Instance } from '../store/instance/instance'
import { envelope } from '../store/records/envelope'
import type { StuckInfo } from '../workflow/runs/runRecords'
import { Runs } from '../workflow/runs/runs'
import { personsWords } from './taskActions'

/** What message_lead takes, as it decodes it and as an agent reads it. */
export const Passed = Schema.Struct({
  task: Schema.String,
  message: Schema.String,
  now: Schema.optional(Schema.Boolean),
  answers_question: Schema.optional(Schema.Boolean),
})
export const PASSED_INPUT = {
  type: 'object',
  properties: {
    task: { type: 'string' },
    message: { type: 'string' },
    now: { type: 'boolean' },
    answers_question: {
      type: 'boolean',
      description:
        "True where this is the person's answer, given in this turn, to what the task's lead waits on them for: its question closes, and it carries on.",
    },
  },
  required: ['task', 'message'],
}

/**
 * A message passed on to a task's lead (`message_lead`) that may be the person's answer to what it waits on them for: given in a
 * turn of theirs, it closes the question as their own words in the task would, and its lead carries on (`answered`). Anything
 * else leaves the question theirs, and `open` says so to whoever passes it on.
 */
export const passAnswer = (access: ToolAccess, task: { readonly id: string; readonly threadId: string }, note: string, answers: boolean) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [call] = yield* sql<{ id: string; payload: string }>`
      SELECT id, payload FROM attention_requests WHERE task_id = ${task.id} AND kind = 'stuck' AND state = 'open'`
    const info = call === undefined ? undefined : (JSON.parse(call.payload) as StuckInfo)
    if (call === undefined || info?.why !== 'waiting_on_person') return { answered: false, open: '' }
    const byPerson = (yield* personsWords(access)) !== undefined
    if (byPerson && answers) {
      const instance = yield* Instance
      const answered = yield* (yield* Runs)
        .answerStuck({
          envelope: yield* envelope('thread.send', { threadId: task.threadId, note }, undefined, instance.coordinatorId),
          attentionId: call.id,
          answer: { kind: 'tell', note, quiet: true },
        })
        .pipe(
          Effect.as(true),
          // Answered meanwhile: passed on as any message is.
          Effect.catchIf(
            (error) => (error as { _tag?: string })._tag === 'AttentionClosed',
            () => Effect.succeed(false),
          ),
        )
      return { answered, open: '' }
    }
    const how = byPerson
      ? ': if they have given it, pass it on with answers_question'
      : ', which only a turn the person started can pass on'
    return { answered: false, open: ` Its lead still waits for the person's answer to “${info.detail ?? ''}”${how}.` }
  })
