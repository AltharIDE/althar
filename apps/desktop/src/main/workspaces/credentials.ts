import { randomUUID } from 'node:crypto'
import { constants, promises as fs } from 'node:fs'
import { join } from 'node:path'

import { ClientDeviceId, ClientPublicKey, PairingTokenHash, WorkspaceId } from '@althar/contracts'
import { createDeviceKey, type DeviceKey } from '@althar/transport-node'
import { words } from '@althar/words'
import { Effect, Schema } from 'effect'

const Id = Schema.String.check(Schema.isPattern(/^remote_[0-9a-f]{32}$/))
const Record = Schema.Struct({
  id: Id,
  pairingHash: PairingTokenHash,
  expiresAt: Schema.Int,
  publicKey: ClientPublicKey,
  sealed: Schema.String.check(Schema.isMaxLength(8192)),
})
const File = Schema.Struct({ version: Schema.Literal(1), keys: Schema.Array(Record).check(Schema.isMaxLength(64)) })
const Key = Schema.Struct({
  id: Id,
  pairingHash: PairingTokenHash,
  publicKey: ClientPublicKey,
  privateKey: Schema.String.check(Schema.isPattern(/^[A-Za-z0-9_-]{64}$/)),
})
/**
 * The key this window signs with as a workspace's owner, made for that workspace alone (docs/decisions/foundations.md, "A
 * paired window is the person"), and its device there once the workspace took it.
 */
const OwnerRecord = Schema.Struct({
  workspaceId: WorkspaceId,
  publicKey: ClientPublicKey,
  deviceId: Schema.optional(ClientDeviceId),
  sealed: Schema.String.check(Schema.isMaxLength(8192)),
})
const OwnerFile = Schema.Struct({ version: Schema.Literal(1), owners: Schema.Array(OwnerRecord).check(Schema.isMaxLength(64)) })
const OwnerKey = Schema.Struct({
  workspaceId: WorkspaceId,
  publicKey: ClientPublicKey,
  privateKey: Schema.String.check(Schema.isPattern(/^[A-Za-z0-9_-]{64}$/)),
})
const unavailable = () => new Error(words.main.app.credentials.unsafe)
export type ProtectCredential = (sealing: boolean, value: string) => Promise<string>

/**
 * A file of the connection-keys folder, by its name: read only where it and its folder are this user's alone and no link,
 * and written whole, by a rename, never in place. Any doubt is that the keys can't be opened safely.
 */
const keptFile = (directory: string, name: string) => {
  const path = join(directory, `${name}.json`)
  return {
    /** What it holds, or none where there's no file yet. */
    read: async (): Promise<unknown> => {
      try {
        await fs.mkdir(directory, { recursive: true, mode: 0o700 })
        const dir = await fs.lstat(directory)
        if (
          !dir.isDirectory() ||
          dir.isSymbolicLink() ||
          (process.getuid !== undefined && dir.uid !== process.getuid()) ||
          (process.platform !== 'win32' && (dir.mode & 0o077) !== 0)
        )
          throw unavailable()
        let handle
        try {
          handle = await fs.open(path, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK)
        } catch (error) {
          if (typeof error === 'object' && error !== null && 'code' in error && error.code === 'ENOENT') return undefined
          throw unavailable()
        }
        try {
          const stat = await handle.stat()
          if (
            !stat.isFile() ||
            stat.nlink !== 1 ||
            stat.size > 256 * 1024 ||
            (process.getuid !== undefined && stat.uid !== process.getuid()) ||
            (process.platform !== 'win32' && (stat.mode & 0o077) !== 0)
          )
            throw unavailable()
          const bytes = Buffer.alloc(256 * 1024 + 1)
          const { bytesRead } = await handle.read(bytes, 0, bytes.length, 0)
          if (bytesRead > 256 * 1024) throw unavailable()
          return JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes.subarray(0, bytesRead)))
        } finally {
          await handle.close()
        }
      } catch {
        throw unavailable()
      }
    },
    write: async (value: unknown) => {
      const temporary = join(directory, `${name}-${randomUUID()}.tmp`)
      try {
        const bytes = Buffer.from(JSON.stringify(value))
        if (bytes.length > 256 * 1024) throw unavailable()
        const handle = await fs.open(temporary, 'wx', 0o600)
        try {
          await handle.writeFile(bytes)
          await handle.sync()
        } finally {
          await handle.close()
        }
        await fs.rename(temporary, path)
        if (process.platform !== 'win32') {
          const dir = await fs.open(directory, 'r')
          try {
            await dir.sync()
          } finally {
            await dir.close()
          }
        }
      } catch {
        throw unavailable()
      } finally {
        await fs.rm(temporary, { force: true }).catch(() => undefined)
      }
    },
  }
}

