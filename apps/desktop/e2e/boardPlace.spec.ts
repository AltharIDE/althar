import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, planTask, showPanes, startTask } from './driver/flows'

/** More than a lane of the window below has room for. */
const TITLES = ['Fix the retry', 'Name the queue', 'Sort the list', 'Trim the log', 'Split the page', 'Move the button']

test('a board longer than its window keeps the coordinator’s composer under it, and its lane where it was behind a task and another tab', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  const height = 700
  try {
    await page.setSize(1200, height)
    await openFirstProject(app, repository(home))
    for (const title of TITLES) await startTask(page, title)
    await showPanes(page, { conversation: false, board: true })
    await expect(page.getByRole('button', { name: `${TITLES.length} need you` })).toBeVisible()

    const composer = await page.getByRole('textbox', { name: /^Tell .* something/ }).boundingBox()
    expect(composer).not.toBeNull()
    expect(composer!.y + composer!.height).toBeLessThan(height)

    const card = page.getByRole('region', { name: 'The project’s work' }).getByRole('button', { name: TITLES[3]!, exact: true })
    const top = async () => Math.round((await card.boundingBox())!.y)
    const first = await top()
    const at = (await card.boundingBox())!
    await page.mouse.move(at.x + 30, at.y + 5)
    await page.mouse.wheel(0, 120)
    await expect.poll(top).toBe(first - 120)

    await card.click()
    await page.getByRole('button', { name: /^Back to / }).click()
    await expect.poll(top).toBe(first - 120)

    const tabs = page.getByRole('navigation', { name: 'Projects' })
    await tabs.getByRole('button', { name: /^Home/ }).click()
    await expect(card).toHaveCount(0)
    await tabs.getByRole('button', { name: /^kestrel/ }).click()
    await expect.poll(top).toBe(first - 120)

    // Another of the project's views takes its place, and it starts over.
    const views = page.getByRole('radiogroup', { name: 'View' })
    await views.getByRole('radio', { name: /^Artifacts/ }).click()
    await views.getByRole('radio', { name: 'Tasks' }).click()
    await expect.poll(top).toBe(first)
  } finally {
    await app.close()
  }
})

test('a plan dragged to the edge of a line longer than its lane scrolls it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1200, 560, { below: true })
    await openFirstProject(app, repository(home))
    const plan = (title: string) =>
      page.getByRole('region', { name: 'The project’s work' }).getByRole('button', { name: title, exact: true })
    for (const title of TITLES) {
      await planTask(page, title)
      await expect(plan(title)).toBeVisible()
    }
    await showPanes(page, { conversation: false, board: true })

    const last = async () => (await plan(TITLES.at(-1)!).boundingBox())!.y
    const before = await last()
    const from = (await plan(TITLES[1]!).boundingBox())!
    const composer = (await page.getByRole('textbox', { name: /^Tell .* something/ }).boundingBox())!
    const x = from.x + 30
    await page.mouse.move(x, from.y + 5)
    await page.mouse.down()
    await page.mouse.move(x, from.y + 60, { steps: 5 })
    await page.mouse.move(x, composer.y - 30, { steps: 5 })
    // The others give way by a row at most: the rest is the lane's scrolling.
    await expect.poll(last).toBeLessThan(before - 100)
    await page.keyboard.press('Escape')
    await page.mouse.up()
  } finally {
    await app.close()
  }
})
