import { randomUUID } from 'node:crypto'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, startTask, toConversation } from './driver/flows'

/*
 * What the coordinator's conversation offers the person quietly, kept by the runtime from work done before: a task's parts,
 * on its card, to keep as a preset by a name of the person's, with Undo; and what was picked from other tools and didn't
 * come in, each by name and why, with Try again. And, under a review bot's words in a task's thread, to trust it.
 */

const id = (kind: string) => `${kind}_${randomUUID().replaceAll('-', '')}`

/** The offer of the task's parts as the runtime makes it the third time the person sets them up, and a bringing in that left two behind. */
const offer = (home: string) => {
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'))
  try {
    const task = store.prepare('SELECT id, project_id FROM tasks LIMIT 1').get()!
    const [taskId, projectId] = [String(task.id), String(task.project_id)]
    const { actor } = store.prepare('SELECT author_actor_id AS actor FROM user_inputs LIMIT 1').get()!
    const at = new Date().toISOString()
    const parts = { folder: 'worktree', checked: 'none', shelf: 'board', lead: null, reviewer: null, brief: '' }
    store
      .prepare(
        `INSERT INTO record_events (id, project_id, aggregate_type, aggregate_id, aggregate_revision, type, payload, actor_id, occurred_at)
         VALUES (?, ?, 'project', ?, 1, 'project.preset_offered', ?, ?, ?)`,
      )
      .run(
        id('evt'),
        projectId,
        projectId,
        JSON.stringify({ signature: JSON.stringify(parts), name: 'No review', taskId }),
        String(actor),
        at,
      )
    store.prepare('DELETE FROM board_card_views WHERE task_id = ?').run(taskId)
    const thread = String(store.prepare(`SELECT id FROM threads WHERE project_id = ? AND kind = 'coordinator'`).get(projectId)!.id)
    const last = Number(store.prepare('SELECT max(sequence) AS n FROM thread_items WHERE thread_id = ?').get(thread)!.n)
    const content = {
      source: 'runtime',
      severity: 'warning',
      title: 'Not everything picked from other tools came in.',
      description: null,
      offer: {
        kind: 'bring_in',
        projectId,
        missed: [
          { name: 'fix-refunds', why: 'Its folder is gone.' },
          { name: 'Why is checkout slow?', why: 'Its transcript could not be read.' },
        ],
        worktrees: ['gone'],
        setups: [],
        conversations: [],
      },
    }
    store
      .prepare(
        `INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, content, created_at) VALUES (?, ?, ?, ?, 'notice', ?, ?)`,
      )
      .run(id('item'), projectId, thread, last + 1, JSON.stringify(content), at)
  } finally {
    store.close()
  }
}

test('keeps a task’s parts as a preset from its card, and says what didn’t come in from other tools', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  let app = await launch(home)
  try {
    await openFirstProject(app, repository(home))
    await startTask(app.window, 'Add a retry to checkout', '[lead:wait]')
    await expect(app.window.getByRole('button', { name: /Open task/ })).toBeVisible()
    await app.close()
    offer(home)
    app = await launch(home)
    const page = app.window
    const talk = page.getByRole('region', { name: 'Conversation' })
    await page
      .getByRole('navigation', { name: 'Projects' })
      .getByRole('button', { name: /^kestrel/ })
      .click()

    // What didn't come in: each by name and why, and Try again, said under way or done from the press.
    await expect(talk.getByText('Not everything picked from other tools came in.')).toBeVisible()
    await expect(talk.getByText('fix-refunds')).toBeVisible()
    await expect(talk.getByText('Its transcript could not be read.')).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/offered.png' })
    await talk.getByRole('button', { name: 'Try again' }).click()
    await expect(talk.getByRole('button', { name: 'Try again' })).toHaveCount(0)

    // The task's parts, kept by a name of the person's, which its card then says, and taken back.
    await talk.getByRole('button', { name: 'Keep as a preset' }).click()
    const form = page.getByRole('dialog', { name: 'Keep as a preset' })
    const name = form.getByRole('textbox')
    await expect(name).toHaveValue('No review')
    await name.fill('Quick')
    await page.still()
    await page.screenshot({ path: 'test-results/offered-form.png' })
    await name.press('Enter')
    await expect(form).toHaveCount(0)
    await expect(talk.getByText(/Quick/)).toBeVisible()
    await talk.getByRole('button', { name: 'Undo' }).click()
    await expect(talk.getByRole('button', { name: 'Keep as a preset' })).toBeVisible()
  } finally {
    await app.close()
  }
})

/** What a review bot said on the task's pull request, the first the project heard of it, as the runtime records it. */
const botSaid = (home: string) => {
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'))
  try {
    const { thread, project } = store
      .prepare('SELECT id AS thread, project_id AS project FROM threads WHERE task_id IS NOT NULL LIMIT 1')
      .get()!
    const last = Number(store.prepare('SELECT max(sequence) AS n FROM thread_items WHERE thread_id = ?').get(String(thread))!.n)
    const content = {
      source: 'github',
      kind: 'comment',
      from: 'coderabbitai[bot]',
      where: 'PR #1',
      text: 'The retry has no limit.',
      verdict: null,
      path: null,
      line: null,
      passed: null,
      failed: null,
      failing: [],
      logs: [],
      url: null,
      outsider: false,
      bot: { login: 'coderabbitai[bot]', name: 'CodeRabbit', trusted: false },
    }
    store
      .prepare(
        `INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, content, created_at) VALUES (?, ?, ?, ?, 'arrival', ?, ?)`,
      )
      .run(id('item'), String(project), String(thread), last + 1, JSON.stringify(content), new Date().toISOString())
  } finally {
    store.close()
  }
}

test('trusts a review bot from under what it said, and says there that the lead hears it from now on', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  let app = await launch(home)
  try {
    await openFirstProject(app, repository(home))
    await startTask(app.window, 'Add a retry to checkout')
    await expect(app.window.getByText('Ready', { exact: true })).toBeVisible()
    await app.close()
    botSaid(home)
    app = await launch(home)
    const page = app.window
    await page
      .getByRole('navigation', { name: 'Projects' })
      .getByRole('button', { name: /^kestrel/ })
      .click()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await expect(page.getByText('The lead doesn’t hear CodeRabbit: this project doesn’t trust it yet.')).toBeVisible()
    await page.getByRole('button', { name: 'Trust CodeRabbit' }).click()
    await expect(page.getByText('Trusted. The lead hears what CodeRabbit says from now on.')).toBeVisible()
    await expect(page.getByRole('button', { name: 'Trust CodeRabbit' })).toHaveCount(0)
    await page.still()
    await page.screenshot({ path: 'test-results/offered-trusted.png' })
  } finally {
    await app.close()
  }
})
