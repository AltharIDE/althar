import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { askAboutMore, connectGitHub, openFirstProject, say, shown, startTask, toConversation } from './driver/flows'

/*
 * A task's Graph face (ADR-054), in a real window with the fake agents and
 * the fake GitHub: a planned task's review finds something, its lead settles
 * it, the review passes and its draft pull request opens; its graph has a
 * lane for each agent and the steps in the order they ran. The review that
 * found something opens in the code, its finding under its line, from its
 * card and from the conversation; one that passed opens its report. A round's marker goes to what started it in the conversation, and
 * a Ship shows as a second round (a task is a conversation plus parts): the
 * person talked with its lead, a turn and not a round, then shipped what it
 * committed. A report goes to its place in the conversation. The screenshots
 * it takes are this change's own evidence (test-results/graph-*.png).
 */

test('a task’s steps as a graph: a lane for each agent, a card’s report, and a Ship as a second round', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const remote = join(home, 'api.git')
  execFileSync('git', ['init', '-q', '--bare', '-b', 'main', remote])
  execFileSync('git', ['remote', 'add', 'origin', 'https://github.test/kestrel/api.git'], { cwd: repo })
  execFileSync('git', ['push', '-q', remote, 'main'], { cwd: repo })
  const app = await launch(home, { ALTHAR_FAKE_REMOTE: remote })
  const page = app.window
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repo)
    await connectGitHub(page)

    // Planned with a review that finds something: implemented, reviewed, settled, reviewed again, its draft opened.
    await say(page, 'Add a retry to the checkout call. [coordinator:plan] [lead:finish] [lead:edit] [review:findings]')
    await page.getByRole('button', { name: 'Start now' }).click()
    await expect(page.getByText('PR #1')).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()

    // Its Graph face, from the header's switch: the lead's lane, the reviewer's, Althar's; five steps in the order they ran.
    await expect(page.getByRole('radiogroup', { name: 'Face' }).getByRole('radio', { name: /Graph/ })).toBeVisible()
    await page.keyboard.press('g')
    const graph = page.getByRole('region', { name: 'The task’s steps' })
    await expect(graph).toBeVisible()
    // Its steps' list, not the strip of what started each round.
    const steps = graph
      .getByRole('list')
      .filter({ has: page.getByRole('button', { name: /Review 1/ }) })
      .getByRole('listitem')
    await expect(steps).toHaveCount(5)
    await expect(steps.filter({ hasText: 'Review 1' })).toContainText('1 finding')
    await expect(steps.filter({ hasText: 'Draft #1' })).toHaveCount(1)
    await page.mouse.move(1400, 880)
    await graph.screenshot({ path: 'test-results/graph-planned.png', animations: 'disabled' })

    // A review that found something opens in the code: its finding under its line, settled by the lead.
    await graph.getByRole('button', { name: /Review 1/ }).click()
    const changes = page.getByRole('dialog', { name: 'Changes' })
    await expect(changes).toBeVisible()
    const note = changes.getByRole('article').filter({ hasText: 'The heading is wrong.' })
    await expect(note).toHaveAttribute('aria-current', 'true')
    await expect(note).toContainText('Fixed')
    await expect(changes.getByText('1 fixed')).toBeVisible()
    await expect(changes.getByRole('navigation', { name: 'Changed files' }).getByRole('button').first()).toContainText('README.md')
    await page.screenshot({ path: 'test-results/graph-findings.png', animations: 'disabled' })
    await page.keyboard.press('Escape')
    await expect(changes).toHaveCount(0)

    // In the conversation, the review is a line; opened, its finding is a line, opening it there too.
    await toConversation(page)
    await page.getByRole('button', { name: /^Review.*1 finding/ }).click()
    await page.getByRole('button', { name: /The heading is wrong\./ }).click()
    await expect(note).toHaveAttribute('aria-current', 'true')
    await page.screenshot({ path: 'test-results/graph-findings-from-conversation.png', animations: 'disabled' })
    await page.keyboard.press('Escape')
    await page.getByRole('radiogroup', { name: 'Face' }).getByRole('radio', { name: /Graph/ }).click()

    // A review that passed opens its report beside it, and the way to it in the conversation.
    await graph.getByRole('button', { name: /Review 2/ }).click()
    const report = page.getByRole('dialog', { name: 'Review 2' })
    await expect(report).toBeVisible()
    await expect(report.getByText('The change holds.')).toBeVisible()
    await expect(report.getByRole('button', { name: 'Show in the conversation' })).toBeVisible()
    await page.screenshot({ path: 'test-results/graph-report.png', animations: 'disabled' })
    // Its way to the conversation: the review's line there, in view, focused and opened.
    await report.getByRole('button', { name: 'Show in the conversation' }).click()
    await expect(page.getByRole('radiogroup', { name: 'Face' }).getByRole('radio', { name: /Conversation/ })).toBeChecked()
    const reviewed = page.getByRole('button', { name: /^Review.*Passed/ })
    await expect(reviewed).toBeInViewport()
    await expect(reviewed).toHaveAttribute('aria-expanded', 'true')
    await page.getByRole('radiogroup', { name: 'Face' }).getByRole('radio', { name: /Graph/ }).click()

    // The round's marker goes to what started it: the request the conversation opens with.
    await graph.getByRole('button', { name: /You asked/ }).click()
    await expect(page.getByRole('radiogroup', { name: 'Face' }).getByRole('radio', { name: /Conversation/ })).toBeChecked()

    // The person asks for more: a turn, not a round, so the graph has none for it; what its lead commits waits for Ship.
    await toConversation(page)
    await say(page, 'Also log each retry. tidy pls [lead:commit]')
    const header = page.getByRole('banner', { name: 'Add a retry to the checkout call' })
    await expect(header.getByRole('button', { name: 'Ship', exact: true })).toBeVisible()

    // Shipped from the header: a second round, the person's Ship its marker, its review in the reviewer's lane and the push after.
    await header.getByRole('button', { name: 'Ship', exact: true }).click()
    await page.getByRole('radiogroup', { name: 'Face' }).getByRole('radio', { name: /Graph/ }).click()
    await expect(graph.getByRole('button', { name: /You shipped/ })).toBeVisible()
    await expect(shown(page, 'Ready to accept', { exact: true })).toBeVisible()
    await page.mouse.move(1400, 880)
    await graph.screenshot({ path: 'test-results/graph-shipped.png', animations: 'disabled' })
  } finally {
    await app.close()
  }
})

