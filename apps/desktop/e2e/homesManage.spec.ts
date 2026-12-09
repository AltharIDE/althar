import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { budget } from '@althar/testing/budget'
import { expect, type Page, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { launch, openFirstProject, shownWindows, still, windowIdOf } from './support'

/*
 * The workspaces in this computer's window, with a workspace saved and no SSH host to
 * reach (workspaces.spec.ts connects one, on Linux): the chip at the bar's end,
 * its menu, and Manage workspaces, which draws each workspace by its projects (this
 * computer's live, as its window reads them; the saved workspace's quiet, as a
 * window on it last read them), and changes a workspace's connection in place.
 * Then going to the saved workspace in place: its window takes this one's place,
 * this computer's parked behind it, and Go back, its own menu, or Open in a
 * new window from Manage workspaces. Then picks made faster than a workspace's window
 * draws, which only the latest takes the place for. Its screenshots are the
 * chip's evidence
 * (test-results/homes-manage-*.png, workspaces-in-place-*.png).
 */

const workspaceId = `home_${'a1'.repeat(16)}`
// Saved as homes.json keeps them.
const saved = { id: `remote_${'b2'.repeat(16)}`, name: 'hetzner-01', homeId: workspaceId, ssh: { target: 'me@hetzner-01.invalid' } }
const studio = {
  id: `remote_${'c3'.repeat(16)}`,
  name: 'studio',
  homeId: `home_${'d4'.repeat(16)}`,
  ssh: { target: 'me@studio.invalid' },
}

/** Picks made from a window one after another, each before the window the first opens has drawn. */
const pick = (page: Page, ...ids: string[]) =>
  page.evaluate((all) => {
    for (const id of all) void window.althar.workspaces!.open(id)
  }, ids)

test('leads the bar with this computer once a workspace is saved, and Manage workspaces by each workspace’s projects', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const profile = join(home, 'profile')
  mkdirSync(profile, { mode: 0o700 })
  writeFileSync(join(profile, 'homes.json'), JSON.stringify({ version: 1, homes: [saved] }), { mode: 0o600 })
  writeFileSync(
    join(profile, 'home-glances.json'),
    JSON.stringify({
      version: 1,
      opened: { [saved.id]: Date.now() - 40 * 60_000 },
      projects: {
        [workspaceId]: [
          { id: 'prj_ledger', name: 'ledger', ink: 'moss' },
          { id: 'prj_infra', name: 'infra', ink: 'slate' },
        ],
      },
    }),
    { mode: 0o600 },
  )
  const { electronApp, page } = await launch(home)
  try {
    await openFirstProject(electronApp, page, repository(projects))
    // With a workspace saved, this computer leads the bar, named as the system names it.
    const chip = page.getByRole('button', { name: /^This (Mac|PC|computer)\. Computers$/ })
    await expect(chip).toBeVisible()
    await chip.click()
    const menu = page.getByRole('menu', { name: 'Computers' })
    await expect(menu.getByRole('menuitem', { name: /hetzner-01/ })).toBeVisible()
    await still(page)
    await menu.screenshot({ path: 'test-results/homes-manage-01-menu.png', scale: 'css' })
    await menu.getByRole('menuitem', { name: 'Manage workspaces…' }).click()

    const manage = page.getByRole('dialog', { name: 'Workspaces' })
    await expect(manage.getByRole('button', { name: /^kestrel/ })).toBeVisible()
    await expect(manage.getByRole('button', { name: 'ledger', exact: true })).toBeVisible()
    await expect(manage.getByText('40 minutes ago', { exact: true })).toBeVisible()
    for (const scheme of ['light', 'dark'] as const) {
      await page.emulateMedia({ colorScheme: scheme })
      await still(page)
      await manage.screenshot({ path: `test-results/homes-manage-02-${scheme}.png`, scale: 'css' })
    }
    await page.emulateMedia({ colorScheme: 'light' })

    await manage.getByRole('button', { name: 'hetzner-01, more' }).click()
    await page.getByRole('menuitem', { name: 'Rename' }).click()
    await manage.getByLabel('Name', { exact: true }).fill('Discard this name')
    await still(page)
    await manage.screenshot({ path: 'test-results/homes-manage-rename.png', scale: 'css' })
    await manage.getByLabel('Name', { exact: true }).press('Escape')
    await expect(manage).toBeVisible()
    await expect(manage.getByText('hetzner-01', { exact: true })).toBeVisible()
    expect(await page.evaluate(async () => (await window.althar.workspaces!.list())[0]?.name)).toBe('hetzner-01')

    await manage.getByRole('button', { name: 'hetzner-01, more' }).click()
    await page.getByRole('menuitem', { name: 'Edit connection' }).click()
    await expect(manage.getByLabel('SSH host', { exact: true })).toBeFocused()
    await manage.getByLabel('SSH host', { exact: true }).fill('me@hetzner-02.invalid')
    await still(page)
    await manage.screenshot({ path: 'test-results/homes-manage-03-edit.png', scale: 'css' })
    await manage.getByRole('button', { name: 'Cancel', exact: true }).click()
    await manage.getByRole('button', { name: 'Close', exact: true }).click()

    // Forget is at once, with Undo.
    await manage.getByRole('button', { name: 'hetzner-01, more' }).click()
    await page.getByRole('menuitem', { name: 'Forget' }).click()
    await expect(manage.getByText('Forgot hetzner-01.')).toBeVisible()
    await manage.getByRole('button', { name: 'Undo', exact: true }).click()
    await expect(manage.getByRole('button', { name: 'hetzner-01, more' })).toBeAttached()
    await expect.poll(() => page.evaluate(async () => (await window.althar.workspaces!.list()).length)).toBe(1)
    await manage.getByRole('button', { name: 'Done', exact: true }).click()

    // A host that can't be reached: its problem at the field, and the form as it was.
    await electronApp.evaluate(({ Menu }) => Menu.getApplicationMenu()?.getMenuItemById('workspaces')?.click())
    await page.getByRole('menuitem', { name: 'Connect a workspace…' }).click()
    const connect = page.getByRole('dialog', { name: 'Connect a workspace' })
    await connect.getByRole('radio', { name: 'SSH', exact: true }).click()
    await connect.getByLabel('SSH host', { exact: true }).fill('me@nowhere.invalid')
    await connect.getByRole('button', { name: 'Check host', exact: true }).click()
    await expect(connect.getByRole('alert')).toBeVisible()
    await still(page)
    await connect.screenshot({ path: 'test-results/homes-manage-04-refused.png', scale: 'css' })
    await connect.getByRole('button', { name: 'Cancel', exact: true }).click()

    // This computer, leading the bar, with every workspace in its menu: light and dark, the whole window.
    const local = await windowIdOf(electronApp, page)
    await chip.click()
    await expect(page.getByRole('menu', { name: 'Computers' })).toBeVisible()
    for (const scheme of ['light', 'dark'] as const) {
      await page.emulateMedia({ colorScheme: scheme })
      await still(page)
      await page.screenshot({ path: `test-results/homes-in-place-01-menu-${scheme}.png`, scale: 'css' })
    }
    await page.emulateMedia({ colorScheme: 'light' })

    // Going to the saved workspace: its own window takes this one's place, this computer's parked behind it.
    const opened = electronApp.waitForEvent('window', { predicate: (candidate) => candidate !== page })
    await page
      .getByRole('menu', { name: 'Computers' })
      .getByRole('menuitem', { name: /hetzner-01/ })
      .click()
    const remote = await opened
    const away = await windowIdOf(electronApp, remote)
    await expect.poll(() => shownWindows(electronApp)).toEqual([away])
    // Its host can't be reached: it says so, and Go back gives the place back to the window it came from.
    const back = remote.getByRole('button', { name: 'Go back', exact: true })
    await expect(back).toBeVisible({ timeout: budget.medium })
    await expect(remote.getByRole('button', { name: /^hetzner-01, (disconnected|reconnecting)\. Computers$/ })).toBeVisible()
    for (const scheme of ['light', 'dark'] as const) {
      await remote.emulateMedia({ colorScheme: scheme })
      await still(remote)
      await remote.screenshot({ path: `test-results/homes-in-place-02-home-${scheme}.png`, scale: 'css' })
    }
    await remote.emulateMedia({ colorScheme: 'light' })
    await back.click()
    await expect.poll(() => shownWindows(electronApp)).toEqual([local])
    await expect(page.getByRole('heading', { name: 'kestrel', exact: true })).toBeVisible()

    // Parked, not closed: going there again opens no window, and its own menu brings this computer back.
    await chip.click()
    await page
      .getByRole('menu', { name: 'Computers' })
      .getByRole('menuitem', { name: /hetzner-01/ })
      .click()
    await expect.poll(() => shownWindows(electronApp)).toEqual([away])
    await remote.getByRole('button', { name: /^hetzner-01, .*Computers$/ }).click()
    await remote.getByRole('menuitem', { name: /^This (Mac|PC|computer)/ }).click()
    await expect.poll(() => shownWindows(electronApp)).toEqual([local])
    expect(electronApp.windows().filter((one) => one.url().includes('/renderer/index.html'))).toHaveLength(2)

    // Apart, from Manage workspaces: the workspace in a window of its own beside this one, both shown.
    await chip.click()
    await page.getByRole('menuitem', { name: 'Manage workspaces…' }).click()
    await manage.getByRole('button', { name: 'hetzner-01, more' }).click()
    await page.getByRole('menuitem', { name: 'Open in a new window' }).click()
    await expect.poll(() => shownWindows(electronApp)).toEqual([local, away].toSorted((a, b) => a - b))
  } finally {
    await electronApp.close()
  }
})

