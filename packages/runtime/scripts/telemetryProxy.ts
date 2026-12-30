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
/* What the makers' own services answer about an account, made up: its limits, and a sign-in that goes through. */
const inAnHour = Math.floor(Date.now() / 1000) + 3600
const jwt = (claims: unknown) =>
  [{ alg: 'none' }, claims, 'x'].map((part) => Buffer.from(JSON.stringify(part)).toString('base64url')).join('.')
const chatGpt = jwt({
  exp: inAnHour,
  email: 'nobody@example.com',
  'https://api.openai.com/auth': { chatgpt_account_id: 'made-up', chatgpt_plan_type: 'pro', chatgpt_user_id: 'made-up' },
})
const chatGptWindow = (used: number, seconds: number) => ({
  used_percent: used,
  limit_window_seconds: seconds,
  reset_after_seconds: 3600,
  reset_at: inAnHour,
})
const claudeWindow = (used: number) => ({ utilization: used, resets_at: new Date(inAnHour * 1000).toISOString() })
const ACCOUNT: Readonly<Record<string, unknown>> = {
  '/api/oauth/usage': { five_hour: claudeWindow(12), seven_day: claudeWindow(34) },
  '/api/oauth/profile': {
    account: { uuid: '00000000-0000-4000-8000-000000000001', email: 'nobody@example.com', has_claude_max: true },
    organization: { uuid: '00000000-0000-4000-8000-000000000002', name: 'Nobody', organization_type: 'claude_max' },
  },
  '/v1/oauth/token': {
    token_type: 'Bearer',
    access_token: 'sk-ant-oat01-made-up',
    refresh_token: 'sk-ant-ort01-made-up',
    expires_in: 3600,
    scope: 'user:inference user:profile',
  },
  '/backend-api/wham/usage': {
    plan_type: 'pro',
    rate_limit: {
      allowed: true,
      limit_reached: false,
      primary_window: chatGptWindow(12, 18_000),
      secondary_window: chatGptWindow(34, 604_800),
    },
  },
  '/backend-api/wham/accounts/check': {
    accounts: [
      {
        id: 'made-up',
        account_id: 'made-up',
        plan_type: 'pro',
        workspace_backend_origin: 'https://chatgpt.com',
        account_routing_override: 'NO_CONSTRAINT',
      },
    ],
  },
  '/api/accounts/deviceauth/usercode': { device_auth_id: 'made-up', user_code: 'MADE-UP', interval: '1' },
  '/api/accounts/deviceauth/token': { authorization_code: 'made-up', code_challenge: 'made-up', code_verifier: 'made-up' },
  '/oauth/token': { id_token: chatGpt, access_token: chatGpt, refresh_token: 'made-up' },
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
    // Codex asks for a socket first, and goes on over plain requests where told there is none.
    if (path.endsWith('/responses')) return response.writeHead(426).end()
    if (ACCOUNT[path] !== undefined)
      return response.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify(ACCOUNT[path]))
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
