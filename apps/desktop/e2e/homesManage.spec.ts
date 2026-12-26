import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { budget } from '@althar/testing/budget'
import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { holdsTo, openFirstProject } from './driver/flows'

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
  const app = await launch(home)
  try {
    await openFirstProject(app, repository(projects))
    // With a workspace saved, this computer leads the bar, named as the system names it.
    const chip = app.window.getByRole('button', { name: /^This (Mac|PC|computer)\. Computers$/ })
    await expect(chip).toBeVisible()
    await chip.click()
    const menu = app.window.getByRole('menu', { name: 'Computers' })
    await expect(menu.getByRole('menuitem', { name: /hetzner-01/ })).toBeVisible()
    await app.window.still()
    await menu.screenshot({ path: 'test-results/homes-manage-01-menu.png' })
    await menu.getByRole('menuitem', { name: 'Manage workspaces…' }).click()

    const manage = app.window.getByRole('dialog', { name: 'Workspaces' })
    await expect(manage.getByRole('button', { name: /^kestrel/ })).toBeVisible()
    await expect(manage.getByRole('button', { name: 'ledger', exact: true })).toBeVisible()
    await expect(manage.getByText('40 minutes ago', { exact: true })).toBeVisible()
    for (const scheme of ['light', 'dark'] as const) {
      await app.window.emulate({ colorScheme: scheme })
      await app.window.still()
      await manage.screenshot({ path: `test-results/homes-manage-02-${scheme}.png` })
    }
    await app.window.emulate({ colorScheme: 'light' })

    await manage.getByRole('button', { name: 'hetzner-01, more' }).click()
    await app.window.getByRole('menuitem', { name: 'Rename' }).click()
    await holdsTo(manage.getByLabel('Name', { exact: true }), 120)
    await manage.getByLabel('Name', { exact: true }).fill('Discard this name')
    await app.window.still()
    await manage.screenshot({ path: 'test-results/homes-manage-rename.png' })
    await manage.getByLabel('Name', { exact: true }).press('Escape')
    await expect(manage).toBeVisible()
    await expect(manage.getByText('hetzner-01', { exact: true })).toBeVisible()
    expect((await app.window.savedWorkspaces())[0]?.name).toBe('hetzner-01')

    await manage.getByRole('button', { name: 'hetzner-01, more' }).click()
    await app.window.getByRole('menuitem', { name: 'Edit connection' }).click()
    await expect(manage.getByLabel('SSH host', { exact: true })).toBeFocused()
    await holdsTo(manage.getByLabel('SSH host', { exact: true }), 4096)
    await manage.getByLabel('SSH host', { exact: true }).fill('me@hetzner-02.invalid')
    await app.window.still()
    await manage.screenshot({ path: 'test-results/homes-manage-03-edit.png' })
    await manage.getByRole('button', { name: 'Cancel', exact: true }).click()
    await manage.getByRole('button', { name: 'Close', exact: true }).click()

    // Forget is at once, with Undo.
    await manage.getByRole('button', { name: 'hetzner-01, more' }).click()
    await app.window.getByRole('menuitem', { name: 'Forget' }).click()
    await expect(manage.getByText('Forgot hetzner-01.')).toBeVisible()
    await manage.getByRole('button', { name: 'Undo', exact: true }).click()
    await expect(manage.getByRole('button', { name: 'hetzner-01, more' })).toBeAttached()
    await expect.poll(async () => (await app.window.savedWorkspaces()).length).toBe(1)
    await manage.getByRole('button', { name: 'Done', exact: true }).click()

    // A host that can't be reached: its problem at the field, and the form as it was.
    await app.pressMenu('workspaces')
    await app.window.getByRole('menuitem', { name: 'Connect a workspace…' }).click()
    const connect = app.window.getByRole('dialog', { name: 'Connect a workspace' })
    await connect.getByRole('radio', { name: 'SSH', exact: true }).click()
    await connect.getByLabel('SSH host', { exact: true }).fill('me@nowhere.invalid')
    await connect.getByRole('button', { name: 'Check host', exact: true }).click()
    await expect(connect.getByRole('alert')).toBeVisible()
    await app.window.still()
    await connect.screenshot({ path: 'test-results/homes-manage-04-refused.png' })
    await connect.getByRole('button', { name: 'Cancel', exact: true }).click()

    // This computer, leading the bar, with every workspace in its menu: light and dark, the whole window.
    const local = await app.window.name()
    await chip.click()
    await expect(app.window.getByRole('menu', { name: 'Computers' })).toBeVisible()
    for (const scheme of ['light', 'dark'] as const) {
      await app.window.emulate({ colorScheme: scheme })
      await app.window.still()
      await app.window.screenshot({ path: `test-results/homes-in-place-01-menu-${scheme}.png` })
    }
    await app.window.emulate({ colorScheme: 'light' })

    // Going to the saved workspace: its own window takes this one's place, this computer's parked behind it.
    const remote = await app.opening(() =>
      app.window
        .getByRole('menu', { name: 'Computers' })
        .getByRole('menuitem', { name: /hetzner-01/ })
        .click(),
    )
    const away = await remote.name()
    await expect.poll(() => app.showing()).toEqual([away])
    // Its host can't be reached: it says so, and Go back gives the place back to the window it came from.
    const back = remote.getByRole('button', { name: 'Go back', exact: true })
    await expect(back).toBeVisible({ timeout: budget.medium })
    await expect(remote.getByRole('button', { name: /^hetzner-01, (disconnected|reconnecting)\. Computers$/ })).toBeVisible()
    for (const scheme of ['light', 'dark'] as const) {
      await remote.emulate({ colorScheme: scheme })
      await remote.still()
      await remote.screenshot({ path: `test-results/homes-in-place-02-home-${scheme}.png` })
    }
    await remote.emulate({ colorScheme: 'light' })
    await back.click()
    await expect.poll(() => app.showing()).toEqual([local])
    await expect(app.window.getByRole('heading', { name: 'kestrel', exact: true })).toBeVisible()

    // Parked, not closed: going there again opens no window, and its own menu brings this computer back.
    await chip.click()
    await app.window
      .getByRole('menu', { name: 'Computers' })
      .getByRole('menuitem', { name: /hetzner-01/ })
      .click()
    await expect.poll(() => app.showing()).toEqual([away])
    await remote.getByRole('button', { name: /^hetzner-01, .*Computers$/ }).click()
    await remote.getByRole('menuitem', { name: /^This (Mac|PC|computer)/ }).click()
    await expect.poll(() => app.showing()).toEqual([local])
    expect(await app.windows()).toHaveLength(2)

    // Apart, from Manage workspaces: the workspace in a window of its own beside this one, both shown.
    await chip.click()
    await app.window.getByRole('menuitem', { name: 'Manage workspaces…' }).click()
    await manage.getByRole('button', { name: 'hetzner-01, more' }).click()
    await app.window.getByRole('menuitem', { name: 'Open in a new window' }).click()
    await expect.poll(() => app.showing()).toEqual([local, away].toSorted())
  } finally {
    await app.close()
  }
})

