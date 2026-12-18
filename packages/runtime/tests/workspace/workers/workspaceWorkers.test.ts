import { assert, describe, it } from '@effect/vitest'
import { AgentStartFailed } from '@althar/provider-adapters'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import type { ProjectId } from '@althar/domain'

import type { WorkerLoad } from '../../../src/workflow/busy/busy'
import { workspaceWorkers, offlineWorkers } from '../../../src/workspace/workers/workspaceWorkers'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import type { WorkerAdmin, WorkerExecutionPlatform } from '../../../src/store/plans/workerExecution'
import { repository, runtime } from '../../support/support'

const admin: WorkerAdmin = {
  add: () => Effect.fail('Not in this test.'),
  code: () => Effect.fail('Not in this test.'),
  assign: () => Effect.void,
}
const platform = (
  enrolled: NonNullable<WorkerExecutionPlatform['enrolled']>,
  more: Pick<WorkerExecutionPlatform, 'admin' | 'adds' | 'addresses'> = {},
): WorkerExecutionPlatform => ({
  list: () => [],
  enrolled,
  open: () => Effect.fail(new AgentStartFailed({ command: 'codex', reason: 'Not in this test.' })),
  ...more,
})

describe('the workspace’s workers as Settings › Computers lists them', () => {
  it.effect('says whether the workspace listens for workers, and whether it adds them itself', () =>
    Effect.gen(function* () {
      assert.deepStrictEqual(yield* workspaceWorkers(undefined), { enabled: false, workers: [] })
      assert.deepStrictEqual(yield* workspaceWorkers(platform(() => null, { admin })), { enabled: false, workers: [], adds: true })
      assert.deepStrictEqual(yield* workspaceWorkers(platform(() => [], { admin, adds: () => false })), { enabled: true, workers: [] })
      assert.deepStrictEqual(yield* workspaceWorkers(platform(() => [], { admin, adds: () => true })), {
        enabled: true,
        workers: [],
        adds: true,
      })
    }).pipe(Effect.provide(runtime(':memory:'))),
  )

  it.effect('says when each was last connected, and where the workspace asks its workers to reach it', () =>
    Effect.gen(function* () {
      const listed = yield* workspaceWorkers(
        platform(
          () => [
            { workerId: 'worker-never', connected: false, busy: false, providers: [], projectIds: [], seen: null, joinedWith: ['c0de'] },
            {
              workerId: 'worker-gone',
              connected: false,
              busy: false,
              providers: [],
              projectIds: [],
              seen: { connectedAt: Date.UTC(2026, 10, 27, 8, 0), leftAt: Date.UTC(2026, 10, 27, 9, 41) },
            },
            { workerId: 'worker-older', connected: false, busy: false, providers: [], projectIds: [] },
          ],
          { addresses: () => ['192.168.1.24:6770', 'mac.local:6770'] },
        ),
      )
      assert.deepStrictEqual('addresses' in listed ? listed.addresses : undefined, ['192.168.1.24:6770', 'mac.local:6770'])
      assert.deepStrictEqual(
        listed.workers.map((one) => one.seen),
        [null, { connectedAt: '2026-11-27T08:00:00.000Z', leftAt: '2026-11-27T09:41:00.000Z' }, undefined],
      )
      assert.isFalse(Object.hasOwn(listed.workers[2] ?? {}, 'seen'))
      // The code each joined with, where one did: the window that made it tells its worker by it.
      assert.deepStrictEqual(
        listed.workers.map((one) => one.joinedWith),
        [['c0de'], undefined, undefined],
      )
    }).pipe(Effect.provide(runtime(':memory:'))),
  )

  it.effect('passes on what each worker said, and leaves out what it didn’t', () =>
    Effect.gen(function* () {
      const listed = yield* workspaceWorkers(
        platform(() => [
          {
            workerId: 'worker-said',
            connected: true,
            // Busy, but readying: no folder yet, and no running task placed on it.
            busy: true,
            providers: ['codex'],
            projectIds: [],
            name: 'hermes-box',
            ssh: 'ada@hermes-box',
            signedIn: ['codex'],
            release: 'worker-v0.3.0',
            updatesOnRequest: true,
            behind: 'worker',
            update: { state: 'done', version: 'worker-v0.3.0' },
            readiness: { sandbox: { starts: true }, tools: [], models: [] },
            anyProject: true,
          },
          { workerId: 'worker-quiet', connected: false, busy: false, providers: [], projectIds: [], updatesOnRequest: false },
        ]),
      )
      assert.deepStrictEqual(listed, {
        enabled: true,
        workers: [
          {
            workerId: 'worker-said',
            name: 'hermes-box',
            ssh: 'ada@hermes-box',
            signedIn: ['codex'],
            release: 'worker-v0.3.0',
            updatesOnRequest: true,
            behind: 'worker',
            update: { state: 'done', version: 'worker-v0.3.0' },
            readiness: { sandbox: { starts: true }, tools: [], models: [] },
            anyProject: true,
            connected: true,
            busy: true,
            providers: ['codex'],
            projects: [],
            tasks: [],
            task: null,
          },
          { workerId: 'worker-quiet', connected: false, busy: false, tasks: [], providers: [], projects: [], task: null },
        ],
      })
    }).pipe(Effect.provide(runtime(':memory:'))),
  )
})

