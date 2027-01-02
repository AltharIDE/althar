import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { expect, type Locator, type Page, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { holdRuntime, launch, openFirstProject, say, shown, still } from './support'

/*
 * Asides (docs/decisions/tasks.md, "Asides"), in a real window with the fake
 * agent, where the page itself is measured: one pill, one element, from + to
 * its answer; one cleared gone in the frame it is pressed; and words the
 * coordinator said, selected, which start one about them. What the person
 * does with them otherwise is asidesInPlace.spec.ts, on the shared driver.
 * The screenshots are this change's evidence (test-results/asides-*.png).
 */

/** The conversation's column, from the bar over it down, at 1×. */
const shoot = async (page: Page, pills: Locator, name: string) => {
  const box = await pills.locator('xpath=ancestor::*[@data-conversation-bar][1]').boundingBox()
  const height = page.viewportSize()?.height ?? 800
  if (box === null) return
  await still(page)
  await page.screenshot({
    path: `test-results/asides-${name}.png`,
    clip: { x: 0, y: box.y - 8, width: box.x + box.width + 12, height: height - box.y + 8 },
    scale: 'css',
  })
}

/**
 * Watches the pills over the conversation from now on, every frame the window draws of them: the most asides it showed at
 * once, and how many elements were ever an aside's pill. One pill all along is one at most, and one element.
 */
const watchPills = (page: Page) =>
  page.evaluate(() => {
    const seen = { most: 0, pills: new Set<Element>(), loading: false }
    const look = () => {
      if (
        [...document.querySelectorAll<HTMLElement>('output[aria-label="Reading the conversation"]')].some(
          (one) => one.offsetParent !== null,
        )
      )
        seen.loading = true
      for (const bar of document.querySelectorAll<HTMLElement>('[role="tablist"][aria-label="Conversations"]')) {
        if (bar.offsetParent === null) continue
        // An aside's pill by its own marker: the coordinator's shows the count of asides beside its name, never an aside's id.
        const asides = [...bar.querySelectorAll('[role="tab"][data-aside]')]
        seen.most = Math.max(seen.most, asides.length)
        for (const pill of asides) seen.pills.add(pill)
      }
    }
    new MutationObserver(look).observe(document.body, { childList: true, subtree: true, characterData: true, attributes: true })
    look()
    Object.assign(window, { pillsSeen: () => ({ most: seen.most, elements: seen.pills.size, loading: seen.loading }) })
  })

/** Starts an aside from the coordinator's composer, as the person does with +. */
const startAside = async (page: Page, words: string) => {
  await page.getByRole('button', { name: 'New aside' }).click()
  const box = page.getByRole('textbox', { name: /^Ask on the side/ })
  await box.click()
  await box.fill(words)
  await box.press('Enter')
}

test('words the coordinator said, selected, start an aside about them, quoted over the composer', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const { electronApp, page } = await launch(home)
  try {
    await openFirstProject(electronApp, page, repository(projects))
    const pills = page.getByRole('tablist', { name: 'Conversations' }).filter({ visible: true })
    await say(page, 'What does the checkout retry do?')
    const answer = page.getByRole('article', { name: 'Coordinator' }).filter({ visible: true }).last()
    await expect(answer).toBeVisible()
    await expect(answer.getByRole('button', { name: 'Copy' })).toBeAttached()

    // Words the coordinator said, selected, start an aside about them, quoted over the composer.
    await still(page)
    await answer.locator('p').first().click({ clickCount: 3 })
    const askInAside = page.getByRole('button', { name: 'Ask in an aside' })
    await expect(askInAside).toBeVisible()
    // A pointer move can scroll the selected text and dismiss the floating button before the click.
    await askInAside.evaluate((button: HTMLButtonElement) => button.click())
    await expect(page.getByRole('button', { name: 'Drop the quote' })).toBeVisible()
    await expect(pills.getByRole('tab', { name: 'New aside' })).toHaveAttribute('aria-selected', 'true')
    await shoot(page, pills, 'quote')
  } finally {
    await electronApp.close()
  }
})