test('takes the place for the person’s latest pick, however quickly they pick before a workspace’s window has drawn', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const profile = join(home, 'profile')
  mkdirSync(profile, { mode: 0o700 })
  writeFileSync(join(profile, 'homes.json'), JSON.stringify({ version: 1, homes: [saved, studio] }), { mode: 0o600 })
  const app = await launch(home)
  try {
    await openFirstProject(app, repository(projects))
    const local = await app.window.name()

    // The same workspace twice: one window, which takes the place once drawn, and Go back gives it back.
    const hetzner = await app.opening(() => app.window.openWorkspaces(saved.id, saved.id))
    const away = await hetzner.name()
    await expect(hetzner.getByRole('button', { name: 'Go back', exact: true })).toBeVisible({ timeout: budget.medium })
    await expect.poll(() => app.showing()).toEqual([away])
    expect(await app.windows()).toHaveLength(2)
    await hetzner.getByRole('button', { name: 'Go back', exact: true }).click()
    await expect.poll(() => app.showing()).toEqual([local])

    // Another workspace, then the first again at once: the first takes the place now, and the other, drawn after, waits
    // behind it; going back goes where the person was, never to the home they didn't stay on.
    const overtaken = await app.opening(() => app.window.openWorkspaces(studio.id, saved.id))
    await expect(overtaken.getByRole('button', { name: 'Go back', exact: true })).toBeVisible({ timeout: budget.medium })
    await expect.poll(() => app.showing()).toEqual([away])
    expect(await app.windows()).toHaveLength(3)
    await hetzner.getByRole('button', { name: 'Go back', exact: true }).click()
    await expect.poll(() => app.showing()).toEqual([local])
  } finally {
    await app.close()
  }
})

test('leaves this window where it is when a later pick brings forward a workspace shown beside it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const profile = join(home, 'profile')
  mkdirSync(profile, { mode: 0o700 })
  writeFileSync(join(profile, 'homes.json'), JSON.stringify({ version: 1, homes: [saved, studio] }), { mode: 0o600 })
  const app = await launch(home)
  try {
    await openFirstProject(app, repository(projects))
    const local = await app.window.name()
    // hetzner-01 in a window of its own beside this one, both shown.
    const hetzner = await app.opening(() => app.window.openApart(saved.id))
    const beside = await hetzner.name()
    await expect(hetzner.getByRole('button', { name: 'Go back', exact: true })).toBeVisible({ timeout: budget.medium })
    const both = [local, beside].toSorted()
    await expect.poll(() => app.showing()).toEqual(both)

    // From this window, studio, which has no window yet, then at once hetzner-01, shown beside: hetzner-01 comes
    // forward, and studio, drawn after, waits parked behind this window rather than taking its place.
    const overtaken = await app.opening(() => app.window.openWorkspaces(studio.id, saved.id))
    await expect(overtaken.getByRole('button', { name: 'Go back', exact: true })).toBeVisible({ timeout: budget.medium })
    await expect.poll(() => app.showing()).toEqual(both)
    // Picked again, it comes out from behind this window, drawn already.
    await app.window.openWorkspaces(studio.id)
    await expect.poll(() => app.showing()).toEqual([beside, await overtaken.name()].toSorted())
  } finally {
    await app.close()
  }
})
