import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { crc32, deflateSync } from 'node:zlib'

import { expect, type Locator, type Page, test } from '@playwright/test'

import { budget } from '@althar/testing/budget'

import { repository } from '../tests/repository'
import { launch, openFirstProject, say, still } from './support'

/*
 * An image waiting in a composer, marked up before it is sent, in a real window with the fake agents: Mark up opens it
 * large with Pin, Box and Arrow; Done puts the marks over its thumbnail, the picture as it was under them; sent, the
 * marks are drawn into the pixels the agent reads (the fake says what it was sent: `saw images: …`) and the pins' notes
 * go under the person's words.
 */

/** A real PNG, a gradient, so the window's canvas draws it: the signature, its header, its rows deflated, and its end. */
const png = (width: number, height: number) => {
  const chunk = (type: string, data: Buffer) => {
    const length = Buffer.alloc(4)
    length.writeUInt32BE(data.length)
    const body = Buffer.concat([Buffer.from(type, 'ascii'), data])
    const check = Buffer.alloc(4)
    check.writeUInt32BE(crc32(body))
    return Buffer.concat([length, body, check])
  }
  const header = Buffer.alloc(13)
  header.writeUInt32BE(width, 0)
  header.writeUInt32BE(height, 4)
  // Eight bits a sample, in colour.
  header[8] = 8
  header[9] = 2
  const row = Buffer.alloc(1 + width * 3)
  for (let x = 0; x < width; x += 1) row.set([x % 256, (x >> 4) % 256, 160], 1 + x * 3)
  const rows = Buffer.concat(Array.from({ length: height }, () => row))
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', header),
    chunk('IDAT', deflateSync(rows)),
    chunk('IEND', Buffer.alloc(0)),
  ])
}

/** Holds files over a part of the window, then drops them there, as from the Finder. */
const drop = async (
  page: Page,
  target: Locator,
  files: ReadonlyArray<{ readonly name: string; readonly type: string; readonly bytes: Buffer }>,
) => {
  const dataTransfer = await page.evaluateHandle(
    (given) => {
      const transfer = new DataTransfer()
      for (const file of given)
        transfer.items.add(new File([Uint8Array.from(atob(file.base64), (char) => char.charCodeAt(0))], file.name, { type: file.type }))
      return transfer
    },
    files.map((file) => ({ name: file.name, type: file.type, base64: file.bytes.toString('base64') })),
  )
  await target.dispatchEvent('dragenter', { dataTransfer })
  await expect(page.getByText('Drop to add to your message')).toBeVisible()
  await target.dispatchEvent('drop', { dataTransfer })
  await expect(page.getByText('Drop to add to your message')).toHaveCount(0)
}

const composer = (page: Page) => page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ })

test('marks up an image in the coordinator’s composer, and sends it with its marks drawn in and its notes as words', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const { electronApp, page } = await launch(home)
  try {
    await openFirstProject(electronApp, page, repository(projects))
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    const original = png(640, 400)
    await composer(page).click()
    await drop(page, composer(page), [{ name: 'refunds.png', type: 'image/png', bytes: original }])
    const waiting = page.getByRole('list', { name: '1 attachment to send' })
    await expect(waiting.getByRole('img', { name: 'refunds.png' })).toBeVisible()

    // Mark up opens it large, over the composer.
    await waiting.getByRole('img', { name: 'refunds.png' }).hover()
    await waiting.getByRole('button', { name: 'Mark up refunds.png' }).click()
    const editor = page.getByRole('dialog', { name: 'Mark up' })
    const stage = editor.getByRole('img', { name: 'refunds.png' })
    await expect(stage).toBeVisible()
    await still(page)
    const box = await stage.boundingBox()
    if (box === null) throw new Error('the image has no box')
    // A pin, with its note beside it; then a box dragged out.
    await stage.click({ position: { x: box.width * 0.3, y: box.height * 0.3 } })
    await page.keyboard.type('this padding should be 16px')
    await editor.getByRole('radio', { name: 'Box' }).click()
    await page.mouse.move(box.x + box.width * 0.5, box.y + box.height * 0.5)
    await page.mouse.down()
    await page.mouse.move(box.x + box.width * 0.8, box.y + box.height * 0.8, { steps: 4 })
    await page.mouse.up()
    await expect(editor.locator('[data-mark="pin"]')).toHaveCount(1)
    await expect(editor.locator('[data-mark="box"]')).toHaveCount(1)
    await still(page)
    await page.screenshot({ path: 'test-results/markup-editor.png', scale: 'css' })
    await editor.getByRole('button', { name: 'Done' }).click()
    await expect(editor).toHaveCount(0)

    // The thumbnail has the marks over it, and the picture as it was under them.
    await expect(waiting.locator('[data-mark]')).toHaveCount(2)
    await still(page)
    await page
      .locator('form')
      .filter({ has: composer(page) })
      .screenshot({ path: 'test-results/markup-composer.png', scale: 'css' })

    // Marking up again goes on from the same marks.
    await waiting.getByRole('img', { name: 'refunds.png' }).dblclick()
    await expect(editor.locator('[data-mark]')).toHaveCount(2)
    await editor.getByRole('button', { name: 'Cancel' }).click()

    // Undo takes the marks back off, as it takes back an image; the composer's own key.
    await composer(page).click()
    await page.keyboard.press('ControlOrMeta+z')
    await expect(waiting.locator('[data-mark]')).toHaveCount(0)
    await page.keyboard.press('ControlOrMeta+Shift+z')
    await expect(waiting.locator('[data-mark]')).toHaveCount(2)

    // Sent, the marks are in the picture the agent reads, and the note is in the words.
    // Held back, with a word, for the moment its marks are still being drawn in after the Redo.
    await expect(async () => {
      await say(page, 'Fix the spacing.')
      await expect(page.getByRole('list', { name: /to send/ })).toHaveCount(0, { timeout: budget.small })
    }).toPass()
    const sent = page.getByRole('article', { name: 'You' }).filter({ hasText: 'Fix the spacing.' })
    await expect(sent.getByText('1: this padding should be 16px')).toBeVisible()
    const saw = page.getByText(/saw images: image\/png \d+ B/).first()
    await expect(saw).toBeAttached()
    await expect(saw).not.toHaveText(new RegExp(`${original.length} B`))
    await expect(page.getByRole('list', { name: /to send/ })).toHaveCount(0)
  } finally {
    await electronApp.close()
  }
})
