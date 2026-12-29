import { execFileSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { makeFakeService } from '@althar/connectors/testing'
import { Ids, newId, type ProjectId } from '@althar/domain'
import { identify } from '@althar/testing'
import { readClock } from '@althar/testing/effect'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer, Logger, Tracer } from 'effect'
import { SqlClient } from 'effect/sql'

import { snapshotColumns } from '../../../src/store/records/linkSnapshots'
import { Changes } from '../../../src/workflow/changes/changes'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Setups } from '../../../src/workspace/launches/setups'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import { retitleTask } from '../../../src/store/threads/taskTitle'
import { addItem } from '../../../src/store/threads/threads'
import { boardProjections } from '../../../src/read/queries/boardProjections'
import { ask, cards, connect, tipOf } from '../../support/changesSupport'
import { fakeConnectors, HOST, hosted, late, repository, runtime, settle, until } from '../../support/support'

/*
 * A board's cards are kept between reads until their task moves (read/queries/queries.ts):
 * a read after one task changed works out that card alone, as the card
 * watcher worked it out already, or the read itself where it is ahead of
 * the watcher; and no read gives out a card older than what it has seen of
 * the store, nor one whose moment, by its time, is over, nor, in its task's
 * thread, one that says otherwise than the pull requests read beside it.
 */

/** The statement a board reads its tasks with, once a read. */
const BOARD_ROWS = 'SELECT k.id, k.state, k.created_at, k.settled_at, k.kept_at, w.path AS worktree'

/** The statement the watcher reads a task that moved with. */
const WATCHED_ROW = 'SELECT id, project_id, state, created_at, settled_at, kept_at FROM tasks WHERE id ='
const SETTLED_AT = '2026-12-01T09:02:00.000Z'

/** Each card worked out, as its span says: its task, and whether it was kept, or why not; and how many boards were read. */
const cardsWorkedOut = () => {
  const seen: Array<{ readonly taskId: string; readonly kept: boolean; readonly unsure: string | undefined }> = []
  let boards = 0
  const tracer = Tracer.make({
    span(options) {
      const span = new Tracer.NativeSpan(options)
      const end = span.end.bind(span)
      span.end = (endTime, exit) => {
        end(endTime, exit)
        const text = span.attributes.get('db.query.text')
        if (typeof text === 'string' && text.includes(BOARD_ROWS)) boards += 1
        if (span.name !== 'Queries.card') return
        const unsure = span.attributes.get('unsure')
        seen.push({
          taskId: String(span.attributes.get('taskId')),
          kept: span.attributes.get('kept') === true,
          unsure: typeof unsure === 'string' ? unsure : undefined,
        })
      }
      return span
    },
  })
  return {
    layer: Layer.succeed(Tracer.Tracer, tracer),
    /** What was worked out since it was last asked. */
    since: () => seen.splice(0),
    /** How many boards were read since it was last asked. */
    boards: () => {
      const read = boards
      boards = 0
      return read
    },
  }
}

/** The runtime, keeping cards an hour at most; a task between agents a minute after its last went, which is less. */
const keeping = Queries.layer.pipe(
  Layer.provideMerge(runtime(':memory:', {}, { keptFor: Duration.hours(1), betweenAgents: Duration.minutes(1) })),
)

/** A project with tasks of these titles, nothing begun of any: each its id and its thread's. */
const tasks = (...titles: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const made = yield* Effect.forEach(titles, (title) =>
      Effect.flatMap(Runtime.envelope('task.create', { title }), (envelope) =>
        projects.createTask({ envelope, projectId: project.projectId, title, plain: true }),
      ),
    )
    // Their worktrees set up, as they are as they are made: nothing moves them after.
    const setups = yield* Setups
    yield* Effect.forEach(made, (one) => setups.ready(one.taskId))
    return { projectId: project.projectId, made }
  })

