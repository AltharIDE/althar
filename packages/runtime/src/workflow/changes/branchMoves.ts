import { readdir } from 'node:fs/promises'
import { join, resolve } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { cleanUp } from '@althar/provider-adapters'
import { Effect, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import type { Store } from './changeRecords'
import { onItsBranch } from './itsBranch'
import { NoChangeToOpen } from '../../kit/errors/errors'
import { ALTHAR, type Committer } from '../../kit/git/commitIdentity'
import { commitOf, currentBranch, git, gitOutcome, gitOutcomeWith, gitWith, isUnder, namesOf } from '../../kit/git/git'
import { there } from '../../kit/git/standsOn'
import type { InstanceInfo } from '../../store/instance/instance'
import { change, fact } from '../../store/records/records'
import { indexTask } from '../../store/threads/searchRows'
import { carriedTo } from '../../workspace/workers/workerPush'

/*
 * A worktree's move onto the branch its next pull request goes on (ADR-034). The branch is made off to the side, in a worktree
 * of Althar's own, and the folder goes to it in one step of git's once all of it is there: one that conflicts, that git can't
 * sign or that a stop cuts short leaves the folder and its branch as they were. What is kept of it in git is only that the
 * branch is Althar's, until the record has it.
 */

const lines = (said: string) => said.split('\n').filter((line) => line !== '')

/**
 * Cherry-picks `commits` onto the folder's HEAD, written as `as` (committerIn), one by one: one whose change is there already
 * is left out. The files they conflict in, with nothing picked left half done, or null once all are on it. One git couldn't
 * commit, as where the person's signing key is locked, fails in git's words: it is on the branch or it is said, never lost.
 */
export const pickOnto = (path: string, commits: ReadonlyArray<string>, as: Committer) =>
  Effect.gen(function* () {
    for (const commit of commits) {
      const failed = yield* gitWith(as, path, 'cherry-pick', commit).pipe(
        Effect.match({ onFailure: (failed) => failed, onSuccess: () => null }),
      )
      if (failed === null) continue
      const conflicted = namesOf((yield* gitOutcome(path, 'diff', '--name-only', '--diff-filter=U', '-z')).stdout)
      if (conflicted.length === 0) {
        // Picked with nothing of it left to commit: its change is there already. Anything it still holds isn't.
        const picked = (yield* gitOutcome(path, 'rev-parse', '--verify', '-q', 'CHERRY_PICK_HEAD')).code === 0
        const empty = picked && (yield* gitOutcome(path, 'diff', '--cached', '--quiet', '--ignore-submodules=none', 'HEAD')).code === 0
        if (empty && (yield* gitOutcomeWith(as, path, 'cherry-pick', '--skip')).code === 0) continue
      }
      yield* gitOutcome(path, 'cherry-pick', '--abort')
      if (conflicted.length === 0) return yield* failed
      return conflicted
    }
    return null
  })

/** Where Althar makes a branch off to the side, in its clone's own git folder, by the worktree it is for. */
const ASIDE = 'althar-moving'

const asideIn = (path: string) => Effect.map(git(path, 'rev-parse', '--git-common-dir'), (common) => join(resolve(path, common), ASIDE))

/** Clears a worktree made off to the side, whatever a stop left of it: nothing but Althar's own picks is in one. */
const clearAside = (path: string, at: string) =>
  Effect.gen(function* () {
    if (!(yield* there(at))) return
    yield* gitOutcome(path, 'worktree', 'remove', '--force', '--force', at)
    yield* cleanUp(at, 'where a next branch was made')
  })

/** What a stop left off to the side in a clone, each by the worktree it was for. */
const asidesIn = (path: string) =>
  Effect.gen(function* () {
    const aside = yield* asideIn(path)
    return yield* Effect.promise(() => readdir(aside).catch((): string[] => []))
  })

/**
 * Makes commits on `start` off to the side of a folder: `make` is given a worktree of Althar's own there, detached. No file is
 * written out in it but those a pick changes: git takes one that isn't there as it was.
 */
export const madeAside = <A, E, R>(
  folder: { readonly folderId: string; readonly path: string },
  start: string,
  make: (at: string) => Effect.Effect<A, E, R>,
) =>
  Effect.gen(function* () {
    const { path } = folder
    const at = join(yield* asideIn(path), folder.folderId)
    yield* clearAside(path, at)
    return yield* Effect.gen(function* () {
      // Forced, as git may still have one by that name whose folder went.
      yield* git(path, 'worktree', 'add', '--force', '--force', '--detach', '--no-checkout', at, start)
      yield* git(at, 'read-tree', 'HEAD')
      return yield* make(at)
    }).pipe(Effect.ensuring(clearAside(path, at)))
  })

/** How many of the files a pull request changed the commit that landed it is looked for by: it changed at least one of them. */
const LANDED_BY = 20

/**
 * Whether a commit of the default branch, or one before it there, has all of a pull request's head in it, however it was
 * merged: the head itself, or a commit whose files that head changes nothing of.
 */
const hasLanded = (path: string, commit: string, shipped: string) =>
  Effect.gen(function* () {
    if (yield* isUnder(path, shipped, commit)) return true
    const changed = yield* gitOutcome(path, 'diff', '--name-only', '-z', `${commit}...${shipped}`)
    const files = changed.stdout.split('\0').filter((file) => file !== '')
    const named = files.slice(0, LANDED_BY).map((file) => `:(top,literal)${file}`)
    const since = yield* gitOutcome(path, 'rev-list', '--first-parent', '--reverse', `${shipped}..${commit}`, '--', ...named)
    for (const one of lines(since.stdout)) {
      const both = yield* gitOutcome(path, 'merge-tree', '--write-tree', '--no-messages', one, shipped)
      const tree = yield* gitOutcome(path, 'rev-parse', '--verify', '-q', `${one}^{tree}`)
      if (both.code === 0 && tree.code === 0 && both.stdout.split('\n')[0] === tree.stdout) return true
    }
    return false
  })

/**
 * The commit of the default branch (`tip`, as its host has it now) that a branch has merged in with what merged in it
 * (`shipped`, its last pull request's head); null where it has none, and its commits are to go on the default branch. One
 * merged since is as good as the newest: the branch's own is then all it has beside it, conflicts it settled included.
 */
export const broughtIn = (path: string, source: string, tip: string, shipped: string) =>
  Effect.gen(function* () {
    if (yield* isUnder(path, tip, source)) return tip
    const { stdout: met } = yield* gitOutcome(path, 'merge-base', tip, source)
    if (met === '' || (yield* isUnder(path, met, shipped))) return null
    return (yield* hasLanded(path, met, shipped)) ? met : null
  })

/**
 * The files a branch's merges settled by hand, beside what git would have made of them by itself: picking its commits would
 * leave that behind. Null where every merge is git's own. One git can't make again is taken as settled by hand.
 */
export const settledByHand = (path: string, range: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    const files = new Set<string>()
    let any = false
    for (const line of lines(yield* git(path, 'rev-list', '--merges', '--parents', ...range))) {
      const [merge = '', ...parents] = line.split(' ')
      const made = parents.length === 2 ? yield* gitOutcome(path, 'merge-tree', '--write-tree', '--no-messages', ...parents) : null
      const known = made !== null && made.code <= 1
      const beside = known
        ? yield* git(path, '-c', 'core.quotePath=false', 'diff', '--name-only', made.stdout.split('\n')[0] ?? '', `${merge}^{tree}`)
        : yield* git(path, '-c', 'core.quotePath=false', 'diff-tree', '-c', '-r', '--name-only', '--no-commit-id', merge)
      if (known && beside === '') continue
      any = true
      for (const file of lines(beside)) files.add(file)
    }
    return any ? [...files] : null
  })

