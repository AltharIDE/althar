import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import type { Win } from './driver/app'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, shown, startTask } from './driver/flows'

/*
 * Asides (docs/decisions/tasks.md, "Asides"), in a real window with the fake
 * agent: pills over the coordinator's conversation, the coordinator first and
 * its turns signed so. One is started from the coordinator's composer, opens
 * in its place with a composer and moves of its own, and leaves for the board
 * made a task, by the person's word or once its agent changes the
 * repository, the coordinator's conversation keeping a line of each. What the
 * page's own elements say of them, frame by frame, is asides.spec.ts. The
 * screenshots are this change's evidence (test-results/asides-*.png).
 */

const shoot = async (page: Win, name: string) => {
  await page.still()
  await page.screenshot({ path: `test-results/asides-${name}.png` })
}

/** Starts an aside from the coordinator's composer, as the person does with +. */
const startAside = async (page: Win, words: string) => {
  await page.getByRole('button', { name: 'New aside' }).click()
  const box = page.getByRole('textbox', { name: /^Ask on the side/ })
  await box.click()
  await box.fill(words)
  await box.press('Enter')
}

test('asides: started beside the coordinator, opened in its place with a composer of their own, made a task and noted', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(projects))
    const pills = page.getByRole('tablist', { name: 'Conversations' }).filter({ visible: true })
    const coordinator = pills.getByRole('tab', { name: 'Coordinator' })
    await expect(coordinator).toHaveAttribute('aria-selected', 'true')

    // The coordinator answers, its turn signed Coordinator rather than with its model.
    await say(page, 'What does the checkout retry do?')
    const answer = page.getByRole('article', { name: 'Coordinator' }).filter({ visible: true }).last()
    await expect(answer).toBeVisible()
    await expect(answer.getByRole('button', { name: 'Copy' })).toBeAttached()

    // A new aside, from +: the coordinator's composer starts it, and it opens in the coordinator's place.
    await startAside(page, 'Which file holds the retry?\n[lead:finish] [lead:answered]')
    const aside = pills.getByRole('tab', { name: 'Which file holds the retry?' })
    await expect(aside).toHaveAttribute('aria-selected', 'true')
    await expect(shown(page, 'Which file holds the retry?').first()).toBeVisible()
    // Its moves over its composer, which is a task's own.
    const makeTask = page.getByRole('button', { name: 'Make it a task' })
    await expect(makeTask).toBeVisible()
    await expect(page.getByRole('article', { name: 'Coordinator' }).filter({ visible: true }).first()).toBeVisible()
    await shoot(page, 'open')

    // Made a task: it opens as one. Back, it left the pills for the board, and the coordinator's conversation keeps a line of it.
    await makeTask.click()
    await page.getByRole('button', { name: /^Back to / }).click()
    await expect(aside).toHaveCount(0)
    await expect(coordinator).toHaveAttribute('aria-selected', 'true')
    const line = shown(page, 'An aside became a task: Which file holds the retry?')
    await expect(line).toBeVisible()
    await expect(page.getByRole('region', { name: 'The project’s work' }).getByText('Which file holds the retry?')).toBeVisible()
    await line.scrollIntoViewIfNeeded()
    await shoot(page, 'made-a-task')

    // ⌘J, from anywhere in the window, opens the search over every conversation; Escape shuts it.
    await page.keyboard.press('ControlOrMeta+j')
    const search = page.getByRole('combobox', { name: 'Search conversations' })
    await expect(search).toBeFocused()
    await shoot(page, 'search')
    await page.keyboard.press('Escape')
    await expect(search).toHaveCount(0)

    // One whose agent changes the repository goes to the board by itself.
    await startAside(page, 'Shorten the retry wait\n[lead:finish] [lead:edit]')
    await expect(shown(page, 'An aside became a task: Shorten the retry wait')).toBeVisible()
    await expect(pills.getByRole('tab', { name: 'Shorten the retry wait' })).toHaveCount(0)
  } finally {
    await app.close()
  }
})

test('an aside answers while the task slot is occupied and another task waits in Up next', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(projects))
    await page.getByRole('button', { name: /^Althar settings/ }).click()
    const slider = page.getByRole('dialog', { name: 'Quick settings' }).getByRole('slider', { name: 'Agents at once' })
    await slider.focus()
    await page.keyboard.press('Home')
    await expect(slider).toHaveAttribute('aria-valuenow', '1')
    await page.keyboard.press('Escape')
    await page
      .getByRole('navigation', { name: 'Projects' })
      .getByRole('button', { name: /^kestrel/ })
      .click()
    await startTask(page, 'Keep the one task place', '[lead:wait]')
    await startTask(page, 'Wait for the task place', '[lead:wait]')
    const queued = page.getByText(/^Waiting · 1 agent busy$/)
    await expect(queued).toBeVisible()
    await startAside(page, 'Hi')
    const pills = page.getByRole('tablist', { name: 'Conversations' }).filter({ visible: true })
    await expect(pills.getByRole('tab', { name: 'Hi', exact: true })).toHaveAttribute('aria-selected', 'true')
    await expect(page.getByRole('article', { name: 'Coordinator' }).filter({ visible: true }).filter({ hasText: 'echo:' })).toBeVisible()
    await expect(page.getByRole('button', { name: /^Waiting for a place/ })).toHaveCount(0)
    await expect(
      page.getByRole('region', { name: 'Up next', exact: true }).getByRole('button', { name: 'Wait for the task place', exact: true }),
    ).toBeVisible()
    await expect(
      page.getByRole('region', { name: 'Running', exact: true }).getByRole('button', { name: 'Keep the one task place', exact: true }),
    ).toBeVisible()
    await expect(page.getByRole('alert').filter({ visible: true })).toHaveCount(0)
    await shoot(page, 'full-task-queue')
  } finally {
    await app.close()
  }
})

