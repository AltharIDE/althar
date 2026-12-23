import { mkdirSync } from 'node:fs'
import { createServer, type RequestListener, type Server } from 'node:http'
import type { AddressInfo } from 'node:net'
import { join } from 'node:path'
import { PassThrough } from 'node:stream'

import { agents, callbackOf, type AgentDefinition } from '@althar/provider-adapters'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'

import { bringBack } from '../../src/setup/signInCallback'
import { signIn, withWorkerSystem } from '../../src/setup/workerSetup'
import { temporary } from '../support'

/* The worker's end of a sign-in whose page sends the browser back to the agent's own loopback here. */

const servers: Server[] = []
let restore = () => {}
beforeEach(() => {
  const data = temporary()
  mkdirSync(join(data, 'althar-worker'), { mode: 0o700 })
  process.env.XDG_DATA_HOME = data
})
afterEach(() => {
  restore()
  delete process.env.XDG_DATA_HOME
  for (const server of servers.splice(0)) server.close()
})

/** An agent's own listener, and where its page would send the browser. */
const listener = async (answer: RequestListener) => {
  const asked: string[] = []
  const server = createServer((request, response) => {
    asked.push(`${request.method} ${request.headers.host} ${request.url}`)
    answer(request, response)
  })
  servers.push(server)
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done))
  const { port } = server.address() as AddressInfo
  const to = callbackOf(`https://accounts.test/auth?state=s1&redirect_uri=${encodeURIComponent(`http://localhost:${port}/`)}`)!
  return { asked, port, to }
}

it('asks the agent once, as the browser would have, and gives back its status and page', async () => {
  const { asked, port, to } = await listener((_request, response) =>
    response.writeHead(200, { 'content-type': 'text/html; charset=utf-8' }).end('<h1>Signed in ✓</h1>'),
  )
  expect(await bringBack(to, '/?state=s1&code=x')).toEqual({ status: 200, page: '<h1>Signed in ✓</h1>' })
  expect(asked).toEqual([`GET localhost:${port} /?state=s1&code=x`])
})

it('never follows a redirect, passes on no page that isn’t one to show, and says 502 where nothing answers', async () => {
  const redirected = await listener((_request, response) =>
    response.writeHead(302, { location: '/success', 'content-type': 'text/html' }).end('<a href="/success">On</a>'),
  )
  expect(await bringBack(redirected.to, '/?state=s1')).toEqual({ status: 302 })
  expect(redirected.asked).toHaveLength(1)
  const plain = await listener((_request, response) => response.writeHead(200, { 'content-type': 'text/plain' }).end('ok'))
  expect(await bringBack(plain.to, '/?state=s1')).toEqual({ status: 200 })
  const long = await listener((_request, response) => response.writeHead(200, { 'content-type': 'text/html' }).end('x'.repeat(70_000)))
  expect(await bringBack(long.to, '/?state=s1')).toEqual({ status: 200 })
  const silent = await listener(() => {})
  expect(await bringBack(silent.to, '/?state=s1', 50)).toEqual({ status: 502 })
  const cut = await listener((_request, response) => {
    response.writeHead(200, { 'content-type': 'text/html', 'content-length': '100' }).write('half')
    setTimeout(() => response.destroy(), 20)
  })
  expect(await bringBack(cut.to, '/?state=s1')).toEqual({ status: 502 })
})

/** Antigravity's server as it signs in: it listens on a loopback port, prints its page, and the first request ends it. */
const SERVER = `
const http = require('node:http')
const say = (message) => process.stdout.write(JSON.stringify(message) + '\\n')
let buffer = ''
process.stdin.on('data', (data) => {
  buffer += data
  for (let at = buffer.indexOf('\\n'); at >= 0; at = buffer.indexOf('\\n')) {
    const message = JSON.parse(buffer.slice(0, at))
    buffer = buffer.slice(at + 1)
    if (message.method === 'initialize') say({ jsonrpc: '2.0', id: message.id, result: { protocolVersion: 1 } })
    if (message.method === 'authenticate') {
      const server = http.createServer((request, response) => {
        const asked = new URL(request.url, 'http://127.0.0.1')
        const good = asked.searchParams.get('state') === 's1' && asked.searchParams.get('code') === 'x'
        response.writeHead(200, { 'content-type': 'text/html' }).end(good ? 'Signed in' : 'Failed')
        server.close()
        say(good ? { jsonrpc: '2.0', id: message.id, result: {} } : { jsonrpc: '2.0', id: message.id, error: { code: -32000, message: 'Onboarding failed' } })
      })
      server.listen(0, '127.0.0.1', () => {
        const back = encodeURIComponent('http://127.0.0.1:' + server.address().port + '/')
        process.stderr.write('Open the following link to authenticate the ACP server: https://accounts.test/auth?state=s1&redirect_uri=' + back + '\\n')
      })
    }
  }
})
setInterval(() => {}, 1000)`
const antigravity: AgentDefinition = {
  ...agents.antigravity,
  signIn: {
    ...agents.antigravity.signIn,
    inApp: {
      kind: 'acp-authenticate',
      ways: ['browser'],
      run: () => ({ command: process.execPath, args: ['-e', SERVER] }),
      method: 'oauth-personal',
      link: /Open the following link to authenticate the ACP server:\s*(\S+)/,
    },
  },
}

it('says it takes the browser’s way back, takes this sign-in’s alone and once, and its agent signs in', async () => {
  restore = withWorkerSystem({
    systemctl: async () => '',
    signedIn: async () => true,
    agents: () => [{ id: 'antigravity', definition: antigravity, program: '/opt/agy' }],
    check: {
      run: async () => ({ ok: true, stdout: '', stderr: '' }),
      read: () => undefined,
      executable: () => false,
      startAgent: async () => [],
    },
    shipped: () => ({}),
  })
  const said: Array<Record<string, unknown>> = []
  const input = new PassThrough()
  const ran = signIn('antigravity', 'browser', (text) => void said.push(JSON.parse(text) as Record<string, unknown>), input)
  const kinds = (kind: string) => said.filter((one) => one.kind === kind)
  await vi.waitFor(() => expect(kinds('browser')).toHaveLength(1))
  expect(kinds('open')).toEqual([expect.objectContaining({ callback: true })])
  expect(kinds('browser')).toEqual([expect.objectContaining({ callback: true, paste: false })])
  // Another sign-in's, or another address: never handed to the agent, whose first request ends its sign-in.
  input.write(
    `${JSON.stringify({ callback: '/?state=s2&code=x' })}\n${JSON.stringify({ callback: 'http://127.0.0.1:9/?state=s1&code=x' })}\n`,
  )
  await vi.waitFor(() => expect(kinds('called-back')).toHaveLength(2))
  expect(kinds('called-back').map((one) => one.status)).toEqual([400, 400])
  const own = JSON.stringify({ callback: '/?state=s1&code=x' })
  input.write(`${own}\n${own}\n`)
  await ran
  await vi.waitFor(() => expect(kinds('called-back')).toHaveLength(4))
  expect(kinds('called-back').slice(2)).toEqual(
    expect.arrayContaining([expect.objectContaining({ status: 400 }), expect.objectContaining({ status: 200, page: 'Signed in' })]),
  )
  expect(kinds('done')).toHaveLength(1)
})
