import { execFileSync } from 'node:child_process'
import { existsSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { codeWords } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { Cause, Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { NoRoom } from '../../../src/kit/errors/errors'
import { codeOf } from '../../../src/kit/errors/errorCodes'
import { summarize, words } from '../../../src/store/words/words'
import { FolderCleanup } from '../../../src/workflow/tasks/folderCleanup'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { bringBack } from '../../../src/workspace/worktrees/bringBack'
import { filesOf, KEPT_FREE, roomFor } from '../../../src/workspace/worktrees/room'
import { copyReviewed } from '../../../src/connections/codeHosts/reviewing'
import { repository, runtime } from '../../support/support'

/*
 * Room for a task's folder, asked before git makes it or puts it back: a disk
 * without the room refuses it in plain words, with what is free and about
 * what it needs, never with git's "No space left on device" from halfway
 * through a checkout; and nothing is left half made.
 */

const MB = 1024 ** 2

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd })
    .toString()
    .trim()

/** What is free on the disk new folders go on, as the test says it now. */
let free = 200 * MB
const room = () => Effect.sync(() => free)

const newTask = (title: string) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const root = repository()
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
    const made = yield* projects
      .createTask({ envelope: yield* Runtime.envelope('task.create', {}), projectId: project.projectId, title })
      .pipe(Effect.flip, Effect.option)
    return { root, projectId: project.projectId, refused: made }
  })

describe('room for a task’s folder', () => {
  it.live('refuses a new task’s folder where the disk hasn’t the room, saying what is free and what it needs', () =>
    Effect.gen(function* () {
      free = 200 * MB
      const sql = yield* SqlClient.SqlClient
      const { refused } = yield* newTask('Add a retry')
      assert.strictEqual(refused._tag, 'Some')
      const error = refused._tag === 'Some' ? refused.value : null
      assert.instanceOf(error, NoRoom)
      const noRoom = error as NoRoom
      assert.strictEqual(noRoom.free, 200 * MB)
      assert.isAbove(noRoom.needed, KEPT_FREE)
      // Nothing is left half made: its workspace failed, and no folder is there.
      const [workspace] = yield* sql<{ state: string; path: string }>`SELECT state, path FROM workspaces ORDER BY created_at DESC LIMIT 1`
      assert.strictEqual(workspace?.state, 'failed')
      assert.isFalse(existsSync(workspace?.path ?? ''))
      // Said plainly, by its code, to the window, a client already released, an agent and a step's line alike.
      const said =
        'The disk where task folders go has 200 MB free, and this task’s folder needs about 1.0 GB. Free some space there, then try again.'
      assert.deepStrictEqual(codeOf(noRoom), { _tag: 'NoRoom', free: noRoom.free, needed: noRoom.needed })
      assert.strictEqual(words(noRoom, (id) => id).message, said)
      assert.strictEqual(summarize(Cause.fail(noRoom)), said)
    }).pipe(Effect.provide(runtime(':memory:', {}, { room }))),
  )

  it.live('makes it where there is room, counting the commit’s files beside what setup needs', () =>
    Effect.gen(function* () {
      free = 2 * 1024 ** 3
      const { root, refused } = yield* newTask('Add a retry')
      assert.strictEqual(refused._tag, 'None')
      // A file of 5 MB in the commit counts as what the checkout writes.
      writeFileSync(join(root, 'big.bin'), Buffer.alloc(5 * MB, 1))
      git(root, 'add', '.')
      git(root, 'commit', '-q', '-m', 'Big')
      const files = yield* filesOf(root, 'HEAD')
      assert.isAtLeast(files, 5 * MB)
      assert.isBelow(files, 6 * MB)
      // What git can't read counts nothing, rather than refusing for it.
      assert.strictEqual(yield* filesOf(root, 'no-such-commit'), 0)
    }).pipe(Effect.provide(runtime(':memory:', {}, { room }))),
  )

  it.live('measures the commit however much is free: one larger than the disk has refuses', () =>
    Effect.gen(function* () {
      const root = repository()
      writeFileSync(join(root, 'big.bin'), Buffer.alloc(8 * MB, 1))
      git(root, 'add', '.')
      git(root, 'commit', '-q', '-m', 'Big')
      // Room for the margin, not for the files beside it.
      free = KEPT_FREE + 4 * MB
      const refused = yield* Effect.flip(roomFor(join(root, '..', 'tasks', 'big', 'repo'), root, 'HEAD'))
      assert.instanceOf(refused, NoRoom)
      assert.isAbove(refused.needed, KEPT_FREE + 8 * MB - 1)
      free = KEPT_FREE + 16 * MB
      yield* roomFor(join(root, '..', 'tasks', 'big', 'repo'), root, 'HEAD')
    }).pipe(Effect.provide(runtime(':memory:', {}, { room }))),
  )

  it.live('refuses a review’s copy of a pull request where the disk hasn’t the room, making nothing', () =>
    Effect.gen(function* () {
      const root = repository()
      const head = git(root, 'rev-parse', 'HEAD')
      const copy = join(root, '..', `review-${Date.now()}`, 'repo')
      free = 100 * MB
      assert.instanceOf(yield* Effect.flip(copyReviewed(root, copy, { head, baseCommit: head })), NoRoom)
      assert.isFalse(existsSync(copy))
      free = 2 * 1024 ** 3
      yield* copyReviewed(root, copy, { head, baseCommit: head })
      assert.strictEqual(git(copy, 'rev-parse', 'HEAD'), head)
    }).pipe(Effect.provide(runtime(':memory:', {}, { room }))),
  )

  it.live('refuses to bring a removed folder back where the disk hasn’t the room, and brings it once there is', () =>
    Effect.gen(function* () {
      free = 2 * 1024 ** 3
      const sql = yield* SqlClient.SqlClient
      const projects = yield* Projects
      const root = repository()
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
      const task = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Come back',
      })
      yield* sql`UPDATE tasks SET state = 'done', settled_at = ${new Date().toISOString()} WHERE id = ${task.taskId}`
      const person = (yield* Instance).personId
      yield* (yield* FolderCleanup).sweep
      assert.isFalse(existsSync(task.worktree))
      free = 100 * MB
      assert.instanceOf(yield* Effect.flip(bringBack(task.taskId, person)), NoRoom)
      assert.isFalse(existsSync(task.worktree))
      free = 2 * 1024 ** 3
      assert.isTrue(yield* bringBack(task.taskId, person))
      assert.isTrue(existsSync(task.worktree))
    }).pipe(Effect.provide(runtime(':memory:', {}, { room }))),
  )

  it('says a size the way the interface does', () => {
    assert.strictEqual(
      codeWords({ _tag: 'NoRoom', free: 0, needed: 12.4 * 1024 ** 3 }),
      'The disk where task folders go has no space free, and this task’s folder needs about 12 GB. Free some space there, then try again.',
    )
    assert.strictEqual(
      codeWords({ _tag: 'NoRoom', free: 512 * 1024, needed: 1.26 * 1024 ** 3 }),
      'The disk where task folders go has under 1 MB free, and this task’s folder needs about 1.3 GB. Free some space there, then try again.',
    )
  })
})
