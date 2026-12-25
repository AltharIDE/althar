import { isAbsolute, relative, sep } from 'node:path'

import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { ALTHAR_FOLDER, commitOf, commitTree, git, gitExactly, untouched, workTreeOf } from '../../kit/git/git'
import { Instance } from '../../store/instance/instance'

/*
 * What changed in a lead's folders while it wasn't working (DEV-354, docs/decisions/agents.md, "What changed while it was
 * away"). As each turn of a task's lead ends, what its folders hold is kept as a commit under a ref of its own, one for each
 * thread and folder, `refs/althar/seen/<thread>/<folder>`: what it last saw. As its next turn is made, what they hold now is
 * compared with that, and what differs is named first in the turn, as changes it didn't make. Its worktrees and a Local
 * checkout on this device are read; a worker's folder isn't yet. Althar's own folder (`.althar/`) never counts, nor what Althar
 * committed itself as itself (a merge of the base it brought in) where nothing was written over it, nor what a Take back put
 * back (`foldSeen`). What a helper wrote in the lead's worktree, which a lead didn't make either, is named with the rest.
 */

/** How many changed files a turn names before it only counts the rest. */
export const NAMED = 5

/** Who Althar commits as, itself: a commit it makes with no one else's name (kit/git/git.ts, kit/git/commitIdentity.ts). */
const ALTHAR_EMAIL = 'althar@localhost'

const seenRef = (threadId: string, folderId: string) => `refs/althar/seen/${threadId}/${folderId}`

/** A file changed in a lead's folder, by its path as the lead reads it from where it starts. */
export interface Changed {
  readonly path: string
  readonly deleted: boolean
}

/**
 * The folders a task's lead writes in on this device: its worktrees, and a Local checkout. None once its project is removed:
 * that stops its agents and writes nothing more into the person's repositories, a turn's end included.
 */
const foldersOf = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    return yield* sql<{ id: string; path: string }>`
      SELECT w.id, w.path FROM folders w JOIN threads t ON t.task_id = w.task_id JOIN projects p ON p.id = t.project_id
      WHERE t.id = ${threadId} AND t.kind = 'task' AND p.archived_at IS NULL AND w.device_id = ${instance.deviceId} AND w.access = 'write'
        AND w.state = 'ready' AND coalesce(w.kind, 'worktree') IN ('worktree', 'checkout') AND w.moving_to IS NULL
        AND w.reviewing IS NULL
      ORDER BY w.created_at, w.id`
  })

const names = (text: string) => text.split('\0').filter((path) => path !== '')
const isAlthars = (path: string) => path === ALTHAR_FOLDER || path.startsWith(`${ALTHAR_FOLDER}/`)

/** Whether a lead was given a turn before: until it was, it last saw nothing, and git needn't be asked. */
export const hadTurn = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return (yield* sql`SELECT 1 FROM turn_deliveries WHERE thread_id = ${threadId} LIMIT 1`).length > 0
  })

/** What a lead's folders hold as its turn ends, kept as what it last saw. Each folder on its own: one that fails is left as it was. */
export const markSeen = (threadId: string) =>
  Effect.gen(function* () {
    for (const folder of yield* foldersOf(threadId))
      yield* Effect.gen(function* () {
        const tree = yield* workTreeOf(folder.path)
        const head = yield* git(folder.path, 'rev-parse', 'HEAD')
        const commit = yield* commitTree(folder.path, tree, head, 'Althar: what its lead last saw')
        yield* git(folder.path, 'update-ref', seenRef(threadId, folder.id), commit)
      }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not keep what a lead last saw of its folder', cause)))
  })

/** The paths each of these commits changed, against its first parent: what a merge brought in, for a merge. */
const pathsOf = (cwd: string, commits: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    const found = new Set<string>()
    for (const commit of commits) {
      const parent = yield* commitOf(cwd, `${commit}^`).pipe(Effect.orElseSucceed(() => ''))
      if (parent === '') continue
      for (const path of names(yield* gitExactly(cwd, 'diff', '--name-only', '--no-renames', '-z', parent, commit))) found.add(path)
    }
    return found
  })

/**
 * Of what changed since `seen`, what Althar committed itself, as itself, and nothing wrote over since: a path a commit of
 * Althar's changed, that no one else's commit since changed, and that the folder holds as its HEAD does. Read along the
 * branch's own line (`--first-parent`): a merge Althar made is what it brought in, whoever wrote the commits it brought.
 */
