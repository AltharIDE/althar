import { existsSync } from 'node:fs'
import { join } from 'node:path'

import { Effect } from 'effect'

import { GitFailed } from '../../kit/errors/errors'
import { branchExists, changedFiles, commitOf, currentBranch, git, untrackedFiles } from '../../kit/git/git'

/*
 * A Local task works in its repository's own checkout, where the person works
 * (ADR-091). Althar reads it before it takes it, and never switches it while
 * it has changes not committed: no stash, reset or clean, ever. What it does
 * to it is two switches: to the task's branch, made at the start it planned,
 * as the task takes it, and back to the branch it was on, as the task is
 * settled, where it is clean and still on the task's branch.
 *
 * Only files git tracks count as changes (DEV-322). Files it doesn't track,
 * a design export or a build's output, hold nothing back: git carries them
 * across a switch as they are, and refuses one that would overwrite one,
 * which is said plainly, with the files.
 */

/** A checkout as a task finds it: the branch it is on (null, detached), its head, its files not committed, and git's own work under way. */
export interface Checkout {
  readonly branch: string | null
  readonly head: string
  /** Files git tracks, changed, staged or deleted and not committed: the person's work, which nothing switches under. */
  readonly uncommitted: ReadonlyArray<string>
  /** Files git doesn't track, ignored files aside: left as they are, and holding nothing back. */
  readonly untracked: ReadonlyArray<string>
  /** A merge, rebase, cherry-pick or revert the person is in the middle of, which counts as changes not committed. */
  readonly midway: 'merge' | 'rebase' | 'cherry-pick' | 'revert' | null
}

/** git's own files for a step under way, by what it is. */
const MIDWAY = [
  ['rebase-merge', 'rebase'],
  ['rebase-apply', 'rebase'],
  ['MERGE_HEAD', 'merge'],
  ['CHERRY_PICK_HEAD', 'cherry-pick'],
  ['REVERT_HEAD', 'revert'],
] as const

/** Reads a checkout without changing anything. */
export const readCheckout = (path: string): Effect.Effect<Checkout, GitFailed> =>
  Effect.gen(function* () {
    const head = yield* git(path, 'rev-parse', '--verify', 'HEAD')
    const branch = (yield* currentBranch(path)) ?? null
    const uncommitted = yield* changedFiles(path)
    const untracked = yield* untrackedFiles(path)
    const gitDir = yield* git(path, 'rev-parse', '--absolute-git-dir')
    const midway = MIDWAY.find(([file]) => existsSync(join(gitDir, file)))?.[1] ?? null
    return { branch, head, uncommitted, untracked, midway }
  })

/** Whether a checkout may be switched: nothing git tracks not committed, and no step of git's under way. Untracked files don't count. */
export const isClean = (checkout: Checkout) => checkout.uncommitted.length === 0 && checkout.midway === null

/** The most folders a checkout's untracked files are said to be mostly in. */
const MOSTLY_IN = 3

/**
 * A checkout's untracked files as a line's facts: how many, and the fewest top-level folders, at most three, that hold more
 * than half of them, the most first; none where no three do, as where most are at the top.
 */
export const untrackedOf = (files: ReadonlyArray<string>): { readonly count: number; readonly folders: ReadonlyArray<string> } => {
  const counts = new Map<string, number>()
  for (const file of files) {
    const cut = file.indexOf('/')
    if (cut > 0) counts.set(file.slice(0, cut), (counts.get(file.slice(0, cut)) ?? 0) + 1)
  }
  const folders: Array<string> = []
  let held = 0
  for (const [folder, count] of [...counts].toSorted((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))) {
    if (held * 2 > files.length || folders.length === MOSTLY_IN) break
    folders.push(folder)
    held += count
  }
  return { count: files.length, folders: held * 2 > files.length ? folders : [] }
}

/** Why a checkout can't be taken as it is, for the person to answer: changes not committed, or a branch of the person's own. */
export type Holdup =
  | { readonly kind: 'changes'; readonly files: ReadonlyArray<string> }
  | { readonly kind: 'branch'; readonly branch: string }

/**
 * What stands between a task and the checkout: its changes not committed (and a step of git's under way, which counts as them),
 * else a branch other than the one tasks start from, which is the person's to give up; nothing, clean on it or detached at it.
 * A task working toward a branch other than the default (ADR-093) starts from it, and the default branch, or any of `also`,
 * isn't the person's own either.
 */
export const holdupOf = (checkout: Checkout, base: string, baseCommit: string, also: ReadonlyArray<string> = []): Holdup | null => {
  if (!isClean(checkout)) return { kind: 'changes', files: checkout.uncommitted }
  if (checkout.branch === base || (checkout.branch !== null && also.includes(checkout.branch))) return null
  if (checkout.branch === null) return checkout.head === baseCommit ? null : { kind: 'branch', branch: checkout.head.slice(0, 7) }
  return { kind: 'branch', branch: checkout.branch }
}

