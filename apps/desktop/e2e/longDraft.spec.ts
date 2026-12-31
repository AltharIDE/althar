import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, type Locator, type Page, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { seedTurns } from './longThread'
import { launch, openFirstProject, say, shown, still } from './support'

/*
 * A draft of several lines under a long thread, which is drawn in part: each key in it, and each line more or less, leaves
 * the thread where it was. Only a browser lays out the two in one column, so jsdom can't show it.
 */

const TURNS = 60

const DRAFT = Array.from({ length: 6 }, (_, i) => `${i + 1}. Check batch ${i + 1} against the ledger.`).join('\n')

/** Two frames on, so what a key moved has been drawn and heard. */
const drawn = (page: Page) => page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))))

/** The thread's scroller: how far down it is, and how far from its end; moved up by `up` px first. */
const place = (thread: Locator, up = 0) =>
  thread.evaluate((element, up) => {
    let box = element.parentElement!
    while (!/(auto|scroll)/.test(getComputedStyle(box).overflowY)) box = box.parentElement!
    if (up > 0) box.scrollTop -= up
    return { top: box.scrollTop, toEnd: box.scrollHeight - box.clientHeight - box.scrollTop }
  }, up)

test('writing a long draft leaves the thread at its end, or where the person scrolled it to', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-long-draft-'))
  let app = await launch(home)
  await openFirstProject(app.electronApp, app.page, repository(home))
  await say(app.page, 'Hello [answers-after:1s]')
  // Answered, so it is in the store.
  await expect(
    app.page.getByRole('region', { name: 'Conversation' }).getByText('Looked into it: the payment call has no retry'),
  ).toHaveCount(1)
  await app.electronApp.close()
  seedTurns(home, TURNS)
  app = await launch(home)
  const { page } = app
  try {
    await page.getByRole('navigation', { name: 'Projects' }).getByText('kestrel').click()
    const thread = page.locator('section[data-arrivals]').filter({ visible: true }).first()
    await expect(thread.getByText(`History turn ${TURNS}`, { exact: true })).toBeVisible()
    await still(page)
    const field = page.getByRole('textbox', { name: /^Tell .* something/ })
    const latest = shown(page, 'Latest', { exact: true })
    await field.fill(DRAFT)
    await expect.poll(async () => (await place(thread)).toEnd).toBeLessThan(1)
    // Typed, deleted, a line more, a line less, undone.
    for (const key of ['a', 'b', 'Backspace', 'Shift+Enter', 'c', 'Backspace', 'Backspace', 'ControlOrMeta+z']) {
      await field.press(key)
      await drawn(page)
      expect((await place(thread)).toEnd, `after ${key}, at the end`).toBeLessThan(1)
    }
    await expect(latest).toHaveCount(0)

    const { top } = await place(thread, 400)
    await expect(latest).toBeVisible()
    for (const key of ['d', 'Shift+Enter', 'Backspace', 'Backspace', 'ControlOrMeta+z']) {
      await field.press(key)
      await drawn(page)
      expect(Math.abs((await place(thread)).top - top), `after ${key}, scrolled up`).toBeLessThan(1)
    }
  } finally {
    await app.electronApp.close()
  }
})