test('takes the place for the person’s latest pick, however quickly they pick before a workspace’s window has drawn', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const profile = join(home, 'profile')
  mkdirSync(profile, { mode: 0o700 })
  writeFileSync(join(profile, 'homes.json'), JSON.stringify({ version: 1, homes: [saved, studio] }), { mode: 0o600 })
  const { electronApp, page } = await launch(home)
  try {
    await openFirstProject(electronApp, page, repository(projects))
    const local = await windowIdOf(electronApp, page)
    const renderers = () => electronApp.windows().filter((one) => one.url().includes('/renderer/index.html'))

    // The same workspace twice: one window, which takes the place once drawn, and Go back gives it back.
    const opened = electronApp.waitForEvent('window', { predicate: (candidate) => candidate !== page })
    await pick(page, saved.id, saved.id)
    const hetzner = await opened
    const away = await windowIdOf(electronApp, hetzner)
    await expect(hetzner.getByRole('button', { name: 'Go back', exact: true })).toBeVisible({ timeout: budget.medium })
    await expect.poll(() => shownWindows(electronApp)).toEqual([away])
    expect(renderers()).toHaveLength(2)
    await hetzner.getByRole('button', { name: 'Go back', exact: true }).click()
    await expect.poll(() => shownWindows(electronApp)).toEqual([local])

    // Another workspace, then the first again at once: the first takes the place now, and the other, drawn after, waits
    // behind it; going back goes where the person was, never to the home they didn't stay on.
    const next = electronApp.waitForEvent('window', { predicate: (candidate) => candidate !== page && candidate !== hetzner })
    await pick(page, studio.id, saved.id)
    const overtaken = await next
    await expect(overtaken.getByRole('button', { name: 'Go back', exact: true })).toBeVisible({ timeout: budget.medium })
    await expect.poll(() => shownWindows(electronApp)).toEqual([away])
    expect(renderers()).toHaveLength(3)
    await hetzner.getByRole('button', { name: 'Go back', exact: true }).click()
    await expect.poll(() => shownWindows(electronApp)).toEqual([local])
  } finally {
    await electronApp.close()
  }
})

