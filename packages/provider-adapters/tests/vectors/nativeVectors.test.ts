import { vectors } from '@althar/testing/vectors'
import { describe, it } from 'vitest'

import type { NativeMessage, NativeModel, NativeRequest } from '../../src/native/agent'
import { copilotFailure, copilotModels, copilotReply, copilotRequest } from '../../src/native/copilot'

/*
 * What native Copilot makes of a listing of models, how it asks each kind of model, and what it reads in an answer, for
 * the Rust to do the same (apps/runtime/crates/agents/tests/agents/vectors/native.rs).
 */

const FILE = new URL('../../../../apps/runtime/crates/agents/tests/vectors/native.json', import.meta.url)

const LIMITS = { max_context_window_tokens: 200_000, max_output_tokens: 16_000 }
const usable = (id: string, more: Record<string, unknown> = {}, supports: Record<string, unknown> = {}, limits: unknown = LIMITS) => ({
  id,
  name: `The ${id}`,
  capabilities: { supports: { tool_calls: true, ...supports }, limits },
  ...more,
})

const LISTINGS: Record<string, unknown> = {
  'one of each way of asking': {
    data: [
      usable(
        'a',
        { supported_endpoints: ['/chat/completions', '/responses', '/v1/messages'] },
        { adaptive_thinking: true, reasoning_effort: ['low', 7, 'high'] },
      ),
      usable('b', { supported_endpoints: ['/chat/completions', '/responses'] }, { reasoning_effort: ['low', 'high'] }),
      usable('c', { supported_endpoints: ['/chat/completions'] }, { reasoning_effort: 'low', vision: true }),
      usable('d', { supported_endpoints: ['/v1/messages'] }, { reasoning_effort: ['low'] }),
      usable('e', { supported_endpoints: ['/elsewhere'] }),
    ],
  },
  'ways of asking told by the name': {
    data: [
      'gpt-5',
      'gpt-5-mini',
      'gpt-5-mini-high',
      'gpt-4.1',
      'gpt-10',
      'gpt-',
      'my-gpt-6',
      'grok-1',
      'mai-code-1',
      'other',
      'gpt-0005x',
    ].map((id) => usable(id)),
  },
  'those that can’t be used': {
    data: [
      usable('no-tools', {}, { tool_calls: false }),
      usable('tools-in-words', {}, { tool_calls: 'true' }),
      usable('hidden', { model_picker_enabled: false }),
      usable('off', { policy: { state: 'disabled' } }),
      usable('on', { policy: { state: 'enabled' }, model_picker_enabled: null }),
      usable('no-context', {}, {}, { max_output_tokens: 5 }),
      usable('no-output', {}, {}, { max_prompt_tokens: 5 }),
      usable('less-than-none', {}, {}, { max_prompt_tokens: -5, max_output_tokens: 5 }),
      usable('by-its-prompt', {}, {}, { max_context_window_tokens: 0, max_prompt_tokens: 50.5, max_output_tokens: 5e3 }),
      usable('context-in-words', {}, {}, { max_context_window_tokens: '7', max_output_tokens: 5 }),
      usable(''),
      { ...usable('x'), id: 7 },
      { ...usable('nameless'), name: '' },
      { ...usable('named-oddly'), name: 7 },
    ],
  },
  'what they read': {
    data: [
      { vision: { supported_media_types: ['image/png'] } },
      { vision: { supported_media_types: ['text/plain', 7, null] } },
      { vision: { supported_media_types: 'image/png' } },
      { vision: null },
    ].map((limits, at) => usable(`reads-${at}`, {}, {}, { ...LIMITS, ...limits })),
  },
  'what is none': { data: [null, 7, 'text', [], {}, usable('last')] },
  nothing: {},
  'a list alone': [usable('a')],
  null: null,
  'no list': { data: { 0: usable('a') } },
}

