import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, shown, startTask } from './driver/flows'

/*
 * An agent's question (DEV-13), as the person meets it: a task's lead asks
 * which database to use, and its step waits on the person. The question is
 * on the home, calm: what it asks, and Answer. Althar's runtime goes down
 * and comes back in the middle, and the question is still there. Answer
 * takes the person to it in the task, where it is answered from the
 * keyboard; the lead is started again with the answer and carries its step
 * on. The lead is the fake agent, which asks for `[lead:ask]` and
 * reports its step for `[lead:finish]`.
 */

const shots = process.env.ALTHAR_SHOTS

test('asks the person a question on the home, keeps it across a restart, and carries on with the answer', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repo)
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()

    // A task whose lead asks first, and commits something, so that it is ready to accept and not a change that built nothing.
    await startTask(page, 'Cache the rates', '[lead:ask] [lead:commit] [lead:finish]')

    // On the home, the question waits on the person, calm: what it asks, why, and Answer. Its options are where it is answered.
    await page.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^Home/ }).click()
    const needs = page.getByRole('region', { name: 'Needs you' })
    const asked = needs.getByRole('article', { name: 'Which database should the cache use?' })
    await expect(asked).toBeVisible()
    await expect(asked.getByText('Question', { exact: true })).toBeVisible()
    await expect(asked.getByText('Postgres')).toHaveCount(0)
    // Under it, why it asks: what the lead said just before.
    await expect(asked.getByText('The rates change hourly, so a cache would save most of the calls to the provider.')).toBeVisible()
    if (shots) {
      await page.still()
      await page.screenshot({ path: join(shots, 'app-home-question.png') })
    }

    // The runtime goes down in the middle, and comes back: the question still waits.
    await app.crashRuntime()
    await expect(asked).toBeVisible()
    await expect(needs.getByText('Stuck', { exact: true })).toHaveCount(0)

    // Answer takes the person to the question, its first choice in hand: a key picks, and Enter answers. The lead starts
    // again with the answer, and carries its step on.
    await asked.getByRole('button', { name: 'Answer' }).click()
    await expect(page.getByText('Needs your answer')).toBeVisible()
    await expect(page.getByText('Needs you', { exact: true }).filter({ visible: true })).toBeVisible()
    await expect(page.getByRole('radio', { name: 'Postgres' })).toBeFocused()
    await expect(page.getByRole('radio', { name: 'SQLite' })).toHaveAccessibleDescription(/One file beside the service/)
    if (shots) await page.screenshot({ path: join(shots, 'app-thread-question.png') })
    await page.keyboard.press('2')
    await expect(page.getByRole('radio', { name: 'SQLite' })).toBeChecked()
    await page.keyboard.press('Enter')
    await expect(shown(page, 'Ready to accept', { exact: true })).toBeVisible()
    await expect(page.getByText('Needs your answer')).toHaveCount(0)
    if (shots) await page.screenshot({ path: join(shots, 'app-thread-question-answered.png') })
    // What the lead was told is with the work that led to its report.
    await page
      .getByRole('button', { name: /[Ww]orked (for )?\d/ })
      .last()
      .click()
    // The words it was told, where the work that led to its report keeps them: they may share a line with what Althar
    // said after them, and the same words may show in more than one line there.
    await expect(page.getByText(/^told=Which database should the cache use\? SQLite/).first()).toBeVisible()
    // Unfolded, it is as the person left it once another tab was on show.
    const tabs = page.getByRole('navigation', { name: 'Projects' })
    await tabs.getByRole('button', { name: /^Home/ }).click()
    await expect(needs).toBeVisible()
    await tabs.getByRole('button', { name: /^kestrel/ }).click()
    await expect(page.getByText(/^told=Which database should the cache use\? SQLite/).first()).toBeVisible()
  } finally {
    await app.close()
  }
})

/*
 * A screen left for another tab is as it was left: a choice picked and not answered yet is still picked, and coming back
 * takes the focus from nothing. So is an answer half written, as the person looks at what the task made.
 */
test('keeps what the person picked while another tab is on show, or what the task made', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repo)
    await startTask(page, 'Cache the rates', '[lead:ask] [lead:commit] [lead:finish]')
    const tabs = page.getByRole('navigation', { name: 'Projects' })
    await tabs.getByRole('button', { name: /^Home/ }).click()
    const needs = page.getByRole('region', { name: 'Needs you' })
    await needs.getByRole('article', { name: 'Which database should the cache use?' }).getByRole('button', { name: 'Answer' }).click()
    const picked = page.getByRole('radio', { name: 'SQLite' })
    await expect(page.getByRole('radio', { name: 'Postgres' })).toBeFocused()
    await page.keyboard.press('2')
    await expect(picked).toBeChecked()

    await tabs.getByRole('button', { name: /^Home/ }).click()
    await expect(needs).toBeVisible()
    await tabs.getByRole('button', { name: /^kestrel/ }).click()
    await expect(picked).toBeChecked()
    await expect(page.getByRole('radio', { name: 'Postgres' })).not.toBeFocused()

    // So is an answer half written as they look at what the task made, though the conversation isn't drawn meanwhile.
    const own = page.getByRole('textbox', { name: 'Something else, in your words' })
    await own.fill('Neither, a file')
    const face = (name: RegExp) => page.getByRole('radiogroup', { name: 'Face' }).getByRole('radio', { name })
    await face(/Outputs/).click()
    await expect(own).toHaveCount(0)
    await face(/Conversation/).click()
    await expect(own).toHaveValue('Neither, a file')
  } finally {
    await app.close()
  }
})
