// @vitest-environment node
import { EventEmitter } from 'node:events'
import { setImmediate as nextTurn } from 'node:timers/promises'

import { describe, expect, it, vi } from 'vitest'

/*
 * A run's preview on a worker, opened from the Althar window (workerPreview.ts): in a window of its own, made once the
 * window's own open handler has answered, not as that window's child, and once for a run however often it's pressed.
 */

const made = vi.hoisted(() => ({
  windows: [] as Array<{ options: Record<string, unknown>; loaded: string[]; emit: (event: string) => boolean }>,
  /** What loading the run's page does: by default it loads. */
  load: async (_url: string) => {},
}))

vi.mock('electron', async () => {
  const { EventEmitter: Emitter } = await import('node:events')
  class FakeWindow extends Emitter {
    readonly webContents = Object.assign(new Emitter(), { id: 2, setWindowOpenHandler: () => {}, isDestroyed: () => false })
    constructor(readonly options: Record<string, unknown>) {
      super()
      made.windows.push(this)
    }
    isDestroyed = () => false
    show = vi.fn()
    focus = vi.fn()
    readonly loaded: string[] = []
    close = () => this.emit('closed')
    loadURL = async (url: string) => {
      this.loaded.push(url)
      if (!url.startsWith('data:')) await made.load(url)
    }
  }
  return {
    BrowserWindow: FakeWindow,
    session: {
      fromPartition: () => ({
        setPermissionRequestHandler: () => {},
        setPermissionCheckHandler: () => {},
        on: () => {},
        clearStorageData: async () => {},
        webRequest: { onBeforeRequest: () => {}, onBeforeSendHeaders: () => {} },
      }),
    },
  }
})

const { workerPreviews } = await import('../../../src/main/browser/workerPreview')

const address = `althar-preview://proc_${'a'.repeat(32)}.proj_${'b'.repeat(32)}/`
const owner = () =>
  Object.assign(new EventEmitter(), {
    isDestroyed: () => false,
    webContents: Object.assign(new EventEmitter(), { id: 1, isDestroyed: () => false }),
  }) as unknown as Electron.BrowserWindow

describe('a worker run’s preview', () => {
  it('opens in a window of its own once the Althar window’s open handler has answered, once however often it’s pressed', async () => {
    made.windows.length = 0
    // The workspace is never reached here: the preview's own connection waits.
    const show = workerPreviews(() => new Promise(() => {}))
    const window = owner()
    expect(show(window, 'https://example.com/')).toBe(false)
    expect(show(window, address)).toBe(true)
    expect(show(window, address)).toBe(true)
    // Not inside the handler that asked.
    expect(made.windows).toHaveLength(0)
    await nextTurn()
    expect(made.windows).toHaveLength(1)
    expect(made.windows[0]?.options).not.toHaveProperty('parent')
    expect(made.windows[0]?.options).toMatchObject({ title: 'Preview', webPreferences: { sandbox: true, nodeIntegration: false } })
    // Pressed again, the same window comes forward.
    expect(show(window, address)).toBe(true)
    await nextTurn()
    expect(made.windows).toHaveLength(1)
  })

  it('opens nothing for a window gone before it could', async () => {
    made.windows.length = 0
    const show = workerPreviews(() => new Promise(() => {}))
    const window = owner()
    Object.assign(window, { isDestroyed: () => true })
    expect(show(window, address)).toBe(true)
    await nextTurn()
    expect(made.windows).toHaveLength(0)
  })

  it('says why in the window, rather than staying blank, where its page doesn’t load', async () => {
    made.windows.length = 0
    made.load = async () => {
      throw Object.assign(new Error('net::ERR_CONNECTION_REFUSED'), { code: 'ERR_CONNECTION_REFUSED' })
    }
    try {
      const show = workerPreviews(() => new Promise(() => {}))
      expect(show(owner(), address)).toBe(true)
      await vi.waitFor(() => expect(made.windows[0]?.loaded).toHaveLength(2))
      const [page, reason] = made.windows[0]?.loaded ?? []
      expect(page).toMatch(/^http:\/\/127\.0\.0\.1:\d+\/$/)
      expect(decodeURIComponent(reason ?? '')).toContain('This preview isn’t answering.')
      made.windows[0]?.emit('closed')
    } finally {
      made.load = async () => {}
    }
  })
})
