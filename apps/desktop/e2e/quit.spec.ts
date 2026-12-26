import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect, launch } from './driver/driver'
import { openFirstProject, pastTheTour, workingLead } from './driver/flows'
import { endSession, tellToEnd } from './driver/signal'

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
    const { window } = first
    await openFirstProject(first, repository(home))
    await expect(window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await workingLead(window, home)

    // Quit asks, and names what it would stop.
    await first.quit()
    const dialog = window.getByRole('dialog', { name: 'Quit Althar?' })
    await expect(dialog).toContainText('Quitting stops 1 lead at work.')
    await expect(dialog.getByRole('button', { name: 'Cancel' })).toBeFocused()
    await window.still()
    await dialog.screenshot({ path: 'test-results/quit-asks.png' })

    // Cancel keeps it working: the window is as it was, and the lead still runs.
    await dialog.getByRole('button', { name: 'Cancel' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(window.getByText('Running', { exact: true }).first()).toBeVisible()

    // Asked again, Quit anyway stops the work and the app goes.
    await first.quit()
    await expect(dialog).toBeVisible()
    await dialog.getByRole('button', { name: 'Quit anyway' }).click()
    await first.ended()
  } finally {
    await first.close().catch(() => undefined)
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
    const { window } = app
    await expect(
      window.getByRole('complementary', { name: 'Projects' }).getByRole('button', { name: /^kestrel.*1 task in progress/ }),
    ).toBeVisible()
    await expect(window.getByRole('region', { name: 'Needs you' })).toHaveCount(0)
  } finally {
    await app.quitAnyway()
  }
})

test('Althar opened again while it quits opens once it has gone', async () => {
  test.skip(process.platform === 'win32', 'a process there can’t be held where it is')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const first = await launch(home)
  try {
    // Its runtime takes all the time it may to stop.
    process.kill((await first.runtimePid())!, 'SIGSTOP')
    await first.quit()
    const app = await launch(home)
    try {
      await first.ended()
      await expect(app.window.getByRole('heading', { name: 'Work happens in projects' })).toBeVisible()
    } finally {
      await app.close()
    }
  } finally {
    await first.close().catch(() => undefined)
  }
})

test('Quit twice in a row quits without asking again', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home, ASKS)
  try {
    const { window } = app
    await openFirstProject(app, repository(home))
    await expect(window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await workingLead(window, home)

    await app.quit()
    await expect(window.getByRole('dialog', { name: 'Quit Althar?' })).toBeVisible()
    await app.quit()
    await app.ended()
  } finally {
    await app.close().catch(() => undefined)
  }
})

test('told to end by a signal, it asks as Quit does, and a second one ends it', async () => {
  test.skip(process.platform === 'win32', 'Windows has no signal but the one that ends a program at once')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home, ASKS)
  try {
    const { window } = app
    await openFirstProject(app, repository(home))
    await expect(window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await workingLead(window, home)

    await tellToEnd(app)
    const dialog = window.getByRole('dialog', { name: 'Quit Althar?' })
    await expect(dialog).toContainText('Quitting stops 1 lead at work.')
    await expect(window.getByText('Running', { exact: true }).first()).toBeVisible()

    await tellToEnd(app)
    await app.ended()
  } finally {
    await app.close().catch(() => undefined)
  }
})

test('it ends with its session, which ends its runtime with it', async () => {
  test.skip(process.platform === 'win32', 'Windows ends a session by its own word, not a signal')
  test.skip(appKind() === 'electron', 'its driver can’t name Electron’s runtime; tests/main/quit/quit.test.ts has it')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home, ASKS)
  try {
    await openFirstProject(app, repository(home))
    await endSession(app)
    await app.ended()
  } finally {
    await app.close().catch(() => undefined)
  }
})

