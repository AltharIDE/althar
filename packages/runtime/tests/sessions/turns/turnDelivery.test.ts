import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Deferred, Duration, Effect, Exit, Fiber, Option } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { Busy } from '../../../src/workflow/busy/busy'
import { Sessions } from '../../../src/sessions/sessions'
import * as Runtime from '../../../src/runtime'
import { commandId, privateSocketClient, refusal, served, socketClient } from '../../support/socket'
import { notices, onTestClock, runtime, task, turns, until } from '../../support/support'

const over = (row: { readonly state: string }) => row.state !== 'pending' && row.state !== 'delivered'
const say = (threadId: string, body: string, quiet = false, note = false) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    return yield* sessions.send({
      envelope: yield* Runtime.envelope('thread.send', { threadId, body }),
      threadId,
      body,
      sender: { kind: 'window' },
      quiet,
      note,
    })
  })

for (const recovery of ['Try again', 'new message'] as const) {
  it.live(`${recovery} delivers retained person and quiet input exactly once after a transient failure`, () => {
    const service: { down: 'offline' | undefined } = { down: undefined }
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const busy = yield* Busy
      const sql = yield* SqlClient.SqlClient
      const { task: created } = yield* task()
      yield* sessions.start({ threadId: created.threadId, agentId: 'codex' })
      yield* until(turns(created.threadId), (rows) => rows.length === 1 && rows.every(over))
      const note = yield* say(created.threadId, 'The previous check needs attention.', true, true)
      service.down = 'offline'
      const question = yield* say(created.threadId, 'Check the refund path.')
      yield* until(turns(created.threadId), (rows) => rows.length === 2 && rows.every(over))
      assert.lengthOf((yield* busy.now).holders, 0)
      assert.lengthOf(
        (yield* notices(created.threadId)).filter((notice) => notice['severity'] === 'error'),
        1,
      )
      const states = yield* sql<{ id: string; state: string }>`
        SELECT id, state FROM user_inputs WHERE id IN (${note.inputId}, ${question.inputId}) ORDER BY sequence`
      assert.deepStrictEqual(
        states.map((one) => one.state),
        ['noted', 'queued'],
      )
      service.down = undefined
      if (recovery === 'Try again') assert.isTrue(yield* sessions.tryAgain(created.threadId, true))
      else yield* say(created.threadId, 'Keep the fix small.')
      const rows = yield* until(turns(created.threadId), (rows) => rows.length === 3 && rows.every(over))
      assert.strictEqual(rows[2]?.state, 'completed')
      for (const text of ['The previous check needs attention.', 'Check the refund path.'])
        assert.strictEqual((rows[2]?.prompt ?? '').split(text).length - 1, 1)
      assert.lengthOf(
        yield* sql`SELECT d.id FROM turn_delivery_inputs i JOIN turn_deliveries d ON d.id = i.delivery_id
        WHERE i.user_input_id = ${question.inputId} AND d.state = 'completed'`,
        1,
      )
    }).pipe(Effect.provide(runtime(':memory:', { connection: () => service.down })))
  })
}

it.live('keeps a failed turn held when the same message command is retried', () => {
  const service: { down: 'offline' | undefined } = { down: undefined }
  return Effect.gen(function* () {
    const sessions = yield* Sessions
    const { task: created } = yield* task()
    const { threadId } = created
    const accepting = Effect.map(sessions.onTasks, (rows) => rows.find((one) => one.threadId === threadId)?.acceptingTurns)
    yield* sessions.start({ threadId, agentId: 'codex' })
    yield* until(turns(threadId), (rows) => rows.length === 1 && rows.every(over))
    const body = 'Check the refund path.'
    const envelope = yield* Runtime.envelope('thread.send', { threadId, body })
    const send = sessions.send({ envelope, threadId, body, sender: { kind: 'window' } })
    service.down = 'offline'
    const accepted = yield* send
    const failed = yield* until(turns(threadId), (rows) => rows.length === 2 && rows.every(over))
    assert.strictEqual(failed[1]?.errorClass, 'transient')
    assert.isFalse(yield* accepting)

    service.down = undefined
    assert.deepStrictEqual(yield* send, accepted)
    assert.isFalse(yield* accepting)
    assert.isTrue(yield* sessions.tryAgain(threadId, true))
    const resumed = yield* until(turns(threadId), (rows) => rows.length === 3 && rows.every(over))
    assert.strictEqual(resumed[2]?.state, 'completed')
    assert.isTrue(resumed[2]?.prompt?.includes(body))
  }).pipe(Effect.provide(runtime(':memory:', { connection: () => service.down })))
})

