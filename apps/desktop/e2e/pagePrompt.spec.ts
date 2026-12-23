import { mkdtempSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect } from './driver/driver'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'
import { launchWithPage } from './driver/page'

/*
 * What a page asks the person in a box of its own: a prompt is answered with the person's own words, and called off with
 * none. Electron gives its pages no prompt at all (`prompt()` throws there).
 */

const PAGE = `<!doctype html><title>Asks</title><button id="ask" onclick="said.textContent = 'Said: ' + prompt('Whose refund?', 'Ana')">Ask</button><p id="said"></p>`

test('a page’s prompt is answered with the person’s own words, or called off', async () => {
  test.skip(appKind() === 'electron', 'Electron’s pages have no prompt')
  const server = createServer((_, response) => void response.writeHead(200, { 'content-type': 'text/html' }).end(PAGE))
  await new Promise<void>((listening) => server.listen(0, '127.0.0.1', listening))
  const address = `http://localhost:${(server.address() as AddressInfo).port}/`
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const { app, inside } = await launchWithPage(home)
  const page = app.window
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repository(home))
    await startTask(page, 'Fix the refunds banner')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    // Opened as a lead opens one; the rest of what it does there finds nothing on this page.
    await say(page, `[lead:page] page: ${address} shot: ${join(home, 'lead.png')}`)
    await expect.poll(() => inside.drawn()).not.toBeNull()
    await expect.poll(() => inside.run<string>('document.title')).toBe('Asks')
    // The line that says the lead is at it goes a moment after the lead is done, and what is under it moves up as it does.
    await expect(page.getByText(/^page_screenshot: /)).toBeVisible()
    await expect(page.getByText(/^The lead is at work on this page/)).toHaveCount(0)
    const asks = page.getByRole('alertdialog', { name: 'The page asks for words' })
    await inside.press('#ask')
    const answer = asks.getByRole('textbox', { name: 'Whose refund?' })
    await expect(answer).toHaveValue('Ana')
    await expect(answer).toBeFocused()
    await answer.fill('Béla')
    await page.screenshot({ path: 'test-results/page-prompt.png' })
    await asks.getByRole('button', { name: 'OK' }).click()
    await expect(asks).toHaveCount(0)
    await expect.poll(() => inside.run<string>('said.textContent')).toBe('Said: Béla')
    await inside.press('#ask')
    await asks.getByRole('button', { name: 'Cancel' }).click()
    await expect.poll(() => inside.run<string>('said.textContent')).toBe('Said: null')
  } finally {
    await app.close()
    server.close()
  }
})