describe('a worker that runs tasks side by side, as Settings › Computers lists it', () => {
  it.effect('names every task at work there against its number, and no folder it only keeps open', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const task = (title: string) =>
        Effect.gen(function* () {
          return yield* projects.createTask({
            envelope: yield* Runtime.envelope('task.create', { title }),
            projectId: project.projectId as ProjectId,
            title,
            description: title,
            draft: true,
          })
        })
      const first = yield* task('Sidebar row shows its load')
      const second = yield* task('Short setup after connecting')
      const atOnce = { count: 3, own: null, machine: { count: 3, cores: 8, memory: 16, byCores: 3, byMemory: 4 } }
      const load = (running: ReadonlyArray<string>, full = false): WorkerLoad => ({ running, atOnce, sideBySide: true, full })
      const worker = {
        workerId: 'hermes-box',
        connected: true,
        sideBySide: true,
        // It holds a folder of a task at rest: no task it runs.
        busy: true,
        folderId: 'ws_kept',
        providers: ['codex'],
        projectIds: [],
      }
      const listed = (running: ReadonlyArray<string>, full = false) =>
        Effect.map(
          workspaceWorkers(
            platform(() => [worker]),
            new Map([['hermes-box', load(running, full)]]),
          ),
          (all) => all.workers[0],
        )
      const two = yield* listed([first.taskId, second.taskId])
      assert.deepStrictEqual(
        two?.tasks?.map((one) => one.title),
        ['Sidebar row shows its load', 'Short setup after connecting'],
      )
      assert.strictEqual(two?.busy, false, 'with room for a third, it takes one')
      assert.deepStrictEqual(two?.atOnce, atOnce)
      const none = yield* listed([])
      assert.deepStrictEqual(none?.tasks, [], 'the folder it keeps open is no task at work')
      assert.isNull(none?.task ?? null)
      assert.strictEqual(none?.activity, 'idle', 'its last task stopped, it is at rest')
      assert.isFalse(none?.busy)
      assert.isTrue(none?.inUse, 'the folder it keeps open keeps it from being taken out')
      assert.isTrue((yield* listed([first.taskId, second.taskId], true))?.busy, 'at its number, it is full')
      // An update asked for, or waiting on its tasks, is none under way: it works on, or rests, until it starts.
      const updated = (update: { state: 'asked' | 'waiting' | 'started' }, running: ReadonlyArray<string>) =>
        Effect.map(
          workspaceWorkers(
            platform(() => [{ ...worker, updating: true, update }]),
            new Map([['hermes-box', load(running, true)]]),
          ),
          (all) => all.workers[0]?.activity,
        )
      assert.strictEqual(yield* updated({ state: 'waiting' }, [first.taskId]), 'working')
      assert.strictEqual(yield* updated({ state: 'asked' }, [first.taskId]), 'working')
      assert.strictEqual(yield* updated({ state: 'waiting' }, []), 'idle')
      assert.strictEqual(yield* updated({ state: 'started' }, [first.taskId]), 'updating')
    }).pipe(Effect.provide(runtime(':memory:'))),
  )
})

