import { mkdirSync, mkdtempSync } from 'node:fs'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { completeDevicePairing, createDeviceKey, decodePairingCode } from '@althar/transport-node'
import { deviceWords } from '@althar/ui/device'
import { expect, type Page, test } from '@playwright/test'
import { Effect } from 'effect'

import { repository } from '../tests/repository'
import { fakeCloud } from './fakeCloud'
import { launch, openFirstProject, sizeWindow, still, withFeatures } from './support'

/*
 * Reach this computer from anywhere, in the built app against Althar Cloud faked on this computer (fakeCloud.ts):
 * signed in in place from the relay's line at the foot of Pair a phone, the relay comes on by itself, its key
 * registered with the account; the cloud fails to give its pass (503, with a reason of its own), so it keeps trying,
 * never stopped. Turned off on Settings › Your account, this computer still pairs a phone on its Wi-Fi, over HTTPS, and the
 * line offers the relay again. And unlinked by the cloud while still signed in here, signing in again as the same
 * person brings it back. Each shot is kept in test-results/relay.
 */

/** This computer as the window names it where the spec runs: this Mac, this PC or this computer. */
const here = deviceWords(process.platform)
/** Pair a phone, from the workspaces menu or Settings, whichever way the window names this computer there. */
const PAIR = /^Pair a phone with This (Mac|PC|computer)$/

const MARA = { id: 'act_1', name: 'Mara Okafor', handle: 'mara', email: 'mara@kestrel.dev' }

const freePort = () =>
  new Promise<number>((resolve, reject) => {
    const server = createServer()
    server.once('error', reject)
    server.listen(0, '127.0.0.1', () => {
      const address = server.address()
      server.close(() => (address === null || typeof address === 'string' ? reject(new Error('No port')) : resolve(address.port)))
    })
  })

const shoot = async (page: Page, name: string) => {
  await still(page)
  await page.screenshot({ path: `test-results/relay/${name}.png`, scale: 'css', animations: 'disabled' })
}

