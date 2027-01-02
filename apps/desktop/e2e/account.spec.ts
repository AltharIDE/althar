import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { fakeCloud } from './fakeCloud'
import { expect, launch, type Win } from './driver/driver'
import { openFirstProject } from './driver/flows'
import { withFeatures } from './support'

/*
 * The person's Althar account in the built app, against Althar Cloud faked on this computer (fakeCloud.ts): signed in
 * from Settings by a code the browser confirms; deleted once signed in again, as the cloud asks of someone with no
 * passkey, its banner across Settings, and cancelled from it; then signed in again in the browser as someone else,
 * which deletes nothing and says so; and signed out. Each shot is kept in test-results/account.
 */

const MARA = { id: 'act_1', name: 'Mara Okafor', handle: 'mara', email: 'mara@kestrel.dev' }
const LENA = { id: 'act_2', name: 'Lena Brandt', handle: 'lena', email: 'lena@kestrel.dev' }

const shoot = async (page: Win, name: string) => {
  await page.still()
  await page.screenshot({ path: `test-results/account/${name}.png`, animations: 'disabled' })
}

test('signs in from Settings, deletes the account once signed in again, cancels it, and deletes nothing for another account', async () => {
  const cloud = await fakeCloud()
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  // Accounts are behind their feature flag, off until they ship: on here, as a build from source's Feature flags menu turns them on.
  withFeatures(home, { accounts: true })
  const app = await launch(home, { ALTHAR_CLOUD_ORIGIN: cloud.origin })
  const page = app.window
  const main = page.getByRole('main')
  const banner = page.getByRole('status').filter({ hasText: 'Your account will be deleted on' })
  /** Delete account, which the cloud answers by asking for a sign-in from the last ten minutes; signed in again in the browser as `who`. */
  const deleteSigningInAgainAs = async (who: typeof MARA, shot?: string) => {
    cloud.age()
    await main.getByRole('button', { name: 'Delete account…' }).click()
    await page.getByRole('dialog').getByRole('button', { name: 'Delete account', exact: true }).click()
    const proving = page.getByRole('dialog', { name: 'Sign in again to delete it' })
    await proving.getByRole('button', { name: 'Sign in again' }).click()
    await expect(proving.getByText('Waiting for your browser')).toBeVisible()
    if (shot !== undefined) await shoot(page, shot)
    cloud.confirm(who)
  }
  try {
    await page.setSize(1180, 800)
    // A first run meets the door before the welcome, and goes on with no account.
    await expect(page.getByRole('heading', { name: 'Welcome to Althar', level: 1 })).toBeVisible()
    await expect(page.getByRole('list', { name: 'What an Althar account brings' }).getByRole('listitem')).toHaveCount(4)
    await shoot(page, 'account-00-door')
    await page.getByRole('button', { name: /^Use Althar on this / }).click()
    await openFirstProject(app, repo)
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    await page.getByRole('button', { name: /^Sign in to Althar/ }).click()
    await main.getByRole('button', { name: 'Sign in', exact: true }).click()
    await expect(main.getByText('Waiting for your browser')).toBeVisible()
    cloud.confirm(MARA)
    await expect(main.getByRole('textbox', { name: 'Name' })).toHaveValue('Mara Okafor')
    await expect(main.getByRole('textbox', { name: 'Handle' })).toHaveValue('mara')
    await expect(main.getByRole('button', { name: 'Sign out' })).toBeVisible()
    await expect(page.getByRole('button', { name: /^Mara Okafor/ })).toBeVisible()
    await shoot(page, 'account-01-signed-in')

    // Deleting, more than ten minutes after signing in: the cloud asks for a new sign-in, and once it's done, deletes.
    await deleteSigningInAgainAs(MARA, 'account-02-sign-in-again')
    await expect(banner).toBeVisible()
    await expect(page.getByRole('dialog')).toBeHidden()
    expect(cloud.deletionOf(MARA.id)).not.toBeNull()
    await shoot(page, 'account-03-deletion-scheduled')
    await banner.getByRole('button', { name: 'Cancel deletion' }).click()
    await expect(banner).toBeHidden()
    await expect.poll(() => cloud.deletionOf(MARA.id)).toBeNull()
    await expect(main.getByRole('button', { name: 'Delete account…' })).toBeVisible()

    // Signed in again in the browser as someone else: nothing is deleted, of either account, and the page says so.
    await deleteSigningInAgainAs(LENA)
    await expect(main.getByText('You signed in to another Althar account, so nothing was changed.')).toBeVisible()
    await expect(main.getByRole('textbox', { name: 'Name' })).toHaveValue('Lena Brandt')
    await expect(banner).toBeHidden()
    expect(cloud.deletionOf(MARA.id)).toBeNull()
    expect(cloud.deletionOf(LENA.id)).toBeNull()
    await shoot(page, 'account-04-another-account')

    // Signed out: at once here, and ended at the cloud behind it.
    await main.getByRole('button', { name: 'Sign out' }).click()
    await expect(main.getByRole('heading', { name: 'Sign in to Althar' })).toBeVisible()
    // Pressed from far down the page: the way in is in sight, not above it.
    await expect(main.getByRole('heading', { name: 'Sign in to Althar' })).toBeInViewport()
    await expect.poll(() => cloud.signOuts()).toBe(1)
    await shoot(page, 'account-05-signed-out')
  } finally {
    await app.close()
    await cloud.close()
  }
})