/** Waits for the card watcher to have said each task's card, since `from`: what was recorded of them is worked out. */
const watched = (from: number, taskIds: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    yield* until(
      queries.changesSince(from, 1000),
      (changes) => taskIds.every((taskId) => changes.some((change) => change.aggregateType === 'card' && change.aggregateId === taskId)),
      'the watcher to say each card',
    )
  })

/** Waits until nothing moves a board's cards any more, their worktrees made: a read of it works none of them out. */
const quiet = (projectId: string, traced: ReturnType<typeof cardsWorkedOut>) =>
  until(
    Effect.gen(function* () {
      traced.since()
      yield* (yield* Queries).board(projectId)
      return traced.since()
    }),
    (worked) => worked.length === 0,
    'the cards to be kept',
  )

/** A change its lead is at work on, with no pull request yet: its card says how big its branch is so far, from git. */
const atWork = (traced: ReturnType<typeof cardsWorkedOut>) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const projects = yield* Projects
    const plans = yield* Plans
    const actor = (yield* Instance).personId
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const projectId = project.projectId
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId,
      title: 'Add a retry',
      description: '[lead:wait]',
      draft: true,
    })
    const planId = yield* plans.propose({
      projectId: projectId as ProjectId,
      taskId: task.taskId,
      steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
      reason: null,
      actorId: actor,
    })
    yield* plans.start(planId, actor)
    const cardOf = Effect.map(queries.board(projectId), (board) => board.tasks.find((one) => one.taskId === task.taskId))
    yield* until(cardOf, (card) => card?.phase === 'running' && card.changed !== null, 'its lead at work')
    yield* quiet(projectId, traced)
    return { projectId, taskId: task.taskId, cardOf }
  })

const titleIn = (board: { readonly tasks: ReadonlyArray<{ readonly taskId: string; readonly title: string }> }, taskId: string) =>
  board.tasks.find((task) => task.taskId === taskId)?.title

