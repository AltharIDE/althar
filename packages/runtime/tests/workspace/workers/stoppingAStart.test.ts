import { PassThrough } from 'node:stream'

import type { ProjectId } from '@althar/domain'
import { AgentRunOutcome, type AgentRunExit } from '@althar/worker-protocol'
import type { AgentWorkerPool, WorkerAgentProcess } from '@althar/worker-protocol/agent-runs'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Fiber, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { workerExecution } from '../../../src/api/workerWorkspace/execution'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import { runtime, turns, until } from '../../support/support'
import { withOrigin } from '../../support/workerPushes'

/*
 * A task's lead starting on its worker, which takes minutes to answer, as it does setting up the task's folder there, and the
 * person stopping the task meanwhile: the stop answers at once, through the workspace's own platform for its workers
 * (api/workerWorkspace's execution), its wait on the worker cut short, and what the worker sends after doesn't start the lead.
 */

const workerId = `wrk_${'8'.repeat(32)}`

/**
 * A worker that takes the start and never says its folder is ready until the test lets it (`land`): what the workspace asked
 * (`started`), whether its start's abort reached it (`aborted`), and whether the agent it sends late was stopped (`stopped`).
 */
const slowWorker = () => {
  const asked = { started: 0, aborted: 0, stopped: 0 }
  let projectId = ''
  let land: () => void = () => assert.fail('Nothing was started on the worker.')
  const exitOf = (): AgentRunExit => ({
    $typeName: 'althar.worker.v1.AgentRunExit',
    problem: '',
    workerBusy: false,
    runId: `war_${'9'.repeat(32)}`,
    outcome: AgentRunOutcome.STOPPED,
  })
  const late = (): WorkerAgentProcess => ({
    runId: `war_${'9'.repeat(32)}`,
    workspacePath: '/home/worker/task',
    toolPort: 4517,
    output: new PassThrough(),
    exit: new Promise(() => undefined),
    write: async () => undefined,
    stop: async () => {
      asked.stopped += 1
      return exitOf()
    },
    ownsRun: () => true,
    away: () => false,
    readPatch: async () => assert.fail('Nothing comes back from a start that was stopped.'),
    startCommand: async () => assert.fail('Nothing runs in a folder whose start was stopped.'),
    startHelper: async () => assert.fail('No lead starts in a folder whose start was stopped.'),
  })
  const pool: AgentWorkerPool = {
    connect: () => assert.fail('No transport fixture needed'),
    connectPreview: () => assert.fail('No transport fixture needed'),
    wantAgents: () => {},
    wantServerPrograms: () => {},
    serverPrograms: () => undefined,
    relayNames: () => {},
    homeAddresses: () => {},
    connected: () => [],
    openTools: () => undefined,
    history: () => undefined,
    keepFolders: async () => ({ dropped: [], torn: [] }),
    checkRepository: () => Promise.reject(new Error('Not asked here.')),
    remove: () => false,
    update: () => false,
    cancelUpdate: () => false,
    updateOf: () => undefined,
    refusedFor: () => undefined,
    retryUpdate: () => undefined,
    holdUpdatesWhile: () => undefined,
    release: undefined,
    stopRun: () => false,
    keepRuns: () => undefined,
    list: () => [
      {
        workerId,
        busy: false,
        signedIn: ['codex'],
        readiness: {
          sandbox: { starts: true },
          tools: [{ name: 'git', version: '2.43.0' }],
          models: [],
          agents: [{ providerId: 'codex', starts: true }],
        },
        capabilities: [{ projectId, providerId: 'codex', helperAgents: true, helperSkillFiles: true, managedCommands: true }],
      },
    ],
    // Its abort heard and nothing more: what it sends once let go comes all the same, as from a worker that answered late.
    start: (_id, _placement, options) =>
      new Promise((resolve) => {
        asked.started += 1
        options?.signal?.addEventListener('abort', () => void (asked.aborted += 1), { once: true })
        land = () => resolve(late())
      }),
  }
  return {
    workers: workerExecution(() => pool),
    asked,
    land: () => land(),
    forProject: (project: string) => {
      projectId = project
    },
  }
}

describe('stopping a task whose lead is starting on its worker', () => {
  it.live('answers at once, cuts its wait on the worker short, and a late answer from there starts no lead', () => {
    const worker = slowWorker()
    return Effect.gen(function* () {
      const instance = yield* Instance
      const projects = yield* Projects
      const plans = yield* Plans
      const sql = yield* SqlClient.SqlClient
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: withOrigin().working })
      worker.forProject(project.projectId)
      const created = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', { title: 'Home in a second' }),
        projectId: project.projectId,
        title: 'Home in a second',
        draft: true,
      })
      const planId = yield* plans.propose({
        projectId: project.projectId as ProjectId,
        taskId: created.taskId,
        steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        reason: null,
        actorId: instance.personId,
        end: null,
        held: true,
      })
      // Placed on the worker by its plan, as the person chose: its lead starts there.
      yield* sql`UPDATE task_plans SET parameters = json_set(parameters, '$.workerId', ${workerId}, '$.runsOn', ${workerId})
        WHERE id = ${planId}`
      const starting = yield* Effect.forkChild(plans.start(planId, instance.personId))
      yield* until(
        Effect.sync(() => worker.asked.started),
        (started) => started === 1,
      )

      // The worker hasn't answered, and won't: the stop answers all the same, at once.
      const stopped = yield* (yield* Tasks)
        .stop({ envelope: yield* Runtime.envelope('task.stop', { taskId: created.taskId }), taskId: created.taskId })
        .pipe(Effect.timeoutOption(Duration.seconds(5)))
      assert.isTrue(Option.isSome(stopped), 'The stop waited on the worker.')
      // Its wait there was cut short: the worker heard the start called off.
      yield* until(
        Effect.sync(() => worker.asked.aborted),
        (aborted) => aborted === 1,
      )
      yield* Fiber.await(starting)

      // The worker answers after all: what it started is stopped as it comes, and no lead starts.
      worker.land()
      yield* until(
        Effect.sync(() => worker.asked.stopped),
        (count) => count === 1,
      )
      const sessions = yield* Sessions
      assert.isTrue(Option.isNone(yield* sessions.running(created.threadId)))
      assert.isEmpty(yield* turns(created.threadId))
      assert.strictEqual(worker.asked.started, 1)
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers: worker.workers })))
  })
})
