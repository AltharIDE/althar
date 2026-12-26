import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { askAboutMore, openMadeProject, pastTheTour, say, startTask } from './driver/flows'

test('a round with nothing to say opens each time it is pressed', async () => {
  test.setTimeout(900_000)
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  repository(projects)
  const app = await launch(home)
  const page = app.window
  let missed = 0
  try {
    await pastTheTour(page)
    await page.getByRole('button', { name: /^Continue/ }).click()
    const found = page.getByRole('list', { name: 'Repositories for the project' })
    await found.getByRole('checkbox', { name: /kestrel/ }).click()
    await page.getByRole('button', { name: /Make the project/ }).click()
    await openMadeProject(page)
    await askAboutMore(page)
    await startTask(page, 'Add a retry to the checkout call')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await expect(page.getByText(/Checkout retries once when the payment call fails/).first()).toBeVisible()
    await say(page, 'hello')
    await expect(page.getByText('Hello', { exact: true })).toBeVisible()
    const folds = page.getByRole('button', { name: /[Ww]orked (for )?\d/ })
    for (let n = 0; n < 40; n++) {
      const before = await folds.count()
      await say(page, 'updates')
      await expect(folds).toHaveCount(before + 1)
      await expect(folds.last()).toHaveAttribute('aria-expanded', 'false')
      const where = await folds.last().boundingBox()
      await folds.last().click()
      const seen: Array<string> = []
      const from = Date.now()
      while (Date.now() - from < 3000 && !(seen.at(-1)?.startsWith('true') ?? false)) {
        const box = await folds.last().boundingBox()
        const count = await folds.count()
        seen.push(`${await folds.last().getAttribute('aria-expanded')} ${Date.now() - from} ${count} ${JSON.stringify(box)}`)
      }
      const opened = seen.at(-1)?.startsWith('true') === true
      console.log('FOLD', n, opened, JSON.stringify(where), opened ? '' : [seen[0], seen[1], seen.at(-1)].join(' | '))
      if (!opened) {
        missed++
        await page.screenshot({ path: `test-results/fold-${n}.png` })
        await folds.last().click()
        await new Promise((done) => setTimeout(done, 500))
        console.log('FOLD again', n, await folds.last().getAttribute('aria-expanded'))
      }
    }
    console.log('FOLD missed', missed)
    expect(missed).toBe(0)
  } finally {
    await app.close()
  }
})