/** A free name for a branch: the planned one, else `-2`, `-3`… */
const freeBranch = (path: string, planned: string) =>
  Effect.gen(function* () {
    let branch = planned
    for (let n = 2; yield* branchExists(path, branch); n += 1) branch = `${planned}-${n}`
    return branch
  })

/** Files in a sentence: the first three, and how many more. */
export const listed = (files: ReadonlyArray<string>) => {
  const shown = files.slice(0, 3)
  const more = files.length - shown.length
  if (more > 0) return `${shown.join(', ')} and ${more} more`
  return shown.length <= 1 ? (shown[0] ?? 'Files') : `${shown.slice(0, -1).join(', ')} and ${shown.at(-1)}`
}

/** What git says as it refuses a switch that would overwrite files it doesn't track; it lists them after, a tab before each. */
const OVERWRITES = /untracked working tree files would be (?:overwritten|removed)/i

/** The untracked files git refused a switch for, as it listed them; none for any other failure. */
const overwrittenBy = (failure: GitFailed): ReadonlyArray<string> =>
  OVERWRITES.test(failure.stderr)
    ? failure.stderr
        .split('\n')
        .filter((line) => line.startsWith('\t'))
        .map((line) => line.trim())
    : []

/**
 * The files a checkout has untracked that `ref` has, which git would refuse to switch to it over: read first where a switch
 * can't wait to be refused, as a move to Local that lets go of its worktree before it switches.
 */
export const wouldOverwrite = (path: string, checkout: Checkout, ref: string) =>
  Effect.gen(function* () {
    if (checkout.untracked.length === 0) return []
    const there = new Set((yield* git(path, '-c', 'core.quotePath=false', 'ls-tree', '-r', '--name-only', ref)).split('\n'))
    return checkout.untracked.filter((file) => there.has(file))
  })

/** A switch git refused over files it doesn't track, said plainly: which, and what the person does. Any other failure as it was. */
const plainly = (failure: GitFailed) => {
  const files = overwrittenBy(failure)
  if (files.length === 0) return failure
  return new GitFailed({
    args: failure.args,
    cwd: failure.cwd,
    ...(failure.code === undefined ? {} : { code: failure.code }),
    stderr: `error: it would overwrite ${listed(files)}, which git doesn’t track. Move or remove ${files.length === 1 ? 'it' : 'them'}, then try again.`,
  })
}

/**
 * Takes a clean checkout for a task: makes its branch at `start` and checks it out, with no upstream of its own, as a worktree's
 * is. Read again first, so changes made since it was read stop it. Returns the branch made and what the checkout was on, a
 * branch or, detached, a commit, which it goes back to. Where `start` has a file the checkout has untracked, git refuses the
 * switch, said plainly, and nothing changes.
 */
export const takeCheckout = (path: string, planned: string, start: string) =>
  Effect.gen(function* () {
    const before = yield* readCheckout(path)
    if (!isClean(before)) return yield* new GitFailed({ args: ['switch'], cwd: path, stderr: 'The checkout has changes not committed.' })
    const commit = yield* commitOf(path, start)
    const branch = yield* freeBranch(path, planned)
    yield* git(path, 'switch', '--quiet', '--no-track', '--create', branch, commit).pipe(Effect.mapError(plainly))
    return { branch, returnsTo: before.branch ?? before.head }
  })

/**
 * What giving a checkout back did: it is on the branch it was on again (`back`); the person had moved it themselves, so it is
 * left where they put it (`moved`); it has changes not committed and stays on the task's branch until they are (`changes`); or
 * git won't switch over files it doesn't track, which the branch it goes back to has, and it stays until they go (`overwrites`).
 */
export type GiveBack =
  | { readonly kind: 'back' | 'moved' }
  | { readonly kind: 'changes' | 'overwrites'; readonly files: ReadonlyArray<string> }

/** Puts a checkout back on what it was on before a task took it, where it is clean and still on the task's branch. */
export const giveBack = (path: string, taskBranch: string, returnsTo: string): Effect.Effect<GiveBack, GitFailed> =>
  Effect.gen(function* () {
    const now = yield* readCheckout(path)
    if (now.branch !== taskBranch) return { kind: 'moved' }
    if (!isClean(now)) return { kind: 'changes', files: now.uncommitted }
    const toBranch = yield* branchExists(path, returnsTo)
    const switched = yield* Effect.result(
      toBranch ? git(path, 'switch', '--quiet', returnsTo) : git(path, 'switch', '--quiet', '--detach', returnsTo),
    )
    if (switched._tag === 'Success') return { kind: 'back' }
    const files = overwrittenBy(switched.failure)
    if (files.length > 0) return { kind: 'overwrites', files }
    return yield* switched.failure
  })
