import { AgentStartFailed } from '@althar/provider-adapters'
import { WORKER_RECONNECT_ROUND_MS } from '@althar/worker-protocol'
import { Duration, Effect } from 'effect'
import { describe, expect, it } from 'vitest'

import type { EnrolledWorkerState, WorkerExecutionPlatform } from '../../../src/store/plans/workerExecution'
import { AWAY_ROUNDS, awayWords, holdOn, holdWords, WORKER_WAIT } from '../../../src/store/plans/workerWait'

/*
 * What keeps a worker from a lead's run (store/plans/workerWait.ts): the workspace's own list of the workers it enrolled where it has
 * one, else the project's; and what the thread says while the lead waits.
 */

const open: WorkerExecutionPlatform['open'] = () => Effect.fail(new AgentStartFailed({ command: 'codex', reason: 'Not in this test.' }))
const enrolledAs = (state: Partial<EnrolledWorkerState>): WorkerExecutionPlatform => ({
  list: () => [],
  open,
  enrolled: () => [{ workerId: 'worker', connected: true, busy: false, providers: [], projectIds: [], ...state }],
})
const listedAs = (busy: boolean): WorkerExecutionPlatform => ({
  list: () => [{ workerId: 'worker', providers: [], busy }],
  open,
})

describe('a worker’s hold', () => {
  it('is the workspace’s own word where it enrolled the worker, the folder its run holds with it', () => {
    expect(holdOn(enrolledAs({}), 'project', 'worker')).toBeUndefined()
    expect(holdOn(enrolledAs({ busy: true }), 'project', 'worker')).toEqual({ kind: 'busy' })
    expect(holdOn(enrolledAs({ connected: false, folderId: 'ws' }), 'project', 'worker')).toEqual({ kind: 'away', folderId: 'ws' })
    expect(holdOn(enrolledAs({ busy: true, folderId: 'ws' }), 'project', 'worker')).toEqual({ kind: 'busy', folderId: 'ws' })
  })

  it('tells one that has never connected from one gone offline, where the workspace says', () => {
    expect(holdOn(enrolledAs({ connected: false, seen: null }), 'project', 'worker')).toEqual({ kind: 'away', never: true })
    expect(holdOn(enrolledAs({ connected: false, seen: { connectedAt: 1, leftAt: 2 } }), 'project', 'worker')).toEqual({ kind: 'away' })
    expect(holdOn(enrolledAs({ connected: false }), 'project', 'worker')).toEqual({ kind: 'away' })
  })

  it('is nothing on a worker that runs tasks side by side, at work on others, unless it is updating', () => {
    const sideBySide = (updating: boolean): WorkerExecutionPlatform => ({
      list: () => [{ workerId: 'worker', providers: [], busy: updating, sideBySide: true }],
      open,
      enrolled: () => [
        { workerId: 'worker', connected: true, busy: true, sideBySide: true, folderId: 'ws', providers: [], projectIds: [] },
      ],
    })
    expect(holdOn(sideBySide(false), 'project', 'worker')).toBeUndefined()
    expect(holdOn(sideBySide(true), 'project', 'worker')).toEqual({ kind: 'updating' })
  })

  it('is the project’s list otherwise, where a worker it doesn’t list is away', () => {
    expect(holdOn(listedAs(false), 'project', 'worker')).toBeUndefined()
    expect(holdOn(listedAs(true), 'project', 'worker')).toEqual({ kind: 'busy' })
    expect(holdOn(listedAs(false), 'project', 'another')).toEqual({ kind: 'away' })
  })
})

describe('what the thread says while its lead waits', () => {
  it('names what holds the worker, and who', () => {
    expect(holdWords('hermes', { kind: 'away' }, undefined)).toEqual({ title: 'Waiting for hermes to connect again.', description: null })
    expect(holdWords('hermes', { kind: 'busy' }, { own: true }).title).toBe('Waiting for hermes to stop this task’s last run there.')
    expect(holdWords('hermes', { kind: 'busy' }, undefined).title).toBe('Waiting for hermes: another run holds it.')
    // One that runs tasks side by side waits only while it updates, or is at its own number: never for one task.
    expect(holdWords('hermes', { kind: 'updating' }, undefined)).toEqual({
      title: 'Waiting for hermes to finish updating.',
      description: null,
    })
    expect(holdWords('hermes', { kind: 'full', running: 3, atOnce: 3 }, { own: false, title: 'Other' })).toEqual({
      title: 'Waiting for hermes: 3 of 3 at work there.',
      description: 'The lead starts there once one of them is done. Settings › Computers sets how many hermes runs at once.',
    })
    const other = holdWords('hermes', { kind: 'busy' }, { own: false, title: 'Retry uploads' })
    expect(other.title).toBe('Waiting for hermes: “Retry uploads” runs there.')
    expect(other.description).toContain('one task at a time')
    // Held only by a run the person started there, no lead's turn frees it: stopping that run does.
    const run = holdWords('hermes', { kind: 'busy' }, { own: false, title: 'Retry uploads' }, { folderId: 'ws', agents: 0, commands: 1 })
    expect(run).toEqual({
      title: 'Waiting for hermes: a run of “Retry uploads” holds it.',
      description:
        'The lead starts there once that run is stopped: its release works on one task at a time. Update it to run tasks side by side.',
    })
    expect(
      holdWords('hermes', { kind: 'busy' }, { own: false, title: 'Retry uploads' }, { folderId: 'ws', agents: 1, commands: 1 }).title,
    ).toBe('Waiting for hermes: “Retry uploads” runs there.')
  })

  it('says one that never connected hasn’t yet, and where to find out why', () => {
    const never = holdWords('hermes-box', { kind: 'away', never: true }, undefined)
    expect(never.title).toBe('Waiting for hermes-box: it hasn’t connected to this workspace yet.')
    expect(never.description).toContain('Settings › Computers')
  })
})

describe('why a start gives up on a worker that stays away', () => {
  it('says it never connected, or isn’t connected now, and where to see why', () => {
    expect(awayWords('hermes-box', { kind: 'away', never: true })).toBe(
      'hermes-box has never connected to this workspace, so the lead can’t start there. Settings › Computers says why and what to do; or run this task on the workspace.',
    )
    expect(awayWords('hermes-box', { kind: 'away' })).toContain('isn’t connected to this workspace')
  })
})

describe('a lead’s wait for its worker away', () => {
  it('lasts as many of the worker’s own reconnect rounds as a slow reboot takes, so one back after two minutes is waited for', () => {
    expect(Duration.toMillis(WORKER_WAIT.away)).toBe(AWAY_ROUNDS * WORKER_RECONNECT_ROUND_MS)
    // Up again after two minutes, it tries its home within a round: the lead's start is still waiting for it then.
    expect(Duration.toMillis(WORKER_WAIT.away)).toBeGreaterThan(2 * 60_000 + WORKER_RECONNECT_ROUND_MS)
  })
})
