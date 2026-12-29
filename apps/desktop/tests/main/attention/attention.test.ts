// @vitest-environment node
import type { AttentionEvent } from '@althar/contracts'
import { setLocale } from '@althar/words'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { DEFAULT_PREFERENCES } from '../../../src/main/preferences/appPreferences'
import { startAttention } from '../../../src/main/attention/attention'

/*
 * What a runtime says needs the person, outside the window: a notification
 * of this computer's runtime says what it said; one of a workspace's starts with
 * the workspace's name as the person keeps it here, which the workspace doesn't say,
 * so a workspace can't pass one of its own off as this computer's. Each workspace's
 * count joins this computer's on the Dock, until it isn't heard. And, for
 * Settings, what became of each notification, a test, and the system's
 * settings for them (DEV-142).
 */

/** A notification as Electron's: what it was made with, what it said of itself, and whether it was closed. */
interface Made {
  readonly options: { title: string; body: string; silent?: boolean; sound?: string }
  readonly say: (event: 'show' | 'failed') => void
  readonly closed: boolean
}

const electron = vi.hoisted(() => ({
  shown: [] as Array<{ title: string; body: string }>,
  badge: [] as Array<number>,
  made: [] as Array<Made>,
  /* What main answers, by channel, as `answer` handles it. */
  answers: new Map<string, (event: unknown, ...args: Array<unknown>) => unknown>(),
  /* What Althar's window was told. */
  told: [] as Array<{ channel: string; args: Array<unknown> }>,
  opened: [] as Array<string>,
  /* The window in front, if any: on this computer's workspace. */
  focused: null as { webContents: { id: number } } | null,
  blocked: [] as Array<string>,
}))
vi.mock('electron', () => {
  const window = {
    isDestroyed: () => false,
    webContents: { id: 1, send: (channel: string, ...args: Array<unknown>) => void electron.told.push({ channel, args }) },
  }
  return {
    app: { setBadgeCount: (count: number) => void electron.badge.push(count) },
    BrowserWindow: { getFocusedWindow: () => electron.focused, getAllWindows: () => [window] },
    ipcMain: {
      handle: (channel: string, handler: (event: unknown, ...args: Array<unknown>) => unknown) => electron.answers.set(channel, handler),
    },
    shell: { openExternal: async (url: string) => void electron.opened.push(url) },
    Notification: class {
      static isSupported = () => true
      readonly listeners = new Map<string, Array<() => void>>()
      closed = false
      constructor(readonly options: Made['options']) {
        electron.made.push(this)
      }
      on(event: string, listener: () => void) {
        this.listeners.set(event, [...(this.listeners.get(event) ?? []), listener])
      }
      close() {
        this.closed = true
      }
      show() {
        electron.shown.push({ title: this.options.title, body: this.options.body })
      }
      say(event: 'show' | 'failed') {
        this.listeners.get(event)?.forEach((listener) => listener())
      }
    },
    powerMonitor: { isOnBatteryPower: () => false, on: () => undefined },
    powerSaveBlocker: { start: (type: string) => electron.blocked.push(type), stop: () => undefined },
  }
})

const PLATFORM = process.platform
/** As if Althar ran on `platform`. */
const on = (platform: NodeJS.Platform) => Object.defineProperty(process, 'platform', { value: platform, configurable: true })
/* The session's bus, which a test of the Flatpak's hold says is missing. */
const bus = vi.hoisted(() => ({ connect: vi.fn() }))
vi.mock(import('../../../src/main/system/sessionBus'), async (actual) => ({ ...(await actual()), connectSessionBus: bus.connect }))

afterEach(() => {
  electron.shown.length = 0
  electron.badge.length = 0
  electron.made.length = 0
  electron.answers.clear()
  electron.told.length = 0
  electron.opened.length = 0
  electron.focused = null
  on(PLATFORM)
  electron.blocked.length = 0
  bus.connect.mockReset()
})

const logs = () => ({ info: vi.fn(), warn: vi.fn() })

const attention = ({ mine = true, sound = null as string | null, flatpak = false, log = logs() } = {}) =>
  startAttention({
    preferences: { now: () => ({ ...DEFAULT_PREFERENCES, notifyCalls: true, badge: true, sound }) },
    workspaceOf: () => 'local',
    openThread: vi.fn(),
    openWorkspaceThread: vi.fn(),
    workspaceName: (workspaceId) => (workspaceId === 'home_1' ? 'studio' : undefined),
    working: vi.fn(),
    waiting: vi.fn(),
    flatpak,
    logs: log,
    mine: () => mine,
  })

/** What a window asks main on `channel`, from Althar's window. */
const ask = (channel: string) => electron.answers.get(channel)?.({ sender: { id: 1 } })

type Nudge = Extract<AttentionEvent, { _tag: 'Nudge' }>

const nudge = (title: string, more: Partial<Pick<Nudge, 'body' | 'copy'>> = {}): AttentionEvent => ({
  _tag: 'Nudge',
  kind: 'call',
  key: 'call_1',
  title,
  body: 'Answer it.',
  threadId: 'thr_1',
  ...more,
})

