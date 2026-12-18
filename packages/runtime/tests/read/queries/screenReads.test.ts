import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import { Api, type ClientIdentity, clientProtocol, emitterPort, type WorkerReadiness } from '@althar/contracts'
import { AgentStartFailed } from '@althar/provider-adapters'
import type { ProjectId } from '@althar/domain'
import { Database } from '@althar/persistence-sqlite'
import { removeTreeSync } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Duration, Effect, Fiber, Layer, Tracer } from 'effect'
import { RpcClient } from 'effect/rpc'
import { SqlClient } from 'effect/sql'

import { connection, services } from '../../../src/api/api'
import { ClientIdentities } from '../../../src/api/clients/identities'
import { Instance } from '../../../src/store/instance/instance'
import type { DecisionSender } from '../../../src/store/records/envelope'
import type { WorkerExecutionPlatform } from '../../../src/store/plans/workerExecution'
import { galleryRead } from '../../../src/workflow/runs/evidenceGallery'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Secrets } from '../../../src/connections/secrets'
import { Setups } from '../../../src/workspace/launches/setups'
import { retitleTask } from '../../../src/store/threads/taskTitle'
import { addItem } from '../../../src/store/threads/threads'
import { fakeAgents, fakeConnectors, repository, ROOMY, runtime, settle, until } from '../../support/support'

/*
 * What a screen reads runs on the store's readers (read/queries/kit.ts `onReaders`), off the thread that answers the person.
 * Its statements read what was committed, so none waits for a write under way, and a read after a command has what the
 * command did. However many reads come at once, each is answered: past what a reader holds, a statement waits for room.
 * The tests that hold the writer, with a transaction that renamed a task and hasn't committed, would never end were
 * the reads on the writer, as they were. Cards are kept between reads, as Althar keeps them: a card worked out afresh
 * still reads through other services, which read on the writer (docs/plans/refactor.md, 1.5).
 */

/** The statement a board reads its tasks with, once a read. */
const BOARD_ROWS = 'SELECT k.id, k.state, k.created_at, k.settled_at, k.kept_at, w.path AS worktree'

/**
 * How many cards were worked out since it was last asked, as their spans say: none, where every card read was kept; how
 * many boards were read; and how many times a lane said where the store stands.
 */
const workedOut = () => {
  let cards = 0
  let boards = 0
  let versions = 0
  const tracer = Tracer.make({
    span(options) {
      if (options.name === 'Queries.card') cards += 1
      const span = new Tracer.NativeSpan(options)
      const end = span.end.bind(span)
      span.end = (endTime, exit) => {
        end(endTime, exit)
        const text = span.attributes.get('db.query.text')
        if (typeof text === 'string' && text.includes(BOARD_ROWS)) boards += 1
        if (span.name === 'ReadLane.version') versions += 1
      }
      return span
    },
  })
  const taken = (read: () => number, reset: () => void) => () => {
    const counted = read()
    reset()
    return counted
  }
  return {
    layer: Layer.succeed(Tracer.Tracer, tracer),
    since: taken(
      () => cards,
      () => (cards = 0),
    ),
    boards: taken(
      () => boards,
      () => (boards = 0),
    ),
    versions: () => versions,
  }
}

/** A picture, as an agent's screenshot names it. */
const PICTURE = { sha256: 'a'.repeat(64), mediaType: 'image/png', bytes: 1, width: 1, height: 1, name: 'view.png' }

/** A folder of the test's own, removed after. */
const inFolder = <A, E, R>(within: (folder: string) => Effect.Effect<A, E, R>) => {
  const folder = mkdtempSync(join(tmpdir(), 'althar-screen-reads-'))
  return within(folder).pipe(Effect.ensuring(Effect.sync(() => removeTreeSync(folder))))
}

