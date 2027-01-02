import { existsSync, readFileSync } from 'node:fs'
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
  /** A step of git's the person is in the middle of, which counts as changes not committed. */
  readonly midway: Midway | null
}

/** A step of git's under way in a checkout: a merge, a rebase, a cherry-pick, a revert, or patches being applied (`git am`). */
export type Midway = 'merge' | 'rebase' | 'cherry-pick' | 'revert' | 'am'

/** git's own files for a step under way, by what it is, as `git status` reads them. */
const MIDWAY: ReadonlyArray<readonly [string, Midway]> = [
  ['rebase-merge', 'rebase'],
  ['rebase-apply/applying', 'am'],
  ['rebase-apply', 'rebase'],
  ['MERGE_HEAD', 'merge'],
  ['CHERRY_PICK_HEAD', 'cherry-pick'],
  ['REVERT_HEAD', 'revert'],
]

/**
 * The step under way in a git directory. A cherry-pick or revert of several commits keeps its sequencer between them, with the
 * current one committed by hand: still under way, by what its next is.
 */
const midwayIn = (gitDir: string): Midway | null => {
  const found = MIDWAY.find(([file]) => existsSync(join(gitDir, file)))
  if (found !== undefined) return found[1]
  if (!existsSync(join(gitDir, 'sequencer'))) return null
  try {
    return readFileSync(join(gitDir, 'sequencer', 'todo'), 'utf8')
      .trimStart()
      .startsWith('revert')
      ? 'revert'
      : 'cherry-pick'
  } catch {
    return 'cherry-pick'
  }
}

/** The step of git's under way in a checkout, if there is one. */
export const midwayOf = (path: string): Effect.Effect<Midway | null, GitFailed> =>
  Effect.map(git(path, 'rev-parse', '--absolute-git-dir'), midwayIn)

/** Reads a checkout without changing anything. */
export const readCheckout = (path: string): Effect.Effect<Checkout, GitFailed> =>
  Effect.gen(function* () {
    const head = yield* git(path, 'rev-parse', '--verify', 'HEAD')
    const branch = (yield* currentBranch(path)) ?? null
    const uncommitted = yield* changedFiles(path)
    const untracked = yield* untrackedFiles(path)
    const midway = yield* midwayOf(path)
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

/**
 * What git says as it refuses a switch over files it doesn't track: one the other branch has, or a folder of them where it has
 * a file. It lists them after, a tab before each.
 */
const OVERWRITES = /untracked working tree files would be (?:overwritten|removed)/i
const LOSES = /would lose untracked files in them/i

/** The untracked files git refused a switch for, as it listed them, a folder of them with its slash; none for any other failure. */
export const overwrittenBy = (failure: GitFailed): ReadonlyArray<string> => {
  const files: Array<string> = []
  // Each list under what git said of it: files, or folders.
  let under: 'files' | 'folders' | null = null
  for (const line of failure.stderr.split('\n'))
    if (OVERWRITES.test(line)) under = 'files'
    else if (LOSES.test(line)) under = 'folders'
    else if (!line.startsWith('\t')) under = null
    else if (under !== null) files.push(under === 'folders' && !line.endsWith('/') ? `${line.slice(1)}/` : line.slice(1))
  return files
}

/** How `read-tree`'s dry run says the same, one at a time. */
const WOULD_OVERWRITE = /Untracked working tree file '(.+)' would be (?:overwritten|removed)/
const WOULD_LOSE = /Updating '(.+)' would lose untracked files in it/

/**
 * Whether git would refuse to switch a clean checkout to `commit` over files it doesn't track, asked of git without changing
 * anything: the first it names, a folder with its slash; none where it wouldn't, or where the dry run itself couldn't say.
 */
export const switchRefused = (path: string, commit: string) =>
  Effect.gen(function* () {
    const tried = yield* Effect.result(git(path, 'read-tree', '-n', '-m', '-u', 'HEAD', commit))
    if (tried._tag === 'Success') return []
    const file = WOULD_OVERWRITE.exec(tried.failure.stderr)?.[1]
    const folder = WOULD_LOSE.exec(tried.failure.stderr)?.[1]
    return file !== undefined ? [file] : folder !== undefined ? [`${folder}/`] : []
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
 * Switches the person's checkout, refused over a file git ignores as over any other it doesn't track, where git would
 * otherwise write over it without a word: an `.env` of theirs is as much theirs, and nothing else has it.
 */
export const switched = (path: string, ...to: ReadonlyArray<string>) => git(path, 'switch', '--quiet', '--no-overwrite-ignore', ...to)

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
    yield* switched(path, '--no-track', '--create', branch, commit).pipe(Effect.mapError(plainly))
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
    const tried = yield* Effect.result(toBranch ? switched(path, returnsTo) : switched(path, '--detach', returnsTo))
    if (tried._tag === 'Success') return { kind: 'back' }
    const files = overwrittenBy(tried.failure)
    if (files.length > 0) return { kind: 'overwrites', files }
    return yield* tried.failure
  })
