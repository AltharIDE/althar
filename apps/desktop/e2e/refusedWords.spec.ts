import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import type { App, Loc, Win } from './driver/app'
import { expect, launch } from './driver/driver'
import { askAboutMore, connectGitHub, openFirstProject, projectSettings, say, startTask, toConversation } from './driver/flows'
import { dropMade } from './driver/madeFiles'
import { REFUSED, refusals } from './driver/refusals'

/*
 * What a person wrote and the workspace refused is there to send again, wherever they wrote it, with why; and what they did
 * since is left as it is. Each refusal is the runtime's own answer to that call (driver/refusals.ts), the same in both apps.
 */

type Refusals = ReturnType<typeof refusals>

/** A project open in an app whose calls can be refused. */
const inProject = async (play: (app: App, page: Win, calls: Refusals) => Promise<void>) => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const calls = refusals(home)
  const app = await launch(home, calls.env)
  try {
    await openFirstProject(app, repository(projects))
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await play(app, app.window, calls)
  } finally {
    await app.close()
  }
}

/** One on a GitHub that is connected, with somebody else's pull request on it. */
const onGitHub = async (play: (page: Win, calls: Refusals) => Promise<void>) => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const git = (...args: ReadonlyArray<string>) =>
    execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=t@althar.test', ...args], { cwd: repo })
      .toString()
      .trim()
  const remote = join(home, 'api.git')
  execFileSync('git', ['init', '-q', '--bare', remote])
  git('remote', 'add', 'origin', 'https://github.test/kestrel/api.git')
  git('push', '-q', remote, 'main')
  git('checkout', '-q', '--detach', 'main')
  writeFileSync(join(repo, 'retry.ts'), 'export const retries = 1\n')
  git('add', '.')
  git('commit', '-q', '-m', 'Retry checkout once')
  const headSha = git('rev-parse', 'HEAD')
  git('push', '-q', remote, `${headSha}:refs/pull/1/head`)
  git('checkout', '-q', 'main')
  const calls = refusals(home)
  const pulls = JSON.stringify([{ title: 'Retry checkout once', author: 'ninemate', headSha }])
  const app = await launch(home, { ...calls.env, ALTHAR_FAKE_REMOTE: remote, ALTHAR_FAKE_PULLS: pulls })
  try {
    await openFirstProject(app, repo)
    await connectGitHub(app.window)
    await play(app.window, calls)
  } finally {
    await app.close()
  }
}

/** The task just started, from its card in the conversation. */
const openTask = (page: Win) =>
  page
    .getByRole('button', { name: /Open task/ })
    .last()
    .click()

/** The same once its first turn is done, on its conversation. */
const openReady = async (page: Win) => {
  await expect(page.getByText('Ready', { exact: true })).toBeVisible()
  await openTask(page)
  await toConversation(page)
}

/** Why it was refused, where it says so. */
const says = (page: Win) => page.getByRole('alert').filter({ visible: true }).filter({ hasText: REFUSED })

/** Rewords a draft in its form, refused and then kept. */
const rewords = async (page: Win, calls: Refusals, call: string, form: Loc, field: Loc, words: string) => {
  calls.refuse(call)
  await field.fill(words)
  await form.getByRole('button', { name: 'Save' }).click()
  await expect(page.getByText(REFUSED).filter({ visible: true }).first()).toBeVisible()
  await expect(field).toHaveValue(words)
  calls.accept()
  await form.getByRole('button', { name: 'Save' }).click()
  await expect(form).toHaveCount(0)
  await expect(page.getByText(words, { exact: true }).filter({ visible: true }).first()).toBeVisible()
}

