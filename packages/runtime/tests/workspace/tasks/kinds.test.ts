import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { type FakeAgentOptions, holds } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { snapshotColumns } from '../../../src/store/records/linkSnapshots'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { endsInChange, handedOf, kindOf } from '../../../src/workspace/tasks/kinds'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import { SETTLED_STOPS_WITHIN } from '../../../src/workflow/tasks/leftBehind'
import { addItem } from '../../../src/store/threads/threads'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { callTool, onTestClock, repository, runtime, until } from '../../support/support'
import { words } from '../../../src/store/words/words'

/*
 * A task's kind is read from what it has, never stored (DEV-96): a plain
 * task is a quick task, one the coordinator starts with start_task, whose
 * plan stays on this Mac and ends in nothing, with no pull request, whatever
 * its lead wrote; a review reads someone else's pull request; everything else
 * is a change, every planned task among them. A plain task that finished
 * waits in Needs you as Finished, counted as any task ready, until the
 * person marks it done or keeps it for later; seeing it moves nothing, and
 * writing to its lead opens it again.
 */

const withQueries = (agents: FakeAgentOptions = {}) => Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', agents)))

const open = Effect.gen(function* () {
  const projects = yield* Projects
  return yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
})

/** A task on a plan of one step for the fake agent, as its description says, started at once or in an hour. */
const planned = (projectId: string, title: string, description: string, plan: { readonly end?: 'draft'; readonly later?: true } = {}) =>
  Effect.gen(function* () {
    const plans = yield* Plans
    const projects = yield* Projects
    const instance = yield* Instance
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId,
      title,
      description,
      draft: true,
    })
    const planId = yield* plans.propose({
      projectId: projectId as ProjectId,
      taskId: task.taskId,
      steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
      reason: null,
      actorId: instance.personId,
      end: plan.end ?? null,
      ...(plan.later === true ? { startsIn: Duration.hours(1) } : {}),
    })
    if (plan.later !== true) yield* plans.start(planId, instance.personId)
    return task
  })

/** A plain task, as the coordinator starts one with start_task: no plan to look over, and no branch until its lead writes. */
const plain = (projectId: string, title: string, description: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const threadId = yield* (yield* Coordinator).thread(projectId)
    const access: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }
    assert.match(yield* callTool(access, 'start_task', { title, description, lead: { agent: 'codex' } }), /^Started /)
    const [task] = yield* sql<{ taskId: string; threadId: string }>`
      SELECT k.id AS task_id, t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
      WHERE k.project_id = ${projectId} AND k.title = ${title}`
    return task ?? assert.fail('no task')
  })

/** The task's card once it stands where `check` wants it. */
const cardOnce = (
  taskId: string,
  check: (card: {
    readonly phase: string
    readonly kind: string
    readonly keptAt?: string | null | undefined
    readonly replied?: string | undefined
  }) => boolean,
) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const [card] = yield* until(
      Effect.map(queries.card(taskId), (one) => [one]),
      ([one]) => one !== undefined && check(one),
    )
    return card ?? assert.fail('no card')
  })

const row = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [task] = yield* sql<{ state: string; settledAt: string | null; seenAt: string | null; keptAt: string | null }>`
      SELECT state, settled_at, seen_at, kept_at FROM tasks WHERE id = ${taskId}`
    return task ?? assert.fail('no task')
  })

/** The person presses Done on the task, or Keep for later. Whether it moved. */
const markDone = (taskId: string) =>
  Effect.gen(function* () {
    return yield* (yield* Tasks).markDone({ envelope: yield* Runtime.envelope('task.mark_done', { taskId }), taskId })
  })
const keep = (taskId: string) =>
  Effect.gen(function* () {
    return yield* (yield* Tasks).keep({ envelope: yield* Runtime.envelope('task.keep', { taskId }), taskId })
  })

const picture = (digest: string, name: string) => ({ sha256: digest, mediaType: 'image/png', bytes: 120, width: 8, height: 6, name })