const MODEL: NativeModel = { id: 'one', name: 'One', context: 128_000, output: 4096, images: true }
const READ = {
  name: 'read_file',
  description: 'Reads – a “file”.',
  inputSchema: { type: 'object', properties: { z: { type: 'string' }, a: { minimum: 0.5 } }, required: ['z'] },
}
const IMAGE = { type: 'image', data: 'aW1hZ2U=', mimeType: 'image/png' } as const
const call = (id: string, input: Record<string, unknown> = { b: 1, a: { deep: [1.5, null, 'é\u2028"'] } }) => ({
  id,
  name: 'read_file',
  input,
})

const CONVERSATIONS: Record<string, ReadonlyArray<NativeMessage>> = {
  'a question': [
    { role: 'system', content: 'Be brief.' },
    { role: 'user', content: 'Hello 🙂' },
  ],
  nothing: [],
  'two instructions, one in parts': [
    { role: 'system', content: 'One.' },
    { role: 'user', content: 'Hello' },
    { role: 'system', content: [{ type: 'text', text: 'Two' }, IMAGE, { type: 'text', text: 'and three.' }] },
  ],
  'images and words': [
    {
      role: 'user',
      content: [{ type: 'text', text: 'What is it?' }, IMAGE, { type: 'text', text: '' }, { ...IMAGE, mimeType: 'image/jpeg' }],
    },
  ],
  'calls and what came of them': [
    { role: 'user', content: 'Read it.' },
    { role: 'assistant', content: '', tools: [call('1'), call('2', {})] },
    { role: 'tool', toolCallId: '1', content: [{ type: 'text', text: 'It is' }, IMAGE, { type: 'text', text: 'this.' }] },
    { role: 'tool', toolCallId: '2', content: 'words' },
    { role: 'assistant', content: 'Read.', tools: [call('3')] },
    { role: 'tool', toolCallId: '3', content: '' },
    { role: 'user', content: 'Thanks.' },
    { role: 'user', content: 'Again.' },
  ],
  'images last, and an answer to nothing': [
    { role: 'tool', content: [IMAGE] },
    { role: 'tool', toolCallId: '1', content: [IMAGE, { type: 'text', text: '' }] },
  ],
  'nothing said': [
    { role: 'user', content: '' },
    { role: 'assistant', content: '', tools: [] },
    { role: 'user', content: [] },
  ],
  'what each model said in its own form': [
    { role: 'user', content: 'Think.' },
    ...(['one', 'other'] as const).flatMap((model): NativeMessage[] =>
      (['chat', 'responses', 'messages'] as const).map((protocol) => ({
        role: 'assistant',
        content: `${model} by ${protocol}`,
        tools: [call(`${model}-${protocol}`)],
        continuation: { model, protocol, items: [{ type: 'reasoning', encrypted: 'kept', z: 1, a: 2 }, 'odd'] },
      })),
    ),
  ],
}

/** An event as it is streamed. */
const event = (value: unknown) => `data: ${typeof value === 'string' ? value : JSON.stringify(value)}\n\n`
const say = (content: unknown) => event({ choices: [{ delta: { content } }] })
const FINISHED = event({ choices: [{ delta: {}, finish_reason: 'stop' }] })
const DONE = event('[DONE]')
const chatCall = (more: Record<string, unknown>, fn: Record<string, unknown> = {}) =>
  event({ choices: [{ delta: { tool_calls: [{ ...more, function: fn }] } }] })
const completed = (response: unknown, type = 'response.completed') => event({ type, response })
const block = (index: unknown, content_block: unknown) => event({ type: 'content_block_start', index, content_block })
const delta = (index: unknown, value: Record<string, unknown>) => event({ type: 'content_block_delta', index, delta: value })
const STOP = event({ type: 'message_stop' })

interface Said {
  readonly protocol: 'chat' | 'responses' | 'messages'
  readonly body: string
  readonly type?: string
  readonly status?: number
}

