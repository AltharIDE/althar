import { mkdtempSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, pastTheTour, say, startTask, toConversation, workingLead } from './driver/flows'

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
  const app = await launch(home, IN_TRAY)
  try {
    await app.attention.catch()
    await openFirstProject(app, repository(home))
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await workingLead(app.window, home)

    // Closed, the window goes and Althar stays, with its work, and says where it went.
    await app.window.close()
    await expect
      .poll(() => app.attention.notifications())
      .toEqual([{ title: 'Althar is still working', body: 'It’s in the system tray.', silent: true }])
    expect(app.running()).toBe(true)
    expect(turns(home)).toContainEqual({ state: 'delivered', n: 1 })
    // The tray's sheet isn't made until it is wanted: no page of it, and its own process, sits hidden while Althar works.
    expect(await app.tray.open()).toBe(false)

    // Opened again from the tray: the lead is still at work, and nothing asks.
    const sheet = await app.tray.click()
    await sheet.getByRole('button', { name: 'Open Althar' }).click()
    const again = await app.main()
    await expect(
      again.getByRole('complementary', { name: 'Projects' }).getByRole('button', { name: /^kestrel.*1 task in progress/ }),
    ).toBeVisible()
    await expect(again.getByRole('dialog')).toHaveCount(0)
    await again.still()
    await again.screenshot({ path: 'test-results/in-tray-reopened.png' })

    // Closed again: still in the tray, and nothing said a second time; the profile keeps that it was said.
    await again.close()
    expect(app.running()).toBe(true)
    expect(turns(home)).toContainEqual({ state: 'delivered', n: 1 })
    expect(await app.attention.notifications()).toHaveLength(1)
    await expect.poll(() => JSON.parse(readFileSync(join(home, 'profile', 'desktop.json'), 'utf8'))).toMatchObject({ inTraySaid: true })

    // Quit Althar, as the tray's menu says it: with the lead at work it asks in a window, offering to keep working in the
    // tray. The window that asks closed is a Cancel, and Althar stays in the tray with no window brought back.
    await app.quit()
    const asking = await app.main()
    const dialog = asking.getByRole('dialog', { name: 'Quit Althar?' })
    await expect(dialog).toContainText('Quitting stops 1 lead at work.')
    await expect(dialog.getByRole('button', { name: 'Keep working in the background' })).toBeVisible()
    await asking.still()
    await dialog.screenshot({ path: 'test-results/in-tray-quit.png' })
    await asking.close()
    // Gone, and what its Cancel does is done: no window of Althar's own is open again, only the tray's sheet.
    expect(await app.showing()).toEqual([])
    expect(app.running()).toBe(true)

    // Asked again, Quit anyway quits.
    await app.quit()
    const final = await app.main()
    const exited = app.exited()
    await final.getByRole('dialog', { name: 'Quit Althar?' }).getByRole('button', { name: 'Quit anyway' }).click()
    await exited
    expect(turns(home)).toContainEqual({ state: 'interrupted', n: 1 })
  } finally {
    await app.quitAnyway()
  }
})

test('Quit from the app menu, as Ctrl+Q is, still quits where Althar has a tray', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home, IN_TRAY)
  try {
    await pastTheTour(app.window)
    const exited = app.exited()
    // The menu's Quit, whose key is Ctrl+Q: nothing at work, so Althar quits without asking.
    await app.menu.pick('quit')
    await exited
  } finally {
    await app.quitAnyway()
  }
})

test('Closing the last window into the tray stops computer use, as it does where the window closing quits', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home, { ...IN_TRAY, ALTHAR_TEST_COMPUTER: '1' })
  try {
    await openFirstProject(app, repository(home))
    await startTask(app.window, 'Read my planner')
    await expect(app.window.getByText('Ready', { exact: true })).toBeVisible()
    await app.window.getByRole('button', { name: /Open task/ }).click()
    await toConversation(app.window)
    await say(app.window, '[lead:computer-launch] What’s on my Planner today?')
    // The lead asks to use the computer, and the window closes before the person answers.
    await expect(
      app.window.getByRole('region', { name: 'Computer use' }).getByRole('button', { name: 'Allow for this turn' }),
    ).toBeVisible()
    await app.window.close()
    await expect.poll(() => app.showing()).toEqual([])
    expect(app.running()).toBe(true)

    // Its ask ended as the window went: opened again from the tray, nothing is asking for the computer or using it, where
    // left alone the ask would wait minutes for an answer no one could see to give.
    const sheet = await app.tray.click()
    await sheet.getByRole('button', { name: 'Open Althar' }).click()
    const again = await app.main()
    await expect.poll(() => again.computerUses()).toEqual([])
  } finally {
    await app.quitAnyway()
  }
})
