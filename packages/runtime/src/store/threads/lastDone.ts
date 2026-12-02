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

/** Which work it is about: the step's attempt that failed, and the turn that just ended in it. */
export interface Failed {
  readonly attemptId: string
  readonly turnId: string
}

/**
 * What the step's agent last did in the attempt that failed, in a sentence or three; null where it did nothing to say. Only
 * what the session of the turn that ended did since the attempt began, its reminder's turn included: a step's thread spans
 * the agents it was handed to and the rounds before, whose calls and words aren't this one's.
 */
export const lastDone = (threadId: string, failed: Failed, turn: Ended = {}) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [scope] = yield* sql<{ sessionId: string; since: string | null }>`
      SELECT d.provider_session_id AS session_id,
        (SELECT coalesce(a.started_at, a.admitted_at) FROM node_attempts a WHERE a.id = ${failed.attemptId}) AS since
      FROM turn_deliveries d WHERE d.id = ${failed.turnId}`
    if (scope === undefined) return null
    const since = scope.since ?? ''
    const [last] = yield* sql<{ content: string }>`
      SELECT content FROM thread_items
      WHERE thread_id = ${threadId} AND kind = 'tool_call' AND provider_session_id = ${scope.sessionId} AND created_at >= ${since}
        AND undone_at IS NULL
      ORDER BY sequence DESC LIMIT 1`
    // Each refusal matched to its own call: the same session, and that call in it.
    const [refused] = yield* sql<{ content: string; reason: string | null }>`
      SELECT i.content, d.reason FROM thread_items i
      JOIN permission_requests r ON r.provider_session_id = i.provider_session_id AND r.tool_call_id = i.tool_call_id
      JOIN decisions d ON d.permission_request_id = r.id AND d.outcome = 'reject'
      WHERE i.thread_id = ${threadId} AND i.kind = 'tool_call' AND i.provider_session_id = ${scope.sessionId}
        AND i.created_at >= ${since} AND i.undone_at IS NULL
      ORDER BY i.sequence DESC, d.decided_at DESC, d.id DESC LIMIT 1`
    const [said] = yield* sql<{ content: string }>`
      SELECT content FROM thread_items
      WHERE thread_id = ${threadId} AND kind = 'agent_message' AND provider_session_id = ${scope.sessionId} AND created_at >= ${since}
        AND undone_at IS NULL
      ORDER BY sequence DESC LIMIT 1`
    const words: Array<string> = []
    if (refused !== undefined) {
      const title = textOf(refused.content, 'title')
      const call = title === undefined ? 'a call of its' : `its call ${clipped(title, 80)}`
      const reason = refused.reason === null || refused.reason.trim() === '' ? undefined : clipped(refused.reason, SAID_AT_MOST)
      words.push(reason === undefined ? `Althar refused ${call}.` : `Althar refused ${call}: ${ended(reason)}`)
    } else {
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
