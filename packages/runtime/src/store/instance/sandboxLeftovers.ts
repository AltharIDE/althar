import { randomUUID } from 'node:crypto'
import type { BigIntStats } from 'node:fs'
import { lstat, readdir, readFile, readlink, rename, rmdir, unlink } from 'node:fs/promises'
import { join } from 'node:path'

import type { SandboxLeaves } from '@althar/provider-adapters'
import { Effect, Semaphore } from 'effect'
import { SqlClient } from 'effect/sql'

import { commonDirOf } from '../../kit/git/worktreeLinks'

/*
 * What an agent's sandbox leaves in the person's repositories (DEV-286). On
 * Linux, bubblewrap denies a write to a path that isn't there by mounting
 * over it, and a mount needs something to mount on: Claude Code's sandbox
 * makes an empty read-only file (0444) where a path it protects is missing,
 * such as `.git/config.lock` in the checkout every task worktree shares, and
 * Codex's makes empty folders for `.agents`, `.aws` and `.codex` at a
 * worktree's root. Each takes its own away when it ends cleanly, and leaves
 * them when it is killed, or ends while a command still runs: a
 * `config.lock` left in `.git` stops the person's own `git config` ("could
 * not lock config file"), and a file where a tool expects a folder stops
 * that tool.
 *
 * Neither lets Althar deny those paths another way, short of giving the
 * protection up (Claude Code's `allowGitConfig`), so Althar clears up after
 * them, taking away only what it can hold a sandbox to:
 *
 * - Before an agent's process starts, it records every place its sandbox may
 *   leave one (its entry's `sandboxLeaves`), and whether each is missing. Only
 *   a missing one may be taken away; one there already, the person's own
 *   `.codex` whatever it holds, never is.
 * - A sandbox's placeholder is a mount point while its command runs. Where
 *   Althar sees a sandbox mounted on a recorded place, as it begins to stop an
 *   agent, as it sweeps, and as it starts again after a crash, it records what
 *   is under the mount: the file system's identity of that very entry. One the
 *   person makes there, never mounted on, is never seen, and stays.
 * - Once every process that recorded a place has ended, nothing is mounted on
 *   it and every mount namespace could be read, the entry is taken away if it
 *   is still the one seen, in the shape its sandbox makes (an empty read-only
 *   file, or an empty folder). It is moved aside first, and looked at again
 *   there, so nothing that took its place in between is lost.
 *
 * Recording and sweeping take one lock, so a sweep never takes away what a
 * process launching in between relies on: a place it records as there already
 * is held by it until it ends.
 */

/** A place a sandbox may leave a placeholder, and the shape it makes there. */
export interface Place {
  readonly path: string
  readonly shape: 'file' | 'folder'
}

/**
 * Where an agent's sandbox in `folder` may leave a placeholder, as its entry
 * says (`SandboxLeaves`): at the folder's root, and in its repository's
 * shared git directory.
 */
export const placesIn = (folder: string, leaves: SandboxLeaves | undefined): ReadonlyArray<Place> => {
  if (leaves === undefined) return []
  const common = commonDirOf(folder)
  return [
    ...(leaves.files ?? []).map((name) => ({ path: join(folder, name), shape: 'file' as const })),
    ...(leaves.folders ?? []).map((name) => ({ path: join(folder, name), shape: 'folder' as const })),
    ...(common === null ? [] : (leaves.gitFiles ?? []).map((name) => ({ path: join(common, name), shape: 'file' as const }))),
  ]
}

/** A place as recorded before a process starts: whether it was missing then. */
export interface Recorded extends Place {
  readonly missing: boolean
}

const missing = (path: string) =>
  lstat(path).then(
    () => false,
    (error: NodeJS.ErrnoException) => error.code === 'ENOENT',
  )

/** Every place a sandbox in these folders may leave a placeholder, and whether each is missing now. Only on Linux, where bubblewrap makes them. */
export const placesNow = async (
  folders: ReadonlyArray<string>,
  leaves: SandboxLeaves | undefined,
  platform = process.platform,
): Promise<ReadonlyArray<Recorded>> => {
  if (platform !== 'linux') return []
  const places = [...new Map(folders.flatMap((folder) => placesIn(folder, leaves)).map((place) => [place.path, place])).values()]
  const absent = await Promise.all(places.map((place) => missing(place.path)))
  return places.map((place, index) => ({ ...place, missing: absent[index] === true }))
}

/** A mount point as mountinfo writes it, with its octal escapes (`\040` for a space) read back. */
const unescape = (field: string) => field.replace(/\\([0-7]{3})/g, (_, octal: string) => String.fromCharCode(parseInt(octal, 8)))

