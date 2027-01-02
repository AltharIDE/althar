import { execFileSync } from 'node:child_process'
import { appendFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch, type Win } from './driver/driver'
import { connectGitHub, openFirstProject, say, showPanes, toConversation } from './driver/flows'
import { worktreeOf } from './support'

/*
 * One merge of a task's two pull requests, in a real window with the fake agent and the fake GitHub: asked for in the task's
 * own thread, refused by GitHub on the first, the task is the person's again, with why and the button on its card; once GitHub
 * takes it, the button merges both, in the order the card shows them.
 */

const git = (cwd: string, ...args: ReadonlyArray<string>) =>
  execFileSync('git', ['-c', 'user.name=Lead', '-c', 'user.email=lead@althar.test', ...args], { cwd, encoding: 'utf8' }).trim()

const outputs = (page: Win) =>
  page
    .getByRole('radiogroup', { name: 'Face' })
    .getByRole('radio', { name: /Outputs/ })
    .click()

test('a task’s one merge, refused on the first of two: back with the person, then both merged in order', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const folder = join(home, 'kestrel')
  mkdirSync(folder)
  const remotes: Record<string, string> = {}
  for (const name of ['api', 'web']) {
    const repo = repository(folder, name)
    const remote = join(home, `${name}.git`)
    remotes[name] = remote
    execFileSync('git', ['init', '-q', '--bare', '-b', 'main', remote])
    execFileSync('git', ['remote', 'add', 'origin', `https://github.test/kestrel/${name}.git`], { cwd: repo })
    execFileSync('git', ['push', '-q', remote, 'main'], { cwd: repo })
  }
  const refuses = join(home, 'refuses')
  writeFileSync(refuses, 'At least one approving review is required')
  const atWork = join(home, 'lead-goes-on')
  const app = await launch(home, {
    ALTHAR_FAKE_AGENT_HELD: JSON.stringify({ '[lead:slowly]': atWork }),
    ALTHAR_FAKE_REMOTE_API: remotes.api ?? '',
    ALTHAR_FAKE_REMOTE_WEB: remotes.web ?? '',
    ALTHAR_FAKE_CHECKS: JSON.stringify([{ name: 'test', state: 'passed' }]),
    ALTHAR_FAKE_REFUSED: JSON.stringify({ merge: refuses }),
  })
  const page = app.window
  /** A row of what Althar keeps, as its tools would give the lead its ids. */
  const kept = (sql: string) => {
    const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
    try {
      return String(Object.values(store.prepare(sql).get() ?? { none: '' })[0])
    } finally {
      store.close()
    }
  }
  const stops = page.getByRole('list', { name: 'In the order they merge' }).getByRole('listitem')
  const work = page.getByRole('region', { name: 'The project’s work' })
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, folder)
    await connectGitHub(page)

    // Its plan changes both, and a pull request opens for each.
    await say(page, 'Share the retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish]')
    await expect(page.getByRole('button', { name: 'Start now' })).toBeVisible()
    for (const name of ['api', 'web']) {
      await expect.poll(() => worktreeOf(home, 'share-the-retry', name)).not.toBe('')
      const at = worktreeOf(home, 'share-the-retry', name)
      appendFileSync(join(at, 'retry.txt'), 'Retry\n')
      git(at, 'add', '-A')
      git(at, 'commit', '-q', '-m', `Retry in ${name}`)
    }
    await page.getByRole('button', { name: 'Start now' }).click()
    await page.getByRole('button', { name: /Open task/ }).click()
    await outputs(page)
    await page.getByRole('button', { name: 'Mark both ready for review' }).click()
    await expect(page.getByRole('button', { name: /^Accept and merge/ })).toBeVisible()
    await expect(stops).toHaveCount(2)
    await expect(stops.nth(0)).toHaveText(/api/)
    await expect(stops.nth(1)).toHaveText(/web/)

    // "Merge it": its lead asks for the one merge, and GitHub refuses the first.
    await toConversation(page)
    // Both its messages wait while its lead is at work, and go to it in one turn: a merge is taken only on one of that turn's.
    await say(page, 'Where does it stand? [lead:slowly]')
    const turnOf = (words: string) =>
      kept(`SELECT d.id || ' ' || d.state FROM user_inputs u JOIN turn_delivery_inputs i ON i.user_input_id = u.id
        JOIN turn_deliveries d ON d.id = i.delivery_id WHERE u.body LIKE '${words}%'`)
    await expect.poll(() => turnOf('Where does it stand')).toMatch(/ delivered$/)
    await say(page, 'Merge it once it’s green.')
    const message = () => kept(`SELECT id FROM user_inputs WHERE body LIKE 'Merge it once%'`)
    await expect.poll(message).not.toBe('')
    await say(page, `[lead:call merge_pull_request {"message":"${message()}"}]`)
    await expect.poll(() => kept(`SELECT count(*) FROM user_inputs WHERE body LIKE '[lead:call merge_pull_request%'`)).toBe('1')
    writeFileSync(atWork, '')
    const merges = () =>
      kept(`SELECT group_concat(step_key || ' ' || state, ', ') FROM (SELECT step_key, state FROM errand_steps ORDER BY position)`)
    await expect.poll(merges).toBe('merge waiting, merge-2 waiting')

    // Its thread's lines link the pull requests they name, and what was kept opens to the person's own words.
    const thread = page.getByRole('region', { name: 'Thread' })
    for (const name of ['PR #1', 'PR #2']) await expect(thread.getByRole('link', { name, exact: true })).toBeVisible()
    await thread.getByRole('button', { name: /^Kept an errand/ }).click()
    await thread.getByRole('button', { name: 'Details' }).click()
    await expect(page.getByText(/You said: “Merge it once it’s green\.”/)).toBeVisible()

    // The task is the person's: why on the one it is stuck on, nothing said of the other, and the button there.
    await outputs(page)
    await expect(stops.nth(0)).toContainText('At least one approving review is required')
    await expect(stops.nth(1)).not.toContainText(/approving review|Merges/)
    await expect(page.getByRole('button', { name: 'Don’t merge' })).toHaveCount(0)
    const press = page.getByRole('button', { name: /^Accept and merge/ })
    await expect(press).toBeEnabled()
    await page.mouse.move(1400, 300)
    await page.screenshot({ path: 'test-results/task-merge-refused.png', animations: 'disabled' })
    await page.getByRole('button', { name: 'Back to api' }).click()
    await showPanes(page, { conversation: false, board: true })
    await expect(work.getByText('Ready to accept')).toBeVisible()
    await expect(work.getByText(/Merging|Merges/)).toHaveCount(0)

    // GitHub takes it now: one press of the button merges both, the first its card shows first.
    rmSync(refuses)
    await work.getByRole('button', { name: 'Share the retry' }).click()
    await outputs(page)
    await press.click()
    const merged = () =>
      kept(`SELECT group_concat(json_extract(content, '$.where'), ', ') FROM
        (SELECT content FROM thread_items WHERE kind = 'arrival' AND json_extract(content, '$.kind') = 'merged' ORDER BY rowid)`)
    await expect.poll(merged).toBe('PR #1, PR #2')
    await expect(page.getByRole('button', { name: /^Accept and merge|Don’t merge/ })).toHaveCount(0)
    await expect(page.getByText(/approving review/).filter({ visible: true })).toHaveCount(0)
    await page.mouse.move(1400, 300)
    await page.screenshot({ path: 'test-results/task-merge-both-in.png', animations: 'disabled' })
  } finally {
    await app.close()
  }
})
