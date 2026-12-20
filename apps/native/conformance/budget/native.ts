/*
 * The native app (crates/app, `althar-native`), launched by its command on the seeded profile with the environment the
 * specs give the Electron app (apps/desktop/e2e/support.ts, `launch`), and the window's size asked of it in
 * `ALTHAR_WINDOW_SIZE`. Its runtime is the Node child it starts (crates/shell/src/runtime/launch.rs: `node …
 * runtime/runtime.js`), picked by its command line and left out with what it starts.
 *
 * Its build with `test-hooks` serves a driver on a socket the launch names (`ALTHAR_DRIVER`, crates/app/src/hooks.rs):
 * `step` takes a scenario's steps through it as electron.ts takes them through Playwright, each once the window is
 * still. A build without it takes none, and a run then measures the window as it opens only when asked to
 * (`--undriven`), and says so in its result, which `--compare` won't hold to the budget. The launch waits for the line
 * of its output that says its first frame is drawn (`first frame`), and without one, only for its process to start.
 */

import { type ChildProcess, spawn } from 'node:child_process'
import { createWriteStream, existsSync, mkdtempSync, rmSync } from 'node:fs'
import { createConnection, type Socket } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { appPath } from '../../../desktop/e2e/support'
import { cannotTake, type Driver } from './driver'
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
}

/** The Node the native app starts its runtime on, or the runtime's bundle on its command line. */
export const NATIVE_RUNTIME = /(^|\/)node(\.exe)?(\s|$)|(^|[\s/])runtime\.js(\s|$)/

/** How long the launch waits for the app to say its first frame is drawn, in ms. */
const FIRST_FRAME = 15_000

/** How long the driver's socket has to appear once the first frame is drawn, in ms. */
const DRIVER_WAIT = 10_000

/** The app's driver (crates/app/src/hooks.rs): one command a line, each answered with a line of JSON. */
interface Hooks {
  /** Says a command, and what the app answered; fails where it says it couldn't. */
  readonly ask: (command: string) => Promise<Record<string, unknown>>
  readonly close: () => void
}

/** Connects to the driver on `path`, as soon as the app serves it. */
const hooksOn = async (path: string): Promise<Hooks> => {
  const by = performance.now() + DRIVER_WAIT
  while (!existsSync(path)) {
    if (performance.now() > by) throw new Error('The native app serves no driver: build it with --features test-hooks')
    await new Promise((resolve) => setTimeout(resolve, 50))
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
  // One at a time, as the driver reads them.
  let last: Promise<unknown> = Promise.resolve()
  const ask = (command: string) => {
    const asked = last.then(
      () =>
        new Promise<Record<string, unknown>>((resolve, reject) => {
          waiting.push((line) => {
            const answer = JSON.parse(line) as Record<string, unknown>
            if (answer.ok === true) resolve(answer)
            else reject(new Error(`The native app couldn’t ${command}: ${String(answer.error)}`))
          })
          socket.write(`${command}\n`)
        }),
    )
    last = asked.catch(() => undefined)
    return asked
  }
  return { ask, close: () => socket.destroy() }
}

/**
 * Takes one of a scenario's steps in the native app through its driver, returning once the window is still: opens a
 * project or a task's conversation by its id (from `facts`, as electron.ts goes to its address), and scrolls the
 * thread on show back to its first item, each earlier page read on the way, and down to its end.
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
  } else {
    await hooks.ask('thread first')
    await hooks.ask('still')
    await hooks.ask('thread end')
  }
  await hooks.ask('still')
}

/** The environment the specs launch the Electron app with, on `home` (apps/desktop/e2e/support.ts, `launch`). */
const profileEnv = (home: string): Record<string, string> => ({
  HOME: home,
  PATH: appPath(home),
  ALTHAR_PROFILE: join(home, 'profile'),
  ALTHAR_WORKTREES: join(home, 'worktrees'),
  ALTHAR_FAKE_AGENTS: '1',
  ALTHAR_CODE_HOME: home,
  ALTHAR_QUIT_WITHOUT_ASKING: '1',
  ALTHAR_FAKE_TRAY: '0',
})

/** The native app on `facts`' profile, its window `size`. */
export const nativeDriver = (facts: Facts, size: { readonly width: number; readonly height: number }, options: NativeOptions): Driver => {
  let app: ChildProcess | undefined
  let hooks: Promise<Hooks> | undefined
  // The driver's socket, in a folder of the run's own.
  const folder = mkdtempSync(join(tmpdir(), 'althar-native-'))
  const socket = join(folder, 'driver.sock')
  const launched = () => {
    if (app?.pid === undefined) throw new Error('The native app isn’t open')
    return app
  }
  const driven = () => {
    launched()
    hooks ??= hooksOn(socket)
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
          ALTHAR_WINDOW_SIZE: `${size.width}x${size.height}`,
          ALTHAR_DRIVER: `socket:${socket}`,
        },
        stdio: ['ignore', 'pipe', 'pipe'],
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
        throw new Error(`The native app ended as it started; its output is in ${options.log}`)
      const shown: Record<string, number> = said ? { window: performance.now() - started } : {}
      return shown
    },
    root: () => launched().pid ?? 0,
    runtime: (one: Proc) => options.runtime.test(one.command),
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
      await (await driven()).ask(`screenshot ${path}`)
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
