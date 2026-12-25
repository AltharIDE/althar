/*
 * The stand-in model: a server on this computer alone that answers an agent's model requests from a script, the same
 * way every time, and keeps every request it was sent: the model asked for, the tools offered, the conversation so
 * far. It speaks whichever protocols it is given (`protocol.ts`), each by the path its vendor's API has.
 */
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'

import type { ModelRequest, Protocol, Reply } from './protocol'

/** One request the agent made of its model, and what it was answered. */
export interface Recorded {
  /** Ms since the server started. */
  readonly at: number
  readonly request: ModelRequest
  readonly reply: Reply
}

/** What a script decides a reply by: the request, and every request before it. */
export type Script = (request: ModelRequest, before: ReadonlyArray<Recorded>) => Reply

export interface ModelServer {
  /** Its address, with no path: `http://127.0.0.1:4821`. */
  readonly url: string
  /** Every model request so far, in the order they came. */
  readonly requests: ReadonlyArray<Recorded>
  /** What it was asked that no protocol serves, as `GET /v1/models`: said, so a harness wanting more is seen. */
  readonly unserved: ReadonlyArray<string>
  readonly close: () => Promise<void>
}

/** The models it says it has, to an agent that asks for the list. */
const listed = (models: ReadonlyArray<string>) => ({
  object: 'list',
  data: models.map((id) => ({ id, object: 'model', created: 1, owned_by: 'scripted' })),
})

export const startModelServer = async (options: {
  readonly protocols: ReadonlyArray<Protocol>
  readonly script: Script
  readonly models?: ReadonlyArray<string>
}): Promise<ModelServer> => {
  const requests: Array<Recorded> = []
  const unserved: Array<string> = []
  const started = performance.now()
  const http = createServer((request, response) => {
    const chunks: Array<Buffer> = []
    request.on('data', (chunk: Buffer) => chunks.push(chunk))
    request.on('end', () => {
      const path = (request.url ?? '').split('?')[0] ?? ''
      const method = request.method ?? 'GET'
      const protocol = options.protocols.find((one) => one.serves(method, path))
      if (protocol === undefined) {
        if (method === 'GET' && path.endsWith('/models')) {
          response.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify(listed(options.models ?? [])))
          return
        }
        unserved.push(`${method} ${path}`)
        response.writeHead(404, { 'content-type': 'application/json' }).end(JSON.stringify({ error: { message: `No ${path} here.` } }))
        return
      }
      let body: unknown
      try {
        body = JSON.parse(Buffer.concat(chunks).toString())
      } catch {
        body = {}
      }
      const read = protocol.read(body, path)
      const reply = options.script(read, requests)
      requests.push({ at: Math.round(performance.now() - started), request: read, reply })
      // An agent that hangs up mid-answer, as on an interrupt, is no failure of the server's.
      protocol.write(response, read, reply).catch(() => response.destroy())
    })
  })
  await new Promise<void>((resolve) => http.listen(0, '127.0.0.1', resolve))
  return {
    url: `http://127.0.0.1:${(http.address() as AddressInfo).port}`,
    requests,
    unserved,
    close: () =>
      new Promise((resolve) => {
        http.close(() => resolve())
        http.closeAllConnections()
      }),
  }
}
