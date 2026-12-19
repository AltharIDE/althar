import { mkdtempSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { type ElectronApplication, expect, test } from '@playwright/test'

import { repository } from '../tests/repository'
import {
  closeWindow,
  launch,
  mainWindow,
  openFirstProject,
  pastTheTour,
  quitAnyway,
  say,
  startTask,
  still,
  toConversation,
  workingLead,
} from './support'

/*
 * Off a Mac, where Althar is in the system tray (DEV-122), closing its last
 * window leaves it there with its work: the lead carries on, and the first
 * time Althar says where it went, in a notification, once for the profile.
 * Opened again from the tray, the work is as it was. Quit, from the tray's
 * menu or the app's, still quits, asking first while work runs. CI's display
 * has no tray, so ALTHAR_FAKE_TRAY stands in for a desktop's; where there is
 * none, closing the last window quits, as quit.spec.ts shows. On a Mac it
 * never quits, which quit.spec.ts covers too. The screenshots are this
 * change's own evidence (test-results/in-tray-*.png).
 */

/** A desktop with a tray, and Quit asking as it does for a person (the other specs' apps quit without asking). */
const IN_TRAY = { ALTHAR_FAKE_TRAY: '1', ALTHAR_QUIT_WITHOUT_ASKING: '0' }

declare global {
  // The notifications caught in the main process.
  var inTraySaid: Array<{ title: string; body: string; silent: boolean }> | undefined
  // The window Quit asked in, by its id.
  var asking: number | undefined
  // A click on Althar's mark in the tray, which a spec can't press (main/edge/edgeWindows.ts).
  var altharClickMark: (() => void) | undefined
}

/** Catches the main process's notifications rather than showing them: not every desktop shows them. */
const catchNotifications = (electronApp: ElectronApplication) =>
  electronApp.evaluate(({ Notification }) => {
    globalThis.inTraySaid = []
    Notification.isSupported = () => true
    Notification.prototype.show = function (this: Electron.Notification) {
      globalThis.inTraySaid?.push({ title: this.title, body: this.body, silent: this.silent })
    }
  })

/** The tray's sheet's page, if it is made. */
const sheetPage = (electronApp: ElectronApplication) => electronApp.windows().find((page) => page.url().includes('place=menu'))

/** The tray's sheet, made and shown as a click on Althar's mark makes and shows it. */
const traySheet = async (electronApp: ElectronApplication) => {
  await electronApp.evaluate(() => globalThis.altharClickMark?.())
  await expect.poll(() => sheetPage(electronApp) !== undefined).toBe(true)
  // Shown once drawn, as a click shows it.
  await expect
    .poll(() =>
      electronApp.evaluate(({ BrowserWindow }) =>
        BrowserWindow.getAllWindows().some((window) => window.webContents.getURL().includes('place=menu') && window.isVisible()),
      ),
    )
    .toBe(true)
  return sheetPage(electronApp)!
}

/** The turns by their state: the lead's is delivered while it works, and interrupted once Quit stops it. */
const turns = (home: string) => {
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
  try {
    return store.prepare('SELECT state, count(*) AS n FROM turn_deliveries GROUP BY state').all()
  } finally {
    store.close()
  }
}

test.skip(process.platform === 'darwin', 'on a Mac closing the last window never quits, tray or not: quit.spec.ts')

test('Closing the last window with a lead at work leaves Althar in the tray, says so once, and opens again from there', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const { electronApp, page, child } = await launch(home, IN_TRAY)
  try {
    await catchNotifications(electronApp)
    await openFirstProject(electronApp, page, repository(home))
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await workingLead(page, home)

    // Closed, the window goes and Althar stays, with its work, and says where it went.
    await page.close()
    await expect
      .poll(() => electronApp.evaluate(() => globalThis.inTraySaid))
      .toEqual([{ title: 'Althar is still working', body: 'It’s in the system tray.', silent: true }])
    expect(child.exitCode).toBeNull()
    expect(turns(home)).toContainEqual({ state: 'delivered', n: 1 })
    // The tray's sheet isn't made until it is wanted: no page of it, and its own process, sits hidden while Althar works.
    expect(sheetPage(electronApp)).toBeUndefined()

    // Opened again from the tray: the lead is still at work, and nothing asks.
    const sheet = await traySheet(electronApp)
    await sheet.getByRole('button', { name: 'Open Althar' }).click()
    const again = await mainWindow(electronApp)
    await expect(
      again.getByRole('complementary', { name: 'Projects' }).getByRole('button', { name: /^kestrel.*1 task in progress/ }),
    ).toBeVisible()
    await expect(again.getByRole('dialog')).toHaveCount(0)
    await still(again)
    await again.screenshot({ path: 'test-results/in-tray-reopened.png', scale: 'css' })

    // Closed again: still in the tray, and nothing said a second time; the profile keeps that it was said.
    await closeWindow(electronApp, again)
    expect(child.exitCode).toBeNull()
    expect(turns(home)).toContainEqual({ state: 'delivered', n: 1 })
    expect(await electronApp.evaluate(() => globalThis.inTraySaid?.length)).toBe(1)
    await expect.poll(() => JSON.parse(readFileSync(join(home, 'profile', 'desktop.json'), 'utf8'))).toMatchObject({ inTraySaid: true })

    // Quit Althar, as the tray's menu says it: with the lead at work it asks in a window, offering to keep working in the
    // tray. The window that asks closed is a Cancel, and Althar stays in the tray with no window brought back.
    await electronApp.evaluate(({ app }) => app.quit())
    const asking = await mainWindow(electronApp)
    const dialog = asking.getByRole('dialog', { name: 'Quit Althar?' })
    await expect(dialog).toContainText('Quitting stops 1 lead at work.')
    await expect(dialog.getByRole('button', { name: 'Keep working in the background' })).toBeVisible()
    await still(asking)
    await dialog.screenshot({ path: 'test-results/in-tray-quit.png', scale: 'css' })
    await electronApp.evaluate(({ BrowserWindow }) => {
      globalThis.asking = BrowserWindow.getAllWindows().find((window) => window.webContents.getURL().includes('/renderer/index.html'))?.id
    })
    await asking.close()
    await expect.poll(() => electronApp.evaluate(({ BrowserWindow }) => BrowserWindow.fromId(globalThis.asking ?? -1) === null)).toBe(true)
    // Gone, and what its Cancel does is done: no window of Althar's own is open again, only the tray's sheet.
    expect(
      await electronApp.evaluate(
        ({ BrowserWindow }) => BrowserWindow.getAllWindows().filter((window) => !window.webContents.getURL().includes('place=')).length,
      ),
    ).toBe(0)
    expect(child.exitCode).toBeNull()

    // Asked again, Quit anyway quits.
    await electronApp.evaluate(({ app }) => app.quit())
    const final = await mainWindow(electronApp)
    const exited = new Promise<void>((resolve) => child.once('exit', () => resolve()))
    await final.getByRole('dialog', { name: 'Quit Althar?' }).getByRole('button', { name: 'Quit anyway' }).click()
    await exited
    expect(turns(home)).toContainEqual({ state: 'interrupted', n: 1 })
  } finally {
    await quitAnyway(electronApp, child)
  }
})

