import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { crc32, deflateSync } from 'node:zlib'

import { type ElectronApplication, expect, type Locator, type Page, test } from '@playwright/test'
import { artifactPath } from '@althar/runtime/artifacts'

import { repository } from '../tests/repository'
import { launch, openFirstProject, say, startTask, still, toConversation } from './support'

/*
 * Pictures in a conversation saved on this computer, in a real window with
 * the fake agents: a screenshot the person sends the coordinator, and the
 * pictures a lead shows in its task's thread (`[lead:show]`). Each offers
 * Download as the pointer comes over it, and in the lightbox beside its
 * name; the save dialog offers the picture's own name in Downloads, and what
 * is written is the full-size original. The screenshots it takes, light and
 * dark, are this change's own evidence (test-results/save-picture-*.png).
 */

/** A real PNG, a gradient, so the window draws it: the signature, its header, its rows deflated, and its end. */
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

/** Holds a file over the composer, then drops it there, as from the Finder. */
const drop = async (page: Page, target: Locator, file: { readonly name: string; readonly bytes: Buffer }) => {
  const dataTransfer = await page.evaluateHandle(
    (given) => {
      const transfer = new DataTransfer()
      transfer.items.add(new File([Uint8Array.from(atob(given.base64), (char) => char.charCodeAt(0))], given.name, { type: 'image/png' }))
      return transfer
    },
    { name: file.name, base64: file.bytes.toString('base64') },
  )
  await target.dispatchEvent('dragenter', { dataTransfer })
  await target.dispatchEvent('drop', { dataTransfer })
}

const composer = (page: Page) => page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ })

/** The system's save dialog, answered with the name it offered, in a folder of the test's; where it offered it is kept. */
const savingInto = async (electronApp: ElectronApplication) => {
  const into = mkdtempSync(join(tmpdir(), 'althar-save-picture-'))
  await electronApp.evaluate(({ app, dialog }, folder) => {
    const offered: Array<string> = []
    ;(globalThis as { offered?: Array<string> }).offered = offered
    dialog.showSaveDialog = (async (_window: unknown, options: Electron.SaveDialogOptions) => {
      offered.push(options.defaultPath ?? '')
      const name = (options.defaultPath ?? 'download').split(/[\\/]/).at(-1) ?? 'download'
      return { canceled: false, filePath: `${folder}/${name}` }
    }) as never
    return app.getPath('downloads')
  }, into)
  return into
}

const offered = (electronApp: ElectronApplication) => electronApp.evaluate(() => (globalThis as { offered?: Array<string> }).offered ?? [])

/** A PNG's size, from its header: the original, not a smaller copy. */
const sizeOf = (bytes: Buffer) => ({ width: bytes.readUInt32BE(16), height: bytes.readUInt32BE(20) })

const digestOf = (bytes: Buffer) => createHash('sha256').update(bytes).digest('hex')

/** The digest a picture in the thread is drawn by, from the address of its smaller copy: the original's, as the store keeps it. */
const digestShown = async (picture: Locator) => /shot\/([0-9a-f]{64})/.exec((await picture.getAttribute('src')) ?? '')?.[1]

/** Waits for a file saved into `into` by name, and takes it, so the same name saved again is seen afresh. */
const taken = async (into: string, name: string) => {
  await expect.poll(() => existsSync(join(into, name))).toBe(true)
  const bytes = readFileSync(join(into, name))
  rmSync(join(into, name))
  return bytes
}

/** The part of the window around `around`, at 1×, with room. */
const shoot = async (page: Page, around: Locator, path: string, room = 12) => {
  const box = await around.boundingBox()
  if (box === null) throw new Error('Nothing to shoot')
  await page.screenshot({
    path,
    scale: 'css',
    clip: { x: Math.max(0, box.x - room), y: Math.max(0, box.y - room), width: box.width + room * 2, height: box.height + room * 2 },
  })
}

