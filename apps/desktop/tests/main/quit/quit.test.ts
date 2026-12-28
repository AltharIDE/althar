// @vitest-environment node
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { EdgeState } from '../../../src/main/edge/edgeWindows'
import { type AppPreferences, DEFAULT_PREFERENCES } from '../../../src/main/preferences/appPreferences'
import { askingToQuit, inTrayText, type QuitOptions } from '../../../src/main/quit/quit'

/*
 * Closing Althar's last window (DEV-122): off a Mac, where the system shows a
 * tray, Althar stays there with its work, and says where it went once for the
 * profile, in a quiet notification that opens the window; where it shows none,
 * it quits, unless the person chose to keep working in the background. On a
 * Mac it never quits. Nothing of this while Althar is quitting already, or
 * once a window has opened again.
 */

const electron = vi.hoisted(() => {
  // What Vite defines in a build of the main process, which a test doesn't make.
  Object.assign(globalThis, { __ALTHAR_TEST_HOOKS__: false })
  return {
    quits: 0,
    shown: [] as Array<{ readonly title: string; readonly body: string; readonly silent: boolean }>,
    click: undefined as (() => void) | undefined,
    written: [] as Array<[string, unknown]>,
  }
})
vi.mock('electron', () => ({
  app: { quit: () => void electron.quits++ },
  ipcMain: { handle: () => undefined, on: () => undefined, once: () => undefined, removeAllListeners: () => undefined },
  Notification: class {
    static isSupported = () => true
    constructor(readonly options: { readonly title: string; readonly body: string; readonly silent: boolean }) {}
    on(event: string, listener: () => void) {
      if (event === 'click') electron.click = listener
    }
    show() {
      electron.shown.push(this.options)
    }
  },
}))
vi.mock('../../../src/main/preferences/preferences', () => ({
  writeAppPreference: async (_profile: string, key: string, value: unknown) => {
    electron.written.push([key, value])
    return value
  },
}))

const platform = Object.getOwnPropertyDescriptor(process, 'platform')
const on = (system: NodeJS.Platform) => Object.defineProperty(process, 'platform', { value: system })
afterEach(() => {
  if (platform !== undefined) Object.defineProperty(process, 'platform', platform)
  electron.quits = 0
  electron.shown.length = 0
  electron.click = undefined
  electron.written.length = 0
})

/** Lets what closing started run its course: it waits on nothing but promises. */
const settle = () => new Promise((resolve) => setTimeout(resolve, 0))

/** The quit module, on a system that shows a tray or not, with Althar's windows as `open` counts them. */
const quitOn = (tray: boolean, kept: Partial<AppPreferences> = {}, runtime?: QuitOptions['runtime']) => {
  let preferences: AppPreferences = { ...DEFAULT_PREFERENCES, ...kept }
  const state = { open: 0, quitting: false, edgeAsked: 0 }
  const bringForward = vi.fn()
  const edge = (): Promise<EdgeState> => {
    state.edgeAsked++
    return Promise.resolve({ place: 'menu', notch: false, platform: process.platform, tray })
  }
  const quit = askingToQuit({
    runtime: runtime ?? { current: () => undefined, ask: () => Promise.resolve(null), unopened: () => false },
    windows: { all: () => new Set(), count: () => state.open, bringForward },
    edge,
    update: () => null,
    preferences: {
      hold: (some) => {
        preferences = { ...preferences, ...some }
      },
      now: () => preferences,
      read: Promise.resolve(),
    },
    profile: () => '/profile',
    logs: { error: vi.fn() },
    quitting: () => state.quitting,
  })
  return { quit, state, bringForward, preferences: () => preferences }
}

