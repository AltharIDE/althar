/*
 * A stand-in for Althar's own tool server, as a session is given it: an MCP server named `althar`, over HTTP on this
 * computer, behind a bearer token (the runtime's `agents/tools/toolServer.ts`). It has one tool, and counts each call
 * that arrives: what the agent says it called is never what is counted.
 */
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'

import type { McpServer } from '../../src/connection/agentConnection'

/** The tool it serves: one of Althar's own, by its name there, which reads and changes nothing. */
export const TOOL = 'list_notes'
const TOKEN = 'scripted-session-token'

export interface ToolServer {
  /** The server as a session is given it. */
  readonly server: McpServer
  /** Each call of the tool that arrived, by what it was given. */
  readonly calls: ReadonlyArray<unknown>
  /** What it was asked, in order: `POST initialize`, `GET`. */
  readonly seen: ReadonlyArray<string>
  /** Requests that came without the session's token. */
  readonly refused: number
  readonly close: () => Promise<void>
}

const isRecord = (value: unknown): value is Readonly<Record<string, unknown>> => typeof value === 'object' && value !== null

export const startToolServer = async (): Promise<ToolServer> => {
  const calls: Array<unknown> = []
  let refused = 0
  const seen: Array<string> = []
  const answer = (message: unknown): unknown => {
    if (!isRecord(message) || message.id === undefined) return undefined
    const result = (value: unknown) => ({ jsonrpc: '2.0', id: message.id, result: value })
    const params = isRecord(message.params) ? message.params : {}
    switch (message.method) {
      case 'initialize':
        return result({
          protocolVersion: typeof params.protocolVersion === 'string' ? params.protocolVersion : '2025-03-26',
          capabilities: { tools: {} },
          serverInfo: { name: 'althar', version: '1.0.0' },
        })
      case 'ping':
        return result({})
      // Asked by some agents whatever the server says it has: it has none.
      case 'prompts/list':
        return result({ prompts: [] })
      case 'resources/list':
        return result({ resources: [] })
      case 'tools/list':
        return result({
          tools: [
            {
              name: TOOL,
              description: 'Lists the notes the project keeps.',
              inputSchema: { type: 'object', properties: {}, additionalProperties: false },
            },
          ],
        })
      case 'tools/call':
        if (params.name !== TOOL) return result({ content: [{ type: 'text', text: `No tool ${String(params.name)}.` }], isError: true })
        calls.push(params.arguments ?? {})
        return result({ content: [{ type: 'text', text: 'The project keeps no notes.' }] })
      default:
        return { jsonrpc: '2.0', id: message.id, error: { code: -32601, message: `No ${String(message.method)} here.` } }
    }
  }
  const http = createServer((request, response) => {
    if (request.headers.authorization !== `Bearer ${TOKEN}`) {
      refused += 1
      response.writeHead(401).end()
      return
    }
    if (request.method !== 'POST') {
      seen.push(request.method ?? '')
      // No stream of its own to open, and no session to end.
      response.writeHead(405, { allow: 'POST' }).end()
      return
    }
    const chunks: Array<Buffer> = []
    request.on('data', (chunk: Buffer) => chunks.push(chunk))
    request.on('end', () => {
      let body: unknown
      try {
        body = JSON.parse(Buffer.concat(chunks).toString())
      } catch {
        response.writeHead(400).end()
        return
      }
      for (const one of Array.isArray(body) ? body : [body]) seen.push(`POST ${isRecord(one) ? String(one.method) : ''}`)
      const answers = (Array.isArray(body) ? body : [body]).map(answer).filter((one) => one !== undefined)
      if (answers.length === 0) {
        response.writeHead(202).end()
        return
      }
      response.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify(Array.isArray(body) ? answers : answers[0]))
    })
  })
  await new Promise<void>((resolve) => http.listen(0, '127.0.0.1', resolve))
  return {
    server: {
      type: 'http',
      name: 'althar',
      url: `http://127.0.0.1:${(http.address() as AddressInfo).port}/mcp`,
      headers: { Authorization: `Bearer ${TOKEN}` },
    },
    calls,
    seen,
    get refused() {
      return refused
    },
    close: () =>
      new Promise((resolve) => {
        http.close(() => resolve())
        http.closeAllConnections()
      }),
  }
}
