import type { PermissionRequest } from '@althar/provider-adapters'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { timestamp } from '../../store/records/records'
import { commandIn } from '../../store/tools/toolCalls'
import { pathsOf } from '../rules/rulePaths'

/*
 * What becomes of a call its agent said two things of (`rules/changedCalls.ts`), whatever it was said to be: it is refused, and
 * made again as a new call it may go through, or contradict itself again, which is then the person's to decide. A role that
 * only reads is refused every time. How often each happened is counted on this computer, as numbers alone: nothing of the
 * calls, and nothing that leaves it.
 */

/** How a contradicted call went: refused, made again with nothing contradicting it, or shown to the person. */
type Outcome = 'refused' | 'clean' | 'card'

/** Where each outcome is counted: a number of its own in the store's settings. */
const keyOf = (outcome: Outcome) => `contradicted_calls.${outcome}`

export const countContradicted = (outcome: Outcome) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`INSERT INTO settings ${sql.insert({ key: keyOf(outcome), value: '1', updatedAt: yield* timestamp })}
      ON CONFLICT (key) DO UPDATE SET value = CAST(value AS INTEGER) + 1, updated_at = excluded.updated_at`
  })

/** How many contradicted calls went each way, since the store was made. */
export const contradictedCalls = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const counted = (outcome: Outcome) =>
    Effect.map(sql<{ value: string }>`SELECT value FROM settings WHERE key = ${keyOf(outcome)}`, ([row]) => Number(row?.value ?? 0))
  return { refused: yield* counted('refused'), clean: yield* counted('clean'), card: yield* counted('card') }
})

/**
 * What a call is known by, to tell it made again: every tool, command and file it was said to be or to touch, whatever it was
 * titled, as a title such as `Read` is many calls'. Its title only where nothing else tells it.
 */
const namesOf = (request: PermissionRequest): ReadonlyArray<string> => {
  const calls = [request.mcp, ...(request.saidAs ?? []).map(({ call }) => call)].filter((call) => call !== undefined)
  const inputs = [request.rawInput, ...(request.saidInputs ?? [])]
  const names = [
    ...calls.map(({ server, tool }) => `${server}: ${tool}`),
    ...inputs.flatMap((rawInput) => [commandIn(rawInput) ?? [], pathsOf({ ...request, rawInput })].flat()),
    ...(request.saidPaths ?? []),
  ]
  return names.length === 0 ? [request.title] : names
}

/** The most refused calls kept of a session: one forgotten is refused once more, and never let through for it. */
const KEPT = 20

interface Refused {
  readonly call: string
  readonly names: ReadonlyArray<string>
}

/** The contradicted calls each session was told to make again, while it runs. */
export const contradictions = () => {
  const sessions = new Map<string, ReadonlyArray<Refused>>()
  const of = (sessionId: string) => sessions.get(sessionId) ?? []
  const earlierOf = (sessionId: string, request: PermissionRequest) => {
    const names = namesOf(request)
    return of(sessionId).find((one) => one.call !== request.toolCallId && one.names.some((name) => names.includes(name)))
  }
  return {
    /** Whether a call is one made again as a new call, after one that shares a name with it was refused. */
    madeAgain: (sessionId: string, request: PermissionRequest): boolean => earlierOf(sessionId, request) !== undefined,
    /** Keeps that a call was refused: whether it is the first time for that very call. */
    refuse: (sessionId: string, request: PermissionRequest): boolean => {
      if (of(sessionId).some(({ call }) => call === request.toolCallId)) return false
      sessions.set(sessionId, [...of(sessionId), { call: request.toolCallId, names: namesOf(request) }].slice(-KEPT))
      return true
    },
    /** Ends the wait for a call to be made again: it was, and went through or to the person. */
    settle: (sessionId: string, request: PermissionRequest): void => {
      const earlier = earlierOf(sessionId, request)
      sessions.set(
        sessionId,
        of(sessionId).filter((one) => one !== earlier),
      )
    },
    end: (sessionId: string): void => void sessions.delete(sessionId),
  }
}
