import { mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect } from './driver/driver'
import { dragOnScreen, onScreen, openFolder, pictureScreen } from './driver/fileManager'
import { openFirstProject, startTask, toConversation } from './driver/flows'
import { openBeside } from './driver/hooks'
import { launchWithPage } from './driver/page'

/*
 * Drags between the app and the system's own file manager, Finder or Explorer, by the screen's own pointer: a link of a page let
 * go in a folder is kept there as the system keeps one, and a file dragged from the folder is the message's. Nothing here stands
 * in for either side. Linux's is dragOut.spec.ts and fromOtherApps.spec.ts.
 */

const PAGE = `<!doctype html><title>Refunds</title><body style="margin:0;font:20px sans-serif">
<a href="https://example.com/refunds" style="display:block;width:200px;height:60px;background:#dde">Refunds</a>`

test('a link dragged to a folder of the file manager is kept there, and a file dragged from it is added to the message', async () => {
  test.skip(
    process.platform === 'linux' || appKind() === 'electron' || process.env.ALTHAR_E2E_FOREGROUND === undefined,
    'takes the screen’s pointer on Windows or a Mac, where no one is at it',
  )
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'Projects'))
  const folder = join(home, 'Refund notes')
  mkdirSync(folder)
  writeFileSync(join(folder, 'refunds.log'), 'error: refund timed out after 30 s\n')
  const server = createServer((_, answer) => answer.setHeader('content-type', 'text/html').end(PAGE)).listen(0, '127.0.0.1')
  await new Promise((done) => server.once('listening', done))
  const { app, inside } = await launchWithPage(home)
  const page = app.window
  try {
    await page.setSize(1100, 700)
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

    const files = openFolder(app, folder, 'refunds.log')
    pictureScreen('test-results/real-drags-beside.png')
    const on = (x: number, y: number) => onScreen(app, [x, y])
    // The window is come to first: on a Mac a press in one behind another app's only brings it forward.
    dragOnScreen([on(laid.x + 100, laid.y + 200)])
    dragOnScreen([on(laid.x + 60, laid.y + 30), on(laid.x + 100, laid.y + 60), files.empty])
    pictureScreen('test-results/real-drags-out.png')
    const kept = () => readdirSync(folder).filter((name) => name !== 'refunds.log' && !name.startsWith('.'))
    await expect.poll(kept).toHaveLength(1)
    // A `.webloc` of Finder's, or a `.url` of Explorer's, named by the link's words.
    expect(kept()[0]).toMatch(/^Refunds\.(webloc|url)$/)
    expect(readFileSync(join(folder, kept()[0]!), 'latin1')).toContain('https://example.com/refunds')

    const into = on(field.x + 20, field.y + field.height / 2)
    console.warn(`The composer is at ${into.join(', ')} of the screen, the file at ${files.item.join(', ')}`)
    dragOnScreen([files.item, into])
    pictureScreen('test-results/real-drags-in.png')
    await expect(page.getByRole('list', { name: '1 attachment to send' }).getByText('refunds.log', { exact: true })).toBeVisible()
  } finally {
    await app.close()
    server.close()
  }
})
