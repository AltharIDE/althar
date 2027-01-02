import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import type { Loc } from './driver/app'
import { appKind, expect, launch } from './driver/driver'
import { openFirstProject, showPanes, startTask } from './driver/flows'

/*
 * What floats over a thread takes the press: a card's button scrolled under it
 * isn't pressed with it. The native app's wheel over it still scrolls the thread.
 */

const middle = async (part: Loc) => {
  const box = await part.boundingBox()
  if (box === null) throw new Error('not drawn')
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 }
}

test('a press on what floats over a thread presses nothing scrolled under it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(projects))
    await showPanes(page, { conversation: true, board: true })
    for (const title of ['Retry webhook deliveries', 'Move the cache', 'Rate-limit refunds']) await startTask(page, title)
    await page.setSize(880, 600)
    await page.still()

    const project = page.getByRole('heading', { name: 'kestrel', level: 1 }).filter({ visible: true })
    const opens = page.getByRole('button', { name: 'Open task' }).filter({ visible: true })
    const pill = page.getByRole('tablist', { name: 'Conversations' }).filter({ visible: true }).getByRole('tab', { selected: true })
    const latest = page.getByRole('button', { name: /latest/i }).filter({ visible: true })
    const thread = { x: 200, y: 300 }

    /** The cards' buttons' middles, down the thread. */
    const buttons = async () =>
      (await Promise.all((await opens.all()).map((one) => one.boundingBox())))
        // One whose card went between the two reads is no longer drawn.
        .filter((box) => box !== null)
        .map((box) => ({ x: box.x + box.width / 2, y: box.y + box.height / 2 }))
    /** Scrolls the thread until one of its cards' buttons is under `at`: from its start, so there is the rest to scroll by. */
    const under = async (at: { readonly x: number; readonly y: number }) => {
      await page.mouse.move(thread.x, thread.y)
      await page.mouse.wheel(0, -4000)
      await page.still()
      await expect
        .poll(async () => {
          const off = (await buttons()).map((button) => button.y - at.y).toSorted((a, b) => Math.abs(a) - Math.abs(b))[0] ?? 200
          if (Math.abs(off) >= 8) {
            await page.mouse.wheel(0, off)
            await page.still()
          }
          return Math.abs(off)
        })
        .toBeLessThan(8)
      const button = await opens.first().boundingBox()
      expect(button !== null && at.x > button.x && at.x < button.x + button.width).toBe(true)
    }

    // The pill of the project's conversations, which opens its menu.
    await under(await middle(pill))
    await page.screenshot({ path: 'test-results/floating-pill.png' })
    const over = await middle(pill)
    // The wheel over it still scrolls the thread, always in the native app. The pill is beside what scrolls, not in it, so Chromium
    // moves the thread only where it takes the turn for one still going on over it: now and then, so nothing is asked of it.
    if (appKind() === 'native') {
      const from = (await middle(opens.first())).y
      await page.mouse.move(over.x, over.y)
      await page.mouse.wheel(0, 60)
      await expect.poll(async () => Math.round((await middle(opens.first())).y - from)).toBe(-60)
    }
    await under(over)
    await page.mouse.click(over.x, over.y)
    await expect(page.getByRole('option', { name: /Coordinator/ })).toBeVisible()
    await expect(project).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(page.getByRole('option', { name: /Coordinator/ })).toHaveCount(0)

    // The composer's blank edge, between its frame and its words.
    const words = await page
      .getByRole('textbox', { name: /^Tell|^Ask|^Message|^Talk/ })
      .filter({ visible: true })
      .last()
      .boundingBox()
    if (words === null) throw new Error('no composer')
    const edge = { x: words.x + words.width / 2, y: words.y - 5 }
    await under(edge)
    await page.screenshot({ path: 'test-results/floating-composer.png' })
    await page.mouse.click(edge.x, edge.y)
    await page.still()
    await expect(project).toBeVisible()

    // A hover card, of what a message says, over the button it covers.
    const tick = page
      .getByRole('navigation', { name: 'Conversation navigation' })
      .getByRole('button', { name: /^Go to message 1/ })
      .filter({ visible: true })
    const at = await middle(tick)
    const card = page.getByRole('tooltip').filter({ visible: true }).first()
    await page.mouse.move(at.x, at.y)
    await expect(card).toBeVisible()
    const said = await middle(card)
    await under(said)
    await page.mouse.move(at.x, at.y)
    await expect(card).toBeVisible()
    await page.mouse.move(said.x, said.y, { steps: 6 })
    await expect(card).toBeVisible()
    await page.screenshot({ path: 'test-results/floating-card.png' })
    await page.mouse.click(said.x, said.y)
    await page.still()
    await expect(project).toBeVisible()

    // Back to the latest, over a card's button.
    const jump = await middle(latest)
    await under(jump)
    await page.screenshot({ path: 'test-results/floating-latest.png' })
    await page.mouse.click(jump.x, jump.y)
    await expect(latest).toHaveCount(0)
    await expect(project).toBeVisible()
  } finally {
    await app.close()
  }
})
