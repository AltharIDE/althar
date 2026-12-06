import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { Ids, newId, type ProjectId } from '@althar/domain'
import type { MessageSender } from '@althar/contracts'
import { scenarios } from '@althar/provider-adapters/testing'
import { readClock } from '@althar/testing/effect'
import { assert, describe, it } from '@effect/vitest'
import { Cause, Deferred, Duration, Effect, Fiber, Option, Stream } from 'effect'
import { SqlClient } from 'effect/sql'

import { snapshotColumns } from '../../../src/store/records/linkSnapshots'
import { ActionNotPerformed, ToolRefused } from '../../../src/kit/errors/toolErrors'
import { Live } from '../../../src/store/instance/live'
import { postCard } from '../../../src/store/threads/cards'
import { Coordinator } from '../../../src/coordinator/coordinator'
import {
  Errands,
  errandLines,
  type AskedAction,
  type AskedResult,
  type ErrandStep,
  type FreshAction,
} from '../../../src/connections/errands/errands'
import { handoverRecord } from '../../../src/sessions/briefs/handover'
import { MergeLine } from '../../../src/coordinator/mergeLine'
import { Projects } from '../../../src/workspace/projects/projects'
import { timestamp } from '../../../src/store/records/records'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { addItem } from '../../../src/store/threads/threads'
import { defineTool } from '../../../src/store/tools/toolDefinition'
import { ToolServer, type ToolAccess } from '../../../src/agents/tools/toolServer'
import { callTool, callToolAtOnce, repository, runtime, task, turns, until } from '../../support/support'

/** Defer background sweeps in tests that call the reminder or merge-line sweep directly. */
const slowDays = (database?: string) => {
  const never = Duration.hours(1000)
  return runtime(
    database,
    {},
    {
      busy: { sample: never },
      listenEvery: never,
      mergeLineEvery: never,
      stalls: { every: never },
      automations: { tick: never },
      usage: { every: never },
    },
  )
}

/** Advance the reminder timestamps without replaying scheduled background work. */
const errandTime = <A, E, R>(test: (advance: (duration: Duration.Input) => Effect.Effect<void>) => Effect.Effect<A, E, R>) =>
  Effect.flatMap(readClock, (clock) => clock.run(test(clock.advance)))

/** A live turn in the store, without an agent process; calls use the real HTTP MCP server. */
const setup = (role: 'coordinator' | 'lead' = 'coordinator') =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    let taskId: string | null = null
    let threadId = yield* (yield* Coordinator).thread(project.projectId)
    if (role === 'lead') {
      const task = yield* (yield* Projects).createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'A waiting task',
        draft: true,
      })
      taskId = task.taskId
      threadId = task.threadId
    }
    const sessionId = yield* newId(Ids.providerSession)
    yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: sessionId, projectId: project.projectId, threadId, agentId: 'codex', state: 'active', startedAt: yield* timestamp })}`
    const access: ToolAccess = { role, projectId: project.projectId, threadId, taskId, sessionId }
    const say = (
      sender: MessageSender = { kind: 'window' },
      body = 'Do the test action once its checks pass',
      origin = sender.kind === 'window' || sender.kind === 'paired_device' ? 'person' : 'news',
    ) =>
      Effect.gen(function* () {
        yield* sql`UPDATE turn_deliveries SET state = 'completed', ended_at = ${yield* timestamp} WHERE thread_id = ${threadId} AND state = 'delivered'`
        const accepted = yield* (yield* Sessions).send({
          envelope: yield* Runtime.envelope('thread.send', {}),
          threadId,
          body,
          sender,
          origin: origin === 'news' ? 'news' : 'system',
        })
        const turnId = yield* newId(Ids.turnDelivery)
        yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: turnId, projectId: project.projectId, threadId, providerSessionId: sessionId, controllerGeneration: 1, state: 'delivered', origin, requestedAt: yield* timestamp, deliveredAt: yield* timestamp })}`
        yield* sql`INSERT INTO turn_delivery_inputs ${sql.insert({ projectId: project.projectId, deliveryId: turnId, userInputId: accepted.inputId, position: 1 })}`
        return accepted.inputId
      })
    const errands = yield* Errands
    let fresh: FreshAction = { state: 'ready', head: 'head-a', branch: 'main' }
    let acts = 0
    let reads = 0
    let refusal = false
    let pending = false
    let lost = false
    let reading = Effect.void
    const step: ErrandStep = {
      key: 'first',
      tool: 'test_asked',
      ...(taskId === null ? {} : { taskId }),
      target: 'repo/#1',
      head: 'head-a',
      branch: 'main',
      request: { method: 'test' },
      waits: [{ kind: 'checks', target: 'head-a' }],
    }
    yield* (yield* ToolServer).serve([
      defineTool({
        name: step.tool,
        roles: role,
        description: 'Test only; counts actions and reaches no host.',
        input: { type: 'object' },
        decode: (input) =>
          Effect.succeed(
            input as {
              messageId?: string
              errandId?: string
              step?: string
              target?: string
              request?: Record<string, unknown>
            },
          ),
        action: (args, current) =>
          Effect.sync(() => {
            assert.strictEqual(current.byPerson, current.origin === 'person')
            return {
              ...args,
              target: args.target ?? step.target,
              head: step.head,
              branch: step.branch,
              request: args.request ?? step.request,
              read: Effect.gen(function* () {
                reads++
                yield* reading
                return fresh
              }),
              act: (): Effect.Effect<AskedResult, ToolRefused | ActionNotPerformed> =>
                Effect.suspend((): Effect.Effect<AskedResult, ToolRefused | ActionNotPerformed> => {
                  acts++
                  if (refusal) {
                    refusal = false
                    return Effect.fail(new ActionNotPerformed({ message: 'Not mergeable; no write was made.' }))
                  }
                  return lost
                    ? Effect.fail(new ToolRefused({ message: 'The answer was lost.' }))
                    : Effect.succeed(pending ? { pending: true as const, answer: 'In flight.' } : 'Did it once.')
                }),
            } satisfies AskedAction
          }),
      }),
    ])
    return {
      sql,
      errands,
      access,
      say,
      step,
      set: (next: FreshAction) => {
        fresh = next
      },
      refuseOnce: () => {
        refusal = true
      },
      pending: () => {
        pending = true
      },
      lose: () => {
        lost = true
      },
      holdRead: (wait: Effect.Effect<void>) => {
        reading = wait
      },
      counts: () => ({ acts, reads }),
    }
  })
const failure = <A, E, R>(effect: Effect.Effect<A, E, R>) =>
  Effect.map(Effect.exit(effect), (exit) => {
    assert.isTrue(exit._tag === 'Failure')
    return exit._tag === 'Failure' ? Option.getOrUndefined(Cause.findErrorOption(exit.cause)) : undefined
  })

