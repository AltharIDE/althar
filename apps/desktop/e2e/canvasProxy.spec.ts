import { mkdirSync, mkdtempSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect, launch } from './driver/driver'
import { openFirstProject, say, shown, startTask, toConversation } from './driver/flows'

/*
 * On a network that reaches the web through a proxy its script names (PAC), as an office's does, a canvas goes out through
 * it. Linux's, where the environment says the script: elsewhere only the system's settings do, which no test changes.
 */

test('a canvas reaches the web through the proxy the network’s script says', async () => {
  test.skip(process.platform !== 'linux', 'the script is said by the environment, which is read on Linux alone')
  test.skip(
    appKind() === 'electron',
    'Electron’s Chromium ends the script for a page of a scheme of its own, as a canvas is, and goes directly (ERR_PAC_SCRIPT_TERMINATED)',
  )
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'Projects'))
  // The proxy: what it was asked for, each answered by it, as there is no such site.
  const asked: Array<string> = []
  const proxy = createServer((request, response) => {
    // Its script too is served here, as a network's own is.
    if (request.url === '/proxy.pac')
      return void response.writeHead(200, { 'content-type': 'application/x-ns-proxy-autoconfig' }).end(script)
    asked.push(new URL(request.url ?? '', 'http://none').hostname)
    response.writeHead(200, { 'access-control-allow-origin': '*' }).end('from the proxy')
  })
  proxy.on('connect', (request: { url?: string }, socket: { end(said: string): void }) => {
    asked.push((request.url ?? '').split(':')[0] ?? '')
    socket.end('HTTP/1.1 502 Bad Gateway\r\n\r\n')
  })
  await new Promise<void>((listening) => proxy.listen(0, '127.0.0.1', listening))
  const { port } = proxy.address() as AddressInfo
  const script = `function FindProxyForURL(url, host) { return dnsDomainIs(host, '.outside.test') ? 'PROXY 127.0.0.1:${port}' : 'DIRECT' }`
  const app = await launch(home, { auto_proxy: `http://127.0.0.1:${port}/proxy.pac` })
  const { window: page, canvas } = app
  try {
    await openFirstProject(app, repository(join(home, 'Projects')))
    await startTask(page, 'Redesign sign-in')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await say(page, 'Draw the sign-in directions. [lead:canvas]')
    await expect(shown(page, /^canvas_publish: Published sign-in-page v1/)).toBeVisible()
    await expect.poll(() => canvas.shown()).not.toBeNull()
    await canvas.run(`fetch('https://fonts.outside.test/one.css').catch(() => 0).then(() => true)`)
    expect(asked).toContain('fonts.outside.test')
    // What its script sends directly never comes to it.
    await canvas.run(`fetch('https://other.invalid/').catch(() => 0).then(() => true)`)
    expect(asked).not.toContain('other.invalid')
  } finally {
    await app.close()
    proxy.close()
  }
})
