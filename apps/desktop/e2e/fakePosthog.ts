import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { gunzipSync } from 'node:zlib'

/* PostHog on this computer, which the app is pointed at (ALTHAR_FAKE_POSTHOG) and which keeps every request. */

export interface Sent {
  readonly event: string
  readonly properties: Readonly<Record<string, unknown>> & {
    readonly process?: string
    readonly where?: string
    readonly agent?: string
    readonly $exception_list?: ReadonlyArray<{ readonly type: string; readonly value: string }>
  }
}

export const posthog = async () => {
  const requests: Array<string> = []
  const events: Array<Sent> = []
  const server = createServer((request, response) => {
    const chunks: Array<Buffer> = []
    request.on('data', (chunk: Buffer) => chunks.push(chunk))
    request.on('end', () => {
      const body = Buffer.concat(chunks)
      const text = body[0] === 0x1f && body[1] === 0x8b ? gunzipSync(body).toString() : body.toString()
      requests.push(`${request.method} ${request.url}`)
      try {
        const read = JSON.parse(text) as { batch?: ReadonlyArray<Sent> } & Sent
        events.push(...(read.batch ?? [read]))
      } catch {
        // Not an event: kept as a request all the same.
      }
      response.writeHead(200, { 'content-type': 'application/json' }).end('{"status":1}')
    })
  })
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
  const { port } = server.address() as AddressInfo
  return { url: `http://127.0.0.1:${port}`, requests, events, close: () => new Promise((resolve) => server.close(resolve)) }
}