test('a new aside is one pill from + on, named by its first words, and a plain reply to them shows no error and no Checked block', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const { electronApp, page } = await launch(home)
  try {
    await openFirstProject(electronApp, page, repository(projects))
    const pills = page.getByRole('tablist', { name: 'Conversations' }).filter({ visible: true })
    await expect(pills.getByRole('tab', { name: 'Coordinator', exact: true })).toHaveAttribute('aria-selected', 'true')
    await watchPills(page)
    const release = await holdRuntime(page)

    // + starts it at once: its one pill, open, says it is new while the person writes.
    await page.getByRole('button', { name: 'New aside' }).click()
    await expect(pills.getByRole('tab', { name: 'New aside' })).toHaveAttribute('aria-selected', 'true')
    const box = page.getByRole('textbox', { name: /^Ask on the side/ })
    await box.click()
    await box.fill('Hi')
    await box.press('Enter')
    // Before the runtime can make even its thread, the first words and title are there in the same pill and conversation.
    await expect(pills.getByRole('tab', { name: 'Hi', exact: true })).toHaveAttribute('aria-selected', 'true')
    await expect(shown(page, 'Hi', { exact: true }).last()).toBeVisible()
    await shoot(page, pills, 'starting')
    await release()

    // Its first words name the same pill, and its lead's answer comes in its own conversation, the turn over.
    await expect(pills.getByRole('tab', { name: 'Hi', exact: true })).toHaveAttribute('aria-selected', 'true')
    const answer = page.getByRole('article', { name: 'Coordinator' }).filter({ visible: true }).filter({ hasText: 'echo:' })
    await expect(answer).toBeVisible()
    await expect(page.getByRole('button', { name: /^Interrupt/ }).filter({ visible: true })).toHaveCount(0)
    await expect(page.getByRole('button', { name: 'Make it a task' })).toBeEnabled()
    await shoot(page, pills, 'hi')

    // One pill, one element, from + to the answer: never a second beside it, nor one that took its place.
    expect(await page.evaluate(() => (window as unknown as { pillsSeen: () => unknown }).pillsSeen())).toEqual({
      most: 1,
      elements: 1,
      loading: false,
    })
    // Nothing the person did wrong, so no error over the composer; and a reply that checked nothing draws no Checked block.
    await expect(page.getByText(/isn.t there any more/)).toHaveCount(0)
    await expect(page.getByRole('alert').filter({ visible: true })).toHaveCount(0)
    await expect(page.getByText('What it checked')).toHaveCount(0)
  } finally {
    await electronApp.close()
  }
})

