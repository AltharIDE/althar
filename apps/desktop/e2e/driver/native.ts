import { type ChildProcess, execFileSync, spawn } from 'node:child_process'
import {
  copyFileSync,
  createWriteStream,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs'
import { createConnection, type Socket } from 'node:net'
import { tmpdir } from 'node:os'
import { basename, delimiter, dirname, join } from 'node:path'
import type { Readable, Writable } from 'node:stream'
import { setTimeout as sleep } from 'node:timers/promises'

import { budget } from '@althar/testing/budget'
import { expect, test } from '@playwright/test'

import { appEnv, failRefused, ownEnv, refusedLog } from '../support'
import { aloudInNative } from './aloud'
import { endedBy, overdrawnIn, panicsIn } from './broke'
import { endOf } from './electron'
import type { Moved } from './moved'
import { step } from './steps'
import { onWayland, swayMove, swayShot, swayTouched } from './sway'
import type {
  App,
  AriaAttribute,
  Box,
  Canvas,
  Expectations,
  Expected,
  LaunchOptions,
  Loc,
  Notified,
  Role,
  RoleOptions,
  Scope,
  TextOptions,
  Wait,
  Tray,
  Win,
} from './app'
import {
  attributeOf,
  boundsOf,
  contentOf,
  type Element,
  type Found,
  isNot,
  keystroke,
  nameOf,
  resolve,
  type Step,
  textOf,
  type Tree,
  scrolledOut,
  UNSAID_NOW,
  visibleOf,
} from './nativeTree'

/*
 * The driver on the native app (apps/native/crates/app, built with `--features test-hooks`): launched with the
 * environment Electron's is (support.ts, `appEnv`), so its runtime, its fake agents and its profile are the same, and
 * driven through the test driver it serves on a socket (`ALTHAR_DRIVER`, hooks.rs), one command a line. A locator is
 * found again in the window's `tree` each time it is used, and an action or an assertion asks for it until it is
 * there or its time is up, as Playwright's do.
 */

/** The native app's command: `ALTHAR_NATIVE_APP`, else the release build in Cargo's target folder. */
const program = (build?: string) =>
  build ??
  process.env.ALTHAR_NATIVE_APP ??
  join(process.env.CARGO_TARGET_DIR ?? join(import.meta.dirname, '..', '..', '..', 'native', 'target'), 'release', 'althar-native')

const escaped = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')

/** Whether the driver speaks on the app's stdin and stdout: on Windows, where it serves no socket. */
const PIPED = process.platform === 'win32'

/** How often a wait looks again at the window, in ms. */
const LOOK = 100

/**
 * How often a part is looked at for whether it keeps its place, how many looks in a row it must before it is pressed (what is
 * read a moment after a header shows moves it once), and how many it is given before it is pressed anyway.
 */
const STILL = 100
const STILL_FOR = 2
const STILL_LOOKS = 20
/** How often a part that comes to rest out of sight is scrolled to again before it is pressed where it is. */
const TRIES = 3

/** How far inside what cuts it a part's middle is, in px, for a press there to be the part's. */
const CLEAR = 2

/** How many Tab stops `focus` walks before it gives up on reaching a part. */
const STOPS = 80

/** Why a command wasn't done: the window it named is closed, or parked behind another, or the app itself has gone. */
class Gone extends Error {
  constructor(
    readonly what: 'closed' | 'parked' | 'app',
    message: string,
  ) {
    super(message)
  }
}

interface Hooks {
  /** Says a command, and what the app answered; fails where it says it couldn't. */
  readonly ask: (command: string) => Promise<Record<string, unknown>>
  readonly close: () => void
}

/** The driver's line to the app: what it answers, what it is asked on, and its end. */
interface Wire {
  readonly answers: Readable
  readonly asks: Writable
  readonly close: () => void
}

/** The end of what the app wrote down, for a failure to say why it went: a runner keeps no log of it. */
const wrote = async (log: string) => {
  // What it wrote last reaches the log a little after it is seen to have gone.
  await sleep(200)
  const said = existsSync(log) ? readFileSync(log, 'utf8').trim() : ''
  return said === '' ? `it wrote nothing in ${log}` : `the end of ${log}:\n${said.slice(-2_000)}`
}

/** Connects to the driver on `path` once the app serves it. */
const socketOn = async (path: string, child: ChildProcess, log: string): Promise<Wire> => {
  const by = performance.now() + budget.medium
  while (!existsSync(path)) {
    if (child.exitCode !== null || child.signalCode !== null)
      throw new Error(`The native app ended as it started (${child.signalCode ?? child.exitCode}); ${await wrote(log)}`)
    if (performance.now() > by) throw new Error(`The native app serves no driver: build it with --features test-hooks; ${await wrote(log)}`)
    await sleep(50)
  }
  const connected = () =>
    new Promise<Socket>((resolve, reject) => {
      const one = createConnection(path, () => resolve(one))
      one.once('error', reject)
    })
  // It is there a moment before the app listens on it, and refuses until then.
  const refused = async (error: NodeJS.ErrnoException): Promise<Socket> => {
    if (error.code !== 'ECONNREFUSED' || performance.now() > by) throw error
    await sleep(50)
    return connected().catch(refused)
  }
  const socket = await connected().catch(refused)
  return { answers: socket, asks: socket, close: () => socket.destroy() }
}

/** The driver on the app's own stdin and stdout, on Windows, where it serves no socket. */
const pipesOf = ({ stdin, stdout }: ChildProcess): Wire => {
  if (stdin === null || stdout === null) throw new Error('The native app was started without its pipes')
  return { answers: stdout, asks: stdin, close: () => stdin.end() }
}

/** The driver's commands over `wire`. */
const hooksOn = ({ answers, asks, close }: Wire, log: string): Hooks => {
  let heard = ''
  const waiting: Array<{ readonly heard: (line: string) => void; readonly gone: () => void }> = []
  let open = true
  asks.on('error', () => {})
  // The app went: what it was asked is never answered.
  answers.on('close', () => {
    open = false
    for (const one of waiting.splice(0)) one.gone()
  })
  answers.on('data', (chunk: Buffer) => {
    heard += chunk.toString()
    for (let end = heard.indexOf('\n'); end !== -1; end = heard.indexOf('\n')) {
      const line = heard.slice(0, end)
      heard = heard.slice(end + 1)
      // On its stdout the app says other things too: every answer is an object.
      if (line.startsWith('{')) waiting.shift()?.heard(line)
    }
  })
  // One at a time, as the driver reads them. A command the app never answers is the test's to time out, as an action
  // that never ends is: the driver's own waits end before it (`LONG_WAIT` in hooks.rs) and say why.
  let last: Promise<unknown> = Promise.resolve()
  const ask = (command: string) => {
    const asked = last.then(
      () =>
        new Promise<Record<string, unknown>>((done, fail) => {
          const gone = () =>
            void wrote(log).then((said) => fail(new Gone('app', `The native app went before it could ${command}; ${said}`)))
          if (!open) return gone()
          waiting.push({
            heard: (line) => {
              const answer = JSON.parse(line) as Record<string, unknown>
              if (answer.ok === true) return done(answer)
              const said = `The native app couldn’t ${command}: ${String(answer.error)}`
              fail(answer.gone === 'closed' || answer.gone === 'parked' ? new Gone(answer.gone, said) : new Error(said))
            },
            gone,
          })
          asks.write(`${command}\n`)
        }),
    )
    last = asked.catch(() => undefined)
    return asked
  }
  return { ask, close }
}

/** A locator as Playwright writes it, for what a failure says. */
const described = (steps: ReadonlyArray<Step>): string =>
  steps
    .map((step, index) => {
      const said = (value: unknown) => (value instanceof RegExp ? String(value) : JSON.stringify(value))
      if (step.by === 'role')
        return `getByRole(${said(step.role)}${step.options.name === undefined ? '' : `, { name: ${said(step.options.name)} }`})`
      if (step.by === 'text') return `getByText(${said(step.text)})`
      if (step.by === 'label') return `getByLabel(${said(step.text)})`
      if (step.by === 'placeholder') return `getByPlaceholder(${said(step.text)})`
      if (step.by === 'marked') return `marked(${step.name}${step.value === undefined ? '' : `=${step.value}`})`
      if (step.by === 'nth') return `nth(${step.index})`
      if (step.by === 'filter') return `filter(${step.hasText === undefined ? '' : said(step.hasText)})`
      // `a.or(b)` is kept as two steps, each `or` one of them.
      if (step.by === 'or') return index === 0 ? described(step.other) : `or(${described(step.other)})`
      return `${step.by}()`
    })
    .join('.')

/** ImageMagick, by its own name off Linux: `convert` is another program on Windows. */
export const MAGICK = process.platform === 'linux' ? 'convert' : 'magick'

/** Where the window was shot, cropped to `box` (logical px, at the window's `scale`). */
const crop = (shot: string, path: string, box: { x: number; y: number; width: number; height: number }, scale: number) => {
  const [x, y, width, height] = [box.x, box.y, box.width, box.height].map((one) => Math.round(one * scale))
  execFileSync(MAGICK, [shot, '-crop', `${width}x${height}+${x}+${y}`, '+repage', path])
}

/** The native app's X window, found by the process that made it, with xdotool. */
const xWindow = (pid: number) => {
  const found = (args: ReadonlyArray<string>) => {
    try {
      return execFileSync('xdotool', ['search', ...args], { encoding: 'utf8' })
        .split('\n')
        .find((id) => id.trim() !== '')
    } catch {
      return undefined
    }
  }
  const id = found(['--onlyvisible', '--pid', String(pid)]) ?? found(['--onlyvisible', '--class', 'althar'])
  if (id === undefined) throw new Error('The native app’s window wasn’t found on the display (xdotool)')
  return id.trim()
}

/** Its picture as the display has it, a PNG: with ImageMagick's `import`. */
const xShot = (pid: number, path: string) =>
  onWayland() ? swayShot(pid, path) : void execFileSync('import', ['-window', xWindow(pid), `png:${path}`])

/**
 * Puts the file it is given on a Mac's clipboard as Finder does, by its address, failing where the clipboard takes none. It
 * stays a moment, as Finder does for good: a program gone as soon as it has copied can take what it copied with it.
 */
const COPIES_FILE = `
ObjC.import('AppKit')
function run([path]) {
  const board = $.NSPasteboard.generalPasteboard
  board.clearContents
  if (!board.writeObjects($([$.NSURL.fileURLWithPath(path)]))) throw new Error('The clipboard took no file')
  $.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(0.5))
}`

/** What a Mac's clipboard holds, read by another program than the app: which of the two lost a file copied. */
const SAYS_CLIPBOARD = `
ObjC.import('AppKit')
const board = $.NSPasteboard.generalPasteboard
const items = ObjC.unwrap(board.pasteboardItems) || []
const held = items.map((item) => ObjC.deepUnwrap(item.types) + ': ' + ObjC.unwrap(item.stringForType('public.file-url')))
'change ' + board.changeCount + ', ' + items.length + ' items; ' + held.join('; ')`
const clipboardOnMac = () => execFileSync('osascript', ['-l', 'JavaScript', '-e', SAYS_CLIPBOARD], { encoding: 'utf8' })

/** What asks the app to break, as a bug in it would (hooks.ts, internals.ts): a spec that does means it. */
const BREAKS = /^(panic|break|fault)\b/

/** Fails the test that runs where the app broke or wouldn't quit, which no locator shows once the test has what it looked for. */
const failBroken = (broke: ReadonlyArray<string>) => {
  try {
    test.info()
  } catch {
    return
  }
  expect.soft(broke, 'What broke in the native app').toEqual([])
}

/** Each window's name in the app, as the driver asks after it: another window opened in its place takes it on, and its parts with it. */
export const NAMED = new WeakMap<Win, { name: string }>()

/** What asks a native app's driver, for the little a spec reads past it (page.ts). */
export const NATIVE = new WeakMap<App, (command: string) => Promise<Record<string, unknown>>>()

/** Each app's window on the X display, by its process, as xdotool names it (frame.ts). */
export const X_WINDOW = new WeakMap<App, () => string>()

/** Each app's process, for what asks the system about it (systemReads.ts). */
export const PROCESS = new WeakMap<App, () => number>()

/** Each app's environment besides the specs' own, which its next start is given (hooks.ts, `setClock`). */
export const ENV = new WeakMap<App, Record<string, string>>()

/** The native app on `home`, launched with the environment the specs give Electron's. */
export const launchNative = async (home: string, env: Record<string, string>, options: LaunchOptions): Promise<App> => {
  if (process.platform === 'linux' && process.env.DISPLAY === undefined && process.env.WAYLAND_DISPLAY === undefined)
    throw new Error('The native app needs a display: run the specs on Xvfb (scripts/e2e.ts), not on Chromium’s headless one')
  const folder = mkdtempSync(join(tmpdir(), 'althar-native-'))
  const socket = join(folder, 'driver.sock')
  const log = join(home, 'native.log')
  const said = () => (existsSync(log) ? readFileSync(log, 'utf8') : '')
  /** The panics an app launched before on this home left there, which its own test heard of. */
  const before = panicsIn(said()).length
  // What GPUI itself opens outside goes past what the app catches: written down, where the system opens it by a program on
  // the path.
  const [opener, outside] = [join(folder, 'bin'), join(folder, 'outside')]
  mkdirSync(opener)
  writeFileSync(outside, '')
  writeFileSync(join(opener, 'xdg-open'), `#!/bin/sh\nprintf '%s\\n' "$1" >> '${outside}'\n`, { mode: 0o755 })
  /** How many of those were asked for already. */
  let asked = 0
  /** What the system is said to be, for what starts again in the same test. */
  let emulated: Parameters<Win['emulate']>[0] = {}
  // The engine its pages run on, from this computer rather than downloaded again for each spec (`ALTHAR_NATIVE_WEB`, a
  // folder the app fetched one into), its cache the spec's own.
  const engines = process.env.ALTHAR_NATIVE_WEB
  if (engines !== undefined) {
    // Without its helper beside it the app draws no page, and a spec of one only waits for it.
    if (!existsSync(join(dirname(program(options.build)), PIPED ? 'althar-web-helper.exe' : 'althar-web-helper')))
      throw new Error('No althar-web-helper beside the native app, so no page draws: cargo build --release -p althar-web-helper')
    const web = join(home, 'profile', 'web')
    mkdirSync(web, { recursive: true })
    for (const name of readdirSync(engines))
      if (/^cef-.*(?<!\.lock)$/.test(name) && !existsSync(join(web, name)))
        symlinkSync(join(engines, name), join(web, name), PIPED ? 'junction' : undefined)
  }
  const kept = { ...env, ...(options.scale === undefined ? {} : { GPUI_X11_SCALE_FACTOR: String(options.scale) }) }
  /** Starts the app on the home, until its first screen shows. */
  const start = async (link?: string) => {
    rmSync(socket, { force: true })
    const given = options.own === true ? ownEnv(home, kept) : appEnv(home, kept)
    const child = spawn(program(options.build), link === undefined ? [] : [link], {
      env: {
        ...given,
        PATH: `${opener}${delimiter}${given.PATH ?? ''}`,
        ...(options.voice === undefined ? {} : { ALTHAR_FAKE_VOICE: options.voice }),
        ALTHAR_DRIVER: PIPED ? 'stdin' : `socket:${socket}`,
      },
      stdio: [PIPED ? 'pipe' : 'ignore', 'pipe', 'pipe'],
      // A group of its own, so what it starts (its runtime) ends with it. Windows has none, and would open it a console.
      detached: !PIPED,
    })
    const output = createWriteStream(log, { flags: 'a' })
    // Neither ends it for the other: what a panic says comes on stderr, after stdout has gone.
    child.stdout?.pipe(output, { end: false })
    child.stderr?.pipe(output, { end: false })
    child.once('close', () => output.end())
    output.on('error', (error: NodeJS.ErrnoException) => {
      if (error.code !== 'ENOSPC') throw error
      // A spec filled the disk it is on (smallDisk): what the app says is let go, and still read, so the app never waits on it.
      child.stdout?.resume()
      child.stderr?.resume()
    })
    await new Promise<void>((done, fail) => {
      child.once('spawn', done)
      child.once('error', (error) => fail(new Error(`The native app didn’t start (${program(options.build)}): ${error.message}`)))
    })
    const ended = new Promise<void>((done) => child.once('exit', () => done()))
    const hooks = hooksOn(PIPED ? pipesOf(child) : await socketOn(socket, child, log), log)
    // Its first screen as itself, as Electron's launch veil goes.
    await hooks.ask('ready')
    // Playwright has Electron's page say light unless the spec leaves it to the profile.
    if (options.scheme !== 'system') await hooks.ask('appearance light')
    return { child, hooks, ended }
  }
  let { child, hooks, ended } = await start(options.link)
  /** Whether the spec broke the app itself; and that it didn't quit when asked, each time. */
  let meant = false
  const stayed: Array<string> = []
  const stop = async () => {
    const running = child
    const { pid } = child
    if (child.exitCode !== null || child.signalCode !== null || pid === undefined) return hooks.close()
    // The app alone is asked: it stops its runtime as Quit does, which a signal to the runtime too would cut short.
    // Windows has no signal to ask by, only one that ends it at once: there the driver asks, twice,
    // as the second goes past what the first may ask the person (quit.spec.ts); and where a spec has Quit ask, everywhere.
    if (PIPED || env.ALTHAR_QUIT_WITHOUT_ASKING === '0') for (const _ of [1, 2]) void hooks.ask('quit').catch(() => undefined)
    else {
      hooks.close()
      child.kill('SIGTERM')
    }
    // Where it doesn't end in time, the whole group at once: which fails the spec as it closes, as a quit that hangs is a bug.
    const asked = performance.now()
    await expect
      .poll(() => running.exitCode !== null || running.signalCode !== null, { timeout: budget.medium })
      .toBe(true)
      .catch(() => {
        // Less than it is allowed where the test's own time ran out before.
        stayed.push(`Asked to quit, it was still there ${Math.round((performance.now() - asked) / 1000)} s later`)
        if (PIPED) execFileSync('taskkill', ['/PID', String(pid), '/T', '/F'])
        else process.kill(-pid, 'SIGKILL')
      })
    await ended
    hooks.close()
  }

  const running = () => child.exitCode === null && child.signalCode === null
  /** Althar's windows, each by its name for the driver, and whether it shows. */
  const windows = async () => {
    try {
      return (await hooks.ask('windows')).windows as ReadonlyArray<{
        readonly id: string
        readonly shown: boolean
        readonly workspace: string
      }>
    } catch (error) {
      if (error instanceof Gone) return []
      throw error
    }
  }
  /** The window that shows first, once one is open. */
  const first = async () => {
    let name: string | undefined
    await expect
      .poll(
        async () => {
          name = (await windows()).find((one) => one.shown)?.id
          return name !== undefined
        },
        { message: 'Althar’s window opens', timeout: budget.medium },
      )
      .toBe(true)
    return name as string
  }

  /** The driver on one of the app's windows, by its name, or on the tray's sheet (`tray`). */
  const windowOn = (named: { name: string }): Win => {
    const ask = (command: string) => hooks.ask(`@${named.name} ${command}`)
    /** Asks what may close the window, or end the app, before it is answered. */
    const answered = (command: string) =>
      ask(command).catch((error: unknown) => {
        if (!(error instanceof Gone && error.what === 'app')) throw error
        return undefined
      })

    const tree = async () => (await ask('tree')) as unknown as Tree

    /** What a part says and where it stands, which tells one drawn twice from two that say the same. */
    const placed = (now: Tree, found: Found) => {
      const { x, y, width, height } = boundsOf(found)
      return `${textOf(now, found)} (${[x, y, width, height].map(Math.round).join(' ')}${visibleOf(found) ? '' : ', unseen'})`
    }

    /** The one part `steps` find, once it is there (and showing, where `showing`); several fail at once, as Playwright's strict locators do. */
    const one = async (
      steps: ReadonlyArray<Step>,
      showing: boolean | 'laid out',
      timeout = budget.medium,
    ): Promise<{ found: Found; tree: Tree }> => {
      const by = performance.now() + timeout
      for (;;) {
        const now = await tree()
        const found = resolve(now, steps)
        if (found.length > 1)
          throw new Error(`${described(steps)} finds ${found.length} parts: ${found.map((each) => placed(now, each)).join(', ')}`)
        const [only] = found
        if (only !== undefined && (!showing || visibleOf(only) || (showing === 'laid out' && scrolledOut(now, only))))
          return { found: only, tree: now }
        if (performance.now() > by)
          throw new Error(`${described(steps)} wasn’t ${showing ? 'showing' : 'there'} in ${timeout / 1000} s; ${shows(now)}`)
        await sleep(LOOK)
      }
    }

    /** What the window shows, for a failure to say: its parts with a role and a name, and its first lines of text. */
    const shows = (now: Tree) => {
      // All of it beside the shots, for who looks into the failure.
      mkdirSync('test-results', { recursive: true })
      writeFileSync(join('test-results', `native-tree-${child.pid}.json`), JSON.stringify(now, null, 1))
      // And the end of what its runtime and the app itself wrote down, which say why something wasn't done.
      for (const name of ['runtime', 'main']) {
        const wrote = join(home, 'profile', 'logs', `${name}.log`)
        if (existsSync(wrote))
          writeFileSync(join('test-results', `native-${name}-${child.pid}.log`), readFileSync(wrote, 'utf8').slice(-100_000))
      }
      // And its store as it stands, which says what a task waits for.
      for (const beside of ['', '-wal']) {
        const store = join(home, 'profile', `althar.sqlite${beside}`)
        try {
          copyFileSync(store, join('test-results', `native-store-${child.pid}.sqlite${beside}`))
        } catch {
          // Not made yet, or not to be read just now: the failure is said without it.
        }
      }
      const parts = now.elements.filter((each) => each.visible && each.label !== null).map((each) => `${each.role} “${each.label}”`)
      const lines = now.texts.filter((each) => each.visible).map((each) => `“${each.text}”`)
      return `the window${now.active === false ? ', which is not the active one,' : ''} shows ${parts.join(', ') || 'no named part'}, and reads ${lines.slice(0, 20).join(', ') || 'nothing'}`
    }

    /** An assertion that fails saying what the window showed as it gave up. */
    const saying = (check: Promise<unknown>) =>
      check.then(
        () => {},
        async (error: unknown) => {
          const failed = error instanceof Error ? error : new Error(String(error))
          failed.message = `${failed.message}\n${shows(await tree())}`
          throw failed
        },
      )

    /** Where one is, `visible`, `hidden`, `absent`, or how many there are. */
    const standing = async (steps: ReadonlyArray<Step>) => {
      const found = resolve(await tree(), steps)
      if (found.length > 1) return `${found.length} parts`
      const [only] = found
      return only === undefined ? 'absent' : visibleOf(only) ? 'visible' : 'hidden'
    }

    /** What a part is seen through: the list that scrolls it, or the window, where it is past the window's own edge. */
    const seenThrough = (now: Tree, found: Found): Box => {
      const window = { x: 0, y: 0, width: now.width, height: now.height }
      const { clip } = 'element' in found ? found.element : found.line
      const { y, height } = boundsOf(found)
      return clip === undefined || clip.height <= 0 || y >= now.height || y + height <= 0 ? window : clip
    }

    const inView = (now: Tree, found: Found) => {
      const [box, view] = [boundsOf(found), seenThrough(now, found)]
      // One cut, being taller than its list or only partly scrolled in, is in view once its middle is, clear of the cut.
      const middle = box.y + box.height / 2
      if (box.height > view.height) return middle >= view.y + CLEAR && middle <= view.y + view.height - CLEAR
      return box.y >= 0 && box.y + box.height <= now.height && middleShows(now, found)
    }
    /** Whether a part's middle, where it is pressed, is inside what it is seen through. */
    const middleShows = (now: Tree, found: Found) => {
      const [box, view] = [boundsOf(found), seenThrough(now, found)]
      const middle = box.y + box.height / 2
      // The edge itself is past the last row a press can land on.
      return middle >= view.y && middle < view.y + view.height
    }
    /**
     * Whether a button floats over a part's middle, where it is pressed: a pill over the end of the thread that scrolls the part.
     * The tree doesn't say what is drawn over what: one no list scrolls, smaller than the part, stands over it, not under.
     */
    const covered = (now: Tree, found: Found) => {
      if (!('element' in found) || !visibleOf(found)) return false
      const { element } = found
      const view = seenThrough(now, found)
      if (view.height >= now.height) return false
      const box = boundsOf(found)
      const [x, y] = [box.x + box.width / 2, box.y + box.height / 2]
      const within = (inner: ReadonlyArray<string>, outer: ReadonlyArray<string>) => outer.every((id, at) => inner[at] === id)
      return now.elements.some((other) => {
        const { bounds, clip } = other
        if (!other.visible || other.role !== 'button' || bounds.width * bounds.height >= box.width * box.height) return false
        if (within(other.path, element.path) || within(element.path, other.path)) return false
        const floats = clip === undefined || clip.height > view.height
        return floats && x >= bounds.x && x <= bounds.x + bounds.width && y >= bounds.y && y <= bounds.y + bounds.height
      })
    }
    /** Wheels a part to the window's middle, clear of what floats at the ends of what scrolls it; a card's own corners may clip it. */
    const clear = async (steps: ReadonlyArray<Step>) => {
      const { found, tree: now } = await one(steps, false)
      const box = boundsOf(found)
      const [x, y] = [box.x + box.width / 2, box.y + box.height / 2]
      await ask(`scroll ${x} ${y} 0 ${now.height / 2 - y} pixels`)
    }
    /** How far a part is from being in view: what is cut off of it at one end, or its middle from its list's. */
    const awayFrom = (box: Box, view: Box) => {
      const [above, below] = [view.y - box.y, box.y + box.height - (view.y + view.height)]
      if (below > 0 && above <= 0) return below
      if (above > 0 && below <= 0) return -above
      return box.y + box.height / 2 - (view.y + view.height / 2)
    }
    /** Wheels over what the part is seen through, a part of its height at a time, until it shows whole, or its middle does. */
    const toView = async (steps: ReadonlyArray<Step>) => {
      const by = performance.now() + budget.medium
      for (;;) {
        const { found, tree: now } = await one(steps, false)
        const box = boundsOf(found)
        const view = seenThrough(now, found)
        if (visibleOf(found) && inView(now, found)) return
        if (performance.now() > by) throw new Error(`${described(steps)} didn’t scroll into view; ${shows(now)}`)
        const cut = visibleOf(found) && box.height > view.height
        const middle = view.y + view.height / 2
        const away = cut ? awayFrom(box, view) : box.y + box.height / 2 - middle
        // A sliver of it in sight is no measure of its list: by its own height then.
        const most = Math.max(view.height, cut ? box.height : 0) / 2
        await ask(`scroll ${box.x + box.width / 2} ${middle} 0 ${-Math.sign(away) * Math.min(Math.abs(away), most)} pixels`)
      }
    }

    /** The window kept as it is before `what` (steps.ts). */
    const before = (what: string) =>
      step(what, {
        still: () => ask('still'),
        screenshot: (path) => shoot(path),
        aloud: () => aloudInNative(ask, true),
        moved: async (most) => ((await ask(`moved ${most}`)) as unknown as { moved: ReadonlyArray<Moved> }).moved,
      })

    const shoot = async (path: string, box?: Box) => {
      mkdirSync(dirname(path), { recursive: true })
      const whole = box === undefined ? path : join(folder, 'whole.png')
      try {
        await ask(`screenshot ${whole}`)
      } catch (error) {
        // GPUI renders to an image only on macOS and Windows: on Linux, the X window as the display has it.
        if (process.platform !== 'linux' || child.pid === undefined) throw error
        xShot(child.pid, whole)
      }
      if (box !== undefined) crop(whole, path, box, (await tree()).scale)
    }

    const scope = (before: ReadonlyArray<Step>): Scope => ({
      getByRole: (role: Role, options: RoleOptions = {}) => loc([...before, { by: 'role', role, options }]),
      getByText: (text, options: TextOptions = {}) => loc([...before, { by: 'text', text, options }]),
      getByLabel: (text, options: TextOptions = {}) => loc([...before, { by: 'label', text, options }]),
      getByPlaceholder: (text, options: TextOptions = {}) => loc([...before, { by: 'placeholder', text, options }]),
      marked: (name, value) => loc([...before, { by: 'marked', name, value }]),
    })

    const STEPS = new WeakMap<Loc, ReadonlyArray<Step>>()
    const stepsOf = (other: Loc): ReadonlyArray<Step> => {
      const theirs = STEPS.get(other)
      if (theirs === undefined) throw new Error('A locator takes another of the same app')
      return theirs
    }
    /**
     * Puts words in the field that has the keys, each line whole, as a page's `fill` does: a new line as one, not as the
     * Enter that sends.
     */
    const putting = async (words: string) => {
      for (const [index, line] of words.split('\n').entries()) {
        if (index > 0) await ask('key shift-enter')
        if (line !== '') await ask(`insert ${JSON.stringify(line)}`)
      }
    }
    /** Where the pointer is: gpui-kit's driver takes a place with each press, as a page's pointer keeps its own. */
    let pointer = { x: 0, y: 0 }
    const point = async (x: number, y: number) => {
      // Past the window's edge, as a page's pointer may be put too, it is at the edge: gpui-kit's driver takes no place outside.
      const { width, height } = await ask('window')
      const within = (at: number, size: unknown) => Math.min(Math.max(at, 0), Number(size) - 1)
      pointer = { x: within(x, width), y: within(y, height) }
      await ask(`move ${pointer.x} ${pointer.y}`)
    }

    const loc = (steps: ReadonlyArray<Step>): Loc => {
      const what = () => described(steps)
      const normal = (said: string) => said.replace(/\s+/g, ' ').trim()
      const text = async () => {
        const { found, tree: now } = await one(steps, false)
        return contentOf(now, found)
      }
      const attribute = async (name: AriaAttribute) => attributeOf((await one(steps, false)).found, name)
      /** What an assertion looks at each time it looks: the one part as it is now, or what stands in its place. */
      const now = async <T>(read: (tree: Tree, found: Found) => T): Promise<T | string> => {
        const seen = await tree()
        const found = resolve(seen, steps)
        const [only] = found
        return found.length === 1 && only !== undefined ? read(seen, only) : `(${found.length} parts)`
      }
      const textNow = async () => normal(String(await now(contentOf)))
      const attributeNow = (name: AriaAttribute) => () => now((_, found) => attributeOf(found, name))
      /** Its middle, once it holds still: a part still coming in is pressed where it stops, as Playwright waits for it to. */
      const middle = async (timeout?: number) => {
        // Scrolled to where what scrolls it hides it, as Playwright scrolls to what it presses.
        const shown = async () => {
          const laid = await tree()
          const [there, ...others] = resolve(laid, steps)
          if (there === undefined || others.length > 0) return
          if (visibleOf(there) ? !middleShows(laid, there) : scrolledOut(laid, there)) await toView(steps)
          // As Playwright scrolls again what something else would take the press of.
          else if (covered(laid, there)) await clear(steps)
        }
        const seen = async () => {
          const { found, tree: now } = await one(steps, true, timeout)
          return {
            box: boundsOf(found),
            on: 'element' in found ? found.element.bounds : null,
            shows: middleShows(now, found) && !covered(now, found),
          }
        }
        for (let tries = 1; ; tries++) {
          await shown()
          let at = await seen()
          for (let looks = 0, kept = 0; looks < STILL_LOOKS && kept < STILL_FOR; looks++) {
            await sleep(STILL)
            const next = await seen()
            const [was, is] = [at.box, next.box]
            const still = is.x === was.x && is.y === was.y && is.width === was.width && is.height === was.height
            kept = still ? kept + 1 : 0
            at = next
          }
          // What it is in may have moved it under something as it came to rest, as a thread still settling does: again.
          if (at.shows || tries === TRIES) return { x: at.box.x + at.box.width / 2, y: at.box.y + at.box.height / 2, on: at.on }
        }
      }
      /** Waits until it may be pressed, as Playwright does: a button waits while what was pressed before it is under way. */
      const enabled = async (timeout = budget.medium) => {
        const by = performance.now() + timeout
        for (;;) {
          const { found, tree: now } = await one(steps, false, timeout)
          if (!('element' in found) || found.element.disabled !== true) return
          if (performance.now() > by) throw new Error(`${what()} was disabled for ${timeout / 1000} s; ${shows(now)}`)
          await sleep(LOOK)
        }
      }
      const click = async (options?: { readonly timeout?: number; readonly trial?: boolean }) => {
        await enabled(options?.timeout)
        for (let tries = 1; ; tries++) {
          const { on, ...at } = await middle(options?.timeout)
          if (options?.trial === true) return
          if (tries === 1) await before('click')
          pointer = at
          // Looked for again as the pointer is on it: what came in since, a line of the thread, may have moved it from there.
          const held = on === null || tries === TRIES ? '' : ` on ${on.x} ${on.y} ${on.width} ${on.height}`
          const said = await answered(`click ${at.x} ${at.y}${held}`)
          if (said?.moved !== true) return
        }
      }
      // Focus asks only that the part is there, as Playwright's does: a button clipped away until it is focused takes it.
      /** Has the part take keys: a field by a click on it, where it hasn't focus already. */
      const has = async () => {
        const { found } = await one(steps, false)
        return 'element' in found && found.element.focused === true
      }
      /** A field that doesn't say whether it has focus: pressed, as a person's click gives it. */
      const unsaid = async () => {
        const { found } = await one(steps, false)
        return 'element' in found && found.element.focused === undefined && /input/.test(found.element.role ?? '')
      }
      /** A field outside the dialog open over the window. */
      const behind = async () => {
        const { found, tree: now } = await one(steps, false)
        const box = boundsOf(found)
        const outside = (dialog: Box) =>
          box.x + box.width <= dialog.x ||
          box.x >= dialog.x + dialog.width ||
          box.y + box.height <= dialog.y ||
          box.y >= dialog.y + dialog.height
        return (
          'element' in found &&
          /input/.test(found.element.role ?? '') &&
          now.elements.some((each) => each.role === 'dialog' && each.visible && outside(each.bounds))
        )
      }
      // As the keyboard gives it: a click would press it, and put a field's caret where it landed.
      const focus = async () => {
        if (await unsaid()) return click()
        // Behind a dialog that keeps Tab to itself, as a picker left open: pressed, which shuts the dialog, as a person would.
        if (await behind()) await click()
        // A menu's items are one Tab stop: the arrows move among them, and Tab would leave the menu.
        const { found } = await one(steps, false)
        const key = 'element' in found && /menu.?item/i.test(found.element.role ?? '') ? 'down' : 'tab'
        // One that just came takes the keys a frame later: Tab, pressed before, would leave it.
        for (let look = 0; look < STILL_FOR; look++) {
          if (await has()) return
          await sleep(STILL)
        }
        for (let stop = 0; stop < STOPS; stop++) {
          if (await has()) return
          await ask(`key ${key}`)
        }
        throw new Error(`${key === 'tab' ? 'Tab' : 'Down'} doesn’t reach ${what()} in ${STOPS} stops; ${shows(await tree())}`)
      }
      const wait = (options?: { readonly timeout?: number }) => ({ timeout: budget.medium, ...options, message: what() })
      const said = (wanted: string | RegExp, read: () => Promise<string>, not: boolean, options?: Wait) => {
        // That it isn't so is said of a part that is there, as Playwright says it: one that isn't yet is waited for.
        if (not)
          return saying(
            expect
              .poll(async () => {
                const says = await read()
                return { says, isNot: isNot(says, wanted) }
              }, wait(options))
              .toMatchObject({ isNot: true }),
          )
        const poll = expect.poll(read, wait(options))
        return saying(wanted instanceof RegExp ? poll.toMatch(wanted) : poll.toBe(wanted))
      }
      /** That what `read` says now is `yes`, or with `not` that it isn't. */
      const is = (yes: string | RegExp, read: () => Promise<string>, not: boolean) => (options?: Wait) => said(yes, read, not, options)
      const state = (read: (element: Element) => boolean | undefined) => async () =>
        String(await now((_, found) => ('element' in found ? (read(found.element) ?? false) : false)))
      const stands = () => standing(steps)
      /** Whether it is checked, by the web's own word or the tree's. */
      const checkedNow = () => now((_, found) => attributeOf(found, 'aria-checked') ?? UNSAID_NOW)
      /** Whether it has the keys. */
      const focusedNow = () =>
        now((_, found) => {
          if (!('element' in found)) return 'false'
          const { focused, role } = found.element
          return focused === undefined && /input/.test(role ?? '') ? UNSAID_NOW : String(focused ?? false)
        })
      /** As Playwright has it, a part scrolled out of what it is seen through is visible still: it is laid out, to be scrolled to. */
      const laidOut = async () => {
        const now = await tree()
        const [only, ...others] = resolve(now, steps)
        if (only === undefined || others.length > 0 || visibleOf(only)) return stands()
        return scrolledOut(now, only) ? 'visible' : stands()
      }
      const counted = async () => String(resolve(await tree(), steps).length)
      /** That each part found reads as wanted, in order. */
      const texts = (wanted: ReadonlyArray<string | RegExp>, not: boolean, options?: Wait) =>
        saying(
          expect
            .poll(async () => {
              const seen = await tree()
              const read = resolve(seen, steps).map((found) => normal(contentOf(seen, found)))
              const so =
                read.length === wanted.length &&
                wanted.every((one, at) => (one instanceof RegExp ? one.test(read[at] ?? '') : normal(one) === read[at]))
              return so === not ? read : 'as wanted'
            }, wait(options))
            .toBe('as wanted'),
        )
      const checks = (not: boolean): Expectations => ({
        toBeVisible: is('visible', laidOut, not),
        toBeHidden: is(/^(hidden|absent)$/, laidOut, not),
        toBeAttached: is(/^(visible|hidden)$/, stands, not),
        // Part of it shows inside its clip and the window's: what the tree says of a part that is visible.
        toBeInViewport: is('visible', stands, not),
        toHaveCount: (count, options) => said(String(count), counted, not, options),
        toHaveText: (wanted, options) =>
          Array.isArray(wanted)
            ? texts(wanted as ReadonlyArray<string | RegExp>, not, options)
            : said(wanted instanceof RegExp ? wanted : normal(wanted as string), textNow, not, options),
        toContainText: (wanted, options) =>
          said(wanted instanceof RegExp ? wanted : new RegExp(escaped(normal(wanted))), textNow, not, options),
        toHaveAttribute: (name, value, options) => said(value, async () => String(await attributeNow(name)()), not, options),
        toBeChecked: (options) => said(String(options?.checked ?? true), checkedNow, not, options),
        toBeDisabled: is(
          'true',
          state((element) => element.disabled),
          not,
        ),
        toBeEnabled: is(
          'false',
          state((element) => element.disabled),
          not,
        ),
        toBeEditable: is(
          'false',
          state((element) => element.disabled === true || element.readOnly === true),
          not,
        ),
        toBeFocused: is('true', focusedNow, not),
        toHaveAccessibleDescription: (description, options) =>
          said(description, () => now((_, found) => ('element' in found ? (found.element.description ?? '') : '')), not, options),
        toHaveAccessibleName: (name, options) =>
          said(name, () => now((tree, found) => ('element' in found ? nameOf(tree, found.element) : '')), not, options),
        toHaveValue: (value, options) =>
          said(value, () => now((_, found) => ('element' in found ? (found.element.value ?? '') : '')), not, options),
      })
      const expected: Expected = { ...checks(false), not: checks(true) }
      const made: Loc = {
        ...scope(steps),
        first: () => loc([...steps, { by: 'first' }]),
        inked: () => loc([...steps, { by: 'inked' }]),
        last: () => loc([...steps, { by: 'last' }]),
        nth: (index) => loc([...steps, { by: 'nth', index }]),
        filter: ({ has, ...options }) => loc([...steps, { by: 'filter', ...options, ...(has ? { has: stepsOf(has) } : {}) }]),
        or: (other) =>
          loc([
            { by: 'or', other: steps },
            { by: 'or', other: stepsOf(other) },
          ]),
        click,
        hover: async () => {
          const { x, y } = await middle()
          await point(x, y)
        },
        focus,
        fill: async (words) => {
          await focus()
          await ask(`key ${keystroke('ControlOrMeta+a')}`)
          await (words === '' ? ask('key backspace') : putting(words))
        },
        press: async (chord) => {
          await before(`press ${chord}`)
          await focus()
          await ask(`key ${keystroke(chord)}`)
        },
        pressSequentially: async (words) => {
          await focus()
          await ask(`type ${JSON.stringify(words)}`)
        },
        selectWords: async () => {
          await toView(steps)
          const box = boundsOf((await one(steps, true)).found)
          const y = box.y + box.height / 2
          await point(box.x + 1, y)
          await hooks.ask(`down ${pointer.x} ${pointer.y}`)
          for (let step = 1; step <= 4; step++) await point(box.x + 1 + ((box.width - 1) * step) / 4, y)
          await hooks.ask(`up ${pointer.x} ${pointer.y}`)
        },
        dropFiles: async (paths) => (await made.dragFiles(paths))(),
        // Scrolled out of view, it shows all the same, as Playwright has it.
        waitFor: async (options) => void (await one(steps, 'laid out', options?.timeout)),
        scrollIntoViewIfNeeded: () => toView(steps),
        pickFiles: async (paths) => {
          await ask(`pick files ${JSON.stringify(paths)}`)
          await click()
        },
        dragFiles: async (paths) => {
          const at = await middle()
          await ask(`drag files ${at.x} ${at.y} ${JSON.stringify(paths)}`)
          return async () => void (await ask(`drop files ${at.x} ${at.y}`))
        },
        boundingBox: async () => boundsOf((await one(steps, false)).found),
        boxNow: async () => {
          const [first] = resolve(await tree(), steps)
          return first === undefined ? null : boundsOf(first)
        },
        // Its screen's own view, by which it is made: another would be another part.
        held: async () => {
          await one(steps, false)
          const { screen } = await ask('state')
          return async () => (await ask('state')).screen === screen && (await standing(steps)) === 'visible'
        },
        all: async () => resolve(await tree(), steps).map((_, index) => loc([...steps, { by: 'nth', index }])),
        count: async () => resolve(await tree(), steps).length,
        isChecked: async () => (await attributeNow('aria-checked')()) === 'true',
        isVisible: async () => {
          const now = await standing(steps)
          if (now.endsWith('parts')) throw new Error(`${what()} finds ${now}`)
          return now === 'visible'
        },
        textContent: text,
        getAttribute: attribute,
        picture: async () => {
          const { found } = await one(steps, false)
          const picture = 'element' in found ? found.element.picture : undefined
          return picture ?? null
        },
        screenshot: async ({ path }) => shoot(path, boundsOf((await one(steps, true)).found)),
        expected,
      }
      STEPS.set(made, steps)
      return made
    }

    const window: Win = {
      ...scope([]),
      keyboard: {
        press: async (chord) => {
          await before(`key ${chord}`)
          await ask(`key ${keystroke(chord)}`)
        },
        type: async (words) => void (await ask(`type ${JSON.stringify(words)}`)),
      },
      blur: async () => void (await ask('blur')),
      mouse: {
        move: async (x, y, options) => {
          const from = pointer
          const steps = options?.steps ?? 1
          for (let step = 1; step <= steps; step++)
            await point(from.x + ((x - from.x) * step) / steps, from.y + ((y - from.y) * step) / steps)
        },
        down: async () => void (await ask(`down ${pointer.x} ${pointer.y}`)),
        up: async () => void (await ask(`up ${pointer.x} ${pointer.y}`)),
        click: async (x, y) => {
          pointer = { x, y }
          await ask(`click ${x} ${y}`)
        },
        // A page's wheel moves what it shows down by a positive `y`; GPUI's moves the content, so the other way.
        wheel: async (x, y) => void (await ask(`scroll ${pointer.x} ${pointer.y} ${-x} ${-y} pixels`)),
      },
      setSize: async (width, height, { below = false } = {}) => {
        // One just opened in another's place comes forward once it has drawn, and has no size of its own until then.
        await expect.poll(async () => (await windows()).find((one) => one.id === named.name)?.shown, { timeout: budget.medium }).toBe(true)
        await ask(`${below ? 'below' : 'resize'} ${width} ${height}`)
        // macOS keeps a window no taller than its screen has room for, which a runner's small one may not: there, as Electron's
        // driver does, the height it was given once it holds still.
        let last = 0
        await expect
          .poll(async () => {
            const now = await ask('window')
            const [high, before] = [Number(now.height), last]
            last = high
            const fitted = process.platform === 'darwin' && high < height && high === before
            return [now.width, fitted ? height : high]
          })
          .toEqual([width, height])
        // Grown where it stood, it may hang off a small display, and its picture leaves out what does.
        if (onWayland() && child.pid !== undefined) swayMove(child.pid, 0, 0)
        else if (process.platform === 'linux' && child.pid !== undefined && process.env.DISPLAY !== undefined)
          execFileSync('xdotool', ['windowmove', xWindow(child.pid), '0', '0'])
      },
      emulate: async ({ colorScheme, reducedMotion }) => {
        emulated = {
          colorScheme: colorScheme ?? emulated.colorScheme,
          reducedMotion: reducedMotion ?? emulated.reducedMotion,
        }
        if (colorScheme !== undefined) await ask(`appearance ${colorScheme}`)
        if (reducedMotion !== undefined) await ask(`motion ${reducedMotion === 'reduce' ? 'reduce' : 'full'}`)
      },
      appearance: async () => ((await ask('window')).appearance === 'dark' ? 'dark' : 'light'),
      still: async () => void (await ask('still')),
      staleAfter: async (does) => {
        await does()
        return ((await ask('stale')) as { readonly stale: string | null }).stale
      },
      screenshot: async ({ path, clip }) => {
        await before('shot')
        await shoot(path, clip)
      },
      kept: async (key) => ((await ask(`kept ${key}`)) as { readonly kept: string | null }).kept,
      keep: async (key, value) => void (await ask(`keep ${key} ${value}`)),
      // The window keeps nothing a page would read again but in the app itself: Althar quits and starts again on its home,
      // back where it was, at its size, so what shows is what was kept.
      reload: async () => {
        const mine = (await windows()).find((one) => one.id === named.name)
        // A workspace elsewhere's is made again beside the app's own, which a launch wouldn't open on it.
        if (mine !== undefined && mine.workspace !== 'here') {
          named.name = String((await ask('remake')).id)
          return
        }
        const [{ asked }, { width, height }] = [await ask('state'), await ask('window')]
        await stop()
        ;({ child, hooks, ended } = await start())
        named.name = await first()
        await ask(`resize ${String(width)} ${String(height)}`)
        // A page read again is still told the scheme and the motion it was told before.
        await window.emulate(emulated)
        const [, kind, id] = /^#?\/(projects|threads|settings)\/([^/?]+)/.exec(String(asked)) ?? []
        if (kind !== undefined && id !== undefined) await ask(`open ${kind === 'settings' ? kind : kind.slice(0, -1)} ${id}`)
        await ask('still')
      },
      name: async () => named.name,
      close: async () => {
        await answered('close')
        await window.closed()
      },
      buttonsLook: async () => String((await ask('state')).buttons),
      closeActivated: async (phase) => {
        await ask(`close ${phase}`)
        await window.closed()
      },
      closed: async () => {
        while (running() && (await windows()).some((one) => one.id === named.name)) await sleep(LOOK)
      },
      scrolled: async () => Math.round(Number((await ask('conversation')).scrolled)),
      scrollTo: async (px) => void (await ask(`conversation ${px}`)),
      holdRuntime: async (only) => {
        await ask(only === undefined ? 'runtime hold' : `runtime hold ${only}`)
        return async () => void (await ask('runtime release'))
      },
      connection: async () => {
        const { connection, role, device } = await ask('state workspace')
        return {
          state: connection as 'local',
          ...(typeof role === 'string' ? { role } : {}),
          ...(typeof device === 'string' ? { device } : {}),
        }
      },
      picksFolder: async () => (await ask('folder')).granted !== null,
      savedWorkspaces: async () => {
        const { saved } = await ask('workspaces')
        return (saved as ReadonlyArray<{ readonly id: string; readonly name: string }>).map(({ id, name }) => ({ id, name }))
      },
      openWorkspaces: async (...ids) => void (await ask(`switch ${ids.join(' ')}`)),
      watch: async (label) => {
        await ask(`watch ${label}`)
        return async () => (await ask(`watched ${label}`)).seen === true
      },
      timed: async (label) => {
        await ask(`timed ${label}`)
        return async () => {
          let ms: unknown = null
          await expect
            .poll(async () => {
              ms = (await ask('took')).ms
              return ms
            })
            .not.toBeNull()
          return Math.round(Number(ms))
        }
      },
      address: async () => String((await ask('state')).asked),
      go: async (address) => void (await ask(`go ${address}`)),
      memory: async () => {
        const [{ mb }, { elements }] = [await ask('memory'), await tree()]
        return { heapMB: Number(mb), nodes: elements.length }
      },
      openApart: async (id) => void (await ask(`apart ${id}`)),
    }
    NAMED.set(window, named)
    return window
  }

  const opened = windowOn({ name: await first() })
  const say = async (command: string) => void (await hooks.ask(command))
  const attention = () =>
    hooks.ask('attention') as unknown as Promise<{
      readonly notifications: ReadonlyArray<Notified>
      readonly count: number | null
      readonly holds: number
    }>
  const runtimePid = async () => ((await hooks.ask('runtime')).pid as number | null) ?? undefined
  const crashRuntime = async () => {
    const killed = await runtimePid()
    if (killed === undefined) throw new Error('No runtime runs')
    process.kill(killed, 'SIGKILL')
    await expect.poll(async () => [undefined, killed].includes(await runtimePid())).toBe(false)
    await expect.poll(async () => (await hooks.ask('state')).standing, { timeout: budget.medium }).toBe('Connected')
  }
  const tray: Tray = {
    click: async () => {
      await say('tray click')
      await expect.poll(async () => (await hooks.ask('tray state')).sheetOpen).toBe(true)
      return windowOn({ name: 'tray' })
    },
    notch: async () => (await hooks.ask('tray state')).notch === true,
    // The edge's window is the sheet's or the island's, which never show together.
    island: async () => {
      const { island } = await hooks.ask('tray state')
      return island === null ? undefined : windowOn({ name: 'tray' })
    },
  }
  const showing = async () =>
    (await windows())
      .filter((one) => one.shown)
      .map((one) => one.id)
      .toSorted()
  /** The window the app has open now, the first that shows. */
  const current = async () => windowOn({ name: await first() })
  const canvas: Canvas = {
    shown: async () => (await hooks.ask('web canvas')).canvas as { address: string; profile: string } | null,
    run: async <T>(script: string) => (await hooks.ask(`web eval ${JSON.stringify(script)}`)).value as T,
    reloadWith: async (script) => void (await hooks.ask(`web reload ${JSON.stringify(script)}`)),
    press: async (at, panel) => {
      const box = await panel.boundingBox()
      if (box === null) throw new Error('The canvas’s panel isn’t there to press in')
      await (await current()).mouse.click(box.x + at.x, box.y + at.y)
    },
    // Its page is painted into the window: the window's picture has it.
    screenshot: async (options, of) => (of ?? (await current())).screenshot(options),
  }
  const made: App = {
    kind: 'native',
    window: opened,
    canvas,
    windowAgain: current,
    closeWindow: async ({ reopening } = {}) => {
      const window = await current()
      await (reopening === undefined ? window.close() : window.closeActivated(reopening))
    },
    windowOpen: async () => (await windows()).length > 0,
    inFront: async () => (await showing()).length > 0,
    openFromTray: async () => {
      const sheet = await tray.click()
      await sheet.getByRole('button', { name: 'Open Althar' }).click()
    },
    sheetMade: async () => (await hooks.ask('tray state')).sheetOpen === true,
    saidInTray: async () => {
      const { said } = (await hooks.ask('tray said')) as { readonly said?: ReadonlyArray<readonly [string, string]> }
      return (said ?? []).map(([title, body]) => ({ title, body }))
    },
    usingComputer: async () => Number((await hooks.ask('computers')).states),
    opening: async (act) => {
      const before = new Set((await windows()).map((one) => one.id))
      await act()
      let name: string | undefined
      await expect
        .poll(
          async () => {
            name = (await windows()).find((one) => !before.has(one.id))?.id
            return name !== undefined
          },
          { message: 'Another window opens', timeout: budget.medium },
        )
        .toBe(true)
      return windowOn({ name: name as string })
    },
    putAway: () => say('put away'),
    launchAgain: (link, more) =>
      endOf(spawn(program(), link === undefined ? [] : [link], { env: { ...appEnv(home, env), ...more }, stdio: 'ignore' })),
    windows: async () => (await windows()).map((one) => one.id).toSorted(),
    showing,
    chooseFolder: (path) => say(`choose folder ${JSON.stringify(typeof path === 'string' ? [path] : path)}`),
    saveInto: (into) => say(`save into ${into}`),
    savesOffered: async () => (await hooks.ask('saves')).offered as ReadonlyArray<string>,
    // A second launch, on it: it hands the link to the one running, and ends.
    openLink: async (link) => {
      const code = await endOf(spawn(program(), [link], { env: appEnv(home, env), stdio: 'ignore', timeout: budget.medium }))
      if (code !== 0) throw new Error(`The second launch ended with ${code}, not handing its link over`)
    },
    catchOutside: () => say('outside catch'),
    outside: async () => {
      const lines = readFileSync(outside, 'utf8').split('\n').slice(0, -1)
      const opened = [...((await hooks.ask('outside')).opened as ReadonlyArray<string>), ...lines.slice(asked)]
      asked = lines.length
      return opened
    },
    catchButtons: () => say('buttons catch'),
    buttons: async () => (await hooks.ask('buttons')).asked as ReadonlyArray<'minimize' | 'maximize' | 'unmaximize'>,
    pressClose: async () => {
      // The window goes as it is clicked, so there is nothing after the click to wait for.
      await opened.getByRole('button', { name: 'Close the window' }).click()
      await opened.closed()
      await ended
    },
    attention: {
      catch: () => say('attention catch'),
      away: (is) => say(`attention ${is ? 'away' : 'back'}`),
      notifications: async () => (await attention()).notifications,
      click: (title) => say(title === undefined ? 'attention click' : `attention click ${title}`),
      count: async () => (await attention()).count,
      holds: async () => (await attention()).holds,
      power: (source) => say(`power ${source}`),
    },
    menu: {
      labels: async () => (await hooks.ask('menu')).menus as ReadonlyArray<string>,
      bar: async () => (await hooks.ask('menu')).bar === true,
    },
    tray,
    runtimePid,
    features: async () => {
      const { accounts, changes } = await hooks.ask('features')
      return { accounts: accounts === true, changes: changes === true }
    },
    shownFiles: async () => (await hooks.ask('shown')).shown as ReadonlyArray<string>,
    pressMenu: async (id) => void (await hooks.ask(id === 'quit' ? 'quit' : `menu ${id}`)),
    crashRuntime,
    online: async (is) => void (await hooks.ask(`online ${String(is)}`)),
    // The connection is OpenSSH's here, a child of the app.
    dropConnection: async () => {
      const children = execFileSync('ps', ['-A', '-o', 'pid=,ppid=,args='], { encoding: 'utf8' }).split('\n')
      const ssh = children
        .map((line) => /^\s*(\d+)\s+(\d+)\s+(.*)$/.exec(line) ?? [])
        .find(([, , parent, args]) => Number(parent) === child.pid && /^\S*ssh\s/.test(args ?? ''))
      if (ssh === undefined) throw new Error('No ssh connects a workspace')
      process.kill(Number(ssh[1]), 'SIGTERM')
    },
    reopen: () => say('reopen'),
    // The app hears nothing of it, as Electron's main doesn't.
    power: async () => {},
    quit: () => say('quit'),
    quitAnyway: stop,
    running,
    ended: () => ended,
    pasteFile: async (field, path) => {
      // Copied by another program, as File Explorer and Finder do: GPUI puts files on Linux's clipboard alone, and only takes
      // them elsewhere.
      if (PIPED) execFileSync('powershell', ['-NoProfile', '-Command', `Set-Clipboard -LiteralPath '${path.replaceAll("'", "''")}'`])
      else if (process.platform === 'darwin') {
        // Copied again where even another program finds nothing there: the copy is this driver's to make, the reading the app's.
        for (let tries = 0; tries < 3; tries++) {
          execFileSync('osascript', ['-l', 'JavaScript', '-e', COPIES_FILE, path])
          if (!clipboardOnMac().includes(' 0 items')) break
        }
      } else await hooks.ask(`copy files ${JSON.stringify([path])}`)
      // Another program's copy is the system's to hand on: what is pasted is what the app has of it by then.
      await expect
        .poll(async () => ((await hooks.ask('clipboard')) as { readonly files: ReadonlyArray<string> }).files.map((one) => basename(one)), {
          message: 'the app sees the file copied',
        })
        .toEqual([basename(path)])
        .catch((error: Error) => {
          if (process.platform === 'darwin') error.message += `\nAnother program reads the clipboard as: ${clipboardOnMac()}`
          throw error
        })
      await field.press('ControlOrMeta+v')
    },
    clipboardText: async () => ((await hooks.ask('clipboard')) as { readonly text: string | null }).text ?? '',
    close: async () => {
      await stop()
      rmSync(folder, { recursive: true, force: true })
      failRefused(refusedLog(home))
      if (!meant) failBroken([...panicsIn(said()).slice(before), ...overdrawnIn(said()), ...endedBy(child), ...stayed])
    },
  }
  NATIVE.set(made, (command) => {
    if (BREAKS.test(command)) meant = true
    return hooks.ask(command)
  })
  X_WINDOW.set(made, () => {
    if (child.pid === undefined) throw new Error('The native app doesn’t run')
    return xWindow(child.pid)
  })
  PROCESS.set(made, () => {
    if (child.pid === undefined) throw new Error('The native app doesn’t run')
    return child.pid
  })
  // A copy is taken there only after a key or a press of the person's own, which the driver's aren't.
  if (onWayland() && child.pid !== undefined) await swayTouched(child.pid)
  ENV.set(made, kept)
  return made
}
