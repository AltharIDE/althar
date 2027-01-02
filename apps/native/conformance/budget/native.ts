/*
 * The native app (crates/app, `althar-native`), launched by its command on the seeded profile with the environment the
 * specs give the Electron app (apps/desktop/e2e/support.ts, `launch`), and the window's size asked of it in
 * `ALTHAR_WINDOW_SIZE`. Its runtime is the Node child it starts (crates/shell/src/runtime/launch.rs: `node …
 * runtime/runtime.js`), or the runtime in Rust where the environment names one (`ALTHAR_RUNTIME_PROGRAM`), picked by its command
 * line and left out with what it starts.
 *
 * Its build with `test-hooks` serves a driver on a socket the launch names, or on Windows on its own input and output
 * (`ALTHAR_DRIVER`, crates/app/src/hooks.rs):
 * `step` takes a scenario's steps through it as electron.ts takes them through Playwright, each once the window is
 * still, and scrolls a thread through as electron.ts does, 40 px a frame. A build without it takes none, and a run then
 * measures the window as it opens only when asked to (`--undriven`), and says so in its result, which `--compare` won't
 * hold to the budget. The launch waits for the line of its output that says its first frame is drawn (`first frame`,
 * the window's), and then for the driver to say its first screen shows as itself (`ready`), the moment Electron's
 * launch veil goes; without a driver, only for its process to start. Every question to the driver has a deadline.
 *
 * Its shots are the driver's where it can take them, and on Linux, where GPUI can't render to an image, the X
 * window's, as `import` (ImageMagick) reads it from the run's own display.
 */

import { type ChildProcess, execFileSync, spawn } from 'node:child_process'
import { createWriteStream, existsSync, mkdtempSync, rmSync, readFileSync } from 'node:fs'
import { createConnection, type Socket } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import type { Readable, Writable } from 'node:stream'

import { appPath, homeIn } from '../../../desktop/e2e/support'
import { cannotTake, type Driver, type Engine } from './driver'
import { ended, type Proc, tree } from './memory'
import type { Step } from './scenarios'
import type { Facts } from './seed'

export interface NativeOptions {
  /** The app's command and its arguments. */
  readonly command: ReadonlyArray<string>
  /** Picks the runtime by its command line. */
  readonly runtime: RegExp
  /** Where the app's output is written. */
  readonly log: string
  /** The Node the app runs its runtime on, given it as `ALTHAR_NODE`; else the one it finds. */
  readonly node?: string
  /** Not left to come to rest once its first screen shows: what is asked next is asked at once (launch.ts). */
  readonly atOnce?: boolean
}

/** The Node the native app starts its runtime on, or the runtime's bundle on its command line; or the runtime in Rust, its own program. */
export const NATIVE_RUNTIME = /(^|[\\/])node(\.exe)?(\s|$)|(^|[\s\\/])runtime\.js(\s|$)|(^|[\\/])althar-runtime(\.exe)?"?(\s|$)/

/** How long the launch waits for the app to say its first frame is drawn, in ms. */
const FIRST_FRAME = 15_000

/** How long the driver's socket has to appear once the first frame is drawn, in ms. */
const DRIVER_WAIT = 10_000

/**
 * How long the driver has to answer a command, in ms: longer than the longest it waits itself (`LONG_WAIT` in
 * hooks.rs, two minutes), so its own word on why comes first.
 */
const ANSWER_WAIT = 150_000

/** The app's driver (crates/app/src/hooks.rs): one command a line, each answered with a line of JSON. */
interface Hooks {
  /** Says a command, and what the app answered; fails where it says it couldn't, or doesn't answer in time. */
  readonly ask: (command: string) => Promise<Record<string, unknown>>
  readonly close: () => void
}

/** The last lines the app wrote, for an error to say. */
const lastWords = (log: string) => {
  const said = existsSync(log) ? readFileSync(log, 'utf8').trim().split('\n').slice(-12).join('\n') : ''
  return said === '' ? 'It has written nothing' : `It last wrote:\n${said}\n`
}

/** Connects to the driver on `path`, as soon as the app serves it; what it wrote is in `log`. */
const socketOn = async (path: string, log: string): Promise<Socket> => {
  const by = performance.now() + DRIVER_WAIT
  while (!existsSync(path)) {
    if (performance.now() > by)
      throw new Error(`The native app serves no driver: it wasn’t built with --features test-hooks, or never got as far. ${lastWords(log)}`)
    await new Promise((resolve) => setTimeout(resolve, 50))
  }
  return new Promise((resolve, reject) => {
    const one = createConnection(path, () => resolve(one))
    one.once('error', reject)
  })
}

