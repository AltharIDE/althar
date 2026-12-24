import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { ASKED, tried, type Tried, trying, windowsWord } from '../../../src/main/updates/trial'

const posix = process.platform !== 'win32'
let folder: string
beforeEach(() => {
  folder = mkdtempSync(join(tmpdir(), 'althar-trial-'))
})
afterEach(() => {
  vi.unstubAllEnvs()
  rmSync(folder, { recursive: true, force: true })
})

/** A program that does as `script` says. */
const program = (script: string) => {
  const path = join(folder, 'app')
  writeFileSync(path, `#!/bin/sh\n${script}\n`)
  chmodSync(path, 0o755)
  return path
}

describe.runIf(posix)('a program that is tried', () => {
  it('opens where it ends well, and is asked by the flag alone', async () => {
    expect(await tried(program(`echo "$@" > ${folder}/asked`))).toEqual({ kind: 'opens' })
    expect(readFileSync(join(folder, 'asked'), 'utf8')).toBe(`${ASKED}\n`)
  })

  it('fails where it ends badly, crashes or can’t be run, saying the last it said', async () => {
    expect(await tried(program('echo first >&2; echo no driver >&2; exit 1'))).toEqual({
      kind: 'fails',
      why: 'It ended with exit code 1. no driver',
    })
    expect(await tried(program('kill -SEGV $$'))).toEqual({ kind: 'fails', why: 'It ended with SIGSEGV.' })
    expect(await tried(join(folder, 'none'))).toMatchObject({ kind: 'fails' })
  })

  it('says nothing of a slow computer: by its own word, or when it is stopped, and whatever it started with it', async () => {
    expect(await tried(program('exit 75'))).toEqual({ kind: 'unknown' })
    expect(await tried(program(`(sleep 60) & echo $! > ${folder}/child; wait`), 500)).toEqual({ kind: 'unknown' })
    const child = Number(readFileSync(join(folder, 'child'), 'utf8'))
    // Gone, or ended and not yet cleared away by whatever took it in.
    const state = () => spawnSync('ps', ['-o', 'stat=', '-p', String(child)], { encoding: 'utf8' }).stdout.trim()
    await vi.waitFor(() => expect(state()).toMatch(/^(Z.*)?$/))
  })
})

/* electron-updater's own AppImage updater, on an app and a release made here: whether the file that runs is replaced as Althar quits. */
interface AppImageUpdater {
  autoInstallOnAppQuit: boolean
  isUpdateSupported: (info: { readonly version: string }) => Promise<boolean> | boolean
  readonly httpExecutor: unknown
  readonly on: (event: string, listener: (event: never) => void) => void
  readonly setFeedURL: (options: object) => void
  readonly checkForUpdates: () => Promise<{ readonly downloadPromise?: Promise<unknown> | null } | null>
}
const updaterOf = createRequire(createRequire(join(import.meta.dirname, '../../../package.json')).resolve('electron-updater/package.json'))
const { AppImageUpdater } = updaterOf('./out/AppImageUpdater.js') as {
  readonly AppImageUpdater: new (options: null, app: object) => AppImageUpdater
}

const update = (feed: string, answer: Tried) => {
  const running = join(folder, 'Althar.AppImage')
  writeFileSync(running, 'the old app')
  vi.stubEnv('APPIMAGE', running)
  vi.stubEnv('SNAP', undefined)
  const next = '#!/bin/sh\n# the new app\n'
  const sha512 = createHash('sha512').update(next).digest('base64')
  const said = `version: 0.14.0\nfiles:\n  - url: Althar-0.14.0.AppImage\n    sha512: ${sha512}\n    size: ${next.length}\npath: Althar-0.14.0.AppImage\nsha512: ${sha512}\n${feed}`
  mkdirSync(join(folder, 'cache'))
  writeFileSync(join(folder, 'app-update.yml'), 'updaterCacheDirName: althar-updater\n')
  let quits: (code: number) => void = () => undefined
  const updater = new AppImageUpdater(null, {
    version: '0.13.2',
    name: 'Althar',
    isPackaged: true,
    appUpdateConfigPath: join(folder, 'app-update.yml'),
    userDataPath: folder,
    baseCachePath: join(folder, 'cache'),
    whenReady: async () => undefined,
    quit: () => undefined,
    relaunch: () => undefined,
    onQuit: (then: (code: number) => void) => (quits = then),
  })
  Object.assign(updater, {
    _logger: { info() {}, warn() {}, error() {}, debug() {} },
    httpExecutor: {
      request: async () => said,
      download: async (_url: URL, to: string) => writeFileSync(to, next),
    },
  })
  updater.setFeedURL({ provider: 'generic', url: 'http://127.0.0.1/' })
  const [place, left, failed] = [vi.fn(), vi.fn(), vi.fn()]
  let end: () => void = () => undefined
  const until = new Promise<void>((resolve) => (end = resolve))
  const tries = vi.fn(async () => until.then(() => answer))
  const trials = trying(updater, { platform: 'linux', tries, place, left, failed })
  let over: Promise<void> | undefined
  updater.on('error', () => undefined)
  updater.on('update-downloaded', (event) => (over = trials.downloaded(event)))
  return {
    check: async () => {
      const found = await updater.checkForUpdates()
      await found?.downloadPromise
      // Quitting while it is tried leaves this app in place.
      const held = !updater.autoInstallOnAppQuit
      end()
      await over
      return held
    },
    wanted: () => trials.wanted({ version: '0.14.0' }),
    quit: () => {
      quits(0)
      return readFileSync(running, 'utf8').includes('the new app') ? 'new' : 'old'
    },
    place,
    left,
    failed,
    tries,
  }
}

