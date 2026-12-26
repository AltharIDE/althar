import { mkdtempSync, readdirSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { test } from '@playwright/test'

import { expect, launch } from './driver/driver'
import { pastTheTour } from './driver/flows'

/*
 * An update whose migration can't run on the person's data: a profile made
 * by the version before, then the app again with a migration that always
 * fails (ALTHAR_FAIL_MIGRATION, a test hook). The window says so instead of
 * opening, the copy from before is in the profile's backups, Report this
 * opens Report a problem over it, and both the store and the copy are still
 * at the migration the version before left.
 *
 * And an Althar older than the data, as one gone back to is: it says which to
 * install.
 */

/** The migration a database is at, read with SQLite alone, as nothing of Althar's would change it. */
const migrationOf = (path: string) => {
  const database = new DatabaseSync(path, { readOnly: true })
  try {
    const checked = database.prepare('PRAGMA integrity_check').get()
    const latest = database.prepare('SELECT max(migration_id) AS at FROM schema_migrations').get()
    return { checked: checked?.integrity_check, at: latest?.at }
  } finally {
    database.close()
  }
}

test('an update that can’t move the data keeps a copy from before, leaves the data as it was, and says so', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-update-'))
  const profile = join(home, 'profile')

  const before = await launch(home)
  await pastTheTour(before.window)
  await expect(before.window.getByText('Claude Code').first()).toBeVisible()
  await before.close()
  const was = migrationOf(join(profile, 'althar.sqlite'))
  expect(was).toEqual({ checked: 'ok', at: expect.any(Number) })

  const app = await launch(home, { ALTHAR_FAIL_MIGRATION: '1' })
  const page = app.window
  let copy = ''
  try {
    await expect(page.getByRole('heading', { name: 'This update couldn’t move your data', level: 1 })).toBeVisible()
    if (process.platform !== 'darwin') await expect(page.getByRole('button', { name: 'Close the window' })).toHaveCount(1)
    await expect(page.getByRole('alert')).toContainText('A copy from before the update is kept.')
    const copies = readdirSync(join(profile, 'backups'))
    expect(copies).toEqual([
      expect.stringMatching(new RegExp(`^althar-${String(was.at).padStart(4, '0')}-\\d{4}-\\d{2}-\\d{2}-\\d{6}\\.sqlite$`)),
    ])
    copy = join(profile, 'backups', copies[0] ?? '')
    await expect(page.getByRole('region', { name: 'Copy from before the update' })).toContainText(copies[0] ?? '')
    await expect(page.getByRole('region', { name: 'What stopped it' })).toContainText('no such table: no_such_table')
    await page.still()
    await page.screenshot({ path: 'test-results/update-stopped.png' })

    // Report this opens Report a problem over the page, about the update, with no runtime to ask: main says what it can itself.
    await page.getByRole('button', { name: 'Report this' }).click()
    const report = page.getByRole('dialog', { name: 'Report a problem' })
    await expect(report).toBeVisible()
    await expect(report).toContainText('About an update that couldn’t move your data.')
    await report.getByRole('button', { name: 'See what’s sent' }).click()
    await expect(report.getByText('Install id')).toBeVisible()
    await page.screenshot({ path: 'test-results/update-stopped-report.png', animations: 'disabled' })
    await report.getByRole('button', { name: 'Cancel' }).click()
    await expect(report).toBeHidden()
    await expect(page.getByRole('heading', { name: 'This update couldn’t move your data', level: 1 })).toBeVisible()

    // Main shows the copy in the file manager, by the path only it holds.
    expect(await app.shownFiles()).toEqual([])
    await page.getByRole('button', { name: /^Show in / }).click()
    await expect.poll(() => app.shownFiles()).toEqual([copy])
  } finally {
    await app.close()
  }

  // The store and the copy are both at the migration the version before left, and whole.
  expect(migrationOf(join(profile, 'althar.sqlite'))).toEqual(was)
  expect(migrationOf(copy)).toEqual(was)
})

test('an Althar older than the data says which version opened it last, and leaves the data as it is', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-older-'))
  const profile = join(home, 'profile')
  const store = join(profile, 'althar.sqlite')
  const before = await launch(home)
  await pastTheTour(before.window)
  await expect(before.window.getByText('Claude Code').first()).toBeVisible()
  await before.close()

  // As a newer Althar leaves it: a migration on, and its version beside it.
  const database = new DatabaseSync(store)
  database.exec("INSERT INTO schema_migrations (migration_id, name) SELECT max(migration_id) + 1, 'from_later' FROM schema_migrations")
  database.close()
  writeFileSync(join(profile, 'opened-by.json'), '{"version":"99.1.0"}')
  const was = migrationOf(store)

  const app = await launch(home)
  const page = app.window
  try {
    await expect(page.getByRole('heading', { name: 'This Althar is older than your data', level: 1 })).toBeVisible()
    await expect(page.getByRole('alert')).toContainText('Install 99.1.0 or later to open it.')
    await expect(page.getByRole('button', { name: 'Report this' })).toHaveCount(0)
    await page.still()
    await page.screenshot({ path: 'test-results/older-than-the-data.png' })
    // In the person's browser, caught so that nothing opens on the computer running this.
    await app.catchOutside()
    await page.getByRole('button', { name: 'Download Althar 99.1.0' }).click()
    await expect.poll(() => app.outside()).toEqual(['https://github.com/AltharIDE/althar/releases/tag/v99.1.0'])
  } finally {
    await app.close()
  }
  expect(migrationOf(store)).toEqual(was)
})
