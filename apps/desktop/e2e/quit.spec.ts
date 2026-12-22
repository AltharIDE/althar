import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, pastTheTour, workingLead } from './driver/flows'

/** Quit asks, as it does for a person: the other specs' apps quit without asking (support.ts). */
const ASKS = { ALTHAR_QUIT_WITHOUT_ASKING: '0' }

/*
 * Quit with a lead at work (DEV-118): it says what it will stop and asks
 * first. Cancel keeps it working; Quit anyway stops it and records the turn
 * as interrupted, and the next launch carries the task on. A second Quit while the question is
 * open is the person's yes. The lead is the scripted fake, which works until
 * it is stopped (`[lead:wait]`). The screenshots are this change's own
 * evidence (test-results/quit-*.png).
 */

test('Quit with a lead at work asks first; Cancel keeps it working, Quit anyway stops it and records it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const first = await launch(home, ASKS)
  try {
    const app = first
    await openFirstProject(app, repository(home))
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await workingLead(app.window, home)

    // Quit asks, and names what it would stop.
    await app.quit()
    const dialog = app.window.getByRole('dialog', { name: 'Quit Althar?' })
    await expect(dialog).toContainText('Quitting stops 1 lead at work.')
    await expect(dialog.getByRole('button', { name: 'Cancel' })).toBeFocused()
    await app.window.still()
    await dialog.screenshot({ path: 'test-results/quit-asks.png' })

    // Cancel keeps it working: the window is as it was, and the lead still runs.
    await dialog.getByRole('button', { name: 'Cancel' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(app.window.getByText('Running', { exact: true }).first()).toBeVisible()

    // Asked again, Quit anyway stops the work and the app goes.
    await app.quit()
    await expect(dialog).toBeVisible()
    const exited = app.exited()
    await dialog.getByRole('button', { name: 'Quit anyway' }).click()
    await exited
  } finally {
    await first.close()
  }

  // The lead's turn was stopped and recorded as interrupted, none left open.
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
  try {
    const turns = store.prepare('SELECT state, count(*) AS n FROM turn_deliveries GROUP BY state').all()
    expect(turns).toContainEqual({ state: 'interrupted', n: 1 })
    expect(turns.map((turn) => turn.state)).not.toContain('delivered')
  } finally {
    store.close()
  }

  // Opened again, nothing waits on the person: Althar carries the task on from where it was stopped.
  const app = await launch(home, ASKS)
  try {
    await expect(
      app.window.getByRole('complementary', { name: 'Projects' }).getByRole('button', { name: /^kestrel.*1 task in progress/ }),
    ).toBeVisible()
    await expect(app.window.getByRole('region', { name: 'Needs you' })).toHaveCount(0)
  } finally {
    await app.quitAnyway()
  }
})

test('Quit twice in a row quits without asking again', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home, ASKS)
  try {
    await openFirstProject(app, repository(home))
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await workingLead(app.window, home)

    await app.quit()
    await expect(app.window.getByRole('dialog', { name: 'Quit Althar?' })).toBeVisible()
    const exited = app.exited()
    await app.quit()
    await exited
  } finally {
    await app.close()
  }
})

test('Quit asks even when the runtime has not said what is at work, and says it may stop some', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  // The runtime gives no answer to what is at work, as when it is too busy to.
  const app = await launch(home, { ...ASKS, ALTHAR_QUIT_UNANSWERED: '1' })
  try {
    await openFirstProject(app, repository(home))
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await workingLead(app.window, home)

    await app.quit()
    const dialog = app.window.getByRole('dialog', { name: 'Quit Althar?' })
    await expect(dialog).toContainText('Quitting may stop work that is under way.')
    await dialog.getByRole('button', { name: 'Cancel' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(app.window.getByText('Running', { exact: true }).first()).toBeVisible()
  } finally {
    await app.quitAnyway()
  }
})

test('Keep working in the background closes the windows and leaves the lead working', async () => {
  test.skip(
    process.platform !== 'darwin',
    'off a Mac the specs’ desktop has no tray (support.ts), where it isn’t offered; run on the Mac, where the menu bar or the island is always there, and inTray.spec.ts has a tray',
  )
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home, ASKS)
  try {
    await openFirstProject(app, repository(home))
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await workingLead(app.window, home)

    await app.quit()
    const dialog = app.window.getByRole('dialog', { name: 'Quit Althar?' })
    await expect(dialog.getByRole('button', { name: 'Keep working in the background' })).toBeVisible()
    await app.window.still()
    await dialog.screenshot({ path: 'test-results/quit-background.png' })
    await dialog.getByRole('button', { name: 'Keep working in the background' }).click()

    // Every window of Althar's own closes, and the app stays.
    await app.window.closed()
    expect(app.running()).toBe(true)

    // Opened again, as from the dock, the lead is still at work: nothing was stopped.
    await app.activate()
    const again = await app.main()
    await expect(
      again.getByRole('complementary', { name: 'Projects' }).getByRole('button', { name: /^kestrel.*1 task in progress/ }),
    ).toBeVisible()
    await expect(again.getByRole('dialog')).toHaveCount(0)
    // Reopening doesn't forget the choice: close again, then return to work with no extra Quit question.
    await again.close()
    expect(app.running()).toBe(true)
    await app.activate()
    const reopened = await app.main()
    await expect(
      reopened.getByRole('complementary', { name: 'Projects' }).getByRole('button', { name: /^kestrel.*1 task in progress/ }),
    ).toBeVisible()
    await expect(reopened.getByRole('dialog')).toHaveCount(0)
  } finally {
    await app.quitAnyway()
  }
})

