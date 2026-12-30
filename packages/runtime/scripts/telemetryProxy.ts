/*
 * The stand-in for every host an agent asks for, for telemetryHosts.ts: a proxy that ends TLS itself and says each request
 * on a line of its own. In Node, as it needs TLS over a CONNECT's socket. `node telemetryProxy.ts <folder>`
 */
import { execFileSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import { createServer, type IncomingMessage, type ServerResponse } from 'node:http'
import type { AddressInfo, Socket } from 'node:net'
import { join } from 'node:path'
import { createSecureContext, TLSSocket } from 'node:tls'

const folder = process.argv[2] ?? '.'
const at = (name: string) => join(folder, name)
const say = (line: string) => process.stdout.write(`${line}\n`)

const openssl = (...args: ReadonlyArray<string>) => execFileSync('openssl', args, { stdio: 'pipe', cwd: folder })
const key = (name: string) => openssl('ecparam', '-name', 'prime256v1', '-genkey', '-noout', '-out', `${name}.key`)
key('ca')
openssl('req', '-x509', '-new', '-key', 'ca.key', '-days', '2', '-subj', '/CN=Althar telemetry check', '-out', 'ca.pem')
const contexts = new Map<string, ReturnType<typeof createSecureContext>>()
const contextFor = (host: string) => {
  const kept = contexts.get(host)
  if (kept !== undefined) return kept
  const name = `host${contexts.size}`
  key(name)
  openssl('req', '-new', '-key', `${name}.key`, '-subj', '/CN=stand-in', '-out', `${name}.csr`)
  writeFileSync(at(`${name}.ext`), `subjectAltName=DNS:${host}\nextendedKeyUsage=serverAuth\n`)
  openssl(...`x509 -req -in ${name}.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 2 -extfile ${name}.ext -out ${name}.pem`.split(' '))
  const made = createSecureContext({ key: readFileSync(at(`${name}.key`)), cert: readFileSync(at(`${name}.pem`)) })
  contexts.set(host, made)
  return made
}

const events = (response: ServerResponse, sent: ReadonlyArray<readonly [string, unknown]>) => {
  response.writeHead(200, { 'content-type': 'text/event-stream' })
  for (const [name, data] of sent) response.write(`event: ${name}\ndata: ${JSON.stringify(data)}\n\n`)
  response.end()
}
const answer = (host: string, request: IncomingMessage, response: ServerResponse) => {
  const path = (request.url ?? '/').replace(/^https?:\/\/[^/]+/, '').split('?')[0] ?? '/'
  say(`${request.method} ${host}${path}`)
  request.resume()
  request.on('end', () => {
    if (path.endsWith('/v1/messages')) {
      const usage = { input_tokens: 1, output_tokens: 1 }
      return events(response, [
        [
          'message_start',
          {
            type: 'message_start',
            message: { id: 'msg_1', type: 'message', role: 'assistant', model: 'stand-in', content: [], stop_reason: null, usage },
          },
        ],
        ['content_block_start', { type: 'content_block_start', index: 0, content_block: { type: 'text', text: '' } }],
        ['content_block_delta', { type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text: 'done' } }],
        ['content_block_stop', { type: 'content_block_stop', index: 0 }],
        ['message_delta', { type: 'message_delta', delta: { stop_reason: 'end_turn' }, usage }],
        ['message_stop', { type: 'message_stop' }],
      ])
    }
    if (path.endsWith('/responses') && request.method === 'POST') {
      const item = { type: 'message', role: 'assistant', id: 'item_1', content: [{ type: 'output_text', text: 'done' }] }
      const usage = { input_tokens: 1, input_tokens_details: null, output_tokens: 1, output_tokens_details: null, total_tokens: 2 }
      return events(response, [
        ['response.created', { type: 'response.created', response: { id: 'resp_1' } }],
        ['response.output_item.done', { type: 'response.output_item.done', item }],
        ['response.completed', { type: 'response.completed', response: { id: 'resp_1', usage } }],
      ])
    }
    if (path.endsWith('/chat/completions')) {
      response.writeHead(200, { 'content-type': 'text/event-stream' })
      const chunk = (delta: unknown, finish: string | null) => ({
        id: 'c1',
        object: 'chat.completion.chunk',
        created: 1,
        model: 'stand-in',
        choices: [{ index: 0, delta, finish_reason: finish }],
      })
      response.write(`data: ${JSON.stringify(chunk({ role: 'assistant', content: 'done' }, null))}\n\n`)
      response.write(`data: ${JSON.stringify(chunk({}, 'stop'))}\n\n`)
      return response.end('data: [DONE]\n\n')
    }
    response.writeHead(request.method === 'GET' ? 404 : 200, { 'content-type': 'application/json' }).end('{}')
  })
}
const hostOf = new WeakMap<object, string>()
const web = createServer((request, response) =>
  answer(hostOf.get(request.socket) ?? request.headers.host?.split(':')[0] ?? 'here', request, response),
)
web.on('connect', (request: IncomingMessage, socket: Socket, head: Buffer) => {
  const host = (request.url ?? '').replace(/:\d+$/, '')
  socket.write('HTTP/1.1 200 Connection Established\r\n\r\n')
  if (head.length > 0) socket.unshift(head)
  const secure = new TLSSocket(socket, { isServer: true, secureContext: contextFor(host), ALPNProtocols: ['http/1.1'] })
  hostOf.set(secure, host)
  // A host whose certificate the agent wouldn't take is still one it reached.
  secure.on('error', () => say(`TLS refused ${host}`))
  web.emit('connection', secure)
})
web.listen(0, '127.0.0.1', () => say(`port ${(web.address() as AddressInfo).port}`))
