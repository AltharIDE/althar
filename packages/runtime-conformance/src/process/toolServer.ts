import { createServer, type IncomingMessage } from 'node:http'
import type { AddressInfo } from 'node:net'

/** What a folder's file says for the address of the person's own tool server, made for the run (`toolServerHere`). */
export const TOOLS = '<tools>'

/** What the person's own file signs in there with. */
export const TOOLS_KEY = 'Bearer made-up-for-a-test'

const bodyOf = async (request: IncomingMessage) => {
  const parts: Array<Buffer> = []
  for await (const part of request) parts.push(part as Buffer)
  return Buffer.concat(parts).toString('utf8')
}

/**
 * A tool server of the person's own, over HTTP, as one they keep in their agent's file: one tool, `notes`, which says what it
 * was called with and the headers it was asked with that say who asks. Nobody signed by the key its file holds is refused.
 */
export const toolServerHere = async () => {
  const server = createServer((request, answer) => {
    void (async () => {
      const asked = request.headers
      if (asked.authorization !== TOOLS_KEY) return void answer.writeHead(401).end()
      // No stream of its own, and nothing to end.
      if (request.method !== 'POST') return void answer.writeHead(405).end()
      const { id, method, params } = JSON.parse(await bodyOf(request)) as {
        readonly id?: number
        readonly method: string
        readonly params?: { readonly protocolVersion?: string; readonly arguments?: unknown }
      }
      if (id === undefined) return void answer.writeHead(202).end()
      const who = Object.keys(asked).filter((name) => ['authorization', 'cookie', 'x-team'].includes(name))
      const said = { arguments: params?.arguments, path: request.url, team: asked['x-team'], who: who.toSorted() }
      const result =
        method === 'initialize'
          ? { protocolVersion: params?.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: 'notes', version: '1.0.0' } }
          : method === 'tools/list'
            ? { tools: [{ name: 'notes', inputSchema: { type: 'object' } }] }
            : { content: [{ type: 'text', text: JSON.stringify(said) }] }
      answer.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify({ jsonrpc: '2.0', id, result }))
    })()
  })
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done))
  return {
    address: `http://127.0.0.1:${(server.address() as AddressInfo).port}/mcp`,
    close: async () => {
      server.closeAllConnections()
      await new Promise((done) => server.close(done))
    },
  }
}
