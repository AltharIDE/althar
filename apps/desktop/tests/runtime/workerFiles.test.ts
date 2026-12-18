import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, it } from '@effect/vitest'
import { AgentRequestFailed } from '@althar/provider-adapters'
import type { WorkerExecutionPlatform } from '@althar/runtime'
import { Effect } from 'effect'
import { vi } from 'vitest'

import { workersForProfile } from '../../src/runtime/workers'

/*
 * A file of a task on a worker, as this computer's workspace reads it for a viewer: through what it gives the runtime for its
 * workers, which passes the part asked for on to them.
 */

const asked = vi.hoisted(() => [] as Array<unknown>)
vi.mock('@althar/runtime/workerWorkspace', async () => {
  const { Effect: E } = await import('effect')
  return {
    workerExecution: () => ({
      list: () => [],
      holds: () => true,
      readFilePart: (input: { readonly path: string }) => {
        asked.push(input)
        return E.succeed(input.path === 'gone.pdf' ? null : { bytes: new Uint8Array([7, 8]), total: 5_000_000_000, version: 'v1' })
      },
    }),
    listenWorkers: () => E.succeed(undefined),
  }
})

const part = { workerId: 'wrk_1', projectId: 'proj_1', worktree: '/w/kestrel', path: 'talk.mp4', offset: 4_000_000_000, length: 2 }

it.effect('asks the worker for the part of a file wanted, and fails where no worker is the workspace’s', () =>
  Effect.scoped(
    Effect.gen(function* () {
      asked.length = 0
      const profile = mkdtempSync(join(tmpdir(), 'althar-desktop-files-'))
      const paths = { profile, worktrees: join(profile, 'worktrees') }
      // None yet: nothing is open on a worker, so the runtime reads the workspace's own.
      const none: WorkerExecutionPlatform = (yield* workersForProfile(paths)).execution
      assert.isFalse(none.holds?.(part))
      assert.instanceOf(yield* Effect.flip(none.readFilePart!(part)), AgentRequestFailed)

      writeFileSync(join(profile, 'workers.json'), '{}')
      const { execution } = yield* workersForProfile(paths)
      assert.isTrue(execution.holds(part))
      const found = yield* execution.readFilePart(part)
      assert.deepStrictEqual([found?.total, found?.version, [...(found?.bytes ?? [])]], [5_000_000_000, 'v1', [7, 8]])
      assert.isNull(yield* execution.readFilePart({ ...part, path: 'gone.pdf' }))
      assert.deepStrictEqual(asked, [part, { ...part, path: 'gone.pdf' }])
    }),
  ),
)