describe('Try again from a socket, which gives none of the person’s word', () => {
  it.live('tries again a failed turn with none of the person’s words in it or waiting, and never one with theirs', () => {
    const service: { down: 'offline' | undefined } = { down: undefined }
    return Effect.scoped(
      Effect.gen(function* () {
        const sessions = yield* Sessions
        const sql = yield* SqlClient.SqlClient
        const client = yield* socketClient
        const { task: created } = yield* task()
        const { threadId } = created
        yield* sessions.start({ threadId, agentId: 'codex' })
        yield* until(turns(threadId), (rows) => rows.length === 1 && rows.every(over))
        // Its session lost, with no turn of it failed: starting it again from the thread's record is the person's to say.
        yield* sessions.stop(threadId)
        assert.isTrue(yield* sessions.retryable(threadId))
        assert.strictEqual(yield* refusal(client.TryAgain({ commandId: commandId(), threadId })), 'PersonRequired')
        // Its latest turn failed on what the person said: sent again at a socket's press, it would count as their word then.
        yield* sessions.start({ threadId, agentId: 'codex' })
        service.down = 'offline'
        const asked = yield* say(threadId, 'Check the refund path.')
        const failed = yield* until(turns(threadId), (rows) => rows.at(-1)?.state === 'failed')
        assert.isFalse(yield* sessions.retriesNothingOfTheirs(threadId))
        assert.strictEqual(yield* refusal(client.TryAgain({ commandId: commandId(), threadId })), 'PersonRequired')
        // A turn on a socket's own message alone, failed, goes again from a socket; what the person said stays held.
        yield* client.Send({ commandId: commandId(), threadId, body: 'How is it going?', disposition: 'after_current' })
        const second = yield* until(turns(threadId), (rows) => rows.length === failed.length + 1 && rows.every(over))
        assert.strictEqual(second.at(-1)?.state, 'failed')
        assert.notInclude(second.at(-1)?.prompt ?? '', 'Check the refund path.')
        // What the person said waits beside it, held: not that either.
        assert.isFalse(yield* sessions.retriesNothingOfTheirs(threadId))
        yield* sql`UPDATE user_inputs SET state = 'withdrawn', held_for_person = 0 WHERE id = ${asked.inputId}`
        assert.isTrue(yield* sessions.retriesNothingOfTheirs(threadId))
        service.down = undefined
        assert.isUndefined(yield* refusal(client.TryAgain({ commandId: commandId(), threadId })))
        const rows = yield* until(turns(threadId), (all) => all.at(-1)?.state === 'completed' && all.length > second.length)
        assert.include(rows.at(-1)?.prompt ?? '', 'How is it going?')
      }),
    ).pipe(Effect.provide(served(runtime(':memory:', { connection: () => service.down }))))
  })
})

describe('A socket’s message past what the person said and was held', () => {
  for (const theirs of ['new message', 'Try again'] as const) {
    it.live(`goes on its own, and what the person said waits for their own ${theirs}`, () => {
      const service: { down: 'offline' | undefined } = { down: undefined }
      return Effect.scoped(
        Effect.gen(function* () {
          const sessions = yield* Sessions
          const sql = yield* SqlClient.SqlClient
          const client = yield* privateSocketClient
          const { task: created } = yield* task()
          const { threadId } = created
          const origins = sql<{ origin: string; prompt: string }>`
            SELECT origin, prompt FROM turn_deliveries WHERE thread_id = ${threadId} ORDER BY requested_at, rowid`
          yield* sessions.start({ threadId, agentId: 'codex' })
          yield* until(turns(threadId), (rows) => rows.length === 1 && rows.every(over))
          // What the person said, held: its turn failed as the agent's service was out of reach.
          service.down = 'offline'
          const asked = yield* say(threadId, 'Push the fix to main.')
          yield* until(turns(threadId), (rows) => rows.length === 2 && rows.every(over))
          service.down = undefined
          // A socket's message goes on its own, a turn of Althar's: what the person said isn't in it.
          yield* client.Send({ commandId: commandId(), threadId, body: 'How is it going?', disposition: 'after_current' })
          const alone = yield* until(origins, (rows) => rows.length === 3 && rows[2]?.prompt.includes('How is it going?') === true)
          assert.notInclude(alone[2]?.prompt ?? '', 'Push the fix to main.')
          assert.strictEqual(alone[2]?.origin, 'system')
          yield* until(turns(threadId), (rows) => rows.length === 3 && rows.every(over))
          // Still held for the person, and nothing else takes it: not the socket's Try again, which would say it as theirs.
          const [held] = yield* sql<{ state: string }>`SELECT state FROM user_inputs WHERE id = ${asked.inputId}`
          assert.strictEqual(held?.state, 'queued')
          assert.isTrue(yield* sessions.retryable(threadId))
          assert.strictEqual(yield* refusal(client.TryAgain({ commandId: commandId(), threadId })), 'PersonRequired')
          assert.lengthOf(yield* turns(threadId), 3)
          // The person's own word lets it go, as theirs.
          if (theirs === 'new message') yield* say(threadId, 'Keep it small.')
          else assert.isTrue(yield* sessions.tryAgain(threadId, true))
          const rows = yield* until(origins, (all) => all.length === 4 && all[3]?.prompt.includes('Push the fix to main.') === true)
          assert.strictEqual(rows[3]?.origin, 'person')
          yield* until(turns(threadId), (all) => all.length === 4 && all.every(over))
          assert.lengthOf(
            yield* sql`SELECT d.id FROM turn_delivery_inputs i JOIN turn_deliveries d ON d.id = i.delivery_id
              WHERE i.user_input_id = ${asked.inputId} AND d.origin = 'person' AND d.state = 'completed'`,
            1,
          )
        }),
      ).pipe(Effect.provide(served(runtime(':memory:', { connection: () => service.down }))))
    })
  }
})