const althars = (cwd: string, seen: string, now: string, changed: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    const from = yield* git(cwd, 'rev-parse', `${seen}^`)
    const head = yield* git(cwd, 'rev-parse', 'HEAD')
    if (from === head) return new Set<string>()
    const commits = (yield* git(cwd, 'log', '--first-parent', '--format=%H %ce', `${from}..${head}`))
      .split('\n')
      .filter((line) => line !== '')
      .map((line) => ({ commit: line.slice(0, line.indexOf(' ')), email: line.slice(line.indexOf(' ') + 1) }))
    const own = commits.filter((one) => one.email === ALTHAR_EMAIL).map((one) => one.commit)
    if (own.length === 0) return new Set<string>()
    const byAlthar = yield* pathsOf(cwd, own)
    const byOthers = yield* pathsOf(
      cwd,
      commits.filter((one) => one.email !== ALTHAR_EMAIL).map((one) => one.commit),
    )
    const written = new Set(names(yield* gitExactly(cwd, 'diff', '--name-only', '--no-renames', '-z', head, now)))
    return new Set(changed.filter((path) => byAlthar.has(path) && !byOthers.has(path) && !written.has(path)))
  })

/**
 * What changed in a lead's folders since its last turn ended, that it didn't change: each path as the lead reads it from
 * `cwd`, where it starts (a folder of several repositories names each by its own). None for a folder never seen, as before
 * its first turn ended, or that can't be read.
 */
export const changedWhileAway = (threadId: string, cwd: string) =>
  Effect.gen(function* () {
    const changed: Changed[] = []
    for (const folder of yield* foldersOf(threadId))
      yield* Effect.gen(function* () {
        const seen = yield* commitOf(folder.path, seenRef(threadId, folder.id)).pipe(Effect.orElseSucceed(() => ''))
        if (seen === '') return
        const now = yield* workTreeOf(folder.path)
        const listed = names(yield* gitExactly(folder.path, 'diff', '--name-status', '--no-renames', '-z', seen, now))
        const entries: Array<{ path: string; deleted: boolean }> = []
        for (let at = 0; at + 1 < listed.length; at += 2) {
          const path = listed[at + 1] ?? ''
          if (!isAlthars(path)) entries.push({ path, deleted: listed[at] === 'D' })
        }
        if (entries.length === 0) return
        const left = yield* althars(
          folder.path,
          seen,
          now,
          entries.map((entry) => entry.path),
        ).pipe(Effect.orElseSucceed(() => new Set<string>()))
        const within = relative(cwd, folder.path)
        const prefix =
          within === '' || within === '..' || within.startsWith(`..${sep}`) || isAbsolute(within) ? '' : `${within.split(sep).join('/')}/`
        for (const entry of entries) if (!left.has(entry.path)) changed.push({ path: `${prefix}${entry.path}`, deleted: entry.deleted })
      }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not read what changed in a lead’s folder', cause)))
    return changed
  })

/**
 * What Althar itself put back in a lead's folder, as a Take back does, counted as seen: what the lead last saw, with these
 * paths as the folder holds them now. Nothing for a folder never seen.
 */
export const foldSeen = (threadId: string, folderId: string, cwd: string, paths: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    if (paths.length === 0) return
    const ref = seenRef(threadId, folderId)
    const seen = yield* commitOf(cwd, ref).pipe(Effect.orElseSucceed(() => ''))
    if (seen === '') return
    const tree = yield* untouched(
      cwd,
      Effect.gen(function* () {
        yield* git(cwd, 'read-tree', seen)
        for (let at = 0; at < paths.length; at += 100)
          yield* git(cwd, 'update-index', '--add', '--remove', '--', ...paths.slice(at, at + 100))
        return yield* git(cwd, 'write-tree')
      }),
    )
    const commit = yield* commitTree(cwd, tree, yield* git(cwd, 'rev-parse', `${seen}^`), 'Althar: what its lead last saw')
    yield* git(cwd, 'update-ref', ref, commit)
  }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not count what Althar put back as seen', cause)))

/** The line a lead's turn opens with where files changed in its folders since its last: a few named, and the rest counted. */
export const changedLine = (changed: ReadonlyArray<Changed>): string | null => {
  if (changed.length === 0) return null
  const named = changed.slice(0, NAMED).map((one) => `\`${one.path}\`${one.deleted ? ' (deleted)' : ''}`)
  const rest = changed.length - named.length
  const list = rest === 0 ? named.join(', ') : `${named.join(', ')} and ${rest} more ${rest === 1 ? 'file' : 'files'}`
  return changed.length === 1
    ? `Changed in your folder since your last turn: ${list}. You didn't make this change. Read it again before you edit it, and keep it unless asked otherwise.`
    : `Changed in your folder since your last turn: ${list}. You didn't make these changes. Read them again before you edit them, and keep them unless asked otherwise.`
}
