import { Database } from '@althar/persistence-sqlite'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { clipped, type Ended, lastDone } from '../src/lastDone'

/*
 * What a step's agent last did before it ended without its report, in words
 * for the person (DEV-311), read straight from the thread's rows: a refusal
 * first, with or without its call's title and Althar's reason; else its last
 * call, failed or not; then how its turn ended, by the agent's failure, a
 * known class of error, or its output running out; and its last words, cut
 * to about two lines. Only the ended turn's session counts, only since its
 * attempt began, and nothing undone. Where none of it says anything, it is
 * null. The rows stand alone here, without the tasks and sessions they would
 * hang from, so foreign keys are off.
 */

const hex = (n: number) => n.toString(16).padStart(32, '0')
const THREAD = `thr_${hex(1)}`
const PROJECT = 'prj_lastdone'
const SESSION = 'session-ended'
const ATTEMPT = `natt_${hex(1)}`
const TURN = `turn_${hex(1)}`
const failed = { attemptId: ATTEMPT, turnId: TURN }

const at = (minute: number) => `2026-01-01T10:${String(minute).padStart(2, '0')}:00.000Z`

/** A profile with the turn that ended, in the session, and its attempt begun at 10:10, or with no attempt at all. */
const profile = (attempt: 'started' | 'admitted' | 'none' = 'started') =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`PRAGMA foreign_keys = OFF`
    yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: TURN, projectId: PROJECT, threadId: THREAD, providerSessionId: SESSION, controllerGeneration: 1, state: 'completed', requestedAt: at(10) })}`
    if (attempt !== 'none')
      yield* sql`INSERT INTO node_attempts ${sql.insert({
        id: ATTEMPT,
        projectId: PROJECT,
        nodeId: 'node',
        attemptNumber: 1,
        runAttemptId: 'run-attempt',
        controllerGeneration: 1,
        state: 'failed',
        admittedAt: at(10),
        startedAt: attempt === 'started' ? at(10) : null,
      })}`
    let made = 0
    /** An item in the thread: a tool call, or the agent's words. */
    const item = (
      kind: 'tool_call' | 'agent_message',
      content: unknown,
      options: { readonly minute?: number; readonly session?: string; readonly undone?: boolean; readonly call?: string } = {},
    ) =>
      Effect.gen(function* () {
        made += 1
        const createdAt = at(options.minute ?? 20 + made)
        yield* sql`INSERT INTO thread_items ${sql.insert({
          id: `item_${hex(made)}`,
          projectId: PROJECT,
          threadId: THREAD,
          sequence: made,
          kind,
          providerSessionId: options.session ?? SESSION,
          toolCallId: kind === 'tool_call' ? (options.call ?? `call-${made}`) : null,
          content: typeof content === 'string' ? content : JSON.stringify(content),
          createdAt,
          undoneAt: options.undone === true ? createdAt : null,
        })}`
        return options.call ?? `call-${made}`
      })
    /** Althar refuses a call: its permission request, and the decision, with the reason given. */
    const refuse = (call: string, reason: string | null) =>
      Effect.gen(function* () {
        made += 1
        yield* sql`INSERT INTO permission_requests ${sql.insert({ id: `perm_${hex(made)}`, projectId: PROJECT, providerSessionId: SESSION, toolCallId: call, toolKind: 'other', title: 'call', actionDigest: `digest-${made}`, state: 'decided', receivedAt: at(30) })}`
        yield* sql`INSERT INTO decisions ${sql.insert({ id: `dec_${hex(made)}`, projectId: PROJECT, permissionRequestId: `perm_${hex(made)}`, outcome: 'reject', scope: 'once', reason, decidedByActorId: 'actor', decidedAt: at(30) })}`
      })
    const said = (turn?: Ended) => lastDone(THREAD, failed, turn)
    return { item, refuse, said }
  })

const fresh = Database.layer({ filename: ':memory:' })

describe('what a step’s agent last did', () => {
  it.effect('is null for a turn Althar has no record of, and for one that did and said nothing', () =>
    Effect.gen(function* () {
      assert.isNull(yield* lastDone(THREAD, { attemptId: ATTEMPT, turnId: `turn_${hex(9)}` }))
      const { said } = yield* profile('none')
      assert.isNull(yield* said())
      assert.isNull(yield* said({ errorClass: 'something_new', failure: '   ', stopReason: 'end_turn' }))
    }).pipe(Effect.provide(fresh)),
  )

  it.effect('says how its turn ended: the agent’s failure first, else its class of error, else its output running out', () =>
    Effect.gen(function* () {
      const { said } = yield* profile()
      assert.strictEqual(yield* said({ failure: 'The model crashed', errorClass: 'transient' }), 'It ended on: The model crashed.')
      assert.strictEqual(yield* said({ failure: 'Gone!' }), 'It ended on: Gone!')
      for (const [errorClass, words] of [
        ['usage_limit', 'Its turn ended on a usage limit.'],
        ['context_full', 'Its context filled up.'],
        ['session_lost', 'Its session was lost.'],
        ['auth_required', 'It was signed out.'],
        ['invalid_request', 'Its service refused the request.'],
        ['transient', 'Its service kept failing.'],
      ] as const)
        assert.strictEqual(yield* said({ failure: ' ', errorClass }), words)
      assert.strictEqual(yield* said({ errorClass: 'unheard_of', stopReason: 'max_tokens' }), 'Its output ran out.')
    }).pipe(Effect.provide(fresh)),
  )

  it.effect('says its last call, whether it failed, and its last words cut to two lines', () =>
    Effect.gen(function* () {
      const { item, said } = yield* profile()
      yield* item('tool_call', { title: 'npm install', status: 'completed' })
      assert.strictEqual(yield* said(), 'Its last call was npm install.')
      yield* item('tool_call', { title: 'npm   test\n --watch', status: 'failed' })
      yield* item('agent_message', { text: 'I ran the tests.' })
      assert.strictEqual(
        yield* said({ stopReason: 'max_tokens' }),
        'Its last call, npm test --watch, failed. Its output ran out. It last said: “I ran the tests.”',
      )
      // Long words are cut at a word, without the comma it ended on.
      const long = `${'The checkout retries, '.repeat(20)}and then it stops.`
      yield* item('agent_message', { text: long })
      const words = (yield* said()) ?? ''
      assert.include(words, 'It last said: “The checkout retries, The checkout')
      assert.match(words, /checkout…”$/)
      assert.isBelow(words.length, 320)
    }).pipe(Effect.provide(fresh)),
  )

  it.effect('says nothing of a call or words without a title or text, or that aren’t JSON objects', () =>
    Effect.gen(function* () {
      const { item, said } = yield* profile()
      yield* item('tool_call', '42')
      yield* item('agent_message', 'null')
      assert.isNull(yield* said())
      yield* item('tool_call', { title: '   ', status: 'failed' })
      yield* item('agent_message', { text: '  ' })
      assert.isNull(yield* said())
      yield* item('agent_message', { text: 7 })
      assert.isNull(yield* said())
    }).pipe(Effect.provide(fresh)),
  )

  it.effect('puts a refusal first, with its call’s title and Althar’s reason where there are, before how it ended', () =>
    Effect.gen(function* () {
      const { item, refuse, said } = yield* profile()
      const untitled = yield* item('tool_call', { status: 'failed' })
      yield* refuse(untitled, null)
      assert.strictEqual(yield* said(), 'Althar refused a call of its.')
      const blank = yield* item('tool_call', { title: 'git push --force', status: 'failed' })
      yield* refuse(blank, '   ')
      assert.strictEqual(yield* said(), 'Althar refused its call git push --force.')
      const reasoned = yield* item('tool_call', { title: 'rm -rf build', status: 'failed' })
      yield* refuse(reasoned, 'This role only reads')
      // Its own later call that wasn't refused doesn't take the refusal's place.
      yield* item('tool_call', { title: 'ls', status: 'completed' })
      assert.strictEqual(
        yield* said({ errorClass: 'session_lost' }),
        'Althar refused its call rm -rf build: This role only reads. Its session was lost.',
      )
    }).pipe(Effect.provide(fresh)),
  )

  it.effect('counts only the ended session’s items since its attempt began, and nothing undone', () =>
    Effect.gen(function* () {
      const { item, said } = yield* profile('admitted')
      yield* item('tool_call', { title: 'before the attempt', status: 'failed' }, { minute: 5 })
      yield* item('tool_call', { title: 'another agent’s', status: 'failed' }, { session: 'session-other' })
      yield* item('tool_call', { title: 'taken back', status: 'failed' }, { undone: true })
      yield* item('agent_message', { text: 'Said before.' }, { minute: 1 })
      assert.isNull(yield* said())
      yield* item('tool_call', { title: 'its own', status: 'completed' })
      assert.strictEqual(yield* said(), 'Its last call was its own.')
    }).pipe(Effect.provide(fresh)),
  )

  it.effect('with no attempt on record, counts the session’s items from the start', () =>
    Effect.gen(function* () {
      const { item, said } = yield* profile('none')
      yield* item('tool_call', { title: 'first thing', status: 'completed' }, { minute: 0 })
      assert.strictEqual(yield* said(), 'Its last call was first thing.')
    }).pipe(Effect.provide(fresh)),
  )
})

describe('a text clipped for the card', () => {
  it('is kept whole, on one line, where it fits', () => {
    assert.strictEqual(clipped('  one\n\ttwo   three ', 20), 'one two three')
    assert.strictEqual(clipped('exactly ten', 11), 'exactly ten')
  })

  it('is cut at a word past half way, without the punctuation it ended on', () => {
    assert.strictEqual(clipped('alpha beta; gamma delta', 12), 'alpha beta…')
    assert.strictEqual(clipped('alpha beta gamma.', 16), 'alpha beta…')
  })

  it('is cut where it reaches the most, where its last word starts before half way', () => {
    assert.strictEqual(clipped('ab cdefghijklmnop', 10), 'ab cdefghi…')
    assert.strictEqual(clipped('abcdefghijklmnop', 6), 'abcdef…')
  })
})
