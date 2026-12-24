import { execFileSync } from 'node:child_process'

import type { App } from './app'
import { ELECTRON } from './electron'
import { NATIVE, X_WINDOW } from './native'

/* The window as the system holds it: its size, the smallest it goes, and the pointer of the system's own over it. */

/** The native app's window on the X display. */
export const xWindow = (app: App) => {
  const window = X_WINDOW.get(app)
  if (window === undefined) throw new Error('Not a native app of the driver')
  return window()
}

export interface Frame {
  readonly size: readonly [number, number]
  readonly smallest: readonly [number, number]
}

/** The window's size and the smallest the system lets a person make it: the native app's on X, by what it told the window manager. */
export const frameOf = async (app: App): Promise<Frame> => {
  const electron = ELECTRON.get(app)
  if (electron !== undefined) {
    const window = await electron.electronApp.browserWindow(electron.page)
    return window.evaluate((one) => {
      const [[width = 0, height = 0], [least = 0, low = 0]] = [one.getSize(), one.getMinimumSize()]
      return { size: [width, height] as const, smallest: [least, low] as const }
    })
  }
  const asks = NATIVE.get(app)
  if (asks === undefined) throw new Error('Not an app of the driver')
  const { width, height } = await asks('window')
  const hints = execFileSync('xprop', ['-id', xWindow(app), 'WM_NORMAL_HINTS'], { encoding: 'utf8' })
  const [, least, low] = /minimum size: (\d+) by (\d+)/.exec(hints) ?? []
  return { size: [Number(width), Number(height)], smallest: [Number(least), Number(low)] }
}

/** Double-clicks the native app's window at a place in it with the display's own pointer, as a person does. */
export const doubleClickByPointer = (app: App, x: number, y: number): void => {
  const at = ['mousemove', '--window', xWindow(app), String(Math.round(x)), String(Math.round(y))]
  execFileSync('xdotool', [...at, 'click', '--repeat', '2', '--delay', '60', '1'])
}

/** Presses a chord on the display's own keyboard, in xdotool's names, as the native app's window has it. */
export const pressByKeyboard = (app: App, chord: string): void => {
  execFileSync('xdotool', ['windowfocus', '--sync', xWindow(app), 'key', chord])
}

/**
 * Puts the person in the app's window, as they are when they type in it: a page in Chromium's driver always is, and a window
 * on a display with no window manager isn't until it is told. Only then is leaving a field heard.
 */
export const inFront = (app: App): void => {
  if (X_WINDOW.has(app) && process.platform === 'linux') execFileSync('xdotool', ['windowfocus', '--sync', xWindow(app)])
}

/**
 * Drags with the display's own pointer, through points of the native app's window or past its edges, and lets go at the last. At
 * a hand's pace, as xdotool has it: what is under the pointer hears it come.
 */
export const dragByPointer = (app: App, points: ReadonlyArray<readonly [x: number, y: number]>): void => {
  const window = xWindow(app)
  // `--` before what may be less than nothing, past the window's left or top.
  const goes = (x: number, y: number) => [
    'mousemove',
    '--window',
    window,
    '--',
    String(Math.round(x)),
    String(Math.round(y)),
    'sleep',
    '0.04',
  ]
  const [first, ...rest] = points
  if (first === undefined) return
  const does = [...goes(...first), 'mousedown', '1', 'sleep', '0.1']
  let [fromX, fromY] = first
  for (const [toX, toY] of rest) {
    for (let step = 1; step <= 8; step++) does.push(...goes(fromX + ((toX - fromX) * step) / 8, fromY + ((toY - fromY) * step) / 8))
    ;[fromX, fromY] = [toX, toY]
  }
  execFileSync('xdotool', [...does, 'mouseup', '1'])
}
