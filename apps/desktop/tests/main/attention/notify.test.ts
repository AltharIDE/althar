// @vitest-environment node
import { describe, expect, it } from 'vitest'

import { NOTIFICATION_SETTINGS, notificationsHeard, type Telling } from '../../../src/main/attention/notify'

/*
 * Whether the system shows Althar's notifications, as each one says (DEV-142):
 * no system lets Althar ask, so what became of the last one stands, and only
 * what it means on that system is claimed.
 */

/** A notification as Electron's says what became of it: shown, or turned away. */
const notification = () => {
  const listeners = new Map<string, Array<() => void>>()
  const made: Telling & { readonly say: (event: 'show' | 'failed') => void } = {
    on: (event, listener) => listeners.set(event, [...(listeners.get(event) ?? []), listener]),
    say: (event) => listeners.get(event)?.forEach((listener) => listener()),
  }
  return made
}

const heard = (platform: NodeJS.Platform) => {
  const changes: Array<string> = []
  const allowed = notificationsHeard(platform, (now) => void changes.push(now))
  const sent = (...says: Array<'show' | 'failed'>) => {
    const one = notification()
    allowed.watch(one)
    for (const event of says) one.say(event)
  }
  return { allowed, changes, sent }
}

describe('whether the system shows Althar’s notifications', () => {
  it('is not known before one is sent', () => {
    for (const platform of ['darwin', 'win32', 'linux'] as const) expect(heard(platform).allowed.now()).toBe('unknown')
  })

  it('on a Mac, is on once one shows, and off once one is turned away, saying each change once', () => {
    const { allowed, changes, sent } = heard('darwin')
    sent('failed')
    expect(allowed.now()).toBe('refused')
    sent('failed')
    sent('show')
    expect(allowed.now()).toBe('allowed')
    sent('show')
    expect(changes).toEqual(['refused', 'allowed'])
  })

  it('on Windows, is off once one is turned away, even after it showed, and never claimed on', () => {
    const { allowed, changes, sent } = heard('win32')
    sent('show')
    expect(allowed.now()).toBe('unknown')
    // Windows may show one and then fail it.
    sent('show', 'failed')
    expect(allowed.now()).toBe('refused')
    // One shown after a refusal says only that the refusal no longer holds.
    sent('show')
    expect(allowed.now()).toBe('unknown')
    expect(changes).toEqual(['refused', 'unknown'])
  })

  it('on Linux, is never known', () => {
    const { allowed, changes, sent } = heard('linux')
    sent('show')
    expect(allowed.now()).toBe('unknown')
    expect(changes).toEqual([])
  })

  it('is forgotten once the person goes to the system’s settings, where they may change it', () => {
    const { allowed, changes, sent } = heard('darwin')
    sent('failed')
    allowed.forget()
    expect(allowed.now()).toBe('unknown')
    expect(changes).toEqual(['refused', 'unknown'])
  })

  it('opens the system’s notification settings on a Mac and Windows, and has none to open on Linux', () => {
    expect(NOTIFICATION_SETTINGS.darwin).toMatch(/^x-apple\.systempreferences:com\.apple\.preference\.notifications$/)
    expect(NOTIFICATION_SETTINGS.win32).toBe('ms-settings:notifications')
    expect(NOTIFICATION_SETTINGS.linux).toBeUndefined()
  })
})