test('Quit from the app menu, as Ctrl+Q is, still quits where Althar has a tray', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const { electronApp, page, child } = await launch(home, IN_TRAY)
  try {
    await pastTheTour(page)
    const exited = new Promise<void>((resolve) => child.once('exit', () => resolve()))
    // The menu's Quit, whose key is Ctrl+Q: nothing at work, so Althar quits without asking.
    await electronApp.evaluate(({ Menu }) => {
      const quit = Menu.getApplicationMenu()
        ?.items.flatMap((item) => item.submenu?.items ?? [])
        .find((item) => item.role === 'quit')
      if (quit === undefined) throw new Error('The app menu has Quit.')
      quit.click()
    })
    await exited
  } finally {
    await quitAnyway(electronApp, child)
  }
})

test('Closing the last window into the tray stops computer use, as it does where the window closing quits', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const { electronApp, page, child } = await launch(home, { ...IN_TRAY, ALTHAR_TEST_COMPUTER: '1' })
  try {
    await openFirstProject(electronApp, page, repository(home))
    await startTask(page, 'Read my planner')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await say(page, '[lead:computer-launch] What’s on my Planner today?')
    // The lead asks to use the computer, and the window closes before the person answers.
    await expect(page.getByRole('region', { name: 'Computer use' }).getByRole('button', { name: 'Allow for this turn' })).toBeVisible()
    await page.close()
    await expect
      .poll(() =>
        electronApp.evaluate(
          ({ BrowserWindow }) => BrowserWindow.getAllWindows().filter((window) => !window.webContents.getURL().includes('place=')).length,
        ),
      )
      .toBe(0)
    expect(child.exitCode).toBeNull()

    // Its ask ended as the window went: opened again from the tray, nothing is asking for the computer or using it, where
    // left alone the ask would wait minutes for an answer no one could see to give.
    const sheet = await traySheet(electronApp)
    await sheet.getByRole('button', { name: 'Open Althar' }).click()
    const again = await mainWindow(electronApp)
    await expect.poll(() => again.evaluate(() => window.althar.computer!.states())).toEqual([])
  } finally {
    await quitAnyway(electronApp, child)
  }
})
