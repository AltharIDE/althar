import { beforeEach, describe, expect, it, vi } from 'vitest'

/*
 * What main sends as `althar:link` reaches the window's listener: held for a page that listens later, as a window
 * Althar just opened on a link has none yet. Each test loads the preload afresh.
 */

const handlers = new Map<string, (...args: unknown[]) => void>()
const exposed: Record<string, any> = {}

vi.mock('electron', () => ({
  contextBridge: { exposeInMainWorld: (_name: string, api: unknown) => Object.assign(exposed, api) },
  ipcRenderer: {
    on: (channel: string, handler: (...args: unknown[]) => void) => void handlers.set(channel, handler),
    send: vi.fn(),
    invoke: vi.fn(async () => undefined),
    removeListener: vi.fn(),
  },
  webFrame: { setZoomFactor: vi.fn() },
}))

const load = async () => {
  await import('../../../../src/preload/preload')
  return handlers.get('althar:link')!
}

describe('the links the preload forwards', () => {
  beforeEach(() => {
    vi.resetModules()
    handlers.clear()
  })

  it('holds those that came before the page listened, then hands each on as it comes', async () => {
    const send = await load()
    send({}, { kind: 'draft', project: 'acme/api', text: 'First' })
    send({}, { kind: 'refused', why: 'too-long' })
    const listener = vi.fn()
    const stop = exposed.onLink(listener)
    send({}, { kind: 'draft', project: 'acme/api', text: 'Then' })
    expect(listener.mock.calls).toEqual([
      [{ kind: 'draft', project: 'acme/api', text: 'First' }, undefined],
      [{ kind: 'refused', why: 'too-long' }, undefined],
      [{ kind: 'draft', project: 'acme/api', text: 'Then' }, undefined],
    ])
    // Held once: a page that listens again isn't handed them twice.
    stop()
    const again = vi.fn()
    exposed.onLink(again)
    expect(again).not.toHaveBeenCalled()
  })

  it('hands a task’s link on with the homes it was looked for on, and passes on nothing unread', async () => {
    const send = await load()
    const listener = vi.fn()
    exposed.onLink(listener)
    const task = { kind: 'task', task: `task_${'a1'.repeat(16)}`, project: null }
    send({}, task, { hunt: 1, tried: ['local'], nowhere: true, unreached: true, unsearched: false })
    send({}, task, { hunt: 1, tried: [1], nowhere: true })
    send({}, { kind: 'task', task: 7, project: null })
    expect(listener.mock.calls).toEqual([
      [task, { hunt: 1, tried: ['local'], nowhere: true, unreached: true, unsearched: false }],
      [task, undefined],
    ])
  })

  it('passes on nothing that isn’t a link main read', async () => {
    const send = await load()
    const listener = vi.fn()
    exposed.onLink(listener)
    send({}, 'althar://new?project=acme/api')
    send({}, { kind: 'draft', project: 'acme/api' })
    send({}, null)
    expect(listener).not.toHaveBeenCalled()
  })
})
