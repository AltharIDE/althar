import type { ProjectWorker } from '@althar/contracts'
import { workerName } from '@althar/contracts'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'

import type { EnrolledWorkerState, WorkerExecutionPlatform } from '../../../src/store/plans/workerExecution'
import { whereaboutsOf } from '../../../src/store/plans/workerLookup'

/*
 * Which worker an agent means by what it says, and why it can't be used, for the Rust to find the same one
 * (apps/runtime/crates/coordinator/src/tools/whereabouts.rs).
 */

const { kept, vector } = vectors(new URL('../../../../../apps/runtime/crates/coordinator/tests/vectors/whereabouts.json', import.meta.url))

const id = (end: string) => `wrk_${'0'.repeat(32 - end.length)}${end}`
const capacity = (platform: 'linux' | 'macos' | 'windows') =>
  ({ platform, architecture: 'x64', cpuCores: 8, freeMemoryMib: 16_000, freeDiskMib: 90_000 }) as const

const usable = (end: string, more: Partial<ProjectWorker> = {}): ProjectWorker => ({
  workerId: id(end),
  busy: false,
  providers: ['codex'],
  ...more,
})
const enrolled = (end: string, more: Partial<EnrolledWorkerState> = {}) =>
  ({ workerId: id(end), connected: true, projectIds: ['prj_here'], ...more }) as EnrolledWorkerState

const HERE = [usable('aaaaaa', { name: 'Studio' }), usable('4476f5', { capacity: capacity('macos') })]
const LEDGER = [
  enrolled('aaaaaa', { name: 'Studio' }),
  enrolled('4476f5'),
  enrolled('bbbbbb', { name: 'Loft  Box', connected: false }),
  enrolled('cccccc', { name: 'Attic', projectIds: [] }),
  enrolled('dddddd', { name: 'Shed' }),
  enrolled('1eeeee', { connected: false, capacity: capacity('windows') }),
]

const found = (said: string, list: ReadonlyArray<ProjectWorker>, all: ReadonlyArray<EnrolledWorkerState> | null) => {
  const workers = { list: () => list, enrolled: () => all } as unknown as WorkerExecutionPlatform
  const place = whereaboutsOf(workers, 'prj_here', said, 'ledger')
  switch (place.kind) {
    case 'workspace':
      return { runsOn: null, name: 'the workspace' }
    case 'any':
      return { runsOn: 'auto', name: 'any free worker' }
    case 'worker':
      return { runsOn: place.worker.workerId, name: workerName(place.worker) }
    case 'refused':
      return { refused: place.message }
  }
}

const ask = (name: string, said: string, list: ReadonlyArray<ProjectWorker>, all: ReadonlyArray<EnrolledWorkerState> | null) =>
  it(name, () => vector(name, { said, usable: list, enrolled: all }, found(said, list, all)))

describe('which worker an agent means', () => {
  for (const said of [
    ' The  Workspace ',
    'here',
    'ANY free worker',
    'Studio',
    ' studio\t',
    'Mac worker 4476f5',
    'Linux worker 4476f5',
    '4476f5',
    '4476F5',
    '476f5',
    id('4476f5'),
    id('aaaaaa').toUpperCase(),
    'loft box',
    'bbbbbb',
    'Attic',
    'Shed',
    'Windows worker 1eeeee',
    'Linux worker 1eeeee',
    'Nobody',
    '',
  ])
    ask(`finds “${said}”`, said, HERE, LEDGER)
  ask('names those there are where none is enrolled as far as it can say', 'Nobody', HERE, null)
  ask('says there are none', ' Nobody ', [], [])
  ask('says there are none where it listens for none', 'Nobody', [], null)
  ask('finds one the ledger doesn’t have', 'Studio', HERE, [])
  ask('refuses a name two answer to', 'studio', [...HERE, usable('ffffff', { name: 'studio' })], LEDGER)
  ask('takes an exact id over a name', id('aaaaaa'), [...HERE, usable('ffffff', { name: id('aaaaaa') })], LEDGER)
  ask('refuses an end two answer to', '000000aaaaaa', [usable('aaaaaa')], [enrolled('aaaaaa'), enrolled('1000000aaaaaa')])
  afterAll(kept)
})
