import { chmodSync, linkSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { API_VERSION } from '@althar/contracts'
import { Effect, Schema } from 'effect'
import { afterEach, describe, expect, it } from 'vitest'
import { removeTreeSync } from '@althar/testing'

import { LocalApiEndpoint, notListeningWords, readLocalEndpoint } from '../../src/client/endpoint'

const roots: string[] = []
afterEach(() => {
  for (const root of roots.splice(0)) removeTreeSync(root)
})
const fixture = () => {
  const root = mkdtempSync(join(tmpdir(), 'althar-client-endpoint-'))
  roots.push(root)
  mkdirSync(join(root, 'api'), { mode: 0o700 })
  const endpoint = {
    protocol: 1 as const,
    workspaceId: `home_${'1'.repeat(32)}`,
    apiVersion: API_VERSION,
    address: join(root, 'api.sock'),
    secret: 'a'.repeat(64),
  }
  const file = join(root, 'api/endpoint.json')
  // As every release writes it: the workspace's id under the key it was written with, `homeId`.
  const stored = Schema.encodeSync(LocalApiEndpoint)(endpoint)
  writeFileSync(file, JSON.stringify(stored), { mode: 0o600 })
  return { root, file, endpoint, stored }
}
describe('private endpoint discovery', () => {
  it('reads an existing private descriptor and pins the expected home/version', async () => {
    const at = fixture()
    expect(await Effect.runPromise(readLocalEndpoint(at.root, at.endpoint.workspaceId))).toEqual(at.endpoint)
    expect(await Effect.runPromise(Effect.flip(readLocalEndpoint(at.root, `home_${'2'.repeat(32)}`)))).toMatchObject({
      reason: 'HomeMismatch',
    })
    writeFileSync(at.file, JSON.stringify({ ...at.stored, apiVersion: API_VERSION + 1 }))
    expect(await Effect.runPromise(Effect.flip(readLocalEndpoint(at.root)))).toMatchObject({
      reason: 'ApiVersionMismatch',
      message: 'This workspace runs a newer Althar than this one. Update this one, then connect again.',
    })
  })
  it('fails closed on missing, linked, exposed, malformed and oversized descriptors without echoing secrets', async () => {
    const at = fixture()
    for (const content of ['not JSON', '{}', 'x'.repeat(16_385), JSON.stringify({ ...at.stored, address: 'relative' })]) {
      writeFileSync(at.file, content)
      const error = await Effect.runPromise(Effect.flip(readLocalEndpoint(at.root)))
      expect(error.reason).toBe('UnsafeEndpoint')
      expect(JSON.stringify(error)).not.toContain(at.endpoint.secret)
    }
    if (process.platform !== 'win32') {
      writeFileSync(at.file, JSON.stringify(at.stored))
      chmodSync(at.file, 0o644)
      expect(await Effect.runPromise(Effect.flip(readLocalEndpoint(at.root)))).toMatchObject({ reason: 'UnsafeEndpoint' })
      chmodSync(at.file, 0o600)
      linkSync(at.file, join(at.root, 'linked'))
      expect(await Effect.runPromise(Effect.flip(readLocalEndpoint(at.root)))).toMatchObject({ reason: 'UnsafeEndpoint' })
      rmSync(at.file)
      symlinkSync(join(at.root, 'linked'), at.file)
      expect(await Effect.runPromise(Effect.flip(readLocalEndpoint(at.root)))).toMatchObject({ reason: 'UnsafeEndpoint' })
    }
    rmSync(at.file)
    expect(await Effect.runPromise(Effect.flip(readLocalEndpoint(at.root)))).toMatchObject({ reason: 'UnsafeEndpoint' })
    expect(await Effect.runPromise(Effect.flip(readLocalEndpoint('relative')))).toMatchObject({ reason: 'UnsafeEndpoint' })
  })
  it('says nothing listens, and how to let the command line in, where there is no descriptor', async () => {
    const at = fixture()
    rmSync(at.file)
    const listening = notListeningWords(process.platform)
    expect(await Effect.runPromise(Effect.flip(readLocalEndpoint(at.root)))).toMatchObject({
      reason: 'UnsafeEndpoint',
      message: listening,
      why: 'not_listening',
    })
    rmSync(join(at.root, 'api'), { recursive: true })
    expect(await Effect.runPromise(Effect.flip(readLocalEndpoint(at.root)))).toMatchObject({ message: listening })
    // One that is there but can't be trusted still says so, as does a profile that isn't there, which was mistyped.
    const unsafe = 'The private API descriptor is missing or unsafe. Check the profile and host service.'
    mkdirSync(join(at.root, 'api'), { mode: 0o700 })
    writeFileSync(at.file, 'not JSON', { mode: 0o600 })
    expect(await Effect.runPromise(Effect.flip(readLocalEndpoint(at.root)))).toMatchObject({ message: unsafe })
    expect(await Effect.runPromise(Effect.flip(readLocalEndpoint(join(at.root, 'mistyped'))))).toMatchObject({ message: unsafe })
  })
  it('names this computer’s section of Settings as the desktop does on each system', () => {
    expect(notListeningWords('linux')).toBe(
      'Althar isn’t open on this profile, or doesn’t let the command line in. Open Althar, and if it’s open, turn on Let the command line reach Althar in Settings › Work on this computer. On a server, start the workspace’s service.',
    )
    expect(notListeningWords('darwin')).toContain('Settings › Work on this Mac.')
    expect(notListeningWords('win32')).toContain('Settings › Work on this PC.')
  })
})
