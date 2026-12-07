import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { beforeEach, describe, expect, it, vi } from 'vitest'

import { featuresIn } from '../../../src/main/preferences/featureFlags'
import { holdFeatureFlags } from '../../../src/main/preferences/heldFeatureFlags'

/* The feature flags as main holds them: kept in the profile's desktop.json in a build from source; all off in a packaged app. */

const answered = vi.hoisted(() => new Map<string, (...args: Array<unknown>) => unknown>())
const readNow = vi.hoisted(() => new Map<string, (...args: Array<unknown>) => unknown>())
vi.mock('electron', () => ({
  ipcMain: {
    handle: (channel: string, handler: (...args: Array<unknown>) => unknown) => void answered.set(channel, handler),
    on: (channel: string, handler: (...args: Array<unknown>) => unknown) => void readNow.set(channel, handler),
  },
}))

/** What a page loading now reads, as its preload asks main at once (`althar:features-now`). */
const pageReads = () => {
  const event: { returnValue?: unknown } = {}
  readNow.get('althar:features-now')?.(event)
  return featuresIn(event.returnValue)
}

/** A profile whose desktop.json keeps accounts on, as a developer's computer that turned them on does. */
const keptOn = () => {
  const profile = mkdtempSync(join(tmpdir(), 'althar-flags-'))
  writeFileSync(join(profile, 'desktop.json'), JSON.stringify({ appearance: 'dark', featureFlags: { accounts: true } }))
  return profile
}

beforeEach(() => {
  answered.clear()
  readNow.clear()
})

describe('feature flags', () => {
  it('are all off in a packaged app, whatever the profile keeps, with no way to turn one on', () => {
    const changed = vi.fn()
    const flags = holdFeatureFlags({ dev: false, profile: keptOn, changed })
    expect(flags.now()).toEqual({ accounts: false })
    expect(flags.on('accounts')).toBe(false)
    // Nothing answers a change, and a window is handed no way to make one.
    expect(answered.has('althar:set-feature-flag')).toBe(false)
    expect(pageReads()).toEqual({ flags: { accounts: false }, dev: false })
  })

  it('are as the profile keeps them in a build from source, off where it keeps none', () => {
    expect(holdFeatureFlags({ dev: true, profile: keptOn, changed: vi.fn() }).now()).toEqual({ accounts: true })
    const fresh = mkdtempSync(join(tmpdir(), 'althar-flags-'))
    const flags = holdFeatureFlags({ dev: true, profile: () => fresh, changed: vi.fn() })
    expect(flags.now()).toEqual({ accounts: false })
    expect(pageReads()).toEqual({ flags: { accounts: false }, dev: true })
  })

  it('keep a change for the next launch beside the other preferences, then act on it', async () => {
    const profile = keptOn()
    const changed = vi.fn()
    const flags = holdFeatureFlags({ dev: true, profile: () => profile, changed })
    const set = answered.get('althar:set-feature-flag')!
    expect(await set({}, 'accounts', false)).toEqual({ accounts: false })
    expect(changed).toHaveBeenCalledWith({ accounts: false })
    expect(flags.on('accounts')).toBe(false)
    // A page loaded again now, a window reloaded say, reads it as it is now, not as its window opened.
    expect(pageReads()).toEqual({ flags: { accounts: false }, dev: true })
    expect(JSON.parse(readFileSync(join(profile, 'desktop.json'), 'utf8'))).toEqual({
      appearance: 'dark',
      featureFlags: { accounts: false },
    })
    // Kept across a restart.
    expect(holdFeatureFlags({ dev: true, profile: () => profile, changed: vi.fn() }).now()).toEqual({ accounts: false })
    // A flag Althar doesn't have, or a value that isn't on or off, is refused and changes nothing.
    await expect(Promise.resolve().then(() => set({}, 'cloudHomes', true))).rejects.toThrow('no feature flag')
    await expect(Promise.resolve().then(() => set({}, 'accounts', 'yes'))).rejects.toThrow('no feature flag')
    expect(changed).toHaveBeenCalledTimes(1)
  })
})