/** Why a process's mountinfo couldn't be read where it had simply gone: its namespace may have gone with it. */
const exited = (error: unknown) => ['ENOENT', 'ESRCH'].includes((error as NodeJS.ErrnoException).code ?? '')

/**
 * Every path something is mounted on, in every mount namespace this user's
 * processes are in: a running sandbox's mounts are seen in its own namespace
 * only, at the same paths it protects. One mountinfo read per namespace, by
 * the first of its processes that reads it. Undefined where a namespace's
 * processes are still there and none could be read: what is mounted there
 * can't be said, so nothing is taken away.
 */
export const mountPoints = async (proc = '/proc'): Promise<ReadonlySet<string> | undefined> => {
  const points = new Set<string>()
  const pids = await readdir(proc).catch(() => undefined)
  if (pids === undefined) return undefined
  const read = new Set<string>()
  const unread = new Set<string>()
  for (const pid of pids) {
    if (!/^\d+$/.test(pid)) continue
    // Another user's, whose namespace this user can't name: no sandbox of this user's.
    const space = await readlink(join(proc, pid, 'ns', 'mnt')).catch(() => undefined)
    if (space === undefined || read.has(space)) continue
    const table = await readFile(join(proc, pid, 'mountinfo'), 'utf8').then(
      (text) => text,
      (error: unknown) => (exited(error) ? null : undefined),
    )
    // Gone as it was read: another of the namespace's, read next, says it.
    if (table === null) continue
    if (table === undefined) {
      unread.add(space)
      continue
    }
    read.add(space)
    unread.delete(space)
    for (const line of table.split('\n')) {
      const point = line.split(' ')[4]
      if (point !== undefined && point !== '') points.add(unescape(point))
    }
  }
  return unread.size === 0 ? points : undefined
}

/** How Althar reads what is mounted, on Linux; undefined where it can't say. Tests give their own. */
export type Mounts = () => Promise<ReadonlySet<string> | undefined>

const systemMounts: Mounts = () => (process.platform === 'linux' ? mountPoints() : Promise.resolve(new Set<string>()))

/** The file system's identity of an entry: its device and inode, and when it was made and last changed, so a reused inode is another. */
const identityOf = (found: BigIntStats) => `${found.dev}:${found.ino}:${found.birthtimeNs}:${found.ctimeNs}`

/** The same, of an entry moved aside: a move may change when it was last changed, never what it is. */
const movedIdentityOf = (found: BigIntStats) => `${found.dev}:${found.ino}:${found.birthtimeNs}`
const unmoved = (identity: string) => identity.slice(0, identity.lastIndexOf(':'))

const looked = (path: string) => lstat(path, { bigint: true }).catch(() => undefined)

/** Whether an entry is a placeholder of this shape: an empty read-only file, or an empty folder. */
const placeholder = async (path: string, found: BigIntStats, shape: Place['shape']) =>
  shape === 'file'
    ? found.isFile() && found.size === 0n && (found.mode & 0o222n) === 0n
    : found.isDirectory() && (await readdir(path).catch(() => ['?'])).length === 0

/** What became of a recorded place: gone already, taken away, left as the person's, or left while a sandbox is mounted on it. */
export type Settled = 'gone' | 'removed' | 'theirs' | 'mounted'

/**
 * Takes a placeholder away where it is still the entry a sandbox was seen
 * mounted on (`seen`), in the shape its sandbox makes there, and nothing is
 * mounted on it now. It is moved aside first, and taken away only where what
 * was moved is still that entry; anything else is put back.
 */
export const settle = async (place: Place, seen: string | null, mounted: ReadonlySet<string>): Promise<Settled> => {
  const { path, shape } = place
  const found = await looked(path)
  if (found === undefined) return 'gone'
  if (mounted.has(path)) return 'mounted'
  if (seen === null || identityOf(found) !== seen || !(await placeholder(path, found, shape))) return 'theirs'
  const aside = `${path}.althar-${randomUUID()}`
  try {
    await rename(path, aside)
  } catch {
    return 'theirs'
  }
  const moved = await looked(aside)
  if (moved !== undefined && movedIdentityOf(moved) === unmoved(seen) && (await placeholder(aside, moved, shape))) {
    // An empty folder only: one written into in between fails, and is put back.
    // oxlint-disable-next-line althar/one-removal -- A placeholder alone goes: an empty read-only file or an empty folder.
    const taken = await (shape === 'file' ? unlink(aside) : rmdir(aside)).then(
      () => true,
      () => false,
    )
    if (taken) return 'removed'
  }
  // Not what was seen, or written into in between: put back, never over what was made at its place since.
  if (await missing(path)) await rename(aside, path).catch(() => undefined)
  return 'theirs'
}