describe('a board read after one task moved', () => {
  it.live('shows durable facts for unusable projections and bounds the saved-card cache', () =>
    Effect.gen(function* () {
      const queries = yield* Queries
      const { projectId } = yield* tasks('Add a retry')
      const [card] = (yield* queries.board(projectId)).tasks
      assert.isDefined(card)
      const projections = yield* boardProjections
      const { taskId: id, state, createdAt, settledAt } = card!
      const row = { id, state, createdAt, settledAt, view: JSON.stringify([card]) }
      const facts = [{ ...card!, title: 'Durable facts' }]
      const fallback = Effect.succeed(facts)
      assert.strictEqual(yield* projections.read({ ...row, view: null }, fallback), facts)
      assert.strictEqual(yield* projections.read({ ...row, view: '{}' }, fallback), facts)
      assert.strictEqual(yield* projections.read({ ...row, state: 'done' }, fallback), facts)
      assert.strictEqual(yield* projections.read({ ...row, settledAt: '2026-10-05T12:00:00Z' }, fallback), facts)
      // Kept for later since the card was saved, or brought back since one saved kept: its state and settling the same, but
      // the card it saved no longer stands (Keep for later's read after its answer).
      const keptAt = '2026-10-05T12:00:00Z'
      assert.strictEqual(yield* projections.read({ ...row, keptAt }, fallback), facts)
      const keptView = JSON.stringify([{ ...card!, phase: 'kept', keptAt }])
      assert.strictEqual(yield* projections.read({ ...row, view: keptView, keptAt: null }, fallback), facts)
      assert.strictEqual((yield* projections.read({ ...row, view: keptView, keptAt }, fallback))[0]?.phase, 'kept')
      // Saved as it read after a pull request of it opened, kept still: ready, and it stands, by when it was kept.
      const openedView = JSON.stringify([{ ...card!, phase: 'ready', keptAt }])
      assert.strictEqual((yield* projections.read({ ...row, view: openedView, keptAt }, fallback))[0]?.phase, 'ready')
      assert.deepEqual(projections.pending(10), [id])

      const saved = yield* projections.read(row, fallback)
      assert.deepEqual(saved, [card])
      assert.strictEqual(yield* projections.read(row, fallback), saved)
      yield* projections.checked(id)
      for (let index = 0; index < 1_000; index += 1) {
        const other = `task-${index}`
        yield* projections.read({ ...row, id: other, view: JSON.stringify([{ ...card, taskId: other }]) }, fallback)
        yield* projections.checked(other)
      }
      assert.deepEqual(projections.pending(10), [])
      const reread = yield* projections.read(row, fallback)
      assert.deepEqual(reread, [card])
      assert.notStrictEqual(reread, saved)
      assert.deepEqual(projections.pending(10), [id])
    }).pipe(Effect.provide(keeping)),
  )

  it.live('looks at a card a screen shows of a task at work first, then one that is either, then the rest as they were asked for', () =>
    Effect.gen(function* () {
      const projections = yield* boardProjections
      const row = (id: string) => ({ id, state: 'open', createdAt: '', settledAt: null })
      yield* projections.movedSince(['quiet', 'working'])
      for (const id of ['shown', 'shown and working', 'quiet too'])
        yield* projections.read(row(id), Effect.succeed([]), id.startsWith('shown'))
      const pressing = (id: string) => id.endsWith('working')
      const order = Array.from({ length: 6 }, () => projections.next(pressing))
      assert.deepEqual(order, ['shown and working', 'working', 'shown', 'quiet', 'quiet too', undefined])
    }),
  )

  it.live('serves completed projections and publishes a replacement when one task changes', () => {
    const traced = cardsWorkedOut()
    return Effect.gen(function* () {
      const queries = yield* Queries
      const started = yield* queries.cursor
      const { projectId, made } = yield* tasks('First task', 'Second task')
      const first = made[0]!.taskId
      yield* watched(
        started,
        made.map((task) => task.taskId),
      )
      yield* quiet(projectId, traced)
      traced.since()
      assert.strictEqual(titleIn(yield* queries.board(projectId, true), first), 'First task')
      yield* queries.home(undefined, undefined, true)
      assert.deepStrictEqual(traced.since(), [])

      const before = yield* queries.cursor
      yield* retitleTask({ envelope: yield* Runtime.envelope('task.retitle', {}), taskId: first, title: 'Renamed' })
      yield* watched(before, [first])
      traced.since()
      assert.strictEqual(titleIn(yield* queries.board(projectId, true), first), 'Renamed')
      assert.deepStrictEqual(traced.since(), [])
    }).pipe(Effect.provide(keeping), Effect.provide(traced.layer))
  })

  it.live('works out that card alone, and none as the watcher has it already', () => {
    const traced = cardsWorkedOut()
    return Effect.gen(function* () {
      const queries = yield* Queries
      const from = yield* queries.cursor
      const { projectId, made } = yield* tasks('Add a retry', 'Cache the config', 'Tidy the docs')
      const ids = made.map((one) => one.taskId)
      yield* watched(from, ids)
      assert.sameMembers(
        (yield* queries.board(projectId)).tasks.map((task) => task.taskId),
        ids,
      )
      // Each card worked out is kept: once nothing moves them, nothing is worked out however often they are read.
      yield* quiet(projectId, traced)
      yield* queries.board(projectId)
      yield* queries.home()
      yield* queries.coordinator(projectId)
      assert.deepStrictEqual(traced.since(), [])

      // One task moves: its card alone is worked out, by the watcher or the read, and the board says so.
      const moved = ids[1] ?? ''
      const before = yield* queries.cursor
      yield* retitleTask({ envelope: yield* Runtime.envelope('task.retitle', {}), taskId: moved, title: 'Cache the config, renamed' })
      const after = yield* queries.board(projectId)
      assert.strictEqual(titleIn(after, moved), 'Cache the config, renamed')
      yield* watched(before, [moved])
      const worked = traced.since()
      assert.isAbove(worked.length, 0)
      assert.deepStrictEqual([...new Set(worked.map((one) => one.taskId))], [moved])
      assert.isTrue(worked.every((one) => one.kept))
      // The watcher has it: the window reading again on what it said works nothing out.
      yield* queries.board(projectId)
      yield* queries.home()
      assert.deepStrictEqual(traced.since(), [])
    }).pipe(Effect.provide(keeping), Effect.provide(traced.layer))
  })
})