/** Speaks to the driver: a command a line on `input`, its answers the lines of JSON on `output`, among what else is said there. */
const hooksOn = (input: Writable, output: Readable, close: () => void): Hooks => {
  let heard = ''
  const waiting: Array<(line: string) => void> = []
  output.on('data', (chunk) => {
    heard += chunk.toString()
    for (let end = heard.indexOf('\n'); end !== -1; end = heard.indexOf('\n')) {
      const line = heard.slice(0, end)
      heard = heard.slice(end + 1)
      if (line.startsWith('{')) waiting.shift()?.(line)
    }
  })
  // One at a time, as the driver reads them. One unanswered in time leaves the answers out of step: none is asked after.
  let last: Promise<unknown> = Promise.resolve()
  let lost: string | undefined
  const ask = (command: string) => {
    const asked = last.then(
      () =>
        new Promise<Record<string, unknown>>((resolve, reject) => {
          if (lost !== undefined) return reject(new Error(`The native app’s driver stopped answering at ${lost}`))
          const late = setTimeout(() => {
            lost = command
            close()
            reject(new Error(`The native app didn’t answer ${command} in ${ANSWER_WAIT / 1000} s`))
          }, ANSWER_WAIT)
          waiting.push((line) => {
            clearTimeout(late)
            const answer = JSON.parse(line) as Record<string, unknown>
            if (answer.ok === true) resolve(answer)
            else reject(new Error(`The native app couldn’t ${command}: ${String(answer.error)}`))
          })
          input.write(`${command}\n`)
        }),
    )
    last = asked.catch(() => undefined)
    return asked
  }
  return { ask, close }
}

/**
 * Takes one of a scenario's steps in the native app through its driver, returning once the window is still: opens a
 * project or a task's conversation by its id (from `facts`, as electron.ts goes to its address), and scrolls the
 * thread on show back to its first item, each earlier page read on the way, and then down to its end 40 px a frame,
 * as electron.ts scrolls Electron's.
 */
const step = async (one: Step, facts: Facts, hooks: Hooks): Promise<void> => {
  if (one.do === 'project') {
    const project = facts.projects.find((each) => each.name === one.name)
    if (project === undefined) throw cannotTake(one, `No project named ${one.name} in the seeded profile`)
    await hooks.ask(`open project ${project.id}`)
  } else if (one.do === 'panes') {
    // A project's screen is its board alone until its panes come (wave 2).
    if (one.conversation || !one.board) throw cannotTake(one, 'The native app shows a project’s board alone for now')
  } else if (one.do === 'task') {
    const task = facts.tasks.find((each) => each.title === one.title)
    if (task === undefined) throw cannotTake(one, `No task titled ${one.title} in the seeded profile`)
    await hooks.ask(`open thread ${task.threadId}`)
  } else if (one.do === 'changed file') {
    await hooks.ask('click label:"Outputs o"')
    await hooks.ask('still')
    await hooks.ask(`click label:"Open the diff of ${one.path}"`)
    await hooks.ask('still')
    await hooks.ask('click label:"Rendered"')
  } else {
    await hooks.ask('thread first')
    await hooks.ask('still')
    await hooks.ask('thread through 40')
  }
  await hooks.ask('still')
}

/** What a Node says it is: its versions, and whether its V8 compresses pointers (Electron's, run as Node, too). */
export const engineOf = (exe: string): Engine | undefined => {
  try {
    const said = execFileSync(
      exe,
      ['-p', 'JSON.stringify([process.versions.node, process.versions.v8, process.config.variables.v8_enable_pointer_compression])'],
      { encoding: 'utf8', env: { ...process.env, ELECTRON_RUN_AS_NODE: '1' }, timeout: 30_000 },
    )
    const [node, v8, compressed] = JSON.parse(said) as [string, string, number | boolean]
    return { on: exe, node, v8, pointerCompression: Boolean(compressed) }
  } catch {
    return undefined
  }
}

