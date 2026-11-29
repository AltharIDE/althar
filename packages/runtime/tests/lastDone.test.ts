import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { clipped, type Ended, lastDone } from '../src/lastDone'

/*
 * What a step's agent last did, in words for the person (lastDone.ts,
 * DEV-311), from what its thread kept, each part as the thread has it or
 * hasn't: a refused call with or without Althar's reason, its last call,
 * how its turn ended, and its last words. tests/noReport.test.ts shows the
 * queries on a real database; here each answer is given, to say every way
 * the words go.
 */

interface Kept {
  /** The turn's session and when the attempt began; none where the turn isn't known. */
  readonly scope?: { readonly sessionId: string; readonly since: string | null } | undefined
  readonly last?: string
  readonly refused?: { readonly content: string; readonly reason: string | null }
  readonly said?: string
}

/** A database that answers each of lastDone's queries with what the thread kept, and notes the values each was asked with. */
const kept = (thread: Kept, asked: Array<ReadonlyArray<unknown>> = []) =>
  Layer.succeed(SqlClient.SqlClient, ((strings: TemplateStringsArray, ...values: ReadonlyArray<unknown>) => {
    const query = strings.join('?')
    asked.push(values)
    const rows = query.includes('FROM turn_deliveries')
      ? [thread.scope]
      : query.includes('JOIN permission_requests')
        ? [thread.refused]
        : query.includes("kind = 'agent_message'")
          ? [thread.said === undefined ? undefined : { content: thread.said }]
          : [thread.last === undefined ? undefined : { content: thread.last }]
    return Effect.succeed(rows.filter((row) => row !== undefined))
  }) as unknown as SqlClient.SqlClient)

const SCOPE = { sessionId: 'session_1', since: '2025-03-01T09:00:00.000Z' }
const FAILED = { attemptId: 'attempt_1', turnId: 'turn_1' }

const said = (thread: Kept, turn?: Ended) => lastDone('thread_1', FAILED, turn).pipe(Effect.provide(kept(thread)))

const call = (title: unknown, status?: string) => JSON.stringify({ title, ...(status === undefined ? {} : { status }) })

describe('what a step’s agent last did', () => {
  it.effect('is nothing where the turn isn’t known, or the thread kept nothing to say', () =>
    Effect.gen(function* () {
      assert.isNull(yield* said({ scope: undefined, last: call('npm test') }))
      assert.isNull(yield* said({ scope: SCOPE }))
      // A turn that ended as no class Althar names, and no last words to say.
      assert.isNull(yield* said({ scope: SCOPE }, { errorClass: 'unheard_of', failure: '  ', stopReason: 'end_turn' }))
    }),
  )

  it.effect('reads only what the session did since the attempt began, from the start where it never began', () =>
    Effect.gen(function* () {
      const asked: Array<ReadonlyArray<unknown>> = []
      yield* lastDone('thread_1', FAILED).pipe(Effect.provide(kept({ scope: { sessionId: 'session_1', since: null } }, asked)))
      assert.deepStrictEqual(asked[0], ['attempt_1', 'turn_1'])
      for (const values of asked.slice(1)) assert.deepStrictEqual(values, ['thread_1', 'session_1', ''])
    }),
  )

  it.effect('says its last call, and that it failed where it did', () =>
    Effect.gen(function* () {
      assert.strictEqual(yield* said({ scope: SCOPE, last: call('npm test') }), 'Its last call was npm test.')
      assert.strictEqual(yield* said({ scope: SCOPE, last: call('npm test', 'failed') }), 'Its last call, npm test, failed.')
      // A call with no title, a blank one, or content that isn't an object of JSON says nothing.
      for (const last of [call(undefined), call('   '), call(42), 'not json', 'null', '"npm test"'])
        assert.isNull(yield* said({ scope: SCOPE, last }))
    }),
  )

  it.effect('says a refused call first, in place of its last, with Althar’s reason where it gave one', () =>
    Effect.gen(function* () {
      const last = call('git push')
      assert.strictEqual(
        yield* said({ scope: SCOPE, last, refused: { content: call('rm -rf build'), reason: 'It deletes what the step keeps' } }),
        'Althar refused its call rm -rf build: It deletes what the step keeps.',
      )
      // A reason that ends a sentence already isn't given another end.
      assert.strictEqual(
        yield* said({ scope: SCOPE, refused: { content: call('rm -rf build'), reason: 'Not here!' } }),
        'Althar refused its call rm -rf build: Not here!',
      )
      for (const reason of [null, '  '])
        assert.strictEqual(
          yield* said({ scope: SCOPE, last, refused: { content: call('rm -rf build'), reason } }),
          'Althar refused its call rm -rf build.',
        )
      assert.strictEqual(yield* said({ scope: SCOPE, last, refused: { content: '{}', reason: null } }), 'Althar refused a call of its.')
    }),
  )

  it.effect('says how its turn ended: its failure first, else the class it ended on, else that its output ran out', () =>
    Effect.gen(function* () {
      const thread = { scope: SCOPE }
      assert.strictEqual(
        yield* said(thread, { failure: 'Overloaded', errorClass: 'transient', stopReason: 'max_tokens' }),
        'It ended on: Overloaded.',
      )
      assert.strictEqual(yield* said(thread, { failure: '', errorClass: 'usage_limit' }), 'Its turn ended on a usage limit.')
      assert.strictEqual(yield* said(thread, { errorClass: 'context_full' }), 'Its context filled up.')
      assert.strictEqual(yield* said(thread, { errorClass: 'unheard_of', stopReason: 'max_tokens' }), 'Its output ran out.')
    }),
  )

  it.effect('ends with its last words, each part in turn', () =>
    Effect.gen(function* () {
      assert.strictEqual(
        yield* said(
          { scope: SCOPE, last: call('npm test', 'failed'), said: JSON.stringify({ text: 'The tests\nfail on main.' }) },
          { errorClass: 'session_lost' },
        ),
        'Its last call, npm test, failed. Its session was lost. It last said: “The tests fail on main.”',
      )
      // Words that are blank, or no text at all, aren't said.
      for (const words of [JSON.stringify({ text: ' ' }), JSON.stringify({ title: 'x' }), '[]'])
        assert.isNull(yield* said({ scope: SCOPE, said: words }))
    }),
  )

  it.effect('cuts long words to about two lines, at a word', () =>
    Effect.gen(function* () {
      const long = `${'word '.repeat(80)}end`
      const words = (yield* said({ scope: SCOPE, said: JSON.stringify({ text: long }) })) ?? ''
      const quoted = /^It last said: “(.*)”$/.exec(words)?.[1] ?? ''
      assert.strictEqual(quoted, `${'word '.repeat(47)}word…`)
      assert.isAtMost(quoted.length, 241)
    }),
  )
})

describe('a text clipped', () => {
  it('is the text on one line where it fits', () => {
    assert.strictEqual(clipped('  two\n\tlines  ', 20), 'two lines')
    assert.strictEqual(clipped('exactly ten', 11), 'exactly ten')
  })

  it('is cut at its last word in reach, without the punctuation before the cut', () => {
    assert.strictEqual(clipped('Retry the checkout, then the payment', 24), 'Retry the checkout…')
    assert.strictEqual(clipped('Run it: then stop', 9), 'Run it…')
  })

  it('is cut where it reaches where a word that long has no space in reach', () => {
    assert.strictEqual(clipped('a supercalifragilistic word', 12), 'a supercalif…')
    assert.strictEqual(clipped('unbroken'.repeat(4), 10), 'unbrokenun…')
  })
})
