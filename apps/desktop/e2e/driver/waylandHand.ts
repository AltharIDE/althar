import { execFileSync, spawnSync } from 'node:child_process'
import { join } from 'node:path'

import type { App } from './app'
import type { Hand } from './hand'
import { PROCESS } from './native'

/* The hand on Wayland, where only the compositor moves the pointer and knows the windows: Sway's own commands, a
 * keyboard the desktop is given for the keys, wl-clipboard for
 * what is copied and Mako for notifications. */

interface Node {
  readonly id: number
  readonly pid?: number
  readonly app_id?: string | null
  readonly focused: boolean
  readonly urgent?: boolean
  readonly visible?: boolean
  readonly rect: { readonly x: number; readonly y: number }
  readonly window_rect: { readonly x: number; readonly y: number }
  readonly nodes: ReadonlyArray<Node>
  readonly floating_nodes: ReadonlyArray<Node>
}

const sway = (...args: ReadonlyArray<string>) => execFileSync('swaymsg', [...args], { encoding: 'utf8' })

const windows = (): ReadonlyArray<Node> => {
  const within = (node: Node): ReadonlyArray<Node> => [node, ...[...node.nodes, ...node.floating_nodes].flatMap(within)]
  return within(JSON.parse(sway('-t', 'get_tree', '--raw')) as Node).filter((one) => typeof one.app_id === 'string')
}

const windowOf = (app: App): Node => {
  const found = windows().find((one) => one.pid === PROCESS.get(app)?.())
  if (found === undefined) throw new Error('The app has no window on the display')
  return found
}

const PYTHON = process.env.ALTHAR_E2E_PYTHON ?? '/usr/bin/python3'
/** Asks the keyboard the desktop was given (fixtures/waylandHand.py). */
const keyboard = (...asked: ReadonlyArray<string>) =>
  execFileSync(PYTHON, [join(import.meta.dirname, '..', 'fixtures', 'waylandHand.py'), ...asked])

/** The pointer goes to a place on the display, and presses there. */
const pressAt = (x: number, y: number) => {
  sway(`seat - cursor set ${x} ${y}`)
  spawnSync('sleep', ['0.1'])
  sway('seat - cursor press button1')
  sway('seat - cursor release button1')
}

export const waylandHand: Hand = {
  windowsOf: (named) =>
    windows()
      .filter((one) => one.app_id === named)
      .map((one) => String(one.id)),
  press: (app, x, y) => {
    const { rect, window_rect } = windowOf(app)
    pressAt(rect.x + window_rect.x + x, rect.y + window_rect.y + y)
  },
  keys: (chords) => keyboard('key', ...chords),
  types: (words) => keyboard('type', words),
  forward: (window) => sway(`[con_id=${window}] focus`),
  // Sway brings forward only what the window in front asked for, and marks what comes by a notification or a launcher: with a
  // token it takes, as GNOME and KDE bring it forward by.
  inFront: (app) => {
    const { focused, urgent } = windowOf(app)
    return focused || urgent === true
  },
  copied: () => spawnSync('timeout', ['2', 'wl-paste', '--no-newline'], { encoding: 'utf8' }).stdout,
  copies: (kind, what) => {
    execFileSync('wl-copy', ['--type', kind], { input: what, stdio: ['pipe', 'ignore', 'ignore'] })
  },
  noticed: () => (JSON.parse(execFileSync('makoctl', ['list'], { encoding: 'utf8' })) as { data: [ReadonlyArray<unknown>] }).data[0].length,
  clearsNotices: () => execFileSync('makoctl', ['dismiss', '--all']),
  // Mako has them down the display's top right, 300 wide; a press there is what lets the app come forward.
  pressNotice: () => pressAt(1600 - 160, 40),
  launching: () => ({ XDG_ACTIVATION_TOKEN: keyboard('token').toString().trim() }),
  other: { program: 'foot', asked: ['--app-id', 'another-app', 'sleep', 'infinity'], named: 'another-app' },
}
