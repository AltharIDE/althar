import { createCipheriv, createDecipheriv, randomBytes } from 'node:crypto'
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { removeTreeSync } from '@althar/testing'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { Schema } from 'effect'

import { connectionCredentials } from '../../../src/main/workspaces/credentials'
import { workspaceController } from '../../../src/main/workspaces/controller'
import { workspaceStore } from '../../../src/main/workspaces/store'
import type { RemoteWorkspace, WindowWorkspace } from '../../../src/workspaces/workspaces'

const roots: string[] = []
const temporary = () => {
  const root = mkdtempSync(join(tmpdir(), 'althar-pair-homes-'))
  roots.push(root)
  return root
}
afterEach(() => {
  for (const root of roots.splice(0)) removeTreeSync(root)
})
const workspaceId = `home_${'1'.repeat(32)}`
const deviceId = `dev_${'2'.repeat(32)}`
const secureHome = (): Extract<RemoteWorkspace, { https: unknown }> => ({
  id: `remote_${'3'.repeat(32)}`,
  name: 'My VPS',
  workspaceId,
  https: { workspaceId, deviceId, origin: 'https://home.test:6769', tlsKeyPin: '4'.repeat(64), tlsCertificate: 'certificate' },
})
// A per-test authenticated sealer substitutes only for the OS keyring port.
const protection = () => {
  const secret = randomBytes(32)
  return vi.fn(async (sealing: boolean, value: string) => {
    if (sealing) {
      const iv = randomBytes(12)
      const cipher = createCipheriv('aes-256-gcm', secret, iv)
      return Buffer.concat([iv, cipher.update(value), cipher.final(), cipher.getAuthTag()]).toString('base64')
    }
    const bytes = Buffer.from(value, 'base64')
    const decipher = createDecipheriv('aes-256-gcm', secret, bytes.subarray(0, 12))
    decipher.setAuthTag(bytes.subarray(-16))
    return Buffer.concat([decipher.update(bytes.subarray(12, -16)), decipher.final()]).toString('utf8')
  })
}

describe('connection credentials', () => {
  it('removes a forgotten key from disk and restores only its original sealed record through Undo', async () => {
    const profile = temporary()
    const protect = protection()
    const store = connectionCredentials(profile, protect, () => 0)
    const first = await store.pending('5'.repeat(64), 100, new Set())
    const restore = await store.forget(first.id)
    expect(readFileSync(join(profile, 'connection-keys/devices.json'), 'utf8')).not.toContain(first.id)
    await expect(connectionCredentials(profile, protect).load(first.id)).rejects.toThrow('safely')
    expect(restore).toBeDefined()
    await restore?.()
    await restore?.()
    expect(await store.load(first.id)).toEqual(first.key)
    expect(readFileSync(join(profile, 'connection-keys/devices.json'), 'utf8')).not.toContain(first.key.privateKey)
    expect(await store.forget(`remote_${'0'.repeat(32)}`)).toBeUndefined()
  })

  it('does not overwrite a newer pending key when an old connection is restored', async () => {
    const store = connectionCredentials(temporary(), protection(), () => 0)
    const first = await store.pending('5'.repeat(64), 100, new Set())
    const restore = await store.forget(first.id)
    const newer = await store.pending('5'.repeat(64), 100, new Set())
    await expect(restore?.()).rejects.toThrow('safely')
    expect(await store.load(newer.id)).toEqual(newer.key)
  })

  it('saves only sealed keys and reuses a pending key across concurrent retries and restarts', async () => {
    const profile = temporary()
    const protect = protection()
    const store = connectionCredentials(profile, protect, () => 0)
    const hash = '5'.repeat(64)
    const [first, retry] = await Promise.all([store.pending(hash, 100, new Set()), store.pending(hash, 100, new Set())])
    expect(retry).toEqual(first)
    expect(await connectionCredentials(profile, protect, () => 0).load(first.id)).toEqual(first.key)
    const bytes = readFileSync(join(profile, 'connection-keys/devices.json'), 'utf8')
    expect(bytes).not.toContain(first.key.privateKey)
    expect(bytes).not.toContain('privateKey')
  })

  it('fails before publishing a key when OS protection is unavailable', async () => {
    const profile = temporary()
    const store = connectionCredentials(profile, async () => {
      throw new Error('Unlock the keyring.')
    })
    await expect(store.pending('5'.repeat(64), 100, new Set())).rejects.toThrow('Unlock the keyring')
    expect(() => readFileSync(join(profile, 'connection-keys/devices.json'))).toThrow()
  })

  it('binds sealed data to the record and retains expired keys while a saved workspace references them', async () => {
    const profile = temporary()
    const protect = protection()
    let now = 0
    const store = connectionCredentials(profile, protect, () => now)
    const first = await store.pending('5'.repeat(64), 10, new Set())
    now = 20
    await store.pending('6'.repeat(64), 100, new Set([first.id]))
    expect(await store.load(first.id)).toEqual(first.key)
    const path = join(profile, 'connection-keys/devices.json')
    const file = Schema.decodeUnknownSync(
      Schema.Struct({
        version: Schema.Literal(1),
        keys: Schema.Array(
          Schema.Struct({
            id: Schema.String,
            pairingHash: Schema.String,
            expiresAt: Schema.Int,
            publicKey: Schema.String,
            sealed: Schema.String,
          }),
        ),
      }),
    )(JSON.parse(readFileSync(path, 'utf8')))
    const tampered = { ...file, keys: file.keys.map((key, index) => (index === 0 ? { ...key, pairingHash: '7'.repeat(64) } : key)) }
    writeFileSync(path, JSON.stringify(tampered), { mode: 0o600 })
    await expect(store.load(first.id)).rejects.toThrow('safely')
  })
})

