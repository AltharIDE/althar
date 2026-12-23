import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'

import { afterEach, describe, expect, it, vi } from 'vitest'

import { writeAppIcon } from '../../../src/main/system/appIcon'
import { answerSystem } from '../../../src/main/system/system'

/*
 * The icon main puts on the Dock: the one chosen, until its season ends, and
 * Cobalt from that moment, while Althar runs through it; and a season's icon
 * refused once it is over.
 */

const electron = vi.hoisted(() => ({
  handlers: new Map<string, (event: unknown, ...args: Array<unknown>) => unknown>(),
  shown: [] as Array<string>,
}))

vi.mock('electron', () => ({
  app: { dock: { setIcon: (picture: { path: string }) => void electron.shown.push(picture.path) } },
  clipboard: { readText: async () => '' },
  ipcMain: { handle: (name: string, handler: never) => void electron.handlers.set(name, handler) },
  nativeImage: { createFromPath: (path: string) => ({ path: basename(path, '.png'), isEmpty: () => false }) },
  shell: { beep: () => {} },
}))

const ENDS = new Date(2027, 0, 15)

const start = (profile: string) => answerSystem({ here: tmpdir(), profile: () => profile, onThisComputer: () => true })

afterEach(() => {
  vi.useRealTimers()
  electron.shown.length = 0
})

describe('the icon on the Dock', () => {
  it('shows a Christmas icon until 15 January 2027, and Cobalt from then without a restart', async () => {
    vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'] })
    vi.setSystemTime(new Date(2026, 11, 1))
    const profile = mkdtempSync(join(tmpdir(), 'althar-dock-'))
    await writeAppIcon(profile, 'fireside')
    await start(profile).showChosenIcon()
    expect(electron.shown).toEqual(['fireside'])

    // Six weeks is more than one timer waits; the icon holds through each turn.
    await vi.advanceTimersByTimeAsync(ENDS.getTime() - Date.now() - 1)
    expect(electron.shown.at(-1)).toBe('fireside')
    await vi.advanceTimersByTimeAsync(1)
    await vi.waitFor(() => expect(electron.shown.at(-1)).toBe('cobalt'))
  })

  it('keeps a choice made while the kept one is read, or before the season of the one it replaced ends', async () => {
    vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'] })
    vi.setSystemTime(new Date(2027, 0, 14, 23))
    const profile = mkdtempSync(join(tmpdir(), 'althar-dock-'))
    await writeAppIcon(profile, 'jumper')
    const system = start(profile)
    const set = electron.handlers.get('althar:set-app-icon')
    if (set === undefined) throw new Error('No icon channel was answered')

    // Ink, chosen while the start's read of Jumper is still on its way: Ink stays.
    const starting = system.showChosenIcon()
    await set({}, 'ink')
    await starting
    expect(electron.shown).toEqual(['ink'])

    // Fireside, then Ink before Fireside's season ends: its end puts nothing over Ink.
    await set({}, 'fireside')
    await set({}, 'ink')
    await vi.advanceTimersByTimeAsync(2 * 60 * 60 * 1000)
    expect(electron.shown).toEqual(['ink', 'fireside', 'ink'])
  })

  it('takes a Christmas icon before 15 January 2027, and refuses one from then', async () => {
    vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'] })
    const profile = mkdtempSync(join(tmpdir(), 'althar-dock-'))
    start(profile)
    const set = electron.handlers.get('althar:set-app-icon')
    const read = electron.handlers.get('althar:app-icon')
    if (set === undefined || read === undefined) throw new Error('No icon channels were answered')

    vi.setSystemTime(new Date(ENDS.getTime() - 1))
    await set({}, 'spruce')
    expect(electron.shown).toEqual(['spruce'])
    expect(await read({})).toBe('spruce')

    vi.setSystemTime(ENDS)
    expect(await read({})).toBe('cobalt')
    await expect(Promise.resolve().then(() => set({}, 'jumper'))).rejects.toThrow('Althar has no icon jumper.')
    expect(electron.shown).toEqual(['spruce'])
  })
})