describe.runIf(posix)('an AppImage that came down', () => {
  it('is tried where the feed says it can be, and put in place as Althar quits only once it opened', async () => {
    const one = update("trial: '1'\n", { kind: 'opens' })
    expect(await one.check()).toBe(true)
    expect(one.tries).toHaveBeenCalledWith(expect.stringMatching(/Althar-0\.14\.0\.AppImage$/))
    expect(one.place).toHaveBeenCalledOnce()
    expect(one.quit()).toBe('new')
  })

  it('stays out where it can’t open, is reported once, and isn’t brought down again', async () => {
    const one = update("trial: '1'\n", { kind: 'fails', why: 'no driver' })
    await one.check()
    expect(one.place).not.toHaveBeenCalled()
    expect(one.left).toHaveBeenCalledOnce()
    expect(one.failed).toHaveBeenCalledExactlyOnceWith('0.14.0', 'no driver')
    expect(one.wanted()).toBe(false)
    expect(one.quit()).toBe('old')
  })

  it('stays out where the computer was too slow to say, and nothing is reported', async () => {
    const one = update("trial: '1'\n", { kind: 'unknown' })
    await one.check()
    expect(one.left).toHaveBeenCalledOnce()
    expect(one.failed).not.toHaveBeenCalled()
    expect(one.quit()).toBe('old')
  })

  it('is put in place untried where the feed doesn’t say it can be: an Electron version would open whole', async () => {
    const one = update('', { kind: 'fails', why: 'never asked' })
    expect(await one.check()).toBe(false)
    expect(one.tries).not.toHaveBeenCalled()
    expect(one.place).toHaveBeenCalledOnce()
    expect(one.quit()).toBe('new')
  })
})

describe('on the other systems', () => {
  const port = (platform: NodeJS.Platform, answer: Tried) => ({
    platform,
    tries: async () => answer,
    place: vi.fn(),
    left: vi.fn(),
    failed: vi.fn(),
  })
  const down = { version: '0.14.0', downloadedFile: 'update.zip', trial: '1' }

  it('a Mac’s Squirrel is given it only once it opened', async () => {
    const updater = { autoInstallOnAppQuit: true }
    const mac = port('darwin', { kind: 'opens' })
    const over = trying(updater, mac).downloaded(down)
    // electron-updater reads this as soon as its event is heard.
    expect(updater.autoInstallOnAppQuit).toBe(false)
    expect(mac.place).not.toHaveBeenCalled()
    await over
    expect(updater.autoInstallOnAppQuit).toBe(true)
    expect(mac.place).toHaveBeenCalledOnce()
  })

  it('an Electron version goes to Squirrel by electron-updater itself, as before', async () => {
    const updater = { autoInstallOnAppQuit: false }
    const mac = port('darwin', { kind: 'opens' })
    await trying(updater, mac).downloaded({ version: '0.13.3', downloadedFile: 'update.zip' })
    expect(updater.autoInstallOnAppQuit).toBe(true)
    expect(mac.place).not.toHaveBeenCalled()
  })

  it('Windows’ installer tries it, and one it said couldn’t open is left alone and reported once', async () => {
    vi.stubEnv('LOCALAPPDATA', folder)
    const windows = port('win32', { kind: 'fails', why: 'never asked' })
    const trials = trying({ autoInstallOnAppQuit: true }, windows)
    expect(trials.wanted(down)).toBe(true)
    await trials.downloaded(down)
    expect(windows.place).toHaveBeenCalledOnce()
    mkdirSync(join(folder, 'althar-updater'))
    writeFileSync(windowsWord('0.14.0'), '1')
    expect([trials.wanted(down), trials.wanted(down), trials.wanted({ version: '0.14.1' })]).toEqual([false, false, true])
    expect(windows.failed).toHaveBeenCalledOnce()
  })
})
