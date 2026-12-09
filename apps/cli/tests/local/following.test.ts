import { ApiError, type FeedPosition, type FeedPositions, type HeardEvent, type ThreadSnapshot, type WatchEvent } from '@althar/contracts'
import { until } from '@althar/testing/effect'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Duration, Effect, Stream } from 'effect'
import { TestClock } from 'effect/testing'

import { inOrder, type Step, watching } from '../../src/local/following'
import { messageOf } from '../../src/local/local'
import { printer } from '../../src/terminal/printer'

/** The thread as the API reads it, with only what the printer looks at. */
const thread = (given: Record<string, unknown> = {}) =>
  ({ threadId: 't', session: null, attention: [], items: [], ...given }) as unknown as ThreadSnapshot
const streaming = (itemId: string, text: string, more: Record<string, unknown> = {}) =>
  ({ _tag: 'Streaming', threadId: 't', itemId, sequence: 1, kind: 'agent_message', agentId: 'codex', text, ...more }) as WatchEvent
/** The printer, having read the thread with these messages begun, so what streams of them is written as it comes. */
const reading = (...itemIds: ReadonlyArray<string>) => {
  const out = printer('t')
  out.read(thread({ items: itemIds.map((id) => ({ id, kind: 'agent_message', sequence: 0, content: { text: '' } })) }))
  return out
}
/** The workspace, whose id names its own log, and a project's log. */
const HOME = `home_${'1'.repeat(32)}`
const PROJECT = `proj_${'2'.repeat(32)}`
/** A place in a log: the workspace's own, unless another is named. */
const place = (sequence: number, log = HOME): FeedPosition => ({
  log,
  sequence,
  checkpoint: sequence === 0 ? null : String(sequence % 10).repeat(32),
})
/** The workspace's places, as a read says them. */
const positions = (...logs: ReadonlyArray<FeedPosition>): FeedPositions => ({ workspaceId: HOME, logs })
/** Places never read afresh: the workspace refuses none of the watches. */
const unread = Effect.die('read afresh')
/** The change at a place in a log, of a thread. */
const changed = (sequence: number, threadId: string | null = 't', log = HOME) =>
  ({
    _tag: 'Changed',
    cursor: sequence,
    log,
    sequence,
    checkpoint: String(sequence % 10).repeat(32),
    aggregateType: 'thread_item',
    aggregateId: 'x',
    projectId: null,
    threadId,
  }) as WatchEvent