describe('A socket’s start or switch past what the person said and was held', () => {
  for (const how of ['start', 'switch'] as const) {
    it.live(`leaves it waiting for the person’s own word: a socket’s ${how}`, () => {
      const service: { down: 'offline' | undefined } = { down: undefined }
      return Effect.scoped(
        Effect.gen(function* () {
          const sessions = yield* Sessions
          const sql = yield* SqlClient.SqlClient
          const client = yield* privateSocketClient
          const { task: created } = yield* task()
          const { threadId } = created
          yield* sessions.start({ threadId, agentId: 'codex' })
          yield* until(turns(threadId), (rows) => rows.length === 1 && rows.every(over))
          service.down = 'offline'
          yield* say(threadId, 'Push the fix to main.')
          yield* until(turns(threadId), (rows) => rows.length === 2 && rows.every(over))
          service.down = undefined
          // Started again, or handed to another agent, from a socket: its session waits on the person, and sends nothing.
          if (how === 'start') {
            yield* client.StopSession({ commandId: commandId(), threadId })
            yield* client.StartSession({ commandId: commandId(), threadId, agentId: 'codex' })
          } else yield* client.SwitchAgent({ commandId: commandId(), threadId, agentId: 'opencode' })
          yield* until(sessions.retryable(threadId), (retryable) => retryable)
          assert.lengthOf(yield* turns(threadId), 2)
          // The person's own word sends it, as theirs.
          yield* say(threadId, 'Keep it small.')
          const rows = yield* until(turns(threadId), (all) => all.length === 3 && all.every(over))
          assert.include(rows[2]?.prompt ?? '', 'Push the fix to main.')
          const [last] = yield* sql<{ origin: string }>`SELECT origin FROM turn_deliveries WHERE id = ${rows[2]?.id ?? ''}`
          assert.strictEqual(last?.origin, 'person')
        }),
      ).pipe(Effect.provide(served(runtime(':memory:', { connection: () => service.down }))))
    })
  }
})