test('an aside’s × clears it in the frame it is pressed, for good, and Make it a task opens the task, its card on the board', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const { electronApp, page } = await launch(home)
  try {
    await openFirstProject(electronApp, page, repository(projects))
    const pills = page.getByRole('tablist', { name: 'Conversations' }).filter({ visible: true })
    const coordinator = pills.getByRole('tab', { name: 'Coordinator', exact: true })
    await expect(coordinator).toHaveAttribute('aria-selected', 'true')

    await startAside(page, 'Which file holds the retry?\n[lead:finish] [lead:answered]')
    const aside = pills.getByRole('tab', { name: 'Which file holds the retry?' })
    await expect(aside).toHaveAttribute('aria-selected', 'true')
    await expect(page.getByRole('button', { name: 'Make it a task' })).toBeVisible()
    // Its moves over its composer are Make it a task alone: its pill's × clears it.
    await expect(page.getByRole('button', { name: 'Clear', exact: true })).toHaveCount(0)
    const clear = page.getByRole('button', { name: 'Clear Which file holds the retry?' })
    await expect(clear).toBeVisible()
    await shoot(page, pills, 'clear')

    // Pressed, it is gone in the same frame, the coordinator's conversation open, and no frame after brings it back.
    const id = (await aside.getAttribute('data-aside')) ?? ''
    expect(id).not.toBe('')
    const gone = await clear.evaluate(async (button: HTMLButtonElement, taskId) => {
      const pill = `[data-aside="${CSS.escape(taskId)}"]`
      const showing = (selector: string) => [...document.querySelectorAll<HTMLElement>(selector)].find((one) => one.checkVisibility())
      const back = { seen: false, first: null as Record<string, unknown> | null }
      const pressedAt = performance.now()
      button.click()
      // Before the frame after the press is painted: what the person sees next. From then, no frame may draw it again.
      await new Promise((painted) => requestAnimationFrame(painted))
      new MutationObserver(() => {
        const returned = showing(pill)
        if (returned === undefined) return
        back.seen = true
        back.first ??= {
          afterMs: performance.now() - pressedAt,
          node: returned.outerHTML.slice(0, 800),
          parent: returned.parentElement?.outerHTML.slice(0, 1000),
          alerts: [...document.querySelectorAll<HTMLElement>('[role="alert"]')].map((one) => one.innerText),
        }
      }).observe(document.body, { childList: true, subtree: true })
      Object.assign(window, { clearedBack: () => back.seen, clearedBackDetails: () => back.first })
      return {
        pill: showing(pill) === undefined,
        // The pill shows the coordinator again: no aside's marker on it (its words carry the count of asides too).
        coordinator: showing('[role="tab"][aria-selected="true"]')?.hasAttribute('data-aside') === false,
      }
    }, id)
    expect(gone).toEqual({ pill: true, coordinator: true })
    // Althar catches up behind: the board's own read says it settled, and still nothing of it came back.
    const clearedBack = () => page.evaluate(() => (window as unknown as { clearedBack: () => boolean }).clearedBack())
    const details = () =>
      page.evaluate(() => JSON.stringify((window as unknown as { clearedBackDetails: () => unknown }).clearedBackDetails()))
    await expect(page.getByRole('region', { name: 'The project’s work' }).getByText('Which file holds the retry?')).toBeVisible()
    expect(await clearedBack(), await details()).toBe(false)
    await expect(page.getByRole('alert').filter({ visible: true })).toHaveCount(0)

    // Make it a task: its pill goes in the frame it is pressed, and the person is taken to the task, waiting on them as it is.
    await startAside(page, 'Shorten the retry wait\n[lead:wait-for-person]')
    const work = pills.getByRole('tab', { name: 'Shorten the retry wait' })
    await expect(work).toHaveAttribute('aria-selected', 'true')
    const makeTask = page.getByRole('button', { name: 'Make it a task' })
    await expect(makeTask).toBeVisible()
    // Its lead waits on the person, so the board lists it under Needs you rather than among the asides.
    await expect(shown(page, 'Which ADRs should the compaction keep?').first()).toBeVisible()
    await page.screenshot({ path: 'test-results/aside-waiting.png', scale: 'css' })
    const workId = (await work.getAttribute('data-aside')) ?? ''
    // Refused, the person is brought back from the task to the aside, with why, and can press it again.
    const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'))
    store.exec(
      "CREATE TRIGGER refused BEFORE UPDATE OF shelf ON tasks WHEN NEW.shelf IS NULL BEGIN SELECT RAISE(ABORT, 'held back by the test'); END",
    )
    await makeTask.click()
    await expect(shown(page, /Couldn’t make “Shorten the retry wait” a task/)).toBeVisible()
    await expect(work).toHaveAttribute('aria-selected', 'true')
    await expect(page).toHaveURL(/projects/)
    await page.screenshot({ path: 'test-results/aside-refused.png', scale: 'css' })
    store.exec('DROP TRIGGER refused')
    store.close()
    const gonePill = await makeTask.evaluate(async (button: HTMLButtonElement, taskId) => {
      button.click()
      await new Promise((painted) => requestAnimationFrame(painted))
      return ![...document.querySelectorAll(`[data-aside="${CSS.escape(taskId)}"]`)].some((one) => one.checkVisibility())
    }, workId)
    expect(gonePill).toBe(true)
    const back = page.getByRole('button', { name: /^Back to / })
    await expect(back).toBeVisible()
    await expect(page).toHaveURL(/threads/)
    await page.screenshot({ path: 'test-results/aside-made-a-task.png', scale: 'css' })
    await back.click()
    await expect(page.locator(`[data-move="${workId}"]`).filter({ visible: true })).toBeVisible()
    await expect(shown(page, 'An aside became a task: Shorten the retry wait')).toBeVisible()
    await expect(work).toHaveCount(0)
    // Through every read of the board since, the cleared one never came back.
    expect(await clearedBack(), await details()).toBe(false)
  } finally {
    await electronApp.close()
  }
})
