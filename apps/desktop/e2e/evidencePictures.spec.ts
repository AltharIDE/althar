import { createHash } from 'node:crypto'
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'
import { artifactPath } from '@althar/runtime/artifacts'
import sharp from 'sharp'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, startTask } from './driver/flows'
import { pictureAt } from './driver/served'

/*
 * How the window serves the pictures an agent hands: from the artifact store at an address of its own, each at its size, and
 * a recording's GIF decoded for its poster while its animation is served unchanged. evidence.spec.ts has
 * what the person sees of them.
 */

test('serves a screenshot at its size, and a GIF its poster is drawn of, from the artifact store', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const { window: page } = app
  try {
    await openFirstProject(app, repository(projects))
    await startTask(page, 'Add a retry to checkout', '[lead:finish] [lead:edit] [lead:evidence]')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()

    // A ready task opens on what it made: what it is at the top, then how it looks, then what it checked.
    await expect(page.getByRole('heading', { name: 'What changed', level: 2 })).toBeVisible()
    await expect(page.getByText('Checkout retries once when the payment call fails')).toBeVisible()
    await expect(page.getByRole('heading', { name: /^What it looks like/i, level: 2 })).toBeVisible()
    const shot = page.getByRole('button', { name: /View The retry button after a failed checkout full size/ }).getByRole('img')
    await expect.poll(async () => (await shot.picture())?.width).toBe(480)
    expect((await shot.picture())?.address).toMatch(/^althar-picture:\/\/shot\/[0-9a-f]{64}\?w=1120$/)
    // Its screenshot opens full size.
    await page.getByRole('button', { name: /View The retry button after a failed checkout full size/ }).click()
    const dialog = page.getByRole('dialog')
    await expect.poll(async () => (await dialog.getByRole('img').picture())?.width).toBe(480)
    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)

    // The app's own CSP and image protocol permit decoding a GIF poster, while serving its original animation unchanged.
    const gif = readFileSync(new URL('../../../packages/ui/src/fixtures/thread/recording.gif', import.meta.url))
    const digest = createHash('sha256').update(gif).digest('hex')
    const keptGif = artifactPath(join(home, 'profile', 'artifacts'), digest)
    mkdirSync(join(keptGif, '..'), { recursive: true })
    writeFileSync(keptGif, gif)
    const { type, width, height, bytes, still } = await pictureAt(app, `althar-picture://shot/${digest}`)
    const poster = (await sharp(still).metadata()).format
    expect({ type, width, height, poster }).toEqual({ type: 'image/gif', width: 240, height: 100, poster: 'png' })
    expect(bytes.equals(gif)).toBe(true)
    // The poster is the animation's first frame, whole.
    const pixels = (from: Buffer) => sharp(from).ensureAlpha().raw().toBuffer()
    expect((await pixels(still)).equals(await pixels(gif))).toBe(true)
  } finally {
    await app.close()
  }
})
