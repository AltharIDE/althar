import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch, type Loc } from './driver/driver'
import { backToWork, openFirstProject, projectSettings } from './driver/flows'
import { answered } from './driver/internals'

/*
 * A repository's setup changed in the project's settings, in a real window
 * (ADR-080): opened from Running's list into the steps of a task's folder,
 * a line added to each where it goes and kept as the person leaves it, still
 * there once the window reads the project afresh, and an edit the runtime
 * refuses said in a line and put back as it was. The screenshots are this
 * change's own evidence (test-results/setups-*.png).
 */

/** These lines, in this order, as the section lists them. */
const listed = async (section: Loc, lines: ReadonlyArray<string>) => {
  const code = section.getByRole('code')
  await expect(code).toHaveCount(lines.length)
  for (const [at, line] of lines.entries()) await expect(code.nth(at)).toHaveText(line)
}

test('changes a repository’s setup in Running: kept, read back, and a refused edit put back', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(projects))
    await projectSettings(page, 'Running')
    const open = async () => {
      await page
        .getByRole('list', { name: 'Setup and teardown' })
        .getByRole('button', { name: /^kestrel/ })
        .click()
      await expect(page.getByRole('main').getByRole('heading', { name: 'kestrel', exact: true })).toBeVisible()
    }
    await expect(page.getByRole('list', { name: 'Setup and teardown' })).toContainText('Nothing to set up')
    await open()
    const setup = page.getByRole('main')
    const commands = page.getByRole('region', { name: 'Then it runs, in order' })
    const files = page.getByRole('region', { name: 'Copied in from your checkout' })
    await expect(page.getByText('An agent records one as it first sets a task up')).toBeVisible()
    await page.still()
    await setup.screenshot({ path: '../../test-results/setups-empty.png' })

    const kept4 = await answered(app, 'SetRepository', 4)

    // Each line goes in with Enter, and the field stays open for the next; Escape leaves it.
    await commands.getByRole('button', { name: 'Add a command' }).click()
    const command = commands.getByRole('textbox', { name: 'Add a command' })
    await command.fill('bun install --frozen-lockfile')
    await command.press('Enter')
    await command.fill('bunx playwright install chromium')
    await command.press('Enter')
    await command.press('Escape')
    await files.getByRole('button', { name: 'Add a file' }).click()
    const file = files.getByRole('textbox', { name: 'Add a file' })
    await file.fill('.env')
    await file.press('Enter')
    await file.fill('.env.local')
    await file.press('Enter')
    await file.press('Escape')
    const kept = async () => {
      await listed(commands, ['bun install --frozen-lockfile', 'bunx playwright install chromium'])
      await listed(files, ['.env', '.env.local'])
    }
    await kept()
    await expect(page.getByText('Yours: an agent asks before it changes it')).toBeVisible()

    // A reload follows every successful reply, rather than just their optimistic values in the window.
    await kept4()

    // Away to the work and back, then read afresh: the window starts over and asks the runtime.
    await backToWork(page)
    await projectSettings(page, 'Running')
    await expect(page.getByRole('list', { name: 'Setup and teardown' })).toContainText('2 commands · 2 files copied')
    await open()
    await kept()
    await page.reload()
    await projectSettings(page, 'Running')
    await open()
    await kept()
    await page.still()
    await setup.screenshot({ path: '../../test-results/setups-kept.png' })

    // A file outside the repository is refused, said, and the lines go back to what was kept, the field open for another.
    await files.getByRole('button', { name: 'Add a file' }).click()
    await file.fill('../secrets.env')
    await file.press('Enter')
    await expect(page.getByRole('alert')).toBeVisible()
    await listed(files, ['.env', '.env.local'])
    await expect(file).toBeFocused()
    await file.press('Escape')
    await expect(file).toHaveCount(0)
    await page.still()
    await setup.screenshot({ path: '../../test-results/setups-refused.png' })
  } finally {
    await app.close()
  }
})
