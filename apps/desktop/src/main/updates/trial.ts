import { spawn } from 'node:child_process'
import { existsSync } from 'node:fs'
import { mkdtemp, readdir, rm } from 'node:fs/promises'
import { basename, dirname, join } from 'node:path'

/*
 * A version tried before it is put in place (docs/plans/native/shell.md, "If the native app doesn't start"). The native app draws
 * by itself, and one that can't open here could neither start nor bring this one back. So where the feed says a version can be
 * tried (`trial`), what came down is run once with a flag, by which it opens a window nobody sees and ends
 * (apps/native/crates/app/src/trial.rs). Only one that opened is put in place. Otherwise this app stays as it is, as if there were
 * nothing newer, until it is opened again.
 *
 * On Linux and a Mac it is tried here. Windows' package is an installer, which tries the app itself before it takes this one away
 * (apps/native/scripts/package/installer.nsh), and leaves word here where it couldn't open.
 */

/** What a trial is asked by; the native app and its installer say the same. */
export const ASKED = '--althar-trial'
/** How the native app ends where it was still at it after two minutes: a slow computer says nothing of whether it can. */
const SLOW = 75
/** Past the two minutes it gives itself, for one that hangs before it can count them. */
const LONGEST = 150_000

export type Tried =
  | { readonly kind: 'opens' }
  /** Not known: too slow, or it couldn't be tried. */
  | { readonly kind: 'unknown' }
  | { readonly kind: 'fails'; readonly why: string }

/** Whether the feed says a version can be tried: an Electron one would open whole. */
export const canBeTried = (info: object): boolean => (info as { readonly trial?: unknown }).trial !== undefined

/** Runs a program once with the flag, and says how it went by how it ended. */
export const tried = (program: string, longest = LONGEST): Promise<Tried> =>
  new Promise((resolve) => {
    const child = spawn(program, [ASKED], { stdio: ['ignore', 'ignore', 'pipe'], detached: process.platform !== 'win32' })
    let said = ''
    let late = false
    child.stderr.on('data', (bytes: Buffer) => {
      said = `${said}${bytes.toString()}`.slice(-2_000)
    })
    const timer = setTimeout(() => {
      late = true
      // An AppImage is a mount and a script round the app: all of them go.
      try {
        if (child.pid !== undefined) process.kill(-child.pid, 'SIGKILL')
      } catch {
        child.kill('SIGKILL')
      }
    }, longest)
    const answer = (found: Tried) => {
      clearTimeout(timer)
      resolve(found)
    }
    const ended = (code: number | null, signal: NodeJS.Signals | null) => {
      if (late || code === SLOW) answer({ kind: 'unknown' })
      else if (code === 0) answer({ kind: 'opens' })
      else answer({ kind: 'fails', why: `It ended with ${signal ?? `exit code ${code}`}. ${said.trim().split('\n').at(-1) ?? ''}`.trim() })
    }
    child.once('error', (error) => answer({ kind: 'fails', why: error.message }))
    // Its last words may come after its end; something it started may hold them open for good.
    child.once('close', ended)
    child.once('exit', (code, signal) => setTimeout(() => ended(code, signal), 500).unref())
  })

/** Runs a command to its end: what it said, or null where it failed. */
const ran = (command: string, args: ReadonlyArray<string>): Promise<string | null> =>
  new Promise((resolve) => {
    const child = spawn(command, args, { stdio: ['ignore', 'pipe', 'pipe'] })
    let said = ''
    for (const from of [child.stdout, child.stderr]) from.on('data', (bytes: Buffer) => (said += bytes.toString()))
    child.once('error', () => resolve(null))
    child.once('close', (code) => resolve(code === 0 ? said : null))
  })

