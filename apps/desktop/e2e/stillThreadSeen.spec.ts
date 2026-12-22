import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { budget } from '@althar/testing/budget'
import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, showPanes, shown, startTask } from './driver/flows'

/*
 * A still thread stays still, as the person sees it: while a task's card above the view changes as its task finishes, the
 * messages in view stay where they stand, looked at several times a second for a while. stillThread.spec.ts watches every
 * frame of Electron's, and every animation that starts, for a whole minute.
 */

/** How long it is watched, before the task above finishes and after, and how often it is looked at, in ms. */
const WATCH = 10_000
const LOOK = 150

test('messages in view stay where they stand as a task above them finishes', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  // The lead of a task above the messages in view works until the spec lets it finish.
  const done = join(home, 'lead-done')
  const app = await launch(home, { ALTHAR_FAKE_AGENT_HELD: JSON.stringify({ '[lead:slowly]': done }) })
  const page = app.window
  try {
    await page.setSize(1280, 900)
    await openFirstProject(app, repository(home))
    await startTask(page, 'Keep working on the docs', '[lead:slowly] [lead:finish]')
    for (let i = 1; i <= 8; i++) {
      await say(page, `Question number ${i} about the project?`)
      await expect(shown(page, `Question number ${i} about the project?`).first()).toBeVisible()
    }
    const asked = page.getByRole('article', { name: 'You' }).filter({ hasText: 'Question number 8' }).last()
    const reply = page.getByRole('article', { name: 'Coordinator' }).filter({ hasText: 'Question number 8' }).last()
    await expect(reply).toBeVisible()
    await page.still()

    const places = async () =>
      [(await asked.boundingBox())?.y, (await reply.boundingBox())?.y].map((y) => (y === undefined ? null : Math.round(y)))
    const stood = await places()
    expect(stood).not.toContain(null)
    const moves: Array<string> = []
    const watch = async () => {
      const end = performance.now() + WATCH
      // The span is what the spec watches for: looked at until it has gone by.
      await expect
        .poll(
          async () => {
            const now = await places()
            if (JSON.stringify(now) !== JSON.stringify(stood)) moves.push(`${JSON.stringify(stood)} → ${JSON.stringify(now)}`)
            return performance.now() >= end
          },
          { intervals: [LOOK], timeout: budget.large },
        )
        .toBe(true)
    }
    await watch()
    writeFileSync(done, '')
    await watch()
    expect(moves).toEqual([])
    // It did finish, out of view above them: it waits on the person.
    await showPanes(page, { conversation: false, board: true })
    const needs = page.getByRole('region', { name: 'The project’s work' }).getByRole('region', { name: /^Needs you/ })
    await expect(needs.getByRole('button', { name: 'Keep working on the docs', exact: true })).toBeVisible()
  } finally {
    await app.close()
  }
})
