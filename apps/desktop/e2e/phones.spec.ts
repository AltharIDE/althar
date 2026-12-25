import { mkdirSync, mkdtempSync } from 'node:fs'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { completeDevicePairing, createDeviceKey, decodePairingCode } from '@althar/transport-node'
import { test } from '@playwright/test'
import { Effect } from 'effect'

import { repository } from '../tests/repository'
import { expect, launch, type Win } from './driver/driver'
import { openFirstProject } from './driver/flows'

/*
 * Pairing a phone with This Mac in the built app, as a phone does it over the
 * network: Pair a phone… from the workspaces menu, Let phones in, and the code it
 * shows, read back from its link (as a phone's camera hands it to the app),
 * pairs a device over HTTPS with This Mac's own certificate. The dialog hears
 * it, lists it, and Remove takes it off. Each step is shot into
 * test-results/phones, light and dark.
 */

const freePort = () =>
  new Promise<number>((resolve, reject) => {
    const server = createServer()
    server.once('error', reject)
    server.listen(0, '127.0.0.1', () => {
      const address = server.address()
      server.close(() => (address === null || typeof address === 'string' ? reject(new Error('No port')) : resolve(address.port)))
    })
  })

const shoot = async (page: Win, name: string) => {
  await page.still()
  await page.screenshot({ path: `test-results/phones/${name}.png` })
}

test('pairs a phone with This Mac from the workspaces menu, over HTTPS, and takes it off', async () => {
  mkdirSync('test-results/phones', { recursive: true })
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const port = await freePort()
  const app = await launch(home, { ALTHAR_PHONE_HOST: 'localhost', ALTHAR_PHONE_PORT: String(port) })
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    const openPairing = async () => {
      await page.getByRole('button', { name: 'Computers', exact: true }).click()
      await page.getByRole('menuitem', { name: 'Pair a phone…', exact: true }).click()
      return page.getByRole('dialog', { name: 'Pair a phone with This Mac' })
    }
    let dialog = await openPairing()
    await expect(dialog.getByText('Let phones in to This Mac')).toBeVisible()
    await shoot(page, '1-closed')
    await dialog.getByRole('button', { name: 'Let phones in' }).click()
    await expect(dialog.getByText('Scan it with your phone’s camera')).toBeVisible()
    await expect(dialog.getByText(`Phones reach it at localhost.`)).toBeVisible()
    await shoot(page, '2-code')
    // The button pressed is gone, and the keys go on inside the dialog, never to the window behind it.
    await page.keyboard.press('Tab')
    await expect(dialog.getByRole('button', { name: 'Copy', exact: true })).toBeFocused()
    await page.keyboard.press('Shift+Tab')
    await expect(dialog.getByRole('button', { name: 'Stop letting phones in' })).toBeFocused()
    await page.emulate({ colorScheme: 'dark' })
    await shoot(page, '2-code-dark')
    await page.emulate({ colorScheme: 'light' })

    // The phone: the link its camera read, back into the code, then pairing with the Mac's listener, pinned to its certificate.
    const shown = await dialog.getByText(/^althar-pairing1\./).textContent()
    const link = `https://althar.ai/pair#${(shown ?? '').slice('althar-pairing'.length)}`
    const code = decodePairingCode(link)
    expect(code.origin).toBe(`https://localhost:${port}`)
    await Effect.runPromise(Effect.scoped(Effect.flatMap(createDeviceKey, (key) => completeDevicePairing(code, key, 'iPhone'))))

    await expect(dialog.getByText('iPhone is paired')).toBeVisible()
    await expect(dialog.getByText('Paired just now')).toBeVisible()
    await shoot(page, '3-paired')
    await dialog.getByRole('button', { name: 'Done' }).click()
    await expect(dialog).toBeHidden()

    // Paired, it's among the Mac's computers too: Settings › Computers lists it under Phones.
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    await page.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'Computers' }).click()
    const phones = page.getByRole('main').getByRole('region', { name: 'Phones' })
    await expect(phones.getByText('iPhone', { exact: true })).toBeVisible()
    await phones.scrollIntoViewIfNeeded()
    await shoot(page, '3-settings-computers')

    // Again, from Settings' own Pair a phone…: a new code at once, the phone listed under it, and Remove takes it off.
    await phones.getByRole('button', { name: 'Pair a phone…' }).click()
    // Settings names the workspace by the device it's on: This Mac, This PC on Windows, or This computer on Linux.
    dialog = page.getByRole('dialog', { name: /^Pair a phone with This (Mac|PC|computer)$/ })
    await expect(dialog.getByText('Scan it with your phone’s camera')).toBeVisible()
    await expect(dialog.getByText('Paired with a code')).toBeVisible()
    await dialog.getByText('iPhone', { exact: true }).hover()
    await dialog.getByRole('button', { name: 'Remove' }).click()
    const asking = page.getByRole('dialog', { name: 'Remove iPhone?' })
    await shoot(page, '4-remove')
    await asking.getByRole('button', { name: 'Remove' }).click()
    await expect(dialog.getByText('Paired with a code')).toBeHidden()
    await page.keyboard.press('Escape')
    await expect(phones.getByRole('button', { name: /^Pair a phone\s*Answer your tasks/ })).toBeVisible()
  } finally {
    await app.close()
  }
})

test('keeps the keys in Pair a phone while the search is over it, and closes the search by a press beside it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home, {})
  const page = app.window
  try {
    await page.setSize(1280, 840)
    await openFirstProject(app, repository(home))
    await page.getByRole('button', { name: 'Computers', exact: true }).click()
    await page.getByRole('menuitem', { name: 'Pair a phone…', exact: true }).click()
    const pairing = page.getByRole('dialog', { name: 'Pair a phone with This Mac' })
    await expect(pairing).toBeVisible()
    // A new project opens behind it, and its name doesn't take the keys.
    await page.keyboard.press('ControlOrMeta+n')
    await page.keyboard.press('ControlOrMeta+k')
    const search = page.getByRole('dialog', { name: 'Search' })
    await expect(search).toBeVisible()
    await page.keyboard.type('typed')
    await page.keyboard.press('Escape')
    await page.still()
    await expect(search).toBeVisible()
    await expect(search.getByRole('combobox')).toHaveValue('')
    // A press beside the search closes it alone; then Escape closes the pairing, which had the keys.
    await page.mouse.click(40, 600)
    await expect(search).toBeHidden()
    await expect(pairing).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(pairing).toBeHidden()
    await expect(page.getByPlaceholder('Name the project')).toHaveValue('')
  } finally {
    await app.close()
  }
})