test('saves a picture in a conversation, sent or shown, from the thread and from the lightbox', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const { electronApp, page } = await launch(home)
  try {
    await electronApp.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]?.setSize(1280, 860))
    const into = await savingInto(electronApp)
    await openFirstProject(electronApp, page, repository(projects))

    // The coordinator: a screenshot the person sends, saved from their own message, its original as they sent it.
    await composer(page).click()
    // Wider than the smaller copy the thread draws it from (1120), so the original and that copy differ.
    await drop(page, composer(page), { name: 'refunds.png', bytes: png(1800, 900) })
    await expect(page.getByRole('list', { name: '1 attachment to send' }).getByRole('img', { name: 'refunds.png' })).toBeVisible()
    await startTask(page, 'Fix the refunds layout', '[lead:finish] [lead:edit]')
    const sent = page.getByRole('button', { name: 'View refunds.png' }).first()
    await expect(sent).toBeVisible()
    const chip = sent.locator('xpath=..')
    await chip.hover()
    const download = chip.getByRole('button', { name: 'Download', exact: true })
    await expect(download).toBeVisible()
    await download.hover()
    await still(page)
    await shoot(page, chip, 'test-results/save-picture-sent-light.png', 40)
    await download.click()
    const artifacts = join(home, 'profile', 'artifacts')
    const fromThread = await taken(into, 'refunds.png')
    expect(sizeOf(fromThread)).toEqual({ width: 1800, height: 900 })
    // What was saved is the original the store keeps, byte for byte.
    expect(existsSync(artifactPath(artifacts, digestOf(fromThread)))).toBe(true)
    // And from the lightbox, the same.
    await sent.click()
    await page.getByRole('dialog').getByRole('button', { name: 'Download', exact: true }).click()
    expect(digestOf(await taken(into, 'refunds.png'))).toBe(digestOf(fromThread))
    await page.keyboard.press('Escape')
    const downloads = await electronApp.evaluate(({ app }) => app.getPath('downloads'))
    expect(await offered(electronApp)).toEqual([join(downloads, 'refunds.png'), join(downloads, 'refunds.png')])

    // A task's lead shows pictures: each saved from the thread, and from the lightbox, the one showing.
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await say(page, 'Can I see checkout before and after? [lead:show]')
    const round = page.getByRole('article').filter({ hasText: 'Those are the two states.' }).last()
    const before = round.getByRole('button', { name: 'View Checkout before the retry: the payment fails once full size' })
    await expect.poll(() => before.getByRole('img').evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(480)
    const figure = before.locator('xpath=ancestor::figure[1]')
    await round.scrollIntoViewIfNeeded()
    await figure.hover()
    const shownDownload = figure.getByRole('button', { name: 'Download', exact: true })
    await shownDownload.hover()
    await still(page)
    await shoot(page, figure.locator('xpath=..'), 'test-results/save-picture-shown-light.png', 44)
    await shownDownload.click()
    const beforeSaved = await taken(into, 'before.png')
    await expect(figure.getByRole('button', { name: 'Downloaded' })).toBeVisible()
    expect(digestOf(beforeSaved)).toBe(await digestShown(before.getByRole('img')))
    // Read before the lightbox opens: the thread behind it is hidden from assistive technology meanwhile.
    const afterDigest = await digestShown(
      round.getByRole('button', { name: 'View Checkout after the retry: it goes through full size' }).getByRole('img'),
    )

    await before.click()
    const dialog = page.getByRole('dialog')
    await expect(page.getByRole('dialog', { name: 'before.png' })).toBeVisible()
    await page.keyboard.press('ArrowRight')
    await expect(page.getByRole('dialog', { name: 'after.png' })).toBeVisible()
    await dialog.getByRole('button', { name: 'Download', exact: true }).click()
    expect(digestOf(await taken(into, 'after.png'))).toBe(afterDigest)
    await expect(dialog.getByRole('button', { name: 'Downloaded' })).toBeVisible()
    await still(page)
    await page.screenshot({ path: 'test-results/save-picture-lightbox-light.png', scale: 'css' })
    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)

    // And dark: the same, as it shows there.
    await page.emulateMedia({ colorScheme: 'dark' })
    // Focus went back to the picture that opened the lightbox: off it, so its ring isn't in the shot.
    await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur())
    await page.mouse.move(0, 0)
    await figure.hover()
    // Downloaded shows a moment, then it is Download again.
    await expect(shownDownload).toBeVisible()
    await shownDownload.hover()
    await still(page)
    await shoot(page, figure.locator('xpath=..'), 'test-results/save-picture-shown-dark.png', 44)
    await before.click()
    await expect(dialog.getByRole('button', { name: 'Download', exact: true })).toBeVisible()
    await dialog.getByRole('button', { name: 'Download', exact: true }).hover()
    await still(page)
    await page.screenshot({ path: 'test-results/save-picture-lightbox-dark.png', scale: 'css' })
    await page.keyboard.press('Escape')
    await page.emulateMedia({ colorScheme: 'light' })
  } finally {
    await electronApp.close()
  }
})