test('signs in from Pair a phone’s relay line, keeps trying while the cloud fails, turns off, and still pairs on the Wi-Fi', async () => {
  mkdirSync('test-results/relay', { recursive: true })
  const cloud = await fakeCloud()
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  // Accounts, and the relay with them, are behind their feature flag, off until they ship: on here.
  withFeatures(home, { accounts: true })
  const port = await freePort()
  const { electronApp, page } = await launch(home, {
    ALTHAR_CLOUD_ORIGIN: cloud.origin,
    ALTHAR_PHONE_HOST: 'localhost',
    ALTHAR_PHONE_PORT: String(port),
  })
  const main = page.getByRole('main')
  try {
    await sizeWindow(electronApp, page, 1180, 800)
    await openFirstProject(electronApp, page, repository(home))
    await page.getByRole('button', { name: 'Computers', exact: true }).click()
    await page.getByRole('menuitem', { name: 'Pair a phone…', exact: true }).click()
    let dialog = page.getByRole('dialog', { name: PAIR })

    // Signed out, the dialog's foot offers the relay, and signs in there, its code in place.
    await expect(dialog.getByText(`Sign in, and your phone reaches ${here.this} away from its Wi-Fi too. Free.`)).toBeVisible()
    await dialog.getByRole('button', { name: 'Sign in', exact: true }).click()
    await expect(dialog.getByText('Waiting for your browser')).toBeVisible()
    await shoot(page, '1-sign-in-in-place')
    cloud.confirm(MARA)

    // Signed in, the relay comes on: its key registered with the account, then its pass asked for, which the cloud
    // fails to give, so it keeps connecting rather than stopping.
    await expect(dialog.getByText('Connecting to the relay…')).toBeVisible()
    await expect.poll(() => cloud.relayKeys()).toBe(1)
    await expect.poll(() => cloud.passesAsked()).toBeGreaterThan(0)
    // The code it signed in with goes once the sign-in is through.
    await expect(dialog.getByText('Waiting for your browser')).toBeHidden()
    await shoot(page, '2-connecting-in-pair-a-phone')
    await page.keyboard.press('Escape')
    await expect(dialog).toBeHidden()

    // Settings › Your account: the card, on and connecting, with why, and its switch.
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    await page.getByRole('button', { name: /^Mara Okafor/ }).click()
    const card = main.getByRole('region', { name: `Reach ${here.this} from anywhere` })
    const toggle = card.getByRole('switch', { name: `Reach ${here.this} from anywhere` })
    await expect(toggle).toBeChecked()
    await expect(card.getByText('Connecting to the relay…')).toBeVisible()
    await expect(card.getByText('Althar couldn’t reach Althar Cloud for this computer’s pass. It keeps trying.')).toBeVisible()
    await card.scrollIntoViewIfNeeded()
    await shoot(page, '3-card-connecting')

    // Turned off: off at once, and it stays off.
    await toggle.click()
    await expect(toggle).not.toBeChecked()
    await expect(card.getByText('Connecting to the relay…')).toBeHidden()
    await expect(card.getByText(/^Your phone and other computers reach it away from its Wi-Fi/)).toBeVisible()
    await shoot(page, '4-card-off')

    // Off, this computer still pairs a phone on its own network, and the line under it offers the relay again.
    await page.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'Computers' }).click()
    await main
      .getByRole('region', { name: 'Phones' })
      .getByRole('button', { name: /^Pair a phone/ })
      .click()
    dialog = page.getByRole('dialog', { name: PAIR })
    await dialog.getByRole('button', { name: 'Let phones in' }).click()
    await expect(dialog.getByText('Scan it with your phone’s camera')).toBeVisible()
    await expect(dialog.getByText(`Your phone reaches ${here.this} only on its Wi-Fi.`)).toBeVisible()
    await expect(dialog.getByRole('button', { name: 'Reach it from anywhere' })).toBeVisible()
    const shown = await dialog.getByText(/^althar-pairing1\./).textContent()
    const code = decodePairingCode(`https://althar.ai/pair#${(shown ?? '').slice('althar-pairing'.length)}`)
    expect(code.origin).toBe(`https://localhost:${port}`)
    await Effect.runPromise(Effect.scoped(Effect.flatMap(createDeviceKey, (key) => completeDevicePairing(code, key, 'iPhone'))))
    await expect(dialog.getByText('iPhone is paired')).toBeVisible()
    await shoot(page, '5-paired-on-the-wifi-relay-off')
  } finally {
    await electronApp.close()
    await cloud.close()
  }
})

test('unlinked by the cloud while signed in, signing in again as the same person brings the relay back', async () => {
  mkdirSync('test-results/relay', { recursive: true })
  const cloud = await fakeCloud()
  cloud.refusePass('home_removed')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  withFeatures(home, { accounts: true })
  const { electronApp, page } = await launch(home, { ALTHAR_CLOUD_ORIGIN: cloud.origin })
  try {
    await sizeWindow(electronApp, page, 1180, 800)
    await openFirstProject(electronApp, page, repository(home))
    await page.getByRole('button', { name: 'Computers', exact: true }).click()
    await page.getByRole('menuitem', { name: 'Pair a phone…', exact: true }).click()
    const dialog = page.getByRole('dialog', { name: PAIR })
    await dialog.getByRole('button', { name: 'Sign in', exact: true }).click()
    await expect(dialog.getByText('Waiting for your browser')).toBeVisible()
    cloud.confirm(MARA)

    // Its pass refused as unlinked from the account: stopped, still signed in here, and the line asks for a sign-in again.
    await expect(dialog.getByText(`Your phone reaches ${here.this} only on its Wi-Fi until you sign in again.`)).toBeVisible()
    expect(cloud.passesAsked()).toBe(1)
    await shoot(page, '6-unlinked-sign-in-again')

    // Signed in again, as the same person: the relay asks for its pass again, and is on, connecting.
    await dialog.getByRole('button', { name: 'Sign in again' }).click()
    await expect(dialog.getByText('Waiting for your browser')).toBeVisible()
    cloud.confirm(MARA)
    await expect.poll(() => cloud.passesAsked()).toBeGreaterThan(1)
    await expect(dialog.getByText('Connecting to the relay…')).toBeVisible()
    await expect(dialog.getByText('Waiting for your browser')).toBeHidden()
    await shoot(page, '7-signed-in-again-connecting')
  } finally {
    await electronApp.close()
    await cloud.close()
  }
})
