import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { type QuestionPayload, questionTitle } from '../../policy/permissions/questions'
import { contentOf } from '../../store/threads/itemContent'
import { PASSED_ON } from '../state'

/** At most this much of one thing said, and of them all: the brief stays proportionate, the latest kept where it runs over. */
const EACH = 1_500
const ALL = 6_000

/**
 * A preset changed on a task, as its thread says it (coordinator/taskActions.ts, `shapeSaid`, through `saidOn`): "The
 * coordinator made it a Change: …", "Its lead made it a Prototype: …".
 */
const PRESET_CHANGED = /^(Its lead|The coordinator|The lead of “[^”]*”) made it an? /

const cut = (text: string) => (text.length > EACH ? `${text.slice(0, EACH)}…` : text)

/** The person's own word, as the runtime takes it (sessions/sessions.ts, `personSays`): from their window or a paired device, never a socket's. */
const THEIRS = `('window', 'paired_device')`

/** What a lead asked the person, in a line: a question card's headline, or what it said it waited on. */
const askedOf = (kind: string, payload: string) => {
  try {
    const asked = JSON.parse(payload) as Record<string, unknown>
    if (kind === 'question' && typeof asked.message === 'string' && Array.isArray(asked.fields))
      return questionTitle(asked as unknown as QuestionPayload)
    const said = [asked.question, asked.message, asked.summary].find((one) => typeof one === 'string' && one.trim() !== '')
    return typeof said === 'string' ? said : null
  } catch {
    return null
  }
}

/**
 * What the task's ask became after it started, for its reviewer: the person's own words in its thread, their answers to
 * what its lead asked them, what the coordinator passed on for them, and a preset changed on it, oldest first, with what was asked first left out (the
 * brief says that already). Only what was asked: never the lead's words, nor its account of what it did, so the review
 * reads the work against what is wanted rather than against what the lead chose. None where nothing was said since.
 */
export const askedSince = (task: { readonly taskId: string }) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [thread] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${task.taskId} AND kind = 'task'`
    if (thread === undefined) return []
    const inputs = yield* sql<{ id: string; body: string; at: string; person: number; internal: number; asked: number }>`
      SELECT i.id, i.body, i.accepted_at AS at, (a.kind = 'person' AND i.sender_kind IN ${sql.unsafe(THEIRS)}) AS person,
        i.sender_kind = 'internal' AS internal,
        EXISTS (SELECT 1 FROM task_request_inputs q WHERE q.task_id = ${task.taskId} AND q.user_input_id = i.id) AS asked
      FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
      WHERE i.thread_id = ${thread.id} AND i.state NOT IN ('withdrawn', 'superseded')
      ORDER BY i.accepted_at, i.sequence`
    const notices = yield* sql<{ content: string; at: string }>`
      SELECT content, created_at AS at FROM thread_items
      WHERE thread_id = ${thread.id} AND kind = 'notice' AND undone_at IS NULL ORDER BY sequence`
    // Their answers to what its lead asked them, and only its lead, which reach the lead with no message of theirs in the thread: a question
    // card's (policy/permissions/questions.ts) or a call a step waits on told something (workflow/runs/recovery.ts), not
    // one only handing the step on, waiting or abandoning it.
    const answers = yield* sql<{ kind: string; payload: string; reason: string | null; at: string; told: string | null }>`
      SELECT r.kind, r.payload, d.reason, d.decided_at AS at,
        (SELECT e.payload FROM record_events e WHERE e.aggregate_type = 'attention_request' AND e.aggregate_id = r.id
          AND e.type = 'attention_request.answered' ORDER BY e.sequence DESC LIMIT 1) AS told
      FROM decisions d JOIN attention_requests r ON r.id = d.attention_request_id
      JOIN actors a ON a.id = d.decided_by_actor_id
      LEFT JOIN node_attempts t ON t.id = r.node_attempt_id LEFT JOIN nodes n ON n.id = t.node_id
      -- Asked by its lead: a card in the task's thread, never a reviewer's in its own; a call its lead's step waits on.
      WHERE r.task_id = ${task.taskId} AND d.outcome = 'answer'
        AND (r.kind = 'question' AND r.thread_id = ${thread.id} OR r.kind = 'stuck' AND n.node_key = 'implement')
        AND a.kind = 'person' AND d.sender_kind IN ${sql.unsafe(THEIRS)}
      ORDER BY d.decided_at`
    const said = [
      ...inputs.flatMap((input) => {
        const body = input.body.trim()
        if (input.person === 1) return body === '' || input.asked === 1 ? [] : [{ at: input.at, line: `- The person: ${cut(body)}` }]
        // The coordinator's, for the person, as Althar wrote it for it (message_lead's quiet input); another task's lead's
        // is that lead's, not theirs, and words that only look like it, sent from a socket, are nobody's.
        return input.internal === 1 && input.body.startsWith(PASSED_ON)
          ? [{ at: input.at, line: `- The coordinator, for the person: ${cut(input.body.slice(PASSED_ON.length).trim())}` }]
          : []
      }),
      ...answers.flatMap((answer) => {
        const words = answer.reason?.trim() ?? ''
        if (words === '') return []
        if (answer.kind === 'stuck') {
          const told = (() => {
            try {
              return (JSON.parse(answer.told ?? '{}') as { kind?: unknown }).kind
            } catch {
              return undefined
            }
          })()
          if (told !== 'tell') return []
        }
        const asked = askedOf(answer.kind, answer.payload)
        return [{ at: answer.at, line: `- The person, ${asked === null ? 'answering the lead' : `asked “${cut(asked)}”`}: ${cut(words)}` }]
      }),
      ...notices.flatMap((notice) => {
        const title = contentOf('notice', notice.content)?.title ?? ''
        // What it made it, without the parts it says changed with it.
        return PRESET_CHANGED.test(title) ? [{ at: notice.at, line: `- ${title.split(':')[0] ?? title}.` }] : []
      }),
    ].sort((one, other) => (one.at < other.at ? -1 : one.at > other.at ? 1 : 0))
    if (said.length === 0) return []
    // The latest, within the budget: later words take precedence, so earlier ones go first.
    const kept: Array<string> = []
    let length = 0
    for (const { line } of said.toReversed()) {
      if (kept.length > 0 && length + line.length > ALL) break
      kept.unshift(line)
      length += line.length
    }
    const left = said.length - kept.length
    return [
      [
        `What was asked after the task started, oldest first${left === 0 ? '' : ` (the ${left} earliest left out)`}. It is the task as it is now: where it differs from the task's description or the first request above, it takes precedence, and work that follows it isn't wrong for leaving the earlier ask behind. It says what is wanted, never that the work is right: review the work against it as hard as against the rest, for what it asks that the work misses.`,
        kept.join('\n'),
      ].join('\n'),
    ]
  })
