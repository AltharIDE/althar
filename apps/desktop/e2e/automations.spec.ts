import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { holdsTo, openFirstProject, say } from './driver/flows'
import { inFront } from './driver/frame'

/*
 * Automations (ADR-061), the person's way through: asking the coordinator
 * for one, which proposes it on a card; turning it on there; finding it on
 * the project's Automations view, and on its own page, with its limits and
 * its runs; making one by hand, on an event and back on a schedule; running it now, its run on its page until
 * it made something, and its task opened from there; and pausing it. The
 * screenshots are this change's own evidence (test-results/automations-*.png).
 */

test('makes an automation by asking the coordinator, turns it on from its card, and keeps it on its own page', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    inFront(app)
    await say(page, 'Every Friday at 16:00, write release notes from what merged this week. [coordinator:automate]')

    // Proposed on a card, off until the person turns it on.
    const turnOn = page.getByRole('button', { name: 'Turn on' })
    await expect(turnOn).toBeVisible()
    // Its foot reads "Off", then the way to its limits.
    await expect(page.getByText(/^Off\b/)).toBeVisible()
    await page.screenshot({ path: 'test-results/automations-1-proposed.png', animations: 'disabled' })
    await turnOn.click()
    // Once on, the card folds to a line, with the way to its page.
    const folded = page.getByText(/is on\. It runs next/)
    await expect(folded).toBeVisible()
    const line = await folded.boundingBox()
    if (line !== null) {
      const clip = { x: line.x - 16, y: line.y - 16, width: line.width + 32, height: line.height + 32 }
      await page.screenshot({ path: 'test-results/automations-2-on.png', animations: 'disabled', clip })
    }

    // On the project's Automations view, as a card.
    await page
      .getByRole('radiogroup', { name: 'View' })
      .getByRole('radio', { name: /^Automations/ })
      .click()
    await expect(page.getByRole('heading', { name: 'Automations', level: 2 })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Release notes' })).toBeVisible()
    await page.screenshot({ path: 'test-results/automations-3-view.png', animations: 'disabled' })

    // Its own page: where it stands, what it does, its limits and its runs.
    await page.getByRole('button', { name: 'Release notes' }).click()
    await expect(page.getByRole('heading', { name: 'Limits' })).toBeVisible()
    await expect(page.getByText(/Runs next/)).toBeVisible()
    await page.screenshot({ path: 'test-results/automations-4-page.png', animations: 'disabled' })

    // Made by hand: a blank page, its prompt ready to type.
    await page.getByRole('button', { name: 'Automations', exact: true }).click()
    await page.getByRole('button', { name: 'New automation' }).click()
    await expect(page.getByRole('button', { name: 'Turn on' })).toBeVisible()
    await page.screenshot({ path: 'test-results/automations-5-new.png', animations: 'disabled' })

    // Turned on, it is made, and its own page opens.
    await holdsTo(page.getByPlaceholder('Name it'), 60)
    await page.getByPlaceholder('Name it').fill('Changelog')
    await page.getByPlaceholder('What should each run do?').fill('Write the changelog from what merged. [lead:finish] [lead:terse]')

    // As something happens: what starts it, then which of its events, a label beside the one that asks for it, and only
    // if its title reads as a pattern. Half written, none of it is made; and back on a schedule, it is as it was.
    const pick = async (button: string, choice: string) => {
      await page.getByRole('button', { name: button, exact: true }).click()
      await page.getByRole('menuitemradio', { name: choice, exact: true }).click()
    }
    await pick('On a schedule', 'An issue')
    await pick('opens', 'gets a label')
    await expect(page.getByRole('textbox', { name: 'Label' })).toBeFocused()
    await page.getByRole('button', { name: 'Turn on' }).click()
    await expect(page.getByText('Name a label first')).toBeVisible()
    await page.getByRole('textbox', { name: 'Label' }).fill('bug')
    await page.keyboard.press('Enter')
    await page.getByRole('button', { name: 'Add a filter' }).click()
    await expect(page.getByRole('textbox', { name: 'Title' })).toBeFocused()
    await page.keyboard.type('fix(')
    await page.getByRole('combobox', { name: 'How Title is compared' }).click()
    await page.getByRole('option', { name: 'matches regex' }).click()
    await expect(page.getByText('This isn’t a valid regex')).toBeVisible()
    await page.screenshot({ path: 'test-results/automations-5-event.png', animations: 'disabled' })
    await page.getByRole('button', { name: 'Remove the Title filter' }).click()
    await pick('An issue', 'On a schedule')
    await expect(page.getByRole('button', { name: 'Every weekday at 9:00' })).toBeVisible()
    await expect(page.getByText('Only if')).toHaveCount(0)
    await page.getByRole('button', { name: 'Turn on' }).click()
    const runNow = page.getByRole('button', { name: 'Run now' })
    await expect(runNow).toBeVisible()

    // Run now: its run is on its page as it goes, until it made something.
    await runNow.click()
    const runs = page.getByRole('region', { name: 'Runs' })
    // A run's row is named for its time, then how it went.
    const made = runs.getByRole('button', { name: /Made something: Changelog, / })
    await expect(made).toBeVisible()
    await runs.screenshot({ path: 'test-results/automations-6-ran.png', animations: 'disabled' })

    // Its run opens its task: an ordinary task, named for the automation and its day.
    await made.click()
    await expect(page.getByText(/^Changelog, \d+ \w+$/).first()).toBeVisible()
    await page.screenshot({ path: 'test-results/automations-7-task.png', animations: 'disabled' })

    // Back from its task, on the project's Automations view, on its page as
    // it was left; paused from there, nothing of it starts until it is turned on again.
    await page.getByRole('button', { name: 'Back to kestrel' }).click()
    await expect(page.getByRole('radiogroup', { name: 'View' }).getByRole('radio', { name: /^Automations/ })).toBeChecked()
    await expect(page.getByRole('heading', { name: 'Changelog', level: 2 })).toBeVisible()
    await page.getByRole('switch', { name: 'On' }).click()
    await expect(page.getByText('Paused', { exact: true }).first()).toBeVisible()
    await expect(page.getByRole('switch', { name: 'On' })).not.toBeChecked()
  } finally {
    await app.close()
  }
})
