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
    const lines = page.getByRole('button', { name: /[Ww]ork(ed|ing) (for )?\d/ })
    const copies = page.getByRole('button', { name: 'Copy' })
    const yours = page.getByRole('button', { name: /^Undo from here/ })
    for (let n = 0; n < 25; n++) {
      const before = await folds.count()
      const from = Date.now()
      const seen: Array<string> = []
      const sent = say(page, 'updates').then(() => Date.now() - from)
      while (Date.now() - from < 5000) {
        const at = Date.now() - from
        const now = [await folds.count(), await lines.count(), await copies.count(), await yours.count()].join(' ')
        if (seen.at(-1)?.split(' @')[0] !== now) seen.push(`${now} @${at}`)
      }
      console.log('FOLD', n, 'from', before, 'sent', await sent, seen.join(' | '))
      if ((await folds.count()) !== before + 1) missed++
    }
    console.log('FOLD missed', missed)
    expect(missed).toBe(0)
  } finally {
    await app.close()
  }
})
