import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { scenarios } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Duration, Effect, Fiber, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Coordinator } from '../../../src/coordinator/coordinator'
import { answerEnvelope, Questions, tellAnswer } from '../../../src/policy/permissions/questions'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Runs } from '../../../src/workflow/runs/runs'
import { Projects } from '../../../src/workspace/projects/projects'
import { repository, runtime, settle, task, turns, until } from '../../support/support'

/*
 * An answer to a question whose agent has gone, where Althar stops before an
 * agent read it: the next launch starts one for it, once, and none where it
 * was read, or the person stopped the thread after.
 */

const over = (rows: ReadonlyArray<{ readonly state: string }>) => rows.every((row) => !['pending', 'delivered'].includes(row.state))

/** The record as a crash now would leave it, for another launch. */
const crash = Effect.gen(function* () {
  const snapshot = join(mkdtempSync(join(tmpdir(), 'althar-answers-owed-')), 'profile.sqlite')
  const sql = yield* SqlClient.SqlClient
  yield* sql`VACUUM INTO ${snapshot}`
  return snapshot
})

const envelope = (body: string) => Runtime.envelope('thread.send', { body })

/** A coordinator, stopped as it waits on the question it asked the person. */
const asked = Effect.gen(function* () {
  const coordinator = yield* Coordinator
  const projects = yield* Projects
  const sessions = yield* Sessions
  const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  const threadId = yield* coordinator.thread(project.projectId)
  const say = (body: string) =>
    Effect.gen(function* () {
      yield* coordinator.say({ envelope: yield* envelope(body), threadId, body, disposition: 'after_current' })
    })
  yield* say('hello')
  yield* until(turns(threadId), (rows) => rows.length === 1 && over(rows))
  yield* say(scenarios.question)
  const attentionId = yield* question
  yield* sessions.stop(threadId)
  return { threadId, attentionId }
})

/** The one question open, by its call. */
const question = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const [open] = yield* until(
    sql<{ id: string }>`SELECT id FROM attention_requests WHERE kind = 'question' AND state = 'open'`,
    (rows) => rows.length === 1,
  )
  return open?.id ?? ''
})

const answering = (attentionId: string) =>
  Effect.gen(function* () {
    return {
      envelope: yield* Runtime.envelope('attention.answer_question', { attentionId }),
      attentionId,
      answers: { database: { values: ['postgres'] } },
    }
  })

/** The person's answer told to a coordinator, as the window's call has it. */
const answers = (attentionId: string) =>
  Effect.gen(function* () {
    const coordinator = yield* Coordinator
    const questions = yield* Questions
    const kept = yield* questions.answer(yield* answering(attentionId))
    if (kept.told) return assert.fail('the coordinator that asked has gone')
    const telling = coordinator.say({
      envelope: yield* answerEnvelope(kept.threadId, attentionId),
      threadId: kept.threadId,
      body: kept.body,
      disposition: 'after_current',
      quiet: true,
      answers: attentionId,
    })
    yield* tellAnswer(attentionId, kept, telling)
  })

const inputs = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ state: string }>`SELECT state FROM user_inputs WHERE thread_id = ${threadId} ORDER BY sequence`
    return rows.map((row) => row.state)
  })

/** What is owed of the answers, as the store keeps it. */
const owed = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const rows = yield* sql<{ state: string }>`SELECT state FROM work_items WHERE kind = 'call_closed'`
  return rows.map((row) => row.state)
})

/** Nothing starts on the thread, in what is under way and a while after. */
const starts = (threadId: string, count: number) =>
  Effect.gen(function* () {
    yield* settle()
    yield* Effect.sleep(Duration.millis(300))
    assert.lengthOf(yield* turns(threadId), count)
    assert.isTrue(Option.isNone(yield* (yield* Sessions).running(threadId)))
  })

