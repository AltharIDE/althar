import { beforeEach, describe, expect, it, vi } from 'vitest'

/*
 * What main sends as `althar:draft-link` reaches the window's listener: held for a page that listens later, as a window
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
  return handlers.get('althar:draft-link')!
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
    const stop = exposed.onDraftLink(listener)
    send({}, { kind: 'draft', project: 'acme/api', text: 'Then' })
    expect(listener.mock.calls).toEqual([
      [{ kind: 'draft', project: 'acme/api', text: 'First' }],
      [{ kind: 'refused', why: 'too-long' }],
      [{ kind: 'draft', project: 'acme/api', text: 'Then' }],
    ])
    // Held once: a page that listens again isn't handed them twice.
    stop()
    const again = vi.fn()
    exposed.onDraftLink(again)
    expect(again).not.toHaveBeenCalled()
  })

  it('passes on nothing that isn’t a link main read', async () => {
    const send = await load()
    const listener = vi.fn()
    exposed.onDraftLink(listener)
    send({}, 'althar://new?project=acme/api')
    send({}, { kind: 'draft', project: 'acme/api' })
    send({}, null)
    expect(listener).not.toHaveBeenCalled()
  })
})
