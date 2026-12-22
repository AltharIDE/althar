import { type ChildProcess, execFileSync, spawn } from 'node:child_process'
import {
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
import { delimiter, dirname, join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'

import { budget } from '@althar/testing/budget'
import { expect } from '@playwright/test'

import { appEnv, failRefused, refusedLog } from '../support'
import type {
  App,
  AriaAttribute,
  Box,
  Canvas,
  Expectations,
  Expected,
  LaunchOptions,
  Loc,
  Role,
  RoleOptions,
  Scope,
  TextOptions,
  Wait,
  Win,
} from './app'
import {
  attributeOf,
  boundsOf,
  contentOf,
  type Element,
  type Found,
  keystroke,
  nameOf,
  resolve,
  type Step,
  textOf,
  type Tree,
  past,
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
const program = () =>
  process.env.ALTHAR_NATIVE_APP ??
  join(process.env.CARGO_TARGET_DIR ?? join(import.meta.dirname, '..', '..', '..', 'native', 'target'), 'release', 'althar-native')

const escaped = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')

/** How often a wait looks again at the window, in ms. */
const LOOK = 100

/**
 * How often a part is looked at for whether it keeps its place, how many looks in a row it must before it is pressed (what is
 * read a moment after a header shows moves it once), and how many it is given before it is pressed anyway.
 */
const STILL = 100
const STILL_FOR = 2
const STILL_LOOKS = 20

/** How many Tab stops `focus` walks before it gives up on reaching a part. */
const STOPS = 80

interface Hooks {
  /** Says a command, and what the app answered; fails where it says it couldn't. */
  readonly ask: (command: string) => Promise<Record<string, unknown>>
  readonly close: () => void
}

/** Connects to the driver on `path` once the app serves it. */
const hooksOn = async (path: string, child: ChildProcess, log: string): Promise<Hooks> => {
  const by = performance.now() + budget.medium
  while (!existsSync(path)) {
    if (child.exitCode !== null || child.signalCode !== null) throw new Error(`The native app ended as it started; its output is in ${log}`)
    if (performance.now() > by)
      throw new Error(`The native app serves no driver: build it with --features test-hooks (its output is in ${log})`)
    await sleep(50)
  }
  const socket: Socket = await new Promise((resolve, reject) => {
    const one = createConnection(path, () => resolve(one))
    one.once('error', reject)
  })
  let heard = ''
  const waiting: Array<(line: string) => void> = []
  socket.on('data', (chunk) => {
    heard += chunk.toString()
    for (let end = heard.indexOf('\n'); end !== -1; end = heard.indexOf('\n')) {
      const line = heard.slice(0, end)
      heard = heard.slice(end + 1)
      waiting.shift()?.(line)
    }
  })
  // One at a time, as the driver reads them. A command the app never answers is the test's to time out, as an action
  // that never ends is: the driver's own waits end before it (`LONG_WAIT` in hooks.rs) and say why.
  let last: Promise<unknown> = Promise.resolve()
  const ask = (command: string) => {
    const asked = last.then(
      () =>
        new Promise<Record<string, unknown>>((done, fail) => {
          waiting.push((line) => {
            const answer = JSON.parse(line) as Record<string, unknown>
            if (answer.ok === true) done(answer)
            else fail(new Error(`The native app couldn’t ${command}: ${String(answer.error)}`))
          })
          socket.write(`${command}\n`)
        }),
    )
    last = asked.catch(() => undefined)
    return asked
  }
  return { ask, close: () => socket.destroy() }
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
      if (step.by === 'nth') return `nth(${step.index})`
      if (step.by === 'filter') return `filter(${step.hasText === undefined ? '' : said(step.hasText)})`
      // `a.or(b)` is kept as two steps, each `or` one of them.
      if (step.by === 'or') return index === 0 ? described(step.other) : `or(${described(step.other)})`
      return `${step.by}()`
    })
    .join('.')

/** Where the window was shot, cropped to `box` (logical px, at the window's `scale`). */
const crop = (shot: string, path: string, box: { x: number; y: number; width: number; height: number }, scale: number) => {
  const [x, y, width, height] = [box.x, box.y, box.width, box.height].map((one) => Math.round(one * scale))
  execFileSync('convert', [shot, '-crop', `${width}x${height}+${x}+${y}`, '+repage', path])
}

/** The native app's X window, found by the process that made it, saved as a PNG: with xdotool and ImageMagick's `import`. */
const xShot = (pid: number, path: string) => {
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
  execFileSync('import', ['-window', id.trim(), `png:${path}`])
}

/** The native app on `home`, launched with the environment the specs give Electron's. */
export const launchNative = async (home: string, env: Record<string, string>, options: LaunchOptions): Promise<App> => {
  if (process.platform === 'linux' && process.env.DISPLAY === undefined && process.env.WAYLAND_DISPLAY === undefined)
    throw new Error('The native app needs a display: run the specs on Xvfb (scripts/e2e.ts), not on Chromium’s headless one')
  const folder = mkdtempSync(join(tmpdir(), 'althar-native-'))
  const socket = join(folder, 'driver.sock')
  const log = join(home, 'native.log')
  // Nothing goes to the person's real browser: what would is written down. (On Linux, where the specs run it.)
  const outside = join(folder, 'outside')
  const opener = join(folder, 'bin')
  mkdirSync(opener)
  writeFileSync(outside, '')
  writeFileSync(join(opener, 'xdg-open'), `#!/bin/sh\nprintf '%s\\n' "$1" >> '${outside}'\n`, { mode: 0o755 })
  // The engine its pages run on, where this computer has it already: else the app fetches it, as it does a person's.
  if (process.env.ALTHAR_E2E_CEF !== undefined) {
    const web = join(home, 'profile', 'web')
    mkdirSync(web, { recursive: true })
    for (const one of readdirSync(process.env.ALTHAR_E2E_CEF).filter((name) => name.startsWith('cef-')))
      if (!existsSync(join(web, one))) symlinkSync(join(process.env.ALTHAR_E2E_CEF, one), join(web, one))
  }
  /** Starts the app on the home, until its first screen shows. */
  const start = async (link?: string) => {
    rmSync(socket, { force: true })
    const given = appEnv(home, { ...env, ...(options.voice === undefined ? {} : { ALTHAR_FAKE_VOICE: options.voice }) })
    const child = spawn(program(), link === undefined ? [] : [link], {
      env: { ...given, PATH: `${opener}${delimiter}${given.PATH}`, ALTHAR_DRIVER: `socket:${socket}` },
      stdio: ['ignore', 'pipe', 'pipe'],
      // A group of its own, so what it starts (its runtime) ends with it.
      detached: true,
    })
    const output = createWriteStream(log, { flags: 'a' })
    child.stdout.pipe(output)
    child.stderr.pipe(output)
    await new Promise<void>((done, fail) => {
      child.once('spawn', done)
      child.once('error', (error) => fail(new Error(`The native app didn’t start (${program()}): ${error.message}`)))
    })
    const ended = new Promise<void>((done) => child.once('exit', () => done()))
    const hooks = await hooksOn(socket, child, log)
    // Its first screen as itself, as Electron's launch veil goes.
    await hooks.ask('ready')
    // Playwright has Electron's page say light unless the spec leaves it to the profile.
    if (options.scheme !== 'system') await hooks.ask('appearance light')
    return { child, hooks, ended }
  }
  let { child, hooks, ended } = await start(options.link)
  const stop = async () => {
    hooks.close()
    if (child.exitCode !== null || child.signalCode !== null || child.pid === undefined) return
    const group = -child.pid
    const running = child
    // The app alone is asked: it stops its runtime as Quit does, which a signal to the runtime too would cut short.
    child.kill('SIGTERM')
    // Where it doesn't end in time, the whole group at once.
    await expect
      .poll(() => running.exitCode !== null || running.signalCode !== null, { timeout: budget.small })
      .toBe(true)
      .catch(() => process.kill(group, 'SIGKILL'))
    await ended
  }

  const tree = async () => (await hooks.ask('tree')) as unknown as Tree

  /** The one part `steps` find, once it is there (and showing, where `showing`); several fail at once, as Playwright's strict locators do. */
  const one = async (steps: ReadonlyArray<Step>, showing: boolean, timeout = budget.medium): Promise<{ found: Found; tree: Tree }> => {
    const by = performance.now() + timeout
    for (;;) {
      const now = await tree()
      const found = resolve(now, steps)
      if (found.length > 1)
        throw new Error(`${described(steps)} finds ${found.length} parts: ${found.map((each) => textOf(now, each)).join(', ')}`)
      const [only] = found
      if (only !== undefined && (!showing || visibleOf(only))) return { found: only, tree: now }
      if (performance.now() > by)
        throw new Error(`${described(steps)} wasn’t ${showing ? 'showing' : 'there'} in ${timeout / 1000} s; ${shows(now)}`)
      await sleep(LOOK)
    }
  }

  /** What the window shows, for a failure to say: its parts with a role and a name, and its first lines of text. */
  const shows = (now: Tree) => {
    const parts = now.elements.filter((each) => each.visible && each.label !== null).map((each) => `${each.role} “${each.label}”`)
    const lines = now.texts.filter((each) => each.visible).map((each) => `“${each.text}”`)
    return `the window shows ${parts.join(', ') || 'no named part'}, and reads ${lines.slice(0, 20).join(', ') || 'nothing'}`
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
  /** Whether a part is laid out past the top or the bottom of what it is seen through. */
  const scrolledOut = (now: Tree, found: Found) => {
    const { clip } = 'element' in found ? found.element : found.line
    const box = boundsOf(found)
    // What clips it is empty where a card's own corners, scrolled away with it, clip it too: it starts where that ends.
    const past = (view: Pick<Box, 'y' | 'height'>) => box.y >= view.y + view.height || box.y + box.height <= view.y
    return (past({ y: 0, height: now.height }) || (clip !== undefined && past(clip))) && box.width > 0 && box.height > 0
  }

  /** Wheels over what the part is seen through, a part of its height at a time, until it shows whole. */
  const inView = (now: Tree, found: Found) => {
    const [box, view] = [boundsOf(found), seenThrough(now, found)]
    const middle = view.y + view.height / 2
    // One taller than what it is seen through is in view across its middle.
    if (box.height > view.height) return box.y <= middle && box.y + box.height >= middle
    return box.y >= 0 && box.y + box.height <= now.height && middleShows(now, found)
  }
  /** Whether a part's middle, where it is pressed, is inside what it is seen through. */
  const middleShows = (now: Tree, found: Found) => {
    const [box, view] = [boundsOf(found), seenThrough(now, found)]
    const middle = box.y + box.height / 2
    return middle >= view.y && middle <= view.y + view.height
  }
  const toView = async (steps: ReadonlyArray<Step>) => {
    const by = performance.now() + budget.medium
    for (;;) {
      const { found, tree: now } = await one(steps, false)
      const box = boundsOf(found)
      const view = seenThrough(now, found)
      if (visibleOf(found) && inView(now, found)) return
      if (performance.now() > by) throw new Error(`${described(steps)} didn’t scroll into view; ${shows(now)}`)
      const middle = view.y + view.height / 2
      const away = box.y + box.height / 2 - middle
      await hooks.ask(`scroll ${box.x + box.width / 2} ${middle} 0 ${-Math.sign(away) * Math.min(Math.abs(away), view.height / 2)} pixels`)
    }
  }

  const shoot = async (path: string, box?: Box) => {
    mkdirSync(dirname(path), { recursive: true })
    const whole = box === undefined ? path : join(folder, 'whole.png')
    try {
      await hooks.ask(`screenshot ${whole}`)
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
  })

  const STEPS = new WeakMap<Loc, ReadonlyArray<Step>>()
  const stepsOf = (other: Loc): ReadonlyArray<Step> => {
    const theirs = STEPS.get(other)
    if (theirs === undefined) throw new Error('A locator takes another of the same app')
    return theirs
  }
  /** Puts words in the field that has the keys, a new line as one, not as the Enter that sends. */
  const typing = async (words: string) => {
    for (const [index, line] of words.split('\n').entries()) {
      if (index > 0) await hooks.ask('key shift-enter')
      if (line !== '') await hooks.ask(`type ${JSON.stringify(line)}`)
    }
  }
  /** Where the pointer is: gpui-kit's driver takes a place with each press, as a page's pointer keeps its own. */
  let pointer = { x: 0, y: 0 }
  const point = async (x: number, y: number) => {
    // Past the window's edge, as a page's pointer may be put too, it is at the edge: gpui-kit's driver takes no place outside.
    const { width, height } = await hooks.ask('window')
    const within = (at: number, size: unknown) => Math.min(Math.max(at, 0), Number(size) - 1)
    pointer = { x: within(x, width), y: within(y, height) }
    await hooks.ask(`move ${pointer.x} ${pointer.y}`)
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
      const laid = await tree()
      const [there, ...others] = resolve(laid, steps)
      if (there !== undefined && others.length === 0 && (visibleOf(there) ? !middleShows(laid, there) : scrolledOut(laid, there)))
        await toView(steps)
      const seen = async () => boundsOf((await one(steps, true, timeout)).found)
      let box = await seen()
      for (let looks = 0, kept = 0; looks < STILL_LOOKS && kept < STILL_FOR; looks++) {
        await sleep(STILL)
        const next = await seen()
        const still = next.x === box.x && next.y === box.y && next.width === box.width && next.height === box.height
        kept = still ? kept + 1 : 0
        box = next
      }
      return { x: box.x + box.width / 2, y: box.y + box.height / 2 }
    }
    const click = async (options?: { readonly timeout?: number }) => {
      pointer = await middle(options?.timeout)
      await hooks.ask(`click ${pointer.x} ${pointer.y}`)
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
      for (let stop = 0; stop < STOPS; stop++) {
        if (await has()) return
        await hooks.ask(`key ${key}`)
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
              const so = wanted instanceof RegExp ? wanted.test(says) : says === wanted
              return { says, isNot: !so && !/^\(\d+ parts\)$/.test(says) }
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
    /** As Playwright has it, a part scrolled out of what it is seen through is visible still: it is laid out, to be scrolled to. */
    const laidOut = async () => {
      const now = await tree()
      const [only, ...others] = resolve(now, steps)
      if (only === undefined || others.length > 0 || visibleOf(only)) return stands()
      return scrolledOut(now, only) ? 'visible' : stands()
    }
    const counted = async () => String(resolve(await tree(), steps).length)
    const checks = (not: boolean): Expectations => ({
      toBeVisible: is('visible', laidOut, not),
      toBeHidden: is(/^(hidden|absent)$/, laidOut, not),
      toBeAttached: is(/^(visible|hidden)$/, stands, not),
      // Part of it shows inside its clip and the window's: what the tree says of a part that is visible.
      toBeInViewport: is('visible', stands, not),
      toHaveCount: (count, options) => said(String(count), counted, not, options),
      toHaveText: (wanted, options) => said(wanted instanceof RegExp ? wanted : normal(wanted), textNow, not, options),
      toContainText: (wanted, options) =>
        said(wanted instanceof RegExp ? wanted : new RegExp(escaped(normal(wanted))), textNow, not, options),
      toHaveAttribute: (name, value, options) => said(value, async () => String(await attributeNow(name)()), not, options),
      toBeChecked: (options) =>
        said(String(options?.checked ?? true), async () => String(await attributeNow('aria-checked')()), not, options),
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
      toBeFocused: is(
        'true',
        state((element) => element.focused),
        not,
      ),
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
        await hooks.ask(`key ${keystroke('ControlOrMeta+a')}`)
        await (words === '' ? hooks.ask('key backspace') : typing(words))
      },
      press: async (chord) => {
        await focus()
        await hooks.ask(`key ${keystroke(chord)}`)
      },
      pressSequentially: async (words) => {
        await focus()
        await hooks.ask(`type ${JSON.stringify(words)}`)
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
      waitFor: async (options) => void (await one(steps, true, options?.timeout)),
      scrollIntoViewIfNeeded: () => toView(steps),
      pickFiles: async (paths) => {
        await hooks.ask(`pick files ${JSON.stringify(paths)}`)
        await click()
      },
      dragFiles: async (paths) => {
        const at = await middle()
        await hooks.ask(`drag files ${at.x} ${at.y} ${JSON.stringify(paths)}`)
        return async () => void (await hooks.ask(`drop files ${at.x} ${at.y}`))
      },
      boundingBox: async () => boundsOf((await one(steps, false)).found),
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
      screenshot: async ({ path }) => shoot(path, boundsOf((await one(steps, true)).found)),
      expected,
    }
    STEPS.set(made, steps)
    return made
  }

  const window: Win = {
    ...scope([]),
    keyboard: {
      press: async (chord) => void (await hooks.ask(`key ${keystroke(chord)}`)),
      type: async (words) => void (await hooks.ask(`type ${JSON.stringify(words)}`)),
    },
    blur: async () => void (await hooks.ask('blur')),
    mouse: {
      move: async (x, y, options) => {
        const from = pointer
        const steps = options?.steps ?? 1
        for (let step = 1; step <= steps; step++)
          await point(from.x + ((x - from.x) * step) / steps, from.y + ((y - from.y) * step) / steps)
      },
      down: async () => void (await hooks.ask(`down ${pointer.x} ${pointer.y}`)),
      up: async () => void (await hooks.ask(`up ${pointer.x} ${pointer.y}`)),
      click: async (x, y) => {
        pointer = { x, y }
        await hooks.ask(`click ${x} ${y}`)
      },
      // A page's wheel moves what it shows down by a positive `y`; GPUI's moves the content, so the other way.
      wheel: async (x, y) => void (await hooks.ask(`scroll ${pointer.x} ${pointer.y} ${-x} ${-y} pixels`)),
    },
    setSize: async (width, height) => {
      await hooks.ask(`resize ${width} ${height}`)
      await expect
        .poll(async () => {
          const now = await hooks.ask('window')
          return [now.width, now.height]
        })
        .toEqual([width, height])
    },
    emulate: async ({ colorScheme, reducedMotion }) => {
      if (colorScheme !== undefined) await hooks.ask(`appearance ${colorScheme}`)
      if (reducedMotion !== undefined) await hooks.ask(`motion ${reducedMotion === 'reduce' ? 'reduce' : 'full'}`)
    },
    appearance: async () => ((await hooks.ask('window')).appearance === 'dark' ? 'dark' : 'light'),
    still: async () => void (await hooks.ask('still')),
    screenshot: ({ path, clip }) => shoot(path, clip),
    kept: async (key) => ((await hooks.ask(`kept ${key}`)) as { readonly kept: string | null }).kept,
    keep: async (key, value) => void (await hooks.ask(`keep ${key} ${value}`)),
    // The window keeps nothing a page would read again but in the app itself: Althar quits and starts again on its home,
    // back where it was, at its size, so what shows is what was kept.
    reload: async () => {
      const [{ asked }, { width, height }] = [await hooks.ask('state'), await hooks.ask('window')]
      await stop()
      ;({ child, hooks, ended } = await start())
      await hooks.ask(`resize ${String(width)} ${String(height)}`)
      const [, kind, id] = /^#?\/(projects|threads|settings)\/([^/?]+)/.exec(String(asked)) ?? []
      if (kind !== undefined && id !== undefined) await hooks.ask(`open ${kind === 'settings' ? kind : kind.slice(0, -1)} ${id}`)
      await hooks.ask('still')
    },
  }

  /** The runtime's process: the app's child that runs its bundle. */
  const runtimePid = () => {
    const children = execFileSync('ps', ['-A', '-o', 'pid=,ppid=,args='], { encoding: 'utf8' }).split('\n')
    for (const line of children) {
      const [, pid, parent, args] = /^\s*(\d+)\s+(\d+)\s+(.*)$/.exec(line) ?? []
      if (Number(parent) === child.pid && args?.includes('runtime.js')) return Number(pid)
    }
    return null
  }
  const crashRuntime = async () => {
    const killed = runtimePid()
    if (killed === null) throw new Error('No runtime runs')
    process.kill(killed, 'SIGKILL')
    await expect.poll(() => ![null, killed].includes(runtimePid())).toBe(true)
  }

  const canvas: Canvas = {
    shown: async () => (await hooks.ask('web canvas')).canvas as { address: string; profile: string } | null,
    run: async <T>(script: string) => (await hooks.ask(`web eval ${JSON.stringify(script)}`)).value as T,
    reloadWith: async (script) => void (await hooks.ask(`web reload ${JSON.stringify(script)}`)),
    press: async (at, panel) => {
      const box = await panel.boundingBox()
      if (box === null) throw new Error('The canvas’s panel isn’t there to press in')
      await window.mouse.click(box.x + at.x, box.y + at.y)
    },
    // Its page is painted into the window: the window's picture has it.
    screenshot: (options, of) => (of ?? window).screenshot(options),
  }
  const running = () => child.exitCode === null && child.signalCode === null
  const windows = () =>
    hooks.ask('windows') as Promise<{
      readonly open?: boolean
      readonly id?: string | null
      readonly active?: boolean
      readonly forwards?: number
    }>
  const quit = async () => void (await hooks.ask('quit'))
  /** How many times Althar had asked for its window to come forward when it was put away. */
  let askedBefore = 0

  return {
    kind: 'native',
    window,
    canvas,
    outside: async () =>
      readFileSync(outside, 'utf8')
        .split('\n')
        .filter((line) => line !== ''),
    quit,
    quitAnyway: async () => {
      if (running()) await quit()
      // The app may have gone with the first, where nothing kept it.
      const ended = expect.poll(running).toBe(false)
      await Promise.race([ended, quit().catch(() => undefined)])
      await ended
    },
    running,
    ended: () => ended,
    closeWindow: async ({ reopening } = {}) => {
      const { id } = await windows()
      await hooks.ask(reopening === undefined ? 'close' : `close reopening ${reopening}`)
      // Gone, or another in its place; or the app with it.
      await expect
        .poll(async () => {
          if (!running()) return true
          const now = await windows()
          return now.open !== true || now.id !== id
        })
        .toBe(true)
    },
    windowOpen: async () => (await windows()).open === true,
    openFromTray: async () => {
      await hooks.ask('tray click')
      let at: Box | undefined
      await expect
        .poll(async () => {
          const shown = (await hooks.ask('tray tree').catch(() => undefined)) as unknown as Tree | undefined
          const found = shown && resolve(shown, [{ by: 'role', role: 'button', options: { name: 'Open Althar' } }])
          at = found?.length === 1 && found[0] !== undefined && visibleOf(found[0]) ? boundsOf(found[0]) : undefined
          return at !== undefined
        })
        .toBe(true)
      if (at !== undefined) await hooks.ask(`tray press ${at.x + at.width / 2} ${at.y + at.height / 2}`)
    },
    sheetMade: async () =>
      hooks.ask('tray tree').then(
        () => true,
        () => false,
      ),
    saidInTray: async () => {
      const { said } = (await hooks.ask('tray said')) as { readonly said?: ReadonlyArray<readonly [string, string]> }
      return (said ?? []).map(([title, body]) => ({ title, body }))
    },
    usingComputer: async () => Number((await hooks.ask('computer states')).states),
    reopen: async () => void (await hooks.ask('reopen')),
    windowAgain: async () => {
      await expect.poll(async () => (await windows()).open).toBe(true)
      await hooks.ask('ready')
      return window
    },
    // GPUI can't hide a window. On Linux a window manager puts one away and brings it forward, and the specs' display has
    // none: there, it is before the person again once Althar has asked for that.
    putAway: async () => {
      askedBefore = Number((await windows()).forwards)
      if (process.platform === 'linux') return
      await hooks.ask('minimise')
      await expect.poll(async () => (await windows()).active).toBe(false)
    },
    inFront: async () => {
      const { active, forwards } = await windows()
      return process.platform === 'linux' ? Number(forwards) > askedBefore : active === true
    },
    launchAgain: () =>
      new Promise((done, fail) => {
        const second = spawn(program(), [], { env: appEnv(home, env), stdio: 'ignore' })
        second.on('error', fail)
        second.on('exit', done)
      }),
    saveInto: async (into) => void (await hooks.ask(`save into ${into}`)),
    savesOffered: async () => ((await hooks.ask('saves')) as { readonly offered: ReadonlyArray<string> }).offered,
    // A second launch, on it: it hands the link to the one running, and ends.
    openLink: (link) =>
      new Promise<void>((done, fail) => {
        const second = spawn(program(), [link], { env: appEnv(home, env), stdio: 'ignore', timeout: budget.medium })
        second.once('error', fail)
        second.once('exit', (code) =>
          code === 0 ? done() : fail(new Error(`The second launch ended with ${code}, not handing its link over`)),
        )
      }),
    features: async () => {
      const { accounts, changes } = await hooks.ask('features')
      return { accounts: accounts === true, changes: changes === true }
    },
    shownFiles: async () => (await hooks.ask('shown')).shown as ReadonlyArray<string>,
    pressMenu: async (id) => void (await hooks.ask(id === 'quit' ? 'quit' : `menu ${id}`)),
    crashRuntime,
    pasteFile: async (field, path) => {
      await hooks.ask(`copy files ${JSON.stringify([path])}`)
      await field.press('ControlOrMeta+v')
    },
    clipboardText: async () => ((await hooks.ask('clipboard')) as { readonly text: string | null }).text ?? '',
    chooseFolder: async (path) => void (await hooks.ask(`choose folder ${JSON.stringify(typeof path === 'string' ? [path] : path)}`)),
    close: async () => {
      await stop()
      rmSync(folder, { recursive: true, force: true })
      failRefused(refusedLog(home))
    },
  }
}