/** Tries the app in a Mac's update: unpacked beside it, and run only once it is found to be signed as `running` is. */
export const triedZip = async (zip: string, running: string): Promise<Tried> => {
  const folder = await mkdtemp(join(dirname(zip), 'trial-'))
  try {
    if ((await ran('/usr/bin/ditto', ['-x', '-k', zip, folder])) === null) return { kind: 'unknown' }
    const name = (await readdir(folder)).find((one) => one.endsWith('.app'))
    const requirement = /designated => (.+)/.exec((await ran('/usr/bin/codesign', ['-d', '-r-', running])) ?? '')?.[1]
    if (name === undefined || requirement === undefined) return { kind: 'unknown' }
    const app = join(folder, name)
    // Nothing that came down is run before it is known for ours. One that isn't, Squirrel refuses itself, and says so.
    if ((await ran('/usr/bin/codesign', ['--verify', '--deep', '--strict', `-R=${requirement}`, app])) === null) return { kind: 'opens' }
    return await tried(join(app, 'Contents', 'MacOS', basename(name, '.app')))
  } finally {
    await rm(folder, { recursive: true, force: true }).catch(() => undefined)
  }
}

/** Where Windows' installer leaves word that a version couldn't open here: in the updater's cache, beside itself. */
export const windowsWord = (version: string, local = process.env.LOCALAPPDATA ?? ''): string =>
  join(local, 'althar-updater', `cant-open-${version}`)

interface Downloaded {
  readonly version: string
  readonly downloadedFile: string
}
/** What of electron-updater this holds back. */
export interface Holds {
  autoInstallOnAppQuit: boolean
}
export interface TrialPort {
  readonly platform: NodeJS.Platform
  /** Tries what came down. */
  readonly tries: (file: string) => Promise<Tried>
  /** Puts it in place: Squirrel fetches it on a Mac, and elsewhere it is ready as it is. */
  readonly place: () => void
  /** It stays out, and there is nothing newer: which version, and why, for the log. */
  readonly left: (version: string, why: string) => void
  /** One that can't open here, for a crash report where the person sends them. */
  readonly failed: (version: string, why: string) => void
  /** Whether Windows' installer said a version couldn't open. */
  readonly saidByWindows?: (version: string) => boolean
}

const WINDOWS_SAID = 'Its installer tried it.'

export const trying = (updater: Holds, port: TrialPort) => {
  /** The versions left alone until Althar is opened again. */
  const out = new Set<string>()
  return {
    /** Whether to bring a version down at all. */
    wanted: ({ version }: { readonly version: string }): boolean => {
      if (out.has(version)) return false
      if (port.platform !== 'win32' || !(port.saidByWindows ?? ((one) => existsSync(windowsWord(one))))(version)) return true
      out.add(version)
      port.left(version, WINDOWS_SAID)
      port.failed(version, WINDOWS_SAID)
      return false
    },
    /**
     * A version is down. electron-updater says so just before it hands it to Squirrel, on a Mac, or has it installed as Althar quits,
     * so one to be tried is held back at once and let go after.
     */
    downloaded: async (event: Downloaded): Promise<void> => {
      updater.autoInstallOnAppQuit = true
      const mac = port.platform === 'darwin'
      if (port.platform === 'win32' || !canBeTried(event)) {
        // Squirrel is asked by electron-updater itself, and says when it is in place.
        if (!mac) port.place()
        return
      }
      // Squirrel isn't asked while this is off. Elsewhere electron-updater listens for the quit only while it is on, and reads it again then.
      if (mac) updater.autoInstallOnAppQuit = false
      else queueMicrotask(() => (updater.autoInstallOnAppQuit = false))
      const found = await port.tries(event.downloadedFile).catch((): Tried => ({ kind: 'unknown' }))
      if (found.kind === 'opens') {
        updater.autoInstallOnAppQuit = true
        return port.place()
      }
      out.add(event.version)
      if (found.kind === 'fails') port.failed(event.version, found.why)
      port.left(event.version, found.kind === 'fails' ? found.why : 'It was too slow to say, or couldn’t be tried.')
    },
  }
}
