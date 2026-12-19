import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import type { WorkerReadiness } from '@althar/contracts'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'
import { expect, it } from 'vitest'

import type { Setups } from '../../../src/workspace/launches/setups'
import type { WorkerSetupOutcome } from '../../../src/store/plans/workerExecution'
import { type TaskRepository, workerOpeningOf } from '../../../src/workspace/workers/workerOpening'
import { workerTestDirectory } from '../../support/workerTestFiles'

type WorkerPlan = Setups['Service']['workerPlan']
const ready: WorkerReadiness = { sandbox: { starts: true }, tools: [], models: [] }

const repository = (root: string, name: string, within: string | null = null): TaskRepository => {
  const worktree = join(root, name)
  mkdirSync(join(worktree, within ?? ''), { recursive: true })
  return { name, worktree, within }
}

const opening = (
  repositories: readonly [TaskRepository, ...TaskRepository[]],
  rows: ReadonlyArray<{ readonly id: string; readonly path: string }>,
  workerPlan: WorkerPlan = () => Effect.succeed(undefined),
  readiness?: WorkerReadiness,
) => {
  const sql = (() => Effect.succeed(rows)) as unknown as SqlClient.SqlClient
  return workerOpeningOf({
    setups: { workerPlan } as Setups['Service'],
    taskId: 'task_example',
    worktree: repositories[0].worktree,
    repositories,
    readiness,
    worker: 'Hermes',
  }).pipe(Effect.provideService(SqlClient.SqlClient, sql))
}

it('keeps a single checkout as the worker root and records its setup result', async () => {
  const repo = repository(workerTestDirectory(), 'app', 'website')
  writeFileSync(join(repo.worktree, 'website', 'package.json'), JSON.stringify({ packageManager: 'bun@1.4.4' }))
  const setup = { directory: 'website', commands: ['bun install --frozen-lockfile'] }
  const record = (result: WorkerSetupOutcome | undefined) => Effect.sync(() => recorded.push(result)).pipe(Effect.asVoid)
  const recorded: Array<WorkerSetupOutcome | undefined> = []
  const rows = [{ id: 'ws_app', path: repo.worktree }]
  const opened = await Effect.runPromise(opening([repo], rows, () => Effect.succeed({ spec: setup, record }), ready))
  expect(opened).toMatchObject({
    root: repo.worktree,
    folderId: 'ws_app',
    setup: { ...setup, tools: [{ name: 'bun', version: '1.4.4' }] },
  })
  expect(opened.repositories).toBeUndefined()
  expect(opened.teardown).toBeUndefined()

  const result = { code: 0, timedOut: false, output: 'installed' }
  await Effect.runPromise(opened.record({ setup: result }))
  expect(recorded).toEqual([result])
})

it('sends a single checkout’s teardown from its folder', async () => {
  const repo = repository(workerTestDirectory(), 'app', 'website')
  const rows = [{ id: 'ws_app', path: repo.worktree }]
  const teardown = { directory: 'website', commands: ['docker compose down --volumes'] }
  const opened = await Effect.runPromise(opening([repo], rows, () => Effect.succeed({ teardown, record: () => Effect.void })))
  expect(opened.teardown).toEqual(teardown)
  expect(opened.setup).toBeUndefined()
})

it('asks for tools even if the repository has no setup commands', async () => {
  const repo = repository(workerTestDirectory(), 'app')
  writeFileSync(join(repo.worktree, 'uv.lock'), '')
  const rows = [{ id: 'ws_app', path: repo.worktree }]
  const opened = await Effect.runPromise(opening([repo], rows, undefined, ready))
  expect(opened.setup).toEqual({ directory: '', commands: [], tools: [{ name: 'uv', version: 'latest' }] })
  await Effect.runPromise(opened.record({}))

  const withUv = await Effect.runPromise(opening([repo], rows, undefined, { ...ready, tools: [{ name: 'uv', version: '0.9.0' }] }))
  expect(withUv.setup).toBeUndefined()
})

it('sends each repository’s setup to its own folder and records results by folder', async () => {
  const root = workerTestDirectory()
  const api = repository(root, 'api')
  const web = repository(root, 'web', 'client')
  const docs = repository(root, 'docs')
  const rows = [api, web, docs].map((repo) => ({ id: `ws_${repo.name}`, path: repo.worktree }))
  const requested: string[] = []
  const recorded: Record<string, WorkerSetupOutcome | undefined> = {}
  const workerPlan: WorkerPlan = (taskId, folderId) =>
    Effect.sync(() => {
      expect(taskId).toBe('task_example')
      requested.push(folderId)
      if (folderId === 'ws_docs') return undefined
      return {
        ...(folderId === 'ws_web' ? { spec: { directory: 'client', commands: ['bun install'] } } : {}),
        ...(folderId === 'ws_api' ? { teardown: { directory: '', commands: ['docker compose down'] } } : {}),
        record: (result) =>
          Effect.sync(() => {
            recorded[folderId] = result
          }),
      }
    })

  const opened = await Effect.runPromise(opening([api, web, docs], rows, workerPlan))
  expect(requested).toEqual(['ws_api', 'ws_web', 'ws_docs'])
  expect(opened.root).toBe(root)
  expect(opened.repositories).toEqual(
    rows.map(({ id, path }, index) => ({ folderId: id, worktree: path, directory: [api, web, docs][index]?.name })),
  )
  expect(opened.setup).toEqual({ repositories: [{ folderId: 'ws_web', directory: 'client', commands: ['bun install'] }] })
  // Each repository's teardown, by its folder, as its setup is: only those that recorded one.
  expect(opened.teardown).toEqual({ repositories: [{ folderId: 'ws_api', directory: '', commands: ['docker compose down'] }] })

  const failed = { code: 1, timedOut: false, output: 'install failed' }
  await Effect.runPromise(opened.record({ repositorySetup: { ws_web: failed } }))
  expect(recorded).toStrictEqual({ ws_api: undefined, ws_web: failed })
})

it('explains which part of opening a worker checkout is unavailable', async () => {
  const root = workerTestDirectory()
  const api = repository(root, 'api')
  const web = repository(root, 'web')
  const outside = repository(workerTestDirectory(), 'other')
  const invalid = repository(root, 'invalid name')
  const rows = [api, outside, invalid].map((repo) => ({ id: repo.name, path: repo.worktree }))
  expect(await Effect.runPromise(Effect.flip(opening([api], [])))).toBe('Its folder on Hermes isn’t ready yet.')
  for (const other of [web, outside, invalid]) {
    expect(await Effect.runPromise(Effect.flip(opening([api, other], rows)))).toBe('Its repositories on Hermes aren’t ready yet.')
  }
  expect(await Effect.runPromise(Effect.flip(opening([api], rows, () => Effect.fail('setup store unavailable'))))).toBe(
    'Althar couldn’t work out the setup for its folder on Hermes.',
  )
})

it('refuses to open a repository set when its repositories pin incompatible tools', async () => {
  const root = workerTestDirectory()
  const api = repository(root, 'api')
  const web = repository(root, 'web')
  writeFileSync(join(api.worktree, '.node-version'), '22.18.0')
  writeFileSync(join(web.worktree, '.node-version'), '24.11.0')
  const rows = [api, web].map((repo) => ({ id: repo.name, path: repo.worktree }))
  const reason = await Effect.runPromise(Effect.flip(opening([api, web], rows)))
  expect(reason).toContain('api pins Node 22.18.0 (.node-version) and web pins Node 24.11.0 (.node-version)')
})
