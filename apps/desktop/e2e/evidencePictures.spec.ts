import { createHash } from 'node:crypto'
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, test } from '@playwright/test'
import { artifactPath } from '@althar/runtime/artifacts'

import { repository } from '../tests/repository'
import { launch, openFirstProject, startTask } from './support'

/*
 * How the window serves the pictures an agent hands: from the artifact store at an address of its own, each at its size, and
 * a recording's GIF decoded for its poster while its animation is served unchanged. On Electron's own driver, as it reads the
 * page's pictures and its protocol; evidence.spec.ts has what the person sees of them.
 */

test('serves a screenshot at its size, and a GIF its poster is drawn of, from the artifact store', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const { electronApp, page } = await launch(home)
  try {
    await openFirstProject(electronApp, page, repository(projects))
    await startTask(page, 'Add a retry to checkout', '[lead:finish] [lead:edit] [lead:evidence]')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()

    // A ready task opens on what it made: what it is at the top, then how it looks, then what it checked.
    await expect(page.getByRole('heading', { name: 'What changed', level: 2 })).toBeVisible()
    await expect(page.getByText('Checkout retries once when the payment call fails')).toBeVisible()
    await expect(page.getByRole('heading', { name: /^What it looks like/, level: 2 })).toBeVisible()
    const shot = page.getByRole('button', { name: /View The retry button after a failed checkout full size/ }).getByRole('img')
    await expect.poll(() => shot.evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(480)
    expect(await shot.getAttribute('src')).toMatch(/^althar-picture:\/\/shot\/[0-9a-f]{64}\?w=1120$/)
    // Its screenshot opens full size.
    await page.getByRole('button', { name: /View The retry button after a failed checkout full size/ }).click()
    const dialog = page.getByRole('dialog')
    await expect.poll(() => dialog.getByRole('img').evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(480)
    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)

    // The app's own CSP and image protocol permit decoding a GIF poster, while serving its original animation unchanged.
    const gif = readFileSync(new URL('../../../packages/ui/src/fixtures/thread/recording.gif', import.meta.url))
    const digest = createHash('sha256').update(gif).digest('hex')
    const keptGif = artifactPath(join(home, 'profile', 'artifacts'), digest)
    mkdirSync(join(keptGif, '..'), { recursive: true })
    writeFileSync(keptGif, gif)
    const poster = await page.evaluate(async (url) => {
      const response = await fetch(url)
      const type = response.headers.get('content-type')
      const bitmap = await createImageBitmap(await response.blob())
      try {
        const canvas = new OffscreenCanvas(bitmap.width, bitmap.height)
        canvas.getContext('2d')?.drawImage(bitmap, 0, 0)
        const still = await canvas.convertToBlob({ type: 'image/png' })
        return { type, width: bitmap.width, height: bitmap.height, poster: still.type }
      } finally {
        bitmap.close()
      }
    }, `althar-picture://shot/${digest}`)
    expect(poster).toEqual({ type: 'image/gif', width: 240, height: 100, poster: 'image/png' })
  } finally {
    await electronApp.close()
  }
})
