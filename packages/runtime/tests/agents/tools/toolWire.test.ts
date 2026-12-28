import { describe, expect, it } from '@effect/vitest'
import { vectors } from '@althar/testing/vectors'
import { Effect } from 'effect'

import { catalogOf } from '../../support/toolEntries'
import { exchange, sessionOf, testServer } from '../../support/toolTestServer'

/*
 * What the tool server answers over HTTP, byte for byte but for the date, kept for the Rust to answer the same
 * (apps/runtime/crates/tools): every agent's client reads it its own way, so what it is held to is the answer, not one
 * client's reading. The tools in it are made up (tests/support/toolTestServer.ts).
 */

const FOLDER = '../../../../../apps/runtime/crates/tools/tests/vectors/'

/** A request as it is kept: who sends it, by the token it carries, and what. */
interface Asked {
  readonly as?: 'lead' | 'coordinator' | 'lost' | 'ended' | 'nobody' | null
  readonly method?: string
  readonly path?: string
  /** Headers besides the token's, in place of the usual ones of the same name; null leaves one out. */
  readonly headers?: Readonly<Record<string, string | null>>
  /** The body: JSON, or a text as it is, or so many letters in a call's input. */
  readonly body?: unknown
  readonly text?: string
  readonly letters?: number
}

const USUAL = { host: '127.0.0.1', 'content-type': 'application/json', accept: 'application/json, text/event-stream' }

/** The request's own bytes. */
const bytesOf = (asked: Asked, authorization: string | null) => {
  const body =
    asked.letters !== undefined
      ? JSON.stringify(call('count_letters', { text: 'x'.repeat(asked.letters) }))
      : (asked.text ?? (asked.body === undefined ? '' : JSON.stringify(asked.body)))
  const headers = { ...USUAL, ...(authorization === null ? {} : { authorization }), ...asked.headers }
  const lines = Object.entries(headers).flatMap(([name, value]) => (value === null ? [] : [`${name}: ${value}`]))
  const length = body === '' ? [] : [`content-length: ${Buffer.byteLength(body)}`]
  return `${asked.method ?? 'POST'} ${asked.path ?? '/mcp'} HTTP/1.1\r\n${[...lines, ...length].join('\r\n')}\r\n\r\n${body}`
}

const ask = (method: string, params?: unknown, id: unknown = 1) => ({
  jsonrpc: '2.0',
  id,
  method,
  ...(params === undefined ? {} : { params }),
})
const call = (name: string, input?: unknown, id: unknown = 1) =>
  ask('tools/call', { name, ...(input === undefined ? {} : { arguments: input }) }, id)
const hello = (protocolVersion: unknown) =>
  ask('initialize', { protocolVersion, capabilities: {}, clientInfo: { name: 'a-client', version: '1.2.3' } }, 0)

