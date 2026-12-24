import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { type AddressInfo } from 'node:net'
import { networkInterfaces, tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect, launch } from './driver/driver'
import { callOffBox, inFileManager, pictureScreen, saveInBox, systemBox } from './driver/fileManager'
import { openFirstProject, say } from './driver/flows'

/*
 * What the app hands to the system, taken by the system itself: a link by the browser, a folder and a file by the file manager,
 * and a picture saved by its save box. Every other spec catches each before it leaves the app.
 */

test.skip(
  process.platform === 'linux' || appKind() === 'electron' || process.env.ALTHAR_E2E_FOREGROUND === undefined,
  'takes the screen of Windows or a Mac, where no one is at it',
)

/** A home whose own folders are there, as the system's boxes and the file manager look for them, named as the system names it. */
const madeHome = () => {
  const home = realpathSync.native(mkdtempSync(join(tmpdir(), 'althar-e2e-')))
  for (const folder of ['Projects', 'Desktop', 'Documents', 'Downloads']) mkdirSync(join(home, folder))
  return home
}

test('a link in the conversation reaches the browser whole, and a folder of Althar’s opens in the file manager', async () => {
  const home = madeHome()
  const asked: Array<{ readonly url: string; readonly by: string }> = []
  const server = createServer((request, response) => {
    asked.push({ url: request.url ?? '', by: request.headers['user-agent'] ?? '' })
    response.end('<h1>The runbook</h1>')
  })
  await new Promise<void>((done) => server.listen(0, '0.0.0.0', done))
  // By this computer's address on its network: a page of localhost's opens beside the conversation.
  const here = Object.values(networkInterfaces())
    .flat()
    .find((one) => one !== undefined && !one.internal && one.family === 'IPv4')?.address
  if (here === undefined) throw new Error('This computer has no address on a network')
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(join(home, 'Projects')))
    // Words of its query that a shell would read as its own.
    const path = '/runbook?of=kestrel&by=hand%20made'
    const address = `http://${here}:${(server.address() as AddressInfo).port}${path}`
    await say(page, `Read ${address} first`)
    await page.getByRole('link', { name: address }).first().click()
    await expect.poll(() => asked.map((one) => one.url)).toContain(path)
    pictureScreen('test-results/real-outside-link.png')
    expect(asked.find((one) => one.url === path)?.by).toContain('Mozilla/')
    // It stays where it was, and opened no window for it.
    expect(await app.windows()).toHaveLength(1)

    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    await page.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'About Althar' }).click()
    await page
      .getByRole('main')
      .getByRole('button', { name: /^Show in (Finder|Explorer), Logs$/ })
      .click()
    await expect
      .poll(() => inFileManager().folders)
      .toContain(join(home, 'profile', 'logs'))
      .finally(() => pictureScreen('test-results/real-outside-folder.png'))
  } finally {
    await app.close()
    server.close()
  }
})

test('a report with nowhere to go is saved in Downloads, and shown there chosen', async () => {
  const home = madeHome()
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(join(home, 'Projects')))
    await page.getByRole('button', { name: /^Althar settings/ }).click()
    await page.getByRole('dialog', { name: 'Quick settings' }).getByRole('button', { name: 'Report a problem' }).click()
    const dialog = page.getByRole('dialog', { name: 'Report a problem' })
    await dialog.getByRole('textbox', { name: 'What happened?' }).fill('The project opened, then nothing moved')
    await dialog.getByRole('button', { name: /^Send/ }).click()
    // Of this run's own Downloads: what an earlier test had chosen stands in a window of its own still.
    const own = join(home, 'Downloads')
    let chosen: ReadonlyArray<string> = []
    await expect
      .poll(() => (chosen = inFileManager().chosen.filter((at) => dirname(at) === own)))
      .toEqual([expect.stringMatching(/\.zip$/)])
      .finally(() => pictureScreen('test-results/real-outside-report.png'))
    const [at = ''] = chosen
    expect(readFileSync(at).subarray(0, 2).toString()).toBe('PK')
  } finally {
    await app.close()
  }
})

test('the system’s save box offers a picture’s own name, saves nothing when it is called off, and the original where it is told', async () => {
  const home = madeHome()
  const into = join(home, 'Documents')
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(join(home, 'Projects')))
    const picture = join(home, 'refunds.png')
    writeFileSync(
      picture,
      Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64'),
    )
    const composer = page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ })
    await composer.click()
    await composer.dropFiles([picture])
    await expect(page.getByRole('list', { name: '1 attachment to send' }).getByRole('img', { name: 'refunds.png' })).toBeVisible()
    await say(page, 'The refunds as they look now')
    const sent = page.getByRole('button', { name: 'View refunds.png' }).first()
    await sent.click()
    const lightbox = page.getByRole('dialog')
    const box = async (answers: () => void, name: string) => {
      // The press may be heard only once the box is gone.
      const pressed = lightbox.getByRole('button', { name: 'Download', exact: true }).click()
      await expect.poll(() => systemBox(app)).not.toBe('')
      pictureScreen(`test-results/real-outside-${name}.png`)
      answers()
      pictureScreen(`test-results/real-outside-${name}-answered.png`)
      await expect.poll(() => systemBox(app)).toBe('')
      await pressed
    }
    await box(() => callOffBox(app), 'save')
    await expect(lightbox.getByRole('button', { name: 'Download', exact: true })).toBeVisible()
    expect([...readdirSync(into), ...readdirSync(join(home, 'Downloads'))]).toEqual([])

    await box(() => saveInBox(app, into, 'refunds.png'), 'save-again')
    await expect.poll(() => existsSync(join(into, 'refunds.png'))).toBe(true)
    expect(readFileSync(join(into, 'refunds.png'))).toEqual(readFileSync(picture))
  } finally {
    await app.close()
  }
})