describe('what needs the person, outside the window', () => {
  it('names the workspace a workspace’s notification is from, as the person keeps it, and only a workspace’s', () => {
    const heard = attention()
    heard.heard(nudge('Althar needs you'))
    heard.workspaceHeard('home_1', nudge('Althar needs you'))
    heard.workspaceHeard('home_2', nudge('Althar needs you'))
    expect(electron.shown.map((one) => one.title)).toEqual([
      'Althar needs you',
      'studio: Althar needs you',
      'Another computer: Althar needs you',
    ])
  })

  it('says a notification’s body in the app’s language by the sentence it names, else as the workspace wrote it', () => {
    const heard = attention()
    heard.heard(nudge('Fix the bar', { body: 'Ready: Did it.', copy: { key: 'ready', with: { said: 'Did it.' } } }))
    heard.workspaceHeard('home_1', nudge('Fix the bar', { body: 'Something newer', copy: { key: 'somethingNewer' } }))
    setLocale('pseudo')
    heard.heard(nudge('Fix the bar', { body: 'Ready: Did it.', copy: { key: 'ready', with: { said: 'Did it.' } } }))
    setLocale('en')
    const [english, newer, pseudo] = electron.shown.map((one) => one.body)
    expect([english, newer]).toEqual(['Ready: Did it.', 'Something newer'])
    // The pseudo-locale marks each sentence it says: this one was said here, from the locale.
    expect(pseudo).toMatch(/^⟦.*⟧$/)
  })

  it('counts each workspace’s waiting on the Dock with this computer’s, until the workspace isn’t heard', () => {
    const heard = attention()
    heard.heard({ _tag: 'Waiting', count: 2 })
    heard.workspaceHeard('home_1', { _tag: 'Waiting', count: 3 })
    expect(heard.waiting()).toBe(5)
    heard.workspaceGone('home_1')
    expect(electron.badge.at(-1)).toBe(2)
  })
})

describe('keeping this computer awake while work runs', () => {
  it('holds by the system’s app-suspension blocker outside a Flatpak, and never asks the session bus', () => {
    const heard = attention()
    heard.wants({ ...DEFAULT_PREFERENCES, keepAwake: true })
    heard.heard({ _tag: 'Working', working: true })
    expect(electron.blocked).toEqual(['prevent-app-suspension'])
    expect(bus.connect).not.toHaveBeenCalled()
    expect(ask('althar:awake-refused')).toBe(false)
  })

  it('in a Flatpak holds through the Inhibit portal; where it can’t, tells every window and the log, and answers so', async () => {
    bus.connect.mockRejectedValue(new Error('No session bus to connect to'))
    const log = logs()
    const heard = attention({ flatpak: true, log })
    heard.wants({ ...DEFAULT_PREFERENCES, keepAwake: true })
    heard.heard({ _tag: 'Working', working: true })
    expect(electron.blocked).toEqual([])
    await vi.waitFor(() => expect(electron.told).toEqual([{ channel: 'althar:awake-refused', args: [true] }]))
    expect(log.warn).toHaveBeenCalledExactlyOnceWith('This computer can’t be kept awake', { why: 'No session bus to connect to' })
    expect(ask('althar:awake-refused')).toBe(true)
  })
})

describe('whether the system shows Althar’s notifications, for Settings', () => {
  it('is not known on a Mac until a notification says, then each one tells Althar’s windows', () => {
    on('darwin')
    const heard = attention()
    expect(ask('althar:notifications-state')).toEqual({ platform: 'darwin', notifications: 'unknown', settings: true })
    heard.heard(nudge('Althar needs you'))
    electron.made.at(-1)?.say('failed')
    expect(ask('althar:notifications-state')).toEqual({ platform: 'darwin', notifications: 'refused', settings: true })
    expect(electron.told).toEqual([
      { channel: 'althar:notifications', args: [{ platform: 'darwin', notifications: 'refused', settings: true }] },
    ])
  })

  it('sends a test with the person’s sound, though the window is in front, and hears what became of it', () => {
    on('darwin')
    electron.focused = { webContents: { id: 1 } }
    attention({ sound: 'Glass' })
    ask('althar:notifications-test')
    expect(electron.made.map((one) => one.options)).toEqual([
      { title: 'Notifications are on', body: 'This is how Althar tells you something needs you.', silent: false, sound: 'Glass' },
    ])
    electron.made[0]?.say('show')
    expect(ask('althar:notifications-state')).toMatchObject({ notifications: 'allowed' })
    // A second test takes the first one's place.
    ask('althar:notifications-test')
    expect(electron.made[0]?.closed).toBe(true)
    expect(electron.made).toHaveLength(2)
  })

  it('opens the system’s notification settings, and forgets what was heard, which may change there', async () => {
    on('darwin')
    attention()
    ask('althar:notifications-test')
    electron.made[0]?.say('failed')
    expect(await ask('althar:notifications-settings')).toBe(true)
    expect(electron.opened).toEqual(['x-apple.systempreferences:com.apple.preference.notifications'])
    expect(ask('althar:notifications-state')).toMatchObject({ notifications: 'unknown' })
  })

  it('has no settings to open on Linux', async () => {
    on('linux')
    attention()
    expect(ask('althar:notifications-state')).toEqual({ platform: 'linux', notifications: 'unknown', settings: false })
    expect(await ask('althar:notifications-settings')).toBe(false)
    expect(electron.opened).toEqual([])
  })

  it('sends no test and opens nothing for a page that isn’t Althar’s window', async () => {
    on('darwin')
    attention({ mine: false })
    ask('althar:notifications-test')
    expect(await ask('althar:notifications-settings')).toBe(false)
    expect(electron.made).toEqual([])
    expect(electron.opened).toEqual([])
  })
})
