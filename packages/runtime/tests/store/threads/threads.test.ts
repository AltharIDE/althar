import { execFileSync } from 'node:child_process'

import type { ProjectId } from '@althar/domain'
import type { SessionEvent } from '@althar/provider-adapters'

import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Exit, Fiber, Layer, Scope, Stream } from 'effect'
import { SqlClient } from 'effect/sql'

import { Agents, WebCrypto } from '../../../src/store/instance/config'
import { UnknownAgent } from '../../../src/kit/errors/errors'
import { currentBranch, defaultBranch, remoteUrls } from '../../../src/kit/git/git'
import { change } from '../../../src/store/records/records'
import { Live } from '../../../src/store/instance/live'
import { Sessions } from '../../../src/sessions/sessions'
import { Ledger } from '@althar/persistence-sqlite'
import { addItem, betweenTurns, keepAltharCall, recorder, transcript } from '../../../src/store/threads/threads'
import { items, repository, runtime, task, turns, until } from '../../support/support'

/** A thread with a session on it, for the recorder to write into. */
const place = Effect.gen(function* () {
  const sessions = yield* Sessions
  const { project, task: created } = yield* task()
  const sessionId = yield* sessions.start({ threadId: created.threadId, agentId: 'codex' })
  // The session's first turn delivers its brief; the tests write after it.
  yield* until(turns(created.threadId), (rows) => rows[0]?.state === 'completed')
  const before = (yield* items(created.threadId)).length
  return { projectId: project.projectId as ProjectId, threadId: created.threadId, sessionId, before }
})

describe('an Althar tool called inside an agent’s code tool', () => {
  it.live('is kept on the bare `execute` item: the tool, what it was given, shortened, and its error', () =>
    Effect.gen(function* () {
      const where = yield* place
      const record = recorder(where)
      yield* record.record({ _tag: 'ToolCall', toolCallId: 'code', title: 'execute', kind: 'execute', status: 'in_progress', rawInput: {} })
      yield* record.record({
        _tag: 'ToolCall',
        toolCallId: 'ran',
        title: 'Run ls',
        kind: 'execute',
        status: 'in_progress',
        rawInput: { command: 'ls' },
      })
      yield* record.flush
      const place3 = { projectId: where.projectId, threadId: where.threadId, sessionId: where.sessionId }
      yield* keepAltharCall(place3, {
        tool: 'propose_plan',
        input: { task: 'add-a-retry', lead: 'codex' },
        error: 'lead must be an object',
      })
      yield* keepAltharCall(place3, { tool: 'propose_plan', input: { task: 'x', lead: { agent: 'codex' }, note: 'y'.repeat(900) } })
      const kept = (yield* items(where.threadId)).filter((item) => item.kind === 'tool_call')
      const code = kept.find((item) => item.content.title === 'execute')
      assert.deepStrictEqual(
        (code?.content.althar as ReadonlyArray<{ tool: string; error?: string }>).map((call) => [call.tool, call.error]),
        [
          ['propose_plan', 'lead must be an object'],
          ['propose_plan', undefined],
        ],
      )
      assert.deepStrictEqual((code?.content.althar as ReadonlyArray<{ input: Record<string, string> }>)[0]?.input, {
        task: 'add-a-retry',
        lead: 'codex',
      })
      assert.isBelow(((code?.content.althar as ReadonlyArray<{ input: Record<string, string> }>)[1]?.input.note ?? '').length, 400)
      // A call that says its command is no code tool's: nothing is kept on it.
      assert.isUndefined(kept.find((item) => item.content.title === 'Run ls')?.content.althar)
      // A call that ended takes nothing more.
      yield* record.record({ _tag: 'ToolCallUpdate', toolCallId: 'code', status: 'completed' })
      yield* record.flush
      yield* keepAltharCall(place3, { tool: 'list_tasks', input: {} })
      const after = (yield* items(where.threadId)).find((item) => item.content.title === 'execute')
      assert.lengthOf(after?.content.althar as ReadonlyArray<unknown>, 2)
    }).pipe(Effect.provide(runtime())),
  )
})

/** How often the item of a tool call was written, as clients hear of it on the change feed. */
const writesOf = (threadId: string, toolCallId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ writes: number }>`
      SELECT count(*) AS writes FROM change_log c JOIN thread_items i ON i.id = c.aggregate_id
      WHERE c.aggregate_type = 'thread_item' AND i.thread_id = ${threadId} AND i.tool_call_id = ${toolCallId}`
    return row?.writes ?? 0
  })

/** A tool call's item, as the store has it. */
const callIn = (threadId: string, toolCallId: string) =>
  Effect.map(items(threadId), (all) => all.find((item) => item.toolCallId === toolCallId)?.content)