test('a project’s name, a note, a rule’s command and a site for the sandbox, refused, are there to send again', async () => {
  await inProject(async (_, page, calls) => {
    await say(page, 'Release on Tuesdays. [coordinator:keep-note]')
    await expect(page.getByText(/^Kept as note_/)).toBeVisible()

    await projectSettings(page, 'General')
    const name = page.getByRole('textbox', { name: 'Name' })
    calls.refuse('RenameProject')
    await name.fill('Refunds v2')
    await name.press('Enter')
    await expect(says(page).first()).toBeVisible()
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await expect(name).toHaveValue('Refunds v2')
    calls.accept()
    await name.press('Enter')
    await expect(page.getByRole('heading', { name: 'Refunds v2', level: 1 })).toBeVisible()

    await projectSettings(page, 'Notes')
    const notes = page.getByRole('region', { name: 'Notes' })
    const note = notes.getByRole('textbox', { name: 'Note' })
    await notes.getByRole('button', { name: /^Edit “Release on/ }).click()
    calls.refuse('EditProjectNote')
    await note.fill('Release on Tuesdays and Thursdays.')
    await note.press('Enter')
    await expect(says(page).first()).toBeVisible()
    await expect(note).toHaveValue('Release on Tuesdays and Thursdays.')
    calls.accept()
    await note.press('Enter')
    await expect(note).toHaveCount(0)
    await expect(notes.getByText('Release on Tuesdays and Thursdays.', { exact: true })).toBeVisible()

    await projectSettings(page, 'Rules')
    calls.refuse('SetProjectRules')
    const command = page.getByRole('textbox', { name: 'The command' })
    await page.getByRole('button', { name: 'Add a command' }).click()
    await command.fill('terraform *')
    await page.keyboard.press('Enter')
    await expect(says(page).first()).toBeVisible()
    // Back on the rules, which say why; adding one again begins from it.
    await page.getByRole('button', { name: 'Add a command' }).click()
    await expect(command).toHaveValue('terraform *')
    calls.accept()
    await page.keyboard.press('Enter')
    await expect(page.getByRole('list', { name: 'Commands' }).getByText('terraform *', { exact: true })).toBeVisible()

    await page.getByRole('button', { name: 'Show sites without asking' }).click()
    const site = page.getByRole('textbox', { name: 'Add a site, such as registry.npmjs.org' })
    calls.refuse('SetProjectRules')
    await site.fill('pkgs.example.test')
    await page.keyboard.press('Enter')
    await expect(says(page).first()).toBeVisible()
    await expect(page.getByRole('button', { name: 'Take out pkgs.example.test' })).toHaveCount(0)
    await expect(site).toHaveValue('pkgs.example.test')
    calls.accept()
    await site.press('Enter')
    await expect(page.getByRole('button', { name: 'Take out pkgs.example.test' })).toBeVisible()
  })
})

test('a new aside’s words and picture, refused, stay with it to send again', async () => {
  await inProject(async (app, page, calls) => {
    const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==', 'base64')
    await page.getByRole('button', { name: 'New aside' }).click()
    const box = page.getByRole('textbox', { name: /^Ask on the side/ })
    await box.click()
    await dropMade(app, box, [{ name: 'refunds.png', type: 'image/png', bytes: png }])
    const picture = page.getByRole('list', { name: '1 attachment to send' }).getByRole('img', { name: 'refunds.png' })
    await expect(picture).toBeVisible()
    calls.refuse('StartTask', 'Send')
    await box.fill('What is off here?')
    await box.press('Enter')
    await expect(page.getByText(REFUSED).filter({ visible: true }).first()).toBeVisible()
    const again = page.getByRole('textbox', { name: /^(Ask on the side|Tell .* something|Add to the queue)/ }).filter({ visible: true })
    await expect(again).toHaveValue('What is off here?')
    await expect(picture).toBeVisible()
    calls.accept()
    await again.press('Enter')
    await expect(
      page
        .getByText(/saw images: image\/png \d+ B/)
        .filter({ visible: true })
        .first(),
    ).toBeVisible()
    await expect(picture).toHaveCount(0)
  })
})

test('an answer refused waits again as it was written', async () => {
  await inProject(async (_, page, calls) => {
    await startTask(page, 'Cache the rates', '[lead:ask] [lead:commit] [lead:finish]')
    await page.getByRole('article', { name: 'Cache the rates' }).last().getByRole('button', { name: 'Answer' }).click()
    const own = page.getByRole('textbox', { name: 'Something else, in your words' })
    await own.fill('Neither, a file')
    calls.refuse('AnswerQuestion', 'Answer')
    await own.press('Enter')
    await expect(says(page).first()).toBeVisible()
    await expect(own).toHaveValue('Neither, a file')
    calls.accept()
    await own.press('Enter')
    await expect(page.getByText('Ready to accept', { exact: true }).filter({ visible: true }).first()).toBeVisible()
    await expect(own).toHaveCount(0)
  })
})

