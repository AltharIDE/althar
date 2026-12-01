import { ApiError, type HeardEvent, type ThreadSnapshot, type WatchEvent } from '@althar/contracts'
import { until } from '@althar/testing/effect'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Duration, Effect, Stream } from 'effect'
import { TestClock } from 'effect/testing'

import { inOrder, type Step, watching } from '../src/following'
import { messageOf } from '../src/local'
import { printer } from '../src/printer'

/** The thread as the API reads it, with only what the printer looks at. */
const thread = (given: Record<string, unknown> = {}) =>
  ({ threadId: 't', session: null, attention: [], items: [], ...given }) as unknown as ThreadSnapshot
const streaming = (itemId: string, text: string, more: Record<string, unknown> = {}) =>
  ({ _tag: 'Streaming', threadId: 't', itemId, sequence: 1, kind: 'agent_message', agentId: 'codex', text, ...more }) as WatchEvent
const changed = (cursor: number, threadId: string | null = 't') =>
  ({ _tag: 'Changed', cursor, aggregateType: 'thread_item', aggregateId: 'x', projectId: null, threadId }) as WatchEvent

describe('following the thread', () => {
  it.live('prints what it heard after a change once the change is read, and reads changes in a row once', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const out = printer('t')
        let said = ''
        let reads = 0
        const gate = yield* Deferred.make<void>()
        // The thread as it reads once the change is in: a tool call, and the turn that ran it ended.
        const read = Effect.andThen(
          Effect.sync(() => (reads += 1)),
          Effect.as(
            Deferred.await(gate),
            thread({
              items: [
                { id: 'c', kind: 'tool_call', turn: 'u', sequence: 2, content: { title: 'ls', status: 'completed', declined: false } },
              ],
              turns: [{ id: 'u' }],
            }),
          ),
        )
        const tell = yield* inOrder(out, read, (text) => (said += text), messageOf)
        tell({ _tag: 'Heard', event: streaming('m1', 'Before') })
        tell({ _tag: 'Changed' })
        tell({ _tag: 'Changed' })
        tell({ _tag: 'Answered', decision: 'allow' })
        tell({ _tag: 'Heard', event: streaming('m2', 'After') })
        tell({ _tag: 'Said', text: '● Watching the thread again.' })
        yield* until(
          Effect.sync(() => reads),
          (count) => count === 1,
          'the read',
        )
        // Held behind the read, the answer and the message after the change wait for it.
        assert.strictEqual(said, 'Before')
        yield* Deferred.succeed(gate, undefined)
        yield* until(
          Effect.sync(() => said),
          (text) => text.endsWith('again.\n'),
          'the rest',
        )
        assert.strictEqual(said, 'Before\n→ ls\n  ✓ ls\n— completed\n  allowed\nAfter\n● Watching the thread again.\n')
        assert.strictEqual(reads, 1)
      }),
    ),
  )

  it.live('says a read that failed, and reads again at the next change', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const out = printer('t')
        let said = ''
        let reads = 0
        const read = Effect.suspend(() =>
          (reads += 1) === 1
            ? Effect.fail(new ApiError({ reason: 'RequestFailed', message: 'Althar could not complete this action.' }))
            : Effect.succeed(thread({ items: [{ id: 'm', kind: 'agent_message', content: { text: 'Back' } }] })),
        )
        const tell = yield* inOrder(out, read, (text) => (said += text), messageOf)
        tell({ _tag: 'Changed' })
        tell({ _tag: 'Heard', event: streaming('x', 'Heard') })
        tell({ _tag: 'Changed' })
        yield* until(
          Effect.sync(() => said),
          (text) => text.endsWith('Back'),
          'the second read',
        )
        assert.strictEqual(said, '! RequestFailed: Althar could not complete this action.\nHeard\nBack')
      }),
    ),
  )

  it.live('watches again from the last change it heard, saying once that it stopped and once that it is back', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const since: Array<number> = []
        const steps: Array<Step> = []
        const gone = new ApiError({ reason: 'ConnectionClosed', message: 'The home went.' })
        // It hears a change and breaks; breaks again at once; then hears again and stays.
        const runs: ReadonlyArray<Stream.Stream<HeardEvent, ApiError>> = [
          Stream.concat(Stream.make(changed(4), changed(5, 'other')), Stream.fail(gone)),
          Stream.fail(gone),
          Stream.concat(Stream.make(streaming('m', 'Hi'), changed(6)), Stream.never),
        ]
        const watch = (from: number) => {
          since.push(from)
          return runs[since.length - 1] ?? Stream.never
        }
        yield* Effect.forkScoped(
          watching(watch, 3, 't', (step) => steps.push(step), messageOf, { first: Duration.millis(1), most: Duration.millis(2) }),
        )
        yield* until(
          Effect.sync(() => steps.length),
          (count) => count === 5,
          'the watch to come back',
        )
        assert.deepStrictEqual(since, [3, 5, 5])
        assert.deepStrictEqual(steps, [
          { _tag: 'Changed' },
          { _tag: 'Said', text: '! The watch of the thread stopped (ConnectionClosed: The home went.); watching it again.' },
          { _tag: 'Said', text: '● Watching the thread again.' },
          { _tag: 'Heard', event: streaming('m', 'Hi') },
          { _tag: 'Changed' },
        ])
      }),
    ),
  )

  it.effect('waits twice as long each time the watch breaks again, up to its most', () =>
    Effect.scoped(
      Effect.gen(function* () {
        let watched = 0
        const gone = new ApiError({ reason: 'ConnectionClosed', message: 'The home went.' })
        const watch = () => {
          watched += 1
          return Stream.fail(gone)
        }
        yield* Effect.forkScoped(
          watching(watch, 0, 't', () => undefined, messageOf, { first: Duration.seconds(1), most: Duration.seconds(4) }),
        )
        // Watched at once, then after 1, 2, 4 and 4 seconds.
        const after: Array<number> = []
        for (const seconds of [0, 1, 2, 4, 4]) {
          yield* TestClock.adjust(Duration.seconds(seconds))
          after.push(watched)
        }
        assert.deepStrictEqual(after, [1, 2, 3, 4, 5])
        yield* TestClock.adjust(Duration.millis(3_999))
        assert.strictEqual(watched, 5)
      }),
    ),
  )
})
