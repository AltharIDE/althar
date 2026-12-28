import type { OpenedAs, TestAnswer, TestAsk, TestMessage, TestStart } from '@althar/contracts/testing'
import { type Control, controlOf, standOf } from '@althar/runtime/testing'
import { Cause, Deferred, Effect, Exit } from 'effect'

import type { ParentClient } from '../parent/parent'

/*
 * The conformance harness's hold on the runtime it started (packages/runtime-conformance), over the channel its parent
 * has: the clock and the ids it starts on, what it asks once it is up, and a connection served as someone else. The wire
 * form is the contract's (`@althar/contracts/testing`, control.ts), which the runtime in Rust keeps too. Loaded only
 * where ALTHAR_TEST_CONTROL is set, in a build with the test hooks.
 */

const askIn = (message: unknown) =>
  typeof message === 'object' && message !== null && (message as { readonly type?: unknown }).type === 'test'
    ? (message as TestMessage)
    : undefined

const openedAs = (as: unknown): as is OpenedAs => as === 'device' || as === 'actor'

export const testControl = (start: string, post: (answer: TestAnswer) => void) => {
  const stand = standOf(JSON.parse(start) as TestStart)
  const up = Deferred.makeUnsafe<Control>()
  const done = (requestId: string, asked: TestAsk) =>
    Effect.flatMap(Deferred.await(up), (control) => control.ask(asked)).pipe(
      Effect.exit,
      Effect.map((exit) =>
        post(
          Exit.isSuccess(exit)
            ? { type: 'tested', requestId, value: exit.value }
            : { type: 'tested', requestId, error: Cause.pretty(exit.cause) },
        ),
      ),
    )
  return {
    on: stand.on,
    random: stand.random,
    /** Run in the runtime once it is up: what was asked before is done then. */
    beside: Effect.flatMap(controlOf(stand), (control) => Effect.asVoid(Deferred.succeed(up, control))),
    /** Whether the parent's message was the harness's, now being done. */
    heard: (message: unknown) => {
      const asked = askIn(message)
      if (asked === undefined) return false
      const { type: _type, requestId, ...ask } = asked
      Effect.runFork(stand.on(done(requestId, ask as TestAsk)))
      return true
    },
    /** A connection the harness has served as someone else, until it closes. */
    served: ({ port, as }: ParentClient) =>
      openedAs(as) ? Effect.flatMap(Deferred.await(up), (control) => Effect.orDie(control.serve(port, as))) : undefined,
  }
}
