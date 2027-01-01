import {
  automaticWorker,
  workerModelUnfit,
  workerName,
  workerPlanUnfit,
  workerRepositoryLimit,
  type PlanStep,
  type ProjectWorker,
} from '@althar/contracts'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'

import { planRefusal, workerRefusalOf } from '../../../src/workspace/workers/taskPlaces'

/*
 * Which worker takes a task, and why one can't, for the Rust to say the same of them (apps/runtime/crates/read/tests/placement.rs).
 */

const { kept, vector } = vectors(new URL('../../../../../apps/runtime/crates/read/tests/vectors/placement.json', import.meta.url))

const CAPACITY = { platform: 'linux', architecture: 'x64', cpuCores: 8, freeMemoryMib: 16_000, freeDiskMib: 90_000 } as const
const READY = {
  sandbox: { starts: true },
  tools: [{ name: 'git', version: '2.43.0' }],
  agents: [
    { providerId: 'codex', starts: true },
    { providerId: 'claude-code', starts: true },
  ],
  models: [
    { providerId: 'codex', models: [{ id: 'gpt-6.2-sol', name: 'GPT-6.2 Sol' }] },
    { providerId: 'claude-code', models: [] },
  ],
} as const
const worker = (id: string, more: Partial<ProjectWorker> = {}): ProjectWorker => ({
  workerId: `wrk_${id.repeat(32).slice(0, 32)}`,
  busy: false,
  providers: ['codex', 'claude-code'],
  capacity: CAPACITY,
  readiness: READY,
  ...more,
})
const { capacity: _said, ...untold } = worker('a')
const { readiness: _checked, ...unchecked } = worker('a')
const { models: _models, agents: _agents, ...bare } = READY

const WORKERS: ReadonlyArray<ProjectWorker> = [
  worker('a', { name: 'Studio' }),
  worker('b', { multiRepoProviders: ['codex'] }),
  worker('c', { capacity: { ...CAPACITY, platform: 'macos', freeMemoryMib: 32_000 } }),
  worker('d', { capacity: { ...CAPACITY, platform: 'windows', freeMemoryMib: 32_000, cpuCores: 16 } }),
  worker('e', { capacity: { ...CAPACITY, freeDiskMib: 95_000 } }),
  worker('f', { busy: true }),
  worker('0', { offline: true, busy: true }),
  worker('1', { capacity: { ...CAPACITY, freeDiskMib: 0 } }),
  worker('2', { capacity: { ...CAPACITY, freeMemoryMib: 0 } }),
  worker('3', { capacity: { ...CAPACITY, freeDiskMib: 2_047 } }),
  worker('4', { capacity: { ...CAPACITY, freeDiskMib: 2_048 } }),
  worker('5', { readiness: { ...READY, tools: [] } }),
  worker('6', { readiness: { ...READY, sandbox: { starts: false, problem: 'NoUserNamespaces', fix: 'sudo sysctl' } } }),
  worker('7', { providers: ['opencode'] }),
  worker('8', { signedIn: ['claude-code'] }),
  worker('9', { signedIn: ['codex', 'claude-code'] }),
  worker('ab', { readiness: { ...bare, models: [] } }),
  worker('ac', { readiness: { ...READY, agents: [{ providerId: 'codex', starts: false, problem: 'no key' }] } }),
  worker('ad', {
    access: [
      { projectId: 'proj_1', repository: 'acme/books', fetches: true },
      { projectId: 'proj_1', repository: 'acme/web', host: 'github.com', fetches: false, problem: 'Denied. ', signIn: ['gh auth login'] },
      { projectId: 'proj_1', repository: 'acme/api', fetches: false },
    ],
  }),
  { ...untold, workerId: `wrk_${'12'.repeat(16)}` },
  { ...unchecked, workerId: `wrk_${'34'.repeat(16)}` },
]

const implement = (agentId: string, model: string | null, skipped = false): PlanStep => ({ key: 'implement', agentId, model, skipped })
const PLANS: ReadonlyArray<ReadonlyArray<PlanStep>> = [
  [implement('codex', null)],
  [implement('codex', 'gpt-6.2-sol'), { key: 'review', agentId: 'claude-code', model: null, skipped: false }],
  [implement('codex', 'gpt-6.2-sol GPT-6.2 Sol')],
  [implement('codex', 'gpt-6.2-solo')],
  [implement('claude-code', 'opus')],
  [implement('codex', null, true)],
  [],
]

describe('a task placed on a worker', () => {
  afterAll(kept)

  it('is refused one that can’t take it', () => {
    for (const one of [undefined, ...WORKERS]) {
      const asked = PLANS.flatMap((steps) => [0, 1, 2, 9].flatMap((count) => [false, true].map((chosen) => ({ steps, count, chosen }))))
      vector(
        one === undefined ? 'no worker' : `${workerName(one)} ${one.workerId}`,
        { worker: one ?? null, asked },
        {
          name: one === undefined ? null : workerName(one),
          refusals: asked.map(({ steps, count, chosen }) => workerRefusalOf(one, steps, count, chosen) ?? null),
          limits: one === undefined ? [] : PLANS.map((steps) => workerRepositoryLimit(one, steps)),
          models: PLANS.map((steps) => workerModelUnfit(one, steps)?.model ?? null),
        },
      )
    }
  })

  it('goes to the free one with the most room', () => {
    const among = [WORKERS, WORKERS.toReversed(), ...WORKERS.map((_, at) => WORKERS.slice(at, at + 3)), []]
    vector(
      'any free one',
      among.map((some) => some.map((one) => one.workerId)),
      among.map((some) => PLANS.map((steps) => [1, 2].map((count) => automaticWorker(some, steps, count)?.workerId ?? null))),
    )
  })

  it('goes to none as its plan stands', () => {
    const plans = [0, 1, 8, 9].flatMap((repositoryCount) =>
      [false, true].flatMap((workspaceOnly) =>
        [false, true].flatMap((readOnly) =>
          (['worktree', 'checkout'] as const).flatMap((folder) =>
            PLANS.map((steps) => ({ requirements: { workspaceOnly, readOnly, repositoryCount }, folder, steps })),
          ),
        ),
      ),
    )
    vector(
      'plans',
      plans,
      plans.map(({ requirements, folder, steps }) => {
        const unfit = workerPlanUnfit(requirements, folder, steps)
        return unfit === undefined ? null : planRefusal(unfit)
      }),
    )
  })
})
