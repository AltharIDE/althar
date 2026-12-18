import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { answerFolders } from '../../../src/main/places/folders'
import { wslFolders } from '../../../src/main/workspaces/wsl/paths'

/*
 * A folder in a WSL distro, picked or dropped on Windows, is granted as any
 * folder is, and known by its grant as the distro's, so New project offers it
 * as a project there: the window asks by the grant and is told the distro and a
 * held id, never the path, and a window on another computer's workspace is told
 * nothing of this computer's.
 */

const handlers = vi.hoisted(() => new Map<string, (event: unknown, ...args: Array<unknown>) => unknown>())
const showOpenDialog = vi.hoisted(() => vi.fn())

vi.mock('electron', () => ({
  BrowserWindow: { fromWebContents: () => null },
  clipboard: { read: async () => [] },
  dialog: { showOpenDialog: (...args: Array<unknown>) => showOpenDialog(...args) },
  ipcMain: {
    handle: (channel: string, handler: (event: unknown, ...args: Array<unknown>) => unknown) => handlers.set(channel, handler),
    on: () => undefined,
  },
  shell: {},
}))

const platform = Object.getOwnPropertyDescriptor(process, 'platform')!
const on = (name: NodeJS.Platform) => Object.defineProperty(process, 'platform', { ...platform, value: name })
const ask = (channel: string, sender: number, ...args: Array<unknown>) => handlers.get(channel)!({ sender: { id: sender } }, ...args)

const setUp = () => {
  handlers.clear()
  const picked = wslFolders()
  const granted: Array<string> = []
  answerFolders({
    onThisComputer: (id) => id === 1,
    allow: async (path) => {
      granted.push(path)
      return `grant-${granted.length}`
    },
    wsl: picked,
  })
  return { picked, granted }
}

beforeEach(() => showOpenDialog.mockReset())
afterEach(() => Object.defineProperty(process, 'platform', platform))

describe('a folder in a WSL distro, picked on this PC', () => {
  it('is granted as any folder is, and known by its grant as the distro’s', async () => {
    on('win32')
    const { picked, granted } = setUp()
    showOpenDialog.mockResolvedValue({ canceled: false, filePaths: ['\\\\wsl.localhost\\Ubuntu\\home\\maya\\code\\api'] })
    expect(await ask('althar:pick-folder', 1)).toBe('grant-1')
    expect(granted).toEqual(['\\\\wsl.localhost\\Ubuntu\\home\\maya\\code\\api'])
    const folder = (await ask('althar:wsl-folder', 1, 'grant-1')) as { id: string; distro: string; name: string; where: string }
    expect(folder).toMatchObject({ distro: 'Ubuntu', name: 'api', where: '~/code/api' })
    expect(JSON.stringify(folder)).not.toContain('/home/maya')
    expect(picked.of(folder.id)).toEqual({ distro: 'Ubuntu', path: '/home/maya/code/api' })
    // A folder dropped by its older name, `\\wsl$`, without asking the file share whether it's one.
    expect(await ask('althar:grant-dropped', 1, '\\\\wsl$\\Debian\\srv\\site')).toBe('grant-2')
    expect(await ask('althar:wsl-folder', 1, 'grant-2')).toMatchObject({ distro: 'Debian', name: 'site' })
  })

  it('is no distro’s where it isn’t in one, off Windows, or asked by another computer’s window', async () => {
    on('win32')
    setUp()
    showOpenDialog.mockResolvedValue({ canceled: false, filePaths: ['C:\\Users\\maya\\code\\api'] })
    expect(await ask('althar:pick-folder', 1)).toBe('grant-1')
    expect(await ask('althar:wsl-folder', 1, 'grant-1')).toBeNull()
    expect(await ask('althar:wsl-folder', 1, 'grant-9')).toBeNull()
    expect(await ask('althar:wsl-folder', 1, 42)).toBeNull()
    showOpenDialog.mockResolvedValue({ canceled: false, filePaths: ['\\\\wsl.localhost\\Ubuntu\\home\\maya\\code\\api'] })
    expect(await ask('althar:pick-folder', 1)).toBe('grant-2')
    expect(() => ask('althar:wsl-folder', 2, 'grant-2')).toThrow()
    on('linux')
    setUp()
    expect(await ask('althar:pick-folder', 1)).toBe('grant-1')
    expect(await ask('althar:wsl-folder', 1, 'grant-1')).toBeNull()
  })
})
