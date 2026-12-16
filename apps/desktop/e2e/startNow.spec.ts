import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { COUNTDOWN, launch, openFirstProject, planCard, planTask, startPlan } from './support'

/*
 * Start now pressed on a plan whose countdown already ticks, as a slow runner's test meets it (#1493): the countdown's
 * ring and bar start a new easing each second until the plan starts by itself, so a press that waited for the window to
 * be still waited by chance, up to past the countdown, when Start now is gone. It is pressed at once.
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
    // The countdown ticks: an easing of its own runs on the card.
    await expect
      .poll(() =>
        plan.evaluate(
          (card, countdown) =>
            card
              .getAnimations({ subtree: true })
              .some(
                (one) =>
                  one.playState === 'running' && one.effect instanceof KeyframeEffect && one.effect.target?.closest(countdown) != null,
              ),
          COUNTDOWN,
        ),
      )
      .toBe(true)
    // Pressed well within the 25 s the countdown gives: waiting on the countdown's own easings took 6 to 16 s here.
    const began = Date.now()
    await startPlan(page, title)
    expect(Date.now() - began).toBeLessThan(5_000)
    await expect(plan.getByRole('button', { name: 'Start now', exact: true })).toHaveCount(0)
  } finally {
    await electronApp.close()
  }
})