describe("a task's kind", () => {
  it('is plain for a quick task with no pull request, whatever it made; a review with nothing of its own; else a change', () => {
    const quick = { reviewing: null, end: null, changes: 0, made: false, quick: true }
    assert.strictEqual(kindOf(quick), 'plain')
    // What its lead wrote or committed doesn't make it a change: only the person does, through its lead.
    assert.strictEqual(kindOf({ ...quick, made: true }), 'plain')
    // Made a change, its plan ends in a pull request or a pushed branch; and a pull request of its own makes it one.
    for (const end of ['draft', 'ready', 'none']) assert.strictEqual(kindOf({ ...quick, end }), 'change', end)
    assert.strictEqual(kindOf({ ...quick, changes: 1 }), 'change')
    // Any other task is a change: every planned one, whatever its end, as one that merges here has none.
    const planned = { ...quick, quick: false }
    assert.strictEqual(kindOf(planned), 'change')
    assert.strictEqual(kindOf({ ...planned, end: 'merge' }), 'change')
    const reviewing = {
      product: 'github' as const,
      repository: 'meridian/api',
      number: 12,
      url: 'https://github.com/meridian/api/pull/12',
      title: 'Retry',
      author: 'ninemate',
      outside: false,
      additions: 1,
      deletions: 0,
      findings: 0,
      blocking: 0,
      verdict: null,
      posted: null,
    }
    assert.strictEqual(kindOf({ ...planned, reviewing }), 'review')
    assert.strictEqual(kindOf({ ...planned, reviewing, end: 'draft' }), 'review')
    assert.strictEqual(kindOf({ ...quick, reviewing }), 'review')
    // A review the person takes over, with work of its own, is a change.
    assert.strictEqual(kindOf({ ...planned, reviewing, made: true }), 'change')
    assert.strictEqual(kindOf({ ...planned, reviewing, changes: 1 }), 'change')
    assert.isFalse(endsInChange(null))
  })

  it('hands back a plain task’s kept pictures from its report, and each file it named once', () => {
    const report = {
      evidence: [
        { kind: 'screenshot', caption: 'The page', picture: picture('a'.repeat(64), 'page.png') },
        { kind: 'screenshot', caption: 'Too large', picture: { why: 'too_large', mediaType: 'image/png', bytes: 1, name: 'big.png' } },
        { kind: 'test_run', caption: 'Tests', command: 'bun test', exit: 0 },
      ],
    }
    const file = (path: string) => ({ path, how: 'wrote' as const, mediaType: 'text/markdown', bytes: 10, title: null })
    const handed = handedOf(report, [{ files: [file('/tmp/notes.md'), file('/tmp/a.csv')] }, { files: [file('/tmp/notes.md')] }, {}])
    assert.deepStrictEqual(
      handed?.pictures.map((one) => one.name),
      ['page.png'],
    )
    assert.deepStrictEqual(handed?.files, [
      { path: '/tmp/notes.md', add: null },
      { path: '/tmp/a.csv', add: null },
    ])
    assert.isNull(handedOf(undefined, []))
    assert.isNull(handedOf({ evidence: [] }, [{ files: [] }]))
  })

  it.live('is read from what the task has: plain for a quick task, a change for a planned one, whatever it made or how it ends', () =>
    Effect.gen(function* () {
      const queries = yield* Queries
      const project = yield* open
      const question = yield* plain(project.projectId, 'Which partners still call v1?', '[lead:finish]')
      // A quick task whose lead committed: its work is on a branch of its own, and it is plain still.
      const sketch = yield* plain(project.projectId, 'Sketch the settings', '[lead:commit] [lead:finish]')
      const change = yield* planned(project.projectId, 'Retry the checkout', '[lead:finish] [lead:edit]')
      // Planned, in a project with no host, so it merges here when accepted: its plan has no end, and it makes nothing.
      const kept = yield* planned(project.projectId, 'Keep the old checkout', '[lead:finish]')
      const later = yield* planned(project.projectId, 'Sign webhooks', '', { end: 'draft', later: true })

      const plainCard = yield* cardOnce(question.taskId, (card) => card.phase === 'ready')
      assert.deepInclude(plainCard, { kind: 'plain', handed: null, reviewing: null })
      const sketched = yield* cardOnce(sketch.taskId, (card) => card.phase === 'ready')
      assert.strictEqual(sketched.kind, 'plain')
      assert.isNotNull(sketched.branch)
      assert.strictEqual((yield* cardOnce(change.taskId, (card) => card.phase === 'ready')).kind, 'change')
      // On its branch from its start, it is a change though it made nothing, and ready to accept.
      assert.strictEqual((yield* cardOnce(kept.taskId, (card) => card.phase === 'ready')).kind, 'change')
      // Its plan ends in a pull request, and it has its branch: a change before it has done anything.
      assert.deepInclude(yield* queries.card(later.taskId), { phase: 'planned', kind: 'change' })

      // Finished, a plain task waits in Needs you as a change does: the board, the home and the project's count all say it.
      const board = yield* queries.board(project.projectId)
      assert.sameDeepMembers(
        board.tasks.filter((task) => task.phase === 'ready').map((task) => [task.title, task.kind]),
        [
          ['Which partners still call v1?', 'plain'],
          ['Sketch the settings', 'plain'],
          ['Retry the checkout', 'change'],
          ['Keep the old checkout', 'change'],
        ],
      )
      const home = yield* queries.home()
      assert.sameMembers(
        home.tasks.map((task) => task.title),
        ['Which partners still call v1?', 'Sketch the settings', 'Retry the checkout', 'Keep the old checkout'],
      )
      // The project counts what its board's Needs you shows: not the question, an aside its coordinator started on Scratch,
      // but the sketch, which went to the board as its lead committed (store/threads/cards.ts, offScratch).
      assert.isTrue((yield* queries.card(question.taskId)).scratch)
      assert.isUndefined((yield* queries.card(sketch.taskId)).scratch)
      const yoursIn = Effect.map(queries.projects, (all) => all.projects.find((one) => one.id === project.projectId)?.yours)
      yield* until(yoursIn, (n) => n === 3)
      // Kept for later, it is out of Needs you: kept on its board, and nothing else counts it.
      assert.isTrue(yield* keep(sketch.taskId))
      const shelved = yield* cardOnce(sketch.taskId, (card) => card.phase === 'kept')
      assert.isNotNull(shelved.keptAt)
      assert.notInclude(
        (yield* queries.home()).tasks.map((task) => task.title),
        'Sketch the settings',
      )
      yield* until(yoursIn, (n) => n === 2)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('reads the same kind on its thread as on its card, with its pull requests: a quick task that opened one is a change', () =>
    Effect.gen(function* () {
      const queries = yield* Queries
      const sql = yield* SqlClient.SqlClient
      const project = yield* open
      const quick = yield* plain(project.projectId, 'Which partners still call v2?', '[lead:finish]')
      yield* cardOnce(quick.taskId, (card) => card.phase === 'ready')
      const kindOnThread = () => Effect.map(Effect.orDie(queries.thread(quick.threadId)), (snapshot) => snapshot.task.kind)
      assert.strictEqual(yield* kindOnThread(), 'plain')
      const at = new Date().toISOString()
      yield* sql`INSERT INTO external_links ${sql.insert({
        id: `xlink_${'3'.repeat(32)}`,
        projectId: project.projectId,
        taskId: quick.taskId,
        connectionId: null,
        product: 'github',
        kind: 'change',
        externalId: '7',
        ref: '7',
        key: '7',
        url: 'https://github.com/acme/app/pull/7',
        ...snapshotColumns({
          number: 7,
          title: 'v2',
          url: 'https://github.com/acme/app/pull/7',
          state: 'open',
          draft: false,
          words: {},
          repository: ['acme', 'app'],
        }),
        createdAt: at,
        updatedAt: at,
      })}`
      const card = yield* cardOnce(quick.taskId, (one) => one.kind === 'change')
      assert.strictEqual(yield* kindOnThread(), card.kind)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('is a change from its start when planned, and at work shows how big its branch is so far', () =>
    Effect.gen(function* () {
      const queries = yield* Queries
      const sessions = yield* Sessions
      const sql = yield* SqlClient.SqlClient
      const project = yield* open
      const looking = yield* planned(project.projectId, 'Look around', '[lead:wait]')
      const card = yield* cardOnce(looking.taskId, (one) => one.phase === 'running')
      assert.strictEqual(card.kind, 'change')
      assert.deepInclude((yield* queries.board(project.projectId)).tasks.find((task) => task.taskId === looking.taskId)?.changed, {
        files: 0,
      })
      // Its lead writes a file in its worktree: its size is read from git.
      const [workspace] = yield* sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${looking.taskId}`
      writeFileSync(join(workspace?.path ?? '', 'notes.md'), 'one\ntwo\n')
      // As a lead's edit comes: with its tool call, which is what tells what git says is worth reading again.
      const place = { projectId: project.projectId as ProjectId, threadId: looking.threadId }
      yield* addItem(place, 'tool_call', { title: 'Write notes.md', kind: 'edit', status: 'completed' }, { toolCallId: 'write-notes' })
      const board = yield* queries.board(project.projectId)
      assert.deepInclude(
        board.tasks.find((task) => task.taskId === looking.taskId),
        {
          kind: 'change',
          changed: { files: 1, add: 2, del: 0 },
        },
      )
      yield* sessions.stop(looking.threadId)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('shows what a plain task handed back while it waits: its report’s pictures and the files it named', () =>
    Effect.gen(function* () {
      const project = yield* open
      const question = yield* plain(project.projectId, 'Prototype the empty state', '[lead:finish]')
      yield* cardOnce(question.taskId, (card) => card.phase === 'ready')
      const place = { projectId: project.projectId as ProjectId, threadId: question.threadId }
      yield* addItem(place, 'agent_message', {
        text: 'Three pages.',
        pictures: [],
        files: [{ path: '/tmp/empty-state.html', how: 'wrote', mediaType: 'text/html', bytes: 300, title: null }],
      })
      yield* addItem(place, 'step_result', {
        step: 'implement',
        round: 0,
        summary: 'Three pages.',
        verdict: null,
        findings: [],
        evidence: [{ kind: 'screenshot', caption: 'The first', picture: picture('b'.repeat(64), 'one.png') }],
      })
      const card = yield* cardOnce(question.taskId, (one) => one.phase === 'ready')
      assert.deepStrictEqual(card.handed?.files, [{ path: '/tmp/empty-state.html', add: null }])
      assert.deepStrictEqual(
        card.handed?.pictures.map((one) => [one.digest, one.name]),
        [['b'.repeat(64), 'one.png']],
      )
    }).pipe(Effect.provide(withQueries())),
  )
})

describe('settling a task that isn’t a change', () => {
  it.live('moves nothing when seen: a finished plain task waits in Needs you until the person marks it done', () =>
    Effect.gen(function* () {
      const queries = yield* Queries
      const tasks = yield* Tasks
      const sql = yield* SqlClient.SqlClient
      const project = yield* open
      const question = yield* plain(project.projectId, 'Which partners still call v1?', '[lead:finish]')
      const change = yield* planned(project.projectId, 'Retry the checkout', '[lead:finish] [lead:edit]')
      const working = yield* planned(project.projectId, 'Hold the line', '[lead:wait]')
      yield* cardOnce(question.taskId, (card) => card.phase === 'ready')
      yield* cardOnce(change.taskId, (card) => card.phase === 'ready')
      yield* cardOnce(working.taskId, (card) => card.phase === 'running')

      // Opened, each is only marked seen: the finished plain task too, which stays in Needs you.
      for (const taskId of [question.taskId, change.taskId, working.taskId]) {
        yield* tasks.see({ taskId })
        const seen = yield* row(taskId)
        assert.deepInclude(seen, { state: 'open', settledAt: null })
        assert.isNotNull(seen.seenAt)
      }
      assert.strictEqual((yield* queries.card(question.taskId)).phase, 'ready')

      // Done settles nothing that is a change, or at work.
      assert.isFalse(yield* markDone(working.taskId))
      assert.isFalse(yield* markDone(change.taskId))
      assert.strictEqual((yield* row(change.taskId)).state, 'open')
      assert.strictEqual((yield* row(working.taskId)).state, 'open')

      // The person marks the plain task done: settled, recorded as theirs.
      assert.isTrue(yield* markDone(question.taskId))
      const done = yield* row(question.taskId)
      assert.strictEqual(done.state, 'done')
      assert.isNotNull(done.settledAt)
      assert.deepInclude(yield* queries.card(question.taskId), { phase: 'settled', kind: 'plain' })
      const [recorded] = yield* sql<{ payload: string }>`
        SELECT payload FROM record_events WHERE aggregate_id = ${question.taskId} AND type = 'task.done'`
      assert.deepStrictEqual(JSON.parse(recorded?.payload ?? '{}'), { marked: true })
      // Pressed again, nothing more happens.
      assert.isFalse(yield* markDone(question.taskId))
      yield* (yield* Sessions).stop(working.threadId)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('settles a plain task that built nothing while its round is under way, as its lead does at the person’s word', () =>
    Effect.gen(function* () {
      const project = yield* open
      const working = yield* plain(project.projectId, 'Which partners still call v1?', '[lead:wait]')
      yield* cardOnce(working.taskId, (card) => card.phase === 'running')
      assert.isTrue(yield* markDone(working.taskId))
      assert.strictEqual((yield* row(working.taskId)).state, 'done')
      yield* (yield* Sessions).stop(working.threadId)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live(
    'keeps any kind for later, a change ending on its branch as a prototype does and one held for Ship, but not one with its pull request open',
    () =>
      Effect.gen(function* () {
        const queries = yield* Queries
        const sql = yield* SqlClient.SqlClient
        const project = yield* open
        const sketch = yield* planned(project.projectId, 'Prototype the tabs', '[lead:finish] [lead:edit]')
        const opened = yield* planned(project.projectId, 'Retry the checkout', '[lead:finish] [lead:edit]')
        yield* cardOnce(sketch.taskId, (card) => card.phase === 'ready' && card.kind === 'change')
        yield* cardOnce(opened.taskId, (card) => card.phase === 'ready')
        const at = new Date().toISOString()
        yield* sql`INSERT INTO external_links ${sql.insert({
          id: `xlink_${'4'.repeat(32)}`,
          projectId: project.projectId,
          taskId: opened.taskId,
          connectionId: null,
          product: 'github',
          kind: 'change',
          externalId: '8',
          ref: '8',
          key: '8',
          url: 'https://github.com/acme/app/pull/8',
          ...snapshotColumns({ number: 8, title: 'Retry', url: 'https://github.com/acme/app/pull/8', state: 'open', draft: false }),
          createdAt: at,
          updatedAt: at,
        })}`
        // Its pull request open, it waits on that, on its host: refused, saying why, and not kept.
        const refused = yield* Effect.flip(keep(opened.taskId))
        assert.deepInclude(refused, { _tag: 'TaskRefused', why: 'pull_open' })
        // As the window gets it: the line its row says, rolled back.
        assert.deepInclude(
          words(refused, (id) => id),
          { reason: 'TaskRefused', message: 'Its pull request is open, so it waits there: merge or close it first.' },
        )
        assert.isNull((yield* row(opened.taskId)).keptAt)
        // Commits of it held for Ship, waiting to be accepted: kept all the same, held still, its Ship there when it opens.
        const [worktree] = yield* sql<{ id: string }>`SELECT id FROM workspaces WHERE task_id = ${sketch.taskId} LIMIT 1`
        assert.isDefined(worktree)
        yield* sql`UPDATE workspaces SET held_at = ${at} WHERE id = ${worktree!.id}`
        assert.isTrue(yield* keep(sketch.taskId))
        assert.deepInclude(yield* row(sketch.taskId), { state: 'open' })
        assert.strictEqual((yield* cardOnce(sketch.taskId, (card) => card.phase === 'kept')).kind, 'change')
        assert.isNotNull((yield* row(sketch.taskId)).keptAt)
        const [stillHeld] = yield* sql<{ heldAt: string | null }>`SELECT held_at FROM workspaces WHERE id = ${worktree!.id}`
        assert.strictEqual(stillHeld?.heldAt, at)
        // Kept already: pressed again, nothing more happens.
        assert.isFalse(yield* keep(sketch.taskId))
        assert.strictEqual((yield* queries.card(opened.taskId)).phase, 'ready')
        // A pull request of it opening after it was kept: it is ready again, to accept, not a kept row.
        yield* sql`INSERT INTO external_links ${sql.insert({
          id: `xlink_${'5'.repeat(32)}`,
          projectId: project.projectId,
          taskId: sketch.taskId,
          connectionId: null,
          product: 'github',
          kind: 'change',
          externalId: '9',
          ref: '9',
          key: '9',
          url: 'https://github.com/acme/app/pull/9',
          ...snapshotColumns({ number: 9, title: 'Tabs', url: 'https://github.com/acme/app/pull/9', state: 'open', draft: false }),
          createdAt: at,
          updatedAt: at,
        })}`
        assert.strictEqual((yield* cardOnce(sketch.taskId, (card) => card.phase !== 'kept')).phase, 'ready')
      }).pipe(Effect.provide(withQueries())),
  )

  it.live('keeps each card settled with one press, and whether its task went unopened since it came in (DEV-173)', () =>
    Effect.gen(function* () {
      const tasks = yield* Tasks
      const sql = yield* SqlClient.SqlClient
      const project = yield* open
      const unseen = yield* plain(project.projectId, 'Which partners still call v1?', '[lead:finish]')
      const seen = yield* plain(project.projectId, 'Which partners still call v2?', '[lead:finish]')
      yield* cardOnce(unseen.taskId, (card) => card.phase === 'ready')
      yield* cardOnce(seen.taskId, (card) => card.phase === 'ready')
      yield* tasks.see({ taskId: seen.taskId })
      yield* tasks.pressed({ taskId: unseen.taskId, action: 'done' })
      yield* tasks.pressed({ taskId: seen.taskId, action: 'keep' })
      // A call no task waits on, or one gone, isn't kept.
      yield* tasks.pressed({ attentionId: 'attn_none', action: 'allow' })
      const kept = yield* sql<{ taskId: string; projectId: string; action: string; unopened: number }>`
        SELECT task_id, project_id, action, unopened FROM one_press_settles ORDER BY pressed_at, rowid`
      assert.deepStrictEqual(kept, [
        { taskId: unseen.taskId, projectId: project.projectId, action: 'done', unopened: 1 },
        { taskId: seen.taskId, projectId: project.projectId, action: 'keep', unopened: 0 },
      ])
    }).pipe(Effect.provide(withQueries())),
  )

  it.effect(
    'stops what a finished task left running once it is done, and its agent: one that won’t is said, and it is done all the same',
    () => {
      const stopped: Array<string> = []
      let refusing = false
      let ignoring = false
      // How often it was asked to stop something while it never answers.
      let unanswered = 0
      const agent = {
        stoppedBackground: (id: string) => void stopped.push(id),
        refusesStop: () => refusing,
        ignoresStop: () => {
          if (ignoring) unanswered += 1
          return ignoring
        },
      }
      return Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const sessions = yield* Sessions
        const project = yield* open
        const serving = (title: string) =>
          Effect.gen(function* () {
            const served = yield* plain(project.projectId, title, 'Serve it. [lead:serve] [lead:finish]')
            yield* cardOnce(served.taskId, (card) => card.phase === 'ready')
            yield* until(
              Effect.map(sessions.running(served.threadId), (session) =>
                Option.match(session, { onNone: () => [], onSome: (one) => one.background.filter((left) => left.ended === null) }),
              ),
              (left) => left.length === 1,
            )
            return served
          })
        const gone = (threadId: string) =>
          until(
            Effect.map(sessions.running(threadId), (running) => (Option.isNone(running) ? [true] : [])),
            (none) => none.length === 1,
          )
        const said = (threadId: string) =>
          Effect.map(sql<{ content: string }>`SELECT content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'notice'`, (rows) =>
            rows
              .flatMap((one) => (JSON.parse(one.content) as { title?: string }).title ?? [])
              .filter((title) => title.startsWith('Couldn’t stop')),
          )

        // Done, its page stops, and then its lead: nothing is said.
        const served = yield* serving('Sketch the settings page')
        assert.isTrue(yield* markDone(served.taskId))
        assert.strictEqual((yield* row(served.taskId)).state, 'done')
        yield* gone(served.threadId)
        assert.lengthOf(stopped, 1)
        assert.deepStrictEqual(yield* said(served.threadId), [])

        // Its agent won't stop the page, or never answers: done at once all the same, its lead stops, and the thread says so.
        for (const [title, wont] of [
          ['Sketch the billing page', () => (refusing = true)],
          ['Sketch the profile page', () => (ignoring = true)],
        ] as const) {
          const one = yield* serving(title)
          wont()
          assert.isTrue(yield* markDone(one.taskId))
          assert.strictEqual((yield* row(one.taskId)).state, 'done')
          if (ignoring) {
            // Never answered, settling waits out the time its agent is given, on the test's clock.
            yield* until(
              Effect.sync(() => unanswered),
              (asked) => asked > 0,
            )
            yield* TestClock.adjust(SETTLED_STOPS_WITHIN)
          }
          yield* gone(one.threadId)
          const line = yield* until(said(one.threadId), (lines) => lines.length > 0)
          assert.lengthOf(line, 1)
          refusing = ignoring = false
        }
        assert.lengthOf(stopped, 1)
      }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', agent)))), onTestClock)
    },
  )

  it.live('is its lead’s to do when the person says so: done, kept for later or discarded, never a change', () =>
    Effect.gen(function* () {
      const tasks = yield* Tasks
      const sessions = yield* Sessions
      const project = yield* open
      const question = yield* plain(project.projectId, 'Which partners still call v1?', '[lead:finish]')
      const sketch = yield* plain(project.projectId, 'Sketch the settings', '[lead:finish]')
      const change = yield* planned(project.projectId, 'Retry the checkout', '[lead:finish] [lead:edit]')
      for (const task of [question, sketch, change]) yield* cardOnce(task.taskId, (card) => card.phase === 'ready')
      const write = (task: { readonly taskId: string; readonly threadId: string }, body: string) =>
        Effect.gen(function* () {
          yield* tasks.bringBack(task.taskId)
          yield* sessions.send({
            envelope: yield* Runtime.envelope('thread.send', { threadId: task.threadId, body }),
            threadId: task.threadId,
            body,
          })
        })

      // Told to keep it, its lead keeps it for later; told it is done, settles it, in the turn the person's words began: what it
      // answers with that leaves nothing to read in Needs you.
      yield* write(question, 'Keep this for later. [lead:task-keep]')
      yield* cardOnce(question.taskId, (card) => card.phase === 'kept')
      yield* write(question, 'Mark this as done. [lead:task-done]')
      yield* cardOnce(question.taskId, (card) => card.phase === 'settled')
      assert.strictEqual((yield* row(question.taskId)).state, 'done')
      // Told to discard it, it is abandoned as the lead's turn ends.
      yield* write(sketch, 'Drop it. [lead:task-discard]')
      yield* until(
        Effect.map(row(sketch.taskId), (task) => [task]),
        ([task]) => task?.state === 'abandoned',
      )
      // A change isn't its lead's to settle: it stays, ready to accept.
      yield* write(change, 'Mark this as done. [lead:task-done]')
      yield* cardOnce(change.taskId, (card) => card.phase === 'ready')
      assert.strictEqual((yield* row(change.taskId)).state, 'open')
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('ends a turn after Done, or after Keep for later, in Needs you, never straight back in Settled', () => {
    const lead = holds()
    return Effect.gen(function* () {
      const tasks = yield* Tasks
      const sessions = yield* Sessions
      const sql = yield* SqlClient.SqlClient
      const project = yield* open
      const question = yield* plain(project.projectId, 'Which partners still call v1?', '[lead:finish]')
      const sketch = yield* plain(project.projectId, 'Sketch the settings', '[lead:finish]')
      for (const task of [question, sketch]) yield* cardOnce(task.taskId, (card) => card.phase === 'ready')
      // What the window does as the person writes to it: with no agent on the thread, as once the task is done, it starts its lead.
      const write = (task: { readonly taskId: string; readonly threadId: string }, body: string) =>
        Effect.gen(function* () {
          yield* tasks.bringBack(task.taskId)
          const held = Option.isSome(yield* sessions.running(task.threadId))
          yield* sessions.send({
            envelope: yield* Runtime.envelope('thread.send', { threadId: task.threadId, body }),
            threadId: task.threadId,
            body,
          })
          if (!held) yield* sessions.startLast(task.threadId)
        })
      const rounds = (taskId: string) =>
        Effect.map(sql<{ n: number }>`SELECT count(*) AS n FROM runs WHERE task_id = ${taskId} AND plan_id IS NULL`, (rows) => rows[0]?.n)

      // Done, then written to: its lead answers in a turn, not a round. The task stays done, and its answer waits in Needs you.
      assert.isTrue(yield* markDone(question.taskId))
      const done = yield* row(question.taskId)
      // Settled, its lead stops.
      yield* until(
        Effect.map(sessions.running(question.threadId), (running) => (Option.isNone(running) ? [true] : [])),
        (gone) => gone.length === 1,
      )
      yield* write(question, 'And the v2 ones? [lead:slowly]')
      yield* cardOnce(question.taskId, (card) => card.phase === 'running')
      lead.open('[lead:slowly]')
      yield* cardOnce(question.taskId, (card) => card.phase === 'ready' && card.replied !== undefined)
      assert.deepInclude(yield* row(question.taskId), { state: 'done', settledAt: done.settledAt })
      assert.strictEqual(yield* rounds(question.taskId), 0)
      // Done again, it is read and settled, where it was.
      assert.isTrue(yield* markDone(question.taskId))
      yield* cardOnce(question.taskId, (card) => card.phase === 'settled')

      // Kept for later, then written to: it is back, and its turn ends in Needs you too.
      assert.isTrue(yield* keep(sketch.taskId))
      yield* cardOnce(sketch.taskId, (card) => card.phase === 'kept')
      yield* write(sketch, 'And the v3 ones?')
      const back = yield* cardOnce(sketch.taskId, (card) => card.phase === 'ready' && card.replied !== undefined)
      assert.isUndefined(back.keptAt)
      assert.strictEqual((yield* row(sketch.taskId)).state, 'open')
      assert.strictEqual(yield* rounds(sketch.taskId), 0)
    }).pipe(Effect.provide(withQueries({ holds: lead })))
  })
})