/** One at a time: recording a launch's places, looking at mounts, and sweeping. */
const lock = Semaphore.makeUnsafe(1)

/**
 * Records, before an agent's process starts, every place its sandbox may
 * leave a placeholder, and whether each is missing now.
 */
export const recordPlaces = (processId: string, folders: ReadonlyArray<string>, leaves: SandboxLeaves | undefined) =>
  lock.withPermits(1)(
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const places = yield* Effect.promise(() => placesNow(folders, leaves))
      for (const { path, shape, missing } of places)
        yield* sql`INSERT OR IGNORE INTO sandbox_places ${sql.insert({ path, processId, shape, missing: missing ? 1 : 0 })}`
    }),
  )

interface Row {
  readonly path: string
  readonly processId: string
  readonly shape: Place['shape']
  readonly missing: number
  readonly seen: string | null
  readonly live: number
}

const rowsNow = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  return yield* sql<Row>`
    SELECT sandbox_places.path, sandbox_places.process_id, sandbox_places.shape, sandbox_places.missing, sandbox_places.seen,
      processes.state IN ('launching', 'running') AS live
    FROM sandbox_places JOIN processes ON processes.id = sandbox_places.process_id`
})

/** Records what is under each mount on a place recorded missing: what a sandbox made there, if it is taken away later. */
const see = (rows: ReadonlyArray<Row>, mounted: ReadonlySet<string>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    for (const path of new Set(rows.filter((row) => row.missing === 1 && mounted.has(row.path)).map((row) => row.path))) {
      const found = yield* Effect.promise(() => looked(path))
      if (found !== undefined) yield* sql`UPDATE sandbox_places SET seen = ${identityOf(found)} WHERE path = ${path} AND missing = 1`
    }
  })

/**
 * Looks at what sandboxes are mounted on now, at every place recorded
 * missing: as Althar begins to stop an agent, or stops what an earlier launch
 * left, while its sandbox still runs.
 */
export const lookAtPlaces = (mounts: Mounts = systemMounts) =>
  lock
    .withPermits(1)(
      Effect.gen(function* () {
        const rows = yield* rowsNow
        if (!rows.some((row) => row.missing === 1)) return
        const mounted = yield* Effect.promise(mounts)
        if (mounted !== undefined) yield* see(rows, mounted)
      }),
    )
    .pipe(Effect.catchCause((cause) => Effect.logWarning('Could not look at what sandboxes are mounted on', cause)))

/**
 * Takes away the placeholders sandboxes left, at the places recorded for
 * processes that have ended, but for those a running one also recorded. A
 * place still mounted on is looked at, and kept to try again when the next
 * process ends, or Althar starts; so is every place, where a mount namespace
 * couldn't be read. Only the records it settled are forgotten. What it took
 * away, by path.
 */
export const sweepPlaces = (mounts: Mounts = systemMounts) =>
  lock
    .withPermits(1)(
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const rows = yield* rowsNow
        const held = new Set(rows.filter((row) => row.live === 1).map((row) => row.path))
        const due = rows.filter((row) => row.live !== 1 && !held.has(row.path))
        if (due.length === 0) return []
        const mounted = yield* Effect.promise(mounts)
        if (mounted === undefined) {
          yield* Effect.logInfo("Left what sandboxes left for now: what is mounted where couldn't be read")
          return []
        }
        yield* see(due, mounted)
        const removed: Array<string> = []
        for (const path of new Set(due.map((row) => row.path))) {
          const ofPath = due.filter((row) => row.path === path)
          // Where it was missing for a process: what a sandbox was last seen mounted on there, as each look records it on all of them.
          const [last] = yield* sql<{ shape: Place['shape']; seen: string | null }>`
            SELECT shape, seen FROM sandbox_places WHERE path = ${path} AND missing = 1 ORDER BY seen IS NULL LIMIT 1`
          const settled =
            last === undefined ? 'theirs' : yield* Effect.promise(() => settle({ path, shape: last.shape }, last.seen, mounted))
          if (settled === 'mounted') continue
          if (settled === 'removed') removed.push(path)
          for (const row of ofPath) yield* sql`DELETE FROM sandbox_places WHERE path = ${path} AND process_id = ${row.processId}`
        }
        if (removed.length > 0) yield* Effect.logInfo('Took away what sandboxes left').pipe(Effect.annotateLogs({ removed }))
        return removed
      }),
    )
    .pipe(
      Effect.catchCause((cause) =>
        Effect.as(Effect.logWarning('Could not take away what sandboxes left', cause), [] as ReadonlyArray<string>),
      ),
    )
