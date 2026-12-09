import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { issueCertificate, newKey } from '@althar/transport-node'
import { describe, expect, it } from 'vitest'

import { SERVER_NAME, workerAuthority } from '../../../src/api/workerWorkspace/authority'
import { workerTestDirectory } from '../../support/workerTestFiles'

/*
 * The workspace's authority for its workers (api/workerWorkspace/authority.ts), as its profile keeps it in
 * workers/authority.json: the file a release before this one wrote, which every enrolled worker's certificate is
 * signed by, reads as it was, and a new one is written so that release reads it too.
 */

/** authority.json as a release before 0.13 wrote it: the port's certificate under `home`. */
const writtenBefore = (profile: string, now: number) => {
  const authority = newKey()
  const certificate = issueCertificate({
    name: 'Althar home workers',
    publicKey: authority.publicKey,
    use: { kind: 'authority' },
    selfKey: authority.key,
    now,
  })
  const serving = newKey()
  const home = {
    certificate: issueCertificate({
      name: 'Althar home',
      publicKey: serving.publicKey,
      use: { kind: 'server', hosts: [SERVER_NAME] },
      issuer: { certificate, key: authority.key },
      now,
    }),
    key: serving.key,
  }
  mkdirSync(join(profile, 'workers'), { recursive: true, mode: 0o700 })
  writeFileSync(
    join(profile, 'workers', 'authority.json'),
    JSON.stringify({ version: 1, authority: { certificate, key: authority.key }, home }),
    {
      mode: 0o600,
    },
  )
  return { certificate, home }
}

describe('the workspace’s authority for its workers', () => {
  it('reads the one a release before kept, so the workers it signed still connect', async () => {
    const profile = join(workerTestDirectory(), 'profile')
    const before = writtenBefore(profile, Date.now())
    const read = await workerAuthority(profile, Date.now())
    expect(read.certificate).toBe(before.certificate)
    expect(read.workspace).toEqual(before.home)
  })

  it('keeps a new one as a release before reads it: the port’s certificate under home', async () => {
    const profile = join(workerTestDirectory(), 'profile')
    const made = await workerAuthority(profile, Date.now())
    const kept = JSON.parse(readFileSync(join(profile, 'workers', 'authority.json'), 'utf8')) as Record<string, unknown>
    expect(Object.keys(kept).toSorted()).toEqual(['authority', 'home', 'version'])
    expect(kept.home).toEqual(made.workspace)
    // Read again, it is the same authority.
    expect((await workerAuthority(profile, Date.now())).fingerprint).toBe(made.fingerprint)
  })
})
