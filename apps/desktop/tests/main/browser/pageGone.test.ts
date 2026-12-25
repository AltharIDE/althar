// @vitest-environment node
import { EventEmitter } from 'node:events'

import { expect, it, vi } from 'vitest'

/* A page drawn for a screenshot whose process goes: what was asked of it fails at once, where it would have been waited for. */

vi.mock('electron', async () => {
  const { EventEmitter: Emitter } = await import('node:events')
  const never = () => new Promise(() => {})
  class FakeWindow extends Emitter {
    readonly webContents = Object.assign(new Emitter(), {
      setAudioMuted: () => {},
      setWindowOpenHandler: () => {},
      executeJavaScript: never,
      capturePage: never,
    })
    loadURL = never
    isDestroyed = () => false
    destroy = () => {}
    constructor() {
      super()
      made.push(this)
    }
  }
  const session = {
    setPermissionRequestHandler: () => {},
    setPermissionCheckHandler: () => {},
    on: () => {},
    clearStorageData: async () => {},
  }
  return { BrowserWindow: FakeWindow, session: { fromPartition: () => session } }
})
const made = vi.hoisted(() => [] as Array<{ readonly webContents: unknown }>)

const { pageWindow } = await import('../../../src/main/browser/screenshotWindow')

it('fails its load, its scripts and its picture', async () => {
  const page = pageWindow(100, 100, () => true)
  const asked = [page.load('http://localhost/'), page.run('1'), page.capture()]
  ;(made[0]!.webContents as EventEmitter).emit('render-process-gone', {}, { reason: 'oom', exitCode: 5 })
  for (const one of asked) await expect(one).rejects.toThrow('The page stopped (oom)')
  page.close()
})
