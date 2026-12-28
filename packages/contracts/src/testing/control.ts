/*
 * Test control: what the conformance harness (packages/runtime-conformance) asks of a runtime it started as a process,
 * over the channel its parent has on fd 3 (apps/desktop/src/runtime/parent/channels.ts). This is its wire form, for the
 * TypeScript runtime and the one in Rust alike (docs/plans/native/runtime.md, 4). A runtime has it only in a build with
 * the test hooks, and only where it was started with `ALTHAR_TEST_CONTROL`; a release holds none of it.
 *
 * Started: `ALTHAR_TEST_CONTROL` is a `TestStart` as JSON, `{"clock":"2026-12-01T09:00:00.000Z","ids":"a seed"}`, and
 * holds from before the store opens.
 *
 *   The clock stands at `clock`. What the runtime reads as the time, its monotonic time too, moves only by `advance`. A
 *   sleep of `SHORT_SLEEP` or less takes its own length of the computer's time, so what gathers, polls or backs off for
 *   a moment goes on by itself; a longer one is over only once an `advance` passes its end.
 *
 *   Each id the runtime makes is random only by the seed (`seededBytes`).
 *
 * Asked: a control message, `{"type":"test","requestId":"1","do":"settle"}` and what else its `do` takes (`TestAsk`),
 * answered in the order they are done by one of the same `requestId`: `{"type":"tested","requestId":"1","value":null}`,
 * or where it couldn't be done `{"type":"tested","requestId":"1","error":"No background work is named X."}`. One asked
 * before the runtime is ready is done once it is.
 *
 *   settle          Over once nothing the background registry knows is in a round, nor has work waiting. After a minute of
 *                   the computer's time it is an error that names what still is.
 *   tick {loop}     The next round of each loop of that name, now; over once it is.
 *   advance {ms}    The clock goes on by `ms` in one step, as a computer's that slept and woke, then each sleep it
 *                   passed is over, in the order they end. It waits for nothing they start: `settle` does.
 *   trim {log}      A log's history cut to its last place. A log is a project's id, or the workspace's own.
 *   jump {log}      One change on a project's log that lands ten places past its next.
 *   project {path}  The repository at `path` opened as a project, as the person opens one: its id is the `value`.
 *   ids {seed}      The ids made from here on are random by this seed, from its first byte.
 *
 * Connected: the parent's `open-window` may say `as`, `{"type":"open-window","c":2,"role":"window","as":"device"}`: the
 * connection is then served as another of the person's devices, or as another person's (`actor`), each with a key of its
 * own registered as it opens.
 */

/** The variable a runtime under test control is started with: a `TestStart` as JSON. */
export const TEST_CONTROL = 'ALTHAR_TEST_CONTROL'

/**
 * The longest sleep, in milliseconds, that takes the computer's own time under test control: as long as what follows a
 * turn's end waits for the agent's late reports, inside a round `settle` waits for.
 */
export const SHORT_SLEEP = 2000

export interface TestStart {
  /** Where the clock stands, as ISO 8601 in UTC. */
  readonly clock: string
  readonly ids: string
}

/** What is asked, by `do`, with what it takes. */
export type TestAsk =
  | { readonly do: 'settle' }
  | { readonly do: 'tick'; readonly loop: string }
  | { readonly do: 'advance'; readonly ms: number }
  | { readonly do: 'trim'; readonly log: string }
  | { readonly do: 'jump'; readonly log: string }
  | { readonly do: 'project'; readonly path: string }
  | { readonly do: 'ids'; readonly seed: string }

export type TestMessage = { readonly type: 'test'; readonly requestId: string } & TestAsk

export type TestAnswer =
  | { readonly type: 'tested'; readonly requestId: string; readonly value: string | null }
  | { readonly type: 'tested'; readonly requestId: string; readonly error: string }

/** Who a connection opened under test control may be served as, beside the person's window. */
export type OpenedAs = 'device' | 'actor'