describe('an answer a coordinator that has gone is told', () => {
  it.live('starts none at the next launch, where they stopped the one it started', () =>
    Effect.gen(function* () {
      let holds = false
      const starting = Deferred.makeUnsafe<void>()
      const place = Deferred.makeUnsafe<void>()
      const beforeNewSession = async () => {
        if (!holds) return
        Effect.runSync(Deferred.succeed(starting, undefined))
        await Effect.runPromise(Deferred.await(place))
      }
      const { threadId, snapshot } = yield* Effect.gen(function* () {
        const { threadId, attentionId } = yield* asked
        holds = true
        const telling = yield* Effect.forkChild(Effect.exit(answers(attentionId)))
        yield* Deferred.await(starting)
        yield* (yield* Sessions).stop(threadId)
        yield* Deferred.succeed(place, undefined)
        assert.strictEqual((yield* Fiber.join(telling))._tag, 'Failure')
        assert.deepStrictEqual((yield* inputs(threadId)).at(-1), 'queued')
        assert.deepStrictEqual(yield* owed, ['claimed'])
        return { threadId, snapshot: yield* crash }
      }).pipe(Effect.provide(runtime(':memory:', { beforeNewSession }, { stopGrace: Duration.seconds(30) })))
      yield* Effect.gen(function* () {
        yield* starts(threadId, 2)
        assert.deepStrictEqual((yield* inputs(threadId)).at(-1), 'queued')
        assert.deepStrictEqual(yield* owed, ['done'])
      }).pipe(Effect.provide(runtime(snapshot)))
    }),
  )

  it.live('starts none at the next launch, where one they started has read it', () =>
    Effect.gen(function* () {
      let fails = false
      const beforeNewSession = async () => {
        if (fails) throw new Error('It broke.')
      }
      const { threadId, snapshot } = yield* Effect.gen(function* () {
        const sessions = yield* Sessions
        const { threadId, attentionId } = yield* asked
        fails = true
        assert.strictEqual((yield* Effect.exit(answers(attentionId)))._tag, 'Failure')
        assert.deepStrictEqual(yield* owed, ['claimed'])
        fails = false
        yield* sessions.startLast(threadId)
        yield* until(turns(threadId), (rows) => rows.length === 3 && over(rows))
        assert.deepStrictEqual((yield* inputs(threadId)).at(-1), 'delivered')
        yield* sessions.stop(threadId)
        return { threadId, snapshot: yield* crash }
      }).pipe(Effect.provide(runtime(':memory:', { beforeNewSession })))
      yield* Effect.gen(function* () {
        yield* starts(threadId, 3)
        assert.deepStrictEqual(yield* owed, ['done'])
      }).pipe(Effect.provide(runtime(snapshot)))
    }),
  )
})

