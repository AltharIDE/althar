import { type ChildProcess, execFileSync, spawn, spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import {
  chmodSync,
  closeSync,
  cpSync,
  createReadStream,
  existsSync,
  mkdirSync,
  openSync,
  readdirSync,
  readFileSync,
  renameSync,
  rmSync,
  statSync,
} from 'node:fs'
import { createServer } from 'node:http'
import { connect } from 'node:net'
import { basename, join } from 'node:path'

import { chromium, expect, type Page } from '@playwright/test'

import { budget } from '@althar/testing/budget'
import { endSession } from '../../../native/scripts/package/session'
import { appEnv } from '../support'

/*
 * The apps as they are packaged, Electron's and the native one (`bun run package` in apps/desktop and apps/native), installed as a
 * person installs them and updated from a feed on this computer. Nothing here drives the native one: a package has no hooks, so
 * what it did is read from its log, and what it left is opened after by the native app the specs drive.
 */

const windows = process.platform === 'win32'
const mac = process.platform === 'darwin'
const apps = join(import.meta.dirname, '..', '..', '..')
export const ELECTRONS = process.env.ALTHAR_ELECTRON_PACKAGES ?? join(apps, 'desktop', 'out', 'dist')
export const NATIVES = process.env.ALTHAR_NATIVE_PACKAGES ?? join(apps, 'native', 'out', 'dist')
/** Electron's again, as what the native app updates back into: on a Mac one that says it is newer, as its updater asks the app itself. */
export const BACK = process.env.ALTHAR_BACK_PACKAGES ?? ELECTRONS
/** The Electron version most people have, as published, where the way from it is tried too. */
export const PUBLISHED = process.env.ALTHAR_PUBLISHED_PACKAGES
/** And the one before it, as published, which some have still. */
export const OLDER = process.env.ALTHAR_OLDER_PACKAGES
/** The native packages built to fail their trial (ALTHAR_TRIAL_FAILS=1), for a Mac and Windows. */
export const FAILING = process.env.ALTHAR_FAILING_PACKAGES

/** A version newer than any. */
export const NEWER = '99.0.0'

/** A system's package an app updates by, and its feed as electron-builder names it. */
const [end, feedName] = windows
  ? ['-setup.exe', 'latest.yml']
  : mac
    ? [`-${process.arch}-mac.zip`, 'latest-mac.yml']
    : ['.AppImage', 'latest-linux.yml']

const packageIn = (folder: string) => {
  const name = existsSync(folder) ? readdirSync(folder).find((one) => one.endsWith(end)) : undefined
  if (name === undefined) throw new Error(`No ${end} in ${folder}: package it first.`)
  return join(folder, name)
}

/** Names the system's proxy for secure pages, on this computer at `port`, or none. */
const systemProxy = (port: number | undefined) => {
  if (windows) {
    const settings = String.raw`HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings`
    const says = (name: string, kind: string, value: string) =>
      execFileSync('reg', ['add', settings, '/v', name, '/t', kind, '/d', value, '/f'], { stdio: 'ignore' })
    if (port !== undefined) says('ProxyServer', 'REG_SZ', `https=127.0.0.1:${port}`)
    says('ProxyEnable', 'REG_DWORD', port === undefined ? '0' : '1')
    return
  }
  const services = execFileSync('networksetup', ['-listallnetworkservices'], { encoding: 'utf8' }).split('\n').slice(1)
  for (const service of services.filter((one) => one !== '' && !one.startsWith('*'))) {
    if (port !== undefined) execFileSync('sudo', ['-n', 'networksetup', '-setsecurewebproxy', service, '127.0.0.1', String(port)])
    execFileSync('sudo', ['-n', 'networksetup', '-setsecurewebproxystate', service, port === undefined ? 'off' : 'on'])
  }
}

/**
 * The word Windows' installer left that its version can't open here, under the version this release gives it: the installer names
 * its own, which in a real release is the one the feed says.
 */
export const wordOfInstaller = async (folder: string) => {
  const own = /^version: (.*)$/m.exec(readFileSync(join(folder, feedName), 'utf8'))?.[1] ?? ''
  const word = (version: string) => join(process.env.LOCALAPPDATA ?? '', 'althar-updater', `cant-open-${version}`)
  await expect.poll(() => existsSync(word(own)), { timeout: budget.large, message: `The installer's word at ${word(own)}` }).toBe(true)
  renameSync(word(own), word(NEWER))
}

/**
 * A release as GitHub gives one: a folder's packages, under `althar*.yml` with a version newer than any, and `latest*.yml` with none;
 * or the other way about, as an Electron release's is read by an app from before there were two.
 */
export const serveRelease = async (folder: string, read: 'althar' | 'latest' = 'althar') => {
  const feed = readFileSync(join(folder, feedName), 'utf8')
  const ours = feedName.replace('latest', 'althar')
  const asked: Array<string> = []
  const server = createServer((request, answer) => {
    const name = basename(new URL(request.url ?? '/', 'http://localhost').pathname)
    asked.push(name)
    if (name === ours || name === feedName) {
      const newer = (name === ours) === (read === 'althar')
      return void answer.end(feed.replace(/^version: .*$/m, `version: ${newer ? NEWER : '0.0.1'}`))
    }
    const file = join(folder, decodeURIComponent(name))
    if (!existsSync(file) || !statSync(file).isFile()) return void answer.writeHead(404).end()
    answer.writeHead(200, { 'content-length': statSync(file).size })
    createReadStream(file).pipe(answer)
  })
  // Also the proxy the packages go to the network by. It lets nothing through, so they never ask GitHub by the specs' stand-in for a
  // token, and notes who was asked for: git says who it is, and what is left is the runtime's own.
  const reached: Array<string> = []
  /** Whether it is the system's proxy too. */
  let hears = false
  server.on('connect', ({ url, headers }, socket) => {
    socket.on('error', () => socket.destroy())
    // What of the runner's own goes this way while it is the system's proxy (`throughSystem`) goes on.
    if (hears && url !== undefined && !/(^|\.)github\.test:/.test(url)) {
      const [host = '', port = '443'] = url.split(':')
      const on = connect(Number(port), host, () => {
        socket.write('HTTP/1.1 200 Connection Established\r\n\r\n')
        on.pipe(socket).pipe(on)
      })
      on.on('error', () => socket.destroy())
      return
    }
    if (headers['user-agent']?.startsWith('git/') !== true) reached.push(url ?? '')
    socket.end('HTTP/1.1 502 Bad Gateway\r\n\r\n')
  })
  await new Promise<void>((listening) => server.listen(0, '127.0.0.1', listening))
  const address = server.address()
  if (address === null || typeof address === 'string') throw new Error('The feed has no port.')
  return {
    url: `http://127.0.0.1:${address.port}/`,
    /** The files asked for, in order. */
    asked,
    /** The hosts the apps' runtimes asked for, each as `host:port`. */
    reached,
    /**
     * Has the system name it as its proxy until it closes, on Windows and a Mac: there the app's calls to a code host follow the
     * system's settings and no variable, as Chromium's did. A runner's settings, which has nobody's.
     */
    throughSystem: () => {
      if (!windows && !mac) return
      hears = true
      systemProxy(address.port)
    },
    close: () => {
      if (hears) systemProxy(undefined)
      server.close()
      server.closeAllConnections()
    },
  }
}

/** Where the installed app is: Windows' installer has one place for it, the person's own. */
const placeIn = (home: string) => {
  const folder = windows
    ? join(process.env.LOCALAPPDATA ?? '', 'Programs', 'althar')
    : mac
      ? join(home, 'Applications', 'Althar.app')
      : join(home, 'Althar.AppImage')
  return {
    folder,
    program: windows ? join(folder, 'Althar.exe') : mac ? join(folder, 'Contents', 'MacOS', 'Althar') : folder,
    /** Electron's own code, which the native app has none of. */
    electrons: windows ? join(folder, 'resources', 'app') : join(folder, 'Contents', 'Resources', 'app'),
  }
}

const digest = (file: string) => createHash('sha256').update(readFileSync(file)).digest('hex')

/** Electron's code by its files' names, each of which says what is in it. */
const codeIn = (electrons: string) => readdirSync(join(electrons, 'dist'), { recursive: true, encoding: 'utf8' }).toSorted().join()
/** The published version put there: its package, and its code once it is installed. */
let published: { readonly file: string; readonly code?: string } | undefined

/** Which app is in the app's place. */
export const inPlace = (home: string): 'published' | 'electron' | 'native' | 'neither' => {
  const { program, electrons, folder } = placeIn(home)
  if (!existsSync(program)) return 'neither'
  if (windows || mac) {
    if (!existsSync(electrons)) return 'native'
    // An installer is still at it.
    if (!existsSync(join(electrons, 'dist', 'main'))) return 'neither'
    return published?.code !== undefined && codeIn(electrons) === published.code ? 'published' : 'electron'
  }
  const has = digest(folder)
  if (published !== undefined && has === digest(published.file)) return 'published'
  return has === digest(packageIn(ELECTRONS)) ? 'electron' : has === digest(packageIn(NATIVES)) ? 'native' : 'neither'
}

/** What a Mac's update has to be signed by; undefined where the packages are signed by nobody, which Squirrel never takes. */
export const macSigner = (home: string): string | undefined => {
  const said = spawnSync('codesign', ['-d', '-r-', placeIn(home).folder], { encoding: 'utf8' })
  const requirement = /designated => (.+)/.exec(`${said.stdout}${said.stderr}`)?.[1]
  return requirement === undefined || requirement.includes('cdhash') ? undefined : requirement
}

/** Puts an Electron version in the app's place, by hand: this one, or a published one, by its folder. */
export const installElectron = async (home: string, from?: string) => {
  const file = packageIn(from ?? ELECTRONS)
  published = from === undefined ? undefined : { file }
  const { folder, electrons } = placeIn(home)
  if (windows) execFileSync(file, ['/S'], { stdio: 'inherit' })
  else if (mac) {
    // As dragging the new one onto the old does: the old goes whole.
    rmSync(folder, { recursive: true, force: true })
    mkdirSync(join(home, 'Applications'), { recursive: true })
    execFileSync('ditto', ['-x', '-k', file, join(home, 'Applications')])
  } else {
    cpSync(file, folder)
    chmodSync(folder, 0o755)
  }
  if (from !== undefined && (windows || mac)) {
    await expect.poll(() => existsSync(electrons)).toBe(true)
    await installerGone()
    published = { file, code: codeIn(electrons) }
  }
  await expect.poll(() => inPlace(home)).toBe(from === undefined ? 'electron' : 'published')
}

/** Puts the native app in the app's place on Windows, by hand. */
export const installNative = async (home: string) => {
  execFileSync(packageIn(NATIVES), ['/S'], { stdio: 'inherit' })
  await installerGone()
  expect(inPlace(home)).toBe('native')
}

/** Waits until Windows' installer has ended, which goes on a little after the app is in its place. */
export const installerGone = () =>
  expect
    .poll(() => windows && spawnSync('tasklist', { encoding: 'utf8' }).stdout.toLowerCase().includes('-setup'), { timeout: budget.large })
    .toBe(false)

/** Every launch's log of the main process, whichever app's. */
export const logOf = (home: string) => {
  const file = join(home, 'profile', 'logs', 'main.log')
  return existsSync(file) ? readFileSync(file, 'utf8') : ''
}

/** The app that last said it started in this log: its own process, not one a later line names, such as its runtime's. */
const lastStarted = (log: string) => /.*message="Althar started"[^\n]* pid=(\d+)/s.exec(log)?.[1]

const envOf = (home: string, feed: string, more: Record<string, string>) => {
  const env = appEnv(home, {
    ALTHAR_UPDATE_FEED: feed,
    DO_NOT_TRACK: '1',
    // Where it has no FUSE, an AppImage unpacks itself to run.
    APPIMAGE_EXTRACT_AND_RUN: '1',
    XDG_CACHE_HOME: join(home, 'cache'),
    // Only this computer answers (`serveRelease`).
    ...Object.fromEntries(['HTTP_PROXY', 'HTTPS_PROXY', 'http_proxy', 'https_proxy'].map((name) => [name, feed])),
    ...Object.fromEntries(['NO_PROXY', 'no_proxy'].map((name) => [name, '127.0.0.1,localhost'])),
    ...more,
  })
  // A package works with what it carries.
  for (const name of ['ALTHAR_FAKE_AGENTS', 'ALTHAR_NODE', 'ALTHAR_RUNTIME', 'NODE_OPTIONS']) delete env[name]
  return env
}

const ended = (child: ChildProcess) => child.exitCode !== null || child.signalCode !== null

interface Glance {
  readonly ready: string | null
  readonly working: boolean
}

/** Opens Althar where it is installed, whichever it is, as a press on its icon does, and leaves it to itself. */
export const pressIcon = (home: string, feed: string, more: Record<string, string> = {}) => {
  // Nothing is there for the moment the one takes the other's place.
  spawn(placeIn(home).program, [], { env: envOf(home, feed, more), stdio: 'ignore' }).on('error', () => undefined)
}

/** Opens the installed Electron app on the home's profile, its window to use. */
export const openElectron = async (home: string, feed: string, more: Record<string, string> = {}) => {
  const port = join(home, 'profile', 'window', 'DevToolsActivePort')
  rmSync(port, { force: true })
  // A runner lets no program but a system's own have Chromium's sandbox.
  const sandbox = process.platform === 'linux' ? ['--no-sandbox'] : []
  // What it says is kept beside its logs, for one that never opens.
  const logs = join(home, 'profile', 'logs')
  mkdirSync(logs, { recursive: true })
  const says = openSync(join(logs, 'opened.log'), 'a')
  const child = spawn(placeIn(home).program, ['--remote-debugging-port=0', ...sandbox], {
    env: envOf(home, feed, more),
    stdio: ['ignore', 'ignore', says],
  })
  closeSync(says)
  await expect.poll(() => existsSync(port) && /^\d+\n/.test(readFileSync(port, 'utf8'))).toBe(true)
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${readFileSync(port, 'utf8').split('\n')[0]}`)
  const windowOf = () =>
    browser
      .contexts()
      .flatMap((context) => context.pages())
      .find((one) => one.url().split(/[?#]/)[0]?.endsWith('/renderer/index.html') === true)
  await expect.poll(() => windowOf() !== undefined).toBe(true)
  const page = windowOf() as Page
  return {
    page,
    update: () => page.evaluate('window.althar.update.glance()') as Promise<Glance | null>,
    /** Waits until it has quit, whoever asked it to. */
    gone: async () => {
      await expect.poll(() => ended(child), { timeout: budget.medium }).toBe(true)
      // Not waited for: it takes half a minute to let go of an app that has gone.
      void browser.close().catch(() => undefined)
    },
    quit: async () => {
      if (windows) spawnSync('taskkill', ['/PID', String(child.pid), '/T', '/F'])
      else process.kill(Number(lastStarted(logOf(home)) ?? child.pid), 'SIGTERM')
      await expect.poll(() => ended(child), { timeout: budget.medium }).toBe(true)
      // Not waited for: it takes half a minute to let go of an app that has gone.
      void browser.close().catch(() => undefined)
    },
  }
}

/**
 * Ends the app that an update opened, by no process known here: whichever runs where it is installed, or for an AppImage, which runs
 * from where it unpacked itself, the one that said so in the log since `from`.
 */
export const endOpened = async (home: string, from = 0) => {
  if (process.getuid?.() === 0) {
    // For root Chromium starts with no sandbox to have or not at all: it has gone by itself.
    await expect.poll(() => spawnSync('pgrep', ['-f', placeIn(home).program]).status).toBe(1)
    return
  }
  if (!windows && !mac) {
    const started = () => lastStarted(logOf(home).slice(from))
    await expect.poll(started, { timeout: budget.medium }).toBeDefined()
    const pid = Number(started())
    // Once it has drawn, so nothing it is still at stops halfway.
    await expect.poll(() => logOf(home).slice(from).includes('stage=first-screen-drawn'), { timeout: budget.medium }).toBe(true)
    process.kill(pid, 'SIGTERM')
    await expect
      .poll(() => /^(Z.*)?$/.test(spawnSync('ps', ['-o', 'stat=', '-p', String(pid)], { encoding: 'utf8' }).stdout.trim()))
      .toBe(true)
    // And what unpacked it: it empties the folder the next one opened unpacks into too.
    await expect.poll(() => spawnSync('pgrep', ['-f', placeIn(home).program]).status, { timeout: budget.medium }).toBe(1)
    return
  }
  const running = () =>
    windows
      ? spawnSync('tasklist', ['/FI', 'IMAGENAME eq Althar.exe'], { encoding: 'utf8' }).stdout.includes('Althar.exe')
      : spawnSync('pgrep', ['-f', placeIn(home).program]).status === 0
  await expect.poll(running, { timeout: budget.medium }).toBe(true)
  if (windows) spawnSync('taskkill', ['/IM', 'Althar.exe', '/T', '/F'])
  else spawnSync('pkill', ['-f', placeIn(home).program])
  await expect.poll(running).toBe(false)
}

/**
 * The native app the update opened, seen to draw its first screen and quit. On a Mac and Windows the system opens it, with none of
 * what the Electron app was opened with, so on the person's own profile: it is ended there, and opened again on the home's.
 */
export const throughNative = async (
  home: string,
  feed: string,
  from: number,
  more: Record<string, string> = {},
  /** Whether an update has opened it; else it is opened here, as by the person. */
  opened = true,
) => {
  const log = () => logOf(home).slice(from)
  if (windows || mac || !opened) {
    if (opened) await endOpened(home)
    spawn(placeIn(home).program, [], { env: envOf(home, feed, more), stdio: 'ignore' })
  }
  await expect
    .poll(() => log().includes('native=true') && log().includes('stage=first-screen-drawn'), { timeout: budget.medium })
    .toBe(true)
  const pid = Number(
    /message="Althar started".*native=true.* pid=(\d+)|message="Althar started".* pid=(\d+).*native=true/
      .exec(log())
      ?.slice(1)
      .find(Boolean),
  )
  return {
    /** Ends it; `asked` has Windows' be asked to quit, as an update it has goes in only then. */
    quit: async (asked = false) => {
      if (windows && asked) expect(endSession(pid)).toBe(true)
      else if (windows) spawnSync('taskkill', ['/PID', String(pid), '/T', '/F'])
      else process.kill(pid, 'SIGTERM')
      // Ended, or ended and not yet cleared away by whatever took it in.
      const there = () =>
        windows
          ? spawnSync('tasklist', ['/FI', `PID eq ${pid}`], { encoding: 'utf8' }).stdout.includes(String(pid))
          : !/^(Z.*)?$/.test(spawnSync('ps', ['-o', 'stat=', '-p', String(pid)], { encoding: 'utf8' }).stdout.trim())
      await expect.poll(there, { timeout: budget.medium }).toBe(false)
    },
  }
}
