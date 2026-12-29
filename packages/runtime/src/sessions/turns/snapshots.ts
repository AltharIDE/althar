import { chmod, lstat, mkdir, mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { dirname, isAbsolute, join, relative, resolve, sep } from 'node:path'

import { cleanUp } from '@althar/provider-adapters'
import { Effect, Schema } from 'effect'

import { UndoRefused } from '../../kit/errors/errors'
import { commitTree, git, gitExactly, gitWith, ignoredAmong, treeOf, untouched } from '../../kit/git/git'

/** Kept under a private ref, independent of the task's branch and staging. */
export const TurnSnapshot = Schema.Struct({ ref: Schema.String, head: Schema.String, branch: Schema.String })
export type TurnSnapshot = typeof TurnSnapshot.Type
export const FolderCheckpoint = Schema.Struct({
  id: Schema.String,
  path: Schema.String,
  before: TurnSnapshot,
  after: Schema.optional(TurnSnapshot),
})
export const TurnCheckpoints = Schema.Array(FolderCheckpoint)

export interface RestorePlan {
  readonly cwd: string
  readonly before: TurnSnapshot
  readonly recovery: TurnSnapshot
  readonly paths: ReadonlyArray<string>
  /** Whether its first file may have been written: so taken unless an undo that keeps it says not. */
  readonly begun?: boolean | undefined
}

const refused = UndoRefused.of
const names = (text: string) => text.split('\0').filter((path) => path !== '')
const batches = (paths: ReadonlyArray<string>) =>
  Array.from({ length: Math.ceil(paths.length / 100) }, (_, n) => paths.slice(n * 100, n * 100 + 100))

/**
 * Includes untracked files, but not ignored output, unless it is at one of `paths`. Capture never moves HEAD. Of a
 * submodule it holds the commit alone: what a turn left uncommitted inside one stays as it is.
 */
export const takeSnapshot = (cwd: string, ref: string, paths: ReadonlyArray<string> = []) =>
  Effect.gen(function* () {
    const head = yield* git(cwd, 'rev-parse', 'HEAD')
    const branch = yield* git(cwd, 'rev-parse', '--symbolic-full-name', 'HEAD')
    const tree = yield* treeOf(cwd, paths)
    const commit = yield* commitTree(cwd, tree, head, 'Althar chat checkpoint')
    yield* git(cwd, 'update-ref', ref, commit)
    return { ref, head, branch } satisfies TurnSnapshot
  })

export const changedPaths = (cwd: string, from: string, to: string, paths?: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    const found: string[] = []
    for (const batch of paths === undefined ? [[]] : batches(paths)) {
      found.push(
        ...names(yield* gitExactly(cwd, '--literal-pathspecs', 'diff', '--name-only', '--no-renames', '-z', from, to, '--', ...batch)),
      )
    }
    return found
  })

const entries = (cwd: string, ref: string, paths: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    const found = new Map<string, string>()
    for (const batch of batches(paths)) {
      const raw = yield* gitExactly(cwd, '--literal-pathspecs', 'ls-tree', '-r', '-z', ref, '--', ...batch)
      for (const line of names(raw)) {
        const tab = line.indexOf('\t')
        if (tab >= 0) found.set(line.slice(tab + 1), line.slice(0, 6))
      }
    }
    return found
  })

const PLAIN: ReadonlySet<string> = new Set(['100644', '100755'])

/**
 * Of `paths`, those a snapshot's own ignore rules left out of it. One may have been there as it was taken, a `.env` say, and
 * comes up as new only because a turn took its line out of a `.gitignore`: it is nobody's turn's, so no undo removes it.
 */
