import { mkdtempSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, startTask } from './driver/flows'

/*
 * The home's window, once there is a project: how hard the computer works, the
 * settings for the agents, the connections and where Althar shows, and the keys to
 * its tabs. The home itself is homeWork.spec.ts and homeChat.spec.ts, on the driver.
 */

/** A title as long as the coordinator drafts them (60 characters at most), which the home's rows end in an ellipsis. */
const LONG = 'Show other players walking around with their names over them'

test('says from the home how hard the computer works, and opens Althar’s settings beside it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const kestrel = repository(home, 'kestrel')
  const app = await launch(home)
  const tabs = app.window.getByRole('navigation', { name: 'Projects' })
  try {
    // A task that keeps working in one project.
    await openFirstProject(app, kestrel)
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await startTask(app.window, LONG, '[lead:wait]')
    await expect(app.window.getByText('Running', { exact: true }).first()).toBeVisible()
    await tabs.getByRole('button', { name: /^Home/ }).click()

    // The home has it running in its project, at the side, and nothing in the middle asks for you: the place to ask is all there is.
    const projects = app.window.getByRole('complementary', { name: 'Projects' })
    await expect(projects.getByRole('button', { name: /^kestrel.*1 task in progress/ })).toBeVisible()
    await expect(app.window.getByRole('textbox', { name: 'Ask anything' })).toBeVisible()
    await expect(app.window.getByRole('region', { name: 'Needs you' })).toHaveCount(0)

    // How hard the computer works shows at the end of the bar, as the runtime reads it; its peek says what each piece of work uses.
    const meter = app.window.getByRole('button', { name: /^CPU \d+%, MEM \d+%$/ })
    await expect(meter).toBeVisible()
    await meter.click()
    const load = app.window.getByRole('dialog', { name: /’s load$/ })
    // Memory's figure comes first; where the computer has swap, its own follows.
    await expect(load.getByText(/^\d+(\.\d)? GB of \d+(\.\d)? GB$/).first()).toBeVisible()
    await app.window.screenshot({ path: 'test-results/load.png', animations: 'disabled' })
    await app.window.keyboard.press('Escape')
    await expect(meter).toBeFocused()

    // Althar's quick settings are a panel from the gear at the bar's end, on every screen, with what is changed often. The
    // meter is turned off for every window from its card, and kept so; then back on.
    await app.window.keyboard.press('ControlOrMeta+Comma')
    const quick = app.window.getByRole('dialog', { name: 'Quick settings' })
    const showLoad = quick.getByRole('switch', { name: 'CPU and memory' })
    await expect(showLoad).toHaveAttribute('aria-checked', 'true')
    await app.window.screenshot({ path: 'test-results/settings-quick.png', animations: 'disabled' })
    await showLoad.click()
    await expect(meter).toHaveCount(0)
    await expect.poll(() => readFileSync(join(home, 'profile', 'desktop.json'), 'utf8')).toContain('"showLoad": false')
    await showLoad.click()
    await expect(meter).toBeVisible()

    // All settings is a tab of its own, beside the home's, in sections: the agents and their accounts, the code hosts,
    // reviews and Althar as co-author, the app's icon and where Althar shows, kept in the profile.
    await quick.getByRole('button', { name: /^All settings/ }).click()
    await expect(quick).toHaveCount(0)
    await expect(tabs.getByRole('button', { name: /^Settings/ })).toHaveAttribute('aria-current', 'page')
    const section = (name: string) => app.window.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name }).click()
    await app.window
      .getByRole('main')
      .getByRole('list', { name: 'Agents' })
      .getByRole('button', { name: /^Claude Code/ })
      .click()
    await expect(app.window.getByRole('list', { name: 'Claude Code accounts' })).toBeVisible()
    await app.window.screenshot({ path: 'test-results/settings-agents.png', animations: 'disabled' })
    // The icon is the Dock's, so where there is no Dock (Linux, as CI runs) there is none to choose.
    await section('Appearance')
    if (process.platform === 'darwin') {
      const icons = app.window.getByRole('radiogroup', { name: 'App icon' })
      await expect(icons.getByRole('radio', { name: 'Cobalt', exact: true })).toBeChecked()
      await icons.getByRole('radio', { name: 'Ink' }).click()
      await expect(icons.getByRole('radio', { name: 'Ink' })).toBeChecked()
      await expect.poll(() => readFileSync(join(home, 'profile', 'desktop.json'), 'utf8')).toContain('"icon": "ink"')
      await app.window.screenshot({ path: 'test-results/settings-icon.png', animations: 'disabled' })
    } else {
      await expect(app.window.getByRole('radiogroup', { name: 'App icon' })).toHaveCount(0)
    }
    // While the person is in another app, Althar shows round the notch, on a Mac that has one, or in the menu bar or the
    // system tray. Only with a notch is there a choice; elsewhere its section says where. The edge is a page of its own, with
    // what needs you and what runs.
    if (await app.tray.notch()) {
      await expect.poll(async () => (await app.tray.island()) !== undefined).toBe(true)
      const island = await app.tray.island()
      if (island !== undefined) await expect(island.getByRole('region', { name: 'Althar' })).toHaveCount(1)
      const places = app.window.getByRole('radiogroup', { name: 'In other apps' })
      await expect(places.getByRole('radio', { name: /Round the notch/ })).toBeChecked()
      await places.getByRole('radio', { name: /In the menu bar/ }).click()
      await expect.poll(() => readFileSync(join(home, 'profile', 'desktop.json'), 'utf8')).toContain('"edge": "menu"')
      // While Althar is in front, its mark leaves the menu bar: the person goes to another app to see it there, and comes back.
      await app.attention.away(true)
      await expect.poll(async () => (await app.tray.island()) === undefined && (await app.sheetMade())).toBe(true)
      await app.attention.away(false)
    } else {
      // Nothing to choose: where it is, in words.
      await expect(app.window.getByRole('radiogroup', { name: 'In other apps' })).toHaveCount(0)
      await expect(app.window.getByText(/^(In the menu bar|In the system tray|Only in Althar’s window)$/)).toBeVisible()
    }
    // Althar as co-author, beside posting the team's reviews; turned off, it asks once, large, why it would stay.
    await section('Pull requests')
    const credit = app.window.getByRole('switch', { name: 'Althar as co-author' })
    await expect(credit).toHaveAttribute('aria-checked', 'true')
    await credit.click()
    await expect(app.window.getByText('Althar is free, and we have no marketing budget.')).toBeVisible()
    await app.window.screenshot({ path: 'test-results/settings-co-author-off.png', animations: 'disabled' })
    await app.window.getByRole('button', { name: 'Put Althar back on your commits' }).click()
    await expect(credit).toHaveAttribute('aria-checked', 'true')
    // The code hosts beside the trackers: Connect walks GitHub's way in, in place of them, and its way back returns to them.
    await section('Code hosts and trackers')
    await app.window.getByRole('list', { name: 'Code hosts' }).getByRole('button', { name: 'Connect' }).click()
    await expect(app.window.getByRole('group', { name: 'Ways to connect GitHub' })).toBeVisible()
    await app.window.screenshot({ path: 'test-results/settings-connect.png', animations: 'disabled' })
    await app.window.getByRole('button', { name: 'Back to code hosts and trackers' }).click()
    await expect(app.window.getByRole('list', { name: 'Code hosts' })).toBeVisible()
    // Closed, the tab after it has the window: kestrel's. The home's is a press away.
    await tabs.getByRole('button', { name: 'Close Settings' }).click()
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await tabs.getByRole('button', { name: /^Home/ }).click()
    await expect(projects.getByRole('button', { name: /^kestrel/ })).toBeVisible()

    // ⌘2 (Ctrl+2 elsewhere) opens the first project's tab, ⌘1 the home's.
    await app.window.keyboard.press('ControlOrMeta+2')
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await app.window.keyboard.press('ControlOrMeta+1')
    await expect(projects.getByRole('button', { name: /^kestrel/ })).toBeVisible()
  } finally {
    await app.close()
  }
})