describe('a worker’s update, as the window reads it', () => {
  it.effect('says what of the workspace’s an update that waits waits for, each task by its title', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const sql = yield* SqlClient.SqlClient
      const { deviceId } = yield* Instance
      const [binding] = yield* sql<{ id: string }>`SELECT id FROM repository_bindings WHERE project_id = ${project.projectId} LIMIT 1`
      // Each task with its folder here, at a worktree of its own.
      const task = (title: string, path: string, at: number) =>
        Effect.gen(function* () {
          const made = yield* projects.createTask({
            envelope: yield* Runtime.envelope('task.create', { title }),
            projectId: project.projectId as ProjectId,
            title,
            description: title,
            draft: true,
          })
          yield* sql`
            INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, branch, state, created_at)
            VALUES (${`ws_${String(at).repeat(32)}`}, ${project.projectId}, ${made.taskId}, ${binding?.id ?? ''}, ${deviceId}, 'write', ${path},
              'main', ${`althar/${at}`}, 'ready', '2026-12-06T21:00:00.000Z')`
          return made
        })
      const serving = yield* task('A worker’s row shows its load', '/worktrees/load', 1)
      const stuck = yield* task('Resolve the conflict', '/worktrees/conflict', 2)
      const listed = yield* workspaceWorkers(
        platform(() => [
          {
            workerId: 'hermes-box',
            connected: true,
            sideBySide: true,
            busy: true,
            updating: true,
            update: { state: 'waiting' },
            updateWaitsFor: [
              { worktree: '/worktrees/load', why: 'commands' },
              { worktree: '/worktrees/conflict', why: 'unsent' },
              // A folder of a task this workspace no longer has says nothing.
              { worktree: '/worktrees/gone', why: 'work' },
            ],
            providers: ['codex'],
            projectIds: [],
          },
          {
            workerId: 'athena',
            connected: true,
            sideBySide: true,
            busy: true,
            updating: true,
            // It said it waits for something of its own: nothing of the workspace's to name.
            update: { state: 'waiting' },
            providers: ['codex'],
            projectIds: [],
          },
        ]),
      )
      assert.deepStrictEqual(listed.workers[0]?.update, {
        state: 'waiting',
        for: [
          { taskId: serving.taskId, title: 'A worker’s row shows its load', why: 'commands' },
          { taskId: stuck.taskId, title: 'Resolve the conflict', why: 'unsent' },
        ],
      })
      assert.deepStrictEqual(listed.workers[1]?.update, { state: 'waiting' })
    }).pipe(Effect.provide(runtime(':memory:'))),
  )
})

describe('a project’s workers not connected now, beside those that are', () => {
  it('lists each allowed on the project and offline, by name, and never one connected, listed or not allowed', () => {
    const project = 'proj_1'
    const enrolled = platform(() => [
      { workerId: 'wrk_away', name: 'hermes-box', connected: false, busy: false, providers: [], projectIds: [project] },
      { workerId: 'wrk_held', connected: false, busy: true, providers: [], projectIds: [project] },
      { workerId: 'wrk_other', connected: false, busy: false, providers: [], projectIds: ['proj_2'] },
      { workerId: 'wrk_here', connected: true, busy: false, providers: ['codex'], projectIds: [project] },
    ])
    assert.deepStrictEqual(offlineWorkers(enrolled, project, []), [
      { workerId: 'wrk_away', name: 'hermes-box', providers: [], busy: false, offline: true },
      { workerId: 'wrk_held', providers: [], busy: true, offline: true },
    ])
    assert.deepStrictEqual(
      offlineWorkers(enrolled, project, [{ workerId: 'wrk_away' }]).map((one) => one.workerId),
      ['wrk_held'],
    )
    assert.deepStrictEqual(offlineWorkers(undefined, project, []), [])
    assert.deepStrictEqual(
      offlineWorkers(
        platform(() => null),
        project,
        [],
      ),
      [],
    )
  })
})
