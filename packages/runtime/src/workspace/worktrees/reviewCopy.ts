import { existsSync } from 'node:fs'
import { basename, dirname, join } from 'node:path'

import { Effect } from 'effect'

import { commitTree, git, workTreeOf } from '../../kit/git/git'

/*
 * What a review reads (docs/architecture/04, 05): a throwaway copy of the
 * lead's worktree as it stood when the round began, not the worktree itself.
 * A reviewer only reads, but whatever gets past the rules and the agent's
 * sandbox lands in the copy rather than in the lead's work; and the copy
 * doesn't move if the person talks to the lead during the review. Each round
 * commits the worktree's tree (untracked files included) as a snapshot the
 * record keeps, and the copy checks it out. Althar's own folder, `.althar/`,
 * is as the head has it: what the lead keeps there, its screenshots say, is
 * never reviewed work, so a commit of the work holds what the review read.
 */

/**
 * Where a task's reviews read: `<project>/.review/<task>/<repository>`,
 * beside the task's folder rather than in it, so a lead that starts in its
 * task's folder, as one of several repositories does, never finds them there.
 */
export const reviewCopyOf = (worktree: string) => {
  const task = dirname(worktree)
  return join(dirname(task), '.review', basename(task), basename(worktree))
}

/** The node key of the thread a review after a merge runs in (workflow/reviews/mergeReviews.ts). */
export const MERGE_REVIEW = 'merge_review'

/**
 * Where a review after a merge reads, beside the task's other review copies:
 * `<project>/.review/<task>-after-<n>/<repository>`, the merged head checked
 * out (workflow/reviews/mergeReviews.ts).
 */
export const mergeCopyOf = (worktree: string, number: number | null) => {
  const task = dirname(worktree)
  return join(dirname(task), '.review', `${basename(task)}-after-${number ?? 'merge'}`, basename(worktree))
}

/** Where a task's reviewer reads the lead's evidence, beside the copies it reads: from one of the copies. */
export const evidenceFolderOf = (copy: string) => join(dirname(copy), '.evidence')

/** Snapshots the worktree as it stands and makes the review copy hold it: the snapshot's commit and tree. */
export const snapshotForReview = (worktree: string, round: number) =>
  Effect.gen(function* () {
    const tree = yield* workTreeOf(worktree)
    const head = yield* git(worktree, 'rev-parse', 'HEAD')
    const commit = yield* commitTree(worktree, tree, head, `What review round ${round + 1} reads`)
    const copy = reviewCopyOf(worktree)
    if (!existsSync(copy)) yield* git(worktree, 'worktree', 'add', '--detach', copy, commit)
    else {
      yield* git(copy, 'checkout', '--detach', '--force', commit)
      yield* git(copy, 'clean', '-fdq')
    }
    return { copy, commit, tree }
  })
