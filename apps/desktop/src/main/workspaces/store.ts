import { constants, promises as fs } from 'node:fs'
import { randomUUID } from 'node:crypto'
import { join } from 'node:path'

import { HttpsWorkspaceTarget, WorkspaceId } from '@althar/contracts'
import { httpsOrigin, sshArguments } from '@althar/transport-node'
import { Schema } from 'effect'

import type { RemoteWorkspace, SshWorkspaceTarget } from '../../workspaces/workspaces'

const MAX_BYTES = 384 * 1024
const MAX_WORKSPACES = 50
const target = Schema.Struct({
  target: Schema.String,
  profile: Schema.optional(Schema.String),
  launcher: Schema.optional(Schema.String),
  configFile: Schema.optional(Schema.String),
  port: Schema.optional(Schema.Int),
})
const base = {
  id: Schema.String.check(Schema.isPattern(/^remote_[0-9a-f]{32}$/)),
  name: Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(120)),
  workspaceId: WorkspaceId,
}
// homes.json keeps the words it was written in, which a release before this one reads too: its list under `homes`,
// each workspace's id under `homeId`.
const workspace = Schema.Union([
  Schema.Struct({ ...base, ssh: target }).pipe(Schema.encodeKeys({ workspaceId: 'homeId' })),
  Schema.Struct({
    ...base,
    https: HttpsWorkspaceTarget,
  }).pipe(Schema.encodeKeys({ workspaceId: 'homeId' })),
])
const file = Schema.Union([
  Schema.Struct({
    version: Schema.Literal(1),
    workspaces: Schema.Array(Schema.Struct({ ...base, ssh: target }).pipe(Schema.encodeKeys({ workspaceId: 'homeId' }))).check(
      Schema.isMaxLength(MAX_WORKSPACES),
    ),
  }).pipe(Schema.encodeKeys({ workspaces: 'homes' })),
  Schema.Struct({ version: Schema.Literal(2), workspaces: Schema.Array(workspace).check(Schema.isMaxLength(MAX_WORKSPACES)) }).pipe(
    Schema.encodeKeys({ workspaces: 'homes' }),
  ),
])
const unsafe = () => new Error('Saved workspace connections could not be read safely. Check this app profile’s permissions.')
const controls = (value: string) => Array.from(value).some((char) => char.charCodeAt(0) < 32 || char.charCodeAt(0) === 127)

export const workspaceName = (value: unknown): string => {
  if (typeof value !== 'string' || value.trim() === '' || value.trim().length > 120 || controls(value))
    throw new Error('Give the workspace a name of at most 120 characters, without control characters.')
  return value.trim()
}
export const workspaceTarget = (value: unknown): SshWorkspaceTarget => {
  try {
    if (
      typeof value !== 'object' ||
      value === null ||
      Object.keys(value).some((key) => !['target', 'profile', 'launcher', 'configFile', 'port'].includes(key))
    )
      throw unsafe()
    const parsed = Schema.decodeUnknownSync(target)(value)
    sshArguments(parsed)
    return parsed
  } catch {
    throw new Error('Use an SSH host or alias and absolute paths for optional connection settings.')
  }
}
export const savedWorkspace = (value: unknown): RemoteWorkspace => {
  if (typeof value !== 'object' || value === null || 'ssh' in value === 'https' in value) throw unsafe()
  const parsed = Schema.decodeUnknownSync(Schema.toType(workspace))(value)
  workspaceName(parsed.name)
  if ('ssh' in parsed) workspaceTarget(parsed.ssh)
  else if (httpsOrigin(parsed.https.origin) !== parsed.https.origin || parsed.https.workspaceId !== parsed.workspaceId) throw unsafe()
  return parsed
}

export const forgottenWorkspace = () => new Error('This saved workspace was forgotten. Check its host to connect again.')
const savedOf = (workspaces: ReadonlyArray<RemoteWorkspace>, id: string): RemoteWorkspace => {
  const found = workspaces.find((one) => one.id === id)
  if (found === undefined) throw forgottenWorkspace()
  return found
}

