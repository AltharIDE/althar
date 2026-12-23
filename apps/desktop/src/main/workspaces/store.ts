import { constants, promises as fs } from 'node:fs'
import { randomUUID } from 'node:crypto'
import { join } from 'node:path'

import { HttpsWorkspaceTarget, WorkspaceId } from '@althar/contracts'
import { httpsOrigin, isWslTarget, sshArguments } from '@althar/transport-node'
import { words } from '@althar/words'
import { Schema } from 'effect'

import type { RemoteWorkspace, SetupTarget, SshWorkspaceTarget, WslWorkspaceTarget } from '../../workspaces/workspaces'

const MAX_BYTES = 384 * 1024
const MAX_WORKSPACES = 50
const target = Schema.Struct({
  target: Schema.String,
  profile: Schema.optional(Schema.String),
  launcher: Schema.optional(Schema.String),
  configFile: Schema.optional(Schema.String),
  port: Schema.optional(Schema.Int),
})
const wsl = Schema.Struct({ distro: Schema.String, user: Schema.optional(Schema.String) })
const base = {
  id: Schema.String.check(Schema.isPattern(/^remote_[0-9a-f]{32}$/)),
  name: Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(120)),
  workspaceId: WorkspaceId,
}
// homes.json keeps the words it was written in, which a release before this one reads too: its list under `homes`,
// each workspace's id under `homeId`.
const sshOrHttps = Schema.Union([
  Schema.Struct({ ...base, ssh: target }).pipe(Schema.encodeKeys({ workspaceId: 'homeId' })),
  Schema.Struct({
    ...base,
    https: HttpsWorkspaceTarget,
  }).pipe(Schema.encodeKeys({ workspaceId: 'homeId' })),
])
const inWsl = Schema.Struct({ ...base, wsl }).pipe(Schema.encodeKeys({ workspaceId: 'homeId' }))
const workspace = Schema.Union([sshOrHttps, inWsl])
const file = Schema.Union([
  Schema.Struct({
    version: Schema.Literal(1),
    workspaces: Schema.Array(Schema.Struct({ ...base, ssh: target }).pipe(Schema.encodeKeys({ workspaceId: 'homeId' }))).check(
      Schema.isMaxLength(MAX_WORKSPACES),
    ),
  }).pipe(Schema.encodeKeys({ workspaces: 'homes' })),
  // Workspaces in a WSL distro under a key of their own, which a release before them passes over rather than refusing the
  // file: it reads the others as ever (a write of its own leaves them out).
  Schema.Struct({
    version: Schema.Literal(2),
    workspaces: Schema.Array(sshOrHttps).check(Schema.isMaxLength(MAX_WORKSPACES)),
    wsl: Schema.optional(Schema.Array(inWsl).check(Schema.isMaxLength(MAX_WORKSPACES))),
  }).pipe(Schema.encodeKeys({ workspaces: 'homes' })),
])
const unsafe = () => new Error(words.main.app.workspaceStore.unsafe)
const controls = (value: string) => Array.from(value).some((char) => char.charCodeAt(0) < 32 || char.charCodeAt(0) === 127)

export const workspaceName = (value: unknown): string => {
  if (typeof value !== 'string' || value.trim() === '' || value.trim().length > 120 || controls(value))
    throw new Error(words.main.app.workspaceStore.name)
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
    throw new Error(words.main.app.workspaceStore.target)
  }
}
/** A distro, and the user named where it isn't the default: only names wsl.exe takes as they are. */
export const wslTarget = (value: unknown): WslWorkspaceTarget => {
  try {
    if (typeof value !== 'object' || value === null || Object.keys(value).some((key) => !['distro', 'user'].includes(key))) throw unsafe()
    const parsed = Schema.decodeUnknownSync(wsl)(value)
    if (!isWslTarget(parsed)) throw unsafe()
    return parsed
  } catch {
    throw new Error(words.main.app.workspaceStore.distro)
  }
}
/** Where a workspace is checked or set up, as the window names it: a distro, or an SSH target. */
export const setupTarget = (value: unknown): SetupTarget =>
  typeof value === 'object' && value !== null && 'distro' in value ? wslTarget(value) : workspaceTarget(value)

export const savedWorkspace = (value: unknown): RemoteWorkspace => {
  if (typeof value !== 'object' || value === null || ['ssh', 'https', 'wsl'].filter((key) => key in value).length !== 1) throw unsafe()
  const parsed = Schema.decodeUnknownSync(Schema.toType(workspace))(value)
  workspaceName(parsed.name)
  if ('wsl' in parsed) wslTarget(parsed.wsl)
  else if ('ssh' in parsed) workspaceTarget(parsed.ssh)
  else if (httpsOrigin(parsed.https.origin) !== parsed.https.origin || parsed.https.workspaceId !== parsed.workspaceId) throw unsafe()
  return parsed
}

export const forgottenWorkspace = () => new Error(words.main.app.workspaceStore.forgotten)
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
      const workspaces: ReadonlyArray<RemoteWorkspace> = [...parsed.workspaces, ...('wsl' in parsed ? (parsed.wsl ?? []) : [])]
      for (const one of workspaces) {
        savedWorkspace(one)
        if (ids.has(one.id)) throw unsafe()
        ids.add(one.id)
      }
      return workspaces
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
    if (queued >= 16) return Promise.reject(new Error(words.main.app.workspaceStore.busy))
    queued++
    const next = tail
      .then(async () => {
        const updated = update(await read())
        const inDistros = updated.workspaces.filter((one) => one.wsl !== undefined)
        const contents = Buffer.from(
          JSON.stringify(
            Schema.encodeSync(file)({
              version: 2,
              workspaces: updated.workspaces.filter((one) => one.wsl === undefined) as ReadonlyArray<typeof sshOrHttps.Type>,
              ...(inDistros.length === 0 ? {} : { wsl: inDistros as ReadonlyArray<typeof inWsl.Type> }),
            }),
          ),
        )
        if (updated.workspaces.length > MAX_WORKSPACES || contents.length > MAX_BYTES) throw new Error(words.main.app.workspaceStore.full)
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
            JSON.stringify({ ssh: one.ssh, https: one.https, wsl: one.wsl }) ===
              JSON.stringify({ ssh: parsed.ssh, https: parsed.https, wsl: parsed.wsl }),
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
        if (found.ssh === undefined) throw new Error(words.main.app.workspaceStore.newCode)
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
