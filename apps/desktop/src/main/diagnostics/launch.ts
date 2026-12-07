import { app } from 'electron'

import { keepCompiledNow } from '../../startup/compileCache'
import { hear } from '../ipc/ipc'
import { watchLag } from './lag'
import { loginItemOf, openedAtLogin, opensAtLogin } from '../preferences/loginItem'
import type { Logs } from './logs'

/*
 * This launch as main's log tells it (DEV-61): when the process started and
 * each step the window and the runtime reach, from that start, and each few
 * seconds in which this thread ran late. And its first screen, drawn or not
 * to come, which work in the background waits for: the runtime's, the
 * updater's, and keeping what this launch compiled for the next. Whether the
 * system opened it at login, and whether it opens the next at login.
 */

/** How long after the first screen what was compiled is written, so it doesn't compete with the screen's first reads. */
const KEEP_COMPILED_AFTER = 5_000

/** Starts the launch's log, with `tellRuntime` saying to the runtime that the first screen is up. */
export const startLaunch = (logs: Pick<Logs, 'info' | 'warn'>, tellRuntime: () => void) => {
  const mark = (stage: string, duration_ms?: number, window_id?: number) =>
    logs.info('Startup', { stage, elapsed_ms: Math.round(process.uptime() * 1000), duration_ms, pid: process.pid, window_id })
  logs.info('Startup', { stage: 'process-start', elapsed_ms: 0, pid: process.pid })
  mark('main-entry')
  // Each few seconds in which this thread ran late, as the runtime's log says of its own (lag.ts).
  watchLag((lag) => logs.warn('Event loop ran late', { max_ms: lag.maxMs, p99_ms: lag.p99Ms, mean_ms: lag.meanMs }))
  let drawn = false
  let compiledKept = false
  let releaseBackground: () => void = () => {}
  const background = new Promise<void>((resolve) => {
    releaseBackground = resolve
  })
  /** The first screen is up, or none will be: what waits in the background may start, and the runtime is told. */
  const firstScreen = () => {
    drawn = true
    releaseBackground()
    tellRuntime()
  }
  hear('althar:startup', (event, stage, duration) => {
    if (typeof stage !== 'string' || !/^[a-z-]{1,60}$/.test(stage)) return
    mark(stage, typeof duration === 'number' && Number.isFinite(duration) ? duration : undefined, event.sender.id)
    if (stage === 'first-screen-drawn') {
      firstScreen()
      // What this launch compiled is kept for the next, once the first screen is up (startup/compileCache.ts): after an update, once.
      if (!compiledKept) setTimeout(keepCompiledNow, KEEP_COMPILED_AFTER).unref()
      compiledKept = true
    }
  })
  return {
    /** Puts a step of the start in the log, with how long it took where that's known, and the window it was in. */
    mark,
    firstScreen,
    /** Whether the first screen is up, or none will be. */
    drawn: () => drawn,
    /** Settles once the first screen is up, or none will be. */
    background,
  }
}

/** Whether the system opened this launch at login, to start in the background with no window (main/preferences/loginItem.ts). */
export const startedAtLogin = () =>
  app.isPackaged &&
  openedAtLogin(process.platform, process.argv, process.platform === 'darwin' && app.getLoginItemSettings().wasOpenedAtLogin)

/*
 * Althar opening at login, in the background, as the person's switch says (main/preferences/loginItem.ts): told to the system as it
 * changes, only from a packaged app, since a development build would open Electron itself at every login.
 */
export const startAtLogin = (on: boolean) => {
  if (app.isPackaged && opensAtLogin(process.platform)) app.setLoginItemSettings(loginItemOf(on, process.platform))
}
