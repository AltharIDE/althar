import { mkdtempSync } from 'node:fs'
import { release, tmpdir } from 'node:os'
import { join } from 'node:path'

import { removeTreeSync } from '@althar/testing'
import { Effect } from 'effect'
import { afterAll, afterEach, describe, expect, it, vi } from 'vitest'

import { machineFacts } from '../src/homeFolders'

/* What a home's machine says it is, on each system Althar's runtime may run on: a home's welcome shows it. */

const home = mkdtempSync(join(tmpdir(), 'althar-machine-'))
afterAll(() => removeTreeSync(home))

describe('a machine’s facts', () => {
  it('names the system as it names itself, wherever the runtime runs', async () => {
    const on = (platform: NodeJS.Platform) => Effect.runPromise(machineFacts(home, platform))
    expect((await on('darwin')).system).toMatch(/^macOS/)
    expect((await on('win32')).system).toBe(`Windows ${release()}`)
    expect((await on('freebsd')).system).toBe(`freebsd ${release()}`)
  })

  it('says the room on its disk, and none where the folder isn’t there', async () => {
    const facts = await Effect.runPromise(machineFacts(home, 'linux'))
    expect(facts.cores).toBeGreaterThan(0)
    expect(facts.disk?.size).toBeGreaterThan(0)
    expect((await Effect.runPromise(machineFacts(join(home, 'gone'), 'linux'))).disk).toBeNull()
  })
})

/*
 * What the system's own file says, given: os-release with or without its
 * pretty name, a Mac's version plist with or without its product version,
 * or neither there to read. The files are this computer's, so each is
 * given in place of it, and every other read goes to the disk as it is.
 */
describe('a system named from its own file', () => {
  afterEach(() => {
    vi.doUnmock('node:fs/promises')
    vi.resetModules()
  })

  /** machineFacts where the system's files say `files` (a path left out is not there), on `platform`. */
  const named = async (platform: NodeJS.Platform, files: Readonly<Record<string, string>>) => {
    vi.resetModules()
    vi.doMock('node:fs/promises', async (original) => {
      const actual = await original<typeof import('node:fs/promises')>()
      const given = (path: unknown) => path === '/etc/os-release' || path === '/System/Library/CoreServices/SystemVersion.plist'
      return {
        ...actual,
        readFile: (path: string, ...rest: ReadonlyArray<unknown>) => {
          if (!given(path)) return (actual.readFile as (...args: ReadonlyArray<unknown>) => Promise<unknown>)(path, ...rest)
          const text = files[path]
          return text === undefined
            ? Promise.reject(Object.assign(new Error(`ENOENT: ${path}`), { code: 'ENOENT' }))
            : Promise.resolve(text)
        },
      }
    })
    const facts = await import('../src/homeFolders')
    return (await Effect.runPromise(facts.machineFacts(home, platform))).system
  }

  it('names Linux as os-release does, quoted or not, and by its kernel where it names nothing or isn’t there', async () => {
    expect(await named('linux', { '/etc/os-release': 'NAME="Ubuntu"\nPRETTY_NAME="Ubuntu 24.04.1 LTS"\nID=ubuntu\n' })).toBe(
      'Ubuntu 24.04.1 LTS',
    )
    expect(await named('linux', { '/etc/os-release': 'PRETTY_NAME=Alpine\n' })).toBe('Alpine')
    expect(await named('linux', { '/etc/os-release': 'NAME=Mystery\n' })).toBe(`Linux ${release()}`)
    expect(await named('linux', {})).toBe(`Linux ${release()}`)
  })

  it('names a Mac by its product version, and macOS alone where it has none or the file isn’t there', async () => {
    const plist = (version: string) => `<plist><dict><key>ProductName</key><string>macOS</string>${version}</dict></plist>`
    const at = '/System/Library/CoreServices/SystemVersion.plist'
    expect(await named('darwin', { [at]: plist('<key>ProductVersion</key>\n\t<string>15.3.1</string>') })).toBe('macOS 15.3.1')
    expect(await named('darwin', { [at]: plist('') })).toBe('macOS')
    expect(await named('darwin', {})).toBe('macOS')
  })
})

/* git's version as git says it, given in place of this computer's git: its number, else its words, else none where git fails. */
describe('git’s version', () => {
  afterEach(() => {
    vi.doUnmock('../src/git')
    vi.resetModules()
  })

  const version = async (said: Effect.Effect<string, unknown>) => {
    vi.resetModules()
    vi.doMock('../src/git', async (original) => ({ ...(await original<typeof import('../src/git')>()), git: () => said }))
    const facts = await import('../src/homeFolders')
    return (await Effect.runPromise(facts.machineFacts(home, 'linux'))).git
  }

  it('is its number, its words where it gives none, and none where git can’t say', async () => {
    expect(await version(Effect.succeed('git version 2.47.1 (Apple Git-154)\n'))).toBe('2.47.1')
    expect(await version(Effect.succeed('  git, a build of its own\n'))).toBe('git, a build of its own')
    expect(await version(Effect.fail('no git'))).toBeNull()
  })
})
