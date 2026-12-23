import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { budget } from '@althar/testing/budget'
import { repository } from '../tests/repository'
import { appKind, expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'
import { systemReads, type Told } from './driver/systemReads'

/*
 * What VoiceOver and Narrator are told of the native app, read back from the system: a heading's level, what opens a menu
 * and whether it is open, and which project one is in. `readAloud.spec.ts` holds the screens whole to what the app hands
 * over; what the system passes on is each system's own adapter's.
 */

/** What is said of one thing beside its name, in a line. */
const facts = ({ level, opens, expanded, current }: Told) =>
  Object.entries({ level, opens, expanded, current })
    .flatMap(([fact, value]) => (value === undefined || value === null ? [] : [`${fact}=${value}`]))
    .join(' ')

test.skip(appKind() !== 'native', 'Chromium’s own, in Electron')
test.skip(process.platform === 'linux', 'nothing here reads what Linux tells one, over AT-SPI')

test('the system says a heading’s level, what opens and what is open, and where one is', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home, 'kestrel')
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repo)
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    const told = (name: RegExp) => systemReads(app).filter((one) => one.names.some((said) => name.test(said)))
    // The first asked turns the app's own tree on, which it makes only where something reads it.
    await expect.poll(() => told(/^kestrel/).length, { timeout: budget.large }).toBeGreaterThan(1)

    const kestrel = told(/^kestrel/).map(facts)
    expect.soft(kestrel, 'its heading').toContain('level=1')
    expect.soft(kestrel, 'its tab, the one open').toContain('current=page')

    const closed = told(/^Computers$/)
    expect.soft(closed.map(facts), 'Computers, closed').toContain('opens=menu expanded=false')
    if (process.platform === 'darwin') expect.soft(closed.map((one) => one.role)).toContain('AXPopUpButton')
    await page.getByRole('button', { name: 'Computers', exact: true }).click()
    await expect(page.getByRole('menu').first()).toBeVisible()
    expect.soft(told(/^Computers$/).map(facts), 'Computers, open').toContain('opens=menu expanded=true')
  } finally {
    await app.close()
  }
})
