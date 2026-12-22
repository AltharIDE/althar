import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, dirname, join } from 'node:path'
import { crc32, deflateSync } from 'node:zlib'

import { test } from '@playwright/test'
import { artifactPath } from '@althar/runtime/artifacts'

import { repository } from '../tests/repository'
import { expect, launch, type Loc, type Win } from './driver/driver'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'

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

const composer = (page: Win) => page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ })

/** A PNG's size, from its header: the original, not a smaller copy. */
const sizeOf = (bytes: Buffer) => ({ width: bytes.readUInt32BE(16), height: bytes.readUInt32BE(20) })

const digestOf = (bytes: Buffer) => createHash('sha256').update(bytes).digest('hex')

/** Waits for a file saved into `into` by name, and takes it, so the same name saved again is seen afresh. */
const taken = async (into: string, name: string) => {
  await expect.poll(() => existsSync(join(into, name))).toBe(true)
  const bytes = readFileSync(join(into, name))
  rmSync(join(into, name))
  return bytes
}

/** The part of the window around `around`, with room. */
const shoot = async (page: Win, around: Loc, path: string, room = 12) => {
  const box = await around.boundingBox()
  if (box === null) throw new Error('Nothing to shoot')
  await page.screenshot({
    path,
    clip: { x: Math.max(0, box.x - room), y: Math.max(0, box.y - room), width: box.width + room * 2, height: box.height + room * 2 },
  })
}

test('saves a picture in a conversation, sent or shown, from the thread and from the lightbox', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1280, 860)
    const into = mkdtempSync(join(tmpdir(), 'althar-save-picture-'))
    await app.saveInto(into)
    await openFirstProject(app, repository(projects))

    // The coordinator: a screenshot the person sends, saved from their own message, its original as they sent it.
    await composer(page).click()
    // Wider than the smaller copy the thread draws it from (1120), so the original and that copy differ.
    const picture = join(home, 'refunds.png')
    writeFileSync(picture, png(1800, 900))
    await composer(page).dropFiles([picture])
    await expect(page.getByRole('list', { name: '1 attachment to send' }).getByRole('img', { name: 'refunds.png' })).toBeVisible()
    await startTask(page, 'Fix the refunds layout', '[lead:finish] [lead:edit]')
    const sent = page.getByRole('button', { name: 'View refunds.png' }).first()
    await sent.scrollIntoViewIfNeeded()
    await expect(sent).toBeVisible()
    await sent.hover()
    const download = page.getByRole('button', { name: 'Download', exact: true }).first()
    await expect(download).toBeVisible()
    await download.hover()
    await page.still()
    await shoot(page, sent, 'test-results/save-picture-sent-light.png', 40)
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
    const offered = await app.savesOffered()
    // Downloads, or the home itself where it has no such folder, as here.
    expect(offered).toHaveLength(2)
    for (const path of offered) {
      expect(basename(path)).toBe('refunds.png')
      expect([home, join(home, 'Downloads')]).toContain(dirname(path))
    }

    // A task's lead shows pictures: each saved from the thread, and from the lightbox, the one showing.
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await say(page, 'Can I see checkout before and after? [lead:show]')
    const round = page.getByRole('article').filter({ hasText: 'Those are the two states.' }).last()
    const before = round.getByRole('button', { name: 'View Checkout before the retry: the payment fails once full size' })
    const after = round.getByRole('button', { name: 'View Checkout after the retry: it goes through full size' })
    await expect(before.getByRole('img')).toBeVisible()
    await before.scrollIntoViewIfNeeded()
    await before.hover()
    // Each picture's own, in their order.
    const downloads = round.getByRole('button', { name: /^Download(ed)?$/ })
    const shownDownload = downloads.first()
    await shownDownload.hover()
    await page.still()
    await shoot(page, before, 'test-results/save-picture-shown-light.png', 44)
    await shownDownload.click()
    const beforeSaved = await taken(into, 'before.png')
    await expect(shownDownload).toHaveAccessibleName('Downloaded')
    expect(sizeOf(beforeSaved).width).toBe(480)
    expect(existsSync(artifactPath(artifacts, digestOf(beforeSaved)))).toBe(true)
    await after.hover()
    await downloads.last().click()
    const afterDigest = digestOf(await taken(into, 'after.png'))

    await before.click()
    const dialog = page.getByRole('dialog')
    await expect(page.getByRole('dialog', { name: 'before.png' })).toBeVisible()
    await page.keyboard.press('ArrowRight')
    await expect(page.getByRole('dialog', { name: 'after.png' })).toBeVisible()
    await dialog.getByRole('button', { name: 'Download', exact: true }).click()
    expect(digestOf(await taken(into, 'after.png'))).toBe(afterDigest)
    await expect(dialog.getByRole('button', { name: 'Downloaded' })).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/save-picture-lightbox-light.png' })
    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)

    // And dark: the same, as it shows there.
    await page.emulate({ colorScheme: 'dark' })
    // Focus went back to the picture that opened the lightbox: off it, so its ring isn't in the shot.
    await page.blur()
    await page.mouse.move(0, 0)
    await before.hover()
    // Downloaded shows a moment, then it is Download again.
    await expect(shownDownload).toHaveAccessibleName('Download')
    await shownDownload.hover()
    await page.still()
    await shoot(page, before, 'test-results/save-picture-shown-dark.png', 44)
    await before.click()
    await expect(dialog.getByRole('button', { name: 'Download', exact: true })).toBeVisible()
    await dialog.getByRole('button', { name: 'Download', exact: true }).hover()
    await page.still()
    await page.screenshot({ path: 'test-results/save-picture-lightbox-dark.png' })
    await page.keyboard.press('Escape')
    await page.emulate({ colorScheme: 'light' })
  } finally {
    await app.close()
  }
})
