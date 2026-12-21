import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, it } from '@effect/vitest'
import { AgentStartFailed } from '@althar/provider-adapters'
import type { WorkerExecutionPlatform } from '@althar/runtime'
import { Effect } from 'effect'
import { vi } from 'vitest'

import { workersForProfile } from '../../src/runtime/workers'

/*
 * What the runtime gives this computer's workers as it starts, whom they ask of a task's folder there, and what it asks of
 * them later: each passed on to the worker transport, given before it loaded or after.
 */

const transport = vi.hoisted(() => ({ given: new Map<string, unknown>(), asked: [] as Array<readonly [string, unknown]> }))
vi.mock('@althar/runtime/workerWorkspace', async () => {
  const { Effect: E } = await import('effect')
  const giving = (name: string) => (hook: unknown) => void transport.given.set(name, hook)
  const asking =
    <A>(name: string, answer: A) =>
    (...input: ReadonlyArray<unknown>) => {
      transport.asked.push([name, input.length === 1 ? input[0] : input])
      return answer
    }
  return {
    workerExecution: () => ({
      list: () => [],
      admin: { code: () => E.succeed({ code: 'TIDE-4821', expiresAt: 0 }) },
      fetchesFrom: giving('fetchesFrom'),
      ownedOn: giving('ownedOn'),
      openingOn: giving('openingOn'),
      setAsideOn: giving('setAsideOn'),
      tornOn: giving('tornOn'),
      release: () => '0.11.2',
      resumeOf: asking('resumeOf', 'ready'),
      bar: asking('bar', undefined),
      pushBranch: asking('pushBranch', E.succeed('pushed')),
      checkRepository: asking('checkRepository', E.succeed({ fetches: true })),
      openReviewer: asking('openReviewer', E.succeed({ reviewer: true })),
    }),
    listenWorkers: () => E.succeed(undefined),
  }
})

const fetchesFrom = async () => null
const ownedOn = async () => ({ projectIds: [], folders: [] })
const openingOn = async () => null
const setAsideOn = async () => {}
const tornOn = async () => {}
const giveAll = (to: WorkerExecutionPlatform) => {
  to.fetchesFrom?.(fetchesFrom)
  to.ownedOn?.(ownedOn)
  to.openingOn?.(openingOn)
  to.setAsideOn?.(setAsideOn)
  to.tornOn?.(tornOn)
}
const allGiven = () =>
  new Map<string, unknown>([
    ['fetchesFrom', fetchesFrom],
    ['ownedOn', ownedOn],
    ['openingOn', openingOn],
    ['setAsideOn', setAsideOn],
    ['tornOn', tornOn],
  ])

const folder = { workerId: 'wrk_1', worktree: '/w/kestrel' }
const push = {
  workerId: 'wrk_1',
  projectId: 'proj_1',
  worktree: '/w/kestrel',
  url: 'https://example.com/k.git',
  commit: 'c0ffee',
  branch: 'tide',
}
const reviewer = {
  workerId: 'wrk_1',
  projectId: 'proj_1',
  folderId: 'ws_1',
  providerId: 'codex',
  worktree: '/w/kestrel',
  copy: '/w/kestrel-review',
  directory: '',
} as unknown as Parameters<NonNullable<WorkerExecutionPlatform['openReviewer']>>[0]

it.effect('gives the transport what the runtime gave its workers before it loaded, as it loads for the first worker added', () =>
  Effect.scoped(
    Effect.gen(function* () {
      transport.given.clear()
      transport.asked.length = 0
      const profile = mkdtempSync(join(tmpdir(), 'althar-desktop-hooks-'))
      const { execution } = yield* workersForProfile({ profile, worktrees: join(profile, 'worktrees') })
      giveAll(execution)
      // None yet: nothing of a task is on a worker, so the workspace pushes its own copy and starts its reviewer itself.
      assert.strictEqual(transport.given.size, 0)
      assert.isUndefined(execution.release())
      assert.isUndefined(execution.resumeOf('wrk_1', 'ws_1'))
      execution.bar(folder)
      assert.strictEqual(yield* execution.pushBranch(push), 'here')
      assert.isString(yield* Effect.flip(execution.checkRepository('wrk_1', push.url)))
      assert.instanceOf(yield* Effect.flip(Effect.scoped(execution.openReviewer(reviewer))), AgentStartFailed)
      assert.deepStrictEqual(transport.asked, [])

      // The person adds a worker: the transport loads, and has each, as the runtime gave it.
      yield* execution.admin.code('Hermes')
      assert.deepStrictEqual(transport.given, allGiven())
      assert.strictEqual(execution.release(), '0.11.2')
      assert.strictEqual(execution.resumeOf('wrk_1', 'ws_1'), 'ready')
      execution.bar(folder)
      assert.strictEqual(yield* execution.pushBranch(push), 'pushed')
      assert.deepStrictEqual(yield* execution.checkRepository('wrk_1', push.url, 'Authorization: x'), { fetches: true })
      assert.deepStrictEqual(yield* Effect.scoped(execution.openReviewer(reviewer)), { reviewer: true } as never)
      assert.deepStrictEqual(transport.asked, [
        ['resumeOf', ['wrk_1', 'ws_1']],
        ['bar', folder],
        ['pushBranch', push],
        ['checkRepository', ['wrk_1', push.url, 'Authorization: x']],
        ['openReviewer', reviewer],
      ])
    }),
  ),
)

it.effect('gives a transport loaded at start what the runtime gives its workers, at once, the latest of each', () =>
  Effect.scoped(
    Effect.gen(function* () {
      transport.given.clear()
      const profile = mkdtempSync(join(tmpdir(), 'althar-desktop-hooks-'))
      writeFileSync(join(profile, 'workers.json'), '{}')
      const { execution } = yield* workersForProfile({ profile, worktrees: join(profile, 'worktrees') })
      giveAll(execution)
      assert.deepStrictEqual(transport.given, allGiven())
      const later = async () => {}
      execution.tornOn(later)
      assert.strictEqual(transport.given.get('tornOn'), later)
    }),
  ),
)
