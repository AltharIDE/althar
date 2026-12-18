import { words } from '@althar/words'
import { BrowserWindow, globalShortcut, powerMonitor, screen, systemPreferences } from 'electron'

import { ownersIn, type RuntimeProcess } from '../runtimeProcess/runtimeProcess'
import type { Windows } from '../windows/windows'
import { tell } from '../ipc/ipc'
import { displayInputProblem } from './display'
import { computerChannel, handleComputerWindow } from './ipc'
import { computerSessions } from './sessions'
import { testComputerWorker } from './testNative'
import { computerWorker } from './worker'

/*
 * Computer use, as main holds it: the sessions a task's lead uses this
 * computer's screen and apps in (sessions.ts), asked for by the runtime's
 * tools over its own process and answered there (ipc.ts, `computerChannel`),
 * and allowed, paused and stopped from Althar's own window. Every session
 * stops when the runtime goes, its task ends, the screen locks or its
 * layout changes, the computer sleeps, the last window closes, Althar quits,
 * or the person presses Command-Shift-Escape (Control-Shift-Escape off a Mac).
 */

export interface ComputerUseOptions {
  /** The folder main runs from in the build, which the worker process is found from. */
  readonly here: string
  readonly runtime: Pick<RuntimeProcess, 'current' | 'hear' | 'gone'>
  readonly windows: Pick<Windows, 'mine' | 'local' | 'openThread'>
  readonly quitting: () => boolean
}

export const startComputerUse = ({ here, runtime, windows, quitting }: ComputerUseOptions) => {
  const computers = computerSessions({
    worker: () => (__ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_TEST_COMPUTER === '1' ? testComputerWorker() : computerWorker(here)),
    available: () =>
      // The tests' stand-in drives no display, so it runs where there is none, as on Linux headless (scripts/display.ts).
      (__ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_TEST_COMPUTER === '1') ||
      process.platform === 'darwin' ||
      process.platform === 'win32' ||
      (process.platform === 'linux' && Boolean(process.env.DISPLAY || process.env.WAYLAND_DISPLAY)),
    canAsk: () => !quitting() && windows.local().size > 0,
    // The Linux driver can compose all monitors into one frame. A primary-display grant cannot expose that frame.
    canShareDisplay: () => process.platform !== 'linux' || screen.getAllDisplays().length === 1,
    // macOS lets Althar see and use other apps only once the person switches these on for it.
    ...(process.platform === 'darwin' && !(__ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_TEST_COMPUTER === '1')
      ? {
          grants: () => ({
            screen: systemPreferences.getMediaAccessStatus('screen') === 'granted',
            access: systemPreferences.isTrustedAccessibilityClient(false),
          }),
        }
      : {}),
    desktopInputProblem: (action, frame) => {
      const focused = BrowserWindow.getFocusedWindow()
      const protectedWindows = BrowserWindow.getAllWindows()
        .filter((window) => !window.isDestroyed() && window.isVisible() && !window.isMinimized())
        .map((window) => window.getBounds())
      const inFront = focused !== null && windows.mine(focused.webContents)
      const { bounds, workArea } = screen.getPrimaryDisplay()
      // macOS keeps the menu bar above the work area; elsewhere a top panel there is the system’s too.
      const menuBar = { x: bounds.x, y: bounds.y, width: bounds.width, height: Math.max(0, workArea.y - bounds.y) }
      return displayInputProblem(action, frame, bounds, protectedWindows, inFront, menuBar)
    },
    changed: (state) => {
      for (const window of windows.local()) tell(window.webContents, 'althar:computer-state', state)
      if (state.phase === 'asking') windows.openThread(state.threadId, true)
    },
  })
  const connection = computerChannel(computers)
  for (const type of ['computer', 'computer-cancel', 'computer-turn-ended'])
    runtime.hear(type, (message, child) => {
      if (runtime.current() === child)
        connection.handle(message, (requestId, done) => {
          if (runtime.current() === child) child.postMessage({ type: 'computer-done', requestId, ...done })
        })
    })
  runtime.gone(() => connection.stop(words.main.processes.computer.runtimeStopped))
  runtime.hear('settled', (message) => {
    for (const owner of ownersIn(message.owners)) computers.stop(owner, words.main.processes.computer.taskEnded)
  })

  return {
    /** Stops every session, saying why. */
    stop: connection.stop,
    /** Answers Althar's own window on this computer's workspace, once the app is ready, and stops every session on what ends it. */
    ready: (mineLocal: Windows['mineLocal']) => {
      handleComputerWindow(computers, mineLocal)
      powerMonitor.on('lock-screen', () => connection.stop(words.main.processes.computer.locked))
      powerMonitor.on('suspend', () => connection.stop(words.main.processes.computer.asleep))
      powerMonitor.on('user-did-resign-active', () => connection.stop(words.main.processes.computer.sessionChanged))
      screen.on('display-added', () => connection.stop(words.main.processes.computer.layoutChanged))
      screen.on('display-removed', () => connection.stop(words.main.processes.computer.layoutChanged))
      screen.on('display-metrics-changed', () => connection.stop(words.main.processes.computer.layoutChanged))
      globalShortcut.register('CommandOrControl+Shift+Escape', () => connection.stop(words.main.processes.computer.stoppedByYou))
    },
  }
}
