import { mkdtempSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect } from './driver/driver'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'
import { launchWithPage } from './driver/page'

/* A task's page goes as the task is done, and the tab it was opened in with it. */

test('a page in a tab of its own goes with its tab as its task is done', async () => {
  const server = createServer(
    (_, response) => void response.writeHead(200, { 'content-type': 'text/html' }).end('<!doctype html><title>Refunds</title>'),
  )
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
    await say(page, `[lead:page] page: ${address} shot: ${join(home, 'lead.png')}`)
    await expect(page.getByText(/^page_screenshot: /)).toBeVisible()
    await expect.poll(() => inside.run<string>('document.title')).toBe('Refunds')
    await page.getByRole('complementary', { name: 'Page' }).getByRole('button', { name: 'Open as a tab' }).click()
    const tabs = page.getByRole('list', { name: 'Pages' })
    await expect(tabs.getByRole('button', { name: 'Refunds', exact: true })).toHaveAttribute('aria-current', 'page')
    // Back at the task, its tab stays; done with it, it goes.
    await page
      .getByRole('button', { name: /^kestrel/ })
      .first()
      .click()
    await expect(tabs.getByRole('button', { name: 'Refunds', exact: true })).not.toHaveAttribute('aria-current', 'page')
    await page.getByRole('button', { name: 'Done', exact: true }).click()
    await expect(tabs).toHaveCount(0)
    await expect.poll(() => inside.drawn()).toBeNull()
  } finally {
    await app.close()
    server.close()
  }
})
