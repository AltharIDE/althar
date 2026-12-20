/*
 * The native app (crates/app, `althar-native`), launched by its command on the seeded profile with the environment the
 * specs give the Electron app (apps/desktop/e2e/support.ts, `launch`), and the window's size asked of it in
 * `ALTHAR_WINDOW_SIZE`. Its runtime is the Node child it starts (crates/shell/src/runtime/launch.rs: `node …
 * runtime/runtime.js`), picked by its command line and left out with what it starts.
 *
 * Its driver doesn't exist yet (docs/plans/native.md, "C3. The flows, through one driver"): `step` is where it goes,
 * taking a scenario's steps as electron.ts takes them, each once the window is still. Until then a run measures the
 * window as it opens only when asked to (`--undriven`), and says so in its result, which `--compare` won't hold to the
 * budget. Nor does the app say yet when its first frame is drawn: the launch waits for a line of its output that says
 * so (`first frame`), and without one, only for its process to start.
 */

import { type ChildProcess, spawn } from 'node:child_process'
import { createWriteStream } from 'node:fs'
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

/**
 * Takes one of a scenario's steps in the native app, returning once the window is still: the native driver's place.
 * It will speak to the app's `test-hooks` build (docs/plans/native.md, "C4. Budgets"), as electron.ts speaks to
 * Electron through Playwright: open a project by its name, show or hide its conversation and its board, open a
 * task's conversation by its title (the ids of both are in `facts`), and scroll the thread on show back to its first
 * item and down to its end.
 */
const step = (one: Step, _facts: Facts, _app: ChildProcess): Promise<void> =>
  Promise.reject(cannotTake(one, `The native app has no driver yet to take “${one.do}”`))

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
  const launched = () => {
    if (app?.pid === undefined) throw new Error('The native app isn’t open')
    return app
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
        env: { ...inherited, ...profileEnv(facts.home), ALTHAR_WINDOW_SIZE: `${size.width}x${size.height}` },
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
      for (const one of steps) await step(one, facts, launched())
      return performance.now() - started
    },
    // The app can't draw its window to a file yet.
    shot: () => Promise.resolve(),
    close: async () => {
      if (app?.pid === undefined) return
      const pid = app.pid
      app = undefined
      const left = tree(pid)
      try {
        process.kill(-pid, 'SIGTERM')
      } catch {
        // Gone already.
      }
      await ended(left)
    },
  }
}
