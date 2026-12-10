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
 * whose tree is `theirs`'s; else, where every commit `theirs` has of its own (past `tips`, the default branch as known
 * here) has its patch on `head` too, the newest commit there whose patch `theirs` has. Null where `theirs` is in its
 * history (nothing parted), or `head` doesn't hold it so: something on `theirs` isn't on `head`.
 */
export const sameWorkOn = (cwd: string, theirs: string, head: string, tips: ReadonlyArray<string> = []): Effect.Effect<SameWork | null> =>
  Effect.gen(function* () {
    if ((yield* gitOutcome(cwd, 'merge-base', '--is-ancestor', theirs, head)).code !== 0) {
      // Not known here, or not a commit: nothing can be said of it.
      const tree = yield* gitOutcome(cwd, 'rev-parse', '--verify', '--quiet', `${theirs}^{tree}`)
      if (tree.code !== 0) return null
      const line = yield* gitOutcome(cwd, 'log', '--first-parent', `-n${REACH}`, '--format=%H %T', head)
      if (line.code !== 0) return null
      const behind = (from: string) =>
        Effect.map(git(cwd, 'rev-list', '--reverse', '--no-merges', `${from}..${head}`, ...tips.map((tip) => `^${tip}`)), (listed) =>
          listed.split('\n').filter((commit) => commit !== ''),
        )
      for (const row of line.stdout.split('\n')) {
        const [commit = '', of = ''] = row.split(' ')
        if (of === tree.stdout) return { from: commit, after: yield* behind(commit) }
      }
      // By patches: theirs's own commits each on head, and head's newest of them where its own work starts.
      const marked = yield* gitOutcome(
        cwd,
        'rev-list',
        '--left-right',
        '--cherry-mark',
        '--no-merges',
        `${theirs}...${head}`,
        ...tips.map((tip) => `^${tip}`),
      )
      if (marked.code !== 0) return null
      const rows = marked.stdout.split('\n').filter((row) => row !== '')
      // Something of theirs isn't on head, or theirs has nothing of its own to tell it by.
      if (rows.some((row) => row.startsWith('<')) || !rows.some((row) => row.startsWith('='))) return null
      const same = new Set(rows.filter((row) => row.startsWith('=')).map((row) => row.slice(1)))
      for (const row of line.stdout.split('\n')) {
        const [commit = ''] = row.split(' ')
        if (same.has(commit)) return { from: commit, after: yield* behind(commit) }
      }
      return null
    }
    return null
  }).pipe(Effect.orElseSucceed(() => null))

/**
 * `commits` made again on `onto`, in order, each with its own words, author, committer and times, signed where git signs
 * commits here or it was: nothing in a worktree or its index moves. The last commit made, or `onto` where there are none;
 * null where one doesn't go on cleanly, so nothing is half made.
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