describe('closing the last window', () => {
  it('leaves Althar in the tray where the system shows one, saying so once, quietly', async () => {
    on('linux')
    const { quit, preferences } = quitOn(true)
    quit.lastClosed()
    await settle()
    expect(electron.quits).toBe(0)
    expect(electron.shown).toEqual([{ ...inTrayText, silent: true }])
    expect(preferences().inTraySaid).toBe(true)
    expect(electron.written).toEqual([['inTraySaid', true]])

    // Reopened and closed again: still in the tray, and nothing said again.
    quit.lastClosed()
    await settle()
    expect(electron.quits).toBe(0)
    expect(electron.shown).toHaveLength(1)
  })

  it('opens the window when its notification is pressed', async () => {
    on('win32')
    const { quit, bringForward } = quitOn(true)
    quit.lastClosed()
    await settle()
    electron.click?.()
    expect(bringForward).toHaveBeenCalledOnce()
  })

  it('says nothing where it was said before, on an earlier launch', async () => {
    on('linux')
    const { quit } = quitOn(true, { inTraySaid: true })
    quit.lastClosed()
    await settle()
    expect(electron.quits).toBe(0)
    expect(electron.shown).toEqual([])
  })

  it('quits where the system shows no tray, unless the person chose to keep working in the background', async () => {
    on('linux')
    const bare = quitOn(false)
    bare.quit.lastClosed()
    await settle()
    expect(electron.quits).toBe(1)
    expect(electron.shown).toEqual([])

    const kept = quitOn(false)
    kept.quit.keepOn(true)
    kept.quit.lastClosed()
    await settle()
    expect(electron.quits).toBe(1)
  })

  it('does nothing once a window opened again, or while Althar quits', async () => {
    on('linux')
    const reopened = quitOn(false)
    reopened.quit.lastClosed()
    reopened.state.open = 1
    await settle()

    const quitting = quitOn(true)
    quitting.state.quitting = true
    quitting.quit.lastClosed()
    await settle()

    expect(electron.quits).toBe(0)
    expect(electron.shown).toEqual([])
  })

  it('never quits on a Mac, and doesn’t ask after a tray', async () => {
    on('darwin')
    const { quit, state } = quitOn(false)
    quit.lastClosed()
    await settle()
    expect(electron.quits).toBe(0)
    expect(state.edgeAsked).toBe(0)
  })
})

describe('quitting as the session ends, which ends the runtime too', () => {
  const IDLE = { leads: 0, reviews: 0, runs: 0, left: 0, terminals: 0 }
  type Current = ReturnType<QuitOptions['runtime']['current']>
  const processes = [{}, {}] as unknown as readonly [Current, Current]
  afterEach(() => void vi.useRealTimers())

  it('asks the runtime after the one that went as it was asked, and quits where nothing is at work', async () => {
    vi.useFakeTimers()
    let now = processes[0]
    const { quit, bringForward } = quitOn(
      false,
      {},
      {
        unopened: () => false,
        current: () => now,
        ask: () => {
          if (now === processes[1]) return Promise.resolve(IDLE)
          now = processes[1]
          return new Promise(() => undefined)
        },
      },
    )
    const asked = quit.ask()
    await vi.advanceTimersByTimeAsync(5_000)
    await asked
    expect(electron.quits).toBe(1)
    expect(bringForward).not.toHaveBeenCalled()
  })

  it('asks one that has only just started again, once it can tell', async () => {
    vi.useFakeTimers()
    let asks = 0
    const { quit } = quitOn(
      false,
      {},
      { current: () => processes[1], ask: () => Promise.resolve(++asks < 5 ? null : IDLE), unopened: () => false },
    )
    const asked = quit.ask()
    await vi.advanceTimersByTimeAsync(1_000)
    await asked
    expect(electron.quits).toBe(1)
    expect(asks).toBe(5)
  })
})

describe('quitting where the store couldn’t be opened, as with one a newer Althar moved on', () => {
  it('quits at once: nothing runs in it, and its page has no place for a question', async () => {
    const running = {} as unknown as ReturnType<QuitOptions['runtime']['current']>
    const { quit, bringForward } = quitOn(false, {}, { current: () => running, ask: () => Promise.resolve(null), unopened: () => true })
    await quit.ask()
    expect(electron.quits).toBe(1)
    expect(bringForward).not.toHaveBeenCalled()
  })
})
