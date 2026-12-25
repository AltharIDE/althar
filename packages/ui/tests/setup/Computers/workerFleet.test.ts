import { describe, expect, it } from 'vitest'

import { fleetUpdate, shortUpdate, type UpdatingWorker, type WorkerUpdateView } from '../../../src/setup/Computers/workerUpdate'

const worker = (id: string, update: WorkerUpdateView | undefined, task?: string | null): UpdatingWorker => ({
  id,
  name: id,
  ...(task === undefined ? {} : { tasks: task === null ? [] : [{ title: task }] }),
  ...(update === undefined ? {} : { update }),
})

describe('a fleet’s update, said once', () => {
  it('says nothing where no worker has an update', () => {
    expect(fleetUpdate([])).toBeNull()
    expect(fleetUpdate([worker('a', undefined)])).toBeNull()
    expect(shortUpdate(undefined, 'a')).toBeNull()
  })

  it('says one worker’s update in that worker’s words', () => {
    expect(fleetUpdate([worker('ada', { state: 'offer', to: '2', from: '1' })])).toMatchObject({
      state: 'offer',
      title: 'ada can update to 2',
      line: 'From 1. It restarts once, in about a minute.',
      press: 'Update',
    })
    expect(fleetUpdate([worker('ada', { state: 'offer', to: '2' }, 'the poll')])).toMatchObject({
      line: 'It’s at work on the poll. It updates once that’s done, before its next task.',
      press: 'Update once free',
    })
    expect(fleetUpdate([worker('ada', { state: 'byItself', to: '2' })])).toMatchObject({ state: 'byItself', byHand: true })
    expect(fleetUpdate([worker('ada', { state: 'afterTask', to: '2' }, 'the poll')])).toMatchObject({
      state: 'waiting',
      line: 'Once the poll is done, before its next task.',
      cancel: 'ada',
    })
    // No task of its workspace's to name: asked and not yet told, or told and something of its own still runs there.
    expect(fleetUpdate([worker('ada', { state: 'afterTask', to: '2' })])).toMatchObject({
      title: 'Asking ada to update',
      line: 'It updates once nothing runs on it.',
      anyway: ['ada'],
    })
    expect(fleetUpdate([worker('ada', { state: 'afterTask', to: '2', busy: true })])).toMatchObject({
      title: 'ada updates once it’s free',
      line: 'Something still runs on it.',
      anyway: ['ada'],
    })
    expect(fleetUpdate([worker('ada', { state: 'whenOnline', to: '2' })])).toMatchObject({
      state: 'waiting',
      title: 'ada updates when it connects',
    })
    expect(fleetUpdate([worker('ada', { state: 'running', to: '2', step: 'starting', note: 'Cancel was too late' })])).toMatchObject({
      line: 'Cancel was too late',
      step: { at: 0 },
    })
    expect(fleetUpdate([worker('ada', { state: 'running', to: '2', step: 'restarting' })])).toMatchObject({
      line: 'Restarting ada',
      step: { at: 1 },
    })
    expect(fleetUpdate([worker('ada', { state: 'done', version: '2' })])).toMatchObject({ state: 'done', title: 'ada is on 2' })
    expect(fleetUpdate([worker('ada', { state: 'failed', to: '2', message: 'disk full' })])).toMatchObject({
      state: 'failed',
      line: 'disk full',
      press: 'Try again',
    })
  })

  it('says several together: who failed, who is updating, and who can', () => {
    const failed = [
      worker('ada', { state: 'failed', to: '2', message: 'disk full' }),
      worker('grace', { state: 'failed', to: '2', message: 'no route' }),
    ]
    expect(fleetUpdate(failed)).toMatchObject({ state: 'failed', title: 'Couldn’t update 2 workers', one: null })
    expect(fleetUpdate([failed[0]!, worker('bea', { state: 'done', version: '2' })])).toMatchObject({
      state: 'failed',
      one: { id: 'ada' },
      line: 'disk full 1 on 2',
    })
    expect(
      fleetUpdate([
        worker('ada', { state: 'running', to: '2', step: 'starting' }),
        worker('bea', { state: 'done', version: '2' }),
        worker('cy', { state: 'failed', to: '2', message: 'no' }),
        worker('dee', { state: 'afterTask', to: '2' }),
        worker('eve', { state: 'whenOnline', to: '2' }),
      ]),
    ).toMatchObject({ state: 'running', title: 'Updating 5 workers', done: 1, of: 5, line: expect.stringContaining('cy couldn’t') })
    expect(
      fleetUpdate([
        worker('ada', { state: 'offer', to: '2' }, 'poll'),
        worker('bea', { state: 'offer', to: '2' }),
        worker('cy', { state: 'byItself', to: '2' }),
      ]),
    ).toMatchObject({
      state: 'offer',
      title: '2 workers can update to 2',
      press: 'Update all',
      line: expect.stringContaining('1 more can’t be asked to update'),
    })
    expect(fleetUpdate([worker('ada', { state: 'offer', to: '2' }), worker('bea', { state: 'offer', to: '2' })])).toMatchObject({
      line: 'Each restarts once, between its tasks.',
    })
    expect(
      fleetUpdate([
        worker('ada', { state: 'offer', to: '2' }, 'poll'),
        worker('bea', { state: 'byItself', to: '2' }),
        worker('cy', { state: 'byItself', to: '2' }),
      ]),
    ).toMatchObject({ title: 'ada can update to 2', line: expect.stringContaining('2 more can’t be asked to update') })
    expect(fleetUpdate([worker('ada', { state: 'byItself', to: '2' }), worker('bea', { state: 'byItself', to: '2' })])).toMatchObject({
      state: 'byItself',
      one: null,
    })
    expect(fleetUpdate([worker('ada', { state: 'afterTask', to: '2' }), worker('bea', { state: 'done', version: '2' })])).toMatchObject({
      state: 'waiting',
      title: 'ada updates once its tasks are done',
      cancel: 'ada',
    })
    expect(fleetUpdate([worker('ada', { state: 'whenOnline', to: '2' }), worker('bea', { state: 'done', version: '2' })])).toMatchObject({
      title: 'ada updates when it connects',
    })
    expect(fleetUpdate([worker('ada', { state: 'afterTask', to: '2' }), worker('bea', { state: 'whenOnline', to: '2' })])).toMatchObject({
      title: '2 workers update after their tasks',
    })
    expect(fleetUpdate([worker('ada', { state: 'whenOnline', to: '2' }), worker('bea', { state: 'whenOnline', to: '2' })])).toMatchObject({
      title: '2 workers update when they connect',
    })
    expect(fleetUpdate([worker('ada', { state: 'done', version: '2' }), worker('bea', { state: 'done', version: '2' })])).toMatchObject({
      state: 'done',
      title: 'Your workers are on 2',
    })
  })

  it('says one worker’s update in a few words under where it stands', () => {
    expect(shortUpdate({ state: 'running', to: '2', step: 'starting' }, 'ada')).toBe('Starting the update to 2')
    expect(shortUpdate({ state: 'running', to: '2', step: 'restarting' }, 'ada')).toBe('Restarting ada')
    expect(shortUpdate({ state: 'offer', to: '2' }, 'ada')).toBe('Can update to 2')
    expect(shortUpdate({ state: 'done', version: '2' }, 'ada')).toBe('Updated to 2')
    expect(shortUpdate({ state: 'failed', to: '2', message: 'no' }, 'ada')).toBe('Couldn’t update')
    expect(shortUpdate({ state: 'byItself', to: '2' }, 'ada')).toBe('Can update to 2 by hand')
    expect(shortUpdate({ state: 'afterTask', to: '2' }, 'ada')).toBe('Updates once it’s free')
    expect(shortUpdate({ state: 'whenOnline', to: '2' }, 'ada')).toBe('Updates when it connects')
  })
})
