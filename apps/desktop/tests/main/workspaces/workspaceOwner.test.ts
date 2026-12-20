import { createCipheriv, createDecipheriv, randomBytes } from 'node:crypto'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { removeTreeSync } from '@althar/testing'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { connectionCredentials } from '../../../src/main/workspaces/credentials'
import { workspaceOwners } from '../../../src/main/workspaces/owner'
import type { RunOptions } from '../../../src/main/workspaces/setup'

const roots: string[] = []
afterEach(() => {
  for (const root of roots.splice(0)) removeTreeSync(root)
})
const workspaceId = `home_${'1'.repeat(32)}`
const deviceId = `dev_${'2'.repeat(32)}`
const target = { target: 'deploy@vps.test', port: 2222 }
const ran = (code: number | null, stdout = '', stderr = '') => ({ code, stdout, stderr })
// A per-test authenticated sealer substitutes only for the OS keyring port.
const protection = () => {
  const secret = randomBytes(32)
  return async (sealing: boolean, value: string) => {
    const bytes = Buffer.from(value, sealing ? 'utf8' : 'base64')
    if (sealing) {
      const iv = randomBytes(12)
      const cipher = createCipheriv('aes-256-gcm', secret, iv)
      return Buffer.concat([iv, cipher.update(bytes), cipher.final(), cipher.getAuthTag()]).toString('base64')
    }
    const decipher = createDecipheriv('aes-256-gcm', secret, bytes.subarray(0, 12))
    decipher.setAuthTag(bytes.subarray(-16))
    return Buffer.concat([decipher.update(bytes.subarray(12, -16)), decipher.final()]).toString('utf8')
  }
}
/** A workspace, by what its `claim-owner` answers, with the window's own key store and log. */
const workspace = (answer: (args: ReadonlyArray<string>) => ReturnType<typeof ran>) => {
  const root = mkdtempSync(join(tmpdir(), 'althar-owner-'))
  roots.push(root)
  const credentials = connectionCredentials(root, protection())
  const logged: string[] = []
  const run = vi.fn(async (args: ReadonlyArray<string>, _options: RunOptions) => answer(args))
  const owners = workspaceOwners({ credentials, run, name: 'studio', log: (line) => void logged.push(line) })
  return { credentials, logged, run, claim: () => owners.claim(target, workspaceId, new AbortController().signal) }
}
const claimed = (enrolled: boolean, homeId = workspaceId) => ran(0, `${JSON.stringify({ homeId, deviceId, enrolled })}\n`)

describe('the window made its workspace’s owner', () => {
  it('offers the workspace a key of its own, by the ssh it’s given, and signs in with it once the workspace took it', async () => {
    const at = workspace(() => claimed(true))
    expect(await at.claim()).toBe(true)
    const { publicKey } = await at.credentials.ownerKey(workspaceId)
    const remote = at.run.mock.calls[0]?.[0].at(-1) ?? ''
    expect(remote).toContain('claim-owner --owner-key')
    expect(remote).toContain(publicKey)
    expect(remote).toContain('studio')
    expect(remote).toContain('--json')
    expect(at.run.mock.calls[0]?.[0]).toEqual(expect.arrayContaining(['-oStrictHostKeyChecking=yes', '-p', '2222', 'deploy@vps.test']))
    expect((await at.credentials.owner(workspaceId))?.deviceId).toBe(deviceId)
    // Claimed again, as each update does: the same key, the owner already.
    expect(await at.claim()).toBe(true)
    expect(at.run.mock.calls[1]?.[0].at(-1)).toContain(publicKey)
  })

  it('stays the SSH account’s socket where the workspace refuses it, and never throws', async () => {
    for (const refusal of [
      // Another window's key is its owner's.
      ran(1, '', 'This workspace has an owner already: another window’s key. It stays this window’s socket.\n'),
      // A release from before owners.
      ran(2, '', 'Unknown host command or option. Run althar-host --help.\n'),
      ran(255, '', 'ssh: connect to host vps.test port 2222: Connection refused\n'),
      ran(null),
      // Done, yet saying nothing the window reads.
      ran(0, 'claimed\n'),
    ]) {
      const at = workspace(() => refusal)
      expect(await at.claim()).toBe(false)
      expect(await at.credentials.owner(workspaceId)).toBeUndefined()
      expect(at.logged).toHaveLength(1)
    }
    // Its keys can't be opened: nothing is offered.
    const locked = workspace(() => claimed(true))
    const owners = workspaceOwners({
      credentials: {
        ownerKey: async () => {
          throw new Error('Unlock the keyring.')
        },
        ownerTaken: locked.credentials.ownerTaken,
      },
      run: locked.run,
      name: 'studio',
      log: (line) => void locked.logged.push(line),
    })
    expect(await owners.claim(target, workspaceId, new AbortController().signal)).toBe(false)
    expect(locked.run).not.toHaveBeenCalled()
    expect(locked.logged.join('\n')).toContain('Unlock the keyring')
  })

  it('takes no device of another workspace than the one it means', async () => {
    const at = workspace(() => claimed(true, `home_${'9'.repeat(32)}`))
    expect(await at.claim()).toBe(false)
    expect(await at.credentials.owner(workspaceId)).toBeUndefined()
    expect(await at.credentials.owner(`home_${'9'.repeat(32)}`)).toBeUndefined()
  })
})