test('a new aside’s picker is its own: its first words go on what it shows, and the coordinator’s pick stays as it was', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(projects))
    const pills = page.getByRole('tablist', { name: 'Conversations' }).filter({ visible: true })
    const coordinator = pills.getByRole('tab', { name: 'Coordinator', exact: true })
    // The coordinator has a session of its own, held: what its picker sets goes to it.
    await say(page, 'What does the checkout retry do?')
    await expect(page.getByRole('article', { name: 'Coordinator' }).filter({ visible: true }).last()).toBeVisible()
    const coordinatorPick = page.getByRole('button', { name: /^Coordinator:/ }).filter({ visible: true })
    const before = (await coordinatorPick.getAttribute('aria-label')) ?? ''
    expect(before).not.toMatch(/High$/)

    // + over it: the composer's picker is the new aside's lead's, and the person picks High there.
    await page.getByRole('button', { name: 'New aside' }).click()
    await expect(pills.getByRole('tab', { name: 'New aside' })).toHaveAttribute('aria-selected', 'true')
    const asidePick = page.getByRole('button', { name: /^Lead:/ }).filter({ visible: true })
    await asidePick.click()
    await page.getByRole('radio', { name: 'High' }).click()
    await page.keyboard.press('Escape')
    await expect(asidePick).toHaveAttribute('aria-label', /High$/)
    await shoot(page, 'new-pick')
    const box = page.getByRole('textbox', { name: /^Ask on the side/ })
    await box.click()
    await box.fill('Hi')
    await box.press('Enter')

    // Its first words went on High: its lead says so in its own conversation, and its composer shows it.
    await expect(pills.getByRole('tab', { name: 'Hi', exact: true })).toHaveAttribute('aria-selected', 'true')
    await expect(shown(page, 'Changed the effort to high')).toBeVisible()
    await expect(page.getByRole('button', { name: /^Lead:/ }).filter({ visible: true })).toHaveAttribute('aria-label', /High$/)

    // The coordinator's own pick is as it was, and nothing changed in its conversation.
    await coordinator.click()
    await expect(coordinator).toHaveAttribute('aria-selected', 'true')
    await expect(coordinatorPick).toHaveAttribute('aria-label', before)
    await expect(shown(page, 'Changed the effort to high')).toHaveCount(0)
    await expect(page.getByRole('alert').filter({ visible: true })).toHaveCount(0)
  } finally {
    await app.close()
  }
})

test('words the coordinator said, selected, start an aside that quotes them and says so', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(projects))
    const pills = page.getByRole('tablist', { name: 'Conversations' }).filter({ visible: true })
    await say(page, 'What does the checkout retry do?')
    const answer = page.getByRole('article', { name: 'Coordinator' }).filter({ visible: true }).last()
    await expect(answer.getByRole('button', { name: 'Copy' })).toBeAttached()
    await page.still()

    // Dragged over, as a person selects them.
    const box = await answer.getByText('What does the checkout retry do?').boundingBox()
    if (box === null) throw new Error('The answer has no words')
    await page.mouse.move(box.x + 1, box.y + box.height / 2)
    await page.mouse.down()
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2)
    await page.mouse.move(box.x + box.width - 2, box.y + box.height / 2)
    await page.mouse.up()
    await page.getByRole('button', { name: 'Ask in an aside' }).click()
    await expect(pills.getByRole('tab', { name: 'New aside' })).toHaveAttribute('aria-selected', 'true')
    await expect(page.getByRole('button', { name: 'Drop the quote' })).toBeVisible()
    await shoot(page, 'quote-over-composer')
    const words = page.getByRole('textbox', { name: 'Ask about this, on the side' })
    await words.click()
    await words.fill('Why twice?')
    await words.press('Enter')
    await expect(pills.getByRole('tab', { name: 'Why twice?' })).toHaveAttribute('aria-selected', 'true')
    await expect(page.getByRole('button', { name: 'Drop the quote' })).toHaveCount(0)
    await expect(shown(page, 'Quoting the coordinator').first()).toBeVisible()
    await shoot(page, 'quoting')
  } finally {
    await app.close()
  }
})
