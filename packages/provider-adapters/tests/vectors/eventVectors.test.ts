import { readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

import * as acp from '@agentclientprotocol/sdk'
import { vectors } from '@althar/testing/vectors'
import { assert, describe, it, vi } from 'vitest'

import { takingBackground } from '../../src/connection/background'
import * as events from '../../src/connection/events'
import * as mcpCalls from '../../src/servers/mcpCalls'
import { serverOfCall } from '../../src/servers/serverStatus'
import { commandsAmong } from '../../src/servers/skills'
import { recorded } from '../../src/testing/recorded'
import { CLAUDE_WINDOWS } from '../../src/usage/usage'

/*
 * What an agent's updates become, for the Rust to make the same of them, byte for byte as JSON
 * (apps/runtime/crates/agents/tests/agents/vectors/events.rs). The cases are what these modules' own tests ask of them:
 * each function is heard as those tests, run here too, call it, so a case added there is one here. Beside them stand the
 * failures recorded of the agents, and updates that say more or less than ACP's schema has.
 */

const { asked, heardOf } = vi.hoisted(() => {
  const asked: Array<{ readonly what: string; readonly args: ReadonlyArray<unknown> }> = []
  /** A module whose functions of these names say what they are asked. */
  const heardOf = <M extends object>(actual: M, names: ReadonlyArray<string>): M =>
    Object.fromEntries(
      Object.entries(actual).map(([name, own]) => [
        name,
        !names.includes(name)
          ? own
          : (...args: ReadonlyArray<unknown>) => {
              asked.push({ what: name, args: JSON.parse(JSON.stringify(args)) as ReadonlyArray<unknown> })
              return (own as (...args: ReadonlyArray<unknown>) => unknown)(...args)
            },
      ]),
    ) as M
  return { asked, heardOf }
})

vi.mock('../../src/connection/events', async (actual) =>
  heardOf(await actual(), ['normalize', 'handedOf', 'changeOf', 'normalizeOptions', 'normalizeUsage', 'terminalOf', 'answerOf']),
)
vi.mock('../../src/connection/activity', async (actual) =>
  heardOf(await actual(), ['pageOf', 'pagesIn', 'parentOf', 'subAgentOf', 'webCallOf']),
)
vi.mock('../../src/connection/questions', async (actual) =>
  heardOf(await actual(), ['questionFields', 'questionContent', 'saidOf', 'takesWords', 'answerWords']),
)
vi.mock('../../src/servers/serverStatus', async (actual) => heardOf(await actual(), ['serverOfCall', 'serverStatusOf']))
vi.mock('../../src/servers/mcpCalls', async (actual) =>
  heardOf(await actual(), ['altharToolOf', 'mcpCallOf', 'anyMcpCallOf', 'mcpCallInInput', 'mcpArgumentsOf']),
)
vi.mock('../../src/servers/skills', async (actual) => heardOf(await actual(), ['skillsAmong', 'commandsAmong', 'skillLoadedBy']))

await import('../connection/events.test')
await import('../connection/activity.test')
await import('../connection/questions.test')
await import('../connection/questionWords.test')
await import('../servers/serverStatus.test')

const FILE = new URL('../../../../apps/runtime/crates/agents/tests/vectors/events.json', import.meta.url)
const WINDOWS = fileURLToPath(new URL('../../../../apps/runtime/crates/agents/src/usage/claudeWindows.json', import.meta.url))

const text = (said: string) => ({ type: 'text', text: said })
const air = (fields: Record<string, unknown>) => ({ jetbrains: { air: fields } })
const call = (fields: Record<string, unknown>) => ({ sessionUpdate: 'tool_call', toolCallId: 'c', title: 'A call', ...fields })
const updated = (fields: Record<string, unknown>) => ({ sessionUpdate: 'tool_call_update', toolCallId: 'c', ...fields })
const claude = (fields: Record<string, unknown>) => ({ claudeCode: fields })
const limits = (info: unknown, used: unknown = 5) => ({
  sessionUpdate: 'usage_update',
  used,
  size: 200_000,
  _meta: { '_claude/rateLimit': info },
})

/** What agents send past what the tests above say: a field missing, null, of another kind, or more than ACP has. */
const MORE: ReadonlyArray<Readonly<Record<string, unknown>>> = [
  ...Object.values(recorded.claude).map((one) => one.retrying as unknown as Readonly<Record<string, unknown>>),
  recorded.codex.waiting,
  recorded.codex.local.retrying,
  recorded.codex.serverError.retrying,
  ...['agent_message_chunk', 'agent_thought_chunk', 'user_message_chunk'].flatMap((sessionUpdate) => [
    { sessionUpdate, content: text('é𝒳\u2028\u0007 "said"\n') },
    { sessionUpdate, content: text(''), messageId: null, _meta: null },
    { sessionUpdate, content: text('a'), messageId: 7, _meta: 'none', more: true },
    { sessionUpdate, content: { type: 'resource', resource: { uri: 'file:///a', text: 'words', blob: 'AA' } } },
    { sessionUpdate, content: { type: 'resource', resource: { uri: 'file:///a', blob: 'AA', mimeType: null } } },
    { sessionUpdate, content: { type: 'resource', resource: { uri: 'file:///a' } } },
    { sessionUpdate, content: { type: 'resource_link', uri: 'u', name: 'n', title: null, size: 12, mimeType: 'a/b' } },
    { sessionUpdate, content: { type: 'resource_link', uri: 'u' } },
    { sessionUpdate, content: { type: 'image', data: '', mimeType: 'image/png', uri: '///?#' } },
    { sessionUpdate, content: { type: 'image', data: '', mimeType: 'image/png', uri: 'https://a/b//?c=/d' } },
    { sessionUpdate, content: { type: 'video', data: 'A' } },
    { sessionUpdate, content: 'words' },
    { sessionUpdate },
  ]),
  { sessionUpdate: 'agent_message_chunk', content: text('a'), _meta: { ...air({ phase: 'commentary' }), more: { 2: 'b', 1: 'a' } } },
  call({}),
  { sessionUpdate: 'tool_call', toolCallId: 'c' },
  { sessionUpdate: 'tool_call', title: 'No id' },
  call({ kind: 'unheard of', status: 'paused', content: null, locations: 'none', rawInput: null, rawOutput: false, name: 3 }),
  call({ kind: null, status: null, content: [], locations: [], rawInput: { 10: 1, 9: [1.5, 1e21, 1e-7], b: null }, rawOutput: '' }),
  call({
    kind: 'switch_mode',
    status: 'failed',
    content: [
      { type: 'content', content: text('one') },
      { type: 'content', content: { type: 'audio', data: 'A', mimeType: 'a/b' } },
      { type: 'content', content: { type: 'image', data: 'A' } },
      { type: 'diff', path: '/a', oldText: null, newText: 'é𝒳\u007f\u2028' },
      { type: 'diff', path: '/a', oldText: '', newText: '' },
      { type: 'diff', path: '/a' },
      { type: 'terminal', terminalId: 't' },
      { type: 'other' },
      null,
    ],
    locations: [{ path: '/a', line: 0 }, { path: '/b', line: -1 }, { path: '/c', line: null }, { line: 1 }, { path: '/d', line: 1.5 }],
  }),
  updated({}),
  updated({ kind: null, status: null, title: null, content: null, locations: null, rawInput: null, rawOutput: null, _meta: null }),
  updated({ kind: 'fetch', status: 'done', title: 4, content: {}, locations: 'x', rawInput: 0, rawOutput: '' }),
  updated({ kind: 'fetch', rawInput: { url: 'https://User:x@Example.com:443/a/../b%20c/é?q#f' } }),
  updated({ kind: 'fetch', rawInput: { url: 'ftp://example.com/a', query: `  ${'𝒳'.repeat(120)}\nsecond` } }),
  updated({ kind: 'fetch', rawInput: { url: 'http://example.com:8080/' } }),
  updated({ rawInput: { query: 'x' }, title: ' WebSearch ' }),
  updated({ title: 'skill', rawInput: { id: 'by-id' } }),
  updated({ title: 'skill', rawInput: { name: null, id: 'by-id' } }),
  updated({ title: 'Loaded skill: a: b' }),
  updated({ _meta: air({ skill: { name: 'said' } }) }),
  updated({ _meta: { terminal_output_delta: { data: '' }, terminal_output: { data: 'whole' } } }),
  updated({ _meta: { terminal_output: { data: 'whole' }, terminal_exit: { exit_code: null, signal: 'SIGTERM' } } }),
  updated({ _meta: { terminal_exit: { exit_code: 130 } } }),
  updated({ _meta: { terminal_exit: 1 } }),
  ...[
    'mcp__althar__draft_task',
    'mcp__Linear__get_issue',
    'mcp__a__b__c',
    'mcp____b',
    'mcp__a_b',
    'mcp.server.tool.of',
    'mcp.server.',
    'mcp.althar.plan',
    'althar.draft_task',
    'althar/draft_task',
    'Althar: draft_task',
    'althar draft_task',
    ' mcp__a b__c ',
    'mcp__é__c',
  ].flatMap((title) => [
    call({ title }),
    call({ title, _meta: claude({ toolName: title }) }),
    call({ title: 'Titled', _meta: claude({ toolName: title, mcpServer: { name: 'Named' } }) }),
    call({ title, _meta: claude({ toolName: 'Bash', mcpServer: { name: '' } }) }),
    updated({ title, _meta: claude({ mcpServer: { name: 'althar' } }) }),
  ]),
  call({ rawInput: { server: 'linear', tool: 'get.issue', arguments: { a: 1 } }, kind: 'fetch' }),
  call({ rawInput: { server: 'althar', tool: 'report', arguments: {} } }),
  call({ rawInput: { server: 'linear', tool: 'get issue' } }),
  call({ rawInput: { server: 'linear', tool: 'a', command: 'ls' } }),
  call({ title: 'spawnAgent' }),
  call({ title: 'spawnAgent', rawInput: { model: ' a ', prompt: `${'é'.repeat(300)}` } }),
  call({ title: ' ', _meta: claude({ toolName: 'Task', parentToolUseId: ' p ' }), rawInput: {} }),
  call({ title: 'Titled', _meta: claude({ toolName: 'Agent' }), rawInput: { subagent_type: 'x', model: 'm' } }),
  call({ rawInput: { type: 'webSearch', query: 'fallback', action: { type: 'search', queries: ['a', 3, ' b '] } } }),
  call({ rawInput: { type: 'webSearch', action: { type: 'findInPage', url: 'not an address' } } }),
  { sessionUpdate: 'plan', entries: [{ content: 'a', status: 'pending', priority: 'high' }, { content: 'b' }, 'c'] },
  { sessionUpdate: 'plan', entries: null },
  { sessionUpdate: 'plan' },
  { sessionUpdate: 'plan_update', plan: { type: 'items', id: 'p', entries: [] } },
  { sessionUpdate: 'plan_removed', id: 'p' },
  { sessionUpdate: 'usage_update', used: 0, size: 0 },
  { sessionUpdate: 'usage_update', used: 1, size: 2, cost: { amount: 0.1, currency: 'USD' } },
  { sessionUpdate: 'usage_update', used: 1, size: 2, cost: { amount: 'free' } },
  { sessionUpdate: 'usage_update', used: 'some', size: 2 },
  { sessionUpdate: 'usage_update', used: 1 },
  limits(null),
  limits({ rateLimitType: 'five_hour', utilization: 0.12345, resetsAt: 1_790_000_000 }),
  limits({ rateLimitType: 'five_hour', utilization: 0.0005, resetsAt: 1.5 }, 0),
  limits({ rateLimitType: 'made_up', utilization: 1 }, 0),
  limits({
    rateLimitType: 'seven_day_opus',
    utilization: 0.5,
    unifiedWindows: {
      ...Object.fromEntries(Object.keys(CLAUDE_WINDOWS).map((type, at) => [type, { utilization: at / 3, resetsAt: 1_790_000_000 + at }])),
      five_hour: { utilization: -1, resetsAt: null },
      seven_day: { utilization: 0.62, resetsAt: 'soon' },
      made_up: { utilization: 0.1 },
      constructed: 3,
    },
  }),
  limits({ rateLimitType: 'overage', utilization: 2, unifiedWindows: { seven_day_opus: { utilization: '1' } } }),
  { sessionUpdate: 'current_mode_update', currentModeId: 'plan' },
  { sessionUpdate: 'current_mode_update' },
  {
    sessionUpdate: 'config_option_update',
    configOptions: [
      { id: 'a', name: 'A', type: 'select', currentValue: 'x', category: 'thought_level', options: [{ value: 'x', name: 'X' }] },
      {
        id: 'b',
        name: 'B',
        type: 'select',
        currentValue: 'x',
        category: '_own',
        options: [{ group: 'g', name: 'G', options: [{ value: 'x', name: 'X', description: 'Best' }] }],
      },
      { id: 'c', name: 'C', type: 'boolean', currentValue: true, category: 5 },
      { id: 'd', name: 'D', type: 'slider', currentValue: 1 },
      { id: 'e', name: 'E', type: 'select', currentValue: 'x', options: [] },
      { id: 'f', type: 'select', currentValue: 'x', options: [] },
    ],
  },
  { sessionUpdate: 'config_option_update', configOptions: null },
  ...['info', 'warning', 'error', 'success', 'unheard of'].map((severity) => ({ sessionUpdate: 'notice', severity, title: 'A' })),
  { sessionUpdate: 'notice', severity: 'info', title: '' },
  { sessionUpdate: 'notice', severity: 'info', title: 'A', description: null, _meta: claude({ kind: 'mcpServerStatus', server: 'a' }) },
  ...['connected', 'failed', 'needs-auth', 'pending', 'disabled', 'other'].map((status) => ({
    sessionUpdate: 'notice',
    severity: 'error',
    title: 'A',
    description: 'B',
    _meta: claude({ kind: 'mcpServerStatus', server: 'linear', status }),
  })),
  {
    sessionUpdate: 'available_commands_update',
    availableCommands: [
      { name: '$own', description: ' Does it. ', _meta: air({ skillPath: '/home/.codex/skills/.system/own/SKILL.md' }) },
      { name: '$mine', description: '', _meta: air({ skillPath: '/home/.codex/skills/mine/SKILL.md' }) },
      { name: '/slash', description: 'S', input: { hint: 'what' } },
      { name: 'server:skill', description: 'S', _meta: air({ kind: 'skill' }) },
      { name: ' / ', description: 'S' },
      { name: '$', description: 'S' },
      { name: 'bare' },
      'none',
    ],
  },
  { sessionUpdate: 'available_commands_update', availableCommands: [] },
  { sessionUpdate: 'session_info_update', title: 'A title', updatedAt: '2026-11-03T10:00:00Z' },
  ...['in_progress', 'completed', 'failed', 'cancelled', 'paused'].map((status) => ({
    sessionUpdate: 'compaction_update',
    compactionId: 'k',
    status,
    summary: [text('a'), { type: 'image', data: 'A', mimeType: 'a/b' }, text('b'), null],
    error: 'why',
  })),
  { sessionUpdate: 'compaction_update', compactionId: 'k', status: 'completed', summary: [], error: null },
  { sessionUpdate: 'compaction_update', status: 'completed' },
  { sessionUpdate: 'compaction_summary_chunk', compactionId: 'k', content: text('more') },
  { sessionUpdate: 'compaction_summary_chunk', compactionId: 'k', content: { type: 'image', data: 'A', mimeType: 'a/b' } },
  { sessionUpdate: 'unheard_of', value: { b: 1, a: 2 } },
  { sessionUpdate: 9 },
  {},
]

const BACKGROUND: ReadonlyArray<unknown> = [
  ...['async_task_spawned', 'async_task_progress', 'async_task_state_update', 'async_task_renamed'].flatMap((sessionUpdate) => [
    { sessionUpdate, asyncTaskId: 'b', taskType: 'shell', name: 'bun dev', toolCallId: 'c', outputFilePath: '/o' },
    { sessionUpdate, asyncTaskId: 'b', taskType: 'shell', name: '', description: 'Watches', toolCallId: '' },
    { sessionUpdate, asyncTaskId: 'b', taskType: 'agent', state: 'completed' },
    { sessionUpdate, asyncTaskId: 'b', taskType: 'shell', state: 'paused', outputFilePath: '/o' },
    { sessionUpdate, asyncTaskId: 'b', state: 'failed', outputFilePath: '/o' },
    { sessionUpdate, asyncTaskId: 'b', state: 'stopped' },
    { sessionUpdate, asyncTaskId: 3, taskType: 'shell' },
  ]),
  { sessionUpdate: 'agent_message_chunk', content: text('hi') },
  { sessionUpdate: 'async_task' },
  'async_task_spawned',
]

/** What the SDK reads of what an agent says, message for message: undefined for one it drops. */
const heardFromSdk = async (updates: ReadonlyArray<unknown>): Promise<ReadonlyArray<acp.SessionUpdate | undefined>> => {
  const heard: Array<acp.SessionUpdate | undefined> = updates.map(() => undefined)
  const said = new TransformStream<acp.AnyMessage, acp.AnyMessage>()
  const answers = new TransformStream<acp.AnyMessage, acp.AnyMessage>()
  const quiet = vi.spyOn(console, 'error').mockImplementation(() => undefined)
  const connection = acp
    .client({ name: 'vectors' })
    .onNotification(acp.methods.client.session.update, ({ params }) => void (heard[Number(params.sessionId)] = params.update))
    .connect({ writable: answers.writable, readable: said.readable })
  const writer = said.writable.getWriter()
  for (const [at, update] of updates.entries())
    await writer.write({ jsonrpc: '2.0', method: 'session/update', params: { sessionId: String(at), update } } as acp.AnyMessage)
  // Answered only once every one before it was read.
  await writer.write({ jsonrpc: '2.0', id: 1, method: 'none/such', params: {} } as acp.AnyMessage)
  await answers.readable.getReader().read()
  connection.close()
  quiet.mockRestore()
  return heard
}

const FUNCTIONS: Readonly<Record<string, (...args: ReadonlyArray<never>) => unknown>> = {}

describe('what an agent’s updates become', () => {
  it('is what the vectors say', async () => {
    const { vector, kept } = vectors(FILE)
    const own = asked.splice(0)
    const updates = [...own.filter((one) => one.what === 'normalize').map((one) => one.args[0]), ...MORE]
    const heard = await heardFromSdk(updates)
    for (const [at, update] of updates.entries()) {
      const read = heard[at]
      // One the SDK drops the Rust keeps, with its raw payload, which is beside every one it doesn't know.
      const event = read === undefined ? 'dropped' : events.normalize(read)
      vector(
        `update ${at}`,
        { what: 'update', update },
        typeof event === 'object' && event._tag === 'Other' ? { _tag: event._tag, update: event.update } : event,
      )
    }
    // What the updates above asked of the parts, and what the tests ask of each by itself.
    const parts = [...own.filter((one) => one.what !== 'normalize'), ...asked.splice(0).filter((one) => one.what !== 'normalize')]
    const seen = new Set<string>()
    const modules = [
      events,
      mcpCalls,
      { serverOfCall },
      { commandsAmong },
      await import('../../src/connection/activity'),
      await import('../../src/connection/questions'),
      await import('../../src/servers/serverStatus'),
      await import('../../src/servers/skills'),
    ]
    const functions = Object.assign({}, ...modules) as typeof FUNCTIONS
    for (const part of parts) {
      const key = JSON.stringify(part)
      if (seen.has(key)) continue
      seen.add(key)
      const answer = functions[part.what]?.(...(part.args.map((one) => one ?? undefined) as unknown as ReadonlyArray<never>))
      vector(`${part.what} ${seen.size}`, part, answer ?? null)
    }
    for (const [at, update] of BACKGROUND.entries())
      for (const sessionId of ['s', '', 4]) {
        const told: Array<unknown> = []
        const message = { jsonrpc: '2.0', method: 'session/update', params: { sessionId, update } } as unknown as acp.AnyMessage
        const from = new TransformStream<acp.AnyMessage, acp.AnyMessage>()
        const taken = takingBackground({ writable: new WritableStream(), readable: from.readable }, (session, event) =>
          told.push({ session, event }),
        )
        const writer = from.writable.getWriter()
        void writer.write(message).then(() => writer.close())
        let passed = false
        for await (const _ of taken.readable) passed = true
        vector(`background ${at} of ${JSON.stringify(sessionId)}`, { what: 'background', params: { sessionId, update } }, { passed, told })
      }
    kept()
  })

  it('has Claude’s windows as the Rust reads them', () => {
    const now = `${JSON.stringify(CLAUDE_WINDOWS, null, 2)}\n`
    if (process.env.ALTHAR_WRITE_VECTORS === '1') writeFileSync(WINDOWS, now)
    assert.strictEqual(readFileSync(WINDOWS, 'utf8'), now, 'claudeWindows.json isn’t what the TypeScript has: ALTHAR_WRITE_VECTORS=1')
  })
})