/** The runtime over a store on disk, which has readers, keeping cards as Althar does, for as long as a test lasts. */
const onDisk = <A, E>(use: (cards: ReturnType<typeof workedOut>) => Effect.Effect<A, E, Layer.Success<ReturnType<typeof layerIn>>>) => {
  const cards = workedOut()
  return inFolder((folder) => use(cards).pipe(Effect.provide(layerIn(folder)), Effect.provide(cards.layer)))
}
const layerIn = (folder: string) =>
  Queries.layer.pipe(Layer.provideMerge(runtime(join(folder, 'profile.sqlite'), {}, { keptFor: Duration.hours(1) })))

/** A project with tasks of these titles, each its id, its thread's and its worktree, their worktrees set up. */
const tasks = (...titles: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const { projectId } = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const made = yield* Effect.forEach(titles, (title) =>
      Effect.flatMap(Runtime.envelope('task.create', { title }), (envelope) =>
        projects.createTask({ envelope, projectId, title, plain: true }),
      ),
    )
    const setups = yield* Setups
    yield* Effect.forEach(made, (one) => setups.ready(one.taskId))
    return { projectId, made }
  })

/**
 * Once each of a project's tasks' cards is kept, between reads and for the board's cached read: nothing moves them any
 * more, so a read of its board and the home works none out, as one with the writer held couldn't, through what a card
 * reads of other services.
 */
const kept = (projectId: string, taskIds: ReadonlyArray<string>, cards: ReturnType<typeof workedOut>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const queries = yield* Queries
    yield* until(
      sql<{ kept: number }>`SELECT count(*) AS kept FROM board_card_views WHERE ${sql.in('task_id', taskIds)}`,
      ([row]) => row?.kept === taskIds.length,
      'the cards to be kept for the board',
    )
    yield* until(
      Effect.gen(function* () {
        yield* settle()
        cards.since()
        yield* queries.board(projectId)
        yield* queries.home()
        return cards.since()
      }),
      (worked) => worked === 0,
      'the cards to be kept between reads',
    )
  })

/** `read`, while a transaction on the writer has renamed the task `Held` and not committed; it commits once `read` is done. */
const whileHeld = <A, E, R>(taskId: string, read: Effect.Effect<A, E, R>, title = 'Held') =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const wrote = yield* Deferred.make<void>()
    const commit = yield* Deferred.make<void>()
    const holding = yield* Effect.forkChild(
      sql.withTransaction(
        Effect.gen(function* () {
          yield* sql`UPDATE tasks SET title = ${title} WHERE id = ${taskId}`
          yield* Deferred.succeed(wrote, undefined)
          yield* Deferred.await(commit)
        }),
      ),
    )
    yield* Deferred.await(wrote)
    const answer = yield* read.pipe(Effect.ensuring(Deferred.succeed(commit, undefined)))
    yield* Fiber.join(holding)
    return answer
  })