describe('the card watcher, settled for', () => {
  it.live('has said a task’s card changed by the time the runtime settles after it moved, however late its round begins', () =>
    Effect.gen(function* () {
      const queries = yield* Queries
      const from = yield* queries.cursor
      const { made } = yield* tasks('First task')
      const first = made[0]!.taskId
      yield* watched(from, [first])
      yield* settle()
      yield* late()
      const before = yield* queries.cursor
      yield* retitleTask({ envelope: yield* Runtime.envelope('task.retitle', {}), taskId: first, title: 'Renamed' })
      yield* settle()
      assert.isTrue(
        (yield* queries.changesSince(before, 1000)).some((change) => change.aggregateType === 'card' && change.aggregateId === first),
        'the watcher said its card changed',
      )
    }).pipe(Effect.scoped, Effect.provide(keeping)),
  )
})

describe('a board read while the same one is under way', () => {
  it.live('waits for it, where nothing was written since it began', () => {
    const traced = cardsWorkedOut()
    return Effect.gen(function* () {
      const queries = yield* Queries
      // A card that stands on git, which is looked at again as it is read: each read waits for the disk a moment.
      const { projectId } = yield* atWork(traced)
      traced.boards()
      // Three windows read it on the same change: it is read once, and each has it.
      const read = yield* Effect.all([queries.board(projectId), queries.board(projectId), queries.board(projectId)], {
        concurrency: 'unbounded',
      })
      assert.strictEqual(traced.boards(), 1)
      assert.deepStrictEqual(read[1], read[0])
      assert.deepStrictEqual(read[2], read[0])
      // Once it has answered, a read is its own.
      yield* queries.board(projectId)
      yield* queries.board(projectId)
      assert.strictEqual(traced.boards(), 2)
    }).pipe(Effect.provide(keeping), Effect.provide(traced.layer))
  })
})

describe('a board read far behind the feed', () => {
  it.live('gives out no kept card until the feed is read, and waits on none of it', () => {
    const traced = cardsWorkedOut()
    return Effect.gen(function* () {
      const queries = yield* Queries
      const sql = yield* SqlClient.SqlClient
      const from = yield* queries.cursor
      const { projectId, made } = yield* tasks('Add a retry')
      const taskId = made[0]?.taskId ?? ''
      yield* watched(from, [taskId])
      yield* quiet(projectId, traced)
      // A store's history the watcher hasn't read yet, as at a first launch: far more than a read reads on its way.
      yield* sql.unsafe(
        `WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 2000)
         INSERT INTO change_log (project_id, aggregate_type, aggregate_id, aggregate_revision, changed_at)
         SELECT NULL, 'setting', 'set_' || printf('%032x', i), 1, '2026-10-01T09:00:00.000Z' FROM n`,
      )
      // Its card is worked out afresh, as nothing it waited for says whether one kept still holds.
      assert.strictEqual(titleIn(yield* queries.board(projectId), taskId), 'Add a retry')
      assert.deepStrictEqual(
        traced.since().map((one) => one.taskId),
        [taskId],
      )
      // Once the watcher has read it, cards are kept again.
      const before = yield* queries.cursor
      yield* retitleTask({ envelope: yield* Runtime.envelope('task.retitle', {}), taskId, title: 'Add a retry, renamed' })
      yield* watched(before, [taskId])
      traced.since()
      assert.strictEqual(titleIn(yield* queries.board(projectId), taskId), 'Add a retry, renamed')
      assert.deepStrictEqual(traced.since(), [])
    }).pipe(Effect.provide(keeping), Effect.provide(traced.layer))
  })
})

