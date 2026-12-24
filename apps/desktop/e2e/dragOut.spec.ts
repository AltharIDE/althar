import { mkdirSync, mkdtempSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect } from './driver/driver'
import { openFirstProject, startTask, toConversation } from './driver/flows'
import { ownDisplay } from './driver/display'
import { dragByPointer } from './driver/frame'
import { openBeside } from './driver/hooks'
import { launchWithPage } from './driver/page'

/*
 * What a page drags goes to other apps once it is out of the window, as the system hands it on: taken here by the pointer of the
 * display's own from a page, out past the window's edge, and back into the composer, which takes it as it would another app's.
 */

const PAGE = `<!doctype html><title>Refunds</title><body style="margin:0;font:20px sans-serif">
<a id="link" draggable="true" href="https://example.com/refunds" style="display:block;width:200px;height:60px;background:#dde">Refunds</a>
<p id="card" draggable="true" ondragstart="event.dataTransfer.setData('text/plain', 'order 88210')" style="width:200px;height:60px;background:#ded">A card</p>`

test('a link and words dragged out of a page and the window are another app’s to take', async () => {
  test.skip(process.platform !== 'linux' || appKind() === 'electron', 'by the X display’s own pointer; Chromium drags its own')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'Projects'))
  const server = createServer((_, answer) => answer.setHeader('content-type', 'text/html').end(PAGE)).listen(0, '127.0.0.1')
  await new Promise((done) => server.once('listening', done))
  const giveBack = await ownDisplay()
  const { app, inside } = await launchWithPage(home)
  const page = app.window
  try {
    await page.setSize(1200, 700)
    await openFirstProject(app, repository(join(home, 'Projects')))
    await startTask(page, 'Fix the refunds page')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await openBeside(app, `http://127.0.0.1:${(server.address() as AddressInfo).port}/`)
    await expect.poll(() => inside.run<string>('document.title')).toBe('Refunds')
    await page.still()
    const composer = page.getByRole('textbox', { name: /^Tell .* something/ })
    const [laid, field] = [await inside.drawn(), await composer.boundingBox()]
    if (laid === null || field === null) throw new Error('No page beside a composer')
    const goes = (y: number) =>
      dragByPointer(app, [
        [laid.x + 60, laid.y + y],
        [laid.x + 90, laid.y + y + 10],
        [1260, 400],
        [field.x + 1, field.y + field.height / 2],
      ])
    goes(30)
    await expect(composer).toHaveValue('https://example.com/refunds')
    // For the page it is over: it takes the pointer again, and the next goes too.
    await composer.fill('')
    goes(110)
    await expect(composer).toHaveValue('order 88210')
  } finally {
    await app.close()
    giveBack()
    server.close()
  }
})