describe('replacement ownership', () => {
  it.live('restores the outgoing session after replacement startup fails, delivering the waiting input once', () => {
    let rejectStartup: (reason: Error) => void = () => {}
    let holdStartup: Promise<void> | undefined
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const sql = yield* SqlClient.SqlClient
      const { task: created } = yield* task()
      yield* sessions.start({ threadId: created.threadId, agentId: 'codex' })
      yield* until(turns(created.threadId), (rows) => rows.length === 1 && rows.every(over))
      const original = Option.getOrThrow(yield* sessions.running(created.threadId)).sessionId
      const askedForPlace = yield* Deferred.make<void>()
      const givenPlace = yield* Deferred.make<void>()
      yield* sessions.gateTurns((_lead, work) =>
        Effect.gen(function* () {
          yield* Deferred.succeed(askedForPlace, undefined)
          yield* Deferred.await(givenPlace)
          yield* work(Effect.void)
          return true
        }),
      )
      const question = yield* say(created.threadId, 'Check the refund path.')
      yield* Deferred.await(askedForPlace)
      holdStartup = new Promise<void>((_resolve, reject) => {
        rejectStartup = reject
      })
      // It can fail before the transport reaches session/new; keep the rejected promise observed until it does.
      void holdStartup.catch(() => {})
      const switched = yield* Effect.forkChild(Effect.exit(sessions.switchAgent({ threadId: created.threadId, agentId: 'opencode' })))
      yield* until(
        sql`SELECT id FROM provider_sessions WHERE thread_id = ${created.threadId} AND agent_id = 'opencode'`,
        (rows) => rows.length === 1,
      )
      yield* Deferred.succeed(givenPlace, undefined)
      rejectStartup(new Error('Replacement failed to start'))
      assert.isTrue(Exit.isFailure(yield* Fiber.join(switched)))
      const rows = yield* until(turns(created.threadId), (rows) => rows.length === 2 && rows.every(over))
      assert.strictEqual(rows[1]?.providerSessionId, original)
      assert.strictEqual(rows[1]?.state, 'completed')
      assert.lengthOf(yield* sql`SELECT delivery_id FROM turn_delivery_inputs WHERE user_input_id = ${question.inputId}`, 1)
      assert.strictEqual(Option.getOrThrow(yield* sessions.running(created.threadId)).sessionId, original)
    }).pipe(Effect.provide(runtime(':memory:', {}, { each: { opencode: { beforeNewSession: () => holdStartup ?? Promise.resolve() } } })))
  })
})

/** Holds git at a file of the task's worktree as its files are kept, until let go: a big repository's snapshot, or a slow disk's. */
const heldSnapshot = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [folder] = yield* sql<{ path: string }>`
      SELECT f.path FROM folders f JOIN threads t ON t.task_id = f.task_id WHERE t.id = ${threadId} AND f.access = 'write'`
    const path = folder?.path ?? ''
    const marks = mkdtempSync(join(tmpdir(), 'althar-held-')).replaceAll('\\', '/')
    const git = (...args: Array<string>) => execFileSync('git', args, { cwd: path, encoding: 'utf8' }).trim()
    git('config', 'filter.held.clean', `sh -c 'touch "${marks}/held"; while [ ! -e "${marks}/go" ]; do sleep 0.05; done; cat'`)
    const attributes = resolve(path, git('rev-parse', '--git-path', 'info/attributes'))
    mkdirSync(dirname(attributes), { recursive: true })
    writeFileSync(attributes, 'held.txt filter=held\n')
    writeFileSync(join(path, 'held.txt'), 'New work\n')
    return {
      held: until(
        Effect.sync(() => existsSync(join(marks, 'held'))),
        (held) => held,
      ),
      letGo: Effect.sync(() => writeFileSync(join(marks, 'go'), '')),
    }
  })

