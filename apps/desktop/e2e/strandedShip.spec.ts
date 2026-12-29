import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { budget } from '@althar/testing/budget'
import { expect, type Page, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { connectGitHub, launch, openFirstProject, quitAnyway, say, SHIP_ON_CARD, showPanes, startTask, toConversation } from './support'

/*
 * A task's clock while its Ship's review waits for a place (DEV-362), in a real window on a machine that runs one agent at
 * once: it counts from the Ship, on a task still open and on one whose pull request merged. And where an earlier Althar left
 * such a Ship waiting on a merged task kept done, reopening Althar ends it: no review pending, its clock stopped at when the
 * task settled. The screenshots are this change's evidence (test-results/stranded-ship-*.png).
 */

const TITLE = 'Add a retry'
const BRANCH = 'althar/add-a-retry'

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Host', '-c', 'user.email=host@althar.test', ...args], { cwd, encoding: 'utf8' }).trim()

const header = (page: Page) => page.locator(`header[aria-label="${TITLE}"]`)

/** Where the task stands, while its steps run: hovered, its card says who does each and for how long. */
const steps = (page: Page) => header(page).locator('[data-status] [tabindex="0"]')

/** How long the task has run, in seconds, as its header's card of steps says while its review waits. */
const seconds = async (page: Page) => {
  const card = page.getByText('Review', { exact: true }).filter({ visible: true }).last().locator('xpath=../..')
  const said = (await card.innerText()).match(/(\d+)s\b/)
  return said === null ? null : Number(said[1])
}

/** The Ship as an Althar before DEV-362 left it 26 days ago: its review waiting, on a task still done since five days before. */
const leaveAsBefore = (home: string) => {
  // The runtime may still be closing it as the window's process has gone.
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { timeout: budget.medium })
  try {
    const ago = (days: number) => new Date(Date.now() - days * 86_400_000).toISOString()
    const task = String(store.prepare('SELECT id FROM tasks WHERE title = ?').get(TITLE)?.id)
    const ran = (at: string, which: string) => {
      store
        .prepare(`UPDATE run_attempts SET started_at = ? WHERE run_id IN (SELECT id FROM runs WHERE task_id = ? AND ${which})`)
        .run(at, task)
      store.prepare(`UPDATE runs SET created_at = ? WHERE task_id = ? AND ${which}`).run(at, task)
    }
    ran(ago(32), "state <> 'running'")
    ran(ago(26), "state = 'running'")
    store
      .prepare(
        `UPDATE node_attempts SET state = 'held', hold_reason = 'machine_busy', provider_session_id = NULL, output = ?
          WHERE state IN ('admitted', 'running') AND node_id IN (SELECT n.id FROM nodes n JOIN workflow_executions e ON e.id = n.execution_id
            JOIN runs r ON r.id = e.run_id WHERE r.task_id = ? AND r.state = 'running')`,
      )
      .run(JSON.stringify({ place: { how: 'next' }, since: ago(26) }), task)
    store.prepare("UPDATE tasks SET state = 'done', settled_at = ? WHERE id = ?").run(ago(31), task)
  } finally {
    store.close()
  }
}

/** Opens the task again in a window opened again, which shows where the person was: the task, or its project's work. */
const openAgain = async (page: Page) => {
  await page.getByRole('navigation', { name: 'Projects' }).getByText('kestrel').click()
  const card = page.getByRole('region', { name: 'The project’s work' }).getByRole('button', { name: TITLE, exact: true })
  await expect(card.or(header(page)).first()).toBeVisible()
  if (!(await header(page).isVisible())) await card.click()
  await toConversation(page)
}

const shoot = (page: Page, name: string) =>
  page.screenshot({
    path: `test-results/stranded-ship-${name}.png`,
    animations: 'disabled',
    scale: 'css',
    clip: { x: 0, y: 0, width: 1180, height: 420 },
  })