test('leaves this window where it is when a later pick brings forward a workspace shown beside it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const profile = join(home, 'profile')
  mkdirSync(profile, { mode: 0o700 })
  writeFileSync(join(profile, 'homes.json'), JSON.stringify({ version: 1, homes: [saved, studio] }), { mode: 0o600 })
  const { electronApp, page } = await launch(home)
  try {
    await openFirstProject(electronApp, page, repository(projects))
    const local = await windowIdOf(electronApp, page)
    // hetzner-01 in a window of its own beside this one, both shown.
    const opened = electronApp.waitForEvent('window', { predicate: (candidate) => candidate !== page })
    await page.evaluate((id) => window.althar.workspaces!.openApart!(id), saved.id)
    const hetzner = await opened
    const beside = await windowIdOf(electronApp, hetzner)
    await expect(hetzner.getByRole('button', { name: 'Go back', exact: true })).toBeVisible({ timeout: budget.medium })
    const both = [local, beside].toSorted((a, b) => a - b)
    await expect.poll(() => shownWindows(electronApp)).toEqual(both)

    // From this window, studio, which has no window yet, then at once hetzner-01, shown beside: hetzner-01 comes
    // forward, and studio, drawn after, waits parked behind this window rather than taking its place.
    const next = electronApp.waitForEvent('window', { predicate: (candidate) => candidate !== page && candidate !== hetzner })
    await pick(page, studio.id, saved.id)
    const overtaken = await next
    await expect(overtaken.getByRole('button', { name: 'Go back', exact: true })).toBeVisible({ timeout: budget.medium })
    await expect.poll(() => shownWindows(electronApp)).toEqual(both)
    // Picked again, it comes out from behind this window, drawn already.
    await pick(page, studio.id)
    await expect.poll(() => shownWindows(electronApp)).toEqual([beside, await windowIdOf(electronApp, overtaken)].toSorted((a, b) => a - b))
  } finally {
    await electronApp.close()
  }
})