test('Quit asks even when the runtime has not said what is at work, and says it may stop some', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  // The runtime gives no answer to what is at work, as when it is too busy to.
  const app = await launch(home, { ...ASKS, ALTHAR_QUIT_UNANSWERED: '1' })
  try {
    const { window } = app
    await openFirstProject(app, repository(home))
    await expect(window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await workingLead(window, home)

    await app.quit()
    const dialog = window.getByRole('dialog', { name: 'Quit Althar?' })
    await expect(dialog).toContainText('Quitting may stop work that is under way.')
    await dialog.getByRole('button', { name: 'Cancel' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(window.getByText('Running', { exact: true }).first()).toBeVisible()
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
    const { window } = app
    await openFirstProject(app, repository(home))
    await expect(window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await workingLead(window, home)

    await app.quit()
    const dialog = window.getByRole('dialog', { name: 'Quit Althar?' })
    await expect(dialog.getByRole('button', { name: 'Keep working in the background' })).toBeVisible()
    await window.still()
    await dialog.screenshot({ path: 'test-results/quit-background.png' })
    await dialog.getByRole('button', { name: 'Keep working in the background' }).click()

    // Every window of Althar's own closes, and the app stays.
    await expect.poll(() => app.windowOpen()).toBe(false)
    expect(app.running()).toBe(true)

    // Opened again, as from the dock, the lead is still at work: nothing was stopped.
    await app.reopen()
    const again = await app.windowAgain()
    await expect(
      again.getByRole('complementary', { name: 'Projects' }).getByRole('button', { name: /^kestrel.*1 task in progress/ }),
    ).toBeVisible()
    await expect(again.getByRole('dialog')).toHaveCount(0)
    // Reopening doesn't forget the choice: close again, then return to work with no extra Quit question.
    await app.closeWindow()
    expect(app.running()).toBe(true)
    await app.reopen()
    const reopened = await app.windowAgain()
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
    const { window } = app
    await openFirstProject(app, repository(home))
    await expect(window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await workingLead(window, home)

    await app.closeWindow()
    const asked = await app.windowAgain()
    const dialog = asked.getByRole('dialog', { name: 'Quit Althar?' })
    await expect(dialog).toContainText('Quitting stops 1 lead at work.')
    // The specs' desktop has no tray (support.ts): with nothing to keep Althar in reach, keeping it working isn't offered.
    await expect(dialog.getByRole('button', { name: 'Quit anyway' })).toBeVisible()
    await expect(dialog.getByRole('button', { name: 'Keep working in the background' })).toHaveCount(0)
    // The window closing asks to quit twice over (it closing, and none being left), both before the runtime answers what is at
    // work: had either counted as the person's yes, Althar would be gone, not asking.
    expect(app.running()).toBe(true)

    // The window that asks is closed: a Cancel. None is left, so one comes back rather than Althar running unseen.
    await app.closeWindow()
    const back = await app.windowAgain()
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
      const { window } = app
      await pastTheTour(window)
      await app.closeWindow({ reopening: phase })
      const reopened = await app.windowAgain()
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
    const { window } = app
    await openFirstProject(app, repository(home))
    await workingLead(window, home)
    await app.closeWindow()
    expect(app.running()).toBe(true)
    await app.reopen()
    const again = await app.windowAgain()
    await expect(again.getByRole('navigation', { name: 'Projects' })).toBeVisible()
    await expect(again.getByRole('dialog')).toHaveCount(0)
    await app.closeWindow()
    expect(app.running()).toBe(true)
    await app.quit()
    const asking = await app.windowAgain()
    const dialog = asking.getByRole('dialog', { name: 'Quit Althar?' })
    await expect(dialog).toContainText('Quitting stops 1 lead at work.')
    await dialog.getByRole('button', { name: 'Quit anyway' }).click()
    await app.ended()
    expect(JSON.parse(readFileSync(kept, 'utf8'))).toMatchObject({ keepWorkingOnClose: false })
  } finally {
    await app.quitAnyway()
  }
})
