import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { QuestionField } from '@althar/provider-adapters'
import type { ProjectId } from '@althar/domain'
import { answerWords, type FieldAnswer } from '@althar/provider-adapters'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Duration, Effect, Fiber, Tracer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Questions } from '../../../src/policy/permissions/questions'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { Background } from '../../../src/kit/background/background'
import { FollowUps } from '../../../src/store/records/followUps'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import { Instance } from '../../../src/store/instance/instance'
import { addItem, endPage, transcript, transcriptEnd } from '../../../src/store/threads/threads'
import { runtime, task, turns, until } from '../../support/support'

/*
 * A thread as text, for an agent that takes it over or the coordinator that
 * reads it: what was asked of the person and what became of it, what the
 * lead asked to push, and cards whose drafts have gone, which say nothing.
 * Each item is read through its kind's schema, a row kept otherwise as far
 * as it goes.
 */

const field = (id: string, question: string): QuestionField => ({
  id,
  question,
  type: 'choice',
  options: [
    { value: 'sqlite', label: 'SQLite' },
    { value: 'redis', label: 'Redis' },
  ],
  multiple: false,
  required: true,
})

describe('a thread as text', () => {
  it.live('says what was asked of the person, what they answered, what wasn’t, and what still waits', () =>
    Effect.gen(function* () {
      const questions = yield* Questions
      const sessions = yield* Sessions
      const sql = yield* SqlClient.SqlClient
      const { project, task: created } = yield* task()
      const sessionId = yield* sessions.start({ threadId: created.threadId, agentId: 'codex' })
      yield* until(
        turns(created.threadId),
        (rows) => rows.length >= 1 && rows.every((row) => !['pending', 'delivered'].includes(row.state)),
      )
      const context = { projectId: project.projectId as ProjectId, threadId: created.threadId, taskId: created.taskId, sessionId }
      const opened = (n: number) =>
        until(
          sql<{ id: string }>`SELECT id FROM attention_requests WHERE kind = 'question' ORDER BY created_at, rowid`,
          (rows) => rows.length === n,
        )

      // Answered.
      const first = yield* Effect.forkChild(
        questions.ask(context, { message: 'One thing.', fields: [field('database', 'Which database?')] }),
      )
      const [asked] = yield* opened(1)
      yield* questions.answer({
        envelope: yield* Runtime.envelope('attention.answer_question', {}),
        attentionId: asked?.id ?? '',
        answers: { database: { values: ['redis'] } },
      })
      yield* Fiber.join(first)
      // Taken back before the person answered.
      const second = yield* Effect.forkChild(questions.ask(context, { message: 'Another.', fields: [field('cache', 'Which cache?')] }))
      yield* opened(2)
      yield* Fiber.interrupt(second)
      // Still waiting on the person, asked in the agent's own words.
      const third = yield* Effect.forkChild(questions.ask(context, { message: 'Shall I go on?', fields: [field('go', '')] }))
      yield* opened(3)
      // A question from before calls kept what was asked, and drafts that have gone since.
      const place = { projectId: project.projectId as ProjectId, threadId: created.threadId }
      yield* addItem(place, 'question', { attentionId: 'att_gone', message: 'Which region?' })
      yield* addItem(place, 'issue_draft', { draftId: 'idr_gone' } as never)
      yield* addItem(place, 'review_draft', { draftId: 'rdr_gone' } as never)
      yield* addItem(place, 'push_request', { where: 'PR #12' } as never)
      // Rows an older release kept otherwise: what reads as their kind says is said, the rest as absent.
      yield* addItem(place, 'pictures', { pictures: [{ caption: 3 }, 'one', { caption: 'The page' }] } as never)
      yield* addItem(place, 'step_result', { step: 'review', verdict: null, summary: 'Looks fine.' } as never)
      yield* addItem(place, 'notice', { title: 'Paused', description: null, role: 7 } as never)

      const { text } = yield* transcript(created.threadId, 30_000, { agent: 'lead' })
      const lines = text.split('\n')
      assert.includeMembers(lines, [
        '[lead asked the person] Which database?',
        '[person answered] Which database? Redis',
        '[lead asked the person] Which cache?',
        '[not answered]',
        '[lead asked the person] Shall I go on?',
        '[lead asked the person] Which region?',
        '[the lead asked the person to push] 0 commits to PR #12: not pushed yet',
        '[lead showed the person] The page',
        '[review] Looks fine.',
        '[note] Paused',
      ])
      assert.notInclude(text, '[issue draft]')
      assert.notInclude(text, '[review draft]')
      // The one still waiting says nothing more.
      assert.strictEqual(lines[lines.indexOf('[lead asked the person] Shall I go on?') + 1], '[lead asked the person] Which region?')
      yield* Fiber.interrupt(third)
    }).pipe(Effect.provide(runtime())),
  )
})

