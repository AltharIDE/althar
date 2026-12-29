import type { ProjectId } from '@althar/domain'
import { Effect, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import type { Store } from './changeRecords'
import { ALTHAR, type Committer } from '../../kit/git/commitIdentity'
import { branchExists, commitOf, currentBranch, git, gitOutcome, gitOutcomeWith, gitWith, isUnder } from '../../kit/git/git'
import { there } from '../../kit/git/standsOn'
import type { InstanceInfo } from '../../store/instance/instance'
import { change, fact } from '../../store/records/records'
import { indexTask } from '../../store/threads/searchRows'
import { carriedTo } from '../../workspace/workers/workerPush'
import { midwayOf } from '../../workspace/worktrees/checkouts'

/*
 * A worktree's move onto the branch its next pull request goes on (ADR-034): the commits picked there, and what is kept of
 * the move in git until the record has it, so one cut short between the two is taken up where it stopped.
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
      const conflicted = lines((yield* gitOutcome(path, 'diff', '--name-only', '--diff-filter=U')).stdout)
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

/** Where a move is marked while it is made, by its worktree and the branch it goes to: a commit whose words are its `Move`. */
const MOVING = 'refs/althar/moving/'

/** A move onto a next pull request's branch: what to record of it, and which commits it takes. */
const Move = Schema.Struct({
  /** The commit the branch starts from. */
  started: Schema.String,
  /** The commits after it on the old branch go on the new one. */
  after: Schema.String,
  /** The worktree's base from then on. */
  base: Schema.NullOr(Schema.String),
  /** The pull request it follows. */
  follows: Schema.NullOr(Schema.String),
  /** How many commits it is for. */
  commits: Schema.Number,
})
type Move = typeof Move.Type

const decodeMove = Schema.decodeUnknownEffect(Schema.fromJsonString(Move))

/** A worktree under a move, as its record has it still. */
interface Moving {
  readonly projectId: ProjectId
  readonly taskId: string
  readonly threadId: string
  readonly folderId: string
  readonly path: string
  readonly branch: string
}

export const makeBranchMoves = (dependencies: {
  readonly instance: InstanceInfo
  readonly committerIn: (
    path: string,
    to?: { readonly projectId: ProjectId; readonly threadId: string },
  ) => Effect.Effect<Committer, unknown, Store>
}) => {
  const { instance, committerIn } = dependencies

  const marksOf = (folder: { readonly folderId: string; readonly path: string }) =>
    Effect.map(git(folder.path, 'for-each-ref', '--format=%(refname) %(contents:subject)', `${MOVING}${folder.folderId}/`), (listed) =>
      lines(listed).map((line) => {
        const at = line.indexOf(' ')
        const mark = line.slice(0, at)
        return { mark, fresh: mark.slice(`${MOVING}${folder.folderId}/`.length), said: line.slice(at + 1) }
      }),
    )

  /** Marks a move about to be made: its branch isn't there yet, and what it takes and starts from is held by the mark. */
  const markMove = (folder: Pick<Moving, 'folderId' | 'path'>, fresh: string, source: string, move: Move) =>
    Effect.gen(function* () {
      const parents = [...new Set([move.started, source])].flatMap((commit) => ['-p', commit])
      const mark = yield* gitWith(ALTHAR, folder.path, 'commit-tree', ...parents, '-m', JSON.stringify(move), `${move.started}^{tree}`)
      yield* git(folder.path, 'update-ref', `${MOVING}${folder.folderId}/${fresh}`, mark)
    })

  const unmarkMove = (folder: Pick<Moving, 'folderId' | 'path'>, fresh: string) =>
    Effect.asVoid(gitOutcome(folder.path, 'update-ref', '-d', `${MOVING}${folder.folderId}/${fresh}`))

  /** Records a worktree as moved onto its next pull request's branch, with `also` in the same transaction. */
  const recordMoved = (moving: Moving, fresh: string, move: Move, also: Effect.Effect<void, unknown, Store> = Effect.void) =>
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

  /** Commits by who wrote them, when and their words, which a pick keeps however its change came out: each with its id. */
  const named = (path: string, range: ReadonlyArray<string>) =>
    Effect.map(git(path, 'log', '--no-merges', '--format=%H%x1f%an%x1f%ae%x1f%at%x1f%B%x1e', ...range), (listed) =>
      listed
        .split('\x1e')
        .map((entry) => entry.trim())
        .filter((entry) => entry !== '')
        .map((entry): readonly [string, string] => [entry.slice(0, entry.indexOf('\x1f')), entry.slice(entry.indexOf('\x1f') + 1).trim()]),
    )

  /**
   * Whether all a new branch has beside where it started is what the move picked: each commit on the old branch too, by its
   * change, and none a merge. Then going back to the old one loses nothing. Just after it was picked (`now`), one whose change
   * came out otherwise beside what is there is known by its name; later, it may be one its lead amended.
   */
  const isPickedAlone = (path: string, branch: string, tip: string, move: Move, now: boolean) =>
    Effect.gen(function* () {
      if ((yield* git(path, 'rev-list', '--merges', '-n', '1', `${move.started}..${tip}`)) !== '') return false
      const both = `refs/heads/${branch}...${tip}`
      const others = lines(yield* git(path, 'rev-list', '--right-only', '--cherry-pick', both, `^${move.started}`))
      if (others.length === 0 || !now) return others.length === 0
      const taken = new Set((yield* named(path, [`${move.after}..refs/heads/${branch}`])).map(([, name]) => name))
      return (yield* named(path, ['--no-walk', ...others])).every(([, name]) => taken.has(name))
    })

  /** What of the old branch a new one is still to have, oldest first: neither there by its change, nor picked and changed there since. */
  const stillToPick = (path: string, branch: string, tip: string, move: Move) =>
    Effect.gen(function* () {
      const both = `refs/heads/${branch}...${tip}`
      const left = lines(yield* git(path, 'rev-list', '--reverse', '--no-merges', '--left-only', '--cherry-pick', both, `^${move.after}`))
      if (left.length === 0) return left
      const picked = new Set((yield* named(path, [`${move.started}..${tip}`])).map(([, name]) => name))
      const names = new Map(yield* named(path, ['--no-walk', ...left]))
      return left.filter((commit) => !picked.has(names.get(commit) ?? ''))
    })

  /**
   * Takes up the moves cut short in a worktree between git's switch and the record of it. Where the new branch has nothing but
   * what the move picked, the worktree goes back to the branch the record has and the new one goes, for the next try to make
   * again. Where anything was committed there since, or merged into it, the move is finished: what it hadn't picked yet
   * follows, and the record says the new branch. Where that conflicts it stays marked, on the new branch, and so does one on
   * neither branch, or with a step of git's under way that isn't the move's. Null once none is left, else the files it
   * conflicts in, none where it is for its lead to finish something first. `now` is one that didn't go through just then.
   */
  const takeUp = (folderId: string, now = false): Effect.Effect<ReadonlyArray<string> | null, unknown, Store> =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [folder] = yield* sql<Moving & { readonly state: string }>`
            SELECT w.id AS folder_id, w.project_id, w.task_id, t.id AS thread_id, w.path, w.branch, w.state
            FROM folders w JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task' WHERE w.id = ${folderId}`
      if (folder === undefined || !(yield* there(folder.path))) return null
      const { path, branch } = folder
      for (const { fresh, said } of yield* marksOf(folder)) {
        // Recorded already, never made, or its folder another change's since, as its lead's own branch is: the mark alone is left.
        if (fresh === branch || folder.state !== 'ready' || !(yield* branchExists(path, fresh))) {
          yield* unmarkMove(folder, fresh)
          continue
        }
        const move = yield* decodeMove(said)
        const on = yield* currentBranch(path)
        if (on !== fresh && on !== branch) return []
        const midway = yield* midwayOf(path)
        if (midway !== null) {
          if (midway !== 'cherry-pick' || on !== fresh || !(yield* isUnder(path, 'CHERRY_PICK_HEAD', `refs/heads/${branch}`))) return []
          yield* git(path, 'cherry-pick', '--abort')
        }
        const tip = yield* commitOf(path, `refs/heads/${fresh}`)
        if (yield* isPickedAlone(path, branch, tip, move, now)) {
          if (on === fresh) yield* git(path, 'checkout', '-q', branch)
          // Only as it was read: a commit made on it meanwhile keeps it, and the move is finished the next time.
          yield* git(path, 'update-ref', '-d', `refs/heads/${fresh}`, tip)
          yield* unmarkMove(folder, fresh)
          continue
        }
        if (on !== fresh) yield* git(path, 'checkout', '-q', fresh)
        const rest = yield* stillToPick(path, branch, tip, move)
        const conflicted = rest.length === 0 ? null : yield* pickOnto(path, rest, yield* committerIn(path, folder))
        if (conflicted !== null) return conflicted
        yield* recordMoved(folder, fresh, move)
        yield* unmarkMove(folder, fresh)
        return null
      }
      return null
    })

  /** Whether a move cut short is still marked in a worktree. */
  const isMoving = (folder: Pick<Moving, 'folderId' | 'path'>) => Effect.map(marksOf(folder), (marks) => marks.length > 0)

  /** The worktrees a move was under way in as Althar stopped, each with its task: a clone's worktrees share its marks. */
  const stillMoving = Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const clones = yield* sql<{ path: string }>`
          SELECT DISTINCT path FROM repository_locations WHERE device_id = ${instance.deviceId} AND state = 'ready'`
    const marked = new Set<string>()
    for (const { path } of clones)
      for (const mark of (yield* gitOutcome(path, 'for-each-ref', '--format=%(refname)', MOVING)).stdout.split('\n'))
        if (mark !== '') marked.add(mark.slice(MOVING.length).split('/')[0] ?? '')
    if (marked.size === 0) return []
    return yield* sql<{ id: string; taskId: string }>`SELECT id, task_id FROM folders WHERE ${sql.in('id', [...marked])}`
  })

  return { isMoving, markMove, recordMoved, stillMoving, takeUp, unmarkMove }
}
