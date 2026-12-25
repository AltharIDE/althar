import { describe, expect, it, vi } from 'vitest'

import type { FleetUpdate } from '@althar/ui/setup'
import { workspaceWelcomeText } from '@althar/ui/screens'

import { appRow, homeRow, rowsText, workersRow } from '../../../src/renderer/features/updates/rows'

/*
 * The bar's update rows at the states its stories don't show: an update that
 * failed with nothing to press, a workspace waiting on the release it looks for,
 * every step of a workspace's update, and each way a worker fleet can stand.
 */

const offer = (run?: Parameters<typeof homeRow>[0]['offer']['run']) => ({
  command: 'launcher update --apply --wait',
  ...(run === undefined ? {} : { run }),
})

describe('Althar’s own update row', () => {
  it('is nothing where none is ready, and a running row while it restarts', () => {
    expect(appRow(null)).toBeNull()
    expect(appRow({ version: '0.11.0', restarting: true })).toMatchObject({
      kind: 'app',
      tone: 'running',
      title: rowsText.restarting('0.11.0'),
      end: { kind: 'spinner' },
      hides: false,
    })
  })

  it('offers Restart where it can, and a fix where it tried and failed', () => {
    const onRestart = vi.fn()
    expect(appRow({ version: '0.11.0', onRestart })).toMatchObject({
      tone: 'offer',
      title: 'Althar 0.11.0 is ready',
      end: { kind: 'press', label: 'Restart', onPress: onRestart },
    })
    expect(appRow({ version: '0.11.0', error: 'The installer stopped.' })).toMatchObject({
      tone: 'failed',
      line: 'The installer stopped.',
      hides: true,
    })
    expect(appRow({ version: '0.11.0', error: 'The installer stopped.' })?.end).toBeUndefined()
  })

  it('installs on quit while tasks run here, with nothing to press', () => {
    expect(appRow({ version: '0.11.0' })).toMatchObject({
      tone: 'quiet',
      line: rowsText.installsOnQuit,
      hides: true,
    })
    expect(appRow({ version: '0.11.0' })?.end).toBeUndefined()
  })
})

describe('the window’s workspace update row', () => {
  const base = { name: 'runner-1', newest: '0.4.0', asking: false, onAsk: vi.fn() }

  it('is nothing while the newest is looked for, or when the workspace already runs it', () => {
    expect(homeRow({ ...base, newest: null, offer: offer() })).toBeNull()
    expect(homeRow({ ...base, newest: null, offer: offer({ state: 'idle' }) })).toBeNull()
    expect(homeRow({ ...base, offer: { command: 'x', release: 'checking' } })).toBeNull()
  })

  it('runs the update by hand where the window cannot, with its command to copy', () => {
    expect(homeRow({ ...base, offer: offer() })).toMatchObject({
      tone: 'offer',
      title: 'runner-1 can update to 0.4.0',
      line: rowsText.byHand('runner-1'),
      end: { kind: 'copy', command: 'launcher update --apply --wait' },
    })
  })

  it('offers the press, asks before tasks stop, and lets the ask go', () => {
    const onUpdate = vi.fn()
    const onAsk = vi.fn()
    expect(homeRow({ ...base, offer: offer({ state: 'idle' }), onUpdate })).toMatchObject({
      tone: 'offer',
      end: { kind: 'press', label: 'Update', onPress: onUpdate },
    })
    expect(homeRow({ ...base, offer: offer({ state: 'idle', busy: 2 }), onUpdate, onAsk })).toMatchObject({
      tone: 'offer',
      line: workspaceWelcomeText.update.busy(2, 'runner-1'),
    })
    const asking = homeRow({ ...base, asking: true, offer: offer({ state: 'idle', busy: 1 }), onUpdate, onAsk })
    expect(asking).toMatchObject({ tone: 'asking', title: workspaceWelcomeText.update.stop(1) })
    expect(asking?.end?.kind).toBe('ask')
    if (asking?.end?.kind === 'ask') {
      asking.end.onPress()
      expect(onAsk).toHaveBeenCalledWith(false)
      expect(onUpdate).toHaveBeenCalledOnce()
      asking.end.onCancel?.()
      expect(onAsk).toHaveBeenCalledTimes(2)
    }
    // A release that moves the data asks its own question, not this one.
    expect(homeRow({ ...base, offer: offer({ state: 'idle', busy: 1, moves: true }), onUpdate, onAsk })).toMatchObject({
      tone: 'offer',
      end: { kind: 'press', label: 'Update' },
    })
    // Nothing to press without an action.
    expect(homeRow({ ...base, offer: offer({ state: 'idle' }) })?.end).toBeUndefined()
  })

  it('asks about moving the workspace’s data, and can cancel it', () => {
    const onUpdate = vi.fn()
    const onCancelUpdate = vi.fn()
    const confirm = homeRow({
      ...base,
      offer: offer({ state: 'confirm', from: '0.3.1', to: '0.4.0', busy: 1 }),
      onUpdate,
      onCancelUpdate,
    })
    expect(confirm).toMatchObject({
      tone: 'asking',
      title: workspaceWelcomeText.update.moves.title('runner-1', '0.4.0'),
      line: workspaceWelcomeText.update.moves.line('runner-1', '0.3.1', 1),
    })
    expect(confirm?.end?.kind).toBe('ask')
    expect(homeRow({ ...base, offer: offer({ state: 'confirm', from: '0.3.1', to: '0.4.0' }) })?.end).toBeUndefined()
  })

  it('follows each step of an update under way, and says why one stopped', () => {
    for (const [step, at] of [
      ['getting', 0],
      ['restarting', 1],
      ['reconnecting', 2],
    ] as const) {
      expect(homeRow({ ...base, offer: offer({ state: 'running', step }) })).toMatchObject({
        tone: 'running',
        title: 'Updating runner-1',
        end: { kind: 'steps', at },
      })
    }
    const onUpdate = vi.fn()
    expect(homeRow({ ...base, offer: offer({ state: 'failed', problem: 'The host did not answer.' }), onUpdate })).toMatchObject({
      tone: 'failed',
      line: 'The host did not answer.',
      end: { kind: 'press', label: 'Try again', onPress: onUpdate },
    })
    expect(homeRow({ ...base, offer: offer({ state: 'failed', problem: 'The host did not answer.' }) })?.end).toBeUndefined()
  })
})

