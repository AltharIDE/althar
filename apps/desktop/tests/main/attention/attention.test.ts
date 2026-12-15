// @vitest-environment node
import type { AttentionEvent } from '@althar/contracts'
import { setLocale } from '@althar/words'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { DEFAULT_PREFERENCES } from '../../../src/main/preferences/appPreferences'
import { startAttention } from '../../../src/main/attention/attention'

/*
 * What a runtime says needs the person, outside the window: a notification
 * of this computer's runtime says what it said; one of a home's starts with
 * the home's name as the person keeps it here, which the home doesn't say,
 * so a home can't pass one of its own off as this computer's. Each home's
 * count joins this computer's on the Dock, until it isn't heard.
 */

const electron = vi.hoisted(() => ({
  shown: [] as Array<{ title: string; body: string }>,
  badge: [] as Array<number>,
}))
vi.mock('electron', () => ({
  app: { setBadgeCount: (count: number) => void electron.badge.push(count) },
  BrowserWindow: { getFocusedWindow: () => null },
  Notification: class {
    static isSupported = () => true
    constructor(readonly options: { title: string; body: string }) {}
    on() {}
    close() {}
    show() {
      electron.shown.push({ title: this.options.title, body: this.options.body })
    }
  },
  powerMonitor: { isOnBatteryPower: () => false, on: () => undefined },
  powerSaveBlocker: { start: () => 1, stop: () => undefined },
}))

afterEach(() => {
  electron.shown.length = 0
  electron.badge.length = 0
})

const attention = () =>
  startAttention({
    preferences: { now: () => ({ ...DEFAULT_PREFERENCES, notifyCalls: true, badge: true }) },
    homeOf: () => 'local',
    openThread: vi.fn(),
    openHomeThread: vi.fn(),
    homeName: (homeId) => (homeId === 'home_1' ? 'studio' : undefined),
    working: vi.fn(),
    waiting: vi.fn(),
  })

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
  it('names the home a home’s notification is from, as the person keeps it, and only a home’s', () => {
    const heard = attention()
    heard.heard(nudge('Althar needs you'))
    heard.homeHeard('home_1', nudge('Althar needs you'))
    heard.homeHeard('home_2', nudge('Althar needs you'))
    expect(electron.shown.map((one) => one.title)).toEqual([
      'Althar needs you',
      'studio: Althar needs you',
      'Another computer: Althar needs you',
    ])
  })

  it('says a notification’s body in the app’s language by the sentence it names, else as the home wrote it', () => {
    const heard = attention()
    heard.heard(nudge('Fix the bar', { body: 'Ready: Did it.', copy: { key: 'ready', with: { said: 'Did it.' } } }))
    heard.homeHeard('home_1', nudge('Fix the bar', { body: 'Something newer', copy: { key: 'somethingNewer' } }))
    setLocale('pseudo')
    heard.heard(nudge('Fix the bar', { body: 'Ready: Did it.', copy: { key: 'ready', with: { said: 'Did it.' } } }))
    setLocale('en')
    const [english, newer, pseudo] = electron.shown.map((one) => one.body)
    expect([english, newer]).toEqual(['Ready: Did it.', 'Something newer'])
    // The pseudo-locale marks each sentence it says: this one was said here, from the locale.
    expect(pseudo).toMatch(/^⟦.*⟧$/)
  })

  it('counts each home’s waiting on the Dock with this computer’s, until the home isn’t heard', () => {
    const heard = attention()
    heard.heard({ _tag: 'Waiting', count: 2 })
    heard.homeHeard('home_1', { _tag: 'Waiting', count: 3 })
    expect(heard.waiting()).toBe(5)
    heard.homeGone('home_1')
    expect(electron.badge.at(-1)).toBe(2)
  })
})