for (const merged of [false, true])
  test(`a waiting Ship's clock counts from it, on ${merged ? 'a merged task, and stops once an old one is ended' : 'an open task'}`, async () => {
    const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
    const repo = repository(home)
    const remote = join(home, 'api.git')
    execFileSync('git', ['init', '-q', '--bare', '-b', 'main', remote])
    execFileSync('git', ['remote', 'add', 'origin', 'https://github.test/kestrel/api.git'], { cwd: repo })
    execFileSync('git', ['push', '-q', remote, 'main'], { cwd: repo })
    const name = merged ? 'merged' : 'open'
    const env = { ALTHAR_FAKE_REMOTE: remote, ALTHAR_MACHINE: '3,7' }
    const first = await launch(home, env)
    const { page } = first
    try {
      await page.setViewportSize({ width: 1180, height: 800 })
      await openFirstProject(first.electronApp, page, repo)
      await connectGitHub(page)
      await say(page, `${TITLE}. [coordinator:plan] [lead:finish] [lead:edit] [review:pass] [review:wait-later]`)
      await page.getByRole('button', { name: 'Start now' }).click()
      await expect(page.getByText('PR #1').first()).toBeVisible()
      await page.getByRole('button', { name: /Open task/ }).click()
      if (merged) {
        await page.getByRole('button', { name: 'Mark ready for review' }).click()
        await page.getByRole('button', { name: 'Accept and merge' }).click()
        const clone = mkdtempSync(join(tmpdir(), 'althar-e2e-merge-'))
        execFileSync('git', ['clone', '-q', remote, clone])
        git(clone, 'merge', '-q', '--squash', `origin/${BRANCH}`)
        git(clone, 'commit', '-q', '-m', `Merge ${BRANCH}`)
        git(clone, 'push', '-q', 'origin', 'main')
        await expect(header(page).getByText('Done', { exact: true })).toBeVisible()
      }
      // What its lead commits on the person's word waits for Ship, as another task then takes the one place there is.
      await toConversation(page)
      // The merged task's reviewer starts afresh, with these words in its brief: they keep it reading, as the first ones do the open one's.
      await say(page, 'Make it retry twice. [lead:finish] [review:wait]')
      const toOutputs = () =>
        page
          .getByRole('radiogroup', { name: 'Face' })
          .getByRole('radio', { name: /Outputs/ })
          .click()
      await toOutputs()
      await expect(page.getByRole('button', { name: SHIP_ON_CARD })).toBeVisible()
      await page.getByRole('button', { name: 'Back to kestrel' }).click()
      await startTask(page, 'Hold the place', '[lead:wait]')
      await showPanes(page, { conversation: false, board: true })
      const work = page.getByRole('region', { name: 'The project’s work' })
      await expect(work.getByRole('region', { name: 'Running' }).getByText('Hold the place')).toBeVisible()
      await work.getByRole('button', { name: TITLE, exact: true }).click()
      await toOutputs()
      await page.getByRole('button', { name: SHIP_ON_CARD }).click()

      // It waits its turn, said without a clock: nothing of it runs yet.
      await expect(header(page).getByText(/^Waiting · /)).toBeVisible()
      await shoot(page, `queued-${name}`)

      // The other task stopped, its place frees and the review starts, its clock counting from this Ship.
      await page.getByRole('button', { name: 'Back to kestrel' }).click()
      await work.getByRole('button', { name: 'Hold the place', exact: true }).click()
      await page.getByRole('button', { name: 'More for this task' }).click()
      await page.getByRole('menuitem', { name: /Stop the task/ }).click()
      await page.getByRole('button', { name: 'Back to kestrel' }).click()
      await work.getByRole('button', { name: TITLE, exact: true }).click()
      await steps(page).hover()
      await expect.poll(() => seconds(page)).not.toBeNull()
      const began = (await seconds(page)) ?? 0
      await expect.poll(() => seconds(page)).toBeGreaterThan(began)
      await shoot(page, `reviewing-${name}`)
    } finally {
      await quitAnyway(first.electronApp, first.child)
    }
    if (!merged) return

    leaveAsBefore(home)
    const again = await launch(home, env)
    try {
      await again.page.setViewportSize({ width: 1180, height: 800 })
      await openAgain(again.page)
      await expect(again.page.getByText('A Ship left waiting on this task has ended. Nothing went up.')).toBeVisible()
      // Nothing under way, so no card of steps and no clock: ready, its commit still the person's to ship.
      await expect(header(again.page).getByText(/^\d commits? not shipped$/)).toBeVisible()
      await expect(steps(again.page)).toHaveCount(0)
      await expect(again.page.getByText(/\d+d\b/)).toHaveCount(0)
      await shoot(again.page, 'recovered')
    } finally {
      await quitAnyway(again.electronApp, again.child)
    }
  })