describe('a screen’s reads', () => {
  it.live('answer while the writer is held, with what was committed, and have what a command did once it is', () =>
    onDisk(() =>
      Effect.gen(function* () {
        const queries = yield* Queries
        // Made by a command, a task is on the list read straight after.
        const { projectId, made } = yield* tasks('Before')
        const [task] = made
        assert.deepEqual(
          (yield* queries.tasks(projectId)).tasks.map((one) => one.title),
          ['Before'],
        )
        // Read while the rename is under way, it is as it was; committed, the next read has it.
        assert.strictEqual(
          yield* whileHeld(
            task!.taskId,
            Effect.map(queries.task(task!.taskId), (one) => one.title),
          ),
          'Before',
        )
        assert.strictEqual((yield* queries.task(task!.taskId)).title, 'Held')
      }),
    ),
  )

  it.live('each run on the readers, and answer while the writer is held where they need nothing of its', () =>
    onDisk((cards) =>
      Effect.gen(function* () {
        const queries = yield* Queries
        const { projectId, made } = yield* tasks('Before', 'Quiet')
        const { taskId, threadId, worktree } = made[0]!
        // What the window reads of it: a line in its thread, a document its lead wrote, a file it changed.
        const itemId = yield* addItem({ projectId: projectId as ProjectId, threadId }, 'notice', {
          source: 'runtime',
          severity: 'info',
          title: 'A line',
          description: null,
        })
        writeFileSync(join(worktree, 'NOTES.md'), '# Notes\n')
        // A task's thread and the coordinator's still read where their lead stands through Sessions, which reads on the
        // writer: they run on the readers, and are read here with the writer free.
        assert.strictEqual((yield* queries.thread(threadId)).task.title, 'Before')
        assert.strictEqual((yield* queries.coordinator(projectId)).project.id, projectId)
        yield* kept(
          projectId,
          made.map((one) => one.taskId),
          cards,
        )
        const read = yield* whileHeld(
          taskId,
          Effect.gen(function* () {
            const item = yield* queries.item(threadId, itemId)
            const shown = yield* queries.shown(threadId, itemId)
            // A line printed nothing: not found, read where the rest are.
            const output = yield* Effect.flip(queries.output(threadId, itemId))
            const document = yield* queries.document(threadId, 'NOTES.md')
            const board = yield* queries.board(projectId)
            const cachedBoard = yield* queries.board(projectId, true)
            const older = yield* queries.olderSettled(projectId, '2026-01-01T00:00:00.000Z', 'task_')
            const home = yield* queries.home()
            const cachedHome = yield* queries.home(undefined, undefined, true)
            const projects = yield* queries.projects
            const card = yield* queries.card(taskId)
            const roots = yield* queries.codeRoots(threadId)
            const found = yield* queries.findCode(threadId, [{ names: ['README.md'] }])
            const code = yield* queries.readCode(threadId, 'README.md')
            const diff = yield* queries.fileDiff(taskId, 'NOTES.md')
            const findings = yield* queries.findings(taskId)
            const comments = yield* queries.lineComments(taskId)
            // A thread never read, with nothing in its gallery to keep, keeps nothing: its gallery needs nothing of the writer.
            const gallery = yield* Effect.provideService(
              galleryRead(made[1]!.threadId),
              SqlClient.SqlClient,
              (yield* Database.ReadLane).client,
            )
            return {
              item: item.id,
              shown: shown?.id,
              output: output._tag,
              document: document.body,
              board: board.tasks.map((one) => one.title),
              cachedBoard: cachedBoard.tasks.map((one) => one.title),
              older: older.length,
              home: home.projects.length,
              cachedHome: cachedHome.projects.length,
              projects: projects.projects.length,
              card: card.title,
              roots: roots.kind,
              found: found.place.kind,
              code: code.path,
              diff: diff.file.path,
              findings: findings.findings.length,
              comments: comments.comments.length,
              gallery: gallery.shots.length,
            }
          }),
        )
        assert.deepEqual(read, {
          item: itemId,
          shown: itemId,
          output: 'NotFound',
          document: '# Notes\n',
          board: ['Before', 'Quiet'],
          cachedBoard: ['Before', 'Quiet'],
          older: 0,
          home: 1,
          cachedHome: 1,
          projects: 1,
          card: 'Before',
          roots: 'task',
          found: 'task',
          code: 'README.md',
          diff: 'NOTES.md',
          findings: 0,
          comments: 0,
          gallery: 0,
        })
      }),
    ),
  )

  it.live('are each answered while the writer is held, however many the window asks for at once', () =>
    onDisk((cards) =>
      Effect.gen(function* () {
        const queries = yield* Queries
        const { projectId, made } = yield* tasks('One', 'Two', 'Three', 'Four')
        // Each thread with a report whose screenshot its gallery hasn't kept, read eight times at once: each read finds its
        // gallery behind and keeps it on the writer, one after another, while the rest read on the readers.
        for (const one of made)
          yield* addItem({ projectId: projectId as ProjectId, threadId: one.threadId }, 'step_result', {
            step: 'implement',
            gallery: { mode: 'patch' },
            evidence: [{ kind: 'screenshot', view: one.threadId, caption: 'A view', picture: PICTURE }],
          })
        const threads = yield* Effect.all(Array.from({ length: 8 }, () => made.map((one) => queries.thread(one.threadId))).flat(), {
          concurrency: 'unbounded',
        }).pipe(Effect.provideService(Database.ReadPriority, 'interactive'))
        for (const thread of threads) {
          assert.deepEqual(
            thread.gallery?.shots.map((shot) => shot.key),
            [thread.threadId],
          )
          assert.strictEqual(thread.gallery?.revision, thread.reports.at(-1)?.sequence)
        }
        yield* kept(
          projectId,
          made.map((one) => one.taskId),
          cards,
        )
        // Each read eight times over: far more statements at once than a reader holds, every one of them the window's.
        const reads = Array.from({ length: 8 }, () => [
          ...made.map((one) => Effect.map(queries.card(one.taskId), (card) => card.title)),
          Effect.map(queries.board(projectId), (board) => board.tasks.length),
          Effect.map(queries.board(projectId, true), (board) => board.tasks.length),
          Effect.map(queries.home(), (home) => home.projects.length),
          Effect.map(queries.home(undefined, undefined, true), (home) => home.projects.length),
          Effect.map(queries.tasks(projectId), (list) => list.tasks.length),
        ]).flat()
        const answers = yield* whileHeld(
          made[0]!.taskId,
          Effect.all(reads, { concurrency: 'unbounded' }).pipe(Effect.provideService(Database.ReadPriority, 'interactive')),
        )
        assert.deepEqual(answers.slice(0, 9), ['One', 'Two', 'Three', 'Four', 4, 4, 1, 1, 4])
        assert.lengthOf(answers, 72)
      }),
    ),
  )

  it.live('share a board read under way where the readers say nothing was committed since it began, and only then', () =>
    onDisk((traced) =>
      Effect.gen(function* () {
        const queries = yield* Queries
        const sql = yield* SqlClient.SqlClient
        const { read } = yield* Database.ReadLane
        const { projectId, made } = yield* tasks('Shared')
        yield* kept(
          projectId,
          made.map((one) => one.taskId),
          traced,
        )
        const interactive = <A, E, R>(effect: Effect.Effect<A, E, R>) => Effect.provideService(effect, Database.ReadPriority, 'interactive')
        // Three windows read it on the same change: it is read once, and each has it.
        traced.boards()
        const boards = yield* interactive(
          Effect.all([queries.board(projectId), queries.board(projectId), queries.board(projectId)], { concurrency: 'unbounded' }),
        )
        assert.strictEqual(traced.boards(), 1)
        assert.deepStrictEqual(boards[1], boards[0])
        assert.deepStrictEqual(boards[2], boards[0])
        // One held up on its lane, behind a slow statement, after it said where the store stood: a write committed then
        // makes the next read its own, which has the write.
        const slow = sql`WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 3000000) SELECT count(*) AS n FROM c`
        const before = yield* interactive(Effect.forkChild(read(slow)))
        yield* Effect.yieldNow
        const said = traced.versions()
        const first = yield* interactive(Effect.forkChild(queries.board(projectId)))
        yield* Effect.yieldNow
        const holding = yield* interactive(Effect.forkChild(read(slow)))
        yield* until(Effect.sync(traced.versions), (versions) => versions > said, 'the first read to say where the store stood')
        yield* retitleTask({ envelope: yield* Runtime.envelope('task.retitle', {}), taskId: made[0]!.taskId, title: 'Shared, renamed' })
        const second = yield* interactive(queries.board(projectId))
        assert.deepEqual(
          second.tasks.map((task) => task.title),
          ['Shared, renamed'],
        )
        yield* Fiber.join(first)
        yield* Fiber.join(before)
        yield* Fiber.join(holding)
        assert.strictEqual(traced.boards(), 2)
      }),
    ),
  )
})

