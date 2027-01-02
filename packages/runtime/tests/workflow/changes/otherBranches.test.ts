import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import type { NoChangeToOpen } from '../../../src/kit/errors/errors'
import { Runs } from '../../../src/workflow/runs/runs'
import { endTurn, until } from '../../support/support'
import { commitIn, git, onGitHub, runtimeWith, worked } from '../../support/workedTask'

/*
 * A change whose folder is on another branch than its own: another change's its lead started there with git, or a colleague's
 * checked out to look at it. What is there never goes up as this change's.
 */

/** What the lead's turn did with git, followed as it ends: a folder's branches and how each stands. */
const followed = (task: { readonly taskId: string; readonly threadId: string }) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* endTurn({ threadId: task.threadId, turnId: 'turn_1', state: 'completed', stopReason: 'end_turn' })
    return yield* until(
      sql<{ branch: string; state: string }>`SELECT branch, state FROM folders WHERE task_id = ${task.taskId} ORDER BY created_at, rowid`,
      (rows) => rows.length === 2,
    )
  })

describe('a folder its lead switched to another change’s branch', () => {
  it.live('opens that change’s pull request alone, never the one it left with its commits', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* worked(working, 'none')
      const pushed = git(bare, 'rev-parse', task.branch)
      git(task.path, 'checkout', '-q', '-b', 'two')
      commitIn(task.path, 'two.txt', 'Two')
      assert.deepStrictEqual(yield* followed(task), [
        { branch: task.branch, state: 'away' },
        { branch: 'two', state: 'ready' },
      ])
      yield* (yield* Runs).publish(task.taskId, 'person')
      assert.deepStrictEqual(
        github.changes.map((change) => change.source),
        ['two'],
      )
      assert.strictEqual(git(bare, 'rev-parse', task.branch), pushed)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('counts and sends none of it to the pull request it left', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const changes = yield* Changes
      const task = yield* worked(working, 'draft')
      const [before] = yield* task.card
      const url = before?.change?.url ?? assert.fail('no pull request')
      const pushed = git(bare, 'rev-parse', task.branch)
      git(task.path, 'checkout', '-q', '-b', 'two')
      const head = commitIn(task.path, 'two.txt', 'Two')
      yield* followed(task)
      const shown = (yield* task.card).flatMap((card) => [card.change, ...(card.earlier ?? [])])
      for (const change of shown) if (change?.url === url) assert.deepStrictEqual([change.localHead, change.unpushed], [null, 0])
      const refused = yield* Effect.flip(changes.push(task.taskId, head, url))
      assert.deepInclude(refused, { _tag: 'NoChangeToOpen', why: 'elsewhere', branch: task.branch, on: 'two' })
      assert.strictEqual(git(bare, 'rev-parse', task.branch), pushed)
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('a folder on a branch checked out to look at it', () => {
  it.live('sends nothing of it as the change’s own, and says where the folder is', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* worked(working, 'none')
      const pushed = git(bare, 'rev-parse', task.branch)
      const head = commitIn(task.path, 'retry.txt', 'Its own')
      git(task.path, 'checkout', '-q', '-b', 'fix-login', 'main')
      commitIn(task.path, 'login.txt', 'A colleague’s')
      const elsewhere = { _tag: 'NoChangeToOpen', why: 'elsewhere', branch: task.branch, on: 'fix-login' }
      assert.deepInclude(yield* Effect.flip((yield* Runs).publish(task.taskId, 'person')), elsewhere)
      const sql = yield* SqlClient.SqlClient
      const [binding] = yield* sql<{ slug: string }>`SELECT slug FROM repository_bindings LIMIT 1`
      const heads = [{ repository: binding?.slug ?? '', head }]
      assert.deepInclude(yield* Effect.flip((yield* Changes).pushBranch(task.taskId, heads)), elsewhere)
      assert.strictEqual(git(bare, 'rev-parse', task.branch), pushed)
      git(task.path, 'checkout', '-q', '--detach')
      const nowhere = (yield* Effect.flip((yield* Runs).publish(task.taskId, 'person'))) as NoChangeToOpen
      assert.deepStrictEqual([nowhere.why, nowhere.on], ['elsewhere', undefined])
      // Back on its own, it opens, and none of the person's tags go with it, as their own pushes may take them.
      git(task.path, 'config', 'push.followTags', 'true')
      git(task.path, 'tag', '-a', 'mine', '-m', 'Mine alone', `${task.branch}~1`)
      git(task.path, 'checkout', '-q', task.branch)
      yield* (yield* Runs).publish(task.taskId, 'person')
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', task.branch), 'Its own')
      assert.strictEqual(git(bare, 'tag'), '')
    }).pipe(Effect.provide(runtimeWith(github, Duration.hours(1))))
  })

  it.live('sends the change’s own commit alone where the folder is switched as its pull request opens', () => {
    let meanwhile: (() => void) | undefined
    const { working, bare, github } = onGitHub({
      waitsFor: (method) =>
        Effect.sync(() => {
          if (method === 'repository') meanwhile?.()
        }),
    })
    return Effect.gen(function* () {
      const task = yield* worked(working, 'none')
      commitIn(task.path, 'retry.txt', 'Its own')
      meanwhile = () => {
        meanwhile = undefined
        git(task.path, 'checkout', '-q', '-b', 'fix-login', 'main')
        commitIn(task.path, 'login.txt', 'A colleague’s')
      }
      yield* (yield* Runs).publish(task.taskId, 'person')
      assert.isUndefined(meanwhile)
      assert.deepStrictEqual(
        github.changes.map((change) => change.source),
        [task.branch],
      )
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', task.branch), 'Its own')
    }).pipe(Effect.provide(runtimeWith(github, Duration.hours(1))))
  })
})

describe('a pull request opened while its lead is at a turn', () => {
  it.live('waits for Ship with what that turn has committed', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* worked(working, 'none')
      const pushed = git(bare, 'rev-parse', task.branch)
      // A turn the person's words began, under way still, from where its branch stood then.
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE turn_deliveries SET state = 'delivered', ended_at = NULL,
        heads = (SELECT json_object(id, ${git(task.path, 'rev-parse', 'HEAD')}) FROM folders WHERE task_id = ${task.taskId})
        WHERE thread_id = ${task.threadId}`
      commitIn(task.path, 'tweak.txt', 'A tweak')
      assert.deepInclude(yield* Effect.flip((yield* Runs).publish(task.taskId, 'person')), { _tag: 'ShipRefused', why: 'held' })
      assert.lengthOf(github.changes, 0)
      assert.strictEqual(git(bare, 'rev-parse', task.branch), pushed)
    }).pipe(Effect.provide(runtimeWith(github, Duration.hours(1))))
  })
})
