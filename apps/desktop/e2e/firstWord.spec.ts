import { mkdirSync, mkdtempSync, unlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { fileHolds } from '@althar/provider-adapters/testing'
import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch, type Loc, type Win } from './driver/driver'
import { openFirstProject, say, shown, startTask, toConversation } from './driver/flows'
import { heldAgent } from './firstWordAgent'

/*
 * Between sending and the first word back, where nothing comes back, with the fake agent slow to answer
 * (`[answers-after:20s]`): the turn ends with nothing said, interrupted or done (`[ends-after:3s]`), and Thinking goes; and
 * where the agent can't start, what was sent is kept. In the coordinator's thread and a task's. What the reply's place,
 * its motion and a held runtime show is firstWordMotion.spec.ts's. The screenshots are test-results/first-word-*.png and
 * idle-start-failed-*.png.
 */

/** The person's last message and what follows it. */
const shoot = async (page: Win, thread: Loc, name: string) => {
  const of = async (article: Loc) => {
    const box = await article.boundingBox()
    if (box === null) throw new Error('Nothing to shoot')
    return box
  }
  const from = await of(thread.getByRole('article', { name: /^You/ }).last())
  const to = await of(thread.getByRole('article').last())
  const x = Math.min(from.x, to.x) - 20
  const right = Math.max(from.x + from.width, to.x + to.width) + 20
  const clip = { x, y: from.y - 16, width: right - x, height: to.y + to.height + 20 - (from.y - 16) }
  await page.screenshot({ path: `test-results/first-word-${name}.png`, clip, animations: 'disabled' })
}

/** What the agent is thinking where its reply will start. */
const thinkingIn = (thread: Loc) => thread.getByRole('status').filter({ hasText: 'Thinking' })

/**
 * Interrupted before its first word, then done without one: each time
 * Thinking goes, stays gone with nothing running, and the composer takes
 * a new message rather than adding to a queue. It stays gone once the
 * thread is no longer busy, which it is while the runtime says a turn runs:
 * nothing after that could bring it back.
 */
const endsQuietly = async (page: Win, thread: Loc, name: string, gates: ReturnType<typeof fileHolds>) => {
  const thinking = thinkingIn(thread)
  const idle = page.getByRole('textbox', { name: /^Tell .* something/ })
  await say(page, 'Why is checkout slow? [answers-after:20s]')
  await expect(thinking).toBeVisible()
  // Shown, after its beat.
  await page.still()
  await page.getByRole('button', { name: /^Interrupt the/ }).click()
  await expect(thinking).toHaveCount(0)
  await expect(idle).toBeVisible()
  await expect(thread).not.toHaveAttribute('aria-busy', 'true')
  await expect(thinking).toHaveCount(0)
  await shoot(page, thread, `${name}-interrupted`)
  gates.close('[ends-after:3s]')
  await say(page, 'And refunds? [ends-after:3s]')
  await expect(thinking).toBeVisible()
  gates.open('[ends-after:3s]')
  await expect(thinking).toHaveCount(0)
  await expect(idle).toBeVisible()
  await expect(thread).not.toHaveAttribute('aria-busy', 'true')
  await expect(thinking).toHaveCount(0)
  await shoot(page, thread, `${name}-ended-empty`)
}

/** A task's lead, done: its thread, open on its conversation. */
const readyTask = async (page: Win) => {
  await startTask(page, 'Add a retry to checkout')
  await expect(page.getByText('Ready', { exact: true })).toBeVisible()
  await page.getByRole('button', { name: /Open task/ }).click()
  await toConversation(page)
  return page.getByRole('region', { name: 'Thread' })
}

const opened = async (env: Record<string, string> = {}) => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const held = heldAgent(home)
  const app = await launch(home, { ...held.env, ...env })
  await openFirstProject(app, repository(projects))
  return { app, page: app.window, gates: held.gates }
}

test('keeps messages accessible when the coordinator or task lead cannot start, including after reload', async () => {
  const failure = join(mkdtempSync(join(tmpdir(), 'althar-start-')), 'fail')
  writeFileSync(failure, '')
  const { app, page } = await opened({ ALTHAR_FAKE_FAIL_START: failure })
  try {
    // The coordinator starts before the message is sent. A failed start leaves the words in the composer.
    const box = page.getByRole('textbox', { name: /^Tell .* something/ })
    await say(page, 'Coordinator start failed.')
    await expect(box).toHaveValue('Coordinator start failed.')
    await expect(page.getByRole('region', { name: /queued/i })).toHaveCount(0)
    await page.screenshot({ path: 'test-results/idle-start-failed-coordinator.png' })

    unlinkSync(failure)
    await box.fill('')
    await startTask(page, 'Stopped lead', '[lead:wait]')
    await page.getByRole('button', { name: /Open task/ }).click()
    await expect(shown(page, 'Implementing', { exact: true }).first()).toBeVisible()
    await page.getByRole('button', { name: 'More for this task' }).click()
    await page
      .getByRole('menu')
      .getByRole('menuitem', { name: /Stop the task/ })
      .click()
    await expect(shown(page, 'Stopped', { exact: true }).first()).toBeVisible()
    await toConversation(page)
    const thread = page.getByRole('region', { name: 'Thread' })
    writeFileSync(failure, '')
    // A task sends first, then starts its lead. If that start fails, the accepted message stays editable.
    await say(page, 'Task start failed.')
    const queue = page.getByRole('region', { name: /queued/i })
    await expect(queue).toContainText('Task start failed.')
    await expect(thread.getByText('Task start failed.', { exact: true })).toHaveCount(0)
    await queue.screenshot({ path: 'test-results/idle-start-failed-task.png' })
    await page.reload()
    await expect(page.getByRole('region', { name: /queued/i })).toContainText('Task start failed.')
  } finally {
    await app.close()
  }
})

test('lets go of Thinking when the turn ends with nothing said, interrupted or done: in the coordinator’s thread and a task’s', async () => {
  const { app, page, gates } = await opened()
  try {
    await endsQuietly(page, page.getByRole('region', { name: 'Conversation' }), 'coordinator', gates)
    await endsQuietly(page, await readyTask(page), 'task', gates)
  } finally {
    await app.close()
  }
})
