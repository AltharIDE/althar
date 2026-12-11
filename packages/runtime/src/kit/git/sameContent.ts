import { Effect } from 'effect'

import { commitRecord, git, gitOutcome, recommit, signsCommits } from './git'

/*
 * Whether two histories hold the same work, told by what is in them rather than by their commits' ids. A task that
 * carries on after its pull request squash-merged has its next one built on the squash's commit, its own commits
 * cherry-picked there; a worker's copy, or a branch a lead moved by hand, may still hold the same work on the history
 * before. Those differ only in history: the same trees, the same patches. A branch rewritten, or a pull request someone
 * pushed to, differs in what it holds. Only git's own answers count: where it can't say, nothing is the same.
 */

/** How far back along a branch's first parents its commits are looked at for one that holds what another does. */
const REACH = 200

export interface SameWork {
  /** The commit on the branch that holds what the other does: its tree that one's, or its patch the other's newest. */
  readonly from: string
  /** The branch's commits after it, oldest first, merges and the default branch's left out: its own work past it. */
  readonly after: ReadonlyArray<string>
}

/**
 * Where `head` holds all of `theirs` though `theirs` isn't in its history: the newest commit along its first parents
 * whose tree is `theirs`'s; else, where `head`'s own commits (past `tips`, the default branch as known here) start with a
 * copy of each commit `theirs` has of its own, patch for patch and nothing between, the last of those copies, where they
 * make exactly the files theirs's commits make there, whitespace too. Null where `theirs` is in its history (nothing
 * parted), or `head` doesn't hold it so: something on `theirs` isn't on `head`, its copies differ from it, or something
 * of `head`'s own sits among the copies, which no plain push could carry.
 */
export const sameWorkOn = (cwd: string, theirs: string, head: string, tips: ReadonlyArray<string> = []): Effect.Effect<SameWork | null> =>
  Effect.gen(function* () {
    if ((yield* gitOutcome(cwd, 'merge-base', '--is-ancestor', theirs, head)).code === 0) return null
    // Not known here, or not a commit: nothing can be said of it.
    const tree = yield* gitOutcome(cwd, 'rev-parse', '--verify', '--quiet', `${theirs}^{tree}`)
    if (tree.code !== 0) return null
    const line = yield* gitOutcome(cwd, 'log', '--first-parent', `-n${REACH}`, '--format=%H %T', head)
    if (line.code !== 0) return null
    const not = tips.map((tip) => `^${tip}`)
    for (const row of line.stdout.split('\n')) {
      const [commit = '', of = ''] = row.split(' ')
      if (of === tree.stdout) {
        const after = yield* git(cwd, 'rev-list', '--reverse', '--no-merges', `${commit}..${head}`, ...not)
        return { from: commit, after: after.split('\n').filter((one) => one !== '') }
      }
    }
    // By patches: each of theirs's own commits copied on head, and head's own work only after the copies.
    const listed = (...args: ReadonlyArray<string>) =>
      Effect.map(gitOutcome(cwd, 'rev-list', '--no-merges', ...args, `${theirs}...${head}`, ...not), ({ code, stdout }) =>
        code === 0 ? stdout.split('\n').filter((one) => one !== '') : null,
      )
    const ofTheirs = yield* listed('--left-only', '--topo-order', '--reverse')
    const uncopied = yield* listed('--left-only', '--cherry-pick')
    const mine = yield* listed('--right-only', '--cherry-mark', '--topo-order', '--reverse')
    if (ofTheirs === null || uncopied === null || mine === null || ofTheirs.length === 0 || uncopied.length > 0) return null
    const copies = mine.findLastIndex((row) => row.startsWith('='))
    if (copies === -1 || mine.slice(0, copies).some((row) => !row.startsWith('='))) return null
    const from = mine[copies]?.slice(1) ?? ''
    // Git's patch ids leave whitespace out: a copy is the same only where theirs's commits, made again where the copies
    // start, make its files exactly, so all that differs from theirs is what the copies were made on.
    const exact = yield* madeAgainOn(cwd, `${mine[0]?.slice(1) ?? ''}^`, ofTheirs)
    if (exact === null || !(yield* sameTree(cwd, exact, from))) return null
    return { from, after: mine.slice(copies + 1).map((row) => row.slice(1)) }
  }).pipe(Effect.orElseSucceed(() => null))

/**
 * A branch that holds `theirs`'s work on another history (`sameWorkOn`) made again on `theirs`: its own commits since,
 * each going on cleanly. What a plain push of it would send, and the commits it carries; null where it doesn't hold it
 * so, or a commit of its own doesn't go on cleanly. The card counts by it, and a push moves the branch to it, so the two
 * never disagree.
 */
export const madeOnto = (
  cwd: string,
  theirs: string,
  head: string,
  tips: ReadonlyArray<string> = [],
): Effect.Effect<{ readonly made: string; readonly after: ReadonlyArray<string> } | null> =>
  Effect.gen(function* () {
    const same = yield* sameWorkOn(cwd, theirs, head, tips)
    if (same === null) return null
    const made = yield* madeAgainOn(cwd, theirs, same.after)
    return made === null ? null : { made, after: same.after }
  })

/**
 * `commits` made again on `onto`, in order, each with its own words, author, committer and times, signed where git signs
 * commits here or it was; a merge as what it brought to its first parent. Nothing in a worktree or its index moves. The
 * last commit made, or `onto` where there are none; null where one doesn't go on cleanly, so nothing is half made.
 */
export const madeAgainOn = (cwd: string, onto: string, commits: ReadonlyArray<string>): Effect.Effect<string | null> =>
  Effect.gen(function* () {
    let tip = onto
    const sign = yield* signsCommits(cwd)
    for (const commit of commits) {
      const merged = yield* gitOutcome(cwd, 'merge-tree', '--write-tree', '--merge-base', `${commit}^`, tip, commit)
      if (merged.code !== 0) return null
      const record = yield* commitRecord(cwd, commit)
      if (record.keeps) return null
      const tree = merged.stdout.split('\n')[0] ?? ''
      tip = (yield* recommit(cwd, { ...record, tree }, [tip], record.message, sign || record.signed)).trim()
    }
    return tip
  }).pipe(Effect.orElseSucceed(() => null))

/** Whether two commits hold the same files: the same tree. */
export const sameTree = (cwd: string, one: string, other: string): Effect.Effect<boolean> =>
  Effect.map(
    Effect.all([
      gitOutcome(cwd, 'rev-parse', '--verify', '--quiet', `${one}^{tree}`),
      gitOutcome(cwd, 'rev-parse', '--verify', '--quiet', `${other}^{tree}`),
    ]),
    ([a, b]) => a.code === 0 && b.code === 0 && a.stdout === b.stdout,
  )