describe('a kept card', () => {
  it.live('is never older than what its read has seen of the store, ahead of the watcher or not', () =>
    Effect.gen(function* () {
      const queries = yield* Queries
      const from = yield* queries.cursor
      const { projectId, made } = yield* tasks('Add a retry')
      const taskId = made[0]?.taskId ?? ''
      yield* watched(from, [taskId])
      assert.strictEqual(titleIn(yield* queries.board(projectId), taskId), 'Add a retry')
      // Read as soon as it is renamed: whoever works it out, every read after the rename says the new name.
      for (const title of ['Add a retry, once', 'Add a retry, twice']) {
        yield* retitleTask({ envelope: yield* Runtime.envelope('task.retitle', {}), taskId, title })
        assert.strictEqual(titleIn(yield* queries.board(projectId), taskId), title)
        assert.strictEqual(titleIn(yield* queries.home(), taskId), title)
        assert.strictEqual((yield* queries.card(taskId)).title, title)
      }
    }).pipe(Effect.provide(keeping)),
  )

  it.live('is no older than its task where that settles between the watcher’s read of the task and of its card', () => {
    const file = join(mkdtempSync(join(tmpdir(), 'althar-kept-')), 'althar.sqlite')
    /** The task to settle, once, as soon as the watcher has read its row. */
    let settles: string | undefined
    const tracer = Tracer.make({
      span(options) {
        const span = new Tracer.NativeSpan(options)
        const end = span.end.bind(span)
        span.end = (endTime, exit) => {
          end(endTime, exit)
          const text = span.attributes.get('db.query.text')
          if (settles === undefined || typeof text !== 'string' || !text.includes(WATCHED_ROW)) return
          const store = new DatabaseSync(file, { timeout: 5_000 })
          store.exec('BEGIN IMMEDIATE')
          store.prepare(`UPDATE tasks SET state = 'done', settled_at = ? WHERE id = ?`).run(SETTLED_AT, settles)
          store
            .prepare(
              `INSERT INTO change_log (project_id, aggregate_type, aggregate_id, aggregate_revision, changed_at)
              SELECT project_id, 'task', id, 1000, ? FROM tasks WHERE id = ?`,
            )
            .run(SETTLED_AT, settles)
          store.exec('COMMIT')
          store.close()
          settles = undefined
        }
        return span
      },
    })
    return Effect.gen(function* () {
      const queries = yield* Queries
      const from = yield* queries.cursor
      const { projectId, made } = yield* tasks('Add a retry', 'Tidy the docs')
      const [first, second] = made.map((one) => one.taskId)
      yield* watched(from, [first!, second!])
      yield* settle()
      settles = first!
      yield* retitleTask({ envelope: yield* Runtime.envelope('task.retitle', {}), taskId: first!, title: 'Add a retry, again' })
      yield* until(
        Effect.sync(() => settles),
        (left) => left === undefined,
        'the watcher to read the task',
      )
      // The other's change is what tells the watcher of what was recorded beside it.
      yield* retitleTask({ envelope: yield* Runtime.envelope('task.retitle', {}), taskId: second!, title: 'Tidy the docs, again' })
      yield* settle()
      const card = (yield* queries.board(projectId)).tasks.find((one) => one.taskId === first)
      assert.deepStrictEqual([card?.phase, card?.state, card?.settledAt], ['settled', 'done', SETTLED_AT])
    }).pipe(
      Effect.scoped,
      Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(file, {}, { keptFor: Duration.hours(1) })))),
      Effect.provideService(Tracer.Tracer, tracer),
    )
  })

  it.live('is worked out again once the time it read says otherwise, with nothing recorded', () => {
    const traced = cardsWorkedOut()
    return Effect.gen(function* () {
      const queries = yield* Queries
      const sql = yield* SqlClient.SqlClient
      const from = yield* queries.cursor
      const { projectId, made } = yield* tasks('Add a retry')
      const task = made[0] ?? { taskId: '', threadId: '' }
      yield* watched(from, [task.taskId])
      yield* quiet(projectId, traced)
      // Its agent went just now, with nothing that says why: it is under way a moment, as the next is on its way.
      const clock = yield* readClock
      const now = yield* clock.run(Effect.clockWith((one) => Effect.sync(() => one.currentTimeMillisUnsafe())))
      yield* sql`INSERT INTO provider_sessions ${sql.insert({
        id: yield* newId(Ids.providerSession),
        projectId,
        threadId: task.threadId,
        agentId: 'codex',
        state: 'completed',
        startedAt: new Date(now - 60_000).toISOString(),
        endedAt: new Date(now).toISOString(),
      })}`
      yield* retitleTask({ envelope: yield* Runtime.envelope('task.retitle', {}), taskId: task.taskId, title: 'Add a retry, again' })
      const phaseOf = Effect.map(
        clock.run(queries.board(projectId)),
        (board) => board.tasks.find((one) => one.taskId === task.taskId)?.phase,
      )
      assert.strictEqual(yield* phaseOf, 'running')
      traced.since()
      assert.strictEqual(yield* phaseOf, 'running')
      assert.deepStrictEqual(traced.since(), [])
      // That moment over, nothing else moved: the read works its card out again, and it is the person's.
      yield* clock.advance(Duration.seconds(61))
      assert.strictEqual(yield* phaseOf, 'stopped')
      assert.deepStrictEqual(
        traced.since().map((one) => one.taskId),
        [task.taskId],
      )
    }).pipe(Effect.provide(keeping), Effect.provide(traced.layer))
  })

  it.live('is worked out again once git says otherwise, with nothing recorded, as a commit made by hand', () => {
    const traced = cardsWorkedOut()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { taskId, cardOf } = yield* atWork(traced)
      assert.deepStrictEqual((yield* cardOf)?.changed, { files: 0, add: 0, del: 0 })
      // Committed by hand in its worktree, which no change says: the next read works its card out again, and says so.
      const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${taskId}`
      const worktree = folder?.path ?? ''
      writeFileSync(join(worktree, 'retry.ts'), 'retry\n')
      const git = (...args: Array<string>) =>
        execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd: worktree })
      git('add', '.')
      git('commit', '-q', '-m', 'Write retry.ts')
      assert.deepStrictEqual((yield* cardOf)?.changed, { files: 1, add: 1, del: 0 })
      assert.deepStrictEqual(
        traced.since().map((one) => [one.taskId, one.kept]),
        [[taskId, true]],
      )
    }).pipe(Effect.provide(keeping), Effect.provide(traced.layer))
  })

  it.live('is worked out again where its thread reads its pull request otherwise, as one read past where the read stands', () => {
    const traced = cardsWorkedOut()
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare, headOf: tipOf(bare) })
    github.addRepository(['meridian', 'api'])
    identify(working, 'Fake', 'fake@althar.test')
    return Effect.gen(function* () {
      const queries = yield* Queries
      const sql = yield* SqlClient.SqlClient
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]')
      const [made] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0].change !== null, 'its pull request')
      const { taskId, threadId } = made ?? { taskId: '', threadId: '' }
      /** Its thread's head: where its card says it stands, and its pull request's checks, as the thread read them. */
      const head = Effect.map(queries.thread(threadId, { limit: 0 }), ({ task }) => ({
        phase: task.phase,
        step: task.step,
        checks: task.changes?.at(-1)?.checks?.outcome ?? null,
      }))
      // Its checks run, then pass, as its host says each time Althar looks.
      github.setChecks(1, [{ name: 'test', state: 'running' }])
      yield* (yield* Changes).refresh(taskId)
      yield* until(head, (now) => now.step === 'checks_running', 'its checks running')
      const [running] = yield* sql<{ snapshot: string }>`SELECT snapshot FROM external_links WHERE task_id = ${taskId} AND kind = 'change'`
      github.setChecks(1, [{ name: 'test', state: 'passed' }])
      yield* (yield* Changes).refresh(taskId)
      yield* until(head, (now) => now.phase === 'ready' && now.checks === 'passed', 'its checks passed')
      yield* settle()
      yield* until(
        Effect.gen(function* () {
          traced.since()
          yield* head
          return traced.since()
        }),
        (worked) => worked.length === 0,
        'its card to be kept',
      )
      // They run again, written as a read of its thread reads: after where it stands, so no change up to there says so, and
      // before it reads its pull request. Here, with nothing recorded. Its head says what its pull request does, its card
      // worked out again.
      yield* sql`UPDATE external_links SET ${sql.update(snapshotColumns(JSON.parse(running?.snapshot ?? '') as object))} WHERE task_id = ${taskId} AND kind = 'change'`
      assert.deepStrictEqual(yield* head, { phase: 'running', step: 'checks_running', checks: 'running' })
      assert.deepStrictEqual(
        traced.since().map((one) => [one.taskId, one.kept]),
        [[taskId, true]],
      )
      // Read again, with nothing moved, it is kept.
      assert.deepStrictEqual(yield* head, { phase: 'running', step: 'checks_running', checks: 'running' })
      assert.deepStrictEqual(traced.since(), [])
    }).pipe(
      Effect.provide(
        Queries.layer.pipe(
          Layer.provideMerge(
            // Its pull request is listened to only as the test asks: nothing reads its host again by itself.
            runtime(':memory:', {}, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1), keptFor: Duration.hours(1) }),
          ),
        ),
      ),
      Effect.provide(traced.layer),
    )
  })

  it.live('is worked out again as the person reads the reply that kept it in Needs you', () => {
    const traced = cardsWorkedOut()
    return Effect.gen(function* () {
      const queries = yield* Queries
      const sql = yield* SqlClient.SqlClient
      const from = yield* queries.cursor
      const { projectId, made } = yield* tasks('Add a retry')
      const task = made[0] ?? { taskId: '', threadId: '' }
      yield* watched(from, [task.taskId])
      // Its lead answered in a turn the person hasn't seen: its card waits in Needs you with the reply.
      const at = new Date().toISOString()
      const sessionId = yield* newId(Ids.providerSession)
      const deliveryId = yield* newId(Ids.turnDelivery)
      yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: sessionId, projectId, threadId: task.threadId, agentId: 'codex', state: 'completed', startedAt: at, endedAt: at })}`
      yield* sql`INSERT INTO turn_deliveries ${sql.insert({
        id: deliveryId,
        projectId,
        threadId: task.threadId,
        providerSessionId: sessionId,
        controllerGeneration: 1,
        state: 'completed',
        requestedAt: at,
        deliveredAt: at,
        endedAt: at,
        origin: 'person',
        heads: '{}',
      })}`
      yield* addItem({ projectId: projectId as ProjectId, threadId: task.threadId, sessionId, deliveryId }, 'agent_message', {
        text: 'Done.',
      })
      const cardOf = Effect.map(queries.board(projectId), (board) => board.tasks.find((one) => one.taskId === task.taskId))
      yield* until(cardOf, (card) => card?.replied !== undefined, 'its reply waiting')
      yield* quiet(projectId, traced)
      // Seen, which is no change of its own: its card is read again, and the reply waits no more.
      yield* (yield* Tasks).see({ taskId: task.taskId })
      assert.isUndefined((yield* cardOf)?.replied)
    }).pipe(Effect.provide(keeping), Effect.provide(traced.layer))
  })
})