test('a step that waits on a permission is answered from the graph by its keys', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repository(home))
    await askAboutMore(page)
    await startTask(page, 'Deploy the checkout', '[lead:permission] [lead:finish]')
    await page.getByRole('button', { name: /^Answer/ }).click()
    await expect(page.getByRole('radiogroup', { name: 'Face' })).toBeVisible()
    await page.getByRole('radiogroup', { name: 'Face' }).getByRole('radio', { name: /Graph/ }).click()
    const graph = page.getByRole('region', { name: 'The task’s steps' })
    await graph.getByRole('button', { name: /Implement/ }).click()
    const step = page.getByRole('dialog', { name: /Implement/ })
    await expect(step.getByText('make deploy').first()).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/graph-permission.png', animations: 'disabled' })
    await page.keyboard.press('3')
    await expect(step.getByRole('radio', { name: /No, and never allow/ })).toBeChecked()
    await page.keyboard.press('1')
    await expect(step.getByRole('radio', { name: /Yes, this once/ })).toBeChecked()
    await page.keyboard.press('Enter')
    await expect(step.getByRole('button', { name: /^Allow/ })).toHaveCount(0)
    await expect(graph.getByRole('button', { name: /Implement/ })).not.toContainText('asks you')
  } finally {
    await app.close()
  }
})