describe('a running tool call, as the store keeps it', () => {
  // Held for longer than any test takes: what is held is written only when the test says.
  const HELD = Duration.hours(1)

  it.live('is written as it changes: what it prints writes nothing, where it stands at once, what it says gathered', () =>
    Effect.gen(function* () {
      const where = yield* place
      const record = recorder({ ...where, gather: HELD })
      yield* record.record({ _tag: 'ToolCall', toolCallId: 'build', title: 'Terminal', kind: 'execute', status: 'pending' })
      assert.strictEqual(yield* writesOf(where.threadId, 'build'), 1)
      // What it prints goes to whoever watches as it comes (`outputsSoFar`), not to the store: each update of it alone writes nothing.
      for (let line = 1; line <= 20; line++)
        yield* record.record({ _tag: 'ToolCallUpdate', toolCallId: 'build', terminal: { output: `line ${line}\n` } })
      assert.strictEqual(yield* writesOf(where.threadId, 'build'), 1)
      assert.lengthOf(record.outputsSoFar(), 1)
      // Where it stands shows at once.
      yield* record.record({ _tag: 'ToolCallUpdate', toolCallId: 'build', status: 'in_progress' })
      assert.strictEqual(yield* writesOf(where.threadId, 'build'), 2)
      assert.strictEqual((yield* callIn(where.threadId, 'build'))?.status, 'in_progress')
      // What it says as it runs is gathered: three changes are held, and written as one.
      yield* record.record({ _tag: 'ToolCallUpdate', toolCallId: 'build', title: 'Run the tests' })
      yield* record.record({ _tag: 'ToolCallUpdate', toolCallId: 'build', rawInput: { command: 'bun test' } })
      yield* record.record({ _tag: 'ToolCallUpdate', toolCallId: 'build', locations: [{ path: '/w/a.test.ts' }] })
      assert.strictEqual(yield* writesOf(where.threadId, 'build'), 2)
      yield* record.flush
      assert.strictEqual(yield* writesOf(where.threadId, 'build'), 3)
      const held = yield* callIn(where.threadId, 'build')
      assert.strictEqual(held?.title, 'Run the tests')
      assert.deepStrictEqual(held?.rawInput, { command: 'bun test' })
      assert.deepStrictEqual(held?.locations, [{ path: '/w/a.test.ts' }])
      // Flushed again with nothing new, nothing is written.
      yield* record.flush
      assert.strictEqual(yield* writesOf(where.threadId, 'build'), 3)
      // It ends at once, with what it printed.
      yield* record.record({
        _tag: 'ToolCallUpdate',
        toolCallId: 'build',
        status: 'completed',
        terminal: { exit: { code: 0, signal: null } },
      })
      assert.strictEqual(yield* writesOf(where.threadId, 'build'), 4)
      assert.strictEqual((yield* callIn(where.threadId, 'build'))?.status, 'completed')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('writes what it says a moment later, unasked', () =>
    Effect.gen(function* () {
      const where = yield* place
      const record = recorder(where)
      yield* record.record({ _tag: 'ToolCall', toolCallId: 'read', title: 'Read', kind: 'read', status: 'in_progress' })
      yield* record.record({ _tag: 'ToolCallUpdate', toolCallId: 'read', title: 'Read app.ts' })
      yield* until(callIn(where.threadId, 'read'), (content) => content?.title === 'Read app.ts')
      assert.strictEqual(yield* writesOf(where.threadId, 'read'), 2)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('keeps what another writer kept on it while what its agent said was held', () =>
    Effect.gen(function* () {
      const where = yield* place
      const record = recorder({ ...where, gather: HELD })
      yield* record.record({ _tag: 'ToolCall', toolCallId: 'code', title: 'execute', kind: 'execute', status: 'in_progress', rawInput: {} })
      yield* record.record({ _tag: 'ToolCallUpdate', toolCallId: 'code', title: 'execute: plan the task' })
      yield* keepAltharCall(where, { tool: 'propose_plan', input: { task: 'add-a-retry' } })
      yield* record.flush
      const kept = yield* callIn(where.threadId, 'code')
      assert.strictEqual(kept?.title, 'execute: plan the task')
      assert.deepStrictEqual(
        ((kept?.althar ?? []) as ReadonlyArray<{ tool: string }>).map((call) => call.tool),
        ['propose_plan'],
      )
      // And an event after it reads what the other writer kept, rather than write over it.
      yield* keepAltharCall(where, { tool: 'list_tasks', input: {} })
      yield* record.record({ _tag: 'ToolCallUpdate', toolCallId: 'code', status: 'completed' })
      const after = yield* callIn(where.threadId, 'code')
      assert.strictEqual(after?.status, 'completed')
      assert.lengthOf(after?.althar as ReadonlyArray<unknown>, 2)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('writes what it says at once as it is left running, for what reads its command next', () =>
    Effect.gen(function* () {
      const where = yield* place
      const record = recorder({ ...where, gather: HELD })
      yield* record.record({ _tag: 'ToolCall', toolCallId: 'serve', title: 'Terminal', kind: 'execute', status: 'in_progress' })
      yield* record.record({ _tag: 'ToolCallUpdate', toolCallId: 'serve', rawInput: { command: 'bun dev' } })
      yield* record.record({ _tag: 'BackgroundStarted', id: 'bg1', name: 'dev server', toolCallId: 'serve' })
      assert.deepStrictEqual((yield* callIn(where.threadId, 'serve'))?.rawInput, { command: 'bun dev' })
      // One it never saw, or none at all, writes nothing.
      yield* record.record({ _tag: 'BackgroundStarted', id: 'bg2', name: 'other', toolCallId: 'unknown' })
      yield* record.record({ _tag: 'BackgroundStarted', id: 'bg3', name: 'none' })
      assert.strictEqual(yield* writesOf(where.threadId, 'serve'), 2)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('lets go of what it held of a call gone from the thread, and starts it again as it is heard of again', () =>
    Effect.gen(function* () {
      const where = yield* place
      const record = recorder({ ...where, gather: HELD })
      const sql = yield* SqlClient.SqlClient
      const gone = sql`DELETE FROM thread_items WHERE thread_id = ${where.threadId} AND tool_call_id = 'lint'`
      yield* record.record({ _tag: 'ToolCall', toolCallId: 'lint', title: 'Lint', kind: 'execute', status: 'in_progress' })
      yield* record.record({ _tag: 'ToolCallUpdate', toolCallId: 'lint', title: 'Lint the app' })
      // Gone while what its agent said was held: there is nothing to write it on, and nothing goes wrong.
      yield* gone
      yield* record.flush
      assert.isUndefined(yield* callIn(where.threadId, 'lint'))
      // Heard of again, it is placed again.
      yield* record.record({ _tag: 'ToolCallUpdate', toolCallId: 'lint', title: 'Lint it all' })
      assert.strictEqual((yield* callIn(where.threadId, 'lint'))?.title, 'Lint it all')
      // And gone between its events, it is placed again too.
      yield* gone
      yield* record.record({ _tag: 'ToolCallUpdate', toolCallId: 'lint', status: 'completed' })
      assert.strictEqual((yield* callIn(where.threadId, 'lint'))?.status, 'completed')
    }).pipe(Effect.provide(runtime())),
  )
})

describe('the thread recorder', () => {
  it.live('keeps one item per tool call and per plan, and notes what the agent did on its own', () =>
    Effect.gen(function* () {
      const where = yield* place
      const record = recorder(where)
      const events: ReadonlyArray<SessionEvent> = [
        { _tag: 'ToolCallUpdate', toolCallId: 'early', status: 'in_progress' },
        { _tag: 'ToolCall', toolCallId: 'early', title: 'Run tests', kind: 'execute', status: 'in_progress' },
        {
          _tag: 'ToolCallUpdate',
          toolCallId: 'early',
          locations: [{ path: '/w/tests/a.test.ts', line: 4 }],
          rawInput: { command: 'bun test a' },
        },
        { _tag: 'AgentMessage', text: 'Look' },
        { _tag: 'AgentMessage', text: 'ing' },
        { _tag: 'Plan', entries: [{ content: 'Write it', status: 'pending' }] },
        { _tag: 'Plan', entries: [{ content: 'Write it', status: 'completed' }] },
        { _tag: 'ModeChanged', modeId: 'plan', byAgent: true },
        { _tag: 'ModeChanged', modeId: 'ask', byAgent: false },
        { _tag: 'Resumed', reason: 'Edit app.ts was not allowed.' },
        { _tag: 'Notice', severity: 'warning', title: 'Context is filling up' },
        { _tag: 'AgentFailure', severity: 'warning', classified: { failure: 'transient', message: 'Rate limited' } },
        { _tag: 'ContextUsage', used: 1, size: 2 },
      ]
      for (const event of events) yield* record.record(event)
      yield* record.flush
      const kinds = (yield* items(where.threadId))
        .slice(where.before)
        .map((item) => [item.kind, item.content.title ?? item.content.text ?? item.content.entries])
      assert.deepStrictEqual(kinds, [
        ['tool_call', 'Run tests'],
        ['agent_message', 'Looking'],
        ['plan', [{ content: 'Write it', status: 'completed' }]],
        ['notice', 'The agent moved to its plan mode.'],
        ['notice', 'Context is filling up'],
        ['notice', 'Rate limited'],
      ])
      // What it touched stays with it, for the thread to show.
      const tool = (yield* items(where.threadId)).find((item) => item.kind === 'tool_call')
      assert.deepStrictEqual(tool?.content.locations, [{ path: '/w/tests/a.test.ts', line: 4 }])
      // An input that arrives in an update is kept, as Claude Code sends it.
      assert.deepStrictEqual(tool?.content.rawInput, { command: 'bun test a' })
    }).pipe(Effect.provide(runtime())),
  )

  it.live("keeps a tool call's command and paths, not what it writes or what came back, and says what it left out", () =>
    Effect.gen(function* () {
      const where = yield* place
      const record = recorder({ ...where, folders: ['/w'] })
      yield* record.record({ _tag: 'ToolCall', toolCallId: 'write', title: 'Write .env', kind: 'edit', status: 'pending' })
      yield* record.record({
        _tag: 'ToolCallUpdate',
        toolCallId: 'write',
        rawInput: { file_path: '/w/.env', content: 'API_KEY=sk-canary-123' },
      })
      yield* record.record({
        _tag: 'ToolCallUpdate',
        toolCallId: 'write',
        status: 'completed',
        rawOutput: { written: 'API_KEY=sk-canary-123' },
      })
      const tool = (yield* items(where.threadId)).find((item) => item.kind === 'tool_call')
      assert.deepStrictEqual(tool?.content, {
        title: 'Write .env',
        kind: 'edit',
        status: 'completed',
        rawInput: { file_path: '/w/.env' },
        cut: ['content', 'output'],
        // The file it wrote whole, by its path alone.
        files: [{ path: '/w/.env', how: 'wrote', mediaType: null, bytes: null, title: null }],
      })
      const sql = yield* SqlClient.SqlClient
      const stored = yield* sql<{ content: string }>`SELECT content FROM thread_items WHERE thread_id = ${where.threadId}`
      assert.isFalse(stored.some((row) => row.content.includes('sk-canary')))
    }).pipe(Effect.provide(runtime())),
  )

  it.live('keeps what a failed command printed with its status, before the agent says anything of it', () =>
    Effect.gen(function* () {
      const where = yield* place
      const writer = recorder(where)
      yield* writer.record({
        _tag: 'ToolCall',
        toolCallId: 'test',
        title: 'Isolation test',
        kind: 'execute',
        status: 'in_progress',
        rawInput: { command: 'bun test isolation' },
      })
      yield* writer.record({
        _tag: 'ToolCallUpdate',
        toolCallId: 'test',
        terminal: { output: 'fixture started\nAPI_KEY=sk-canary-12345678\n' },
      })
      yield* writer.record({
        _tag: 'ToolCallUpdate',
        toolCallId: 'test',
        terminal: { output: 'AssertionError: expected account B, received account A\n' },
      })
      // Nothing written while it runs.
      assert.notProperty(
        (yield* items(where.threadId)).find((item) => item.content.title === 'Isolation test')?.content ?? {},
        'diagnostic',
      )
      yield* writer.record({ _tag: 'ToolCallUpdate', toolCallId: 'test', status: 'failed', terminal: { exit: { code: 1, signal: null } } })
      // No message after it, and no flush: what the store has now is what a restart finds.
      const tool = (yield* items(where.threadId)).find((item) => item.content.title === 'Isolation test')
      assert.strictEqual(tool?.content.status, 'failed')
      assert.deepStrictEqual(tool?.content.diagnostic, {
        text: 'fixture started\nAPI_KEY=[REDACTED]\nAssertionError: expected account B, received account A\nexit code: 1',
        truncated: false,
        redacted: true,
      })
      const sql = yield* SqlClient.SqlClient
      const stored = yield* sql<{ content: string }>`SELECT content FROM thread_items WHERE thread_id = ${where.threadId}`
      assert.isFalse(stored.some((row) => row.content.includes('sk-canary')))
      assert.isTrue(
        (yield* transcript(where.threadId, 10_000)).text.endsWith(
          '[tool] Isolation test (failed)\n[it printed] fixture started\nAPI_KEY=[REDACTED]\nAssertionError: expected account B, received account A\nexit code: 1',
        ),
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('keeps what a command printed when it arrives already failed, from what came back', () =>
    Effect.gen(function* () {
      const where = yield* place
      yield* recorder(where).record({
        _tag: 'ToolCall',
        toolCallId: 'once',
        title: 'One-shot isolation',
        kind: 'execute',
        status: 'failed',
        rawInput: { command: 'bun test isolation' },
        rawOutput: { stderr: 'AssertionError: expected account B, received account A', exitCode: 1, fileBody: 'never kept' },
      })
      const tool = (yield* items(where.threadId)).find((item) => item.content.title === 'One-shot isolation')
      assert.deepStrictEqual(tool?.content.diagnostic, {
        text: 'AssertionError: expected account B, received account A\nexit code: 1',
        truncated: false,
        redacted: false,
      })
      // What came back is still left out, and said to be.
      assert.notProperty(tool?.content ?? {}, 'rawOutput')
      assert.include(tool?.content.cut as ReadonlyArray<string>, 'output')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('keeps nothing of what a command printed when it succeeded, or when it read a file', () =>
    Effect.gen(function* () {
      const where = yield* place
      const writer = recorder(where)
      const run = (toolCallId: string, command: string, status: 'completed' | 'failed') =>
        Effect.gen(function* () {
          yield* writer.record({
            _tag: 'ToolCall',
            toolCallId,
            title: command,
            kind: 'execute',
            status: 'in_progress',
            rawInput: { command },
          })
          yield* writer.record({ _tag: 'ToolCallUpdate', toolCallId, terminal: { output: 'SECRET=hunter2\n' } })
          yield* writer.record({
            _tag: 'ToolCallUpdate',
            toolCallId,
            status,
            terminal: { exit: { code: status === 'failed' ? 1 : 0, signal: null } },
          })
        })
      yield* run('ok', 'bun test', 'completed')
      yield* run('read', 'cat .env.local', 'failed')
      const tools = (yield* items(where.threadId)).filter((item) => item.kind === 'tool_call')
      assert.deepStrictEqual(
        tools.map((item) => [item.content.status, item.content.diagnostic]),
        [
          ['completed', undefined],
          ['failed', undefined],
        ],
      )
      assert.isTrue(
        (yield* transcript(where.threadId, 10_000)).text.endsWith('[tool] bun test (completed)\n[tool] cat .env.local (failed)'),
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('writes the thread as text for a new agent, keeping the most recent part that fits', () =>
    Effect.gen(function* () {
      const where = yield* place
      const writer = recorder(where)
      yield* writer.record({ _tag: 'AgentMessage', text: 'first' })
      yield* writer.record({ _tag: 'ToolCall', toolCallId: 'a', title: 'Read README', kind: 'read', status: 'completed' })
      yield* writer.record({ _tag: 'Notice', severity: 'info', title: 'Plain', description: 'with detail' })
      yield* writer.record({ _tag: 'AgentThought', text: 'thinking is left out' })
      yield* writer.flush
      const whole = yield* transcript(where.threadId, 30_000)
      assert.strictEqual(whole.omitted, 0)
      assert.isTrue(whole.text.startsWith('[codex] echo: You are working on a task'))
      assert.isTrue(whole.text.endsWith('\n[codex] first\n[tool] Read README (completed)\n[note] Plain: with detail'))
      const tail = yield* transcript(where.threadId, 30)
      assert.strictEqual(tail.text, '[note] Plain: with detail')
      // What came before is counted in parts: the brief's echo, longer than the budget, is several.
      assert.isAbove(tail.omitted, 3)
      // Steps' results and task cards are written in a line each; a card for a task that's gone, not at all.
      const { projectId } = where
      const [task] = yield* (yield* SqlClient.SqlClient)<{ id: string }>`SELECT task_id AS id FROM threads WHERE id = ${where.threadId}`
      yield* addItem({ projectId, threadId: where.threadId }, 'step_result', { step: 'review', verdict: 'pass', summary: 'Holds.' })
      yield* addItem({ projectId, threadId: where.threadId }, 'task', { taskId: task?.id })
      yield* addItem({ projectId, threadId: where.threadId }, 'task', { taskId: 'tsk_gone' })
      yield* addItem({ projectId, threadId: where.threadId }, 'agent_message', { text: 'from nobody' })
      assert.isTrue(
        (yield* transcript(where.threadId, 10_000)).text.endsWith(
          '\n[review, pass] Holds.\n[task] retry-checkout: Retry checkout\n[agent] from nobody',
        ),
      )
      // A push the lead asked for says how it stands, so the next lead doesn't ask again for what went.
      const push = (count: number, state: string) =>
        addItem({ projectId, threadId: where.threadId }, 'push_request', { where: 'PR #12', count, state } as never)
      yield* push(1, 'pushed')
      yield* push(2, 'replaced')
      yield* push(3, 'closed')
      yield* push(4, 'open')
      assert.isTrue(
        (yield* transcript(where.threadId, 10_000)).text.endsWith(
          [
            '[the lead asked the person to push] 1 commit to PR #12: pushed',
            '[the lead asked the person to push] 2 commits to PR #12: asked again later',
            '[the lead asked the person to push] 3 commits to PR #12: not pushed: the pull request closed',
            '[the lead asked the person to push] 4 commits to PR #12: not pushed yet',
          ].join('\n'),
        ),
      )
    }).pipe(Effect.provide(runtime())),
  )
  it.live('reads further back, only some kinds, at most so many lines, and names the agent as asked', () =>
    Effect.gen(function* () {
      const where = yield* place
      const writer = recorder(where)
      for (const text of ['one', 'two', 'three']) {
        yield* addItem(where, 'notice', { title: `noted ${text}` })
        yield* writer.record({ _tag: 'AgentMessage', text: `said ${text}` })
        yield* writer.record({ _tag: 'ToolCall', toolCallId: text, title: `Read ${text}`, kind: 'read', status: 'completed' })
      }
      yield* writer.flush
      // The latest part, then the part before it, by the number the first read gave.
      const latest = yield* transcript(where.threadId, 60)
      assert.strictEqual(latest.text, '[codex] said three\n[tool] Read three (completed)')
      const earlier = yield* transcript(where.threadId, 60, { before: latest.omitted })
      assert.strictEqual(earlier.text, '[tool] Read two (completed)\n[note] noted three')
      assert.strictEqual(earlier.omitted, latest.omitted - 2)
      // Only some kinds, the last few lines, with the agent named as it is to whoever reads it.
      const said = yield* transcript(where.threadId, 30_000, { kinds: ['notice', 'agent_message'], last: 3, agent: 'you' })
      assert.deepStrictEqual(said, { text: '[you] said two\n[note] noted three\n[you] said three', omitted: 4 })
      // A line longer than the whole budget comes in parts, each read in turn, so all of it can be read back.
      const long = `${'a'.repeat(50)} DECISION ${'b'.repeat(50)}`
      yield* addItem(where, 'notice', { title: long })
      const pages: Array<string> = []
      let before: number | undefined
      while (pages.length < 4) {
        const page = yield* transcript(where.threadId, 40, before === undefined ? {} : { before })
        pages.unshift(page.text)
        before = page.omitted
      }
      assert.isTrue(pages.every((page) => page.length <= 40))
      assert.strictEqual(pages.map((page) => page.replace(/^\[…\] /, '').replace(/ \[…\]$/, '')).join(''), `[note] ${long}`)
    }).pipe(Effect.provide(runtime())),
  )
})

describe('long messages', () => {
  it.live('are written as they grow, not only when they end', () =>
    Effect.gen(function* () {
      const where = yield* place
      const writer = recorder(where)
      yield* writer.record({ _tag: 'AgentMessage', text: 'Start. ' })
      yield* writer.record({ _tag: 'AgentMessage', text: 'x'.repeat(2_500) })
      const [written] = (yield* items(where.threadId)).slice(where.before)
      assert.strictEqual(String(written?.content.text).length, 2_507)
      yield* writer.record({ _tag: 'AgentMessage', text: ' end' })
      yield* writer.flush
      const [done] = (yield* items(where.threadId)).slice(where.before)
      assert.isTrue(String(done?.content.text).endsWith('x end'))
    }).pipe(Effect.provide(runtime())),
  )
})

describe('what an agent says between turns', () => {
  const chunks = (tag: 'AgentMessage' | 'AgentThought', words: ReadonlyArray<string>, messageId?: string): ReadonlyArray<SessionEvent> =>
    words.map((text) => ({ _tag: tag, text, ...(messageId === undefined || tag === 'AgentThought' ? {} : { messageId }) }) as SessionEvent)

  const texts = (threadId: string, before: number) =>
    items(threadId).pipe(Effect.map((all) => all.slice(before).map((item) => [item.kind, item.content.text ?? item.content.title])))

  const tool: SessionEvent = { _tag: 'ToolCall', toolCallId: 'check', title: 'Run the check', kind: 'execute', status: 'in_progress' }

  for (const [tag, kind] of [
    ['AgentMessage', 'agent_message'],
    ['AgentThought', 'agent_thought'],
  ] as const) {
    for (const ids of [false, true]) {
      it.live(`keeps a ${kind} whole around a tool call, ${ids ? 'with' : 'without'} message ids`, () =>
        Effect.gen(function* () {
          const where = yield* place
          const scope = yield* Scope.make()
          const { record } = yield* betweenTurns(recorder(where), scope)
          const run = [
            ...chunks(tag, ['The log', " isn't", ' where I', ' expected.'], ids ? 'm1' : undefined),
            tool,
            ...chunks(tag, ['Coverage ', 'clears ', '90%.'], ids ? 'm2' : undefined),
          ]
          for (const event of run) yield* record(event)
          yield* until(texts(where.threadId, where.before), (rows) => rows.length === 3 && rows[2]?.[1] === 'Coverage clears 90%.')
          assert.deepStrictEqual(yield* texts(where.threadId, where.before), [
            [kind, "The log isn't where I expected."],
            ['tool_call', 'Run the check'],
            [kind, 'Coverage clears 90%.'],
          ])
          yield* Scope.close(scope, Exit.void)
        }).pipe(Effect.provide(runtime())),
      )
    }
  }

  it.live('tells two messages apart by their ids, with nothing between them', () =>
    Effect.gen(function* () {
      const where = yield* place
      const scope = yield* Scope.make()
      const { record } = yield* betweenTurns(recorder(where), scope)
      for (const event of [...chunks('AgentMessage', ['One ', 'two.'], 'a'), ...chunks('AgentMessage', ['Three ', 'four.'], 'b')])
        yield* record(event)
      yield* until(texts(where.threadId, where.before), (rows) => rows.length === 2 && rows[1]?.[1] === 'Three four.')
      assert.deepStrictEqual(yield* texts(where.threadId, where.before), [
        ['agent_message', 'One two.'],
        ['agent_message', 'Three four.'],
      ])
      yield* Scope.close(scope, Exit.void)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('closes a message once the agent goes quiet, and the next one is a new item', () =>
    Effect.gen(function* () {
      const where = yield* place
      const scope = yield* Scope.make()
      const { record } = yield* betweenTurns(recorder(where), scope, '50 millis')
      for (const event of chunks('AgentMessage', ['First ', 'part.'])) yield* record(event)
      yield* Effect.sleep('300 millis')
      for (const event of chunks('AgentMessage', ['Second.'])) yield* record(event)
      yield* until(texts(where.threadId, where.before), (rows) => rows.length === 2)
      assert.deepStrictEqual(yield* texts(where.threadId, where.before), [
        ['agent_message', 'First part.'],
        ['agent_message', 'Second.'],
      ])
      yield* Scope.close(scope, Exit.void)
    }).pipe(Effect.provide(runtime())),
  )
  it.live('keeps what was said when the scope ends before the agent goes quiet', () =>
    Effect.gen(function* () {
      const where = yield* place
      const scope = yield* Scope.make()
      const { record } = yield* betweenTurns(recorder(where), scope)
      for (const event of chunks('AgentMessage', ['Cut ', 'off ', 'soon.'])) yield* record(event)
      yield* Scope.close(scope, Exit.void)
      assert.deepStrictEqual(yield* texts(where.threadId, where.before), [['agent_message', 'Cut off soon.']])
    }).pipe(Effect.provide(runtime())),
  )

  /** A ledger that takes its time to notify, so a write is under way, inside its transaction, while the test acts. */
  const slowLedger = Effect.gen(function* () {
    const real = yield* Ledger
    return Ledger.of({ ...real, notify: (change) => Effect.andThen(Effect.sleep('300 millis'), real.notify(change)) })
  })

  it.live('keeps what was said when the scope ends while the quiet close is writing it', () =>
    Effect.gen(function* () {
      const where = yield* place
      const slow = yield* slowLedger
      const scope = yield* Scope.make()
      const { record } = yield* betweenTurns(recorder(where), scope, '50 millis')
      const [last, ...before] = chunks('AgentMessage', ['Cut ', 'off ', 'mid-write.']).toReversed()
      for (const event of before.toReversed()) yield* record(event)
      // The timer is forked with the slow ledger, so what it writes at the end of the quiet is still under way when the scope ends.
      if (last !== undefined) yield* Effect.provideService(record(last), Ledger, slow)
      yield* Effect.sleep('150 millis')
      yield* Scope.close(scope, Exit.void)
      assert.deepStrictEqual(yield* texts(where.threadId, where.before), [['agent_message', 'Cut off mid-write.']])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('writes a message again when a write of it was cut short', () =>
    Effect.gen(function* () {
      const where = yield* place
      const slow = yield* slowLedger
      const items = recorder(where)
      for (const event of chunks('AgentMessage', ['Whole ', 'text.'])) yield* items.record(event)
      const writing = yield* Effect.forkChild(Effect.provideService(items.flush, Ledger, slow))
      yield* Effect.sleep('100 millis')
      yield* Fiber.interrupt(writing)
      yield* items.flush
      assert.deepStrictEqual(yield* texts(where.threadId, where.before), [['agent_message', 'Whole text.']])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('closes a message when the stream is handed on, so what comes next is a new item', () =>
    Effect.gen(function* () {
      const where = yield* place
      const scope = yield* Scope.make()
      const { record, close } = yield* betweenTurns(recorder(where), scope)
      for (const event of chunks('AgentMessage', ['Before ', 'the turn.'])) yield* record(event)
      yield* close
      for (const event of chunks('AgentMessage', ['After ', 'it.'])) yield* record(event)
      yield* Scope.close(scope, Exit.void)
      assert.deepStrictEqual(yield* texts(where.threadId, where.before), [
        ['agent_message', 'Before the turn.'],
        ['agent_message', 'After it.'],
      ])
    }).pipe(Effect.provide(runtime())),
  )
})

describe('the runtime helpers', () => {
  it.effect('reads what git knows about a repository', () =>
    Effect.gen(function* () {
      const path = repository()
      execFileSync('git', ['remote', 'add', 'origin', 'https://example.test/meridian.git'], { cwd: path })
      assert.deepStrictEqual(yield* remoteUrls(path), ['https://example.test/meridian.git'])
      assert.strictEqual(yield* defaultBranch(path), 'main')
      execFileSync('git', ['update-ref', 'refs/remotes/origin/trunk', 'HEAD'], { cwd: path })
      execFileSync('git', ['symbolic-ref', 'refs/remotes/origin/HEAD', 'refs/remotes/origin/trunk'], { cwd: path })
      assert.strictEqual(yield* defaultBranch(path), 'trunk')
      const detached = repository()
      execFileSync('git', ['checkout', '-q', '--detach'], { cwd: detached })
      assert.isUndefined(yield* currentBranch(detached))
      assert.strictEqual(yield* defaultBranch(detached), 'main')
    }),
  )

  it.live('fails to change a row that does not exist', () =>
    Effect.gen(function* () {
      const exit = yield* Effect.exit(change('tasks', 'task_missing', { title: 'x' }))
      assert.isTrue(Exit.isFailure(exit))
    }).pipe(Effect.provide(runtime())),
  )

  it.live('changes a row and moves its revision on together, or only its revision', () =>
    Effect.gen(function* () {
      const { task: created } = yield* task()
      const sql = yield* SqlClient.SqlClient
      const revisionOf = Effect.map(
        sql<{ revision: number; title: string }>`SELECT revision, title FROM tasks WHERE id = ${created.taskId}`,
        ([row]) => row,
      )
      const before = yield* revisionOf
      assert.strictEqual(yield* change('tasks', created.taskId, { title: 'Renamed' }), (before?.revision ?? 0) + 1)
      assert.deepStrictEqual(yield* revisionOf, { revision: (before?.revision ?? 0) + 1, title: 'Renamed' })
      assert.strictEqual(yield* change('tasks', created.taskId, {}), (before?.revision ?? 0) + 2)
    }).pipe(Effect.provide(runtime())),
  )

  it.effect('finds the registry agents, each run as a process', () =>
    Effect.gen(function* () {
      const agents = yield* Agents
      const codex = yield* agents.get('codex')
      assert.strictEqual(codex.definition.name, 'Codex')
      assert.strictEqual(codex.transport('/tmp')._tag, 'Process')
      assert.instanceOf(yield* Effect.flip(agents.get('gemini')), UnknownAgent)
    }).pipe(Effect.provide(Layer.sync(Agents, () => Agents.fromRegistry()))),
  )

  it.live('lets a client subscribe before anything happens, and miss nothing', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const live = yield* Live
        const events = yield* live.subscribe
        yield* live.publish({ _tag: 'TurnStarted', threadId: 't', turnId: 'u' })
        const [first] = yield* Stream.runCollect(Stream.take(events, 1))
        assert.deepStrictEqual(first, { _tag: 'TurnStarted', threadId: 't', turnId: 'u' })
      }),
    ).pipe(Effect.provide(Live.layer)),
  )

  it.effect('draws random bytes from the platform crypto', () =>
    Effect.gen(function* () {
      const { SecureRandom } = yield* Effect.promise(() => import('effect/crypto'))
      const random = yield* SecureRandom.SecureRandom
      const bytes = yield* random.randomBytes(32)
      assert.strictEqual(bytes.length, 32)
    }).pipe(Effect.provide(WebCrypto)),
  )
})
