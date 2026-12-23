import { execFileSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'

// A question's choice has the keys as it opens, and keeps them: a letter there isn't the task's.
test('a letter pressed on a question’s choice leaves the task as it shows', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await startTask(page, 'Cache the rates', '[lead:ask] [lead:commit] [lead:finish]')
    await page.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^Home/ }).click()
    const asked = page.getByRole('region', { name: 'Needs you' }).getByRole('article', { name: 'Which database should the cache use?' })
    await asked.getByRole('button', { name: 'Answer' }).click()
    await expect(page.getByRole('radio', { name: 'Postgres' })).toBeFocused()
    await page.keyboard.press('o')
    await page.keyboard.press('2')
    await expect(page.getByRole('radio', { name: 'SQLite' })).toBeChecked()
    await expect(page.getByRole('radio', { name: /^Conversation/ })).toBeChecked()
  } finally {
    await app.close()
  }
})

test('the Run list opens a terminal', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  writeFileSync(join(repo, 'package.json'), JSON.stringify({ name: 'kestrel', private: true, scripts: { dev: 'node serve.cjs' } }))
  execFileSync('git', ['add', '.'], { cwd: repo })
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=t@althar.test', 'commit', '-q', '-m', 'Something to run'], { cwd: repo })
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repo)
    await page.getByRole('button', { name: 'Run', exact: true }).click()
    await page.getByRole('dialog', { name: 'What it runs' }).getByRole('button', { name: 'Open a terminal' }).click()
    await expect(page.getByRole('button', { name: 'Lower' })).toBeVisible()
  } finally {
    await app.close()
  }
})

test('Tab reaches a review’s line in the conversation, and goes round inside the changes', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await say(page, 'Add a retry to the checkout call. [coordinator:plan] [lead:finish] [lead:edit] [review:findings]')
    await page.getByRole('button', { name: 'Start now' }).click()
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    // Its line comes after the Copy of what the lead said before it.
    await page.getByRole('button', { name: 'Copy', exact: true }).first().focus()
    await page.keyboard.press('Tab')
    await expect(page.getByRole('button', { name: /^Review.*1 finding/ }).first()).toBeFocused()
    await page.blur()

    await page.keyboard.press('ControlOrMeta+d')
    const changes = page.getByRole('dialog', { name: 'Changes' })
    await expect(changes).toBeVisible()
    // Round more than once, and still in it: its own keys are heard.
    for (let i = 0; i < 12; i++) await page.keyboard.press('Tab')
    await page.keyboard.press('j')
    await expect(changes.getByRole('button', { name: /^settled\.txt/ })).toHaveAttribute('aria-current', 'true')
    await page.keyboard.press('Escape')
    await expect(changes).toHaveCount(0)
  } finally {
    await app.close()
  }
})

test('the settings keep the keys where they are as a page opens in place of another', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await page.getByRole('button', { name: /^Althar settings/ }).click()
    await page.getByRole('button', { name: /^All settings/ }).click()
    await expect(page.getByRole('dialog')).toHaveCount(0)
    const settings = page.getByRole('navigation', { name: 'Settings', exact: true })
    await settings.getByRole('button', { name: 'Computers', exact: true }).press('Enter')
    // A computer opens in place of all of them: its name has the focus, and Tab goes on from there.
    await page.getByRole('button', { name: /^This (computer|Mac|PC) Keeps your projects/ }).press('Enter')
    await expect(page.getByRole('heading', { name: /^This (computer|Mac|PC)$/, level: 2 })).toBeFocused()
    await page.keyboard.press('Tab')
    await expect(page.getByRole('slider', { name: 'Agents at once' }).first()).toBeFocused()
    // What opens a page from beside it keeps the focus.
    const quick = page.getByRole('button', { name: /^Notifications When you’re away/ })
    await quick.press('Enter')
    await expect(page.getByRole('heading', { name: 'Notifications', level: 1 })).toBeVisible()
    await expect(quick).toBeFocused()
    // A form that is kept goes with its Save: Tab goes on to what comes after it, not to the Reset its row gained.
    await settings.getByRole('button', { name: 'Tasks', exact: true }).press('Enter')
    await page.getByRole('button', { name: 'Tune', exact: true }).first().press('Enter')
    await page.getByRole('button', { name: 'Choose a model', exact: true }).first().press('Enter')
    await page.getByRole('button', { name: 'Save', exact: true }).press('Enter')
    await expect(page.getByRole('button', { name: 'Save', exact: true })).toHaveCount(0)
    await expect(page.getByRole('button', { name: 'Reset', exact: true })).toBeVisible()
    await page.keyboard.press('Tab')
    await expect(page.getByRole('button', { name: 'More about change' })).toBeFocused()
  } finally {
    await app.close()
  }
})
