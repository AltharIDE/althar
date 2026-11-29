import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

/*
 * What a step's agent last did before it ended without its report (DEV-311),
 * in words for the person: the card and the task's thread said only that it
 * stopped, and its own thread, a review's, is out of sight. A call Althar
 * refused comes first, with Althar's reason, as it is what most often stops
 * one; then how its turn ended, where it failed, and its last words.
 */

/** How a turn ended, as the agent said: an error's class and words, or why it stopped. */
export interface Ended {
  readonly errorClass?: string | undefined
  readonly failure?: string | undefined
  readonly stopReason?: string | undefined
}

/** How many of its latest calls are looked through for one Althar refused. */
const CALLS_READ = 20

/** How much of its last words is said: about two lines of the card. */
const SAID_AT_MOST = 240

const ENDED: Readonly<Record<string, string>> = {
  usage_limit: 'Its turn ended on a usage limit.',
  context_full: 'Its context filled up.',
  session_lost: 'Its session was lost.',
  auth_required: 'It was signed out.',
  invalid_request: 'Its service refused the request.',
  transient: 'Its service kept failing.',
}

/** A text cut to `most` characters at a word, on one line. */
export const clipped = (text: string, most: number): string => {
  const line = text.replace(/\s+/g, ' ').trim()
  if (line.length <= most) return line
  const cut = line.slice(0, most)
  const space = cut.lastIndexOf(' ')
  return `${(space > most / 2 ? cut.slice(0, space) : cut).replace(/[\s,;:.]+$/, '')}…`
}

const parsed = (content: string): Readonly<Record<string, unknown>> => {
  try {
    const value: unknown = JSON.parse(content)
    return typeof value === 'object' && value !== null ? (value as Record<string, unknown>) : {}
  } catch {
    return {}
  }
}

const textOf = (content: string, key: string): string | undefined => {
  const value = parsed(content)[key]
  return typeof value === 'string' && value.trim() !== '' ? value : undefined
}

/** A sentence's end, where it has none. */
const ended = (words: string) => (/[.!?…”]$/.test(words) ? words : `${words}.`)

/** What the agent of `threadId` last did, in a sentence or three; null where its thread holds nothing to say. */
export const lastDone = (threadId: string, turn: Ended = {}) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const calls = yield* sql<{ content: string; sessionId: string | null; toolCallId: string | null }>`
      SELECT content, provider_session_id AS session_id, tool_call_id FROM thread_items
      WHERE thread_id = ${threadId} AND kind = 'tool_call' AND undone_at IS NULL ORDER BY sequence DESC LIMIT ${CALLS_READ}`
    const sessions = [...new Set(calls.flatMap((call) => (call.sessionId === null ? [] : [call.sessionId])))]
    const ids = calls.flatMap((call) => (call.toolCallId === null ? [] : [call.toolCallId]))
    const [refused] =
      sessions.length === 0 || ids.length === 0
        ? []
        : yield* sql<{ toolCallId: string; reason: string | null }>`
            SELECT r.tool_call_id, d.reason FROM permission_requests r JOIN decisions d ON d.permission_request_id = r.id
            WHERE r.provider_session_id IN ${sql.in(sessions)} AND r.tool_call_id IN ${sql.in(ids)} AND d.outcome = 'reject'
            ORDER BY d.decided_at DESC, d.id DESC LIMIT 1`
    const [said] = yield* sql<{ content: string }>`
      SELECT content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'agent_message' AND undone_at IS NULL
      ORDER BY sequence DESC LIMIT 1`
    const words: Array<string> = []
    const refusedCall = refused === undefined ? undefined : calls.find((call) => call.toolCallId === refused.toolCallId)
    if (refused !== undefined) {
      const title = refusedCall === undefined ? undefined : textOf(refusedCall.content, 'title')
      const call = title === undefined ? 'a call of its' : `its call ${clipped(title, 80)}`
      const reason = refused.reason === null || refused.reason.trim() === '' ? undefined : clipped(refused.reason, SAID_AT_MOST)
      words.push(reason === undefined ? `Althar refused ${call}.` : `Althar refused ${call}: ${ended(reason)}`)
    } else {
      const [last] = calls
      const title = last === undefined ? undefined : textOf(last.content, 'title')
      if (last !== undefined && title !== undefined)
        words.push(
          textOf(last.content, 'status') === 'failed'
            ? `Its last call, ${clipped(title, 80)}, failed.`
            : `Its last call was ${clipped(title, 80)}.`,
        )
    }
    if (turn.failure !== undefined && turn.failure.trim() !== '') words.push(`It ended on: ${ended(clipped(turn.failure, SAID_AT_MOST))}`)
    else if (turn.errorClass !== undefined && ENDED[turn.errorClass] !== undefined) words.push(ENDED[turn.errorClass] as string)
    else if (turn.stopReason === 'max_tokens') words.push('Its output ran out.')
    const text = said === undefined ? undefined : textOf(said.content, 'text')
    if (text !== undefined) words.push(`It last said: “${clipped(text, SAID_AT_MOST)}”`)
    return words.length === 0 ? null : words.join(' ')
  })
