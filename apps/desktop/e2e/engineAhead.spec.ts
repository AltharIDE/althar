import { mkdirSync, mkdtempSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect, launch } from './driver/driver'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'

/*
 * The native app's browser engine, downloaded after the app is installed (Electron's comes in it): once a project is open
 * and nothing has been pressed for a while, with nothing said of it, and said where something waits on it. From a server
 * of the spec's own, which sends part of it and no more.
 */

test('fetches its browser engine while the window rests, and says how far it is only where something waits for it', async () => {
  test.skip(appKind() !== 'native', 'Electron carries its engine')
  const asked: Array<string> = []
  const server = createServer((request, response) => {
    asked.push(request.url ?? '')
    response.writeHead(200, { 'Content-Length': 300_000_000 })
    response.write(Buffer.alloc(20_000_000))
  })
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done))
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'Projects'))
  const cdn = `http://127.0.0.1:${(server.address() as AddressInfo).port}`
  // The one other specs are given isn't there for this one.
  const given = process.env.ALTHAR_NATIVE_WEB
  delete process.env.ALTHAR_NATIVE_WEB
  const app = await launch(home, { ALTHAR_CEF_CDN: cdn, ALTHAR_ENGINE_AHEAD: '1500' })
  if (given !== undefined) process.env.ALTHAR_NATIVE_WEB = given
  const page = app.window
  try {
    await openFirstProject(app, repository(join(home, 'Projects')))
    await expect.poll(() => asked.length).toBe(1)
    await expect(page.getByText(/built-in browser/)).toHaveCount(0)

    await startTask(page, 'Redesign sign-in')
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await say(page, 'Draw the sign-in directions. [lead:canvas]')
    await page.getByRole('button', { name: 'Open Sign-in, three directions beside the conversation' }).click()
    const doc = page.getByRole('complementary', { name: 'Sign-in, three directions' })
    // Its source to read meanwhile, and how far what draws it has come.
    await expect(doc.getByText(/This needs Althar’s built-in browser, which is downloading: \d+%/)).toBeVisible()
    await expect(doc.getByText(/flowchart|graph/).first()).toBeVisible()
    await page.screenshot({ path: 'test-results/engine-ahead.png' })
    // It joined the one under way.
    expect(asked).toHaveLength(1)
  } finally {
    await app.close()
    server.closeAllConnections()
    server.close()
  }
})
