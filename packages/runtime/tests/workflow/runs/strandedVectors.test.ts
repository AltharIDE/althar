import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { mendStrandedShips } from '../../../src/workflow/runs/strandedShips'
import { attentionRow, INSTANCE, runRow, stepRows } from '../../support/sessionSeeds'
import { at, BASE, COORDINATOR, DEVICE, idOf, itemRow, overStore, PROJECT, readRows, row, SESSION, TASK } from '../../support/storeVectors'

/*
 * The Ships a launch finds under way, put right as it starts, for the Rust to do the same
 * (apps/runtime/crates/workflow/tests/stranded.rs): which end, which go on, and what the record then holds.
 */

const FILE = new URL('../../../../../apps/runtime/crates/workflow/tests/vectors/stranded.json', import.meta.url)

const READS = {
  runs: 'SELECT id, state, parameters, ended_at, revision FROM runs ORDER BY id',
  attempts: 'SELECT id, state, hold_reason, output, ended_at, revision FROM node_attempts ORDER BY id',
  nodes: 'SELECT id, state, revision FROM nodes ORDER BY id',
  executions: 'SELECT id, state, ended_at, revision FROM workflow_executions ORDER BY id',
  runAttempts: 'SELECT id, state, ended_at, revision FROM run_attempts ORDER BY id',
  calls: 'SELECT id, state, revision FROM attention_requests ORDER BY id',
  tasks: 'SELECT id, state, settled_at, revision FROM tasks ORDER BY id',
  items: 'SELECT thread_id, kind, content, revision FROM thread_items ORDER BY thread_id, sequence, id',
  record: 'SELECT aggregate_type, aggregate_id, aggregate_revision, type, payload, actor_id FROM record_events ORDER BY sequence',
} as const

const DONE = `UPDATE tasks SET state = 'done', settled_at = '${at(-10)}' WHERE id = '${TASK}'`
const ships = { from: { api: 'one' }, heads: {}, next: ['web'], only: ['api'] }
/** A run at work, its parameters as given. */
const run = (parameters: unknown) => [
  runRow(1, { parameters: JSON.stringify(parameters) }),
  row('run_attempts', {
    id: idOf('ratt', 1),
    project_id: PROJECT,
    run_id: idOf('run', 1),
    attempt_number: 1,
    device_id: DEVICE,
    controller_instance_id: idOf('rti', 1),
    state: 'active',
    started_at: at(-30),
  }),
]
const held = (how: string) => ({
  state: 'held',
  hold_reason: 'machine_busy',
  output: JSON.stringify({ place: { how }, since: at(-20), stopped: false }),
})
/** Another attempt at the step, after its first. */
const again = (more: Readonly<Record<string, string | null>>) =>
  row('node_attempts', {
    id: idOf('natt', 2),
    project_id: PROJECT,
    node_id: idOf('node', 1),
    attempt_number: 2,
    run_attempt_id: idOf('ratt', 1),
    controller_generation: 1,
    state: 'running',
    admitted_at: at(-15),
    ...more,
  })
const card = itemRow(9, 'task', { taskId: TASK, title: 'Fix the total' }, { thread_id: COORDINATOR, subject_id: TASK })

const CASES: Readonly<Record<string, ReadonlyArray<string>>> = {
  'one with no step yet, on an open task': run({ ships }),
  'one with no step yet, on a done task': [DONE, ...run({ ships })],
  'one waiting to begin on a done task': [DONE, ...run({ ships }), ...stepRows(1, 'review', held('start'))],
  'one waiting to begin on an open task': [...run({ ships }), ...stepRows(1, 'review', held('start'))],
  'one waiting to begin with a call open and an output that isn’t the runtime’s': [
    DONE,
    ...run({ ships }),
    ...stepRows(1, 'review', { state: 'held', hold_reason: 'usage_limit', output: null }),
    attentionRow(1, { node_attempt_id: idOf('natt', 1) }),
    attentionRow(2),
  ],
  'one at work as Althar stopped': [DONE, ...run({ ships }), ...stepRows(1, 'review', { state: 'running' })],
  'one held after a restart': [DONE, ...run({ steps: [], ships, end: 'draft' }), ...stepRows(1, 'review', held('restart'))],
  'one held after a restart by a hold no one reads': [
    DONE,
    ...run({ ships }),
    ...stepRows(1, 'review', { state: 'held', hold_reason: 'machine_busy', output: null }),
  ],
  'one held for a limit, with its session': [
    DONE,
    ...run({ ships: { ...ships, stays: false, more: 1 } }),
    ...stepRows(1, 'review', { ...held('start'), hold_reason: 'usage_limit', provider_session_id: SESSION }),
  ],
  'one held at its second attempt that only reviews': [
    DONE,
    ...run({ ships: { ...ships, reviewOnly: true } }),
    ...stepRows(1, 'review', { state: 'failed' }),
    again(held('start')),
  ],
  'one whose publishing waits': [DONE, ...run({ ships }), ...stepRows(1, 'publish', held('start'))],
  'a run of a plan’s own on a done task': [DONE, ...run({ steps: [] }), ...stepRows(1, 'implement', held('start'))],
  'one of a project put away': [`UPDATE projects SET archived_at = '${at(-5)}'`, ...run({ ships })],
}

describe('the vectors the Rust reads', () => {
  const { vector, kept } = vectors(FILE)
  afterAll(kept)

  for (const [name, rows] of Object.entries(CASES))
    it.effect(name, () =>
      Effect.gen(function* () {
        const input = { seed: [...BASE, card, ...rows], reads: READS }
        vector(name, input, yield* overStore(input, () => Effect.andThen(mendStrandedShips(INSTANCE), readRows(READS))))
      }),
    )
})