/** Where a folder's next branch is marked as Althar's, by the folder and that branch, from just before it goes there until the record has it. */
const SWITCHING = 'refs/althar/switching/'

/** A move onto a next pull request's branch, as it is to be recorded. */
const Move = Schema.Struct({
  /** The commit the folder's branch is on, which it is read from. */
  source: Schema.String,
  /** The commit the new branch is made at. */
  made: Schema.String,
  /** The worktree's base from then on. */
  base: Schema.NullOr(Schema.String),
  /** The pull request it follows. */
  follows: Schema.NullOr(Schema.String),
  /** How many commits it is for. */
  commits: Schema.Number,
})
export type Move = typeof Move.Type

const decodeMove = Schema.decodeUnknownEffect(Schema.fromJsonString(Move))

/** A worktree under a move, as its record has it still. */
export interface Moving {
  readonly projectId: ProjectId
  readonly taskId: string
  readonly folderId: string
  readonly path: string
  readonly branch: string
}

export const makeBranchMoves = (instance: InstanceInfo) => {
  /** The branches marked as a folder's next, each with its move. */
  const marksOf = (folder: Pick<Moving, 'folderId' | 'path'>) =>
    Effect.gen(function* () {
      const under = `${SWITCHING}${folder.folderId}/`
      const listed = lines(yield* git(folder.path, 'for-each-ref', '--format=%(refname) %(contents:subject)', under))
      return yield* Effect.forEach(listed, (line) =>
        Effect.map(decodeMove(line.slice(line.indexOf(' ') + 1)), (move) => ({ fresh: line.slice(under.length, line.indexOf(' ')), move })),
      )
    })

  const mark = (moving: Moving, fresh: string, move: Move) =>
    Effect.gen(function* () {
      const parents = [...new Set([move.made, move.source])].flatMap((commit) => ['-p', commit])
      const kept = yield* gitWith(ALTHAR, moving.path, 'commit-tree', ...parents, '-m', JSON.stringify(move), `${move.made}^{tree}`)
      yield* git(moving.path, 'update-ref', `${SWITCHING}${moving.folderId}/${fresh}`, kept)
    })

  const unmark = (moving: Moving, fresh: string) =>
    Effect.asVoid(gitOutcome(moving.path, 'update-ref', '-d', `${SWITCHING}${moving.folderId}/${fresh}`))

  const tipOf = (path: string, branch: string) => commitOf(path, `refs/heads/${branch}`).pipe(Effect.orElseSucceed(() => null))

  /** Records a worktree as moved onto its next pull request's branch, with `also` in the same transaction. */
  const record = (moving: Moving, fresh: string, move: Move, also: Effect.Effect<void, unknown, Store> = Effect.void) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      // What the workspace took of a worker for the old branch is where the worker's later work goes on from on this one.
      yield* carriedTo(moving.path, moving.branch, fresh)
      yield* sql.withTransaction(
        Effect.gen(function* () {
          const revision = yield* change('folders', moving.folderId, { branch: fresh, baseCommit: move.base })
          yield* also
          yield* fact({
            projectId: moving.projectId,
            aggregateType: 'folder',
            aggregateId: moving.folderId,
            revision,
            type: 'folder.branched',
            payload: { from: moving.branch, to: fresh, base: move.base, after: move.follows, commits: move.commits },
            actorId: instance.personId,
          })
          yield* indexTask(moving.taskId)
        }),
      )
    })

  /**
   * Lets go of a branch the record isn't to have: the folder goes back to its own. Where something was committed on the new one
   * already it stays there, marked, and the record has it the next time.
   */
  const goBack = (moving: Moving, fresh: string, move: Move) =>
    Effect.gen(function* () {
      const { path, branch } = moving
      const alone = (yield* tipOf(path, fresh)) === move.made
      const on = yield* currentBranch(path)
      if (on === fresh && !alone) return
      if (on === fresh) yield* git(path, 'checkout', '-q', branch)
      // Not one a folder is on, which git keeps.
      if (alone) yield* gitOutcome(path, 'branch', '-q', '-D', fresh)
      yield* unmark(moving, fresh)
    })

  /**
   * Puts a folder on the branch made for its next pull request, in one step of git's, and records it, with `also`. Only from
   * its own branch, at the commit the new one was made from: what was committed meanwhile is on neither. Where git won't, as
   * over a file the person has there, or the record fails, the folder is where it was and the new branch goes.
   */
  const moveOnto = (moving: Moving, fresh: string, move: Move, also?: Effect.Effect<void, unknown, Store>) =>
    Effect.gen(function* () {
      const { taskId, path, branch } = moving
      const stands = Effect.gen(function* () {
        if ((yield* tipOf(path, branch)) !== move.source) return yield* new NoChangeToOpen({ taskId, why: 'working' })
      })
      yield* mark(moving, fresh, move)
      yield* onItsBranch(taskId, moving)
      yield* stands
      yield* git(path, 'checkout', '-q', '-b', fresh, move.made)
      yield* stands
      yield* record(moving, fresh, move, also)
      yield* unmark(moving, fresh)
    }).pipe(Effect.onError(() => Effect.ignore(goBack(moving, fresh, move))))

  /**
   * Takes up a move of a folder's that a stop cut short: on its new branch, all that was left of it is the record, which has it
   * now, whatever was done there since; on its own still, it never moved, and the new branch goes. On any other it waits
   * until the folder is back on one of the two.
   */
  const takeUp = (folderId: string): Effect.Effect<void, unknown, Store> =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [folder] = yield* sql<Moving & { readonly state: string }>`
            SELECT id AS folder_id, project_id, task_id, path, branch, state FROM folders WHERE id = ${folderId} AND task_id IS NOT NULL`
      if (folder === undefined || !(yield* there(folder.path))) return
      for (const { fresh, move } of yield* marksOf(folder)) {
        // Recorded already, or its folder another change's since: the mark alone is left.
        if (fresh === folder.branch || folder.state !== 'ready') {
          yield* unmark(folder, fresh)
          continue
        }
        const on = yield* currentBranch(folder.path)
        if (on !== fresh && on !== folder.branch) continue
        // Its own branch went on since, with commits the new one hasn't: the new one is a branch like any other.
        if (on === fresh && (yield* tipOf(folder.path, folder.branch)) !== move.source) {
          yield* unmark(folder, fresh)
          continue
        }
        if (on !== fresh) {
          yield* goBack(folder, fresh, move)
          continue
        }
        yield* record(folder, fresh, move)
        yield* unmark(folder, fresh)
        return
      }
    })

  const worktreesOf = (taskId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      return yield* sql<{ id: string; path: string; branch: string }>`
            SELECT id, path, branch FROM folders WHERE task_id = ${taskId} AND device_id = ${instance.deviceId} AND access = 'write'
              AND state = 'ready' AND branched_at IS NOT NULL ORDER BY created_at, rowid`
    })

  /** Takes up each move of a task's that a stop cut short, before anything of it is counted, sent or followed. */
  const takeUpIn = (taskId: string) =>
    Effect.flatMap(worktreesOf(taskId), (all) => Effect.forEach(all, ({ id }) => takeUp(id), { discard: true }))

  /** Refuses a task a folder of which is on another branch than its change's: what is there isn't the change's to count. */
  const onItsBranches = (taskId: string) =>
    Effect.flatMap(worktreesOf(taskId), (all) => Effect.forEach(all, (one) => onItsBranch(taskId, one), { discard: true }))

  /** As Althar starts, takes up a worktree's move, with what was being made of it off to the side gone. */
  const takeUpAtStart = (one: { readonly id: string; readonly clone: string }) =>
    Effect.gen(function* () {
      yield* Effect.ignore(Effect.flatMap(asideIn(one.clone), (aside) => clearAside(one.clone, join(aside, one.id))))
      yield* takeUp(one.id)
    })

  /**
   * The worktrees a move was under way in as Althar stopped, each with its task and its clone: a clone's worktrees share its
   * marks. What is left of one whose folder the record has no more, or as gone, goes at once: its mark, and what was being made
   * off to the side. The others' goes with their task's lock held, as a press may be making its next one there by now.
   */
  const stillMoving = Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const clones = yield* sql<{ path: string }>`
          SELECT DISTINCT path FROM repository_locations WHERE device_id = ${instance.deviceId} AND state = 'ready'`
    const moving = new Map<string, { id: string; taskId: string; clone: string }>()
    for (const { path } of clones) {
      if (!(yield* there(path))) continue
      const marks = lines((yield* gitOutcome(path, 'for-each-ref', '--format=%(refname)', SWITCHING)).stdout)
      const asides = yield* Effect.orElseSucceed(asidesIn(path), (): string[] => [])
      const left = [
        ...marks.map((mark) => ({
          id: mark.slice(SWITCHING.length).split('/')[0] ?? '',
          goes: gitOutcome(path, 'update-ref', '-d', mark),
        })),
        ...asides.map((id) => ({ id, goes: Effect.flatMap(asideIn(path), (aside) => clearAside(path, join(aside, id))) })),
      ]
      for (const { id, goes } of left) {
        const [folder] = yield* sql<{ taskId: string }>`
              SELECT task_id FROM folders WHERE id = ${id} AND state = 'ready' AND task_id IS NOT NULL`
        if (folder === undefined) yield* Effect.ignore(goes)
        else moving.set(id, { id, taskId: folder.taskId, clone: path })
      }
    }
    return [...moving.values()]
  })

  return { moveOnto, onItsBranches, stillMoving, takeUpAtStart, takeUpIn }
}