describe('following the thread', () => {
  it.live('prints what it heard after a change once the change is read, and reads changes in a row once', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const out = reading('m1')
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
        // The person's answer is told as it goes, before the change it brings.
        tell({ _tag: 'Answered', decision: 'allow' })
        tell({ _tag: 'Changed' })
        tell({ _tag: 'Changed' })
        tell({ _tag: 'Heard', event: streaming('m2', 'After', { sequence: 3 }) })
        tell({ _tag: 'Said', text: '● Watching the thread again.' })
        yield* until(
          Effect.sync(() => reads),
          (count) => count === 1,
          'the read',
        )
        // Held behind the read, the message after the change waits for it.
        assert.strictEqual(said, 'Before\n  allowed\n')
        yield* Deferred.succeed(gate, undefined)
        yield* until(
          Effect.sync(() => said),
          (text) => text.endsWith('again.\n'),
          'the rest',
        )
        // The turn's end waits for the thread to say how it went, until the next turn's message: read again first, it says it.
        assert.strictEqual(said, 'Before\n  allowed\n→ ls\n  ✓ ls\n— completed\nAfter\n● Watching the thread again.\n')
        assert.strictEqual(reads, 2)
      }),
    ),
  )

  it.live('says a read that failed, and reads again at the next change', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const out = reading('x')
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

  it.live('says a read that keeps failing once, until one goes through', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const out = reading('x')
        let said = ''
        let reads = 0
        const read = Effect.suspend(() =>
          (reads += 1) <= 3
            ? Effect.fail(new ApiError({ reason: 'RequestFailed', message: 'Althar could not complete this action.' }))
            : Effect.succeed(thread({ items: [{ id: 'm', kind: 'agent_message', content: { text: 'Back' } }] })),
        )
        const tell = yield* inOrder(out, read, (text) => (said += text), messageOf)
        for (const text of ['a', 'b', 'c']) {
          tell({ _tag: 'Changed' })
          tell({ _tag: 'Heard', event: streaming('x', text) })
        }
        tell({ _tag: 'Changed' })
        yield* until(
          Effect.sync(() => said),
          (text) => text.endsWith('Back'),
          'the read that goes through',
        )
        assert.strictEqual(said.split('! RequestFailed').length - 1, 1, said)
        assert.isTrue(said.startsWith('! RequestFailed: Althar could not complete this action.\n'), said)
      }),
    ),
  )

  it.effect('reads a turn’s end that waits again once its time is up, and says it as the thread tells it then', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const out = printer('t')
        let said = ''
        let reads = 0
        const done = { id: 'a', kind: 'agent_message', turn: 'u1', sequence: 1, content: { text: 'Done' } }
        const failed = {
          id: 'f',
          kind: 'notice',
          turn: 'u1',
          sequence: 2,
          content: { source: 'agent', severity: 'error', title: 'It failed', description: null, failure: 'transient' },
        }
        // Read first before the notice that says the turn failed is kept, then with it.
        const read = Effect.sync(() => {
          reads += 1
          return thread({ items: reads === 1 ? [done] : [done, failed], turns: [{ id: 'u1' }] })
        })
        const tell = yield* inOrder(out, read, (text) => (said += text), messageOf, Duration.seconds(1))
        tell({ _tag: 'Changed' })
        yield* TestClock.adjust(Duration.millis(999))
        assert.strictEqual(said, 'Done')
        yield* TestClock.adjust(Duration.millis(1))
        assert.strictEqual(said, 'Done\n! It failed\n— failed (transient)\n')
        assert.strictEqual(reads, 2)
        // Said, it isn't read again for it.
        yield* TestClock.adjust(Duration.seconds(5))
        assert.strictEqual(reads, 2)
      }),
    ),
  )

  it.effect('reads a turn’s end that waits again a time on where that read failed, though nothing else changes', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const out = printer('t')
        let said = ''
        let reads = 0
        const done = { id: 'a', kind: 'agent_message', turn: 'u1', sequence: 1, content: { text: 'Done' } }
        // Read, then failing once as its time is up, then read again.
        const read = Effect.suspend(() =>
          (reads += 1) === 2
            ? Effect.fail(new ApiError({ reason: 'RequestFailed', message: 'Althar could not complete this action.' }))
            : Effect.succeed(thread({ items: [done], turns: [{ id: 'u1' }] })),
        )
        const tell = yield* inOrder(out, read, (text) => (said += text), messageOf, Duration.seconds(1))
        tell({ _tag: 'Changed' })
        yield* TestClock.adjust(Duration.seconds(1))
        assert.strictEqual(said, 'Done\n! RequestFailed: Althar could not complete this action.\n')
        yield* TestClock.adjust(Duration.seconds(1))
        assert.strictEqual(reads, 3)
        assert.strictEqual(said, 'Done\n! RequestFailed: Althar could not complete this action.\n— completed\n')
      }),
    ),
  )

  it.effect('reads the thread before the first of a message it hasn’t read, so the turn before ends before it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const out = printer('t')
        let said = ''
        let reads = 0
        const done = { id: 'a', kind: 'agent_message', turn: 'u1', sequence: 1, content: { text: 'Done.' } }
        // The turn has ended by the time the next one's first words are heard, but its change hasn't come yet.
        const read = Effect.sync(() => {
          reads += 1
          return thread({ items: [done], turns: reads === 1 ? [] : [{ id: 'u1' }] })
        })
        const tell = yield* inOrder(out, read, (text) => (said += text), messageOf)
        tell({ _tag: 'Changed' })
        tell({ _tag: 'Heard', event: streaming('n', 'Next', { sequence: 2 }) })
        tell({ _tag: 'Heard', event: streaming('n', ' goes on.', { sequence: 2, offset: 4 }) })
        yield* TestClock.adjust(Duration.millis(1))
        assert.strictEqual(said, 'Done.\n— completed\nNext goes on.')
        // Read once for its first piece, not for the rest.
        assert.strictEqual(reads, 2)
      }),
    ),
  )

  it.effect('while reads fail, lets what a later turn says wait for one that goes through, not read for each piece', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const out = printer('t')
        let said = ''
        let reads = 0
        const done = { id: 'a', kind: 'agent_message', turn: 'u1', sequence: 1, content: { text: 'Done.' } }
        // Read, then failing twice, then read again.
        const read = Effect.suspend(() =>
          (reads += 1) === 2 || reads === 3
            ? Effect.fail(new ApiError({ reason: 'RequestFailed', message: 'Althar could not complete this action.' }))
            : Effect.succeed(thread({ items: [done], turns: [{ id: 'u1' }] })),
        )
        const tell = yield* inOrder(out, read, (text) => (said += text), messageOf, Duration.seconds(1), Duration.seconds(5))
        tell({ _tag: 'Changed' })
        yield* TestClock.adjust(Duration.millis(1))
        // The next turn's message comes in pieces while the end of the one before waits.
        for (const [offset, text] of [
          [0, 'Next'],
          [4, ' goes'],
          [9, ' on.'],
        ] as const)
          tell({ _tag: 'Heard', event: streaming('n', text, { sequence: 2, offset }) })
        yield* TestClock.adjust(Duration.millis(1))
        assert.strictEqual(reads, 2)
        assert.strictEqual(said, 'Done.\n! RequestFailed: Althar could not complete this action.\n')
        yield* TestClock.adjust(Duration.seconds(2))
        assert.strictEqual(said, 'Done.\n! RequestFailed: Althar could not complete this action.\n— completed\nNext goes on.')
        assert.isAtMost(reads, 4)
      }),
    ),
  )

  it.effect('says its own lines as they are said, while what was heard waits for a read', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const out = printer('t')
        let said = ''
        let reads = 0
        const done = { id: 'a', kind: 'agent_message', turn: 'u1', sequence: 1, content: { text: 'Done.' } }
        const read = Effect.suspend(() =>
          (reads += 1) === 1
            ? Effect.succeed(thread({ items: [done], turns: [{ id: 'u1' }] }))
            : Effect.fail(new ApiError({ reason: 'RequestFailed', message: 'Althar could not complete this action.' })),
        )
        const tell = yield* inOrder(out, read, (text) => (said += text), messageOf, Duration.seconds(1), Duration.seconds(5))
        tell({ _tag: 'Changed' })
        yield* TestClock.adjust(Duration.millis(1))
        tell({ _tag: 'Heard', event: streaming('n', 'Next', { sequence: 2 }) })
        tell({ _tag: 'Said', text: '  allowed' })
        yield* TestClock.adjust(Duration.millis(1))
        assert.include(said, '  allowed')
        assert.notInclude(said, 'Next')
      }),
    ),
  )

  it.effect('writes what waited as the person leaves, though the read then never answers', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const out = printer('t')
        let said = ''
        let reads = 0
        const done = { id: 'a', kind: 'agent_message', turn: 'u1', sequence: 1, content: { text: 'Done.' } }
        const read = Effect.suspend(() =>
          (reads += 1) === 1
            ? Effect.succeed(thread({ items: [done], turns: [{ id: 'u1' }] }))
            : reads === 2
              ? Effect.fail(new ApiError({ reason: 'RequestFailed', message: 'Althar could not complete this action.' }))
              : Effect.never,
        )
        const tell = yield* inOrder(out, read, (text) => (said += text), messageOf, Duration.seconds(1), Duration.seconds(5))
        tell({ _tag: 'Changed' })
        yield* TestClock.adjust(Duration.millis(1))
        tell({ _tag: 'Heard', event: streaming('n', 'Waiting words', { sequence: 2 }) })
        yield* TestClock.adjust(Duration.millis(1))
        const done_ = yield* Deferred.make<void>()
        tell({ _tag: 'Settled', done: done_ })
        yield* TestClock.adjust(Duration.seconds(3))
        assert.isTrue(yield* Deferred.isDone(done_))
        assert.isTrue(said.endsWith('Waiting words'), said)
      }),
    ),
  )

  it.effect('reads once for the first of a message and a change taken with it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const out = printer('t')
        let said = ''
        let reads = 0
        const next = { id: 'n', kind: 'agent_message', turn: 'u2', sequence: 2, content: { text: 'Next' } }
        const read = Effect.sync(() => {
          reads += 1
          return thread({ items: [next], turns: [] })
        })
        const tell = yield* inOrder(out, read, (text) => (said += text), messageOf, Duration.seconds(1), Duration.seconds(5))
        tell({ _tag: 'Heard', event: streaming('n', 'Next', { sequence: 2 }) })
        tell({ _tag: 'Changed' })
        yield* TestClock.adjust(Duration.millis(1))
        assert.strictEqual(reads, 1)
        assert.strictEqual(said, 'Next')
      }),
    ),
  )

  it.effect('writes what waits for a read that keeps failing once it has waited long enough', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const out = printer('t')
        let said = ''
        let reads = 0
        const done = { id: 'a', kind: 'agent_message', turn: 'u1', sequence: 1, content: { text: 'Done.' } }
        const read = Effect.suspend(() =>
          (reads += 1) === 1
            ? Effect.succeed(thread({ items: [done], turns: [{ id: 'u1' }] }))
            : Effect.fail(new ApiError({ reason: 'RequestFailed', message: 'Althar could not complete this action.' })),
        )
        const tell = yield* inOrder(out, read, (text) => (said += text), messageOf, Duration.seconds(1), Duration.seconds(5))
        tell({ _tag: 'Changed' })
        yield* TestClock.adjust(Duration.millis(1))
        tell({ _tag: 'Heard', event: streaming('n', 'Next', { sequence: 2 }) })
        yield* TestClock.adjust(Duration.seconds(4))
        assert.notInclude(said, 'Next')
        yield* TestClock.adjust(Duration.seconds(2))
        assert.isTrue(said.endsWith('Next'), said)
        // About a read a second, while it waited.
        assert.isAtMost(reads, 8)
      }),
    ),
  )

  it.live('watches again from the last change it heard, saying once that it stopped and once that it is back', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const since: Array<number | undefined> = []
        const steps: Array<Step> = []
        const gone = new ApiError({ reason: 'ConnectionClosed', message: 'The workspace went.' })
        // It hears a change and breaks; breaks again at once; then hears again and stays.
        const runs: ReadonlyArray<Stream.Stream<HeardEvent, ApiError>> = [
          Stream.concat(Stream.make(changed(4), changed(5, 'other')), Stream.fail(gone)),
          Stream.fail(gone),
          Stream.concat(Stream.make(streaming('m', 'Hi'), changed(6)), Stream.never),
        ]
        const watch = (from: FeedPositions) => {
          since.push(from.logs.find((at) => at.log === HOME)?.sequence)
          return runs[since.length - 1] ?? Stream.never
        }
        yield* Effect.forkScoped(
          watching(watch, positions(place(3)), unread, 't', (step) => steps.push(step), messageOf, {
            first: Duration.millis(1),
            most: Duration.millis(2),
            steady: Duration.seconds(30),
          }),
        )
        yield* until(
          Effect.sync(() => steps.length),
          (count) => count === 5,
          'the watch to come back',
        )
        assert.deepStrictEqual(since, [3, 5, 5])
        assert.deepStrictEqual(steps, [
          { _tag: 'Changed' },
          { _tag: 'Said', text: '! The watch of the thread stopped (ConnectionClosed: The workspace went.); watching it again.' },
          // Back once it hears a change.
          { _tag: 'Heard', event: streaming('m', 'Hi') },
          { _tag: 'Said', text: '● Watching the thread again.' },
          { _tag: 'Changed' },
        ])
      }),
    ),
  )

  it.live('reads the thread again for a log the workspace can’t go on with, or one that went on without it, then watches from there', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const watched: Array<FeedPositions> = []
        const steps: Array<Step> = []
        const gone = new ApiError({ reason: 'ConnectionClosed', message: 'The workspace went.' })
        // The project's log is read again from its ninth change; then the workspace's goes on past its next; an archived
        // project's log, which it holds no place in, begins where it is heard; and the watch breaks.
        const archived = `proj_${'3'.repeat(32)}`
        const runs: ReadonlyArray<Stream.Stream<HeardEvent, ApiError>> = [
          Stream.concat(
            Stream.make(
              { _tag: 'SnapshotRequired', log: PROJECT, why: 'too_old', position: place(9, PROJECT) } as HeardEvent,
              changed(4, 'other'),
              changed(7, 'other'),
              changed(10, 'other', PROJECT),
              changed(6, 'other', archived),
            ),
            Stream.fail(gone),
          ),
        ]
        const watch = (from: FeedPositions) => {
          watched.push(from)
          return runs[watched.length - 1] ?? Stream.never
        }
        yield* Effect.forkScoped(
          watching(watch, positions(place(3), place(2, PROJECT)), unread, 't', (step) => steps.push(step), messageOf, {
            first: Duration.millis(1),
            most: Duration.millis(2),
            steady: Duration.seconds(30),
          }),
        )
        yield* until(
          Effect.sync(() => watched.length),
          (count) => count === 2,
          'the watch to start again',
        )
        // Read again for each, not for another thread's change that follows its last, nor for the archived project's.
        assert.deepStrictEqual(steps.slice(0, 3), [
          { _tag: 'Changed' },
          { _tag: 'Changed' },
          { _tag: 'Said', text: '! The watch of the thread stopped (ConnectionClosed: The workspace went.); watching it again.' },
        ])
        assert.deepStrictEqual(watched[1], positions(place(7), place(10, PROJECT), place(6, archived)))
      }),
    ),
  )

  it.live(
    'reads where each log stands afresh where the workspace refuses the whole watch, and the thread again, then watches from there',
    () =>
      Effect.scoped(
        Effect.gen(function* () {
          const watched: Array<FeedPositions> = []
          const steps: Array<Step> = []
          let read = 0
          // The store was replaced under it: the workspace refuses its places, then those read afresh once, then takes them.
          const refused = new ApiError({ reason: 'SnapshotRequired', message: 'restored' })
          const runs: ReadonlyArray<Stream.Stream<HeardEvent, ApiError>> = [
            Stream.fail(refused),
            Stream.fail(refused),
            Stream.concat(Stream.make(changed(3)), Stream.never),
          ]
          const watch = (from: FeedPositions) => {
            watched.push(from)
            return runs[watched.length - 1] ?? Stream.never
          }
          const afresh = Effect.sync(() => {
            read += 1
            return positions(place(read), place(read, PROJECT))
          })
          yield* Effect.forkScoped(
            watching(watch, positions(place(30), place(20, PROJECT)), afresh, 't', (step) => steps.push(step), messageOf, {
              first: Duration.millis(1),
              most: Duration.millis(2),
              steady: Duration.seconds(30),
            }),
          )
          yield* until(
            Effect.sync(() => steps.length),
            (count) => count === 5,
            'the watch to come back',
          )
          // At once from what was read afresh; after the pause from what was read again, the places refused never again.
          assert.deepStrictEqual(watched, [
            positions(place(30), place(20, PROJECT)),
            positions(place(1), place(1, PROJECT)),
            positions(place(2), place(2, PROJECT)),
          ])
          assert.deepStrictEqual(steps, [
            { _tag: 'Changed' },
            { _tag: 'Changed' },
            { _tag: 'Said', text: '! The watch of the thread stopped (SnapshotRequired: restored); watching it again.' },
            { _tag: 'Said', text: '● Watching the thread again.' },
            { _tag: 'Changed' },
          ])
        }),
      ),
  )

  it.effect('waits twice as long each time the watch breaks again, up to its most', () =>
    Effect.scoped(
      Effect.gen(function* () {
        let watched = 0
        const gone = new ApiError({ reason: 'ConnectionClosed', message: 'The workspace went.' })
        const watch = () => {
          watched += 1
          return Stream.fail(gone)
        }
        yield* Effect.forkScoped(
          watching(watch, positions(place(0)), unread, 't', () => undefined, messageOf, {
            first: Duration.seconds(1),
            most: Duration.seconds(4),
            steady: Duration.seconds(30),
          }),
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

  it.effect('takes a watch that hears only what is being drafted, and breaks again, to be still broken', () =>
    Effect.scoped(
      Effect.gen(function* () {
        let watched = 0
        const steps: Array<Step> = []
        const gone = new ApiError({ reason: 'ConnectionClosed', message: 'The changes went.' })
        // Each watch replays what an agent is drafting as it starts, then breaks.
        const drafting = { _tag: 'Drafting', threadId: 'c', drafts: [] } as unknown as HeardEvent
        const watch = () => {
          watched += 1
          return Stream.concat(Stream.make(drafting), Stream.fail(gone))
        }
        yield* Effect.forkScoped(
          watching(watch, positions(place(0)), unread, 't', (step) => steps.push(step), messageOf, {
            first: Duration.seconds(1),
            most: Duration.seconds(4),
            steady: Duration.seconds(30),
          }),
        )
        // The pause goes on doubling, and the person hears once that it broke, and nothing of its coming back.
        for (const seconds of [0, 1, 2, 4]) yield* TestClock.adjust(Duration.seconds(seconds))
        assert.strictEqual(watched, 4)
        yield* TestClock.adjust(Duration.millis(3_999))
        assert.strictEqual(watched, 4)
        const lines = steps.flatMap((step) => (step._tag === 'Said' ? [step.text] : []))
        assert.deepStrictEqual(lines, ['! The watch of the thread stopped (ConnectionClosed: The changes went.); watching it again.'])
      }),
    ),
  )

  it.effect('takes a watch that stays up a while to be back, though it hears nothing', () =>
    Effect.scoped(
      Effect.gen(function* () {
        let watched = 0
        const steps: Array<Step> = []
        const gone = new ApiError({ reason: 'ConnectionClosed', message: 'The workspace went.' })
        const watch = () => {
          watched += 1
          return watched === 1 ? Stream.fail(gone) : Stream.never
        }
        yield* Effect.forkScoped(
          watching(watch, positions(place(0)), unread, 't', (step) => steps.push(step), messageOf, {
            first: Duration.seconds(1),
            most: Duration.seconds(4),
            steady: Duration.seconds(30),
          }),
        )
        yield* TestClock.adjust(Duration.seconds(1))
        assert.strictEqual(watched, 2)
        yield* TestClock.adjust(Duration.millis(29_999))
        assert.lengthOf(steps, 1)
        yield* TestClock.adjust(Duration.millis(1))
        assert.deepStrictEqual(steps.at(-1), { _tag: 'Said', text: '● Watching the thread again.' })
      }),
    ),
  )
})
