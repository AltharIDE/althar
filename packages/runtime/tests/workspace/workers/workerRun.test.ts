import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'
import { describe, expect, it } from 'vitest'

import { AgentStartFailed } from '@althar/provider-adapters'

import type { Setups } from '../../../src/workspace/launches/setups'
import type { ProjectWorker } from '@althar/contracts'
import type { EnrolledWorkerState, WorkerExecutionPlatform } from '../../../src/store/plans/workerExecution'
import { workerCalled, workerRunOpening, workerRunRefusal } from '../../../src/workspace/workers/workerRun'

/*
 * What keeps a command the person runs from its task's worker (workspace/workers/workerRun.ts): what is real, in words that say what to do;
 * and how the task's folder opens there for it.
 */

const workerId = 'wrk_' + '1'.repeat(32)
const projectId = 'proj_' + '2'.repeat(32)
const taskId = 'task_one'
const worktree = '/home/tasks/one'
const ready = {
  sandbox: { starts: true as const },
  tools: [],
  models: [],
  agents: [{ providerId: 'codex', starts: true }],
}

const open: WorkerExecutionPlatform['open'] = () => Effect.fail(new AgentStartFailed({ command: 'codex', reason: 'Not in this test.' }))
const platform = (
  listed: ReadonlyArray<ProjectWorker>,
  enrolled: ReadonlyArray<EnrolledWorkerState> | null = null,
  holds = false,
): WorkerExecutionPlatform => ({
  list: () => listed,
  open,
  enrolled: () => enrolled,
  holds: () => holds,
})
const listed = (worker: Partial<ProjectWorker> = {}): ProjectWorker => ({
  workerId,
  name: 'hermes-box',
  providers: ['codex'],
  busy: false,
  readiness: ready,
  ...worker,
})
const enrolled = (worker: Partial<EnrolledWorkerState> = {}): EnrolledWorkerState => ({
  workerId,
  name: 'hermes-box',
  connected: true,
  busy: false,
  providers: ['codex'],
  projectIds: [projectId],
  ...worker,
})

/** A database that answers each query by the first of `answers` whose words it holds. */
const database = (answers: ReadonlyArray<readonly [string, ReadonlyArray<Record<string, unknown>>]>) => {
  const sql = ((strings: TemplateStringsArray) => {
    const query = strings.join('?')
    const found = answers.find(([words]) => query.includes(words))
    return Effect.succeed(found?.[1] ?? [])
  }) as unknown as SqlClient.SqlClient
  return <A, E>(effect: Effect.Effect<A, E, SqlClient.SqlClient>) => Effect.provideService(effect, SqlClient.SqlClient, sql)
}
const refusal = (given: WorkerExecutionPlatform, answers: ReadonlyArray<readonly [string, ReadonlyArray<Record<string, unknown>>]> = []) =>
  Effect.runPromise(database(answers)(workerRunRefusal({ platform: given, projectId, taskId, workerId, worktree })))

describe('what keeps a command from a task’s worker', () => {
  it('names the worker as the person named it, connected or not', () => {
    expect(workerCalled(platform([listed()]), projectId, workerId)).toBe('hermes-box')
    expect(workerCalled(platform([], [enrolled({ connected: false })]), projectId, workerId)).toBe('hermes-box')
    expect(workerCalled(undefined, projectId, workerId)).toContain('worker')
  })

  it('says a worker that isn’t connected is away, and to start it again', async () => {
    expect(await refusal(platform([]))).toBe(
      'hermes-box isn’t connected. Start it again, or run this once it’s back.'.replace(
        'hermes-box',
        workerCalled(platform([]), projectId, workerId),
      ),
    )
  })

  it('is nothing where the task’s folder is open there, or the worker takes it', async () => {
    expect(await refusal(platform([listed({ busy: true })], [enrolled({ busy: true })], true))).toBeUndefined()
    expect(await refusal(platform([listed()], [enrolled()]))).toBeUndefined()
  })

  it('is nothing on a worker that runs tasks side by side at work on others, and says one updating will be back', async () => {
    expect(await refusal(platform([listed({ sideBySide: true })], [enrolled({ busy: true, sideBySide: true })]))).toBeUndefined()
    expect(await refusal(platform([listed({ sideBySide: true, busy: true })], [enrolled({ sideBySide: true })]))).toContain('is updating')
  })

  it('names what an older release works on instead, and says to update it', async () => {
    const busy = platform([listed({ busy: true })], [enrolled({ busy: true, workspaceId: 'ws_other' })])
    expect(await refusal(busy, [['FROM workspaces', [{ taskId: 'task_two', title: 'Retry uploads' }]]])).toBe(
      'hermes-box is working on “Retry uploads”, and its release runs one task at a time. Update it to run tasks side by side, or run this once that’s done.',
    )
    expect(await refusal(busy, [])).toContain('working on another task')
    expect(await refusal(busy, [['FROM workspaces', [{ taskId, title: 'This one' }]]])).toContain('still stopping this task’s last run')
  })
})

describe('how a task’s folder opens on its worker for a command', () => {
  const setups = { workerPlan: () => Effect.succeed(undefined) } as unknown as Setups['Service']
  const opening = (given: WorkerExecutionPlatform, answers: ReadonlyArray<readonly [string, ReadonlyArray<Record<string, unknown>>]>) =>
    Effect.runPromise(
      Effect.flip(
        database(answers)(workerRunOpening({ setups, platform: given, projectId, taskId, workerId, toolPort: 3200, deviceId: 'dev' })),
      ),
    )

  it('says a worker that isn’t connected is away', async () => {
    expect((await opening(platform([]), [])).reason).toContain('isn’t connected')
  })

  it('says a task with no worktree here has nothing to send', async () => {
    expect((await opening(platform([listed()]), [])).reason).toBe('The task has no worktree here to send to its worker.')
  })

  it('says why no agent of an older release can start there, as a lead’s start would', async () => {
    const unready = listed({ readiness: { ...ready, agents: [{ providerId: 'codex', starts: false, problem: 'signed out' }] } })
    const answers = [['FROM workspaces w JOIN repository_bindings', [{ name: 'api', worktree, within: null }]]] as const
    expect((await opening(platform([unready]), answers)).reason).toContain('hermes-box')
  })

  it('opens with the lead’s agent on a worker that runs tasks side by side, ready or not, as its folder needs none', async () => {
    const unready = listed({
      sideBySide: true,
      readiness: { ...ready, agents: [{ providerId: 'codex', starts: false }] },
    })
    const answers = [
      ['FROM workspaces w JOIN repository_bindings', [{ name: 'api', worktree, within: null }]],
      ['provider_sessions', [{ agentId: 'codex' }]],
      ['FROM workspaces WHERE task_id', [{ id: 'ws_' + '3'.repeat(32), path: worktree }]],
    ] as const
    const opened = await Effect.runPromise(
      database(answers)(
        workerRunOpening({ setups, platform: platform([unready]), projectId, taskId, workerId, toolPort: 3200, deviceId: 'dev' }),
      ),
    )
    expect(opened).toMatchObject({ providerId: 'codex', worktree, toolPort: 3200, workspaceId: 'ws_' + '3'.repeat(32) })
  })
})