const fleet = (more: Partial<FleetUpdate>): FleetUpdate =>
  ({
    state: 'offer',
    title: 'Workers can update',
    line: 'Three on 0.3.0',
    one: null,
    ids: ['wrk_1', 'wrk_2', 'wrk_3'],
    press: 'Update',
    byHand: false,
    ...more,
  }) as FleetUpdate

describe('the worker fleet’s update row', () => {
  it('is nothing without a fleet, and offers Update where its workspace can ask it', () => {
    const onUpdate = vi.fn()
    expect(workersRow(null, 3, onUpdate, vi.fn())).toBeNull()
    expect(workersRow(fleet({}), 3, onUpdate, vi.fn())).toMatchObject({
      tone: 'offer',
      who: rowsText.workers(3),
      end: { kind: 'press', label: 'Update' },
    })
  })

  it('says a fleet gone from the window’s list, and one that waits, can copy the command or cancel', () => {
    expect(
      workersRow(
        fleet({ one: { workerId: 'wrk_1', name: 'hermes-box' } as unknown as NonNullable<FleetUpdate['one']> }),
        1,
        vi.fn(),
        vi.fn(),
      )?.who,
    ).toBe('hermes-box')
    expect(workersRow(fleet({ state: 'failed', press: undefined }), 3, vi.fn(), vi.fn())?.end).toBeUndefined()
    expect(workersRow(fleet({ state: 'failed', ids: [] }), 3, vi.fn(), vi.fn())?.end).toBeUndefined()
    expect(workersRow(fleet({ state: 'byItself' }), 3, vi.fn(), vi.fn())).toMatchObject({
      tone: 'quiet',
      end: { kind: 'copy' },
    })
    const onCancel = vi.fn()
    const waiting = workersRow(fleet({ state: 'waiting', cancel: 'wrk_3' }), 3, vi.fn(), onCancel)
    expect(waiting).toMatchObject({ tone: 'quiet', end: { kind: 'cancel' } })
    if (waiting?.end?.kind === 'cancel') {
      waiting.end.onPress()
      expect(onCancel).toHaveBeenCalledWith('wrk_3')
    }
    expect(workersRow(fleet({ state: 'waiting' }), 3, vi.fn(), vi.fn())?.end).toBeUndefined()
  })

  it('counts a run’s progress, or names its steps, and is done at the end', () => {
    expect(workersRow(fleet({ state: 'running', done: 1, of: 3 }), 3, vi.fn(), vi.fn())).toMatchObject({
      tone: 'running',
      end: { kind: 'count', done: 1, of: 3 },
    })
    expect(
      workersRow(fleet({ state: 'running', step: { at: 1, names: ['Getting', 'Restarting', 'Checking'] } }), 3, vi.fn(), vi.fn()),
    ).toMatchObject({ tone: 'running', end: { kind: 'steps', at: 1 } })
    expect(workersRow(fleet({ state: 'done' }), 3, vi.fn(), vi.fn())).toMatchObject({ tone: 'done', hides: false })
  })
})
