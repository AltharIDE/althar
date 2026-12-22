import { mkdtempSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { _electron as electron, type ElectronApplication, expect as playwrightExpect, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, shown, startTask, toConversation } from './driver/flows'
import { displaySwitches } from './support'

test('a task opens an app that isn’t open by its name and reads it, and hears what was wrong with a call it got wrong', async () => {
  // On the test desktop, where Planner is installed and closed.
  test.skip(process.env.ALTHAR_TEST_NATIVE_COMPUTER !== undefined, 'Planner is the test desktop’s.')
  const home = mkdtempSync(join(tmpdir(), 'althar-computer-launch-'))
  const repo = repository(home)
  const app = await launch(home, { ALTHAR_TEST_COMPUTER: '1' })
  const page = app.window
  try {
    await openFirstProject(app, repo)
    await startTask(page, 'Read my planner')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await say(page, '[lead:computer-launch] What’s on my Planner today?')

    const computer = page.getByRole('region', { name: 'Computer use' })
    await computer.getByRole('button', { name: 'Allow for this turn' }).click()

    await expect(
      shown(page, /launch: launch takes no target; app is missing\. For example \{"op":"launch","app":"Akiflow"\}\./),
    ).toBeVisible()
    await expect(shown(page, /Opened Planner\. Its windows: \[\{"id":"[0-9a-f-]{36}","app":"Planner","title":"Today"\}\]/)).toBeVisible()
    await expect(shown(page, /e2 button "Import note"/)).toBeVisible()
    await expect(computer.getByText('Computer use stopped.')).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/computer-use-launch.png' })
  } finally {
    await app.close()
  }
})

test('a task asks once to use the computer, transfers a note between two apps and keeps a screenshot that opens full size', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-computer-'))
  const repo = repository(home)
  const file = join(home, 'handoff.txt')
  const native = process.env.ALTHAR_TEST_NATIVE_COMPUTER
  const fixtures: Array<ElectronApplication> = []
  const app = await launch(home, {
    ALTHAR_TEST_COMPUTER: native === '1' || native === 'portable' ? '0' : '1',
  })
  const page = app.window
  try {
    if (native === 'portable') {
      const fixtureApp = join(import.meta.dirname, 'fixtures', 'computerApp', 'main.cjs')
      for (const kind of ['Writer', 'Reader']) {
        const fixture = await electron.launch({
          args: [fixtureApp, ...(process.getuid?.() === 0 ? ['--no-sandbox'] : []), ...displaySwitches],
          env: { ...process.env, ALTHAR_FIXTURE_KIND: kind, ALTHAR_FIXTURE_FILE: file },
        })
        fixtures.push(fixture)
        await playwrightExpect((await fixture.firstWindow()).getByRole('textbox', { name: 'Note' })).toBeVisible()
      }
    }
    await openFirstProject(app, repo)
    await startTask(page, 'Verify the desktop report')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await say(
      page,
      `[lead:computer] ${native === 'portable' ? '[computer:visual-fixture] ' : ''}Verify the report using Writer and Reader.`,
    )

    const computer = page.getByRole('region', { name: 'Computer use' })
    await expect(computer.getByRole('button', { name: 'Allow for this turn' })).toBeVisible()
    await computer.screenshot({ path: 'test-results/computer-use-approval.png' })
    await computer.getByRole('button', { name: 'Allow for this turn' }).click()

    await expect(computer.getByText('Computer use stopped.')).toBeVisible()
    // What it did, over the picture it kept, which is tall: up to it, as the person reads back.
    const readBack = async (words: RegExp) => {
      await page.getByRole('region', { name: 'Thread' }).hover()
      await expect
        .poll(async () => {
          if ((await shown(page, words).count()) > 0) return true
          await page.mouse.wheel(0, -200)
          return false
        })
        .toBe(true)
      await expect(shown(page, words)).toBeVisible()
    }
    await readBack(/Kept the screenshot in the task conversation/)
    await readBack(/Writer and Reader both show Reviewed report|Opened the handoff in Reader/)
    if (native === 'portable') {
      expect(readFileSync(file, 'utf8')).toBe('Reviewed report')
      const reader = fixtures[1]
      if (reader === undefined) throw new Error('Reader did not launch.')
      await playwrightExpect((await reader.firstWindow()).getByRole('textbox', { name: 'Note' })).toHaveValue('Reviewed report')
    }

    // What it kept: in its conversation, where it took it, and as its evidence atop Outputs, opening full size; light and dark.
    // With the native driver, a real capture of Reader (test-results/computer-use-*.png).
    for (const scheme of ['light', 'dark'] as const) {
      await page.emulate({ colorScheme: scheme })
      const named = scheme === 'dark' ? '-dark' : ''
      const inThread = page.getByRole('button', { name: 'View Reader shows the transferred note. full size', exact: true })
      await inThread.scrollIntoViewIfNeeded()
      await expect(inThread.getByRole('img')).toBeVisible()
      await page.still()
      await page.screenshot({ path: `test-results/computer-use-thread${named}.png` })
      await page
        .getByRole('radiogroup', { name: 'Face' })
        .getByRole('radio', { name: /Outputs/ })
        .click()
      const inOutputs = page.getByRole('button', { name: 'View Reader shows the transferred note full size', exact: true })
      await expect(inOutputs.getByRole('img')).toBeVisible()
      await page.still()
      await page.screenshot({ path: `test-results/computer-use-outputs${named}.png` })
      await inOutputs.click()
      const dialog = page.getByRole('dialog')
      await expect(dialog.getByRole('img')).toBeVisible()
      await page.still()
      await page.screenshot({ path: `test-results/computer-use-full-size${named}.png` })
      await page.keyboard.press('Escape')
      await expect(dialog).toHaveCount(0)
      await toConversation(page)
    }
  } finally {
    await Promise.allSettled(fixtures.map((fixture) => fixture.close()))
    await app.close()
  }
})
