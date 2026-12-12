import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { expect, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { closeWindow, launch, mainWindow, openFirstProject, pastTheTour, quitAnyway, still, workingLead } from './support'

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
    const { electronApp, page, child } = first
    await openFirstProject(electronApp, page, repository(home))
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await workingLead(page, home)

    // Quit asks, and names what it would stop.
    await electronApp.evaluate(({ app }) => app.quit())
    const dialog = page.getByRole('dialog', { name: 'Quit Althar?' })
    await expect(dialog).toContainText('Quitting stops 1 lead at work.')
    await expect(dialog.getByRole('button', { name: 'Cancel' })).toBeFocused()
    await still(page)
    await dialog.screenshot({ path: 'test-results/quit-asks.png', scale: 'css' })

    // Cancel keeps it working: the window is as it was, and the lead still runs.
    await dialog.getByRole('button', { name: 'Cancel' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(page.getByText('Running', { exact: true }).first()).toBeVisible()

    // Asked again, Quit anyway stops the work and the app goes.
    await electronApp.evaluate(({ app }) => app.quit())
    await expect(dialog).toBeVisible()
    const exited = new Promise<void>((resolve) => child.once('exit', () => resolve()))
    await dialog.getByRole('button', { name: 'Quit anyway' }).click()
    await exited
  } finally {
    await first.electronApp.close().catch(() => undefined)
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
  const { electronApp, page, child } = await launch(home, ASKS)
  try {
    await expect(
      page.getByRole('complementary', { name: 'Projects' }).getByRole('button', { name: /^kestrel.*1 task in progress/ }),
    ).toBeVisible()
    await expect(page.getByRole('region', { name: 'Needs you' })).toHaveCount(0)
  } finally {
    await quitAnyway(electronApp, child)
  }
})

test('Quit twice in a row quits without asking again', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const { electronApp, page, child } = await launch(home, ASKS)
  try {
    await openFirstProject(electronApp, page, repository(home))
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await workingLead(page, home)

    await electronApp.evaluate(({ app }) => app.quit())
    await expect(page.getByRole('dialog', { name: 'Quit Althar?' })).toBeVisible()
    const exited = new Promise<void>((resolve) => child.once('exit', () => resolve()))
    await electronApp.evaluate(({ app }) => app.quit()).catch(() => undefined)
    await exited
  } finally {
    await electronApp.close().catch(() => undefined)
  }
})

