import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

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

/**
 * What the task's ask became after it started, for its reviewer: the person's own words in its thread, what the
 * coordinator passed on for them, and a preset changed on it, oldest first, with what was asked first left out (the
 * brief says that already). Only what was asked: never the lead's words, nor its account of what it did, so the review
 * reads the work against what is wanted rather than against what the lead chose. None where nothing was said since.
 */
export const askedSince = (task: { readonly taskId: string; readonly request: string | null }) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [thread] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${task.taskId} AND kind = 'task'`
    if (thread === undefined) return []
    const inputs = yield* sql<{ body: string; at: string; person: number }>`
      SELECT i.body, i.accepted_at AS at, (a.kind = 'person' AND i.sender_kind <> 'internal') AS person
      FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
      WHERE i.thread_id = ${thread.id} AND i.state NOT IN ('withdrawn', 'superseded')
      ORDER BY i.accepted_at, i.sequence`
    const notices = yield* sql<{ content: string; at: string }>`
      SELECT content, created_at AS at FROM thread_items
      WHERE thread_id = ${thread.id} AND kind = 'notice' AND undone_at IS NULL ORDER BY sequence`
    const request = task.request?.trim() ?? ''
    const said = [
      ...inputs.flatMap((input) => {
        const body = input.body.trim()
        if (input.person === 1) return body === '' || body === request ? [] : [{ at: input.at, line: `- The person: ${cut(body)}` }]
        // The coordinator's, for the person; another task's lead's is that lead's, not theirs.
        return input.body.startsWith(PASSED_ON)
          ? [{ at: input.at, line: `- The coordinator, for the person: ${cut(input.body.slice(PASSED_ON.length).trim())}` }]
          : []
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
