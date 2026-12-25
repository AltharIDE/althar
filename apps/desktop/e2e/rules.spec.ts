import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch, type Win } from './driver/driver'
import { backToWork, openFirstProject, projectSettings, say, startTask } from './driver/flows'

/*
 * A project's rules (ADR-013), as the person changes them: from the
 * project's settings, each change kept at once, there again when they
 * come back.
 */

/** The project's rules, a section of its settings. */
const openRules = (page: Win) => projectSettings(page, 'Rules')

/** One sentence of the Tasks, by its word in the margin. */
const sentence = (page: Win, label: string) => page.getByRole('listitem', { name: label })

/** A rule's control, by what it is about: what it says is where the rule puts it. */
const rule = (page: Win, name: string) => page.getByRole('combobox', { name, exact: true })

/** Picks where a rule puts what it is about. */
const pick = async (page: Win, name: string, option: string) => {
  await rule(page, name).click()
  await page.getByRole('option', { name: option, exact: true }).click()
}

/** The switch that lets agents do anything without asking but what can't be undone. */
const allowAll = (page: Win) => page.getByRole('switch', { name: 'Do anything without asking' })

/** The commands with a rule of their own. */
const commands = (page: Win) => page.getByRole('list', { name: 'Commands' })

/** Opens a Tasks sentence's built-in word's menu and picks what it should be. */
const choose = async (page: Win, word: string, option: string) => {
  await page.getByRole('button', { name: word, exact: true }).click()
  await page.getByRole('menuitemradio', { name: option }).click()
}

test('changes a project’s rules from its settings, and keeps them', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repo)
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await openRules(page)
    await expect(page.getByRole('heading', { name: 'Rules', level: 2 })).toBeVisible()
    // A new project allows everything but what can't be undone (ADR-097): what still asks, then every rule once switched off.
    await expect(page.getByRole('heading', { name: 'What still asks' })).toBeVisible()
    await expect(allowAll(page)).toBeChecked()
    await page.screenshot({ path: 'test-results/rules-what-asks.png', animations: 'disabled' })
    await allowAll(page).click()
    await expect(rule(page, 'Anything else')).toHaveText('Go ahead')
    await pick(page, 'Anything else', 'Coordinator decides')
    await expect(rule(page, 'Anything else')).toHaveText('Coordinator decides')
    await page.screenshot({ path: 'test-results/rules-top.png', animations: 'disabled' })

    // A new project asks about every kind; force pushes move to Never.
    await expect(rule(page, 'Force push')).toHaveText('Ask me')
    await pick(page, 'Force push', 'Never')
    await expect(rule(page, 'Force push')).toHaveText('Never')

    // A command, added through the composer, where it lands in the list.
    await page.getByRole('button', { name: 'Add a command' }).click()
    await page.getByRole('textbox', { name: 'The command' }).fill('terraform *')
    await page.keyboard.press('Enter')
    await expect(commands(page).getByText('terraform *', { exact: true })).toBeVisible()
    await expect(rule(page, 'terraform *')).toHaveText('Ask me')
    await page.screenshot({ path: 'test-results/rules.png', animations: 'disabled' })

    // What goes past the sandbox, a list each, opened over the rules: one added goes in its group, and is taken out from there.
    await page.getByRole('button', { name: 'Show sites without asking' }).click()
    const adder = page.getByRole('textbox', { name: 'Add a site, such as registry.npmjs.org' })
    await adder.fill('*.example.test')
    await page.keyboard.press('Enter')
    await expect(page.getByText('One site at a time, such as pkgs.example.com')).toBeVisible()
    await adder.fill('pkgs.example.test')
    await expect(page.getByText('Goes in')).toBeVisible()
    await page.keyboard.press('Enter')
    const takeOut = page.getByRole('button', { name: 'Take out pkgs.example.test' })
    await expect(takeOut).toBeVisible()
    await page.screenshot({ path: 'test-results/rules-sandbox.png', animations: 'disabled' })
    await takeOut.click()
    await expect(takeOut).toHaveCount(0)

    // How a task ends is the project's Tasks, not its rules: the sentence is there, with the pull request it makes.
    await expect(sentence(page, 'Finished')).toHaveCount(0)
    await projectSettings(page, 'Tasks')
    await choose(page, 'a draft pull request', 'Push the branch only')
    await expect(sentence(page, 'Finished')).toContainText('A finished task pushes its branch alone')

    // Back to the project's work, and in again: as it was left.
    await backToWork(page)
    await expect(page.getByRole('textbox', { name: 'Tell the coordinator something' })).toBeVisible()
    await openRules(page)
    await expect(rule(page, 'Anything else')).toHaveText('Coordinator decides')
    await expect(rule(page, 'Force push')).toHaveText('Never')
    await expect(commands(page).getByText('terraform *', { exact: true })).toBeVisible()
    await projectSettings(page, 'Tasks')
    await expect(sentence(page, 'Finished')).toContainText('A finished task pushes its branch alone')
  } finally {
    await app.close()
  }
})

test('the coordinator answers a task permission, leaves always-ask items to the person, and appears in the workspace summary', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    // On the project first: its settings are a view of it.
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await openRules(page)
    // Asked about more than what can't be undone, anything else can go to the coordinator (ADR-097).
    await allowAll(page).click()
    await pick(page, 'Anything else', 'Coordinator decides')
    await expect(rule(page, 'Anything else')).toHaveText('Coordinator decides')
    await backToWork(page)
    await startTask(page, 'Verify the checkout')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    // In the task before saying anything: the project's composer, the coordinator's, is there until it opens.
    await expect(page.getByRole('heading', { name: 'Verify the checkout', level: 1 })).toBeVisible()
    await page.keyboard.press('c')

    await say(page, 'tool')
    await expect(page.getByText('chosen=allow-once')).toBeVisible()
    await expect(page.getByText(/By the coordinator:/)).toHaveCount(0)

    await say(page, 'run npm test')
    await expect(page.getByText('chosen=allow_once')).toBeVisible()
    await expect(
      page.getByText('Allowed Run npm test By the coordinator: This action is needed for the task.', { exact: true }),
    ).toBeVisible()
    await expect(page.getByText('Needs your permission')).toHaveCount(0)
    await page.screenshot({ path: 'test-results/coordinator-permission.png', animations: 'disabled' })

    // Deploying is still reserved for the person, even though the judge would allow it: with a clean environment, which runs
    // outside the sandbox a Mac holds the lead's commands in, where one it holds isn't asked about.
    await say(page, 'run env -i make deploy')
    await expect(page.getByText('Needs your permission')).toBeVisible()
    await page.getByRole('button', { name: /^Allow(?! everything)/ }).click()
    await expect(page.getByText('chosen=allow_once')).toHaveCount(2)
    await page.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^Home/ }).click()
    await page.getByRole('button', { name: /since you looked/ }).click()
    await expect(page.getByText('Coordinator answered 1 permission ask')).toBeVisible()
    await page.screenshot({ path: 'test-results/coordinator-home.png', animations: 'disabled' })
  } finally {
    await app.close()
  }
})
