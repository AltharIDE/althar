import { workerName } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { upNextWords } from '../../src/coordinator/upNextWords'
import { Busy, type Holder, type WorkerLoad } from '../../src/workflow/busy/busy'
import { runtime } from '../support/support'

/*
 * What `read_task` says of a task waiting in Up next (coordinator/upNextWords.ts, DEV-323): what it waits for, and who
 * holds the places it waits for, as the queue stands. The queue is set here; the rest is the runtime's own.
 */

const task = { id: 'task_waits', projectId: 'prj_none' }
const workerId = 'wrk_' + 'a'.repeat(32)
const worker = workerName({ workerId })

const agent = (taskId: string, more: Partial<Holder> = {}): Holder => ({ taskId, threadId: null, kept: false, reason: 'turn', ...more })
const kept = (taskId: string): Holder => ({ taskId, threadId: null, kept: true, reason: 'background' })
const load = (more: Partial<WorkerLoad> = {}): WorkerLoad => ({
  running: [],
  atOnce: { count: 1, own: null, machine: { count: 1, cores: 4, memory: 8, byCores: 1, byMemory: 1 } },
  sideBySide: true,
  full: true,
  ...more,
})

/** What it says, with the queue standing as `as` says. */
const said = (as: {
  readonly holders?: ReadonlyArray<Holder>
  readonly atOnce?: number
  readonly configured?: number
  readonly offline?: boolean
  readonly held?: 'memory' | 'cpu'
  readonly worker?: WorkerLoad
  readonly line?: ReadonlyArray<string>
  readonly waits?: boolean
}) =>
  Effect.gen(function* () {
    const busy = yield* Busy
    const line = as.line ?? [task.id]
    const atOnce = as.atOnce ?? 2
    return yield* upNextWords(task).pipe(
      Effect.provideService(
        Busy,
        Busy.of({
          ...busy,
          order: Effect.succeed(as.waits === false ? [] : [{ taskId: task.id, line: true }]),
          now: Effect.succeed({
            busy: (as.holders ?? []).length,
            atOnce,
            configured: as.configured ?? atOnce,
            offline: as.offline ?? false,
            holders: as.holders ?? [],
          }),
          line: () => Effect.succeed({ continuing: [], tasks: line, order: line, reordered: false }),
          waitsForWorker: Effect.succeed(new Map(as.worker === undefined ? [] : [[task.id, workerId]])),
          held: Effect.succeed(new Map(as.held === undefined ? [] : [[task.id, as.held]])),
          workers: Effect.succeed(new Map(as.worker === undefined ? [] : [[workerId, as.worker]])),
        }),
      ),
    )
  })

describe('what read_task says of a task waiting in Up next', () => {
  it.live('says nothing of a task that waits for no place, or has an agent at work', () =>
    Effect.gen(function* () {
      assert.strictEqual(yield* said({ waits: false }), '')
      assert.strictEqual(yield* said({ holders: [agent(task.id)] }), '')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('names the agents at work, and apart from them a task that keeps a place only by what it left running', () =>
    Effect.gen(function* () {
      assert.strictEqual(
        yield* said({ holders: [kept('task_b'), agent('task_a')] }),
        "It is first in Up next, waiting for a free agent: this computer runs 2 at a time. task_a's lead is in a turn and task_b keeps a place only by what it left running. It starts by itself as one of them is done.",
      )
      assert.strictEqual(
        yield* said({
          holders: [agent('task_a', { review: true, reason: 'starting' })],
          atOnce: 1,
          configured: 3,
          held: 'cpu',
          line: ['task_x', task.id],
        }),
        "It is number 2 in Up next, held back until the CPU frees up: this computer lets 1 of the person's 3 at a time for now. task_a's reviewer is starting. It starts as that frees up; start_anyway starts it now.",
      )
      assert.strictEqual(yield* said({ offline: true }), 'It is first in Up next, waiting for this computer to be back online.')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('says why the worker it waits for has no room: at its number, updating, or an older release holding another task', () =>
    Effect.gen(function* () {
      const there = [agent('task_a', { helper: 'thr_helper', workerId })]
      assert.strictEqual(
        yield* said({ worker: load({ running: ['task_a'] }), holders: there }),
        `It is first in Up next, waiting for ${worker}: 1 of the 1 it runs at once is at work there: task_a's helper is in a turn. It starts there once ${worker} has room.`,
      )
      assert.strictEqual(
        yield* said({ worker: load({ updating: true }) }),
        `It is first in Up next, waiting for ${worker}, which is updating. It starts there once ${worker} is back.`,
      )
      assert.strictEqual(
        yield* said({ worker: load({ sideBySide: false, holds: 'task_c' }) }),
        `It is first in Up next, waiting for ${worker}, an older release that runs one task at a time: it still holds task_c's folder, until that task's run ends. It starts there once ${worker} lets it go.`,
      )
    }).pipe(Effect.provide(runtime())),
  )
})