describe('a turn whose files are still being kept as it starts', () => {
  const lasting = 'Keep thinking. [answers-after:300s]'

  it.effect('is stopped for what the person sends now once its prompt is out, and the next turn says it', () =>
    onTestClock(
      Effect.gen(function* () {
        const sessions = yield* Sessions
        const { task: created } = yield* task()
        const { threadId } = created
        yield* sessions.start({ threadId, agentId: 'codex' })
        yield* until(turns(threadId), (rows) => rows.length === 1 && rows.every(over))
        const snapshot = yield* heldSnapshot(threadId)
        yield* say(threadId, lasting)
        yield* snapshot.held
        const body = 'Use the retry helper.'
        yield* sessions.send({
          envelope: yield* Runtime.envelope('thread.send', { threadId, body }),
          threadId,
          body,
          sender: { kind: 'window' },
          disposition: 'interrupt_and_continue',
        })
        // Longer than anything waits for a prompt to go out.
        yield* TestClock.adjust(Duration.seconds(6))
        yield* snapshot.letGo
        const rows = yield* until(turns(threadId), (all) => all.length === 3 && all.every(over))
        assert.deepStrictEqual(
          rows.slice(1).map((one) => one.state),
          ['interrupted', 'completed'],
        )
        assert.include(rows[2]?.prompt ?? '', body)
      }).pipe(Effect.provide(runtime(':memory:'))),
    ),
  )

  it.effect('goes on where what is said meanwhile waits for it to end, though what it carries was sent now', () =>
    onTestClock(
      Effect.gen(function* () {
        const sessions = yield* Sessions
        const { task: created } = yield* task()
        const { threadId } = created
        yield* sessions.start({ threadId, agentId: 'codex' })
        yield* until(turns(threadId), (rows) => rows.length === 1 && rows.every(over))
        const snapshot = yield* heldSnapshot(threadId)
        for (const [body, disposition] of [
          ['Use the retry helper. [answers-after:2s]', 'interrupt_and_continue'],
          ['Then run the linter.', 'after_current'],
        ] as const) {
          yield* sessions.send({
            envelope: yield* Runtime.envelope('thread.send', { threadId, body }),
            threadId,
            body,
            sender: { kind: 'window' },
            disposition,
          })
          // The first is in the turn being readied before the second is said.
          yield* snapshot.held
          yield* TestClock.adjust(Duration.seconds(1))
        }
        yield* snapshot.letGo
        const rows = yield* until(turns(threadId), (all) => all.length === 3 && all.every(over))
        assert.deepStrictEqual(
          rows.slice(1).map((one) => one.state),
          ['completed', 'completed'],
        )
        assert.include(rows[2]?.prompt ?? '', 'Then run the linter.')
      }).pipe(Effect.provide(runtime(':memory:'))),
    ),
  )

  it.effect('is stopped by Stop once its prompt is out', () =>
    onTestClock(
      Effect.gen(function* () {
        const sessions = yield* Sessions
        const { task: created } = yield* task()
        const { threadId } = created
        yield* sessions.start({ threadId, agentId: 'codex' })
        yield* until(turns(threadId), (rows) => rows.length === 1 && rows.every(over))
        const snapshot = yield* heldSnapshot(threadId)
        yield* say(threadId, lasting)
        yield* snapshot.held
        yield* sessions.interrupt(threadId, 'person', true)
        yield* TestClock.adjust(Duration.seconds(6))
        yield* snapshot.letGo
        const rows = yield* until(turns(threadId), (all) => all.length === 2 && all.every(over))
        assert.strictEqual(rows[1]?.state, 'interrupted')
      }).pipe(Effect.provide(runtime(':memory:'))),
    ),
  )
})

describe('Stop after dispatch', () => {
  it.live('ends a pending turn cleanly when its preparation never releases before the stop grace', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const sql = yield* SqlClient.SqlClient
      const { task: created } = yield* task()
      yield* sessions.start({ threadId: created.threadId, agentId: 'codex' })
      yield* until(turns(created.threadId), (rows) => rows.length === 1 && rows.every(over))
      const prepared = yield* Deferred.make<void>()
      yield* sessions.gateTurns((_lead, work) => Effect.as(work(Effect.andThen(Deferred.succeed(prepared, undefined), Effect.never)), true))
      const input = yield* say(created.threadId, 'Never dispatch these words after Stop.')
      yield* Deferred.await(prepared)
      yield* sessions.stop(created.threadId)
      const rows = yield* turns(created.threadId)
      assert.deepStrictEqual(
        rows.slice(1).map((one) => [one.state, one.errorClass]),
        [['interrupted', null]],
      )
      const [waiting] = yield* sql<{ state: string }>`SELECT state FROM user_inputs WHERE id = ${input.inputId}`
      assert.strictEqual(waiting?.state, 'queued')
    }).pipe(Effect.provide(runtime(':memory:', {}, { stopGrace: Duration.zero }))),
  )

  it.live('interrupts the actual current prompt when Stop arrives as its request reaches the agent', () => {
    let stopAtRequest: (() => void) | undefined
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const { task: created } = yield* task()
      yield* sessions.start({ threadId: created.threadId, agentId: 'codex' })
      yield* until(turns(created.threadId), (rows) => rows.length === 1 && rows.every(over))
      const stopped = yield* Deferred.make<void>()
      stopAtRequest = () => {
        stopAtRequest = undefined
        // Forking at request receipt puts Stop between dispatch and the adapter's started callback.
        Effect.runFork(sessions.stop(created.threadId).pipe(Effect.ensuring(Deferred.succeed(stopped, undefined))))
      }
      yield* say(created.threadId, 'Keep thinking. [answers-after:5s]')
      yield* Deferred.await(stopped)
      const rows = yield* turns(created.threadId)
      assert.deepStrictEqual(
        rows.slice(1).map((one) => [one.state, one.errorClass]),
        [['interrupted', null]],
      )
      assert.isTrue(Option.isNone(yield* sessions.running(created.threadId)))
    }).pipe(Effect.provide(runtime(':memory:', { promptAsked: () => stopAtRequest?.() }, { stopGrace: Duration.seconds(30) })))
  })
})
