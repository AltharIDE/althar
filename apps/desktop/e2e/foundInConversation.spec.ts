import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say } from './driver/flows'

/*
 * Something said to the coordinator, found from Home: the project opens on its
 * conversation, scrolled to the message that holds it. The other half, what a
 * lead said, is search.spec.ts.
 */

test('a message found by a search opens the coordinator’s conversation on it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(projects, 'kestrel'))
    const conversation = page.getByRole('region', { name: 'Conversation' })
    const answered = conversation.getByText('Looked into it: the payment call has no retry')
    await say(page, 'Zebra crossings want stripes [answers-after:1s]')
    await expect(answered.first()).toBeVisible()
    // What comes after leaves it above the view.
    for (const words of ['Why is checkout slow?', 'And refunds?', 'And gift cards?', 'And subscriptions?']) {
      await say(page, `${words} [answers-after:1s]`)
      await expect(conversation.getByText(words)).toBeVisible()
      // Begun before it is over: the next message would else be said into the same turn.
      const stop = page.getByRole('button', { name: /^Interrupt the/ })
      await expect(stop).toBeVisible()
      await expect(stop).toHaveCount(0)
    }
    const found = conversation.getByRole('article', { name: /^You/ }).filter({ hasText: 'Zebra crossings want stripes' })
    await page.still()
    await expect(found).not.toBeInViewport()

    await page.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^Home/ }).click()
    await expect(conversation).toHaveCount(0)
    await page.keyboard.press('ControlOrMeta+k')
    const dialog = page.getByRole('dialog', { name: 'Search' })
    const field = dialog.getByRole('combobox')
    await field.fill('"Zebra crossings')
    await dialog
      .getByRole('option', { name: /Zebra crossings/ })
      .first()
      .waitFor()
    await field.press('Enter')
    await expect(dialog).toHaveCount(0)
    await expect(found).toBeInViewport()
  } finally {
    await app.close()
  }
})
