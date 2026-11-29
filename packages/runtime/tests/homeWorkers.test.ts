import { assert, describe, it } from '@effect/vitest'
import { AgentStartFailed } from '@althar/provider-adapters'
import { Effect } from 'effect'

import { homeWorkers, offlineWorkers } from '../src/homeWorkers'
import type { WorkerAdmin, WorkerExecutionPlatform } from '../src/workerExecution'
import { runtime } from './support'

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

describe('the home’s workers as Settings › Computers lists them', () => {
  it.effect('says whether the home listens for workers, and whether it adds them itself', () =>
    Effect.gen(function* () {
      assert.deepStrictEqual(yield* homeWorkers(undefined), { enabled: false, workers: [] })
      assert.deepStrictEqual(yield* homeWorkers(platform(() => null, { admin })), { enabled: false, workers: [], adds: true })
      assert.deepStrictEqual(yield* homeWorkers(platform(() => [], { admin, adds: () => false })), { enabled: true, workers: [] })
      assert.deepStrictEqual(yield* homeWorkers(platform(() => [], { admin, adds: () => true })), {
        enabled: true,
        workers: [],
        adds: true,
      })
    }).pipe(Effect.provide(runtime(':memory:'))),
  )

  it.effect('says when each was last connected, and where the home asks its workers to reach it', () =>
    Effect.gen(function* () {
      const listed = yield* homeWorkers(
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
      const listed = yield* homeWorkers(
        platform(() => [
          {
            workerId: 'worker-said',
            connected: true,
            // Busy, but readying: no workspace yet, and no running task placed on it.
            busy: true,
            providers: ['codex'],
            projectIds: [],
            name: 'hermes-box',
            ssh: 'ada@hermes-box',
            signedIn: ['codex'],
            release: 'worker-v0.3.0',
            updatesOnRequest: true,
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
            update: { state: 'done', version: 'worker-v0.3.0' },
            readiness: { sandbox: { starts: true }, tools: [], models: [] },
            anyProject: true,
            connected: true,
            busy: true,
            providers: ['codex'],
            projects: [],
            task: null,
          },
          { workerId: 'worker-quiet', connected: false, busy: false, providers: [], projects: [], task: null },
        ],
      })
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
