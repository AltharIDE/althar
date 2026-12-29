import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { expect, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { COUNTDOWN, launch, openFirstProject, planCard, planTask, startPlan } from './support'

/** Who started the plan of the task titled `title`, as the store records it: the person, or Althar once its countdown ended. */
const startedBy = (home: string, title: string) => {
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
  try {
    return store
      .prepare(
        `SELECT a.kind FROM record_events e JOIN actors a ON a.id = e.actor_id
        JOIN task_plans p ON p.id = e.aggregate_id JOIN tasks k ON k.id = p.task_id
        WHERE e.type = 'task_plan.accepted' AND k.title = ?`,
      )
      .all(title)
      .map(({ kind }) => kind)
  } finally {
    store.close()
  }
}

/*
 * Start now pressed on a plan whose countdown already ticks, as a slow runner's test meets it (#1493): the countdown's
 * ring and bar start a new easing each second until the plan starts by itself, so a press that waited for the window to
 * be still went through only in a frame between two of them, or never. Here the ring and the bar are kept moving with no
 * such frame, past the countdown's end, so a press that waits for them never comes, on any machine. That the press is what
 * started the plan is read from the store, as the countdown would start it too.
 */
test('Start now is pressed at once on a plan whose countdown already ticks', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const { electronApp, page } = await launch(home)
  try {
    await openFirstProject(electronApp, page, repository(home))
    const title = 'Add a retry to the checkout call'
    await planTask(page, title)
    const plan = planCard(page, title)
    await expect(plan.getByRole('button', { name: 'Start now', exact: true })).toBeVisible()
    const countdown = plan.locator(COUNTDOWN)
    await expect(countdown).toHaveCount(2)
    // It ticks: its ring and its bar each ease down.
    await expect
      .poll(() =>
        countdown.evaluateAll((parts) =>
          parts.every((part) => part.getAnimations({ subtree: true }).some((one) => one.playState === 'running')),
        ),
      )
      .toBe(true)
    // Each is kept moving by an animation that ends, as an easing does, but not before the plan would start by itself. As
    // Start now is pressed, how many of them the window still runs is noted: the press may take the card away.
    const press = await plan.evaluateHandle((card, countdown) => {
      const kept = [...card.querySelectorAll(countdown)].map((part) => part.animate({ opacity: [1, 1] }, 600_000))
      const noted: { moving?: number } = {}
      document.addEventListener(
        'click',
        () => {
          const running = document.getAnimations()
          noted.moving = kept.filter((one) => one.playState === 'running' && running.includes(one)).length
        },
        { capture: true, once: true },
      )
      return noted
    }, COUNTDOWN)
    await startPlan(page, title)
    expect(await press.evaluate((noted) => noted.moving)).toBe(2)
    await expect(plan.getByRole('button', { name: 'Start now', exact: true })).toHaveCount(0)
    // The press started it, not its countdown.
    await expect.poll(() => startedBy(home, title)).toEqual(['person'])
  } finally {
    await electronApp.close()
  }
})