describe('a task’s course, where there is nothing to do', () => {
  it.live('leaves out nothing of a task with nothing to leave out, and brings back no task that isn’t there', () =>
    Effect.gen(function* () {
      const tasks = yield* Tasks
      const sql = yield* SqlClient.SqlClient
      const { task: created } = yield* task()
      const facts = sql<{ type: string }>`SELECT type FROM record_events WHERE aggregate_id = ${created.taskId} ORDER BY sequence`
      const before = yield* facts
      yield* tasks.leaveOut({ envelope: yield* Runtime.envelope('task.leave_out', { taskId: created.taskId }), taskId: created.taskId })
      assert.deepStrictEqual(yield* facts, before)
      // Nothing is there to bring back: nothing is recorded, and nothing fails.
      const all = sql<{ n: number }>`SELECT count(*) AS n FROM record_events`
      const was = yield* all
      yield* tasks.bringBack('task_gone')
      assert.deepStrictEqual(yield* all, was)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('reads its end from the newest item, as the whole read gives it, filled up with the end of the line before, and no more', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { project, task: created } = yield* task()
      const at = { projectId: project.projectId as ProjectId, threadId: created.threadId }
      yield* sql.withTransaction(
        Effect.forEach(
          Array.from({ length: 700 }, (_, n) => n),
          (n) =>
            n % 7 === 3
              ? addItem(at, 'notice', { source: 'runtime', severity: 'info', title: `Note ${n}.` })
              : n % 7 === 5
                ? addItem(at, 'agent_thought', { text: `Thinking of ${n}.` })
                : addItem(at, 'agent_message', { text: `Step ${n}: ${'watered the basil. '.repeat(n % 40)}` }),
          { discard: true },
        ),
      )
      for (const budget of [2_000, 5_000, 60_000, 10_000_000]) {
        const whole = yield* transcript(created.threadId, budget)
        const end = yield* transcriptEnd(created.threadId, budget)
        assert.isTrue(end.text.endsWith(whole.text))
        assert.isAtMost(end.text.length, budget)
        if (whole.omitted === 0) assert.deepStrictEqual(end, whole)
        else {
          assert.isAbove(end.omitted, 0)
          assert.isAbove(end.text.length, budget - 200)
        }
      }
      // What comes back to be decoded fills the budget, and no more than one item past it.
      const { items, first } = yield* endPage(created.threadId, Number.MAX_SAFE_INTEGER, 5_000, 5_000)
      assert.isFalse(first)
      assert.isBelow(
        items.slice(0, -1).reduce((length, item) => length + (item.content?.length ?? 0), 0),
        5_000,
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('takes only the end of a message longer than the budget, and of a tool call only what is said of it', () =>
    Effect.gen(function* () {
      const { project, task: created } = yield* task()
      const at = { projectId: project.projectId as ProjectId, threadId: created.threadId }
      yield* addItem(at, 'agent_message', { text: `${'watered the basil. '.repeat(50_000)}The mint is next.` })
      const kept = { title: 'Read sill.md', status: 'completed', rawInput: { path: 'x'.repeat(100_000) } }
      yield* addItem(at, 'tool_call', kept as never, { toolCallId: 'call_1' })
      yield* addItem(at, 'agent_message', { text: 'Read the notes.' })
      const { items } = yield* endPage(created.threadId, Number.MAX_SAFE_INTEGER, 5_000, 5_000)
      for (const item of items) assert.isAtMost(item.content?.length ?? 0, 5_100)
      const { text } = yield* transcriptEnd(created.threadId, 5_000)
      assert.isAtMost(text.length, 5_000)
      assert.isTrue(text.endsWith('The mint is next.\n[tool] Read sill.md (completed)\n[agent] Read the notes.'), text.slice(-200))
    }).pipe(Effect.provide(runtime())),
  )

  it.live('keeps the end of a long message that a long reply follows, in the room the reply leaves', () =>
    Effect.gen(function* () {
      const { project, task: created } = yield* task()
      const at = { projectId: project.projectId as ProjectId, threadId: created.threadId }
      yield* addItem(at, 'agent_message', { text: `${'watered the basil. '.repeat(3_500)}The mint is next.` })
      const reply = `Then ${'the thyme, '.repeat(100)}done.`
      yield* addItem(at, 'agent_message', { text: reply })
      const { text } = yield* transcriptEnd(created.threadId, 60_000)
      const [first, ...rest] = text.split('\n')
      assert.isTrue(first?.startsWith('[agent] […] '))
      assert.isTrue(first?.endsWith('The mint is next.'))
      assert.deepStrictEqual(rest, [`[agent] ${reply}`])
      assert.strictEqual(text.length, 60_000)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('reads no more of long answers, questions and fields nothing says than the budget asks for', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { project, task: created } = yield* task()
      const at = { projectId: project.projectId as ProjectId, threadId: created.threadId }
      const asks = (n: number, question: string, words: string) =>
        Effect.gen(function* () {
          const attentionId = `attn_${String(n).padStart(32, '0')}`
          const fields = ['a', 'b'].map((id) => ({
            id,
            header: 'Herb',
            question,
            type: 'text',
            options: [],
            multiple: false,
            required: true,
          }))
          yield* addItem(at, 'question', { attentionId, message: 'Two questions.', fields } as never)
          yield* sql`INSERT INTO attention_requests ${sql.insert({
            id: attentionId,
            projectId: at.projectId,
            kind: 'question',
            payload: JSON.stringify({ answers: { a: { values: [], words }, b: { values: [], words: 'Thyme' } } }),
            state: 'answered',
            createdAt: '2026-01-01T00:00:00.000Z',
            answeredAt: '2026-01-01T00:00:00.000Z',
          })}`
        })
      const size = (item: { readonly content: string | null; readonly answered: string | null }) =>
        (item.content?.length ?? 0) + (item.answered?.length ?? 0)
      const total = Effect.map(endPage(created.threadId, Number.MAX_SAFE_INTEGER, 5_000, 5_000), ({ items }) =>
        items.reduce((length, item) => length + size(item), 0),
      )
      for (let n = 0; n < 20; n += 1) yield* asks(n, 'Which herb?', `${'basil, '.repeat(50_000)}and mint.`)
      // What fits, and the item that crosses it, at most twice the budget with what holds its words.
      assert.isBelow(yield* total, 5_000 * 3)
      const { text } = yield* transcriptEnd(created.threadId, 5_000)
      assert.isAtMost(text.length, 5_000)
      assert.isTrue(text.endsWith('and mint. / Which herb? Thyme'), text.slice(-100))

      yield* asks(20, `Which ${'of these '.repeat(20_000)}?`, 'Basil')
      yield* addItem(at, 'agent_message', { text: 'Read these.', links: 'x'.repeat(200_000) } as never)
      assert.isBelow(yield* total, 5_000 * 3)
      const after = yield* transcriptEnd(created.threadId, 5_000)
      assert.isTrue(after.text.endsWith('\n[note] Too long to repeat here: question.\n[agent] Read these.'), after.text.slice(-200))
    }).pipe(Effect.provide(runtime())),
  )

  it.live('says what the person answered in full where it fits, whatever each answer’s length, and cuts a long pick of options', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { project, task: created } = yield* task()
      const at = { projectId: project.projectId as ProjectId, threadId: created.threadId }
      const field = (id: string, question: string, options: ReadonlyArray<string> = []) => ({
        id,
        header: 'Herb',
        question,
        type: options.length === 0 ? ('text' as const) : ('choice' as const),
        options: options.map((label) => ({ value: label.toLowerCase(), label })),
        multiple: options.length > 0,
        required: true,
      })
      const asks = (n: number, fields: ReadonlyArray<ReturnType<typeof field>>, answers: Record<string, FieldAnswer>, worded = true) =>
        Effect.gen(function* () {
          const attentionId = `attn_${String(n).padStart(32, '0')}`
          yield* addItem(at, 'question', { attentionId, message: 'A question.', fields } as never)
          yield* sql`INSERT INTO attention_requests ${sql.insert({
            id: attentionId,
            projectId: at.projectId,
            kind: 'question',
            payload: JSON.stringify({ fields, answers }),
            state: 'answered',
            createdAt: '2026-01-01T00:00:00.000Z',
            answeredAt: '2026-01-01T00:00:00.000Z',
          })}`
          return worded ? `[person answered] ${answerWords(fields as never, answers).join(' / ')}` : ''
        })
      const mixed = yield* asks(
        0,
        [field('it’s "a"', 'Which herbs?', ['Basil', 'Mint', 'Sage']), field('b', 'Where?', ['Sill']), field('c', 'Why?')],
        { 'it’s "a"': { values: ['mint', 'gone', 'basil'], words: 'and thyme' }, b: { values: ['sill'] } },
      )
      assert.strictEqual(mixed, '[person answered] Which herbs? Mint, Basil, and thyme / Where? Sill / Why? (no answer)')
      assert.isTrue((yield* transcriptEnd(created.threadId, 60_000)).text.endsWith(mixed))
      assert.isTrue((yield* transcript(created.threadId, 60_000)).text.endsWith(mixed))

      // One long and one short: both whole, as together they fit.
      const uneven = yield* asks(1, [field('a', 'What happened?'), field('b', 'Which herb?')], {
        a: { values: [], words: `It rained. ${'The basil drank. '.repeat(2_059)}`.trim() },
        b: { values: [], words: 'Thyme' },
      })
      assert.isAbove(uneven.length, 35_000)
      assert.isTrue((yield* transcriptEnd(created.threadId, 60_000)).text.endsWith(uneven))

      const herbs = Array.from({ length: 35 }, (_, n) => ({ value: `${n}`, label: `Herb ${n} ${'by the sill '.repeat(16)}`.trim() }))
      yield* asks(2, [{ ...field('a', 'Which herbs?', ['Basil', 'Mint']), options: [...herbs, { value: 'mint', label: 'Mint' }] }], {
        a: { values: [...herbs.map(({ value }) => value), 'basil', 'mint'] },
      })
      const { items } = yield* endPage(created.threadId, Number.MAX_SAFE_INTEGER, 5_000, 5_000)
      assert.lengthOf(items, 1)
      assert.strictEqual(items[0]?.answered?.length, 5_000)
      assert.isAtMost(items[0]?.content?.length ?? 0, 5_000 * 2)
      const { text } = yield* transcriptEnd(created.threadId, 5_000)
      assert.strictEqual(text.length, 5_000)
      assert.isTrue(text.startsWith('[person answered] […] '))
      assert.isTrue(text.endsWith(' by the sill, Mint'))

      // Saved with a pick over and over, each told in full would be longer than SQLite makes a text: it is said once.
      const label = `Basil ${'by the sill '.repeat(650)}`.trim()
      yield* asks(
        3,
        [
          {
            ...field('a', 'Which herbs?', ['Basil', 'Mint']),
            options: [
              { value: 'b', label },
              { value: 'm', label: 'Mint' },
            ],
          },
        ],
        {
          a: { values: [...Array.from({ length: 200_000 }, () => 'b'), 'm', 'b'] },
        },
        false,
      )
      const said = `[person answered] Which herbs? ${label}, Mint`
      assert.isTrue((yield* transcriptEnd(created.threadId, 60_000)).text.endsWith(said))
      assert.isTrue((yield* transcript(created.threadId, 60_000)).text.endsWith(said))
    }).pipe(Effect.provide(runtime())),
  )

  it.live('leaves an answer to what waits to tell it, and says it again once nothing does', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      const { project, task: created } = yield* task()
      const at = { projectId: project.projectId as ProjectId, threadId: created.threadId }
      const fields = [field('database', 'Which database?'), { ...field('why', 'Why?'), options: [] }]
      const answers = { database: { values: ['redis'], words: 'or both' }, why: { values: [], words: 'It is quick.\n\nAnd ours.' } }
      const attentionId = `attn_${'1'.repeat(32)}`
      yield* addItem(at, 'question', { attentionId, message: 'Two things.', fields } as never)
      yield* sql`INSERT INTO attention_requests ${sql.insert({
        id: attentionId,
        projectId: at.projectId,
        kind: 'question',
        payload: '{}',
        state: 'answered',
        createdAt: '2026-01-01T00:00:00.000Z',
        answeredAt: '2026-01-01T00:00:00.000Z',
      })}`
      const marked = (marks: Record<string, string>) =>
        sql`UPDATE attention_requests SET payload = ${JSON.stringify({ fields, answers, ...marks })} WHERE id = ${attentionId}`
      const said = Effect.gen(function* () {
        const { text } = yield* transcriptEnd(at.threadId, 60_000, { waiting: false })
        assert.include(text, 'asked the person] Which database? / Why?')
        return text.includes('[person answered] Which database? Redis, or both / Why? It is quick.\n\nAnd ours.')
      })

      yield* marked({ waitsForPlace: '2026-01-01T00:00:00.000Z' })
      assert.isFalse(yield* said, 'kept for a place')
      const owed = yield* sql.withTransaction(
        (yield* FollowUps).owe(at.projectId, { _tag: 'AttentionClosed', threadId: at.threadId, attentionId, outcome: 'answered' }),
      )
      yield* marked({ telling: owed.id })
      assert.isFalse(yield* said, 'on its way')
      yield* (yield* FollowUps).forgo(owed)
      yield* (yield* Background).settled
      assert.isTrue(yield* said, 'its telling over')
      // An earlier release kept the launch that told it, which owes nothing.
      yield* marked({ telling: `rt_${'9'.repeat(32)}` })
      assert.isTrue(yield* said, 'on its way in a launch that ended')
      yield* marked({})
      assert.isTrue(yield* said, 'told')

      const inputId = `input_${'1'.repeat(32)}`
      yield* sql`INSERT INTO user_inputs ${sql.insert({
        id: inputId,
        projectId: at.projectId,
        threadId: at.threadId,
        sequence: 1_000,
        commandId: `cmd_${'1'.repeat(32)}`,
        disposition: 'after_current',
        body: 'Told.',
        authorActorId: instance.systemId,
        state: 'queued',
        acceptedAt: '2026-01-01T00:00:00.000Z',
      })}`
      yield* marked({ toldAs: inputId })
      const states = [
        { state: 'queued', says: false },
        { state: 'delivered', says: true },
        // Its turn failed, and it is tried again.
        { state: 'queued', says: false },
        { state: 'noted', says: false },
        { state: 'withdrawn', says: true },
      ]
      for (const { state, says } of states) {
        yield* sql`UPDATE user_inputs SET state = ${state} WHERE id = ${inputId}`
        assert.strictEqual(yield* said, says, state)
      }
    }).pipe(Effect.provide(runtime())),
  )

  it.live('finds what waits to tell an answer by its key, not among the thread’s messages', () => {
    const read = new Set<string>()
    const tracer = Tracer.make({
      span: (options) => {
        const span = new Tracer.NativeSpan(options)
        const attribute = span.attribute.bind(span)
        span.attribute = (key, value) => {
          if (key === 'db.query.text' && typeof value === 'string' && value.includes('AS asked_state')) read.add(value)
          attribute(key, value)
        }
        return span
      },
    })
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { task: created } = yield* task()
      yield* transcriptEnd(created.threadId, 60_000, { waiting: false }).pipe(Effect.provideService(Tracer.Tracer, tracer))
      const [text] = read
      const plan = yield* sql.unsafe<{ detail: string }>(`EXPLAIN QUERY PLAN ${text ?? assert.fail('Nothing read')}`)
      const messages = plan.map((step) => step.detail).filter((detail) => /^(?:SCAN|SEARCH) u\b/.test(detail))
      assert.lengthOf(messages, 2, 'whose item it is, and what tells an answer')
      for (const detail of messages) assert.match(detail, /^SEARCH u USING .*\(id=\?\)$/)
    }).pipe(Effect.provide(runtime()))
  })

  it.live('says the images and files the person sent, as the whole read does', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      const { project, task: created } = yield* task()
      const at = { projectId: project.projectId as ProjectId, threadId: created.threadId }
      const userInputId = `input_${'1'.repeat(32)}`
      yield* sql`INSERT INTO user_inputs ${sql.insert({
        id: userInputId,
        projectId: at.projectId,
        threadId: at.threadId,
        sequence: 1_000,
        commandId: `cmd_${'1'.repeat(32)}`,
        disposition: 'after_current',
        body: 'Look at these.',
        authorActorId: instance.personId,
        state: 'delivered',
        acceptedAt: '2026-01-01T00:00:00.000Z',
      })}`
      const sent = { text: 'Look at these.', pictures: [{ name: 'sill' }, { name: 'pot' }], files: [{ path: '/plants/basil.md' }] }
      yield* addItem(at, 'user_message', sent, { userInputId })
      const { text } = yield* transcriptEnd(created.threadId, 5_000)
      assert.isTrue(text.endsWith('[person] Look at these. [sent 2 images] [sent a file: /plants/basil.md]'), text)
      assert.strictEqual(text, (yield* transcript(created.threadId, 5_000)).text)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('reads its end without waiting for a write under way, on the store’s readers', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { project, task: created } = yield* task()
      const at = { projectId: project.projectId as ProjectId, threadId: created.threadId }
      yield* addItem(at, 'agent_message', { text: 'Basil likes the sun.' })
      const writing = yield* Deferred.make<void>()
      const written = yield* Deferred.make<void>()
      const write = yield* Effect.forkChild(
        sql.withTransaction(Effect.andThen(Deferred.succeed(writing, undefined), Deferred.await(written))),
      )
      yield* Deferred.await(writing)
      const { text } = yield* transcriptEnd(created.threadId, 5_000).pipe(Effect.timeout(Duration.seconds(5)))
      assert.include(text, 'Basil likes the sun.')
      yield* Deferred.succeed(written, undefined)
      yield* Fiber.join(write)
    }).pipe(Effect.provide(runtime(join(mkdtempSync(join(tmpdir(), 'althar-transcript-')), 'althar.sqlite')))),
  )
})