/** Serialized atomic writes; no database, tokens or private device keys belong in this file. */
export const workspaceStore = (profile: string) => {
  const path = join(profile, 'homes.json')
  let tail: Promise<unknown> = Promise.resolve()
  let queued = 0
  const directory = async () => {
    await fs.mkdir(profile, { recursive: true, mode: 0o700 })
    const stat = await fs.lstat(profile)
    if (
      !stat.isDirectory() ||
      stat.isSymbolicLink() ||
      (process.getuid !== undefined && stat.uid !== process.getuid()) ||
      (process.platform !== 'win32' && (stat.mode & 0o022) !== 0)
    )
      throw unsafe()
  }
  const read = async (): Promise<ReadonlyArray<RemoteWorkspace>> => {
    await directory()
    let handle
    try {
      handle = await fs.open(path, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK)
    } catch (error) {
      if (typeof error === 'object' && error !== null && 'code' in error && error.code === 'ENOENT') return []
      throw unsafe()
    }
    try {
      const stat = await handle.stat()
      if (
        !stat.isFile() ||
        stat.nlink !== 1 ||
        stat.size > MAX_BYTES ||
        (process.getuid !== undefined && stat.uid !== process.getuid()) ||
        (process.platform !== 'win32' && (stat.mode & 0o077) !== 0)
      )
        throw unsafe()
      const bytes = Buffer.alloc(MAX_BYTES + 1)
      const { bytesRead } = await handle.read(bytes, 0, bytes.length, 0)
      if (bytesRead > MAX_BYTES) throw unsafe()
      const parsed = Schema.decodeUnknownSync(file)(
        JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes.subarray(0, bytesRead))),
      )
      const ids = new Set<string>()
      for (const one of parsed.workspaces) {
        savedWorkspace(one)
        if (ids.has(one.id)) throw unsafe()
        ids.add(one.id)
      }
      return parsed.workspaces
    } catch {
      throw unsafe()
    } finally {
      await handle.close()
    }
  }
  /**
   * A read waits its turn behind the writes before it, and they behind it: Windows won't
   * replace a file another handle has open, so a read beside a write fails its rename.
   */
  const list = (): Promise<ReadonlyArray<RemoteWorkspace>> => {
    const next = tail.then(read)
    tail = next.catch(() => undefined)
    return next
  }
  const change = <A>(
    update: (workspaces: ReadonlyArray<RemoteWorkspace>) => { workspaces: ReadonlyArray<RemoteWorkspace>; result: A },
  ): Promise<A> => {
    if (queued >= 16) return Promise.reject(new Error('Workspace connection settings are busy. Try again.'))
    queued++
    const next = tail
      .then(async () => {
        const updated = update(await read())
        const contents = Buffer.from(JSON.stringify(Schema.encodeSync(file)({ version: 2, workspaces: updated.workspaces })))
        if (updated.workspaces.length > MAX_WORKSPACES || contents.length > MAX_BYTES)
          throw new Error('Forget an unused workspace before saving another connection.')
        const temporary = join(profile, `workspaces-${randomUUID()}.tmp`)
        try {
          const handle = await fs.open(temporary, 'wx', 0o600)
          try {
            await handle.writeFile(contents)
            await handle.sync()
          } finally {
            await handle.close()
          }
          await fs.rename(temporary, path)
        } finally {
          await fs.rm(temporary, { force: true })
        }
        return updated.result
      })
      .finally(() => {
        queued--
      })
    tail = next.catch(() => undefined)
    return next
  }
  return {
    list,
    save: (given: RemoteWorkspace) =>
      change((workspaces) => {
        const parsed = savedWorkspace(given)
        const existing = workspaces.find(
          (one) =>
            one.workspaceId === parsed.workspaceId &&
            JSON.stringify({ ssh: one.ssh, https: one.https }) === JSON.stringify({ ssh: parsed.ssh, https: parsed.https }),
        )
        if (existing !== undefined) return { workspaces, result: existing }
        const previous = workspaces.find((one) => one.id === parsed.id)
        if (previous !== undefined && previous.workspaceId !== parsed.workspaceId) throw unsafe()
        return {
          workspaces: previous === undefined ? [...workspaces, parsed] : workspaces.map((one) => (one.id === parsed.id ? parsed : one)),
          result: parsed,
        }
      }),
    forget: (id: string) => change((workspaces) => ({ workspaces: workspaces.filter((one) => one.id !== id), result: undefined })),
    rename: (id: string, name: string) =>
      change((workspaces) => {
        const label = workspaceName(name)
        const found = savedOf(workspaces, id)
        const renamed = { ...found, name: label }
        return { workspaces: workspaces.map((one) => (one.id === id ? renamed : one)), result: renamed }
      }),
    /** A workspace's relay names, as it said them: kept where they changed, for reaching it from anywhere (`connection/bridge.ts`). */
    relayed: (id: string, relays: ReadonlyArray<string>) =>
      change((workspaces) => {
        const found = workspaces.find((one) => one.id === id)
        if (found?.https === undefined || JSON.stringify(found.https.relays ?? []) === JSON.stringify(relays))
          return { workspaces, result: undefined }
        const { relays: _was, ...https } = found.https
        const changed = { ...found, https: relays.length === 0 ? https : { ...https, relays: [...relays] } }
        return { workspaces: workspaces.map((one) => (one.id === id ? changed : one)), result: undefined }
      }),
    /** A saved workspace reached another way: its identity stays, only how SSH reaches it changes. */
    change: (id: string, ssh: SshWorkspaceTarget) =>
      change((workspaces) => {
        const target = workspaceTarget(ssh)
        const found = savedOf(workspaces, id)
        if (found.ssh === undefined) throw new Error('Use a new pairing code to change a secure connection.')
        const changed = { ...found, ssh: target }
        return { workspaces: workspaces.map((one) => (one.id === id ? changed : one)), result: changed }
      }),
    /** A workspace forgotten a moment ago, back where it was, unless it is saved again already. */
    restore: (given: RemoteWorkspace, index: number) =>
      change((workspaces) => {
        const parsed = savedWorkspace(given)
        if (workspaces.some((one) => one.id === parsed.id)) return { workspaces, result: undefined }
        const at = Math.max(0, Math.min(workspaces.length, Math.trunc(index)))
        return { workspaces: [...workspaces.slice(0, at), parsed, ...workspaces.slice(at)], result: undefined }
      }),
  }
}
