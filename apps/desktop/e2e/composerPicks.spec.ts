import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, type Page, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { launch, openFirstProject, still } from './support'

/*
 * The composer's `/` in a real window, against the real runtime (DEV-276): before the coordinator's agent has started,
 * typing `/` mid-sentence lists the skills in the folders it reads, from what the runtime finds there and never asking
 * the agent, and says it hasn't started yet; one taken is a chip in the words. The screenshots it takes are this
 * change's evidence (test-results/composer-picks-*.png), in light and in dark.
 */

const skill = (folder: string, name: string, description: string) => {
  mkdirSync(join(folder, name), { recursive: true })
  writeFileSync(join(folder, name, 'SKILL.md'), `---\nname: ${name}\ndescription: ${description}\n---\n\nDo it.\n`)
}

/** The composer, with its list where it is open: the window cut to them, at 1×. */
const shoot = async (page: Page, name: string) => {
  await still(page)
  const list = page.getByRole('listbox', { name: 'Commands' })
  const boxes = [
    await page.getByRole('textbox', { name: /^Tell .* something/ }).boundingBox(),
    (await list.count()) > 0 ? await list.boundingBox() : null,
  ].filter((one) => one !== null)
  const top = Math.min(...boxes.map((one) => one.y)) - 24
  const bottom = Math.max(...boxes.map((one) => one.y + one.height)) + 56
  const left = Math.min(...boxes.map((one) => one.x)) - 32
  const right = Math.max(...boxes.map((one) => one.x + one.width)) + 32
  await page.screenshot({
    path: `test-results/composer-picks-${name}.png`,
    scale: 'css',
    clip: { x: Math.max(0, left), y: Math.max(0, top), width: right - Math.max(0, left), height: bottom - Math.max(0, top) },
  })
}

test('lists the skills in its agent’s folders before it starts, and puts one taken in the words as a chip', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  // The person's skills, where each agent reads them: none of this computer's own.
  for (const folder of [join(home, '.claude', 'skills'), join(home, '.agents', 'skills')]) {
    skill(folder, 'review', 'Review the change on this branch for bugs and missed cases')
    skill(folder, 'release-notes', 'Draft the release notes from merged pull requests')
  }
  const { electronApp, page } = await launch(home, { CLAUDE_CONFIG_DIR: join(home, '.claude'), CODEX_HOME: join(home, '.codex') })
  try {
    await openFirstProject(electronApp, page, repository(projects))
    const box = page.getByRole('textbox', { name: /^Tell .* something/ })
    await box.click()
    await box.pressSequentially('Before you push, run /')
    const list = page.getByRole('listbox', { name: 'Commands' })
    await expect(list.getByRole('option', { name: /\/review/ })).toBeVisible()
    await expect(list.getByRole('option', { name: /\/release-notes/ })).toBeVisible()
    await expect(page.getByText(/hasn’t started yet\. These are the skills in your folders\./)).toBeVisible()
    await shoot(page, 'open-light')

    // Taken by the keys: a chip in the words, and the person writes on.
    await box.pressSequentially('rev')
    await box.press('Enter')
    await expect(box).toHaveValue('Before you push, run /review ')
    await expect(list).toHaveCount(0)
    await box.pressSequentially('on the change')
    await shoot(page, 'chip-light')

    await page.emulateMedia({ colorScheme: 'dark' })
    await shoot(page, 'chip-dark')
    await box.press('End')
    await box.pressSequentially(', then /')
    await expect(list.getByRole('option', { name: /\/release-notes/ })).toBeVisible()
    await shoot(page, 'open-dark')
  } finally {
    await electronApp.close()
  }
})
