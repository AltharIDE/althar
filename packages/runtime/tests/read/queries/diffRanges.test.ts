import { rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import type { DiffLine, LineComment } from '@althar/contracts'
import { makeFakeService } from '@althar/connectors/testing'
import { identify } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { played, script } from '@althar/provider-adapters/testing'
import { Duration, Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { NotFound } from '../../../src/kit/errors/errors'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import { seeTaskDiff } from '../../../src/workspace/tasks/diffSeen'
import { fakeConnectors, HOST, hosted, runtime, task, turns, until } from '../../support/support'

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

      // Opened again, in two windows, both before either reads its points: each look is kept as it opens and answers
      // the one it took the place of. The first is measured from the look before both, whatever the second kept since;
      // the second from the first, with nothing changed since; and once they close, the next is from the second.
      const first = yield* seeTaskDiff(taskId)
      const second = yield* seeTaskDiff(taskId)
      assert.strictEqual(first?.turn, seen.turn)
      assert.deepStrictEqual((yield* queries.diffRanges(taskId, first)).seen, seen)
      assert.notStrictEqual(second?.turn, seen.turn)
      assert.isNull((yield* queries.diffRanges(taskId, second)).seen)
      assert.isNull((yield* queries.diffRanges(taskId)).seen)
      // Opened with no look before it: none offered.
      assert.isNull((yield* queries.diffRanges(taskId, null)).seen)

      // The first turn's file put back to the base without a commit: in the range, not in the whole change, and still
      // said to be uncommitted, as only commits go up.
      const sql = yield* SqlClient.SqlClient
      const [workspace] = yield* sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${taskId} AND access = 'write'`
      rmSync(join(workspace?.path ?? '', 'first.txt'))
      const reverted = (yield* queries.diffRanges(taskId)).seen ?? assert.fail('Since you looked is offered once a file changed since')
      assert.deepStrictEqual(
        reverted.files.map((file) => [file.path, file.status, file.uncommitted]),
        [['first.txt', 'deleted', true]],
      )
      assert.notInclude(
        (yield* queries.changedSince(taskId, undefined)).files.map((file) => file.path),
        'first.txt',
      )

      // A second worktree of the task whose folder is gone: no point is whole, so none is offered or read, and a line says why.
      yield* sql`INSERT INTO workspaces (id, project_id, task_id, binding_id, device_id, access, path, base_ref, base_commit, branch, state, created_at, kind)
        SELECT 'ws_' || lower(hex(randomblob(16))), project_id, task_id, binding_id, device_id, access, path || '-gone', base_ref, base_commit,
          branch || '-gone', state, created_at, kind FROM workspaces WHERE task_id = ${taskId} AND access = 'write'`
      assert.deepStrictEqual(yield* queries.diffRanges(taskId), { seen: null, rounds: [], answered: false, missing: 'gone' })
      assert.instanceOf(yield* Effect.flip(queries.changedSince(taskId, { kind: 'after', turn: reverted.turn })), NotFound)
      assert.instanceOf(yield* Effect.flip(queries.fileSince(taskId, 'first.txt', { kind: 'after', turn: reverted.turn })), NotFound)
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
      // While the comments' turn is still under way, it answered nothing yet, though something changed since the look.
      const [last] = yield* sql<{ id: string; state: string; endedAt: string }>`
        SELECT id, state, ended_at FROM turn_deliveries WHERE thread_id = ${threadId} ORDER BY requested_at DESC, rowid DESC LIMIT 1`
      yield* sql`UPDATE turn_deliveries SET state = 'delivered', ended_at = NULL WHERE id = ${last?.id ?? ''}`
      const running = yield* queries.diffRanges(taskId)
      assert.isNotNull(running.seen)
      assert.isFalse(running.answered)
      yield* sql`UPDATE turn_deliveries SET state = ${last?.state ?? ''}, ended_at = ${last?.endedAt ?? null} WHERE id = ${last?.id ?? ''}`
      // A round that answered comments since the look: the diff opens on what changed since.
      const ranges = yield* queries.diffRanges(taskId)
      assert.isTrue(ranges.answered)
      assert.deepStrictEqual(ranges.rounds[0]?.ask, { kind: 'person', text: 'One comment.', comments: 1 })
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', { script: agent })))))
  })

  it.live('names a round that settled a review by how many it found, and offers it from where its turn began', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    identify(working, 'Fake', 'fake@althar.test')
    return Effect.gen(function* () {
      const instance = yield* Instance
      const queries = yield* Queries
      yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
      const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
      const coordinator = yield* Coordinator
      const threadId = yield* coordinator.thread(project.projectId)
      // Its plan: the work, a review that finds something, the lead settling it, a check of the fixes, its pull request.
      const body = 'Add a retry. [coordinator:plan] [lead:finish] [lead:edit] [review:findings]'
      yield* coordinator.say({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId, body, disposition: 'after_current' })
      const [ready] = yield* until(
        Effect.map(Effect.orDie(queries.coordinator(project.projectId)), (snapshot) =>
          snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : [])),
        ),
        (all) => all[0]?.phase === 'ready' && all[0].change !== null,
      )
      const taskId = ready?.taskId ?? assert.fail('no task')
      const sql = yield* SqlClient.SqlClient
      const [found] = yield* sql<{ n: number }>`
        SELECT count(*) AS n FROM findings f JOIN node_attempts a ON a.id = f.review_attempt_id JOIN nodes n ON n.id = a.node_id
        JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
        WHERE r.task_id = ${taskId} AND n.iteration = 0 AND f.state <> 'dismissed'`
      // The settling's round, its turn's files kept from the plan's first turn on: what it changed since it began is the fix.
      const ranges = yield* queries.diffRanges(taskId)
      assert.isAbove(found?.n ?? 0, 0)
      assert.deepStrictEqual(
        ranges.rounds.map((round) => round.ask),
        [{ kind: 'review', findings: found?.n ?? 0 }],
      )
      assert.isNull(ranges.missing)
      const since = yield* queries.changedSince(taskId, { kind: 'before', turn: ranges.rounds[0]?.turn ?? '' })
      assert.isAbove(since.files.length, 0)
    }).pipe(
      Effect.provide(
        Queries.layer.pipe(
          Layer.provideMerge(runtime(':memory:', {}, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) })),
        ),
      ),
    )
  })
})
