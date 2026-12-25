import { mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { describe, expect, it, vi } from 'vitest'

import { DEFAULT_PREFERENCES, holds, isPreferenceKey, preferencesIn } from '../../../src/main/preferences/appPreferences'
import { keepingAwake } from '../../../src/main/attention/awake'
import { dockCount, notificationsShown, soundOf, tells } from '../../../src/main/attention/notify'
import { alertSounds, playSound } from '../../../src/main/system/sounds'
import { readAppPreferences, writeAppPreference } from '../../../src/main/preferences/preferences'

/* The app's own preferences, kept by the main process in the profile's desktop.json, and what it does with them. */

const profile = () => mkdtempSync(join(tmpdir(), 'althar-preferences-'))

describe('the app’s preferences kept in the profile', () => {
  it('start awake while plugged in, every notification on, the count on, silent with no sound to go back to, the first editor found, the load in the bar, usage data and crash reports on, light or dark as the system is, not opening at login, letting the command line in, thread links opening beside the conversation, and pages keeping cookies until their task is done', async () => {
    expect(await readAppPreferences(profile())).toEqual({
      language: 'system',
      keepAwake: true,
      awakeOnBattery: false,
      editor: null,
      notifyCalls: true,
      notifyReady: true,
      notifyStopped: true,
      badge: true,
      sound: null,
      lastSound: null,
      showLoad: true,
      usageData: true,
      crashReports: true,
      appearance: 'light',
      accent: 'althar',
      openAtLogin: false,
      commandLine: true,
      keepWorkingOnClose: false,
      inTraySaid: false,
      browserLinks: 'local',
      browserCookies: 'task',
      taskFolders: null,
      taskFoldersEarlier: [],
      homesExperimentalSaid: false,
    })
  })

  it('hold where task folders go by a full path on any platform, and earlier places, at most five', () => {
    for (const folder of [null, '/Volumes/Studio SSD/Althar', 'D:\\Althar', 'C:/Users/sam/Althar', '\\\\nas\\share\\Althar'])
      expect(holds('taskFolders', folder)).toBe(true)
    for (const folder of ['Althar', '~/Althar', '', 3]) expect(holds('taskFolders', folder)).toBe(false)
    expect(holds('taskFoldersEarlier', ['/a', 'D:\\b'])).toBe(true)
    expect(holds('taskFoldersEarlier', ['/a', 'b'])).toBe(false)
    expect(holds('taskFoldersEarlier', ['/1', '/2', '/3', '/4', '/5', '/6'])).toBe(false)
  })

  it('hold the accent’s two sources, and nothing else', () => {
    expect(holds('accent', 'system')).toBe(true)
    expect(holds('accent', 'althar')).toBe(true)
    expect(holds('accent', '#3584e4')).toBe(false)
  })

  it('hold light, dark or the system’s for the appearance, and nothing else', () => {
    expect(holds('appearance', 'light')).toBe(true)
    expect(holds('appearance', 'dark')).toBe(true)
    expect(holds('appearance', 'system')).toBe(true)
    expect(holds('appearance', 'auto')).toBe(false)
    expect(holds('appearance', true)).toBe(false)
  })

  it('read each as kept, and where it starts where what is kept isn’t one it can hold', () => {
    expect(preferencesIn({ keepAwake: false, sound: true, editor: 'zed', badge: 0, notifyReady: false })).toEqual({
      ...DEFAULT_PREFERENCES,
      keepAwake: false,
      editor: 'zed',
      notifyReady: false,
    })
    expect(preferencesIn({ editor: '../../bin/sh' }).editor).toBeNull()
    expect(preferencesIn({ editor: '' }).editor).toBeNull()
  })

  it('keep a change across a restart, beside the icon and whatever else the file holds', async () => {
    const at = join(profile(), 'new')
    expect(await writeAppPreference(at, 'keepAwake', false)).toBe(false)
    writeFileSync(join(at, 'desktop.json'), JSON.stringify({ ...JSON.parse(readFileSync(join(at, 'desktop.json'), 'utf8')), icon: 'ink' }))
    await writeAppPreference(at, 'editor', 'cursor')
    await writeAppPreference(at, 'sound', 'Glass')
    expect(await readAppPreferences(at)).toEqual({ ...DEFAULT_PREFERENCES, keepAwake: false, editor: 'cursor', sound: 'Glass' })
    expect(JSON.parse(readFileSync(join(at, 'desktop.json'), 'utf8'))).toMatchObject({ icon: 'ink', keepAwake: false })
  })

  it('remember the background close choice across reopening the profile, until an explicit Quit clears it', async () => {
    const at = profile()
    await writeAppPreference(at, 'keepWorkingOnClose', true)
    expect((await readAppPreferences(at)).keepWorkingOnClose).toBe(true)
    await writeAppPreference(at, 'keepWorkingOnClose', false)
    expect((await readAppPreferences(at)).keepWorkingOnClose).toBe(false)
    expect(holds('keepWorkingOnClose', 'true')).toBe(false)
  })

  it('keep usage data, crash reports and the command line off, and say so in the file, when the file is there but can’t be read', async () => {
    const at = profile()
    writeFileSync(join(at, 'desktop.json'), '{"usageData": false, "commandLine": false, "keepAwa')
    expect(await readAppPreferences(at)).toEqual({ ...DEFAULT_PREFERENCES, usageData: false, crashReports: false, commandLine: false })
    expect(JSON.parse(readFileSync(join(at, 'desktop.json'), 'utf8'))).toEqual({
      usageData: false,
      crashReports: false,
      commandLine: false,
    })
    // What it held is beside it, for whoever looks into it.
    const beside = readdirSync(at).filter((name) => name !== 'desktop.json')
    expect(beside).toEqual([expect.stringMatching(/^desktop\.json\.damaged-\d+$/)])
    expect(readFileSync(join(at, beside[0]!), 'utf8')).toBe('{"usageData": false, "commandLine": false, "keepAwa')
    writeFileSync(join(at, 'desktop.json'), '[1, 2]')
    expect(await readAppPreferences(at)).toMatchObject({ usageData: false, crashReports: false, commandLine: false })
    // None at all is a new profile: everything where it starts.
    expect(await readAppPreferences(join(at, 'none'))).toEqual(DEFAULT_PREFERENCES)
  })

  it('let the command line in where the person never said, and keep it out where they turned it off', async () => {
    // A profile kept before the switch was there: what it holds stays, and the command line takes its default, on.
    const before = profile()
    writeFileSync(join(before, 'desktop.json'), JSON.stringify({ icon: 'ink', keepAwake: false, openAtLogin: true }))
    expect(await readAppPreferences(before)).toEqual({ ...DEFAULT_PREFERENCES, keepAwake: false, openAtLogin: true, commandLine: true })
    // Turned off, it stays off across a restart, whatever else changes beside it.
    await writeAppPreference(before, 'commandLine', false)
    await writeAppPreference(before, 'keepAwake', true)
    expect((await readAppPreferences(before)).commandLine).toBe(false)
    expect(JSON.parse(readFileSync(join(before, 'desktop.json'), 'utf8'))).toMatchObject({ icon: 'ink', commandLine: false })
    // Only on or off: anything else kept reads as never said.
    expect(holds('commandLine', 'off')).toBe(false)
    expect(preferencesIn({ commandLine: 0 }).commandLine).toBe(true)
  })

  it('never write over a file the system doesn’t give', async () => {
    const at = profile()
    // A folder in its place is there and can't be read, whoever runs the test.
    mkdirSync(join(at, 'desktop.json'))
    await expect(writeAppPreference(at, 'badge', true)).rejects.toThrow()
    expect(await readAppPreferences(at)).toMatchObject({ usageData: false })
    expect(readdirSync(at)).toEqual(['desktop.json'])
  })

  it('write the file whole, leaving nothing beside it', async () => {
    const at = profile()
    await writeAppPreference(at, 'usageData', false)
    expect(readdirSync(at)).toEqual(['desktop.json'])
  })

  it('refuse a value a key can’t hold, and know only their own keys', async () => {
    const at = profile()
    await expect(writeAppPreference(at, 'badge', 'yes')).rejects.toThrow('badge')
    expect(await readAppPreferences(at)).toEqual(DEFAULT_PREFERENCES)
    expect(isPreferenceKey('sound')).toBe(true)
    expect(isPreferenceKey('icon')).toBe(false)
    expect(isPreferenceKey('toString')).toBe(false)
    expect(holds('editor', null)).toBe(true)
  })
})

/** A power source as Electron's, with the holds it gives counted, and what the system says of the last one, as the portal says it. */
const power = (battery = false) => {
  let onBattery = battery
  let next = 1
  const held = new Set<number>()
  const says: Array<(holds: boolean, why?: string) => void> = []
  return {
    power: {
      hold: vi.fn((said: (holds: boolean, why?: string) => void) => {
        const id = next++
        held.add(id)
        says.push(said)
        return () => void held.delete(id)
      }),
      onBattery: vi.fn(() => onBattery),
    },
    held,
    /** What the system says of the last hold asked for. */
    say: (holds: boolean) => says.at(-1)?.(holds, holds ? undefined : 'No portal'),
    unplug: (now: boolean) => {
      onBattery = now
    },
  }
}

describe('keeping this computer awake', () => {
  it('holds while work runs and the person wants it, once, and lets go when nothing runs', () => {
    const { power: source, held } = power()
    const awake = keepingAwake(source)
    awake.wants({ keepAwake: true, awakeOnBattery: false })
    expect(held.size).toBe(0)
    awake.working(true)
    awake.working(true)
    expect(source.hold).toHaveBeenCalledOnce()
    expect(awake.holding()).toBe(true)
    awake.working(false)
    expect(held.size).toBe(0)
    expect(awake.holding()).toBe(false)
  })

  it('lets go when it is turned off while work runs, and holds again when turned back on', () => {
    const { power: source, held } = power()
    const awake = keepingAwake(source)
    awake.wants({ keepAwake: true, awakeOnBattery: false })
    awake.working(true)
    awake.wants({ keepAwake: false, awakeOnBattery: false })
    expect(held.size).toBe(0)
    awake.wants({ keepAwake: true, awakeOnBattery: false })
    expect(held.size).toBe(1)
  })

  it('holds on battery only when asked to, following the power source as it changes', () => {
    const { power: source, held, unplug } = power(true)
    const awake = keepingAwake(source)
    awake.wants({ keepAwake: true, awakeOnBattery: false })
    awake.working(true)
    expect(held.size).toBe(0)
    unplug(false)
    awake.powerChanged()
    expect(held.size).toBe(1)
    unplug(true)
    awake.powerChanged()
    expect(held.size).toBe(0)
    awake.wants({ keepAwake: true, awakeOnBattery: true })
    expect(held.size).toBe(1)
  })

  it('never asks the power source while there is nothing to hold for', () => {
    const { power: source } = power()
    const awake = keepingAwake(source)
    awake.wants({ keepAwake: true, awakeOnBattery: false })
    awake.powerChanged()
    expect(source.onBattery).not.toHaveBeenCalled()
  })

  it('says once when the system refuses, lets the hold go, asks again only once it is wanted anew, and says once when one holds', () => {
    const { power: source, held, say } = power()
    const told = vi.fn()
    const awake = keepingAwake(source, told)
    awake.wants({ keepAwake: true, awakeOnBattery: false })
    awake.working(true)
    say(false)
    expect(told).toHaveBeenCalledExactlyOnceWith(true, 'No portal')
    expect(held.size).toBe(0)
    expect(awake.holding()).toBe(false)
    expect(awake.refused()).toBe(true)
    // The minute's look at the power source, and work still running, don't ask again.
    awake.powerChanged()
    awake.working(true)
    expect(source.hold).toHaveBeenCalledOnce()
    // Work starting anew does; refused again, nothing more is said.
    awake.working(false)
    awake.working(true)
    expect(source.hold).toHaveBeenCalledTimes(2)
    say(false)
    expect(told).toHaveBeenCalledOnce()
    // So does the switch turned off and on again.
    awake.wants({ keepAwake: false, awakeOnBattery: false })
    awake.wants({ keepAwake: true, awakeOnBattery: false })
    expect(source.hold).toHaveBeenCalledTimes(3)
    say(true)
    expect(told).toHaveBeenLastCalledWith(false, undefined)
    expect(told).toHaveBeenCalledTimes(2)
    expect(awake.holding()).toBe(true)
    expect(awake.refused()).toBe(false)
  })

  it('refused after it held, lets go and says so; what a hold let go says is not heard', () => {
    const { power: source, held, say } = power()
    const told = vi.fn()
    const awake = keepingAwake(source, told)
    awake.wants({ keepAwake: true, awakeOnBattery: false })
    awake.working(true)
    say(true)
    expect(told).not.toHaveBeenCalled()
    say(false)
    expect(told).toHaveBeenCalledExactlyOnceWith(true, 'No portal')
    expect(held.size).toBe(0)
    // Held again as work starts anew, and let go as it stops: its word, late, changes nothing.
    awake.working(false)
    awake.working(true)
    expect(source.hold).toHaveBeenCalledTimes(2)
    awake.working(false)
    say(true)
    expect(awake.refused()).toBe(true)
    expect(told).toHaveBeenCalledOnce()
  })
})

describe('what the person is told', () => {
  it('tells each kind of nudge by its own switch, and an unknown kind as a call', () => {
    const only = (key: 'notifyCalls' | 'notifyReady' | 'notifyStopped') => ({
      ...DEFAULT_PREFERENCES,
      notifyCalls: false,
      notifyReady: false,
      notifyStopped: false,
      [key]: true,
    })
    expect(tells('ready', only('notifyReady'))).toBe(true)
    expect(tells('ready', only('notifyCalls'))).toBe(false)
    expect(tells('stopped', only('notifyStopped'))).toBe(true)
    expect(tells('stopped', only('notifyReady'))).toBe(false)
    expect(tells('call', only('notifyCalls'))).toBe(true)
    expect(tells(undefined, only('notifyCalls'))).toBe(true)
    // A kind a newer workspace nudges about, which this Althar reads as unknown, it tells as a call.
    expect(tells('unknown', only('notifyCalls'))).toBe(true)
    expect(tells('call', only('notifyStopped'))).toBe(false)
  })

  it('is silent with no sound chosen, and plays the one chosen', () => {
    expect(soundOf(DEFAULT_PREFERENCES)).toEqual({ silent: true })
    expect(soundOf({ ...DEFAULT_PREFERENCES, sound: 'Glass' })).toEqual({ silent: false, sound: 'Glass' })
    // Windows and Linux play their own sound.
    expect(soundOf({ ...DEFAULT_PREFERENCES, sound: 'default' })).toEqual({ silent: false })
    expect(holds('sound', '../../etc/passwd')).toBe(false)
  })

  it('counts on the Dock only while its count is on', () => {
    expect(dockCount(3, DEFAULT_PREFERENCES)).toBe(3)
    expect(dockCount(3, { ...DEFAULT_PREFERENCES, badge: false })).toBe(0)
  })

  it('keeps one notification per thread to be clicked, its newest, and no more than a few threads’', () => {
    const closed: Array<string> = []
    const shown = notificationsShown<{ readonly name: string; readonly close: () => void }>(2)
    const note = (name: string) => {
      const made = {
        name,
        close: () => {
          closed.push(name)
          shown.drop(name.split(':')[0]!, made)
        },
      }
      return made
    }
    const first = note('t1:a')
    shown.add('t1', first)
    // A newer nudge on the thread replaces the one before, which closes.
    shown.add('t1', note('t1:b'))
    expect(closed).toEqual(['t1:a'])
    expect(shown.size()).toBe(1)
    // What closed late, once replaced, lets go of nothing newer.
    shown.drop('t1', first)
    expect(shown.size()).toBe(1)
    shown.add('t2', note('t2:a'))
    shown.add('t3', note('t3:a'))
    expect(closed).toEqual(['t1:a', 't1:b'])
    expect(shown.size()).toBe(2)
  })
})

describe('the Mac’s alert sounds', () => {
  it('are the sounds in its folder, by name, in order, and none off a Mac or where the folder is missing', async () => {
    const folder = profile()
    for (const name of ['Purr.aiff', 'Glass.aiff', 'notes.txt']) writeFileSync(join(folder, name), '')
    expect(await alertSounds(folder, 'darwin')).toEqual(['Glass', 'Purr'])
    expect(await alertSounds(folder, 'linux')).toEqual([])
    expect(await alertSounds(join(folder, 'gone'), 'darwin')).toEqual([])
  })

  it('play the system’s own by its beep, and only one of them otherwise', async () => {
    let beeped = 0
    await playSound('default', profile(), () => void beeped++)
    expect(beeped).toBe(1)
    await expect(playSound('Sosumi; rm -rf ~', profile())).rejects.toThrow('no sound')
    await expect(playSound(42, profile())).rejects.toThrow('no sound')
  })
})
