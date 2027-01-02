import { createHash, generateKeyPairSync, randomBytes } from 'node:crypto'
import { mkdirSync, mkdtempSync } from 'node:fs'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { approverPrint } from '@althar/contracts'
import { completeDevicePairing, createDeviceKey, decodePairingCode } from '@althar/transport-node'
import { test } from '@playwright/test'
import { Effect } from 'effect'

import { repository } from '../tests/repository'
import { expect, launch, type Win } from './driver/driver'
import { openFirstProject } from './driver/flows'

/*
 * Letting a paired phone approve (ADR-119), from the computer's side: Let it approve waits for the phone, counting down;
 * the key the phone enrolled shows by the print the phone shows too, to confirm; confirmed, the phone approves, on every
 * launch since, until Stop approvals, which asks first. A phone enrolls with its hardware's own attestation, which no
 * spec can make, so the enrolled key is put in the profile while Althar is closed, as the runtime keeps one.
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

/** The phones of Settings › Computers. */
const phonesOf = async (window: Win) => {
  await expect(window.getByRole('button', { name: /^Althar settings/ })).toBeVisible()
  await window.keyboard.press('ControlOrMeta+Shift+Comma')
  await window.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'Computers' }).click()
  const phones = window.getByRole('main').getByRole('region', { name: 'Phones' })
  await expect(phones.getByText('iPhone', { exact: true })).toBeVisible()
  return phones
}

/** An iPhone's key enrolled for the one paired phone, as its enrollment would have left it: not confirmed. Its print. */
const enrolled = (home: string) => {
  const key = generateKeyPairSync('ec', { namedCurve: 'P-256' }).publicKey.export({ format: 'der', type: 'spki' })
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'))
  try {
    const made = store
      .prepare(
        `INSERT INTO approvers (id, device_id, public_key, algorithm, platform, protection, unlock, enrolled_at, enrolled_by)
        SELECT ?, device_id, ?, 'ES256', 'ios', 'secure_enclave', 'biometric', ?, (SELECT id FROM devices WHERE name <> 'iPhone' LIMIT 1)
        FROM client_devices WHERE device_id IN (SELECT id FROM devices WHERE name = 'iPhone')`,
      )
      .run(`apr_${randomBytes(16).toString('hex')}`, key.toString('base64url'), new Date().toISOString())
    expect(made.changes).toBe(1)
  } finally {
    store.close()
  }
  return approverPrint(createHash('sha256').update(key).digest('hex'))
}

test('lets a paired phone approve, confirms its key by its print, and stops it', async () => {
  mkdirSync('test-results/phone-approvals', { recursive: true })
  const shoot = async (window: Win, name: string) => {
    await window.still()
    await window.screenshot({ path: `test-results/phone-approvals/${name}.png` })
  }
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const env = { ALTHAR_PHONE_HOST: 'localhost', ALTHAR_PHONE_PORT: String(await freePort()) }
  const first = await launch(home, env)
  try {
    const { window } = first
    await openFirstProject(first, repository(home))
    await window.getByRole('button', { name: 'Computers', exact: true }).click()
    await window.getByRole('menuitem', { name: 'Pair a phone…', exact: true }).click()
    const dialog = window.getByRole('dialog', { name: 'Pair a phone with This Mac' })
    await dialog.getByRole('button', { name: 'Let phones in' }).click()
    const code = decodePairingCode((await dialog.getByText(/^althar-pairing1\./).textContent()) ?? '')
    await Effect.runPromise(Effect.scoped(Effect.flatMap(createDeviceKey, (key) => completeDevicePairing(code, key, 'iPhone'))))
    await expect(dialog.getByText('iPhone is paired')).toBeVisible()
    await dialog.getByRole('button', { name: 'Done' }).click()

    // Asked for, it waits for the phone at once, for five minutes.
    const phones = await phonesOf(window)
    await phones.getByRole('button', { name: 'Let it approve' }).click()
    await expect(phones.getByText('Open Althar on iPhone to finish')).toBeVisible()
    await expect(phones.getByText(/^4:\d\d/)).toBeVisible()
    await expect(phones.getByRole('button', { name: 'Let it approve' })).toHaveCount(0)
    await shoot(window, '1-waiting')
  } finally {
    await first.close()
  }

  const print = enrolled(home)
  const second = await launch(home, env)
  try {
    const { window } = second
    const phones = await phonesOf(window)
    // The key it enrolled, by its print, with what confirming it means.
    const check = phones.getByRole('region', { name: 'Check that iPhone shows this key' })
    await expect(check).toContainText(print)
    await expect(check).toContainText('Kept in the Secure Enclave')
    await expect(check).toContainText('asking for Face ID or Touch ID each time.')
    await shoot(window, '2-confirm')
    await check.getByRole('button', { name: 'Confirm', exact: true }).click()
    await expect(check).toHaveCount(0)
    await expect(phones.getByText('Approves since Today, its key in the Secure Enclave')).toBeVisible()
    await shoot(window, '3-approves')

    // Stopping asks first; stopped, the phone stays paired and can be let approve again.
    await phones.getByRole('button', { name: 'Stop approvals' }).click()
    const ask = window.getByRole('dialog', { name: 'Stop approvals from iPhone?' })
    await expect(ask).toContainText('iPhone stays paired.')
    await shoot(window, '4-stop')
    await ask.getByRole('button', { name: 'Cancel' }).click()
    await expect(phones.getByText(/^Approves since Today/)).toBeVisible()
    await phones.getByRole('button', { name: 'Stop approvals' }).click()
    await ask.getByRole('button', { name: 'Stop approvals' }).click()
    await expect(phones.getByRole('button', { name: 'Let it approve' })).toBeVisible()
    await expect(phones.getByText('iPhone', { exact: true })).toBeVisible()
  } finally {
    await second.close()
  }

  // The store has it as the window said: confirmed, then taken off.
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
  try {
    const [kept] = store.prepare('SELECT confirmed_at, revoked_at FROM approvers').all()
    expect(kept?.['confirmed_at']).not.toBeNull()
    expect(kept?.['revoked_at']).not.toBeNull()
  } finally {
    store.close()
  }
})
