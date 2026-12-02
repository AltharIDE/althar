import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'

import { afterEach, describe, expect, it, vi } from 'vitest'

import { writeAppIcon } from '../src/main/appIcon'
import { answerSystem } from '../src/main/system'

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

  it('takes a Christmas icon before 15 January 2027, and refuses one from then', async () => {
    vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'] })
    const profile = mkdtempSync(join(tmpdir(), 'althar-dock-'))
    start(profile)
    const set = electron.handlers.get('althar:set-app-icon')
    const read = electron.handlers.get('althar:app-icon')
    if (set === undefined || read === undefined) throw new Error('No icon channels were answered')

    vi.setSystemTime(new Date(ENDS.getTime() - 1))
    await set({}, 'cocoa')
    expect(electron.shown).toEqual(['cocoa'])
    expect(await read({})).toBe('cocoa')

    vi.setSystemTime(ENDS)
    expect(await read({})).toBe('cobalt')
    await expect(Promise.resolve().then(() => set({}, 'jumper'))).rejects.toThrow('Althar has no icon jumper.')
    expect(electron.shown).toEqual(['cocoa'])
  })
})