/** Something of a task's thread the store can't read, as a row written otherwise: its card fails each time it is worked out. */
const unreadable = (taskId: string, projectId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [thread] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${taskId} AND kind = 'task'`
    const [next] = yield* sql<{ sequence: number }>`
      SELECT coalesce(max(sequence), 0) + 1 AS sequence FROM thread_items WHERE thread_id = ${thread?.id ?? ''}`
    const id = yield* newId(Ids.threadItem)
    yield* sql`PRAGMA ignore_check_constraints = ON`
    yield* sql`INSERT INTO thread_items ${sql.insert({
      id,
      projectId,
      threadId: thread?.id ?? '',
      sequence: next?.sequence ?? 1,
      kind: 'setup',
      content: 'Not what it should be.',
      createdAt: new Date().toISOString(),
    })}`
    yield* sql`PRAGMA ignore_check_constraints = OFF`
    return id
  })

/** What was warned of, with when. */
const warnings = () => {
  const warned: Array<{ readonly line: string; readonly at: number }> = []
  const logger = Logger.make(({ logLevel, message }) => {
    if (logLevel === 'Warn') warned.push({ line: String(Array.isArray(message) ? message[0] : message), at: Date.now() })
  })
  return { warned, layer: Logger.layer([logger]) }
}

describe('a card that can’t be worked out', () => {
  it.live('holds back no other card’s change, is said in the log once, and is tried again in a while', () => {
    const { warned, layer } = warnings()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const queries = yield* Queries
      const from = yield* queries.cursor
      const { projectId, made } = yield* tasks('Fails', 'Goes on')
      const [failing, other] = made.map((one) => one.taskId)
      if (failing === undefined || other === undefined) return assert.fail('no tasks')
      yield* watched(from, [failing, other])
      const row = yield* unreadable(failing, projectId)
      // Both move, again and again: the other's card is said each time.
      for (const round of [1, 2, 3]) {
        const before = yield* queries.cursor
        yield* retitleTask({ envelope: yield* Runtime.envelope('task.retitle', {}), taskId: failing, title: `Fails, ${round}` })
        yield* retitleTask({ envelope: yield* Runtime.envelope('task.retitle', {}), taskId: other, title: `Goes on, ${round}` })
        yield* watched(before, [other])
      }
      assert.deepStrictEqual(
        warned.map((one) => one.line).filter((line) => line.startsWith('Could not work out')),
        ['Could not work out a task’s card: it is tried again in a while'],
      )
      // Read as it should be again, it is tried again once its wait is over, though nothing else moves, and said.
      const before = yield* queries.cursor
      yield* sql`DELETE FROM thread_items WHERE id = ${row}`
      yield* watched(before, [failing])
      assert.strictEqual(titleIn(yield* queries.board(projectId), failing), 'Fails, 3')
    }).pipe(Effect.provide(keeping), Effect.provide(layer))
  })

  it.live('waits before trying it again where the round fails before any card, as where the feed can’t be read', () => {
    const { warned, layer } = warnings()
    const rounds = () => warned.filter((one) => one.line.startsWith('Could not work out the cards that changed'))
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const queries = yield* Queries
      const from = yield* queries.cursor
      const { projectId, made } = yield* tasks('Fails')
      const failing = made[0]?.taskId ?? assert.fail('no task')
      yield* watched(from, [failing])
      yield* unreadable(failing, projectId)
      yield* retitleTask({ envelope: yield* Runtime.envelope('task.retitle', {}), taskId: failing, title: 'Fails, renamed' })
      yield* until(
        Effect.sync(() => warned),
        (all) => all.some((one) => one.line.startsWith('Could not work out a task’s card')),
        'its card to fail',
      )
      // The feed can't be read: each round fails before it reaches the card, which is due again all the while.
      yield* sql`ALTER TABLE change_log RENAME TO change_log_aside`
      yield* until(Effect.sync(rounds), (failed) => failed.length >= 3, 'three rounds to fail')
      yield* sql`ALTER TABLE change_log_aside RENAME TO change_log`
      const [first, second, third] = rounds()
      assert.isAtLeast((second?.at ?? 0) - (first?.at ?? 0), 900, 'it waited before going round again')
      assert.isAtLeast((third?.at ?? 0) - (second?.at ?? 0), 900, 'it waited again, the card due all the while')
    }).pipe(Effect.provide(keeping), Effect.provide(layer))
  })
})