const leftOut = (cwd: string, at: TurnSnapshot, paths: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    if (paths.length === 0) return new Set<string>()
    const rules = new Set<string>()
    for (const path of paths)
      for (let folder = dirname(path); ; folder = dirname(folder)) {
        const rule = folder === '.' ? '.gitignore' : `${folder}/.gitignore`
        if (rules.has(rule)) break
        rules.add(rule)
        if (folder === '.' || folder === dirname(folder)) break
      }
    const held = yield* entries(cwd, at.ref, [...rules])
    const gitDir = yield* git(cwd, 'rev-parse', '--absolute-git-dir')
    // The snapshot's rules alone, in a worktree of their own: the folder's have changed since.
    return yield* Effect.acquireUseRelease(
      Effect.tryPromise({ try: () => mkdtemp(join(tmpdir(), 'althar-rules-')), catch: () => refused('unchecked') }),
      (aside) =>
        Effect.gen(function* () {
          const tree = join(aside, 'tree')
          yield* Effect.tryPromise({ try: () => mkdir(tree), catch: () => refused('unchecked') })
          const env = { GIT_DIR: gitDir, GIT_WORK_TREE: tree, GIT_INDEX_FILE: join(aside, 'index') }
          yield* gitWith(env, tree, 'read-tree', at.ref)
          const plain = [...held].filter(([, mode]) => PLAIN.has(mode)).map(([path]) => path)
          for (const batch of batches(plain)) yield* gitWith(env, tree, 'checkout-index', '--', ...batch)
          return new Set(yield* ignoredAmong(tree, paths, env))
        }),
      (aside) => cleanUp(aside, "where a turn's ignore rules were read"),
    )
  })

/**
 * Never follow a link out of the worktree, including a link in a parent folder. Each is a plain file, or nothing where
 * `expected` has nothing; without it, either.
 */
const plainPaths = (cwd: string, paths: ReadonlyArray<string>, expected?: ReadonlyMap<string, string>) =>
  Effect.tryPromise({
    try: async () => {
      for (const path of paths) {
        const inside = relative(resolve(cwd), resolve(cwd, path))
        if (isAbsolute(inside) || inside === '..' || inside.startsWith(`..${sep}`) || inside === '') throw refused('outside', [path])
        for (let folder = dirname(path); folder !== '.'; folder = dirname(folder)) {
          const stat = await lstat(resolve(cwd, folder)).catch((error: NodeJS.ErrnoException) => {
            if (error.code === 'ENOENT') return null
            throw error
          })
          if (stat !== null && !stat.isDirectory()) throw refused('folder_changed', [path])
        }
        const mode = expected?.get(path)
        const stat = await lstat(resolve(cwd, path)).catch((error: NodeJS.ErrnoException) => {
          if (error.code === 'ENOENT') return null
          throw error
        })
        if (
          (mode !== undefined && !PLAIN.has(mode)) ||
          (stat !== null && !stat.isFile()) ||
          (expected !== undefined && mode === undefined && stat !== null)
        )
          throw refused('file_changed', [path])
      }
    },
    catch: (error) => (error instanceof UndoRefused ? error : refused('unchecked')),
  })

const check = (cwd: string, expected: TurnSnapshot, paths: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    if (
      (yield* git(cwd, 'rev-parse', 'HEAD')) !== expected.head ||
      (yield* git(cwd, 'rev-parse', '--symbolic-full-name', 'HEAD')) !== expected.branch
    )
      return yield* refused('branch_changed')
    yield* plainPaths(cwd, paths, yield* entries(cwd, expected.ref, paths))
    // Whatever is ignored now: the turn, or another part of this undo, may have written the rules.
    const current = yield* treeOf(cwd, paths)
    const conflicts = yield* changedPaths(cwd, expected.ref, current, paths)
    if (conflicts.length > 0) return yield* refused('edited', conflicts)
    for (const batch of batches(paths)) {
      const staged = names(yield* gitExactly(cwd, '--literal-pathspecs', 'diff', '--cached', '--name-only', '-z', '--', ...batch))
      if (staged.length > 0) return yield* refused('staged', staged)
    }
  })

