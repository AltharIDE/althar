import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, type Page, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { backToWork, launch, openFirstProject, projectSettings, say, shown, startTask, still, toConversation } from './support'

/*
 * Allow always (ADR-018), as the person meets it: under "Ask me", a lead's
 * `git status` waits as a call; answered with Allow always for commands
 * starting `git status`, the next one runs without asking and the thread
 * says which rule let it through; the rule is on the rules screen, and
 * taken off there, the next one asks again. On the home, answered with
 * Allow always, its line stays where it was, quiet, above another task's
 * call still waiting. The lead is the fake agent, which runs what follows
 * `run `.
 */

/** The project's rules, a section of its settings. */
const openRules = (page: Page) => projectSettings(page, 'Rules')

/** Starts a task by telling the coordinator, and opens its conversation once it is ready. */
const startAndOpen = async (page: Page, title: string) => {
  await startTask(page, title)
  const card = page.getByRole('article', { name: title }).last()
  await expect(card.getByText('Ready', { exact: true })).toBeVisible()
  await card.getByRole('button', { name: /Open task/ }).click()
  await toConversation(page)
}

/** Back from a task to its project, with nothing in hand that Escape would answer first. */
const backToProject = async (page: Page) => {
  await page.evaluate(() => (document.activeElement instanceof HTMLElement ? document.activeElement.blur() : undefined))
  await page.keyboard.press('Escape')
  await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
}

const shots = process.env.ALTHAR_SHOTS

test('keeps Allow always as a rule, lets the next through by it, and asks again once it is taken off', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const { electronApp, page } = await launch(home)
  try {
    await openFirstProject(electronApp, page, repo)
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await openRules(page)
    // Asking about more than what can't be undone, as the person may (ADR-097).
    await page.getByRole('switch', { name: 'Do anything without asking' }).click()
    const rest = page.getByRole('combobox', { name: 'Anything else', exact: true })
    await rest.click()
    await page.getByRole('option', { name: 'Ask me', exact: true }).click()
    await expect(rest).toHaveText('Ask me')
    await expect(page.getByText('No command has a rule of its own.')).toBeVisible()
    await backToWork(page)

    await startAndOpen(page, 'Look at the tree')

    // The lead's `git status` waits for the person, who allows commands starting so always.
    await say(page, 'run git status')
    await expect(shown(page, 'Needs your permission')).toBeVisible()
    await page.getByRole('radio', { name: /Yes, and always allow/ }).click()
    await page.getByRole('combobox', { name: 'What to always allow' }).click()
    await page.getByRole('option', { name: 'commands starting “git status”' }).click()
    if (shots) await page.screenshot({ path: join(shots, 'app-allow-always-card.png') })
    await page.getByRole('button', { name: /^Allow(?! all)/ }).click()
    const allowedResults = shown(page, 'chosen=allow_once', { exact: true })
    await expect(allowedResults).toHaveCount(1)

    // The next is let through by the rule, and the thread says so.
    await say(page, 'run git status --short')
    await expect(allowedResults).toHaveCount(2)
    await expect(page.getByText('Needs your permission')).toHaveCount(0)
    const receipt = page.getByRole('button', { name: /Allowed 1 request/ })
    await expect(receipt).toBeVisible()
    await receipt.click()
    await expect(page.getByText('commands starting “git status”')).toBeVisible()
    await still(page)
    if (shots) await page.screenshot({ path: join(shots, 'app-allowed-by-rule.png') })

    // The rule is in the project's rules; taken off there, the next asks again.
    await backToProject(page)
    await openRules(page)
    const allowed = page.getByRole('list', { name: 'Commands' })
    await expect(allowed.getByText('git status', { exact: true })).toBeVisible()
    await expect(page.getByRole('combobox', { name: 'git status', exact: true })).toHaveText('Go ahead')
    await allowed.scrollIntoViewIfNeeded()
    if (shots) await page.screenshot({ path: join(shots, 'app-rules-always-allowed.png') })
    await allowed.getByText('git status', { exact: true }).hover()
    await allowed.getByRole('button', { name: 'Take out git status' }).click()
    await expect(page.getByText('No command has a rule of its own.')).toBeVisible()
    await backToWork(page)
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await say(page, 'run git status -s')
    await expect(shown(page, 'Needs your permission')).toBeVisible()
    // Another task's lead asks for something else, and waits after it.
    await backToProject(page)
    await startAndOpen(page, 'Run the tests')
    await say(page, 'run npm test')
    await expect(shown(page, 'Needs your permission')).toBeVisible()

    // On the home, its card offers the same: always allow, from beside Allow once.
    await page.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^Home/ }).click()
    const needs = page.getByRole('region', { name: /needs? you/ })
    const status = needs.getByRole('article', { name: 'Run git status -s' })
    const tests = needs.getByRole('article', { name: 'Run npm test' })
    await expect(status.getByText('git status -s', { exact: true })).toBeVisible()
    await expect(tests).toBeVisible()
    if (shots) await page.screenshot({ path: join(shots, 'app-home-permission.png') })
    await status.getByRole('button', { name: 'More answers' }).click()
    await expect(page.getByRole('menuitem', { name: 'Always allow commands starting “git status”' })).toBeVisible()
    await still(page)
    if (shots) await page.screenshot({ path: join(shots, 'app-home-more-answers.png') })
    await page.getByRole('menuitem', { name: 'Always allow commands starting “git status”' }).click()
    // Answered, its line stays where it was, quiet, saying what was said; the other still waits under it.
    await expect(status).toHaveAccessibleDescription('Allowed Always · kept in kestrel’s rules')
    await expect(status.getByRole('button')).toHaveCount(1)
    await expect(tests.getByRole('button', { name: 'Allow once' })).toBeVisible()
    await expect(needs.getByRole('article').nth(0)).toHaveAccessibleName('Run git status -s')
    await expect(needs.getByRole('article').nth(1)).toHaveAccessibleName('Run npm test')
    await still(page)
    if (shots) await page.screenshot({ path: join(shots, 'app-home-answered-always.png') })
  } finally {
    await electronApp.close()
  }
})