/** OS-encrypted connection keys, separate from public workspace settings. No plaintext fallback. */
export const connectionCredentials = (profile: string, protect: ProtectCredential, now = Date.now) => {
  const directory = join(profile, 'connection-keys')
  const devices = keptFile(directory, 'devices')
  // In a file of their own, so a release from before owners still reads its devices.
  const owners = keptFile(directory, 'owners')
  let tail: Promise<unknown> = Promise.resolve()
  let queued = 0
  const read = async () => {
    try {
      const kept = await devices.read()
      if (kept === undefined) return []
      const file = Schema.decodeUnknownSync(File)(kept)
      if (
        new Set(file.keys.map((key) => key.id)).size !== file.keys.length ||
        new Set(file.keys.map((key) => key.pairingHash)).size !== file.keys.length
      )
        throw unavailable()
      return file.keys
    } catch {
      throw unavailable()
    }
  }
  const write = (keys: ReadonlyArray<typeof Record.Type>) => devices.write({ version: 1, keys })
  const readOwners = async () => {
    try {
      const kept = await owners.read()
      if (kept === undefined) return []
      const file = Schema.decodeUnknownSync(OwnerFile)(kept)
      if (new Set(file.owners.map((one) => one.workspaceId)).size !== file.owners.length) throw unavailable()
      return file.owners
    } catch {
      throw unavailable()
    }
  }
  const writeOwners = (kept: ReadonlyArray<typeof OwnerRecord.Type>) => owners.write({ version: 1, owners: kept })
  const unlock = async (record: typeof Record.Type): Promise<DeviceKey> => {
    const plain = await protect(false, record.sealed)
    try {
      const key = Schema.decodeUnknownSync(Key)(JSON.parse(plain))
      if (key.id !== record.id || key.pairingHash !== record.pairingHash || key.publicKey !== record.publicKey) throw unavailable()
      return { publicKey: key.publicKey, privateKey: key.privateKey }
    } catch {
      throw unavailable()
    }
  }
  const unlockOwner = async (record: typeof OwnerRecord.Type): Promise<DeviceKey> => {
    const plain = await protect(false, record.sealed)
    try {
      const key = Schema.decodeUnknownSync(OwnerKey)(JSON.parse(plain))
      if (key.workspaceId !== record.workspaceId || key.publicKey !== record.publicKey) throw unavailable()
      return { publicKey: key.publicKey, privateKey: key.privateKey }
    } catch {
      throw unavailable()
    }
  }
  const serialized = <A>(operation: () => Promise<A>): Promise<A> => {
    if (queued >= 16) return Promise.reject(new Error(words.main.app.credentials.busy))
    queued++
    const next = tail.then(operation).finally(() => {
      queued--
    })
    tail = next.catch(() => undefined)
    return next
  }
  return {
    pending: (pairingHash: string, expiresAt: number, used: ReadonlySet<string>) =>
      serialized(async () => {
        Schema.decodeUnknownSync(PairingTokenHash)(pairingHash)
        const records = (await read()).filter((key) => key.expiresAt > now() || used.has(key.id))
        const previous = records.find((key) => key.pairingHash === pairingHash)
        if (previous !== undefined) return { id: previous.id, key: await unlock(previous) }
        if (records.length >= 64) throw new Error(words.main.app.credentials.full)
        const id = `remote_${randomUUID().replaceAll('-', '')}`
        const key = await Effect.runPromise(createDeviceKey)
        const sealed = await protect(true, JSON.stringify({ id, pairingHash, ...key }))
        await write([...records, { id, pairingHash, expiresAt, publicKey: key.publicKey, sealed }])
        return { id, key }
      }),
    load: (id: string) =>
      serialized(async () => {
        const record = (await read()).find((key) => key.id === id)
        if (record === undefined) throw unavailable()
        return unlock(record)
      }),
    /** The undo capability retains only the OS-sealed record, and never leaves main. */
    forget: (id: string) =>
      serialized(async () => {
        const records = await read()
        const forgotten = records.find((key) => key.id === id)
        await write(records.filter((key) => key.id !== id))
        if (forgotten === undefined) return undefined
        return () =>
          serialized(async () => {
            const current = await read()
            const present = current.find((key) => key.id === id)
            if (present !== undefined) {
              if (present.sealed !== forgotten.sealed) throw unavailable()
              return
            }
            if (current.length >= 64 || current.some((key) => key.pairingHash === forgotten.pairingHash)) throw unavailable()
            await write([...current, forgotten])
          })
      }),
    /**
     * The public half of the key this window offers a workspace as its owner's, made the first time and kept as long as
     * this profile is, the workspace forgotten here or not: the workspace takes no other owner after it. With its device
     * there, once the workspace took it.
     */
    ownerKey: (workspaceId: string) =>
      serialized(async (): Promise<{ readonly publicKey: string; readonly deviceId?: string }> => {
        Schema.decodeUnknownSync(WorkspaceId)(workspaceId)
        const kept = await readOwners()
        const previous = kept.find((one) => one.workspaceId === workspaceId)
        if (previous !== undefined)
          return previous.deviceId === undefined
            ? { publicKey: previous.publicKey }
            : { publicKey: previous.publicKey, deviceId: previous.deviceId }
        if (kept.length >= 64) throw new Error(words.main.app.credentials.full)
        const key = await Effect.runPromise(createDeviceKey)
        const sealed = await protect(true, JSON.stringify({ workspaceId, ...key }))
        await writeOwners([...kept, { workspaceId, publicKey: key.publicKey, sealed }])
        return { publicKey: key.publicKey }
      }),
    /** The workspace took the key as its owner's, as this device of its own. */
    ownerTaken: (workspaceId: string, publicKey: string, deviceId: string) =>
      serialized(async () => {
        Schema.decodeUnknownSync(ClientDeviceId)(deviceId)
        const kept = await readOwners()
        const previous = kept.find((one) => one.workspaceId === workspaceId && one.publicKey === publicKey)
        if (previous === undefined) throw unavailable()
        if (previous.deviceId !== deviceId) await writeOwners(kept.map((one) => (one === previous ? { ...one, deviceId } : one)))
      }),
    /** How this window signs in as a workspace's owner, where the workspace took its key: its device there, and the key. */
    owner: (workspaceId: string) =>
      serialized(async () => {
        const previous = (await readOwners()).find((one) => one.workspaceId === workspaceId)
        if (previous?.deviceId === undefined) return undefined
        return { deviceId: previous.deviceId, key: await unlockOwner(previous) }
      }),
  }
}