const ASKED: Readonly<Record<string, Asked>> = {
  'says hello in the newest version': { body: hello('2025-11-25') },
  'says hello in the version before': { body: hello('2025-06-18') },
  'says hello in the oldest': { body: hello('2024-10-07') },
  'says hello in one not known': { body: hello('2026-07-28') },
  'says hello with its version in a header too': { body: hello('2025-06-18'), headers: { 'mcp-protocol-version': '2026-07-28' } },
  'says hello with no version': { body: hello(undefined) },
  'says hello with no params': { body: ask('initialize') },
  'says hello as Codex does': {
    body: ask('initialize', {
      protocolVersion: '2025-06-18',
      capabilities: { elicitation: {} },
      clientInfo: { name: 'codex-mcp-client', title: 'Codex', version: '0.1' },
    }),
  },
  'says it has begun': { body: { jsonrpc: '2.0', method: 'notifications/initialized' } },
  'says something nobody hears': { body: { jsonrpc: '2.0', method: 'notifications/made_up', params: { a: 1 } } },
  'asks whether it is there': { body: ask('ping') },
  'asks for the tools': { body: ask('tools/list') },
  'asks for the tools as the coordinator': { as: 'coordinator', body: ask('tools/list', {}) },
  'asks for more of the tools': { body: ask('tools/list', { cursor: 'more' }) },
  'asks for the tools with a cursor that is none': { body: ask('tools/list', { cursor: 7 }) },
  'asks for the tools where its turn can’t be told': { as: 'lost', body: ask('tools/list') },
  'asks for what isn’t served': { body: ask('resources/list') },
  'asks for a task of its own': { body: ask('tools/call', { name: 'who_calls', arguments: {}, task: { ttl: 1 } }) },
  'calls a tool': { body: call('say_back', { words: 'Größe “12” 👋\n</script>\u2028' }) },
  'calls a tool twice over': { body: call('say_back', { words: 'again', times: 3, more: true }, 'an-id') },
  'calls a tool with progress asked for': {
    body: ask('tools/call', { name: 'who_calls', arguments: {}, _meta: { progressToken: 3 } }),
  },
  'calls a tool with a param more': { body: ask('tools/call', { name: 'who_calls', more: 1 }) },
  'calls a tool with no input': { body: call('say_back') },
  'calls a tool with an input that is none': { body: call('say_back', null) },
  'calls a tool with a list for an input': { body: call('say_back', ['words']) },
  'calls a tool with the wrong input': { body: call('say_back', { words: 7 }) },
  'calls a tool with a field wrong further in': { body: call('say_back', { words: 'x', times: 1.5 }) },
  'calls a tool that takes none, with some': { body: call('who_calls', { words: 7 }) },
  'calls a tool it has none of': { body: call('say_nothing', {}) },
  'calls a tool by what looks like a credential': { body: call('https://name:made-up-for-a-test@example.com', {}) },
  'calls a tool of another role': { as: 'coordinator', body: call('draw') },
  'calls a tool it isn’t offered now': { body: call('finish_step') },
  'calls a tool where its turn can’t be told': { as: 'lost', body: call('who_calls') },
  'calls a tool with no name': { body: ask('tools/call', { arguments: {} }) },
  'calls a tool with a name that is none': { body: ask('tools/call', { name: 7, arguments: { a: 1 } }) },
  'calls a tool with no params': { body: ask('tools/call') },
  'calls a tool that draws': { body: call('draw') },
  'calls a tool the person asked for': { body: call('ask_for', { target: 'the box' }) },
  'calls a tool nobody asked for': { body: call('ask_for', { target: 'nothing' }) },
  'calls a tool the person asked for, with the wrong input': { body: call('ask_for', {}) },
  'is refused': { body: call('go_wrong', { how: 'refused' }) },
  'is told what a host said': { body: call('go_wrong', { how: 'host' }) },
  'is told of a failure with nothing said': { body: call('go_wrong', { how: 'nothing' }) },
  'is told of a failure in its own words': { body: call('go_wrong', { how: 'It broke; password=made-up-for-a-test' }) },
  'is told of one that died': { body: call('go_wrong', { how: 'died' }) },
  'sends a very large input': { letters: 1_000_000 },
  'sends as large a body as is read': { letters: 4_194_304 - JSON.stringify(call('count_letters', { text: '' })).length },
  'sends a body too large': { letters: 4_194_305 - JSON.stringify(call('count_letters', { text: '' })).length },
  'has no token': { as: null, body: ask('tools/list') },
  'has a token of nobody’s': { as: 'nobody', body: ask('tools/list') },
  'has a token that ended': { as: 'ended', body: ask('tools/list') },
  'has its token twice': { as: null, headers: { authorization: 'Bearer made-up-for-a-test made-up-for-a-test' }, body: ask('ping') },
  'has a token of another kind': { as: null, headers: { authorization: 'Basic made-up-for-a-test' }, body: ask('ping') },
  'asks a worker’s server with a token of a session': { path: '/mounted-mcp', body: ask('ping') },
  'asks somewhere else': { path: '/anything?at=all', body: ask('ping') },
  listens: { method: 'GET', headers: { 'content-type': null, accept: 'text/event-stream' } },
  'listens in a version not known': {
    method: 'GET',
    headers: { 'content-type': null, accept: 'text/event-stream', 'mcp-protocol-version': '2026-07-28' },
  },
  'listens for JSON': { method: 'GET', headers: { 'content-type': null, accept: 'application/json' } },
  'ends its session': { method: 'DELETE', headers: { 'content-type': null, 'mcp-session-id': 'none' } },
  'ends its session in a version not known': { method: 'DELETE', headers: { 'mcp-protocol-version': '1' } },
  puts: { method: 'PUT', body: ask('ping') },
  'asks what it may do': { method: 'OPTIONS' },
  'asks for a head': { method: 'HEAD', headers: { accept: 'text/event-stream' } },
  'takes anything': { headers: { accept: '*/*' }, body: ask('ping') },
  'takes only JSON': { headers: { accept: 'application/json' }, body: ask('ping') },
  'takes both, by weight': { headers: { accept: 'text/event-stream;q=0.5,application/json;q=0.9' }, body: ask('ping') },
  'says nothing of what it takes': { headers: { accept: null }, body: ask('ping') },
  'writes its type with a charset': { headers: { 'content-type': 'Application/JSON; charset=utf-8' }, body: ask('ping') },
  'writes a type like JSON': { headers: { 'content-type': 'application/json-rpc' }, body: ask('ping') },
  'writes text': { headers: { 'content-type': 'text/plain' }, body: ask('ping') },
  'says no type': { headers: { 'content-type': null }, body: ask('ping') },
  'speaks a version known': { headers: { 'mcp-protocol-version': '2025-03-26' }, body: ask('ping') },
  'speaks a version not known': { headers: { 'mcp-protocol-version': '2026-07-28' }, body: ask('ping') },
  'names a session': { headers: { 'mcp-session-id': 'made-up-for-a-test' }, body: ask('ping') },
  resumes: { headers: { 'last-event-id': '7' }, body: ask('ping') },
  'sends what isn’t JSON': { text: '{"jsonrpc":' },
  'sends nothing': {},
  'sends a list of nothing': { body: [] },
  'sends a text': { body: 'ping' },
  'sends no JSON-RPC': { body: { method: 'ping', id: 1 } },
  'sends another JSON-RPC': { body: { ...ask('ping'), jsonrpc: '1.0' } },
  'sends a field more': { body: { ...ask('ping'), more: 1 } },
  'sends an id that is null': { body: ask('ping', undefined, null) },
  'sends an id that is a fraction': { body: ask('ping', undefined, 1.5) },
  'sends an id that is 0': { body: ask('ping', undefined, 0) },
  'sends an id that is empty': { body: ask('ping', undefined, '') },
  'sends params that are a list': { body: ask('ping', [1]) },
  'sends _meta that is none': { body: ask('ping', { _meta: 7 }) },
  'sends a method that is none': { body: { jsonrpc: '2.0', id: 1, method: 7 } },
  'answers what nobody asked': { body: { jsonrpc: '2.0', id: 9, result: {} } },
  'answers with an error': { body: { jsonrpc: '2.0', id: 9, error: { code: 1, message: 'no' } } },
  'sends two at once': { body: [ask('ping', undefined, 1), call('who_calls', {}, 2)] },
  'sends two with one id': { body: [ask('ping', undefined, 1), ask('ping', undefined, 1)] },
  'sends one and a notification': { body: [{ jsonrpc: '2.0', method: 'notifications/initialized' }, ask('ping', undefined, 2)] },
  'says hello among others': { body: [hello('2025-06-18'), ask('ping')] },
  'says hello alone in a list': { body: [hello('2025-06-18')] },
  'sends a hundred and one at once': { body: Array.from({ length: 101 }, (_, id) => ask('ping', undefined, id)) },
  'calls off what it sends with it': {
    body: [
      call('say_back', { words: 'never heard' }, 'gone'),
      { jsonrpc: '2.0', method: 'notifications/cancelled', params: { requestId: 'gone', reason: 'changed my mind' } },
      ask('ping', undefined, 'kept'),
    ],
  },
  'calls off what it didn’t send': { body: { jsonrpc: '2.0', method: 'notifications/cancelled', params: { requestId: 1 } } },
}