describe('the key this window offers a workspace as its owner', () => {
  const other = `home_${'9'.repeat(32)}`
  it('is one for each workspace, made once and sealed, and signs in only once the workspace took it', async () => {
    const profile = temporary()
    const protect = protection()
    const store = connectionCredentials(profile, protect)
    const [first, again] = await Promise.all([store.ownerKey(workspaceId), store.ownerKey(workspaceId)])
    expect(again).toEqual(first)
    expect((await store.ownerKey(other)).publicKey).not.toBe(first.publicKey)
    // Offered, not taken: no way in as the owner yet.
    expect(await store.owner(workspaceId)).toBeUndefined()
    await store.ownerTaken(workspaceId, first.publicKey, deviceId)
    const owner = await connectionCredentials(profile, protect).owner(workspaceId)
    expect(owner?.deviceId).toBe(deviceId)
    expect(owner?.key.publicKey).toBe(first.publicKey)
    expect(await store.ownerKey(workspaceId)).toEqual({ ...first, deviceId })
    const bytes = readFileSync(join(profile, 'connection-keys/owners.json'), 'utf8')
    expect(bytes).not.toContain(owner?.key.privateKey)
    expect(bytes).not.toContain('privateKey')
    // A release from before owners reads its devices as ever: owners are a file of their own.
    expect(() => readFileSync(join(profile, 'connection-keys/devices.json'))).toThrow()
  })

  it('is taken only as the key it offered that workspace, and never as another’s', async () => {
    const profile = temporary()
    const protect = protection()
    const store = connectionCredentials(profile, protect)
    const first = await store.ownerKey(workspaceId)
    const second = await store.ownerKey(other)
    await expect(store.ownerTaken(workspaceId, second.publicKey, deviceId)).rejects.toThrow('safely')
    await expect(store.ownerTaken(other, first.publicKey, deviceId)).rejects.toThrow('safely')
    await expect(store.ownerTaken(workspaceId, first.publicKey, 'dev_not-one')).rejects.toThrow()
    expect(await store.owner(workspaceId)).toBeUndefined()
    // Sealed data moved to another workspace's record doesn't open there.
    await store.ownerTaken(workspaceId, first.publicKey, deviceId)
    await store.ownerTaken(other, second.publicKey, deviceId)
    const path = join(profile, 'connection-keys/owners.json')
    const file = JSON.parse(readFileSync(path, 'utf8')) as { owners: Array<{ sealed: string }> }
    writeFileSync(path, JSON.stringify({ ...file, owners: [{ ...file.owners[0], sealed: file.owners[1]?.sealed }, file.owners[1]] }), {
      mode: 0o600,
    })
    await expect(store.owner(workspaceId)).rejects.toThrow('safely')
  })

  it('makes none where OS protection is unavailable', async () => {
    const profile = temporary()
    const store = connectionCredentials(profile, async () => {
      throw new Error('Unlock the keyring.')
    })
    await expect(store.ownerKey(workspaceId)).rejects.toThrow('Unlock the keyring')
    expect(() => readFileSync(join(profile, 'connection-keys/owners.json'))).toThrow()
  })
})

/** A saved workspace as homes.json keeps it: its id, and its HTTPS target's, named `homeId`. */
const stored = ({ workspaceId, https, ...rest }: { readonly workspaceId: string; readonly https?: { readonly workspaceId: string } }) => ({
  ...rest,
  homeId: workspaceId,
  ...(https === undefined ? {} : { https: (({ workspaceId: id, ...target }) => ({ ...target, homeId: id }))(https) }),
})

