import { isDeepStrictEqual } from 'node:util'

import { ALTHAR, fromAlthar, type McpCall, type PermissionRequest } from '@althar/provider-adapters'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { timestamp } from '../../store/records/records'
import { commandIn } from '../../store/tools/toolCalls'
import { givenIn, inputsOf } from '../rules/changedCalls'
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

/** What a call does, and what it does it to: what tells it made again from another call, though both are to the same tool. */
interface Act {
  /** The servers' tools it was said to be, each by its server, its name and where that server's definition came from. */
  readonly tools: ReadonlyArray<string>
  /** Whether it was said to be the agent's own, a command or a file here, and not only a server's: a title alone doesn't say so. */
  readonly local: boolean
  readonly kinds: ReadonlyArray<string>
  readonly paths: ReadonlyArray<string>
  /** Everything it was given; `{}` where that is nothing, which is a target of its own: a tool may fill in the rest. */
  readonly inputs: ReadonlyArray<unknown>
  /** Its title, only where nothing else tells it, as a title such as `Read` is many calls'. */
  readonly title: string | undefined
}

/** An input as it tells one call from another: the words an agent says a command does with are its own each time. */
const targetOf = (request: PermissionRequest, rawInput: unknown): unknown => {
  const held = givenIn(request, rawInput)
  if (commandIn(held) === undefined) return held
  const { description: _, ...rest } = held as Readonly<Record<string, unknown>>
  return rest
}

/** A server's tool by all that names it. Althar's own is one, whether its request names only the tool or says who gave the server. */
const toolOf = ({ server, tool }: McpCall, from: string | undefined): string =>
  JSON.stringify([server, tool, server === ALTHAR && fromAlthar(from) ? null : (from ?? null)])

const actOf = (request: PermissionRequest): Act => {
  const own = request.althar === undefined ? undefined : { server: ALTHAR, tool: request.althar }
  const saidAs = request.saidAs ?? []
  const named = [{ call: own }, { call: request.mcp, from: request.serverFrom }, ...saidAs]
  const tools = named.flatMap(({ call, from }) => (call === undefined ? [] : [toolOf(call, from)]))
  const given = inputsOf(request)
  const paths = [...given.flatMap((rawInput) => pathsOf({ ...request, rawInput })), ...request.paths, ...(request.saidPaths ?? [])]
  return {
    tools,
    local: tools.length === 0 || saidAs.some(({ call, titled }) => call === undefined && titled === undefined),
    kinds: [request.kind, ...(request.saidKinds ?? [])],
    paths,
    inputs: given.length === 0 ? [{}] : given.map((rawInput) => targetOf(request, rawInput)),
    title: tools.length + given.length + paths.length === 0 ? request.title : undefined,
  }
}

/** Whether a call says nothing of what it does, or to what, that a refused one didn't: on another record, it is another call. */
const within = (now: Act, refused: Act): boolean =>
  now.title === refused.title &&
  (!now.local || refused.local) &&
  now.tools.every((tool) => refused.tools.includes(tool)) &&
  now.kinds.every((kind) => refused.kinds.includes(kind)) &&
  now.paths.every((path) => refused.paths.includes(path)) &&
  now.inputs.every((input) => refused.inputs.some((one) => isDeepStrictEqual(one, input)))

/** The most refused calls kept of a session: one forgotten is refused once more, and never let through for it. */
const KEPT = 20

interface Refused {
  readonly act: Act
}

/** The contradicted calls each session was told to make again, while it runs. */
export const contradictions = () => {
  const sessions = new Map<string, ReadonlyArray<Refused>>()
  /** Every call that asked in each session, by its id, and whether it was refused: only one that never asked is one made again. */
  const calls = new Map<string, Map<string, 'asked' | 'refused'>>()
  const callsOf = (sessionId: string) => {
    const known = calls.get(sessionId) ?? new Map<string, 'asked' | 'refused'>()
    calls.set(sessionId, known)
    return known
  }
  const of = (sessionId: string) => sessions.get(sessionId) ?? []
  return {
    /**
     * The refused calls a call may be made again of, as it asks: each did the same to the same thing. None, and it is a call of
     * its own; nor is there any for one that asked before, as it is no new call, and another's refusal is not its to take.
     */
    arrives: (sessionId: string, request: PermissionRequest): ReadonlyArray<Refused> => {
      const known = callsOf(sessionId)
      if (known.has(request.toolCallId)) return []
      known.set(request.toolCallId, 'asked')
      const act = actOf(request)
      return of(sessionId).filter((one) => within(act, one.act))
    },
    /**
     * Ends the wait for one of those to be made again, and says whether one still waited: read and taken at once, so of two
     * calls made again of one refusal, deciding side by side, only the first has it.
     */
    claim: (sessionId: string, earlier: ReadonlyArray<Refused>): boolean => {
      const one = of(sessionId).find((waits) => earlier.includes(waits))
      if (one === undefined) return false
      sessions.set(
        sessionId,
        of(sessionId).filter((other) => other !== one),
      )
      return true
    },
    /** Keeps that a call was refused: whether it is the first time for that very call. */
    refuse: (sessionId: string, request: PermissionRequest): boolean => {
      const known = callsOf(sessionId)
      if (known.get(request.toolCallId) === 'refused') return false
      known.set(request.toolCallId, 'refused')
      sessions.set(sessionId, [...of(sessionId), { act: actOf(request) }].slice(-KEPT))
      return true
    },
    end: (sessionId: string): void => {
      sessions.delete(sessionId)
      calls.delete(sessionId)
    },
  }
}
