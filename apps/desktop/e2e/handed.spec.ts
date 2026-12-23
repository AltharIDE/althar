import { execFileSync } from 'node:child_process'
import { appendFileSync, existsSync, mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'

/*
 * What an agent hands back, in a real window with the fake agent
 * (`hands-back`, `streams`): a command's output in its tool call, streaming
 * while it runs; a screenshot, served from the artifact store and opened in
 * the lightbox; the document it wrote, read from the task's worktree and
 * opened beside the thread; a file it pointed at; a table in what it said;
 * and Copy.
 */

test('shows what the lead hands back: output, a screenshot, a document, a file and a table', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const repo = repository(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repo)
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await startTask(page, 'Check the refunds page')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    // Its round over, what it built is what it said last, as a person would read it before writing.
    await expect(page.getByText(/Checkout retries once when the payment call fails/).first()).toBeVisible()

    // A command whose output streams until it is stopped: open in its tool call as it comes.
    await say(page, 'streams')
    await page.getByRole('button', { name: /^Working for / }).click()
    await expect(page.getByText(/ready in \d+ ms/).first()).toBeVisible()
    await expect(page.getByRole('button', { name: /^Working for / })).toHaveAttribute('aria-expanded', 'true')
    await expect(page.getByRole('button', { name: /^Running npm run dev/ })).toHaveAttribute('aria-expanded', 'true')
    await page.still()
    await page.screenshot({ path: 'test-results/handed-streaming.png' })
    await page.getByRole('button', { name: 'Interrupt the lead', exact: true }).click()
    await expect(page.getByRole('button', { name: /^Working for / })).toHaveCount(0)

    await say(page, 'hands-back')
    // The table in what it said, the kit's own.
    await expect(page.getByRole('columnheader', { name: 'Budget' }).last()).toBeVisible()
    // The screenshot, from the artifact store at its address, drawn large with what the lead said.
    const open = page.getByRole('button', { name: /full size$/ }).last()
    await open.scrollIntoViewIfNeeded()
    await expect(open.getByRole('img')).toBeVisible()
    // The document it wrote, read from the worktree, and the file it pointed at.
    const notes = page.getByRole('article', { name: 'notes.md' })
    await notes.getByText('Refunds share the partner budget.').scrollIntoViewIfNeeded()
    await expect(notes.getByText('Refunds share the partner budget.')).toBeVisible()
    await expect(page.getByRole('article', { name: 'report.csv' })).toBeVisible()
    await page.screenshot({ path: 'test-results/handed-back.png' })

    // The screenshot opens full size, and Escape gives focus back.
    await open.click()
    const dialog = page.getByRole('dialog')
    await expect(dialog.getByRole('img')).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/handed-lightbox.png' })
    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)

    // The document opens beside the thread, from its preview, by keyboard as by pointer, as it is now: it names a file since.
    const written = execFileSync('git', ['worktree', 'list', '--porcelain'], { cwd: repo, encoding: 'utf8' })
      .split('\n')
      .filter((line) => line.startsWith('worktree '))
      .map((line) => join(line.slice('worktree '.length), 'docs', 'notes.md'))
      .find((file) => existsSync(file))
    if (written === undefined) throw new Error('No document in a worktree')
    appendFileSync(written, '\nWhy is in `README.md`.\n')
    await notes.getByRole('button', { name: 'Read in the panel' }).focus()
    await page.keyboard.press('Enter')
    const panel = page.getByRole('complementary', { name: 'notes.md' })
    await expect(panel.getByRole('columnheader', { name: 'Budget' })).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/handed-panel.png' })
    // A file it names opens over it, with the way back to it.
    await panel.getByRole('button', { name: 'Open README.md' }).click()
    const over = page.getByRole('complementary', { name: 'README.md' })
    await expect(over).toBeVisible()
    await over.getByRole('button', { name: 'Back to the document' }).click()
    await expect(over).toHaveCount(0)
    await expect(panel.getByRole('columnheader', { name: 'Budget' })).toBeVisible()
    await panel.getByRole('button', { name: /Close the panel/ }).click()
    await expect(panel).toHaveCount(0)

    // Each command's output, in its tool call: what passed, and what failed with its exit. A command drawn while it printed
    // opened by itself, and is open still: a press would shut it.
    const opened = async (command: RegExp) => {
      const row = page.getByRole('button', { name: command })
      await expect(row).toHaveAttribute('aria-expanded', /^(true|false)$/)
      if ((await row.getAttribute('aria-expanded')) !== 'true') await row.click()
    }
    await page
      .getByRole('button', { name: /[Ww]orked (for )?\d/ })
      .last()
      .click()
    await opened(/Ran npm test/)
    await expect(page.getByText(/52 passed/)).toBeVisible()
    await opened(/Ran npm run lint/)
    await expect(page.getByText(/Unexpected any/)).toBeVisible()
    await expect(page.getByText('exit 1')).toBeVisible()
    await page.screenshot({ path: 'test-results/handed-output.png' })

    // Copy, on what it said: the window may write to the clipboard, and only that. Copy takes what the lead said last in its
    // round, as it wrote it (ADR-042).
    const turn = page.getByRole('article').filter({ hasText: 'Here is what I found.' }).last()
    await turn.hover()
    await turn.getByRole('button', { name: 'Copy' }).last().click()
    await expect(turn.getByRole('button', { name: 'Copied' })).toBeVisible()
    const copied = await app.clipboardText()
    expect(copied.length).toBeGreaterThan(0)
    await expect(turn.getByText(copied.split('\n')[0]?.trim() ?? '').first()).toBeVisible()
  } finally {
    await app.close()
  }
})