/** Preflight every folder before applying any plan. Recovery refs survive a failed restore. */
export const planRestore = (
  cwd: string,
  before: TurnSnapshot,
  after: TurnSnapshot,
  recoveryRef: string,
  affected?: ReadonlyArray<string>,
) =>
  Effect.gen(function* () {
    const changed = affected ?? (yield* changedPaths(cwd, before.ref, after.ref))
    // A name that isn't UTF-8 reads as another, which nothing is at: it would count as put back and stay as it is.
    const unread = changed.filter((path) => path.includes('\uFFFD'))
    if (unread.length > 0) return yield* refused('unchecked', unread)
    const original = yield* entries(cwd, before.ref, changed)
    const kept = yield* leftOut(
      cwd,
      before,
      changed.filter((path) => !original.has(path)),
    )
    const paths = changed.filter((path) => !kept.has(path))
    yield* check(cwd, after, paths)
    if ([...original.values()].some((mode) => !PLAIN.has(mode))) return yield* refused('link', paths)
    const recovery = yield* takeSnapshot(cwd, recoveryRef, paths)
    return { cwd, before, recovery, paths } satisfies RestorePlan
  })

/** Who may read and write each file now, by its path: git writes a file anew as anyone's to read. */
const permissions = (cwd: string, paths: Iterable<string>) =>
  Effect.promise(async () => {
    const found = new Map<string, number>()
    if (process.platform === 'win32') return found
    for (const path of paths) {
      const stat = await lstat(resolve(cwd, path)).catch(() => null)
      if (stat !== null) found.set(path, stat.mode & 0o666)
    }
    return found
  })

const putBack = (plan: RestorePlan, snapshot: TurnSnapshot) =>
  Effect.gen(function* () {
    const present = yield* entries(plan.cwd, snapshot.ref, plan.paths)
    const allowed = yield* permissions(plan.cwd, present.keys())
    // All paths have been checked before the first write. checkout-index uses a private index, including for binary files.
    for (const path of plan.paths.filter((path) => !present.has(path))) {
      yield* Effect.tryPromise({
        // A single checked plain file, never recursively: deleting this file is the requested restore itself.
        // oxlint-disable-next-line althar/one-removal
        try: () => rm(resolve(plan.cwd, path), { force: true }),
        catch: () => refused('unrestored', [path]),
      })
    }
    yield* untouched(
      plan.cwd,
      Effect.gen(function* () {
        yield* git(plan.cwd, 'read-tree', snapshot.ref)
        for (const batch of batches([...present.keys()])) yield* git(plan.cwd, 'checkout-index', '--force', '--', ...batch)
      }),
    )
    for (const [path, mode] of allowed)
      yield* Effect.tryPromise({
        // Run by whoever may read it, where git has it run.
        try: () => chmod(resolve(plan.cwd, path), present.get(path) === '100755' ? mode | ((mode & 0o444) >> 2) : mode),
        catch: () => refused('unrestored', [path]),
      })
  })

/** Puts a folder's files back, checked once more first. `begins` is told before the first is written. */
export const applyRestore = <E = never, R = never>(plan: RestorePlan, begins: Effect.Effect<void, E, R> = Effect.void) =>
  Effect.gen(function* () {
    yield* check(plan.cwd, plan.recovery, plan.paths)
    yield* begins
    yield* putBack(plan, plan.before)
  })
export const rollBackRestore = (plan: RestorePlan) =>
  Effect.gen(function* () {
    if (
      (yield* git(plan.cwd, 'rev-parse', 'HEAD')) !== plan.recovery.head ||
      (yield* git(plan.cwd, 'rev-parse', '--symbolic-full-name', 'HEAD')) !== plan.recovery.branch
    )
      return yield* refused('interrupted_branch')
    yield* plainPaths(plan.cwd, plan.paths)
    const current = yield* treeOf(plan.cwd, plan.paths)
    const fromBefore = new Set(yield* changedPaths(plan.cwd, plan.before.ref, current, plan.paths))
    const fromRecovery = yield* changedPaths(plan.cwd, plan.recovery.ref, current, plan.paths)
    const conflicts = fromRecovery.filter((path) => fromBefore.has(path))
    if (conflicts.length > 0) return yield* refused('interrupted_files', conflicts)
    yield* putBack(plan, plan.recovery)
  })