test('Closing the last window with work running asks once, and quits only when the person says so', async () => {
  test.skip(process.platform === 'darwin', 'on a Mac closing the last window never quits; off one, only where there is no tray, as here')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home, ASKS)
  try {
    await openFirstProject(app, repository(home))
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await workingLead(app.window, home)

    await app.window.close()
    const asked = await app.main()
    const dialog = asked.getByRole('dialog', { name: 'Quit Althar?' })
    await expect(dialog).toContainText('Quitting stops 1 lead at work.')
    // The specs' desktop has no tray (support.ts): with nothing to keep Althar in reach, keeping it working isn't offered.
    await expect(dialog.getByRole('button', { name: 'Quit anyway' })).toBeVisible()
    await expect(dialog.getByRole('button', { name: 'Keep working in the background' })).toHaveCount(0)
    // The window closing asks to quit twice over (it closing, and none being left), both before the runtime answers what is at
    // work: had either counted as the person's yes, Althar would be gone, not asking.
    expect(app.running()).toBe(true)

    // The window that asks is closed: a Cancel. None is left, so one comes back rather than Althar running unseen.
    await asked.close()
    const back = await app.main()
    await expect(back.getByRole('navigation', { name: 'Projects' })).toBeVisible()
    await expect(back.getByRole('dialog')).toHaveCount(0)
    expect(app.running()).toBe(true)
  } finally {
    await app.quitAnyway()
  }
})

for (const phase of ['closing', 'destroyed'] as const)
  test(`reopens when activation arrives while the last window is ${phase}`, async () => {
    const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
    mkdirSync(join(home, 'profile'))
    writeFileSync(join(home, 'profile', 'desktop.json'), JSON.stringify({ keepWorkingOnClose: true }))
    const app = await launch(home, ASKS)
    try {
      await pastTheTour(app.window)
      const before = await app.window.name()
      await app.window.closeActivated(phase)
      const reopened = await app.main()
      expect(await reopened.name()).not.toBe(before)
      await expect(reopened.getByRole('list', { name: /^Agents on/ })).toBeVisible()
      await expect(reopened.getByRole('dialog')).toHaveCount(0)
      expect(app.running()).toBe(true)
      await reopened.screenshot({ path: `test-results/quit-activate-${phase}.png` })
    } finally {
      await app.quitAnyway()
    }
  })

test('remembers background closing across launch and reopening, while an explicit Quit still asks', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'profile'))
  const kept = join(home, 'profile', 'desktop.json')
  writeFileSync(kept, JSON.stringify({ keepWorkingOnClose: true }))
  const app = await launch(home, ASKS)
  try {
    await openFirstProject(app, repository(home))
    await workingLead(app.window, home)
    await app.window.close()
    expect(app.running()).toBe(true)
    await app.activate()
    const again = await app.main()
    await expect(again.getByRole('navigation', { name: 'Projects' })).toBeVisible()
    await expect(again.getByRole('dialog')).toHaveCount(0)
    await again.close()
    expect(app.running()).toBe(true)
    await app.quit()
    const asking = await app.main()
    const dialog = asking.getByRole('dialog', { name: 'Quit Althar?' })
    await expect(dialog).toContainText('Quitting stops 1 lead at work.')
    const exited = app.exited()
    await dialog.getByRole('button', { name: 'Quit anyway' }).click()
    await exited
    expect(JSON.parse(readFileSync(kept, 'utf8'))).toMatchObject({ keepWorkingOnClose: false })
  } finally {
    await app.quitAnyway()
  }
})