describe('an answer a lead that has gone is told', () => {
  /** A task's lead with no run, stopped by the person as it waits on the question it asked them. */
  const lead = Effect.gen(function* () {
    const sessions = yield* Sessions
    const { task: created } = yield* task()
    const { threadId } = created
    yield* sessions.start({ threadId, agentId: 'codex' })
    yield* until(turns(threadId), (rows) => rows.length === 1 && over(rows))
    yield* sessions.send({ envelope: yield* envelope(scenarios.question), threadId, body: scenarios.question })
    const attentionId = yield* question
    yield* sessions.stop(threadId)
    return { threadId, attentionId }
  })

  /** The next launch starts the lead, which reads the answer, once. */
  const read = (threadId: string, snapshot: string) =>
    Effect.gen(function* () {
      yield* Effect.gen(function* () {
        yield* until(turns(threadId), (rows) => rows.length === 3 && over(rows))
        assert.deepStrictEqual(yield* inputs(threadId), ['delivered', 'delivered'])
        yield* settle()
        assert.deepStrictEqual(yield* owed, ['done'])
        yield* (yield* Sessions).stop(threadId)
        const again = yield* crash
        return again
      }).pipe(
        Effect.provide(runtime(snapshot)),
        Effect.flatMap((again) => starts(threadId, 3).pipe(Effect.provide(runtime(again)))),
      )
    })

  it.live('starts one at the next launch, where Althar crashed before its session was kept', () =>
    Effect.gen(function* () {
      const { threadId, snapshot } = yield* Effect.gen(function* () {
        const runs = yield* Runs
        const sessions = yield* Sessions
        const { threadId, attentionId } = yield* lead
        const starting = yield* Deferred.make<void>()
        const place = yield* Deferred.make<void>()
        yield* sessions.gateStarts(() =>
          Effect.andThen(Deferred.succeed(starting, undefined), Effect.as(Deferred.await(place), Effect.void)),
        )
        const telling = yield* Effect.forkChild(Effect.exit(runs.answer(yield* answering(attentionId))))
        yield* Deferred.await(starting)
        const snapshot = yield* crash
        yield* Deferred.succeed(place, undefined)
        yield* Fiber.join(telling)
        return { threadId, snapshot }
      }).pipe(Effect.provide(runtime()))
      yield* read(threadId, snapshot)
    }),
  )

  it.live('starts one at the next launch, where Althar crashed before it was in the queue', () =>
    Effect.gen(function* () {
      const { threadId, snapshot } = yield* Effect.gen(function* () {
        const { threadId, attentionId } = yield* lead
        const kept = yield* (yield* Questions).answer(yield* answering(attentionId))
        assert.isFalse(kept.told)
        return { threadId, snapshot: yield* crash }
      }).pipe(Effect.provide(runtime()))
      yield* read(threadId, snapshot)
    }),
  )

  it.live('carries on its run at the next launch, where the lead’s step waited on the answer', () =>
    Effect.gen(function* () {
      const asks = yield* Effect.gen(function* () {
        const plans = yield* Plans
        const projects = yield* Projects
        const { personId } = yield* Instance
        const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
        const created = yield* projects.createTask({
          envelope: yield* Runtime.envelope('task.create', {}),
          projectId: project.projectId,
          title: 'Pick the cache database',
          description: 'Ask which database first. [lead:ask]',
          draft: true,
        })
        const planId = yield* plans.propose({
          projectId: project.projectId as ProjectId,
          taskId: created.taskId,
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
          reason: null,
          actorId: personId,
        })
        yield* plans.start(planId, personId)
        yield* question
        return yield* crash
      }).pipe(Effect.provide(runtime()))
      const step = Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const [row] = yield* sql<{ state: string }>`
          SELECT a.state FROM node_attempts a JOIN nodes n ON n.id = a.node_id WHERE n.node_key = 'implement' ORDER BY a.admitted_at DESC`
        return row?.state
      })
      // A launch finds its step waiting on them, and stops as they answer.
      const answered = yield* Effect.gen(function* () {
        const attentionId = yield* question
        yield* settle()
        assert.strictEqual(yield* step, 'waiting_attention')
        const { envelope: said } = yield* answering(attentionId)
        const kept = yield* (yield* Questions).answer({ envelope: said, attentionId, answers: { question_0: { values: ['Postgres'] } } })
        assert.isFalse(kept.told)
        return yield* crash
      }).pipe(Effect.provide(runtime(asks)))
      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        yield* until(sql<{ state: string }>`SELECT state FROM user_inputs`, (rows) => rows.length === 1 && rows[0]?.state === 'delivered')
        assert.notStrictEqual(yield* step, 'waiting_attention')
      }).pipe(Effect.provide(runtime(answered)))
    }),
  )

  it.live('starts none at the next launch, where they stopped the one it started', () =>
    Effect.gen(function* () {
      const { threadId, snapshot } = yield* Effect.gen(function* () {
        const runs = yield* Runs
        const sessions = yield* Sessions
        const { threadId, attentionId } = yield* lead
        const starting = yield* Deferred.make<void>()
        const place = yield* Deferred.make<void>()
        yield* sessions.gateStarts(() =>
          Effect.andThen(Deferred.succeed(starting, undefined), Effect.as(Deferred.await(place), Effect.void)),
        )
        const telling = yield* Effect.forkChild(Effect.exit(runs.answer(yield* answering(attentionId))))
        yield* Deferred.await(starting)
        yield* sessions.stop(threadId)
        yield* Deferred.succeed(place, undefined)
        yield* Fiber.join(telling)
        return { threadId, snapshot: yield* crash }
      }).pipe(Effect.provide(runtime()))
      yield* Effect.gen(function* () {
        yield* starts(threadId, 2)
        assert.deepStrictEqual(yield* inputs(threadId), ['delivered', 'queued'])
      }).pipe(Effect.provide(runtime(snapshot)))
    }),
  )
})