/** Saves the app's X window, found by the process that made it, as a PNG: with xdotool and ImageMagick's `import`. */
const windowShot = (pid: number, path: string) => {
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

/** The environment the specs launch the Electron app with, on `home` (apps/desktop/e2e/support.ts, `launch`). */
const profileEnv = (home: string): Record<string, string> => ({
  ...homeIn(home),
  PATH: appPath(home),
  ALTHAR_PROFILE: join(home, 'profile'),
  ALTHAR_WORKTREES: join(home, 'worktrees'),
  ALTHAR_FAKE_AGENTS: '1',
  ALTHAR_CODE_HOME: home,
  ALTHAR_QUIT_WITHOUT_ASKING: '1',
  ALTHAR_FAKE_TRAY: '0',
})

/** The native app's driver, which can be asked its hooks' other commands too (frames.ts). */
export interface NativeDriver extends Driver {
  readonly ask: Hooks['ask']
}

/** The native app on `facts`' profile, its window `size`. */
export const nativeDriver = (
  facts: Facts,
  size: { readonly width: number; readonly height: number },
  options: NativeOptions,
): NativeDriver => {
  let app: ChildProcess | undefined
  let hooks: Promise<Hooks> | undefined
  // A driver's socket is a Unix socket: on Windows it speaks on the app's own input and output.
  const windows = process.platform === 'win32'
  // The driver's socket, in a folder of the run's own.
  const folder = mkdtempSync(join(tmpdir(), 'althar-native-'))
  const socket = join(folder, 'driver.sock')
  const launched = () => {
    if (app?.pid === undefined) throw new Error('The native app isn’t open')
    return app
  }
  const driven = () => {
    const { stdin, stdout } = launched()
    hooks ??=
      stdin !== null && stdout !== null
        ? Promise.resolve(hooksOn(stdin, stdout, () => stdin.end()))
        : socketOn(socket, options.log).then((one) => hooksOn(one, one, () => one.destroy()))
    return hooks
  }
  return {
    launch: async () => {
      const [program, ...args] = options.command
      if (program === undefined) throw new Error('No command for the native app')
      const started = performance.now()
      const inherited = Object.fromEntries(
        Object.entries(process.env).filter(([name]) => name !== 'ELECTRON_RUN_AS_NODE' && !name.startsWith('GIT_')),
      )
      const child = spawn(program, args, {
        env: {
          ...inherited,
          ...profileEnv(facts.home),
          ...(options.node === undefined ? {} : { ALTHAR_NODE: options.node }),
          ALTHAR_WINDOW_SIZE: `${size.width}x${size.height}`,
          ALTHAR_DRIVER: windows ? 'stdin' : `socket:${socket}`,
          // Under the light and the mark, as a person's and as Electron's here: a driven app goes without them unasked.
          ALTHAR_LAUNCH: process.env.ALTHAR_LAUNCH ?? 'play',
        },
        stdio: [windows ? 'pipe' : 'ignore', 'pipe', 'pipe'],
        // A group of its own, so what it starts ends with it.
        detached: true,
      })
      app = child
      const log = createWriteStream(options.log)
      child.stdout?.pipe(log)
      child.stderr?.pipe(log)
      await new Promise<void>((resolve, reject) => {
        child.once('spawn', resolve)
        child.once('error', reject)
      })
      const drawn = new Promise<boolean>((resolve) => {
        const hear = (chunk: Buffer) => {
          if (/first[- ]frame/i.test(chunk.toString())) resolve(true)
        }
        child.stdout?.on('data', hear)
        child.stderr?.on('data', hear)
        child.once('exit', () => resolve(false))
        setTimeout(() => resolve(false), FIRST_FRAME)
      })
      const said = await drawn
      if (child.exitCode !== null || child.signalCode !== null)
        throw new Error(`The native app ended as it started; its output is in ${options.log}. ${lastWords(options.log)}`)
      const shown: Record<string, number> = said ? { window: performance.now() - started } : {}
      // Its first screen as itself, as electron.ts waits for the launch's veil to go; then still, as it waits there.
      const on = await driven().catch(() => undefined)
      if (on === undefined) return shown
      const { cpuMs } = await on.ask('ready')
      const ready = performance.now() - started
      if (options.atOnce !== true) await on.ask('still')
      return { ...shown, ready, ...(typeof cpuMs === 'number' ? { 'its CPU until then': cpuMs } : {}) }
    },
    root: () => launched().pid ?? 0,
    ask: async (command) => (await driven()).ask(command),
    runtime: (one: Proc) => options.runtime.test(one.command),
    engine: () => {
      const found = tree(launched().pid ?? 0).find((one) => one.pid !== launched().pid && options.runtime.test(one.command))
      return Promise.resolve(found?.exe === undefined ? undefined : engineOf(found.exe))
    },
    roles: () => Promise.resolve(new Map([[launched().pid ?? 0, 'app']])),
    take: async (steps) => {
      const started = performance.now()
      for (const one of steps) {
        const on = await driven().catch((error: unknown) => {
          throw cannotTake(one, error instanceof Error ? error.message : String(error))
        })
        await step(one, facts, on)
      }
      return performance.now() - started
    },
    shot: async (path) => {
      // From outside where it can be: a picture the app draws of itself leaves some 7 MB of graphics memory with it, which
      // the phases after it would count.
      if (process.platform === 'linux' && process.env.DISPLAY !== undefined) windowShot(launched().pid ?? 0, path)
      else await (await driven()).ask(`screenshot ${path}`)
    },
    close: async () => {
      if (app?.pid === undefined) return
      const pid = app.pid
      app = undefined
      void hooks?.then((on) => on.close()).catch(() => undefined)
      hooks = undefined
      const left = tree(pid)
      try {
        process.kill(-pid, 'SIGTERM')
      } catch {
        // Gone already.
      }
      await ended(left)
      rmSync(folder, { recursive: true, force: true })
    },
  }
}