/**
 * The runtime over a store on disk in `folder`, which has readers, keeping cards as Althar does, and a window's client of
 * its API: `store` runs what needs the runtime's services. With `workers`, where the workspace has them.
 */
const windowOn = (folder: string, workers?: WorkerExecutionPlatform) =>
  Effect.gen(function* () {
    const context = yield* Layer.build(
      services({
        database: join(folder, 'profile.sqlite'),
        worktreeRoot: mkdtempSync(join(folder, 'worktrees-')),
        appVersion: '0.0.0-test',
        deviceName: 'Test Mac',
        agents: fakeAgents(),
        secrets: Secrets.memory(),
        connectors: fakeConnectors({}),
        accountsRoot: mkdtempSync(join(folder, 'accounts-')),
        agentsRoot: mkdtempSync(join(folder, 'agents-')),
        busy: { machine: ROOMY },
        checksAppear: Duration.zero,
        keptFor: Duration.hours(1),
        ...(workers === undefined ? {} : { workers }),
      }),
    )
    /** A client of the API, as `sender` calls it: a window of this computer's, or a device the workspace registered as itself. */
    const connect = (sender: DecisionSender, authenticated?: ClientIdentity) =>
      Effect.gen(function* () {
        const channel = new MessageChannel()
        yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
        yield* Effect.forkScoped(
          Layer.launch(
            connection(
              emitterPort(channel.port1, (data) => data),
              sender,
              authenticated,
            ),
          ).pipe(Effect.provideContext(context)),
        )
        const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
        return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
      })
    const client = yield* connect({ kind: 'window' })
    const store = <A, E, R>(effect: Effect.Effect<A, E, R>) => effect.pipe(Effect.provideContext(context as never))
    return { client, store, connect }
  })