describe('the tool server over HTTP, kept for the Rust to answer the same', () => {
  it.live('answers each request as it is written', () =>
    Effect.gen(function* () {
      const wire = vectors(new URL(`${FOLDER}wire.json`, import.meta.url))
      const server = yield* testServer
      const sessions = {
        lead: yield* server.grant(sessionOf('lead')),
        coordinator: yield* server.grant(sessionOf('coordinator')),
        lost: yield* server.grant(sessionOf('lead', 'lost')),
        ended: yield* server.grant(sessionOf('lead')),
      }
      yield* sessions.ended.end
      const port = Number(new URL(sessions.lead.url).port)
      for (const [name, asked] of Object.entries(ASKED)) {
        const as = asked.as === undefined ? 'lead' : asked.as
        const authorization = as === null ? null : as === 'nobody' ? 'Bearer made-up-for-a-test' : sessions[as].authorization
        server.told.length = 0
        const raw = yield* Effect.promise(() => exchange(port, bytesOf(asked, authorization)))
        expect(raw.head[0], name).toMatch(/^HTTP\/1\.1 \d{3} /)
        const told = server.told.map((one) => (asked.letters === undefined ? one : 'a call of many letters'))
        wire.vector(name, asked, { ...raw, ...(told.length === 0 ? {} : { told }) })
      }
      wire.kept()
      yield* Effect.promise(() =>
        expect(catalogOf({ tools: server.tools, computer: [], sessions: [] })).toMatchFileSnapshot(`${FOLDER}made.json`),
      )
    }),
  )
})