describe('the person’s word through the tool boundary', () => {
  for (const role of ['coordinator', 'lead'] as const) {
    it.live(`${role}: refuses news and socket messages for asked-for tools and errands`, () =>
      Effect.gen(function* () {
        const s = yield* setup(role)
        for (const sender of [{ kind: 'internal' }, { kind: 'socket' }] as const) {
          const messageId = yield* s.say(sender)
          assert.match(yield* callTool(s.access, 'test_asked', { messageId }), /window or a paired device/)
          assert.instanceOf(yield* failure(s.errands.keep(s.access, messageId, [s.step])), ToolRefused)
        }
        assert.deepStrictEqual(s.counts(), { acts: 0, reads: 0 })
      }).pipe(Effect.provide(runtime())),
    )
    it.live(`${role}: accepts the window and paired devices; concurrent retries act once`, () =>
      Effect.gen(function* () {
        const s = yield* setup(role)
        for (const sender of [{ kind: 'window' }, { kind: 'paired_device', deviceId: 'phone-1' }] as const) {
          const messageId = yield* s.say(sender)
          assert.deepStrictEqual(yield* callToolAtOnce(s.access, 'test_asked', [{ messageId }, { messageId }]), [
            'Did it once.',
            'Did it once.',
          ])
        }
        assert.deepStrictEqual(s.counts(), { acts: 1, reads: 1 })
      }).pipe(Effect.provide(runtime())),
    )
  }
  for (const role of ['coordinator', 'lead'] as const) {
    it.live(`${role}: binds another task by slug or id, stores its id, and executes its own errand`, () =>
      Effect.gen(function* () {
        const s = yield* setup(role)
        const other = yield* (yield* Projects).createTask({
          envelope: yield* Runtime.envelope('task.create', {}),
          projectId: s.access.projectId as ProjectId,
          title: 'Release prep',
          draft: true,
        })
        const [task] = yield* s.sql<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${other.taskId}`
        // A step of another tool waits only on a task's result, which Althar watches: here one recorded already.
        yield* addItem({ projectId: s.access.projectId as ProjectId, threadId: other.threadId }, 'step_result', { step: 'implement' })
        const step = { ...s.step, waits: [{ kind: 'lead_done', target: task!.slug }] }
        const message = yield* s.say()
        const kept = yield* callTool(s.access, 'keep_errand', { message, steps: [{ ...step, taskId: task!.slug }] })
        assert.match(kept, /^errand_/)
        assert.strictEqual(yield* s.errands.keep(s.access, message, [{ ...step, taskId: other.taskId }]), kept)
        const [row] = yield* s.sql<{ taskId: string }>`SELECT task_id FROM errand_steps WHERE errand_id = ${kept}`
        assert.strictEqual(row?.taskId, other.taskId)
        yield* s.say({ kind: 'internal' })
        assert.strictEqual(yield* callTool(s.access, 'test_asked', { errandId: kept, step: s.step.key }), 'Did it once.')
      }).pipe(Effect.provide(runtime())),
    )
  }

  it.live('refuses unknown tasks and unwatchable waits atomically, with the kinds it watches', () =>
    Effect.gen(function* () {
      const s = yield* setup()
      const message = yield* s.say()
      const tag = { key: 'tag', tool: 'push_tag', target: 'meridian/api tag v1.0.0', request: { tag: 'v1.0.0' } }
      for (const kind of ['pull_request_opened', 'merged', 'imaginary']) {
        const answer = yield* callTool(s.access, 'keep_errand', {
          message,
          steps: [
            { ...tag, waits: [{ kind: 'post-merge', target: 'head-a' }] },
            { ...s.step, key: 'later', waits: [{ kind, target: 'release' }] },
          ],
        })
        assert.include(answer, `cannot watch wait kind "${kind}"`)
        assert.include(answer, 'Watched kinds: task_pull_request, task_merged')
        assert.include(answer, 'checks')
        assert.lengthOf(yield* s.sql`SELECT id FROM errands`, 0)
      }
      assert.include(
        yield* callTool(s.access, 'keep_errand', {
          message,
          steps: [{ ...s.step, taskId: 'missing', waits: [{ kind: 'lead_done', target: 'missing' }] }],
        }),
        'This project has no task missing',
      )
      const foreign = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const task = yield* (yield* Projects).createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: foreign.projectId,
        title: 'Elsewhere',
        draft: true,
      })
      assert.include(
        yield* callTool(s.access, 'keep_errand', {
          message,
          steps: [{ ...s.step, taskId: task.taskId, waits: [{ kind: 'lead_done', target: task.taskId }] }],
        }),
        'This project has no task',
      )
      assert.include(
        yield* callTool(s.access, 'keep_errand', {
          message,
          steps: [{ ...s.step, waits: [{ kind: 'checks_passed', target: 'elsewhere' }] }],
        }),
        'This project has no task elsewhere',
      )
      assert.lengthOf(yield* s.sql`SELECT id FROM errands`, 0)
    }).pipe(Effect.provide(runtime())),
  )

  for (const when of ['before', 'after'] as const) {
    it.live(`wakes each slug wait when its result was recorded ${when} the errand was kept`, () =>
      Effect.gen(function* () {
        const s = yield* setup()
        const projectId = s.access.projectId as ProjectId
        const target = yield* (yield* Projects).createTask({
          envelope: yield* Runtime.envelope('task.create', {}),
          projectId,
          title: 'Release prep',
        })
        const [task] = yield* s.sql<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${target.taskId}`
        const slug = task!.slug
        const at = yield* timestamp
        const checks = Effect.gen(function* () {
          const url = 'https://github.test/meridian/api/pull/1'
          const snapshot = { repository: ['meridian', 'api'], state: 'merged', headSha: 'head-a' }
          const linkId = yield* newId(Ids.externalLink)
          yield* s.sql`INSERT INTO external_links ${s.sql.insert({
            id: linkId,
            projectId,
            taskId: target.taskId,
            product: 'github',
            kind: 'change',
            externalId: '1',
            ref: '1',
            key: '1',
            url,
            ...snapshotColumns(snapshot),
            createdAt: at,
            updatedAt: at,
          })}`
          yield* s.sql`INSERT INTO observations ${s.sql.insert({
            id: yield* newId(Ids.observation),
            projectId,
            subjectType: 'external_link',
            subjectId: linkId,
            kind: 'checks',
            payload: JSON.stringify({ sha: 'head-a', outcome: 'passed' }),
            source: 'althar',
            observedAt: at,
          })}`
        })
        const report = (content: object) => addItem({ projectId, threadId: target.threadId }, 'step_result', content)
        const results = {
          review_settled: report({ step: 'review', verdict: 'pass', findings: [] }),
          lead_done: report({ step: 'implement', summary: 'Implemented.' }),
          checks_passed: checks,
        }
        const kinds = ['review_settled', 'lead_done', 'checks_passed'] as const
        const message = yield* s.say()
        const line = yield* MergeLine
        const news = Effect.map(
          s.sql<{ body: string }>`SELECT body FROM user_inputs WHERE thread_id = ${s.access.threadId}
            AND input_origin = 'news' ORDER BY sequence`,
          (rows) => rows.map((row) => row.body).join('\n'),
        )
        const ids = new Map<string, string>()
        if (when === 'before') for (const kind of kinds) yield* results[kind]
        for (const kind of kinds) {
          const id = yield* callTool(s.access, 'keep_errand', {
            message,
            steps: [{ ...s.step, key: kind, target: `repo/${kind}`, waits: [{ kind, target: slug }] }],
          })
          assert.match(id, /^errand_/)
          ids.set(kind, id)
        }
        const action = (kind: string) => callTool(s.access, s.step.tool, { errandId: ids.get(kind), step: kind, target: `repo/${kind}` })
        if (when === 'after') {
          yield* line.tick(projectId)
          assert.strictEqual(yield* news, '')
          assert.include(yield* action('review_settled'), 'This step still waits for its task')
          assert.deepStrictEqual(s.counts(), { acts: 0, reads: 0 })
          for (const kind of kinds) yield* results[kind]
        }
        yield* line.tick(projectId)
        const heard = yield* news
        for (const [kind, id] of ids) assert.include(heard, `Errand ${id}, step ${kind}: its waits are met`)
        yield* line.tick(projectId)
        assert.strictEqual(yield* news, heard)
        yield* s.say({ kind: 'internal' }, heard)
        for (const kind of kinds) assert.strictEqual(yield* action(kind), 'Did it once.')
        assert.lengthOf(yield* s.sql`SELECT id FROM errands WHERE state = 'done'`, 3)
        assert.strictEqual(s.counts().acts, 3)
      }).pipe(Effect.provide(slowDays())),
    )
  }

  it.live('reports terminal task waits that cannot be met and stops reminding about them', () =>
    Effect.gen(function* () {
      const s = yield* setup()
      const projectId = s.access.projectId as ProjectId
      const line = yield* MergeLine
      const message = yield* s.say()
      for (const ended of ['merged', 'settled', 'discarded']) {
        const target = yield* (yield* Projects).createTask({
          envelope: yield* Runtime.envelope('task.create', {}),
          projectId,
          title: `${ended} work`,
        })
        const [task] = yield* s.sql<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${target.taskId}`
        const at = yield* timestamp
        if (ended === 'merged') {
          const url = 'https://github.test/meridian/api/pull/1'
          yield* s.sql`INSERT INTO external_links ${s.sql.insert({
            id: yield* newId(Ids.externalLink),
            projectId,
            taskId: target.taskId,
            product: 'github',
            kind: 'change',
            externalId: '1',
            ref: '1',
            key: '1',
            url,
            ...snapshotColumns({ repository: ['meridian', 'api'], state: 'merged' }),
            createdAt: at,
            updatedAt: at,
          })}`
        } else {
          yield* s.sql`UPDATE tasks SET state = ${ended === 'settled' ? 'done' : 'abandoned'}, settled_at = ${at} WHERE id = ${target.taskId}`
        }
        const id = yield* s.errands.keep(s.access, message, [
          {
            ...s.step,
            waits: [
              { kind: 'lead_done', target: task!.slug },
              { kind: 'review_settled', target: task!.slug },
            ],
          },
        ])
        yield* line.tick(projectId)
        const [row] = yield* s.sql<{ state: string; reason: string }>`SELECT state, reason FROM errands WHERE id = ${id}`
        assert.strictEqual(row?.state, 'paused')
        assert.include(
          row?.reason,
          `Task “${task!.slug}” ${ended === 'merged' ? ended : `was ${ended}`} without a record of a finished lead step`,
        )
      }
      yield* s.sql`UPDATE errands SET news_at = '2000-01-01T00:00:00.000Z'`
      yield* s.errands.remind(projectId)
      const notices = yield* s.sql<{ content: string }>`SELECT content FROM thread_items WHERE thread_id = ${s.access.threadId}
        AND kind = 'notice' AND json_extract(content, '$.title') LIKE 'Errand %hold%'`
      assert.lengthOf(notices, 3)
      assert.isTrue(notices.every(({ content }) => content.includes('without a record of a finished lead step')))
    }).pipe(Effect.provide(slowDays())),
  )

  it.live('an old errand with an unwatched kind is paused on the next sweep, with a way to keep it again', () =>
    Effect.gen(function* () {
      const s = yield* setup()
      const id = yield* s.errands.keep(s.access, yield* s.say(), [s.step])
      // A record from a version that accepted arbitrary wait kinds.
      yield* s.sql`UPDATE errand_steps SET waits = ${JSON.stringify([{ kind: 'merged', target: 'release-prep' }])} WHERE errand_id = ${id}`
      yield* s.errands.remind(s.access.projectId)
      const [row] = yield* s.sql<{ state: string; reason: string }>`SELECT state, reason FROM errands WHERE id = ${id}`
      assert.strictEqual(row?.state, 'paused')
      assert.include(row!.reason, 'cannot watch wait kinds: merged')
      assert.include(row!.reason, 'Watched kinds: task_pull_request, task_merged')
      assert.include(row!.reason, 'Keep this errand again')
      // The person's line says it plainly; the kinds and the coordinator's instruction stay in the reason.
      const [line] = yield* s.sql<{
        content: string
      }>`SELECT content FROM thread_items WHERE thread_id = ${s.access.threadId} AND kind = 'notice' ORDER BY sequence DESC LIMIT 1`
      const title = (JSON.parse(line!.content) as { title: string }).title
      assert.match(title, /^Errand on hold: .* — Althar can’t tell when it’s merged\. Ask for it again to keep it another way\.$/)
      assert.notMatch(title, /_|Watched|wait kinds|fresh word/)
      // Held, its line said why: days later, nothing says it again.
      yield* s.sql`UPDATE errands SET reason = '#958 went back to a draft after the person asked.', news_at = '2000-01-01T00:00:00.000Z', reminded_at = NULL WHERE id = ${id}`
      yield* s.errands.remind(s.access.projectId)
      const [last] = (yield* s.sql<{
        content: string
      }>`SELECT content FROM thread_items WHERE thread_id = ${s.access.threadId} AND kind = 'notice' ORDER BY sequence DESC LIMIT 1`).map(
        (item) => (JSON.parse(item.content) as { title: string }).title,
      )
      assert.strictEqual(last, title)
      assert.include(yield* callTool(s.access, 'test_asked', { errandId: id, step: s.step.key }), 'paused')
      assert.strictEqual(s.counts().acts, 0)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('an errand’s step runs in a news turn; only its bound target and arguments; kept and done lines survive', () =>
    Effect.gen(function* () {
      const s = yield* setup('lead')
      const message = yield* s.say()
      yield* postCard(s.access.projectId as ProjectId, s.access.taskId!)
      const [before] = yield* s.sql<{
        revision: number
      }>`SELECT revision FROM thread_items WHERE kind = 'task' AND json_extract(content, '$.taskId') = ${s.access.taskId}`
      const id = yield* s.errands.keep(s.access, message, [s.step])
      const [after] = yield* s.sql<{
        revision: number
      }>`SELECT revision FROM thread_items WHERE kind = 'task' AND json_extract(content, '$.taskId') = ${s.access.taskId}`
      assert.isAbove(after?.revision ?? 0, before?.revision ?? 0)
      assert.strictEqual(yield* s.errands.keep(s.access, message, [s.step]), id)
      assert.notInclude((yield* errandLines(s.access.projectId)).join(), '[{')
      assert.include((yield* errandLines(s.access.projectId, s.access.taskId!)).join(), 'checks head-a')
      assert.include(
        (yield* handoverRecord({
          projectId: s.access.projectId,
          threadId: s.access.threadId,
          modelOf: () => 'Codex',
          working: () => false,
        })).sections.join(),
        id,
      )
      yield* s.say({ kind: 'internal' })
      const args = { errandId: id, step: s.step.key }
      assert.match(yield* callTool(s.access, 'test_asked', { ...args, target: 'repo/#2' }), /does not match/)
      assert.match(yield* callTool(s.access, 'test_asked', { ...args, request: { method: 'other' } }), /does not match/)
      assert.strictEqual(yield* callTool(s.access, 'test_asked', args), 'Did it once.')
      assert.strictEqual(yield* callTool(s.access, 'test_asked', args), 'Did it once.')
      assert.deepStrictEqual(s.counts(), { acts: 1, reads: 1 })
      assert.deepStrictEqual(yield* errandLines(s.access.projectId), [])
      const items = yield* s.sql<{
        content: string
      }>`SELECT content FROM thread_items WHERE thread_id = ${s.access.threadId} AND kind = 'notice'`
      // Said in words, as the person reads them: no tool name, wait kind or head.
      const kept = items.find((i) => i.content.includes('Kept your errand'))?.content ?? ''
      assert.include(kept, 'Kept your errand: test asked once its checks pass')
      assert.notInclude(JSON.parse(kept).title, 'head-a')
      assert.isTrue(items.some((i) => i.content.includes('Errand done')))
    }).pipe(Effect.provide(runtime())),
  )
  it.live('reads the turn and its errands through their tools, and refuses arguments that do not match', () =>
    Effect.gen(function* () {
      const s = yield* setup()
      const message = yield* s.say()
      // The person's own message from this live turn, and the errands this thread has: none yet, then the one kept.
      assert.include(yield* callTool(s.access, 'read_turn', {}), message)
      assert.strictEqual(yield* callTool(s.access, 'read_errands', {}), '[]')
      // A tool's arguments that don't match its input settle as a refusal, not as the tool running with holes in it.
      assert.match(yield* callTool(s.access, 'keep_errand', { message }), /do not match the tool’s input/)
      assert.match(yield* callTool(s.access, 'pause_errand', { reason: 'Wait.' }), /do not match the tool’s input/)
      const id = yield* s.errands.keep(s.access, message, [s.step])
      assert.include(yield* callTool(s.access, 'read_errands', {}), id)
      // Without a reason, a pause says what an objection means: paused, resumed and called off on fresh word, each names
      // what it did.
      assert.match(yield* callTool(s.access, 'pause_errand', { errand: id }), /^Paused the errand/)
      const fresh = yield* s.say({ kind: 'window' }, 'Go ahead now')
      assert.match(yield* callTool(s.access, 'resume_errand', { errand: id, message: fresh }), /^Resumed the errand/)
      assert.match(yield* callTool(s.access, 'cancel_errand', { errand: id, message: fresh }), /^Called off the errand/)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('a kept errand’s lines read in its own plain words, kept through its tool, from the store, to its end', () =>
    Effect.gen(function* () {
      const s = yield* setup()
      const message = yield* s.say({ kind: 'window' }, 'Once it’s green, do the test action, then again on the second')
      const step = { ...s.step, request: { method: 'test' } }
      // Another tool's step waits on a task's result, which Althar watches: here one recorded already.
      const green = yield* (yield* Projects).createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: s.access.projectId as ProjectId,
        title: 'Green work',
        draft: true,
      })
      const [task] = yield* s.sql<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${green.taskId}`
      yield* addItem({ projectId: s.access.projectId as ProjectId, threadId: green.threadId }, 'step_result', { step: 'implement' })
      const kept = yield* callTool(s.access, 'keep_errand', {
        message,
        steps: [
          { ...step, says: 'Do the test action', waits: [{ kind: 'lead_done', target: task!.slug, says: 'its checks pass' }] },
          {
            ...step,
            key: 'second',
            target: 'repo/#2',
            says: 'Do it again on the second',
            waits: [{ kind: 'lead_done', target: task!.slug }],
          },
        ],
      })
      const id = /errand_\w+/.exec(kept)?.[0] ?? kept
      yield* callTool(s.access, 'pause_errand', { errand: id, reason: 'The person said to wait.' })
      yield* callTool(s.access, 'resume_errand', { errand: id, message: yield* s.say({ kind: 'window' }, 'Go ahead now') })
      // Each step's words come back from the store as each step goes.
      yield* s.say({ kind: 'internal' })
      assert.strictEqual(yield* callTool(s.access, 'test_asked', { errandId: id, step: 'first' }), 'Did it once.')
      assert.strictEqual(yield* callTool(s.access, 'test_asked', { errandId: id, step: 'second', target: 'repo/#2' }), 'Did it once.')
      const notices = (yield* s.sql<{
        content: string
      }>`SELECT content FROM thread_items WHERE thread_id = ${s.access.threadId} AND kind = 'notice' ORDER BY sequence`).map(
        (row) => JSON.parse(row.content) as { title: string; details?: string },
      )
      assert.deepStrictEqual(
        notices.map((notice) => notice.title),
        [
          'Kept your errand: do the test action once its checks pass, then do it again on the second',
          'Errand on hold: do the test action, then do it again on the second — you said to wait. Say go ahead to continue.',
          'Errand resumed: do the test action once its checks pass, then do it again on the second',
          'Did it once. Next: do it again on the second',
          'Did it once. Errand done',
        ],
      )
      assert.strictEqual(
        notices[0]?.details,
        'You said: “Once it’s green, do the test action, then again on the second”\n\n1. Do the test action once its checks pass\n2. Do it again on the second once its lead finishes',
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('refuses malformed task merge and release waits before keeping any step', () =>
    Effect.gen(function* () {
      const s = yield* setup('lead')
      const message = yield* s.say()
      const taskId = s.access.taskId ?? ''
      const merge: ErrandStep = {
        key: 'merge',
        tool: 'merge_pull_request',
        taskId,
        target: `task:${taskId}`,
        request: {},
        waits: [{ kind: 'task_pull_request', target: taskId }],
      }
      for (const [steps, reason] of [
        [[], 'distinct keys'],
        [[merge, merge], 'distinct keys'],
        [[{ ...merge, key: '' }], 'needs a tool, target and what it waits on'],
        [[{ ...merge, tool: '' }], 'needs a tool, target and what it waits on'],
        [[{ ...merge, target: '' }], 'needs a tool, target and what it waits on'],
        [[{ ...merge, waits: [] }], 'needs a tool, target and what it waits on'],
        [[{ ...merge, tool: 'test_asked' }], 'A task PR merge uses tool'],
        [[{ ...merge, taskId: undefined }], 'A task PR merge uses tool'],
        [[{ ...merge, head: 'head-a' }], 'A task PR merge uses tool'],
        [[{ ...merge, branch: 'main' }], 'A task PR merge uses tool'],
        [[{ ...merge, target: 'task:no-such-task' }], 'task target must name the same task'],
        [[{ ...merge, request: { title: 'New title' } }], 'A task PR merge request is'],
        [[{ ...merge, request: { method: 3 } }], 'A task PR merge request is'],
        [[{ ...merge, request: { method: 'fast-forward' } }], 'A task PR merge request is'],
        [[{ ...merge, request: { method: 'squash', now: 'yes' } }], 'A task PR merge request is'],
        [[{ ...merge, waits: [{ kind: 'checks', target: 'head-a' }] }], 'A task PR merge waits on task_pull_request'],
        [[{ ...merge, waits: [{ kind: 'task_pull_request', target: '   ' }] }], 'nonempty target'],
        [[{ ...merge, waits: [{ kind: 'task_pull_request', target: 'missing' }] }], 'wait must name this step’s task'],
        [[{ ...merge, target: 'repo/#1' }], 'task_pull_request watches a merge_pull_request step'],
        [[{ ...s.step, waits: [{ kind: 'task_merged', target: taskId }] }], 'task_merged watches a push_tag step'],
        [[{ ...s.step, tool: 'publish_release', waits: s.step.waits }], 'Use: draft'],
        [[{ ...s.step, waits: [{ kind: 'run', target: 'v1' }] }], 'run watches a release step'],
      ] satisfies ReadonlyArray<readonly [ReadonlyArray<ErrandStep>, string]>) {
        const refused = yield* Effect.flip(s.errands.keep(s.access, message, steps))
        assert.include(refused.message, reason)
      }
      assert.deepStrictEqual(yield* s.sql`SELECT id FROM errands`, [])
      assert.deepStrictEqual(yield* s.sql`SELECT errand_id FROM errand_steps`, [])
      const valid = { ...merge, request: { method: 'squash', now: false } }
      const id = yield* s.errands.keep(s.access, message, [valid])
      assert.strictEqual(yield* s.errands.keep(s.access, message, [valid]), id)
      assert.deepStrictEqual(yield* s.sql`SELECT errand_id FROM errand_steps`, [{ errandId: id }])
    }).pipe(Effect.provide(slowDays())),
  )

  it.live('needs a live turn or a recorded press and leaves closed errands closed', () =>
    Effect.gen(function* () {
      const s = yield* setup('lead')
      const message = yield* s.say()
      const id = yield* s.errands.keep(s.access, message, [s.step])
      const ask = (errandId: string, read: FreshAction) =>
        s.errands.execute(s.step.tool, s.access, {
          errandId,
          step: s.step.key,
          target: s.step.target,
          request: s.step.request,
          ...(s.step.head === undefined ? {} : { head: s.step.head }),
          ...(s.step.branch === undefined ? {} : { branch: s.step.branch }),
          read: Effect.succeed(read),
          act: () => Effect.die('An already finished action must not run again.'),
        })
      const project = s.access.projectId as ProjectId
      const taskId = s.access.taskId ?? ''
      assert.match((yield* errandLines(project, taskId))[0] ?? '', /^Waiting for repo\/#1: checks head-a/)
      assert.include((yield* Effect.flip(s.errands.resume(s.access, id, message))).message, 'Only a paused errand')
      assert.include((yield* Effect.flip(s.errands.pause({ ...s.access, role: 'reviewer' }, id, 'Hold it.'))).message, 'does not belong')
      assert.include((yield* Effect.flip(s.errands.pause(s.access, 'missing', 'Hold it.'))).message, 'does not belong')
      assert.strictEqual(yield* s.errands.pause(s.access, id, 'Hold this for now.'), 'Paused the errand.')
      assert.strictEqual(yield* s.errands.pause(s.access, id, 'Another reason.'), 'This errand is paused.')
      assert.match((yield* errandLines(project, taskId))[0] ?? '', /^Paused for repo\/#1: Hold this for now/)
      assert.strictEqual(yield* s.errands.cancel(s.access, id, message), 'Called off the errand.')
      assert.strictEqual(yield* s.errands.cancel(s.access, id, message), 'This errand is cancelled.')
      yield* s.errands.callOff('missing', 'Nothing to close.')
      yield* s.errands.callOff(id, 'Keep the original reason.')
      const press = yield* s.errands.keepPressed(project, s.access.threadId, 'test-press', 'Do this now.', [s.step])
      yield* s.sql`UPDATE turn_deliveries SET state = 'completed' WHERE thread_id = ${s.access.threadId}`
      const done = { state: 'done', head: 'head-a', branch: 'main' } satisfies FreshAction
      assert.include((yield* Effect.flip(ask(id, done))).message, 'only during a live turn')
      assert.strictEqual(yield* ask(press, done), 'Already done.')
      yield* s.errands.callOff(press, 'Keep the completed step.')
      assert.deepStrictEqual(yield* s.sql`SELECT state, reason FROM errands WHERE id = ${press}`, [{ state: 'done', reason: null }])
      assert.deepStrictEqual(yield* errandLines(project, taskId), [])
    }).pipe(Effect.provide(slowDays())),
  )

  it.live('reads back an uncertain answer before retrying and gives a recurring action a new receipt', () =>
    Effect.gen(function* () {
      const s = yield* setup()
      const messageId = yield* s.say()
      const id = yield* s.errands.keep(s.access, messageId, [s.step])
      let made = 0
      let reads = 0
      let readBacks = 0
      let found: FreshAction = { state: 'waiting', head: 'head-a', branch: 'main', reason: 'The host still has it queued.' }
      const read = Effect.sync(() => {
        reads++
        return { state: 'ready', head: 'head-a', branch: 'main' } satisfies FreshAction
      })
      const readBack = Effect.sync(() => {
        readBacks++
        return found
      })
      const action = {
        target: s.step.target,
        request: s.step.request,
        head: 'head-a',
        branch: 'main',
        read,
        readBack,
        act: () =>
          Effect.sync(() => {
            made++
            return made === 1 ? { pending: true as const, answer: 'Queued.' } : 'Applied.'
          }),
      }
      const run = (binding: { readonly errandId: string; readonly step: string } | { readonly messageId: string; readonly recurs: true }) =>
        s.errands.execute(s.step.tool, s.access, { ...action, ...binding })
      const kept = { errandId: id, step: s.step.key }
      assert.strictEqual(yield* run(kept), 'Queued.')
      assert.include((yield* Effect.flip(run(kept))).message, 'host still has it queued')
      found = { state: 'done', head: 'head-a', branch: 'main' }
      assert.strictEqual(yield* run(kept), 'Already done.')
      assert.deepStrictEqual({ made, reads, readBacks }, { made: 1, reads: 1, readBacks: 2 })
      const later = { messageId, recurs: true as const }
      assert.strictEqual(yield* run(later), 'Applied.')
      assert.deepStrictEqual({ made, reads, readBacks }, { made: 2, reads: 2, readBacks: 2 })
      const receipts = yield* s.sql<{ state: string; response: string }>`
        SELECT state, response FROM mutation_receipts WHERE operation = ${s.step.tool} ORDER BY rowid`
      assert.deepStrictEqual(receipts, [
        { state: 'confirmed', response: JSON.stringify('Already done.') },
        { state: 'confirmed', response: JSON.stringify('Applied.') },
      ])
    }).pipe(Effect.provide(slowDays())),
  )

  it.live('checks fresh objections, heads and task waits before making any outward write', () =>
    Effect.gen(function* () {
      const s = yield* setup('lead')
      const projectId = s.access.projectId as ProjectId
      const messageId = yield* s.say()
      const taskId = s.access.taskId ?? ''
      const waiting = { ...s.step, waits: [{ kind: 'lead_done', target: taskId }] }
      const id = yield* s.errands.keep(s.access, messageId, [waiting])
      const direct = { messageId }
      const kept = { errandId: id, step: s.step.key }
      s.set({ state: 'objection' })
      assert.include(yield* callTool(s.access, s.step.tool, direct), 'A new objection needs the person’s word again.')
      s.set({ state: 'ended' })
      assert.include(yield* callTool(s.access, s.step.tool, direct), 'The target changed or someone else acted on it.')
      s.set({ state: 'ready', branch: 'main', head: 'new-head', pushedBy: 'lead' })
      assert.include(yield* callTool(s.access, s.step.tool, direct), 'The head moved. Read it again')
      s.set({ state: 'unknown', branch: 'main', head: 'head-a' })
      assert.include(yield* callTool(s.access, s.step.tool, direct), 'This step still waits')
      assert.include(yield* callTool(s.access, s.step.tool, kept), 'This step still waits for its task')
      yield* s.sql`UPDATE tasks SET state = 'abandoned', settled_at = ${yield* timestamp} WHERE id = ${taskId}`
      assert.include(yield* callTool(s.access, s.step.tool, kept), 'was discarded without a record of a finished lead step')
      // The reminder leaves a terminal wait for the task watcher to pause with its specific reason.
      yield* s.sql`UPDATE errands SET news_at = '2000-01-01T00:00:00.000Z' WHERE id = ${id}`
      yield* s.errands.remind(projectId)
      assert.deepStrictEqual(yield* s.sql`SELECT reminded_at FROM errands WHERE id = ${id}`, [{ remindedAt: null }])
      assert.deepStrictEqual(yield* s.sql`SELECT id FROM mutation_receipts WHERE operation = ${s.step.tool}`, [])
      assert.deepStrictEqual(s.counts(), { acts: 0, reads: 4 })
    }).pipe(Effect.provide(slowDays())),
  )

  it.live('ignores a stale read of a held errand and leaves a later hold for the next sweep', () =>
    Effect.gen(function* () {
      const s = yield* setup()
      const errand = yield* s.errands.keep(s.access, yield* s.say(), [s.step])
      const row = s.sql<{ state: string; revision: number; reason: string | null }>`
        SELECT state, revision, reason FROM errands WHERE id = ${errand}`
      yield* s.errands.pause(s.access, errand, 'Waiting for the reviewer.')
      const [held] = yield* row
      if (held === undefined) throw new Error('Expected a held errand.')
      yield* s.errands.resume(s.access, errand, yield* s.say({ kind: 'window' }, 'Carry on.'))
      const closing = { revision: held.revision, done: [s.step.key], happened: [], left: undefined }
      yield* s.errands.settle(errand, closing)
      assert.strictEqual((yield* row)[0]?.state, 'open')
      yield* s.errands.pause(s.access, errand, 'Wait for security review.')
      yield* s.errands.settle(errand, closing)
      assert.deepInclude((yield* row)[0], { state: 'paused', reason: 'Wait for security review.' })
      assert.deepStrictEqual(yield* s.sql`SELECT state FROM errand_steps WHERE errand_id = ${errand}`, [{ state: 'waiting' }])
    }).pipe(Effect.provide(slowDays())),
  )

  it.live('a person’s objection pauses even during a fresh read, and only fresh word resumes', () =>
    Effect.gen(function* () {
      const s = yield* setup()
      const id = yield* s.errands.keep(s.access, yield* s.say(), [s.step])
      yield* s.say({ kind: 'internal' })
      const started = yield* Deferred.make<void>()
      const held = yield* Deferred.make<void>()
      s.holdRead(Deferred.succeed(started, undefined).pipe(Effect.andThen(Deferred.await(held))))
      const call = yield* Effect.forkChild(callTool(s.access, 'test_asked', { errandId: id, step: s.step.key }))
      yield* Deferred.await(started)
      const objection = yield* s.say({ kind: 'window' }, 'Wait, do not do that yet')
      yield* callTool(s.access, 'pause_errand', { errand: id, reason: 'The person said to wait.' })
      yield* Deferred.succeed(held, undefined)
      assert.match(yield* Fiber.join(call), /paused/)
      yield* s.say({ kind: 'internal' })
      assert.instanceOf(yield* failure(s.errands.resume(s.access, id, objection)), ToolRefused)
      yield* s.errands.resume(s.access, id, yield* s.say({ kind: 'window' }, 'Go ahead now'))
      const [record] = yield* s.sql<{ words: string; resumeWords: string }>`SELECT words, resume_words FROM errands WHERE id = ${id}`
      assert.strictEqual(record?.words, 'Do the test action once its checks pass')
      assert.strictEqual(record?.resumeWords, 'Go ahead now')
      assert.strictEqual(yield* callTool(s.access, 'test_asked', { errandId: id, step: s.step.key }), 'Did it once.')
      assert.strictEqual(s.counts().acts, 1)
    }).pipe(Effect.provide(runtime())),
  )
  it.live('a review objection pauses; a target branch change or another writer ends it', () =>
    Effect.gen(function* () {
      const s = yield* setup()
      for (const fresh of [
        { state: 'objection', reason: 'Changes requested.' },
        { state: 'ended', reason: 'Someone closed it.' },
        { state: 'ready', branch: 'release', head: 'head-a' },
        { state: 'ready', branch: 'main', head: 'head-b', pushedBy: 'other' },
      ] satisfies FreshAction[]) {
        const id = yield* s.errands.keep(s.access, yield* s.say({ kind: 'window' }, JSON.stringify(fresh)), [s.step])
        s.set(fresh)
        yield* callTool(s.access, 'test_asked', { errandId: id, step: s.step.key })
        assert.strictEqual(
          (yield* s.sql<{ state: string }>`SELECT state FROM errands WHERE id = ${id}`)[0]?.state,
          fresh.state === 'objection' ? 'paused' : 'cancelled',
        )
      }
      assert.strictEqual(s.counts().acts, 0)
    }).pipe(Effect.provide(runtime())),
  )
  it.live('an objection cannot be overridden with the old message in the same turn', () =>
    Effect.gen(function* () {
      const s = yield* setup()
      const message = yield* s.say()
      const id = yield* s.errands.keep(s.access, message, [s.step])
      yield* s.errands.pause(s.access, id, 'Wait for the person.')
      assert.instanceOf(yield* failure(s.errands.resume(s.access, id, message)), ToolRefused)
      assert.match(yield* callTool(s.access, 'test_asked', { messageId: message }), /paused or called off/)
      assert.strictEqual(s.counts().acts, 0)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('a missing branch on a fresh read refuses without cancelling the bound errand', () =>
    Effect.gen(function* () {
      const s = yield* setup()
      const id = yield* s.errands.keep(s.access, yield* s.say(), [s.step])
      s.set({ state: 'ready', head: 'head-a' })
      const args = { errandId: id, step: s.step.key }
      assert.match(yield* callTool(s.access, 'test_asked', args), /fresh read must return that branch/)
      assert.strictEqual((yield* s.sql<{ state: string }>`SELECT state FROM errands WHERE id = ${id}`)[0]?.state, 'open')
      assert.strictEqual(s.counts().acts, 0)
      s.set({ state: 'ready', head: 'head-a', branch: 'main' })
      assert.strictEqual(yield* callTool(s.access, 'test_asked', args), 'Did it once.')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('a definite refusal keeps a failed receipt and can retry after a fresh ready read', () =>
    Effect.gen(function* () {
      const s = yield* setup()
      const id = yield* s.errands.keep(s.access, yield* s.say(), [s.step])
      const args = { errandId: id, step: s.step.key }
      s.refuseOnce()
      assert.match(yield* callTool(s.access, 'test_asked', args), /Not mergeable; no write was made/)
      assert.deepStrictEqual(
        (yield* s.sql<{ state: string }>`SELECT state FROM mutation_receipts WHERE operation = 'test_asked'`).map((r) => r.state),
        ['failed'],
      )
      assert.strictEqual((yield* s.sql<{ state: string }>`SELECT state FROM errands WHERE id = ${id}`)[0]?.state, 'open')
      // The refusal is a short line in the thread, too: what it was, and why it wasn't done.
      const notes = (yield* s.sql<{ content: string }>`SELECT content FROM thread_items WHERE kind = 'notice'`).map(
        (row) => (JSON.parse(row.content) as { title: string }).title,
      )
      assert.isTrue(
        notes.some((title) => /^Couldn’t do this: .* — failed: Not mergeable; no write was made\.$/.test(title)),
        notes.join(' | '),
      )
      assert.strictEqual(yield* callTool(s.access, 'test_asked', args), 'Did it once.')
      assert.deepStrictEqual(s.counts(), { acts: 2, reads: 2 })
    }).pipe(Effect.provide(runtime())),
  )

  it.live('a lost answer stays uncertain until read back and is never acted on twice', () =>
    Effect.gen(function* () {
      const s = yield* setup()
      const id = yield* s.errands.keep(s.access, yield* s.say(), [s.step])
      const args = { errandId: id, step: s.step.key }
      s.lose()
      yield* callTool(s.access, 'test_asked', args)
      assert.strictEqual(
        (yield* s.sql<{ state: string }>`SELECT state FROM mutation_receipts WHERE operation = 'test_asked'`)[0]?.state,
        'uncertain',
      )
      const said = (yield* s.sql<{ content: string }>`SELECT content FROM thread_items WHERE kind = 'notice'`).map(
        (row) => (JSON.parse(row.content) as { title: string }).title,
      )
      assert.isTrue(
        said.some((title) => /^Not sure this went through: .* — The answer was lost\.$/.test(title)),
        said.join(' | '),
      )
      assert.match(yield* callTool(s.access, 'test_asked', args), /will not be acted on twice/)
      s.set({ state: 'done', head: 'head-a', branch: 'main', answer: 'Read back: done.' })
      assert.strictEqual(yield* callTool(s.access, 'test_asked', args), 'Read back: done.')
      assert.deepStrictEqual(s.counts(), { acts: 1, reads: 3 })
      const [row] = yield* s.sql<{
        state: string
        saidAt: string | null
      }>`SELECT state, said_at FROM mutation_receipts WHERE operation = 'test_asked'`
      assert.strictEqual(row?.state, 'confirmed')
      assert.isNotNull(row?.saidAt)
    }).pipe(Effect.provide(runtime())),
  )
  it.live('a confirmed receipt repairs an errand after a crash before reporting', () =>
    Effect.gen(function* () {
      const s = yield* setup()
      const id = yield* s.errands.keep(s.access, yield* s.say(), [s.step])
      const args = { errandId: id, step: s.step.key }
      yield* callTool(s.access, 'test_asked', args)
      yield* s.sql`UPDATE errands SET state = 'open' WHERE id = ${id}`
      yield* s.sql`UPDATE errand_steps SET state = 'waiting' WHERE errand_id = ${id}`
      yield* s.sql`UPDATE mutation_receipts SET said_at = NULL WHERE operation = 'test_asked'`
      assert.strictEqual(yield* callTool(s.access, 'test_asked', args), 'Did it once.')
      assert.strictEqual((yield* s.sql<{ state: string }>`SELECT state FROM errands WHERE id = ${id}`)[0]?.state, 'done')
      assert.strictEqual(s.counts().acts, 1)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('a host’s accepted but unfinished action stays pending until a read shows it done', () =>
    Effect.gen(function* () {
      const s = yield* setup()
      const id = yield* s.errands.keep(s.access, yield* s.say(), [s.step])
      s.pending()
      const args = { errandId: id, step: s.step.key }
      assert.strictEqual(yield* callTool(s.access, 'test_asked', args), 'In flight.')
      assert.strictEqual((yield* s.sql<{ state: string }>`SELECT state FROM errands WHERE id = ${id}`)[0]?.state, 'open')
      assert.strictEqual(
        (yield* s.sql<{ state: string }>`SELECT state FROM mutation_receipts WHERE operation = 'test_asked'`)[0]?.state,
        'uncertain',
      )
      assert.match(yield* callTool(s.access, 'test_asked', args), /will not be acted on twice/)
      s.set({ state: 'done', head: 'head-a', branch: 'main', answer: 'Landed.' })
      assert.strictEqual(yield* callTool(s.access, 'test_asked', args), 'Landed.')
      assert.strictEqual(s.counts().acts, 1)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('two errands and a direct call share an external intent’s receipt', () =>
    Effect.gen(function* () {
      const s = yield* setup()
      const message = yield* s.say()
      s.lose()
      yield* callTool(s.access, 'test_asked', { messageId: message })
      const id = yield* s.errands.keep(s.access, message, [s.step])
      s.set({ state: 'done', head: 'head-a', branch: 'main', answer: 'Read back: done.' })
      assert.strictEqual(yield* callTool(s.access, 'test_asked', { errandId: id, step: s.step.key }), 'Read back: done.')
      const other = yield* s.errands.keep(s.access, yield* s.say({ kind: 'window' }, 'Do that same action'), [s.step])
      assert.strictEqual(yield* callTool(s.access, 'test_asked', { errandId: other, step: s.step.key }), 'Read back: done.')
      assert.strictEqual((yield* s.sql<{ state: string }>`SELECT state FROM errands WHERE id = ${other}`)[0]?.state, 'done')
      assert.strictEqual(s.counts().acts, 1)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('steps run in order, wait for fresh state, and use the lead’s new head', () =>
    Effect.gen(function* () {
      const s = yield* setup()
      const second = { ...s.step, key: 'second', request: { method: 'second' } }
      const id = yield* s.errands.keep(s.access, yield* s.say(), [s.step, second])
      const args = { errandId: id, step: second.key, request: second.request }
      assert.match(yield* callTool(s.access, 'test_asked', args), /earlier step/)
      s.set({ state: 'waiting', head: 'head-a', branch: 'main' })
      assert.match(yield* callTool(s.access, 'test_asked', { errandId: id, step: s.step.key }), /still waits/)
      s.set({ state: 'ready', head: 'head-b', branch: 'main', pushedBy: 'lead' })
      yield* callTool(s.access, 'test_asked', { errandId: id, step: s.step.key })
      assert.strictEqual(yield* callTool(s.access, 'test_asked', args), 'Did it once.')
      const receipts = yield* s.sql<{ request: string }>`SELECT request FROM mutation_receipts WHERE operation = 'test_asked'`
      assert.lengthOf(receipts, 2)
      assert.isTrue(receipts.every((r) => JSON.parse(r.request).head === 'head-b'))
    }).pipe(Effect.provide(runtime())),
  )

  it.live('a new runtime reads a lost answer back from the durable errand, without acting again', () =>
    Effect.gen(function* () {
      const database = join(mkdtempSync(join(tmpdir(), 'althar-word-restart-')), 'profile.sqlite')
      const saved = yield* Effect.gen(function* () {
        const s = yield* setup()
        const id = yield* s.errands.keep(s.access, yield* s.say(), [s.step])
        s.lose()
        yield* callTool(s.access, 'test_asked', { errandId: id, step: s.step.key })
        return { access: s.access, id, step: s.step }
      }).pipe(Effect.provide(runtime(database)))
      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const sessionId = yield* newId(Ids.providerSession)
        const access = { ...saved.access, sessionId }
        yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: sessionId, projectId: access.projectId, threadId: access.threadId, agentId: 'claude-code', state: 'active', startedAt: yield* timestamp })}`
        const turnId = yield* newId(Ids.turnDelivery)
        yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: turnId, projectId: access.projectId, threadId: access.threadId, providerSessionId: sessionId, controllerGeneration: 1, state: 'delivered', origin: 'news', requestedAt: yield* timestamp })}`
        yield* (yield* ToolServer).serve([
          defineTool({
            name: 'test_asked',
            roles: 'coordinator',
            description: 'Read back only.',
            input: { type: 'object' },
            action: () =>
              Effect.succeed({
                errandId: saved.id,
                step: saved.step.key,
                target: saved.step.target,
                head: saved.step.head,
                branch: saved.step.branch,
                request: saved.step.request,
                read: Effect.succeed({ state: 'done' as const, head: 'head-a', branch: 'main', answer: 'Read back after restart.' }),
                act: () => Effect.die('Must not act twice'),
              }),
          }),
        ])
        assert.strictEqual(yield* callTool(access, 'test_asked'), 'Read back after restart.')
        assert.strictEqual((yield* sql<{ state: string }>`SELECT state FROM errands WHERE id = ${saved.id}`)[0]?.state, 'done')
      }).pipe(Effect.provide(runtime(database)))
    }),
  )

  it.live('a quiet errand says so once, three days after its last news, and never again while it stays open', () =>
    errandTime((advance) =>
      Effect.gen(function* () {
        const s = yield* setup()
        const id = yield* s.errands.keep(s.access, yield* s.say(), [s.step])
        yield* advance('71 hours')
        yield* s.errands.news(id)
        yield* advance('2 hours')
        yield* s.errands.remind(s.access.projectId)
        const reminders = s.sql<{
          content: string
        }>`SELECT content FROM thread_items WHERE thread_id = ${s.access.threadId} AND content LIKE '%Errand still waits%'`
        assert.lengthOf(yield* reminders, 0)
        yield* advance('71 hours')
        yield* s.errands.remind(s.access.projectId)
        const [said] = yield* reminders
        assert.match(
          (JSON.parse(said!.content) as { title: string }).title,
          /^Errand still waits: .* — nothing new for three days\. Call it off if it’s no longer wanted\.$/,
        )
        // Not each day after, as 0.10.0's errand said it for a week; nor after more news.
        for (let day = 0; day < 8; day++) {
          yield* advance('25 hours')
          if (day === 3) yield* s.errands.news(id)
          yield* s.errands.remind(s.access.projectId)
        }
        assert.lengthOf(yield* reminders, 1)
      }).pipe(Effect.provide(slowDays())),
    ),
  )

  it.live('a held errand says so once, by its hold’s line, and once more only when it is held again', () =>
    errandTime((advance) =>
      Effect.gen(function* () {
        const s = yield* setup()
        const id = yield* s.errands.keep(s.access, yield* s.say(), [s.step])
        const held = s.sql`SELECT id FROM thread_items WHERE thread_id = ${s.access.threadId} AND content LIKE '%Errand on hold%'`
        const still = s.sql`SELECT id FROM thread_items WHERE thread_id = ${s.access.threadId} AND content LIKE '%Errand still%'`
        yield* s.errands.pause(s.access, id, 'The person said to wait.')
        for (let day = 0; day < 13; day++) {
          yield* advance('25 hours')
          yield* s.errands.remind(s.access.projectId)
        }
        // Its hold said so once: not again each day it stays held, as the errands of 15 Nov did.
        assert.lengthOf(yield* held, 1)
        assert.lengthOf(yield* still, 0)
        yield* s.errands.resume(s.access, id, yield* s.say({ kind: 'window' }, 'Go ahead now'))
        yield* s.errands.pause(s.access, id, 'The person said to wait again.')
        for (let day = 0; day < 3; day++) {
          yield* advance('25 hours')
          yield* s.errands.remind(s.access.projectId)
        }
        assert.lengthOf(yield* held, 2)
        assert.lengthOf(yield* still, 0)
      }).pipe(Effect.provide(slowDays())),
    ),
  )

  it.live('an errand whose required check is missing says so once, an hour on, without a live session', () =>
    errandTime((advance) =>
      Effect.gen(function* () {
        const s = yield* setup()
        yield* s.errands.keep(s.access, yield* s.say(), [s.step])
        const since = yield* timestamp
        yield* s.errands.keep(s.access, yield* s.say({ kind: 'window' }, 'Wait for the missing check'), [
          { ...s.step, waits: [{ kind: 'required-check-missing', target: 'build', since }] },
        ])
        yield* s.sql`UPDATE turn_deliveries SET state = 'completed' WHERE thread_id = ${s.access.threadId}`
        yield* advance('1 hour')
        yield* s.errands.remind(s.access.projectId)
        assert.lengthOf(
          yield* s.sql`SELECT id FROM thread_items WHERE thread_id = ${s.access.threadId} AND content LIKE '%Errand still waits%'`,
          1,
        )
        // Days on, the other errand, quiet all that time, says so once too; neither again.
        for (let day = 0; day < 5; day++) {
          yield* advance('25 hours')
          yield* s.errands.remind(s.access.projectId)
        }
        const lines = yield* s.sql<{
          content: string
        }>`SELECT content FROM thread_items WHERE thread_id = ${s.access.threadId} AND content LIKE '%Errand still waits%'`
        assert.lengthOf(lines, 2)
        assert.isTrue(lines.some((line) => line.content.includes('once its checks pass')))
        assert.isTrue(lines.every((line) => !line.content.includes('[{')))
      }).pipe(Effect.provide(slowDays())),
    ),
  )
})

describe('the word in real Sessions turns', () => {
  for (const input of [
    { name: 'shown internal message', sender: { kind: 'internal' }, origin: 'system', quiet: false, stall: true },
    { name: 'quiet system notice', sender: { kind: 'internal' }, origin: 'system', quiet: true, stall: false },
    { name: 'explicit news wake', sender: { kind: 'internal' }, origin: 'news', quiet: true, stall: false },
  ] as const) {
    it.live(`${input.name} preserves the stall signal without giving the person’s word`, () =>
      Effect.scoped(
        Effect.gen(function* () {
          const { task: created, project } = yield* task()
          const sessions = yield* Sessions
          const sessionId = yield* sessions.start({ threadId: created.threadId, agentId: 'codex' })
          yield* until(turns(created.threadId), (rows) => rows.length > 0 && rows.every((r) => r.state === 'completed'))
          const events = yield* (yield* Live).subscribe
          const started = yield* Deferred.make<boolean>()
          yield* Effect.forkScoped(
            Stream.runForEach(events, (event) =>
              event._tag === 'TurnStarted' && event.threadId === created.threadId
                ? Effect.asVoid(Deferred.succeed(started, event.byPerson === true))
                : Effect.void,
            ),
          )
          const accepted = yield* sessions.send({
            envelope: yield* Runtime.envelope('thread.send', {}),
            threadId: created.threadId,
            body: scenarios.slow,
            sender: input.sender,
            origin: input.origin,
            quiet: input.quiet,
          })
          assert.strictEqual(yield* Deferred.await(started), input.stall)
          const access: ToolAccess = {
            role: 'lead',
            projectId: project.projectId,
            taskId: created.taskId,
            threadId: created.threadId,
            sessionId,
          }
          const word = yield* (yield* Errands).turn(access)
          assert.strictEqual(word.origin, input.origin)
          assert.isFalse(word.byPerson)
          yield* (yield* ToolServer).serve([
            defineTool({
              name: 'test_live_asked',
              roles: 'lead',
              description: 'Test only.',
              input: { type: 'object' },
              action: () =>
                Effect.succeed({
                  messageId: accepted.inputId,
                  target: 'real-session-test',
                  request: {},
                  read: Effect.die('Must refuse before reading'),
                  act: () => Effect.die('Must not act'),
                }),
            }),
          ])
          assert.match(yield* callTool(access, 'test_live_asked'), /window or a paired device/)
        }),
      ).pipe(Effect.provide(runtime())),
    )
  }
})
