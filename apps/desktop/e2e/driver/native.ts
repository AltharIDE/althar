import { type ChildProcess, execFileSync, spawn } from 'node:child_process'
import { createWriteStream, existsSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs'
import { createConnection, type Socket } from 'node:net'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'

import { budget } from '@althar/testing/budget'
import { expect } from '@playwright/test'

import { appEnv, failRefused, refusedLog } from '../support'
import type { App, AriaAttribute, Expectations, LaunchOptions, Loc, Role, RoleOptions, Scope, TextOptions, Win } from './app'
import { attributeOf, boundsOf, type Found, keystroke, resolve, type Step, textOf, type Tree, visibleOf } from './nativeTree'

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

/** How often a wait looks again at the window, in ms. */
const LOOK = 100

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
  const child = spawn(program(), [], {
    env: { ...appEnv(home, env), ALTHAR_DRIVER: `socket:${socket}` },
    stdio: ['ignore', 'pipe', 'pipe'],
    // A group of its own, so what it starts (its runtime) ends with it.
    detached: true,
  })
  const output = createWriteStream(log)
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

  const tree = async () => (await hooks.ask('tree')) as unknown as Tree

  /** The one part `steps` find, once it is there (and showing, where `showing`); several fail at once, as Playwright's strict locators do. */
  const one = async (steps: ReadonlyArray<Step>, showing: boolean): Promise<{ found: Found; tree: Tree }> => {
    const by = performance.now() + budget.medium
    for (;;) {
      const now = await tree()
      const found = resolve(now, steps)
      if (found.length > 1)
        throw new Error(`${described(steps)} finds ${found.length} parts: ${found.map((each) => textOf(now, each)).join(', ')}`)
      const [only] = found
      if (only !== undefined && (!showing || visibleOf(only))) return { found: only, tree: now }
      if (performance.now() > by)
        throw new Error(`${described(steps)} wasn’t ${showing ? 'showing' : 'there'} in ${budget.medium / 1000} s; ${shows(now)}`)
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

  const shoot = async (path: string, box?: Found) => {
    mkdirSync(dirname(path), { recursive: true })
    const whole = box === undefined ? path : join(folder, 'whole.png')
    try {
      await hooks.ask(`screenshot ${whole}`)
    } catch (error) {
      // GPUI renders to an image only on macOS and Windows: on Linux, the X window as the display has it.
      if (process.platform !== 'linux' || child.pid === undefined) throw error
      xShot(child.pid, whole)
    }
    if (box !== undefined) crop(whole, path, boundsOf(box), (await tree()).scale)
  }

  const scope = (before: ReadonlyArray<Step>): Scope => ({
    getByRole: (role: Role, options: RoleOptions = {}) => loc([...before, { by: 'role', role, options }]),
    getByText: (text, options: TextOptions = {}) => loc([...before, { by: 'text', text, options }]),
  })

  const STEPS = new WeakMap<Loc, ReadonlyArray<Step>>()

  const loc = (steps: ReadonlyArray<Step>): Loc => {
    const what = () => described(steps)
    const normal = (said: string) => said.replace(/\s+/g, ' ').trim()
    const text = async () => {
      const { found, tree: now } = await one(steps, false)
      return textOf(now, found)
    }
    const attribute = async (name: AriaAttribute) => attributeOf((await one(steps, false)).found, name)
    /** What an assertion looks at each time it looks: the one part as it is now, or what stands in its place. */
    const now = async <T>(read: (tree: Tree, found: Found) => T): Promise<T | string> => {
      const seen = await tree()
      const found = resolve(seen, steps)
      const [only] = found
      return found.length === 1 && only !== undefined ? read(seen, only) : `(${found.length} parts)`
    }
    const textNow = async () => normal(String(await now(textOf)))
    const attributeNow = (name: AriaAttribute) => () => now((_, found) => attributeOf(found, name))
    const click = async () => {
      const box = boundsOf((await one(steps, true)).found)
      await hooks.ask(`click ${box.x + box.width / 2} ${box.y + box.height / 2}`)
    }
    /** Has the part take keys: a field by a click on it, where it hasn't focus already. */
    const focus = async () => {
      const { found } = await one(steps, true)
      if ('element' in found && found.element.focused === true) return
      if ('element' in found && found.element.role !== null && /input/.test(found.element.role)) return click()
      throw new Error(`${what()} can’t take keys in the native app without a click, which would press it`)
    }
    const wait = (options?: { readonly timeout?: number }) => ({ timeout: budget.medium, ...options, message: what() })
    const expected: Expectations = {
      toBeVisible: (options) => saying(expect.poll(() => standing(steps), wait(options)).toBe('visible')),
      toBeHidden: (options) => saying(expect.poll(() => standing(steps), wait(options)).toMatch(/^(hidden|absent)$/)),
      toHaveCount: (count, options) => saying(expect.poll(async () => resolve(await tree(), steps).length, wait(options)).toBe(count)),
      toHaveText: (wanted, options) =>
        saying(
          wanted instanceof RegExp
            ? expect.poll(textNow, wait(options)).toMatch(wanted)
            : expect.poll(textNow, wait(options)).toBe(normal(wanted)),
        ),
      toContainText: (wanted, options) =>
        saying(
          wanted instanceof RegExp
            ? expect.poll(textNow, wait(options)).toMatch(wanted)
            : expect.poll(textNow, wait(options)).toContain(normal(wanted)),
        ),
      toHaveAttribute: (name, value, options) =>
        saying(
          value instanceof RegExp
            ? expect.poll(attributeNow(name), wait(options)).toMatch(value)
            : expect.poll(attributeNow(name), wait(options)).toBe(value),
        ),
      toBeChecked: (options) => saying(expect.poll(attributeNow('aria-checked'), wait(options)).toBe(String(options?.checked ?? true))),
    }
    const made: Loc = {
      ...scope(steps),
      first: () => loc([...steps, { by: 'first' }]),
      last: () => loc([...steps, { by: 'last' }]),
      nth: (index) => loc([...steps, { by: 'nth', index }]),
      filter: (options) => loc([...steps, { by: 'filter', ...options }]),
      or: (other) => {
        const theirs = STEPS.get(other)
        if (theirs === undefined) throw new Error('`or` takes a locator of the same app')
        return loc([
          { by: 'or', other: steps },
          { by: 'or', other: theirs },
        ])
      },
      click,
      fill: async (words) => {
        await focus()
        await hooks.ask(`key ${keystroke('ControlOrMeta+a')}`)
        await hooks.ask(words === '' ? 'key backspace' : `type ${JSON.stringify(words)}`)
      },
      press: async (chord) => {
        await focus()
        await hooks.ask(`key ${keystroke(chord)}`)
      },
      count: async () => resolve(await tree(), steps).length,
      isVisible: async () => {
        const now = await standing(steps)
        if (now.endsWith('parts')) throw new Error(`${what()} finds ${now}`)
        return now === 'visible'
      },
      textContent: text,
      getAttribute: attribute,
      screenshot: async ({ path }) => shoot(path, (await one(steps, true)).found),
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
    screenshot: ({ path }) => shoot(path),
    reload: () => Promise.reject(new Error('The native window has no reload: relaunch the app on its home instead')),
  }

  return {
    kind: 'native',
    window,
    chooseFolder: async (path) => void (await hooks.ask(`choose folder ${JSON.stringify(typeof path === 'string' ? [path] : path)}`)),
    close: async () => {
      hooks.close()
      if (child.exitCode === null && child.signalCode === null && child.pid !== undefined) {
        const group = -child.pid
        try {
          process.kill(group, 'SIGTERM')
        } catch {
          // Gone already.
        }
        // Its runtime stopped as Quit stops it, or, where it doesn't end in time, the whole group at once.
        await expect
          .poll(() => child.exitCode !== null || child.signalCode !== null, { timeout: budget.small })
          .toBe(true)
          .catch(() => process.kill(group, 'SIGKILL'))
        await ended
      }
      rmSync(folder, { recursive: true, force: true })
      failRefused(refusedLog(home))
    },
  }
}