describe('paired workspace routing', () => {
  it('keeps a paired workspace’s relay names as it says them, and changes nothing where they’re the same', async () => {
    const store = workspaceStore(temporary())
    const workspace = secureHome()
    await store.save(workspace)
    const names = [`h-${'1'.repeat(32)}.eu.althar-relay.net`, `h-${'1'.repeat(32)}.na.althar-relay.net`]
    await store.relayed(workspace.id, names)
    expect((await store.list())[0]?.https?.relays).toEqual(names)
    await store.relayed(workspace.id, names)
    expect((await store.list())[0]?.https?.relays).toEqual(names)
    // Its relay off: none kept, so the window doesn't try a road that's gone.
    await store.relayed(workspace.id, [])
    expect((await store.list())[0]?.https).toEqual(workspace.https)
    // A workspace reached over SSH has no relay names to keep.
    await store.relayed(`remote_${'9'.repeat(32)}`, names)
    expect(await store.list()).toHaveLength(1)
  })

  it('reads old SSH settings, versions new settings and distinguishes device connections to the same workspace', async () => {
    const profile = temporary()
    const ssh = { id: `remote_${'8'.repeat(32)}`, name: 'SSH', workspaceId, ssh: { target: 'fixture' } }
    writeFileSync(join(profile, 'homes.json'), JSON.stringify({ version: 1, homes: [stored(ssh)] }), { mode: 0o600 })
    const store = workspaceStore(profile)
    await store.save(secureHome())
    expect(await store.list()).toEqual([ssh, secureHome()])
    expect(
      Schema.decodeUnknownSync(Schema.Struct({ version: Schema.Int }))(JSON.parse(readFileSync(join(profile, 'homes.json'), 'utf8')))
        .version,
    ).toBe(2)
    await expect(
      store.save({
        ...secureHome(),
        https: { workspaceId, deviceId, origin: 'http://home.test', tlsKeyPin: '4'.repeat(64), tlsCertificate: 'certificate' },
      }),
    ).rejects.toThrow()
  })

  it('keeps preview connections selectable for re-pairing without hiding saved SSH workspaces', async () => {
    const profile = temporary()
    const ssh = { id: `remote_${'8'.repeat(32)}`, name: 'SSH', workspaceId, ssh: { target: 'fixture' } }
    const paired = secureHome()
    const { tlsCertificate: _certificate, ...target } = paired.https
    const preview = { ...paired, https: target }
    writeFileSync(join(profile, 'homes.json'), JSON.stringify({ version: 2, homes: [stored(ssh), stored(preview)] }), { mode: 0o600 })
    const store = workspaceStore(profile)
    expect(await store.list()).toEqual([ssh, preview])
    await store.forget(preview.id)
    expect(await store.list()).toEqual([ssh])
  })

  it('does not open a window after cancellation, and checks the paired device identity on reconnect', async () => {
    const store = workspaceStore(temporary())
    let finish = (_workspace: RemoteWorkspace) => {}
    let signal: AbortSignal | undefined
    const opened: WindowWorkspace[] = []
    const controller = workspaceController({
      store,
      inspect: async () => {
        throw new Error('unused')
      },
      open: (workspace) => opened.push(workspace),
      changed: () => {},
      pair: (_code, _name, given) => {
        signal = given
        return new Promise((resolve) => {
          finish = resolve
        })
      },
    })
    controller.register(1, { kind: 'local' })
    const pairing = controller.pair(1, 'opaque-code', 'My VPS')
    controller.navigating(1)
    expect(signal?.aborted).toBe(true)
    finish(secureHome())
    await pairing
    expect(opened).toEqual([])
    expect(await store.list()).toEqual([secureHome()])
    controller.register(2, { kind: 'https', workspace: secureHome() })
    const { generation } = controller.begin(2)
    const identity = { workspaceId, deviceId, actorId: `act_${'9'.repeat(32)}`, role: 'socket' }
    expect(() => controller.connected(2, generation, { ...identity, deviceId: `dev_${'0'.repeat(32)}` })).toThrow('unexpected identity')
    expect(controller.connected(2, generation, identity)).toBe(true)
  })

  it('takes the place of the window that paired a workspace, with the workspace it paired', async () => {
    const opened: Array<{ workspace: WindowWorkspace; from: number; apart: boolean }> = []
    const controller = workspaceController({
      store: workspaceStore(temporary()),
      inspect: async () => {
        throw new Error('unused')
      },
      open: (workspace, _projectId, _fresh, from, apart) => void opened.push({ workspace, from, apart }),
      changed: () => {},
      pair: async () => secureHome(),
    })
    controller.register(4, { kind: 'local' })
    await controller.pair(4, 'opaque-code', 'My VPS')
    expect(opened).toEqual([{ workspace: { kind: 'https', workspace: secureHome() }, from: 4, apart: false }])
  })
})