const REPLIES: Record<string, Said> = {
  'words, as they come': {
    protocol: 'chat',
    body:
      say('Olá ') +
      say('🙂') +
      say('') +
      say(7) +
      event({ choices: [], usage: { prompt_tokens: 12, completion_tokens: 3 } }) +
      event({ choices: [], usage: { prompt_tokens: 0, completion_tokens: 4 } }) +
      FINISHED +
      DONE,
  },
  'nothing after the end is read': { protocol: 'chat', body: say('a') + FINISHED + DONE + say('b') + event('not json') },
  'an end with no last line': { protocol: 'chat', body: say('a') + FINISHED + 'data: {"cho' },
  'either end of line, comments and names': {
    protocol: 'chat',
    body: `: here\r\n\r\nevent: message\r\nid: 7\r\ndata:{"choices":[{"delta":\r\ndata:   {"content":"split"}}]}\r\n\r\n${FINISHED}\r\n\r\n`,
  },
  'a byte-order mark first, and one within': { protocol: 'chat', body: `\uFEFF${say('a\uFEFFb')}${FINISHED}` },
  'a field’s value after odd spaces': {
    protocol: 'chat',
    body: `data:\u00a0\t ${JSON.stringify({ choices: [{ finish_reason: 'stop' }] })}\n\n`,
  },
  'a line that only looks like one': { protocol: 'chat', body: ` data: nothing\n\ndatas: nothing\n\ndata\n\n${FINISHED}` },
  'what isn’t JSON': { protocol: 'chat', body: event('{oops') },
  'a message rather than what is new of it': {
    protocol: 'chat',
    body: event({ choices: [{ message: { content: 'whole' }, finish_reason: 'length' }] }),
  },
  'a stop for what it says': { protocol: 'chat', body: event({ choices: [{ delta: null, finish_reason: 'content_filter' }] }) },
  'an odd reason to finish': { protocol: 'chat', body: event({ choices: [null, { finish_reason: 0 }, { finish_reason: {} }] }) },
  'no reason to finish': { protocol: 'chat', body: say('a') + event({ choices: [{ finish_reason: '' }] }) },
  'a call in pieces, and another beside it': {
    protocol: 'chat',
    body:
      chatCall({ index: 1, id: 'b' }, { name: 'list_', arguments: '' }) +
      chatCall({ index: 0, id: 'a' }, { name: 'read_file', arguments: '{"path"' }) +
      chatCall({ index: 1 }, { name: 'directory', arguments: '{"path":"."}' }) +
      chatCall({ index: 0 }, { arguments: ':"a.txt","z":1.0,"b":[2e3]}' }) +
      FINISHED,
  },
  'calls with no place': {
    protocol: 'chat',
    body: event({
      choices: [
        {
          delta: {
            tool_calls: [
              { id: 'a', function: { name: 'one' } },
              { id: 'b', function: { name: 'two' } },
            ],
          },
          finish_reason: 'tool_calls',
        },
      ],
    }),
  },
  'a call with what isn’t an object': {
    protocol: 'chat',
    body: chatCall({ index: 0, id: 'a' }, { name: 'one', arguments: '[1]' }) + FINISHED,
  },
  'a call with no id': { protocol: 'chat', body: chatCall({ index: 0 }, { name: 'one' }) + FINISHED },
  'a call with no name': { protocol: 'chat', body: chatCall({ index: 0, id: 'a' }) + FINISHED },
  'two calls of one id': {
    protocol: 'chat',
    body: chatCall({ index: 0, id: 'a' }, { name: 'one' }) + chatCall({ index: 1, id: 'a' }, { name: 'one' }) + FINISHED,
  },
  'an error in the middle': { protocol: 'chat', body: say('a') + event({ error: { message: 'never said' } }) + FINISHED },
  'an error that is none': { protocol: 'chat', body: event({ error: '' }) + event({ error: 0 }) + event({ error: null }) + FINISHED },
  'an error by its kind': { protocol: 'messages', body: event({ type: 'error', error: null }) },
  'a response that failed': { protocol: 'responses', body: event({ type: 'response.failed' }) },
  'an end before the end': { protocol: 'chat', body: say('a') + DONE },
  'nothing at all': { protocol: 'chat', body: '' },
  'no events but a value': { protocol: 'chat', body: 'data: null\n\ndata: 7\n\ndata: []\n\n' },
  'a whole answer, not streamed': {
    protocol: 'chat',
    type: 'application/json',
    body: JSON.stringify({ choices: [{ message: { content: 'whole' }, finish_reason: 'stop' }], usage: { prompt_tokens: 1.5 } }),
  },
  'a whole answer that isn’t JSON': { protocol: 'chat', type: 'text/html', body: '<html>' },
  'a kind of answer said with more': { protocol: 'chat', type: 'text/event-stream; charset=utf-8', body: FINISHED },
  'responses: words and calls': {
    protocol: 'responses',
    body:
      event({ type: 'response.output_text.delta', delta: 'Hel' }) +
      event({ type: 'response.output_text.delta', delta: 'lo' }) +
      event({ type: 'response.other', delta: 'no' }) +
      completed({
        status: 'completed',
        output: [
          { type: 'reasoning', encrypted_content: 'kept' },
          { type: 'message', content: [{ type: 'output_text', text: 'Hello' }] },
          { type: 'function_call', id: 'fc_1', call_id: 'call_1', name: 'read_file', arguments: '{"path":"a"}' },
          { type: 'function_call', id: 'fc_2', call_id: null, name: 'read_file', arguments: null, input: { path: 'b' } },
        ],
        usage: { input_tokens: 9, output_tokens: 8 },
      }),
  },
  'responses: words said only at the end': {
    protocol: 'responses',
    body: completed({
      output: [
        {
          content: [
            { type: 'output_text', text: 'late' },
            { type: 'refusal', text: 'no' },
          ],
        },
        null,
        { content: 'odd' },
      ],
    }),
  },
  'responses: cut short': { protocol: 'responses', body: completed({ status: 'incomplete', output: [] }, 'response.incomplete') },
  'responses: whole': {
    protocol: 'responses',
    type: 'application/json',
    body: JSON.stringify({ object: 'response', status: 'completed', output: [{ content: [{ type: 'output_text', text: 'whole' }] }] }),
  },
  'responses: a call with no arguments': {
    protocol: 'responses',
    body: completed({ output: [{ type: 'function_call', call_id: 'a', name: 'one' }] }),
  },
  'messages: thinking, words and a call': {
    protocol: 'messages',
    body:
      event({ type: 'message_start', message: { usage: { input_tokens: 21 } } }) +
      block(0, { type: 'thinking', thinking: '', signature: '' }) +
      delta(0, { type: 'thinking_delta', thinking: 'Hmm' }) +
      delta(0, { type: 'thinking_delta', thinking: '…' }) +
      delta(0, { type: 'signature_delta', signature: 'signed' }) +
      block(2, { type: 'tool_use', id: 'a', name: 'read_file', input: {} }) +
      block(1, { type: 'text', text: 'I' }) +
      delta(1, { type: 'text_delta', text: '’ll read.' }) +
      delta(2, { type: 'input_json_delta', partial_json: '{"path":' }) +
      delta(2, { type: 'input_json_delta', partial_json: '"é"}' }) +
      delta(2, { type: 'other_delta' }) +
      event({ type: 'message_delta', delta: { stop_reason: 'tool_use' }, usage: { output_tokens: 5 } }) +
      STOP,
  },
  'messages: a call that is given nothing': {
    protocol: 'messages',
    body: block(0, { type: 'tool_use', id: 'a', name: 'one', input: { a: 1 } }) + STOP,
  },
  'messages: a call given nothing in words': {
    protocol: 'messages',
    body:
      block(0, { type: 'tool_use', id: 'a', name: 'one', input: {} }) + delta(0, { type: 'input_json_delta', partial_json: '[]' }) + STOP,
  },
  'messages: more of what never began': { protocol: 'messages', body: delta(3, { type: 'text_delta', text: 'a' }) },
  'messages: a place that is none': {
    protocol: 'messages',
    body: block('x', { type: 'text' }) + delta(-1, { type: 'text_delta', text: 'a' }) + STOP,
  },
  'messages: too long': { protocol: 'messages', body: event({ type: 'message_delta', delta: { stop_reason: 'max_tokens' } }) + STOP },
  'messages: declined': { protocol: 'messages', body: event({ type: 'message_delta', delta: { stop_reason: 'refusal' } }) + STOP },
  'messages: whole': {
    protocol: 'messages',
    type: 'application/json',
    body: JSON.stringify({
      type: 'message',
      content: [
        { type: 'text', text: 'whole' },
        { type: 'tool_use', id: 'a', name: 'one', input: { b: 1, a: 2 } },
      ],
      usage: { input_tokens: 1, output_tokens: 2 },
    }),
  },
}