test('a permission refused waits again behind the one in front, whose note stays, with its own', async () => {
  await inProject(async (_, page, calls) => {
    await askAboutMore(page)
    await startTask(page, 'Ship the fix')
    await openReady(page)
    await say(page, 'run each make deploy; npm run deploy')
    await expect(page.getByRole('button', { name: 'Allow all 2' })).toBeVisible()
    const instead = page.getByRole('textbox', { name: 'What to do instead' })
    const no = page.getByRole('radio', { name: /No, and say/ })
    await no.click()
    await instead.fill('Only a dry run')
    // Its answer comes once the person writes with the next.
    const release = await page.holdRuntime('Answer')
    calls.refuse('Answer')
    await instead.press('Enter')
    await no.click()
    await instead.fill('Not to production')
    await release()
    await expect(says(page).first()).toBeVisible()
    await expect(instead).toHaveValue('Not to production')
    calls.accept()
    await instead.press('Enter')
    await expect(instead).toHaveValue('Only a dry run')
    await instead.press('Enter')
    await expect(page.getByText('Needs your permission')).toHaveCount(0)
  })
})

test('a goal reworded and refused is there to save again', async () => {
  await inProject(async (_, page, calls) => {
    await startTask(page, 'Check the migration')
    await openReady(page)
    const composer = page.getByRole('textbox', { name: /^(Tell .* something|Add to the queue|Send now)/ })
    await composer.fill('/goal Verify the migration [lead:slowly]')
    await composer.press('Enter')
    const card = page.getByRole('region', { name: 'Goal' })
    await card.getByRole('button', { name: /Verify the migration/ }).click()
    await card.getByRole('button', { name: 'Edit' }).click()
    const objective = card.getByRole('textbox', { name: 'Objective' })
    calls.refuse('SetThreadGoal')
    await objective.fill('Verify it on staging too [lead:slowly]')
    await card.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText(REFUSED).filter({ visible: true }).first()).toBeVisible()
    await expect(objective).toHaveValue('Verify it on staging too [lead:slowly]')
    calls.accept()
    await card.getByRole('button', { name: 'Save' }).click()
    await expect(card.getByText('Verify it on staging too [lead:slowly]', { exact: true })).toBeVisible()
  })
})

test('an issue draft reworded and refused stays in its form', async () => {
  await onGitHub(async (page, calls) => {
    await startTask(page, 'Look over the checkout')
    await openReady(page)
    const drafted = { title: 'Retry the checkout twice', tracker: 'GitHub', container: 'kestrel/api', description: 'Seen on the way.' }
    await say(page, `Track this. [lead:call draft_issue ${JSON.stringify(drafted)}]`)
    await page.getByRole('button', { name: 'Edit', exact: true }).click()
    const form = page.getByRole('form', { name: 'Edit the issue draft' })
    await rewords(page, calls, 'ChangeIssueDraft', form, form.getByRole('textbox', { name: 'Title' }), 'Retry the checkout three times')
  })
})

test('a review draft reworded and refused stays in its form', async () => {
  await onGitHub(async (page, calls) => {
    await say(page, 'Review https://github.test/kestrel/api/pull/1 [coordinator:review]')
    await page.getByRole('button', { name: 'Start now', exact: true }).click()
    await openTask(page)
    // On its own screen, its first turn over: what is said now is its lead's.
    await expect(page.getByText('Review drafted', { exact: true }).filter({ visible: true }).first()).toBeVisible()
    await expect(page.getByRole('button', { name: /^Back to / })).toBeVisible()
    const drafted = { verdict: 'comment', summary: 'It retries once.', comments: [] }
    await say(page, `Review it. [lead:call draft_review ${JSON.stringify(drafted)}]`)
    await page.getByRole('button', { name: 'Edit', exact: true }).click()
    const form = page.getByRole('form', { name: 'Edit the review draft' })
    await rewords(
      page,
      calls,
      'ChangeReviewDraft',
      form,
      form.getByRole('textbox', { name: 'Summary' }),
      'It retries once, and never says so.',
    )
  })
})