test('Quit asks even when the runtime has not said what is at work, and says it may stop some', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  // The runtime gives no answer to what is at work, as when it is too busy to.
  const { electronApp, page, child } = await launch(home, { ...ASKS, ALTHAR_QUIT_UNANSWERED: '1' })
  try {
    await openFirstProject(electronApp, page, repository(home))
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await workingLead(page, home)

    await electronApp.evaluate(({ app }) => app.quit())
    const dialog = page.getByRole('dialog', { name: 'Quit Althar?' })
    await expect(dialog).toContainText('Quitting may stop work that is under way.')
    await dialog.getByRole('button', { name: 'Cancel' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(page.getByText('Running', { exact: true }).first()).toBeVisible()
  } finally {
    await quitAnyway(electronApp, child)
  }
})

test('Keep working in the background closes the windows and leaves the lead working', async () => {
  test.skip(
    process.platform !== 'darwin',
    'off a Mac the specs’ desktop has no tray (support.ts), where it isn’t offered; run on the Mac, where the menu bar or the island is always there, and inTray.spec.ts has a tray',
  )
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const { electronApp, page, child } = await launch(home, ASKS)
  try {
    await openFirstProject(electronApp, page, repository(home))
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await workingLead(page, home)

    await electronApp.evaluate(({ app }) => app.quit())
    const dialog = page.getByRole('dialog', { name: 'Quit Althar?' })
    await expect(dialog.getByRole('button', { name: 'Keep working in the background' })).toBeVisible()
    await still(page)
    await dialog.screenshot({ path: 'test-results/quit-background.png', scale: 'css' })
    await dialog.getByRole('button', { name: 'Keep working in the background' }).click()

    // Every window of Althar's own closes, and the app stays.
    await expect.poll(() => page.isClosed()).toBe(true)
    expect(child.exitCode).toBeNull()

    // Opened again, as from the dock, the lead is still at work: nothing was stopped.
    await electronApp.evaluate(({ app }) => app.emit('activate'))
    const again = await mainWindow(electronApp)
    await expect(
      again.getByRole('complementary', { name: 'Projects' }).getByRole('button', { name: /^kestrel.*1 task in progress/ }),
    ).toBeVisible()
    await expect(again.getByRole('dialog')).toHaveCount(0)
    // Reopening doesn't forget the choice: close again, then return to work with no extra Quit question.
    await closeWindow(electronApp, again)
    expect(child.exitCode).toBeNull()
    await electronApp.evaluate(({ app }) => app.emit('activate'))
    const reopened = await mainWindow(electronApp)
    await expect(
      reopened.getByRole('complementary', { name: 'Projects' }).getByRole('button', { name: /^kestrel.*1 task in progress/ }),
    ).toBeVisible()
    await expect(reopened.getByRole('dialog')).toHaveCount(0)
  } finally {
    await quitAnyway(electronApp, child)
  }
})

test('Closing the last window with work running asks once, and quits only when the person says so', async () => {
  test.skip(process.platform === 'darwin', 'on a Mac closing the last window never quits; off one, only where there is no tray, as here')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const { electronApp, page, child } = await launch(home, ASKS)
  try {
    await openFirstProject(electronApp, page, repository(home))
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await workingLead(page, home)

    await page.close()
    const asked = await mainWindow(electronApp)
    const dialog = asked.getByRole('dialog', { name: 'Quit Althar?' })
    await expect(dialog).toContainText('Quitting stops 1 lead at work.')
    // The specs' desktop has no tray (support.ts): with nothing to keep Althar in reach, keeping it working isn't offered.
    await expect(dialog.getByRole('button', { name: 'Quit anyway' })).toBeVisible()
    await expect(dialog.getByRole('button', { name: 'Keep working in the background' })).toHaveCount(0)
    // The window closing asks to quit twice over (it closing, and none being left), both before the runtime answers what is at
    // work: had either counted as the person's yes, Althar would be gone, not asking.
    expect(child.exitCode).toBeNull()

    // The window that asks is closed: a Cancel. None is left, so one comes back rather than Althar running unseen.
    await asked.close()
    const back = await mainWindow(electronApp)
    await expect(back.getByRole('navigation', { name: 'Projects' })).toBeVisible()
    await expect(back.getByRole('dialog')).toHaveCount(0)
    expect(child.exitCode).toBeNull()
  } finally {
    await quitAnyway(electronApp, child)
  }
})

for (const phase of ['closing', 'destroyed'] as const)
  test(`reopens when activation arrives while the last window is ${phase}`, async () => {
    const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
    mkdirSync(join(home, 'profile'))
    writeFileSync(join(home, 'profile', 'desktop.json'), JSON.stringify({ keepWorkingOnClose: true }))
    const { electronApp, page, child } = await launch(home, ASKS)
    try {
      await pastTheTour(page)
      const closed = page.waitForEvent('close')
      await electronApp.evaluate(({ app, BrowserWindow }, phase) => {
        const window = BrowserWindow.getAllWindows().find((window) => window.webContents.getURL().includes('/renderer/index.html'))
        if (window === undefined) throw new Error('The main window must be open before closing it.')
        // A Dock activation can arrive during native close, or after renderer destruction but before ownership cleanup.
        if (phase === 'closing') {
          window.once('close', () => app.emit('activate'))
          window.close()
        } else {
          window.prependOnceListener('closed', () => app.emit('activate'))
          window.destroy()
        }
      }, phase)
      await closed
      const reopened = await mainWindow(electronApp)
      expect(reopened).not.toBe(page)
      await expect(reopened.getByRole('list', { name: /^Agents on/ })).toBeVisible()
      await expect(reopened.getByRole('dialog')).toHaveCount(0)
      expect(child.exitCode).toBeNull()
      await reopened.screenshot({ path: `test-results/quit-activate-${phase}.png`, scale: 'css' })
    } finally {
      await quitAnyway(electronApp, child)
    }
  })

test('remembers background closing across launch and reopening, while an explicit Quit still asks', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'profile'))
  const kept = join(home, 'profile', 'desktop.json')
  writeFileSync(kept, JSON.stringify({ keepWorkingOnClose: true }))
  const { electronApp, page, child } = await launch(home, ASKS)
  try {
    await openFirstProject(electronApp, page, repository(home))
    await workingLead(page, home)
    await closeWindow(electronApp, page)
    expect(child.exitCode).toBeNull()
    await electronApp.evaluate(({ app }) => app.emit('activate'))
    const again = await mainWindow(electronApp)
    await expect(again.getByRole('navigation', { name: 'Projects' })).toBeVisible()
    await expect(again.getByRole('dialog')).toHaveCount(0)
    await closeWindow(electronApp, again)
    expect(child.exitCode).toBeNull()
    await electronApp.evaluate(({ app }) => app.quit())
    const asking = await mainWindow(electronApp)
    const dialog = asking.getByRole('dialog', { name: 'Quit Althar?' })
    await expect(dialog).toContainText('Quitting stops 1 lead at work.')
    const exited = new Promise<void>((resolve) => child.once('exit', () => resolve()))
    await dialog.getByRole('button', { name: 'Quit anyway' }).click()
    await exited
    expect(JSON.parse(readFileSync(kept, 'utf8'))).toMatchObject({ keepWorkingOnClose: false })
  } finally {
    await quitAnyway(electronApp, child)
  }
})