const REFUSALS: ReadonlyArray<readonly [number, string]> = [
  ...[400, 401, 402, 403, 404, 413, 429, 500, 503, 599].map((status) => [status, ''] as const),
  ...['context_length_exceeded', 'model_token_limit', 'prompt_too_long', 'other', 7].map(
    (code) => [400, JSON.stringify({ error: { code, message: 'never said' } })] as const,
  ),
  [400, '{"error":"context"}'],
  [400, 'null'],
  [401, '{"error":{"code":"context"}}'],
  [300, ''],
]

const failed = (error: unknown) => {
  const { message } = error as Error
  // V8's own words for what isn't JSON say some of it; the Rust's are Althar's.
  if (error instanceof SyntaxError) return { failed: 'GitHub Copilot’s answer couldn’t be read. Try again.' }
  return { failed: message }
}

describe('native Copilot, for the Rust', () => {
  it('asks and reads as the TypeScript does', async () => {
    const { vector, kept } = vectors(FILE)
    for (const [name, listing] of Object.entries(LISTINGS)) vector(`models: ${name}`, { what: 'models', listing }, copilotModels(listing))
    for (const [name, messages] of Object.entries(CONVERSATIONS))
      for (const protocol of ['chat', 'responses', 'messages', undefined] as const)
        for (const [set, more] of Object.entries({
          plainly: { tools: [] },
          'with a tool and an effort': { tools: [READ], effort: 'high' },
          'thinking as long as it likes': { tools: [READ, { ...READ, name: 'other' }], effort: 'low', adaptiveThinking: true as const },
        })) {
          if (protocol === undefined && set !== 'plainly') continue
          const { adaptiveThinking, ...rest } = { adaptiveThinking: undefined, ...more }
          const model = { ...MODEL, ...(protocol === undefined ? {} : { protocol }), ...(adaptiveThinking ? { adaptiveThinking } : {}) }
          const request = { model, messages, ...rest }
          const asked = copilotRequest({
            ...request,
            initiator: 'user',
            sessionId: 'session',
            signal: AbortSignal.timeout(60_000),
            onText: () => undefined,
          } satisfies NativeRequest)
          // The body as it is sent, so its fields' order is held too.
          vector(
            `request: ${name}, ${protocol ?? 'as it may'}, ${set}`,
            { what: 'request', request },
            { ...asked, body: JSON.stringify(asked.body) },
          )
        }
    for (const [name, { protocol, body, type = 'text/event-stream', status = 200 }] of Object.entries(REPLIES)) {
      const said: string[] = []
      const reply = copilotReply(new Response(body, { status, headers: { 'content-type': type } }), {
        model: { ...MODEL, protocol },
        messages: [],
        tools: [],
        initiator: 'user',
        sessionId: 'session',
        signal: AbortSignal.timeout(60_000),
        onText: (text) => said.push(text),
      })
      vector(`reply: ${name}`, { what: 'reply', protocol, type, body }, { said, reply: await reply.catch(failed) })
    }
    for (const [status, body] of REFUSALS) {
      const refused = copilotFailure(new Response(body, { status }))
      vector(`refused: ${status} ${body}`, { what: 'refused', status, body }, await refused.catch(failed))
    }
    kept()
  })
})
