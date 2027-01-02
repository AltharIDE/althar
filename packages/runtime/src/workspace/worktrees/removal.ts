import { readdirSync } from 'node:fs'
import { readdir, rename } from 'node:fs/promises'
import { basename, dirname, join } from 'node:path'

import { cleanUp, removeFully } from '@althar/provider-adapters'
import { Effect, Schedule } from 'effect'

import { FolderStayed, type GitFailed } from '../../kit/errors/errors'
import { there } from '../../kit/files/there'
import { git } from '../../kit/git/git'
import { isLocked, isWorktreeOf } from '../../kit/git/worktreeLinks'

/** What is left of a folder that should have gone, for the log to say. */
const leftOf = (path: string) => {
  try {
    const names = readdirSync(path)
    return names.length === 0 ? 'it is there still, empty' : `it still has ${names.slice(0, 5).join(', ')}`
  } catch (error) {
    return `it is there still, and can't be read: ${String(error)}`
  }
}

/**
 * Fails unless nothing of a folder is left, looked at again over a second and a half: Windows keeps one removed while
 * something has it open there until that lets go, as a scanner does in a moment.
 */
const gone = (path: string) =>
  Effect.suspend(() => (there(path) ? Effect.fail(new FolderStayed({ path, reason: leftOf(path) })) : Effect.void)).pipe(
    Effect.retry({ times: 15, schedule: Schedule.spaced('100 millis') }),
  )

/**
 * Deletes a folder, whatever is in it, where it is. Fails unless nothing of it is left.
 * Tried again over a second or so where Windows says it is busy (`removeFully`): a process that just ended, or a
 * scanner reading what was just written, still holds it a moment.
 */
export const erase = (path: string) =>
  removeFully(path).pipe(
    Effect.mapError(({ reason }) => new FolderStayed({ path, reason })),
    Effect.andThen(gone(path)),
  )

/**
 * Where a folder is moved to be deleted: beside it, so the move is one step on one disk, and hidden. Nothing of a folder is
 * deleted at its place, so one whose removal stops half way is finished the next time, after a restart too: at its place is
 * either all of it, its repository's worktree still, as where Windows won't move it while a file in it is open, or nothing of
 * it; and what is at this name is what a removal chose to delete, whatever is left of it. `git worktree remove` would delete
 * what it can where the folder is and forget the worktree all the same: what it left could be anyone's.
 */
export const asideOf = (path: string) => join(dirname(path), `.${basename(path)}.althar-removed`)

/** Whether a name in a folder is one a removal moved a folder aside to. */
export const isAside = (name: string) => /^\..+\.althar-removed$/.test(name)

/** Moves a folder aside, whole, or leaves it whole where it is: tried again over a second and a half. One that isn't there is no failure. */
const setAside = (path: string) =>
  Effect.tryPromise({
    try: async () => {
      try {
        await rename(path, asideOf(path))
      } catch (error) {
        if (there(path)) throw error
      }
    },
    catch: (error) => new FolderStayed({ path, reason: `it couldn't be moved aside: ${String(error)}` }),
  }).pipe(Effect.retry({ times: 15, schedule: Schedule.spaced('100 millis') }))

/** Moves a folder from its place, whole; where it is a worktree of `repository`, git forgets it then, locked or not. */
const letAside = (path: string, repository: string | null) =>
  Effect.gen(function* () {
    // What an earlier removal left at that name goes first, else the folder can't be moved there.
    yield* erase(asideOf(path))
    yield* setAside(path)
    // Git removes no folder by this: there is none, and one that came there since isn't this worktree.
    if (repository !== null) yield* Effect.ignore(git(repository, 'worktree', 'remove', '--force', '--force', path))
  })

/**
 * Removes a folder: aside, then deleted there. Where it is a worktree of `repository`, git forgets it. Fails unless nothing
 * of it is left.
 */
export const take = (path: string, repository: string | null) =>
  Effect.gen(function* () {
    yield* letAside(path, repository)
    yield* erase(asideOf(path))
    yield* gone(path)
  })

/**
 * Removes a registered worktree, what isn't committed in it with it: its caller has seen to what is worth keeping. It is
 * gone from its place, and its branch free, or it is all there still. What couldn't be deleted of it stays aside, and goes
 * with the next cleanup (`finishAsides`). One that is locked, or isn't the repository's worktree as Althar reads it, is
 * git's to refuse, or to remove.
 */
export const removeWorktree = (repository: string, path: string): Effect.Effect<void, FolderStayed | GitFailed> =>
  Effect.suspend((): Effect.Effect<void, FolderStayed | GitFailed> =>
    isWorktreeOf(path, repository) && !isLocked(path)
      ? Effect.andThen(
          letAside(path, repository),
          erase(asideOf(path)).pipe(
            Effect.catch(({ reason }) => Effect.logWarning(`Not all of ${path} could be deleted yet, moved aside: ${reason ?? ''}`)),
          ),
        )
      : git(repository, 'worktree', 'remove', path).pipe(
          Effect.catch((first) =>
            /cannot remove a locked working tree/i.test(first.stderr)
              ? Effect.fail(first)
              : git(repository, 'worktree', 'remove', '--force', path),
          ),
          Effect.asVoid,
        ),
  )

/**
 * Deletes what removals that stopped half way left aside where task folders go: beside each task's worktrees
 * (`<root>/<project>/<task>`) and its reviews' copies (`<root>/<project>/.review/<task>`). Nothing else is touched.
 */
export const finishAsides = (root: string) =>
  Effect.gen(function* () {
    const names = (folder: string) =>
      Effect.promise(() => readdir(folder, { withFileTypes: true }).catch(() => [])).pipe(
        Effect.map((entries) => entries.filter((entry) => entry.isDirectory()).map((entry) => entry.name)),
      )
    for (const project of yield* names(root)) {
      const tasks = (yield* names(join(root, project))).map((task) => join(root, project, task))
      const reviews = (yield* names(join(root, project, '.review'))).map((task) => join(root, project, '.review', task))
      for (const task of [...tasks, ...reviews])
        for (const name of yield* names(task))
          if (isAside(name)) yield* cleanUp(join(task, name), 'what a removal that stopped half way left')
    }
  })
