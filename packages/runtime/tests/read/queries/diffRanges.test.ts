import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import type { DiffLine, LineComment } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { played, script } from '@althar/provider-adapters/testing'
import { Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { NotFound } from '../../../src/kit/errors/errors'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { seeTaskDiff } from '../../../src/workspace/tasks/diffSeen'
import { runtime, task, turns, until } from '../../support/support'

/*
 * A task's diff since the person looked, or since a round (decisions: desktop-app § A diff since you looked): measured
 * from the files Althar kept of its worktree as a turn of its lead ended, or began, to the files now; and comments
 * made on such a diff land where they would on the whole change.
 */

const idle = (threadId: string, count: number) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    yield* until(turns(threadId), (rows) => rows.length >= count && rows.every((row) => !['pending', 'delivered'].includes(row.state)))
    yield* until(sessions.running(threadId), (running) => Option.isSome(running) && !running.value.turnRunning)
  })

const say = (threadId: string, body: string, comments?: ReadonlyArray<LineComment>) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    const kept = comments === undefined ? undefined : yield* (yield* Queries).keepLineComments(threadId, comments)
    return yield* sessions.send({
      envelope: yield* Runtime.envelope('thread.send', { threadId, body }),
      threadId,
      body,
      ...(kept === undefined ? {} : { comments: kept }),
    })
  })

const added = (lines: ReadonlyArray<DiffLine>) => lines.flatMap((line) => (line.kind === 'added' ? [[line.new, line.text]] : []))

describe('a task’s diff since a point', () => {
  it.live('since the person looked, only what the turns after their look changed; since a round, what it and later ones did', () => {
    // The plan's turn writes one file; the person's next asks for a second, and it writes that.
    const agent = script({ lead: [[{ commit: 'first.txt' }], [{ commit: 'second.txt' }]] })
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const queries = yield* Queries
      const { task: created } = yield* task()
      const { taskId, threadId } = created
      yield* sessions.start({ threadId, agentId: 'codex' })
      yield* idle(threadId, 1)

      // Never looked, and no round past the plan's: nothing but the base is offered, and nothing is said of it.
      assert.deepStrictEqual(yield* queries.diffRanges(taskId), { seen: null, rounds: [], answered: false, missing: null })

      // The person opens the diff after the first turn; looking again with nothing new since offers nothing either.
      yield* seeTaskDiff(taskId)
      assert.isNull((yield* queries.diffRanges(taskId)).seen)

      yield* say(threadId, 'Add the second file too.\nWith one line.')
      yield* idle(threadId, 2)
      played(agent)

      const ranges = yield* queries.diffRanges(taskId)
      const seen = ranges.seen ?? assert.fail('Since you looked is offered once the task changed since')
      // Only the second turn's file, with the first's counted as changed earlier.
      assert.deepStrictEqual(
        seen.files.map((file) => [file.path, file.status, file.add, file.del]),
        [['second.txt', 'added', 1, 0]],
      )
      assert.strictEqual(seen.earlier, 1)
      // The round it was, by the person's first line; nothing it answered was a review's or comments.
      assert.deepStrictEqual(
        ranges.rounds.map((round) => round.ask),
        [{ kind: 'person', text: 'Add the second file too.', comments: 0 }],
      )
      assert.isFalse(ranges.answered)
      assert.isNull(ranges.missing)

      // The same read by the point, as the window reads it again while the diff is open; the whole change still has both.
      const after = { kind: 'after', turn: seen.turn } as const
      assert.deepStrictEqual(yield* queries.changedSince(taskId, after), { files: seen.files, earlier: 1 })
      assert.deepStrictEqual(
        (yield* queries.changedSince(taskId, undefined)).files.map((file) => file.path),
        ['first.txt', 'second.txt'],
      )
      // Since the round began: the same, here, as nothing came between the look and it.
      const round = ranges.rounds[0] ?? assert.fail('The person’s round is offered')
      assert.deepStrictEqual(
        (yield* queries.changedSince(taskId, { kind: 'before', turn: round.turn })).files.map((file) => file.path),
        ['second.txt'],
      )

      // A file's diff since the look has only its lines from then; one changed only before it isn't in it.
      assert.deepStrictEqual(added((yield* queries.fileSince(taskId, 'second.txt', after)).lines), [[1, 'second']])
      assert.instanceOf(yield* Effect.flip(queries.fileSince(taskId, 'first.txt', after)), NotFound)
      // A point the task doesn't offer is refused, never read as a part of the change.
      assert.instanceOf(yield* Effect.flip(queries.changedSince(taskId, { kind: 'after', turn: 'turn_none' })), NotFound)
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', { script: agent })))))
  })

  it.live('a comment made on lines of a diff since the look lands on the line it would on the whole change', () => {
    const agent = script({ lead: [[{ commit: 'first.txt' }], [{ commit: 'second.txt' }], []] })
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const queries = yield* Queries
      const sql = yield* SqlClient.SqlClient
      const { task: created } = yield* task()
      const { taskId, threadId } = created
      yield* sessions.start({ threadId, agentId: 'codex' })
      yield* idle(threadId, 1)
      yield* seeTaskDiff(taskId)
      yield* say(threadId, 'Add the second file too.')
      yield* idle(threadId, 2)
      const [workspace] = yield* sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${taskId} AND access = 'write'`
      // Not committed yet, the file grows a line above: both diffs number its lines as the file has them now.
      writeFileSync(join(workspace?.path ?? '', 'second.txt'), 'above\nsecond\n')
      const after = { kind: 'after', turn: (yield* queries.diffRanges(taskId)).seen?.turn ?? '' } as const
      const since = added((yield* queries.fileSince(taskId, 'second.txt', after)).lines)
      assert.deepStrictEqual(since, added((yield* queries.fileDiff(taskId, 'second.txt')).lines))
      assert.deepStrictEqual(since, [
        [1, 'above'],
        [2, 'second'],
      ])

      // Made on the range's second line, it is kept and read back under that line, as one made on the whole change is.
      const comment: LineComment = {
        path: 'second.txt',
        side: 'new',
        start: 2,
        end: 2,
        code: [{ kind: 'added', text: 'second' }],
        note: 'Why this line?',
      }
      yield* say(threadId, 'One comment.', [comment])
      yield* idle(threadId, 3)
      played(agent)
      assert.deepStrictEqual(
        (yield* queries.lineComments(taskId)).comments.map((one) => [one.at, one.addressed]),
        [[{ path: 'second.txt', line: 2 }, false]],
      )
      // A round that answered comments since the look: the diff opens on what changed since.
      const ranges = yield* queries.diffRanges(taskId)
      assert.isTrue(ranges.answered)
      assert.deepStrictEqual(ranges.rounds[0]?.ask, { kind: 'person', text: 'One comment.', comments: 1 })
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', { script: agent })))))
  })
})
