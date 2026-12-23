import { EventEmitter } from 'node:events'
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { PassThrough } from 'node:stream'

import { agents, type AgentDefinition } from '@althar/provider-adapters'
import { expect, it, vi } from 'vitest'

import { signIn, withWorkerSystem } from '../../../../host/src/setup/workerSetup'
import { workerSetups } from '../../../src/main/workspaces/workerSetup'
import type { WorkerSignInEvent } from '../../../src/workspaces/workers'

/*
 * A sign-in on a worker through both ends: the worker's own (apps/host) at the far side of the SSH connection, main's here,
 * and an agent that listens on the worker's loopback, as Antigravity's server does. A test has one loopback where the two
 * computers have one each, so the connection gives the agent's port another number here: only the path ever goes back.
 */

/** Antigravity's server, as it signs in: the first request on its listener ends it. */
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
        const asked = new URL(request.url, 'http://127.0.0.1').searchParams
        const good = asked.get('state') === 'secret-state' && asked.get('code') === 'secret-code'
        response.writeHead(200, { 'content-type': 'text/html' }).end(good ? 'The agent’s own page' : 'Failed')
        server.close()
        say(good ? { jsonrpc: '2.0', id: message.id, result: {} } : { jsonrpc: '2.0', id: message.id, error: { code: -32000, message: 'Onboarding failed' } })
      })
      server.listen(0, '127.0.0.1', () => {
        const back = encodeURIComponent('http://127.0.0.1:' + server.address().port + '/')
        process.stderr.write('Open the following link to authenticate the ACP server: https://accounts.test/auth?state=secret-state&redirect_uri=' + back + '\\n')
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

it('signs an agent in on the worker as the browser here comes back to this computer, and logs nothing of it', async () => {
  const folder = mkdtempSync(join(tmpdir(), 'althar-both-ends-'))
  mkdirSync(join(folder, 'althar-worker'), { mode: 0o700 })
  vi.stubEnv('XDG_DATA_HOME', folder)
  const free = createServer()
  await new Promise<void>((done) => free.listen(0, '127.0.0.1', done))
  const here = (free.address() as AddressInfo).port
  await new Promise((done) => free.close(done))
  const restore = withWorkerSystem({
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
  const logged: unknown[] = []
  const keep = (...line: unknown[]) => void logged.push(line)
  const said: WorkerSignInEvent[] = []
  const pages: string[] = []
  const child = Object.assign(new EventEmitter(), {
    stdout: new PassThrough(),
    stderr: new PassThrough(),
    stdin: new PassThrough(),
    kill: vi.fn(),
  })
  const setups = workerSetups(
    {} as never,
    () => child as never,
    vi.fn(),
    (event) => {
      said.push(event)
      // The person approves at once: the page sends their browser back to this computer's loopback.
      if (event.kind !== 'open') return
      const back = new URL(event.url).searchParams.get('redirect_uri')
      void fetch(`${back}?state=secret-state&code=secret-code`).then(async (page) => pages.push(await page.text()))
    },
    { log: { info: keep, warn: keep, error: keep }, release: vi.fn() },
  )
  try {
    await setups.signIn('build@box', 'antigravity', 'browser')
    await signIn(
      'antigravity',
      'browser',
      (text) => void child.stdout.write(text.replaceAll(/127\.0\.0\.1%3A\d+/gu, `127.0.0.1%3A${here}`)),
      child.stdin,
    )
    await vi.waitFor(() => expect(said.map((event) => event.kind)).toEqual(['open', 'browser', 'done', 'agents', 'checked']))
    await vi.waitFor(() => expect(pages).toEqual(['The agent’s own page']))
    expect(said.find((event) => event.kind === 'agents')).toMatchObject({ agents: [{ id: 'antigravity', signedIn: true }] })
    expect(JSON.stringify(logged)).not.toMatch(/secret|redirect_uri/u)
    // Over: nothing listens here any more.
    await expect(fetch(`http://127.0.0.1:${here}/`)).rejects.toThrow('fetch failed')
  } finally {
    setups.stop()
    restore()
    vi.unstubAllEnvs()
    rmSync(folder, { recursive: true, force: true })
  }
})
