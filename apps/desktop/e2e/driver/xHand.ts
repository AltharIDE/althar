import { execFileSync, spawnSync } from 'node:child_process'

import { xWindow } from './frame'
import type { Hand } from './hand'

/* The hand on X, by xdotool, its clipboard by xclip and its notifications by dunst. */

const does = (...args: ReadonlyArray<string>) => execFileSync('xdotool', [...args], { encoding: 'utf8' })

/** X's own event viewer, which says what it is by its window's name alone. */
const OTHER = 'another app'

export const xHand: Hand = {
  windowsOf: (named) => {
    const found = spawnSync('xdotool', ['search', '--onlyvisible', named === OTHER ? '--name' : '--class', named], { encoding: 'utf8' })
    if (found.error !== undefined) throw found.error
    return found.stdout.split('\n').filter((line) => line !== '')
  },
  press: (app, x, y) => {
    does('mousemove', '--sync', '--window', xWindow(app), String(x), String(y), 'sleep', '0.1', 'click', '1')
  },
  keys: (chords) => does('key', '--delay', '40', ...chords),
  types: (words) => does('type', '--delay', '8', words),
  forward: (window) => does('windowactivate', '--sync', window),
  inFront: (app) => spawnSync('xdotool', ['getactivewindow'], { encoding: 'utf8' }).stdout.trim() === xWindow(app),
  copied: () => spawnSync('timeout', ['2', 'xclip', '-o', '-selection', 'clipboard'], { encoding: 'utf8' }).stdout,
  copies: (kind, what) => {
    const asked = ['-i', '-selection', 'clipboard', ...(kind === 'text/plain' ? [] : ['-t', kind])]
    execFileSync('xclip', asked, { input: what, stdio: ['pipe', 'ignore', 'ignore'] })
  },
  noticed: () => Number(execFileSync('dunstctl', ['count', 'displayed'], { encoding: 'utf8' })),
  clearsNotices: () => execFileSync('dunstctl', ['close-all']),
  pressNotice: () => execFileSync('dunstctl', ['action', '0']),
  launching: () => ({}),
  other: { program: 'xev', asked: ['-name', OTHER], named: OTHER },
}
