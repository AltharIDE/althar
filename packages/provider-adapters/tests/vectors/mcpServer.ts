import { createHash } from 'node:crypto'
import { writeFileSync } from 'node:fs'
import { createServer, type IncomingMessage } from 'node:http'
import { join } from 'node:path'

import type { Played } from './playedServer'

/*
 * A person's MCP server, made up: over its own input and output, as a program, or over HTTP. Its tools answer with each
 * kind of thing a tool can, and with what goes wrong.
 */

const tool = (name: string, more: Record<string, unknown> = {}) => ({ name, inputSchema: { type: 'object', z: 1, a: 2 }, ...more })
const PAGES = [
  [tool('says', { description: 'Says – what it is told.', annotations: { readOnlyHint: true } }), tool('shows'), tool('fails')],
  [tool('fails quietly'), tool('gallery'), tool('structured'), tool('refuses'), tool('env')],
]
const image = { type: 'image', data: 'aW1hZ2U=', mimeType: 'image/png' }

/** What it answers, by method: the same text runs in the program and here. */
const answers = `(message, env) => {
  const text = (text) => ({ type: 'text', text })
  const PAGES = ${JSON.stringify(PAGES)}
  const image = ${JSON.stringify(image)}
  const { method, params } = message
  if (method === 'initialize')
    return { result: { protocolVersion: params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: 'fixture', version: '1' } } }
  if (method === 'tools/list')
    return { result: params?.cursor === undefined ? { tools: PAGES[0], nextCursor: 'more' } : { tools: PAGES[1] } }
  if (method !== 'tools/call') return { error: { code: -32601, message: 'Method not found' } }
  switch (params.name) {
    case 'says': return { result: { content: [text('It is '), text(JSON.stringify(params.arguments))] } }
    case 'shows': return { result: { content: [text('See:'), image, image] } }
    case 'fails': return { result: { content: [text('It broke.')], isError: true } }
    case 'fails quietly': return { result: { content: [], isError: true } }
    case 'gallery': return { result: { content: [image, image, image, image, image] } }
    case 'structured': return { result: { content: [], structuredContent: { b: 1, a: [2, 'é'] } } }
    case 'env': return { result: { content: [text(['ALTHAR_WORK', 'ALTHAR_WORKER', 'OWN', 'GIVEN'].map((name) => name + '=' + env[name]).join('\\n'))] } }
    default: return { error: { code: -32000, message: 'Not today.' } }
  }
}`

const main = (how: 'well' | 'refuses') => `
const answer = ${answers}
let read = ''
process.stdin.on('data', (chunk) => {
  read += chunk
  let at
  while ((at = read.indexOf('\\n')) >= 0) {
    const message = JSON.parse(read.slice(0, at))
    read = read.slice(at + 1)
    if (message.id === undefined) continue
    const said = ${how === 'refuses'} ? { error: { code: -32603, message: 'Not signed in.' } } : answer(message, process.env)
    process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: message.id, ...said }) + '\\n')
  }
})`

/** What the model calls one of its tools. */
const named = (name: string) => `mcp_${createHash('sha256').update(`fixture\0${name}`).digest('hex').slice(0, 32)}`

const body = async (request: IncomingMessage) => {
  let said = ''
  for await (const chunk of request) said += String(chunk)
  return said
}

export const mcpServer = {
  /** An answer of the model's that asks for each of its tools. */
  calls: (says: (calls: ReadonlyArray<{ id: string; name: string; input: unknown }>) => Played): ReadonlyArray<Played> => [
    says(PAGES.flat().map(({ name }, at) => ({ id: `call-${at}`, name: named(name), input: { z: at, a: 'é' } }))),
  ],
  /** It as a program, its script in this folder. */
  stdio: (folder: string, how: 'well' | 'refuses' = 'well') => {
    const script = join(folder, 'server.cjs')
    writeFileSync(script, main(how))
    return { type: 'stdio', name: 'fixture', command: process.execPath, args: [script], env: { GIVEN: 'given' } } as const
  },
  /** It over HTTP, at an address that sends whoever asks on to another of its own, streaming what it answers. */
  http: async () => {
    // oxlint-disable-next-line no-eval -- the same words the program runs
    const answer = (0, eval)(answers) as (message: unknown, env: object) => object
    const conversations: Array<Array<unknown>> = []
    const server = createServer(async (request, response) => {
      if (request.url === '/mcp') {
        await body(request)
        return response.writeHead(307, { location: '/mcp/' }).end()
      }
      if (request.method !== 'POST') return response.writeHead(405).end()
      const message = JSON.parse(await body(request)) as { id?: number; method: string; params?: { name?: string; cursor?: string } }
      if (message.method === 'initialize') conversations.push([])
      const { authorization, 'mcp-session-id': session, 'mcp-protocol-version': version } = request.headers
      const { method, params } = message
      conversations.at(-1)?.push({ method, name: params?.name, cursor: params?.cursor, authorization, session, version })
      if (message.id === undefined) return response.writeHead(202).end()
      const said = JSON.stringify({ jsonrpc: '2.0', id: message.id, ...answer(message, {}) })
      const streams = method === 'tools/call'
      response.writeHead(200, { 'content-type': streams ? 'text/event-stream' : 'application/json', 'mcp-session-id': 'session-1' })
      response.end(streams ? `event: message\ndata: ${said}\n\n` : said)
    })
    await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
    const address = server.address()
    const port = typeof address === 'object' && address !== null ? address.port : 0
    return {
      url: `http://127.0.0.1:${port}/mcp`,
      /** What each client that began a conversation asked, in order. */
      heard: () => conversations,
      close: () =>
        new Promise<void>((resolve) => {
          server.closeAllConnections()
          server.close(() => resolve())
        }),
    }
  },
}
