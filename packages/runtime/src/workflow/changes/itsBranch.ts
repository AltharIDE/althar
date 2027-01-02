import { Effect } from 'effect'

import { NoChangeToOpen } from '../../kit/errors/errors'
import { git, gitOutcome } from '../../kit/git/git'
import { there } from '../../kit/git/standsOn'
import { midwayOf } from '../../workspace/worktrees/checkouts'

/*
 * Whether a change's folder is on the change's own branch. What its lead or the person switched it to is another change's, or
 * no one's to send: a colleague's branch checked out to look at it never goes up as the task's.
 */

const HEADS = 'refs/heads/'

/** The branch a folder is on, or undefined on none, as in the middle of a rebase. */
const branchOf = (path: string) =>
  Effect.gen(function* () {
    const head = yield* gitOutcome(path, 'symbolic-ref', '--quiet', 'HEAD')
    // On none git says nothing and ends with 1; anything else is git failing, which its own words say.
    if (head.code > 1) yield* git(path, 'symbolic-ref', '--quiet', 'HEAD')
    const on = head.stdout.trim()
    return on === '' ? undefined : on.startsWith(HEADS) ? on.slice(HEADS.length) : on
  })

/** A step of git's under way in a folder, in words. */
const STEPS = { am: 'applying patches', 'cherry-pick': 'a cherry-pick', merge: 'a merge', rebase: 'a rebase', revert: 'a revert' } as const

/**
 * Why a lead can't resolve a conflict on a change's branch in its folder as it is, in words, or null where it can: a folder on
 * another branch, or in the middle of something, would have it merged into that. A merge under way on the branch itself is one
 * its lead left, and goes on with.
 */
export const cantResolveIn = (folder: { readonly path: string; readonly branch: string }) =>
  Effect.gen(function* () {
    const midway = yield* midwayOf(folder.path)
    if (midway !== null && midway !== 'merge') return `Its folder is in the middle of ${STEPS[midway]}.`
    const on = yield* branchOf(folder.path)
    if (on === folder.branch) return null
    return on === undefined ? `Its folder isn’t on ${folder.branch} now.` : `Its folder is on ${on} now, not ${folder.branch}.`
  })

/** Whether a change's folder is on its branch. */
export const isOnItsBranch = (folder: { readonly path: string; readonly branch: string }) =>
  Effect.map(branchOf(folder.path), (on) => on === folder.branch)

/** Refuses a change whose folder is on another branch than its own, naming both; one that isn't there is left to what reads it next. */
export const onItsBranch = (taskId: string, folder: { readonly path: string; readonly branch: string }) =>
  Effect.gen(function* () {
    if (!(yield* there(folder.path))) return
    const on = yield* branchOf(folder.path)
    if (on === folder.branch) return
    if (on === undefined && (yield* midwayOf(folder.path)) !== null) return yield* new NoChangeToOpen({ taskId, why: 'working' })
    return yield* new NoChangeToOpen({ taskId, why: 'elsewhere', branch: folder.branch, ...(on === undefined ? {} : { on }) })
  })