/** What a worker's own check found: nothing installed, so a project's needs are each one it lacks. */
const CHECKED: WorkerReadiness = { sandbox: { starts: true }, tools: [], models: [] }

describe('a screen’s reads, through the API', () => {
  it.live('answer while the writer is held, where they stand in the feed checked on the readers too', () => {
    const cards = workedOut()
    return inFolder((folder) =>
      Effect.scoped(
        Effect.gen(function* () {
          const { client, store } = yield* windowOn(folder)
          const { projectId, made } = yield* store(tasks('Before'))
          const { taskId } = made[0]!
          yield* store(kept(projectId, [taskId], cards))
          const read = yield* store(
            whileHeld(
              taskId,
              Effect.all([
                client.GetBoard({ projectId }),
                client.GetBoard({ projectId, cached: true }),
                client.GetHome({}),
                client.GetHome({ cached: true }),
              ]),
            ),
          )
          const [board, cachedBoard, home, cachedHome] = read
          assert.deepEqual(
            [board, cachedBoard].map((one) => one.tasks.map((task) => task.title)),
            [['Before'], ['Before']],
          )
          assert.deepEqual(
            [home, cachedHome].map((one) => one.projects.length),
            [1, 1],
          )
          // The workspace, which a window watches from, says where each log stands, its project's among them, as checked on the readers.
          for (const answer of [home, cachedHome])
            assert.match(answer.positions?.logs.find((place) => place.log === projectId)?.checkpoint ?? '', /^[0-9a-f]{32}$/)
        }),
      ),
    ).pipe(Effect.provide(cards.layer))
  })

  /*
   * What everything that shows workers reads again every few seconds, Settings › Computers and Runs on: each read every
   * statement of its own and of how busy each worker is (Busy's `workers`) on the writer, on the thread that answers the
   * person, and waited for every write under way, so the window waited on them most of all its calls.
   */
  it.live('list the workspace’s workers and a project’s while the writer is held, with what was committed', () =>
    inFolder((folder) =>
      Effect.scoped(
        Effect.gen(function* () {
          let projectId = ''
          let folderId = ''
          const { client, store, connect } = yield* windowOn(folder, {
            // One that runs tasks side by side and has checked itself, so what the project's files need is read for it.
            list: () => [{ workerId: 'worker-side', providers: ['codex'], busy: false, sideBySide: true, readiness: CHECKED }],
            enrolled: () => [
              { workerId: 'worker-side', connected: true, busy: false, sideBySide: true, providers: ['codex'], projectIds: [projectId] },
              // An older release running the task whose folder it holds, and one still being readied for a task.
              { workerId: 'worker-old', connected: true, busy: true, providers: ['codex'], projectIds: [projectId], folderId },
              { workerId: 'worker-readying', connected: true, busy: true, providers: ['codex'], projectIds: [] },
              { workerId: 'worker-away', connected: false, busy: false, providers: [], projectIds: [projectId] },
            ],
            open: () => Effect.fail(new AgentStartFailed({ command: 'codex', reason: 'Not in this test.' })),
          })
          const { projectId: made, made: tasksMade } = yield* store(tasks('Before'))
          const { taskId } = tasksMade[0]!
          projectId = made
          folderId = yield* store(
            Effect.flatMap(SqlClient.SqlClient, (sql) =>
              Effect.map(sql<{ id: string }>`SELECT id FROM folders WHERE task_id = ${taskId} LIMIT 1`, ([row]) => row?.id ?? ''),
            ),
          )
          // Its checkout says which Node it needs, which the worker's own check found none of.
          const [checkout] = yield* store(
            Effect.flatMap(SqlClient.SqlClient, (sql) => sql<{ path: string }>`SELECT path FROM repository_locations LIMIT 1`),
          )
          writeFileSync(join(checkout!.path, '.nvmrc'), '22\n')
          // A phone the workspace paired, whose every call is checked against its record: committed, so it is read on the readers too.
          const instance = yield* store(Instance)
          const { deviceId } = yield* store(
            Effect.flatMap(ClientIdentities, (identities) =>
              identities.register({ name: 'Phone', publicKey: Buffer.alloc(32, 7).toString('base64url'), role: 'paired_device' }),
            ),
          )
          const phone = yield* connect(
            { kind: 'paired_device', deviceId },
            { workspaceId: instance.workspaceId, actorId: instance.personId, deviceId, role: 'paired_device' },
          )
          // What the checkout needs is read behind the list, never on its way: the first list, the one read from nothing
          // yet, answers while the writer is held too, with none, and a later one has it. Read before the lists below, so
          // what each says of it is the same: the window's and the phone's run at once, and one that answered after the
          // read behind them had landed would say what the other didn't. That hold writes what the task already says.
          const first = yield* store(whileHeld(taskId, client.ListProjectWorkers({ projectId }), 'Before'))
          assert.deepEqual(
            first.map((one) => [one.workerId, one.offline === true, one.needs]),
            [
              ['worker-side', false, undefined],
              ['worker-away', true, undefined],
            ],
          )
          yield* until(client.ListProjectWorkers({ projectId }), (list) => list[0]?.needs !== undefined)
          const [home, project, phoneHome, phoneProject] = yield* store(
            whileHeld(
              taskId,
              Effect.all(
                [
                  client.GetWorkers({}),
                  client.ListProjectWorkers({ projectId }),
                  phone.GetWorkers({}),
                  phone.ListProjectWorkers({ projectId }),
                ],
                { concurrency: 'unbounded' },
              ),
            ),
          )
          assert.deepEqual(phoneHome, home)
          assert.deepEqual(phoneProject, project)
          // The task its folder holds is named as it was committed, not as the write under way renamed it.
          assert.deepEqual(
            home.workers.map((one) => [one.workerId, one.connected, one.task?.title ?? null, one.projects.length]),
            [
              ['worker-side', true, null, 1],
              ['worker-old', true, 'Before', 1],
              ['worker-readying', true, null, 0],
              ['worker-away', false, null, 1],
            ],
          )
          assert.deepEqual(
            project.map((one) => [one.workerId, one.offline === true]),
            [
              ['worker-side', false],
              ['worker-away', true],
            ],
          )
          // What the worker lacks of what the checkout needs.
          assert.deepEqual(
            project[0]?.needs?.map((need) => [need.name, need.version]),
            [['node', '22']],
          )
        }),
      ),
    ),
  )
})
