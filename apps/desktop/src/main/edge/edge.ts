import { execFile } from 'node:child_process'

import { words } from '@althar/words'

import { readPreferences, writePreference } from '../preferences/preferences'

/*
 * Where Althar shows while you work in another app (Linear DEV-10): round
 * the notch, as an island, on a Mac whose screen has one; otherwise as its
 * mark in the menu bar. Where there is a notch, the person may choose either,
 * kept in desktop.json; the island is where Althar starts. This file holds
 * the choice and finds the notch; edgeWindows.ts draws them.
 */

export const EDGE_PLACES = ['island', 'menu'] as const
export type EdgePlace = (typeof EDGE_PLACES)[number]
export const DEFAULT_EDGE: EdgePlace = 'island'

export const isEdgePlace = (value: unknown): value is EdgePlace =>
  typeof value === 'string' && (EDGE_PLACES as ReadonlyArray<string>).includes(value)

export const readEdge = async (profile: string): Promise<EdgePlace> => {
  const { edge } = await readPreferences(profile)
  return isEdgePlace(edge) ? edge : DEFAULT_EDGE
}

export const writeEdge = (profile: string, place: EdgePlace) => writePreference(profile, 'edge', place)

/** A screen's notch, in Electron's points: its top left, from the primary screen's, and its size. */
export interface Notch {
  readonly x: number
  readonly y: number
  readonly width: number
  readonly height: number
}

/** A rectangle on the screens, in Electron's points. */
export interface Box {
  readonly x: number
  readonly y: number
  readonly width: number
  readonly height: number
}

/** Whether the pointer is on what the island draws: where it draws in its page, from where its window is now. */
export const pointerOn = (drawn: Box, window: Box, pointer: { readonly x: number; readonly y: number }) => {
  const left = window.x + drawn.x
  const top = window.y + drawn.y
  return pointer.x >= left && pointer.x < left + drawn.width && pointer.y >= top && pointer.y < top + drawn.height
}

/**
 * Where the menu bar's sheet goes: beside the mark, kept on its screen's
 * work area. On a Mac, just under the menu bar, since the system may say the
 * mark is a little off on a second screen; elsewhere above a taskbar at the
 * foot and under one at the top. Without the mark's place, at the top right.
 */
export const sheetBounds = (input: {
  readonly mark: Box | null
  readonly workArea: Box
  readonly size: { readonly width: number; readonly height: number }
  readonly gap: number
  readonly mac: boolean
}): Box => {
  const { mark, workArea, size, gap, mac } = input
  const height = Math.min(size.height, workArea.height - 2 * gap)
  const known = mark !== null && mark.width > 0
  const x = known ? mark.x + mark.width / 2 - size.width / 2 : workArea.x + workArea.width - size.width
  const atFoot = known && !mac && mark.y + mark.height / 2 > workArea.y + workArea.height / 2
  return {
    x: Math.round(Math.min(Math.max(x, workArea.x + gap), workArea.x + workArea.width - size.width - gap)),
    y: Math.round(atFoot ? workArea.y + workArea.height - height - gap : workArea.y + gap),
    width: size.width,
    height,
  }
}

/** Where it shows: an island needs a notch to go round, so without one it is the menu bar, whatever was chosen. */
export const edgeIn = (chosen: EdgePlace, notch: Notch | null): EdgePlace => (notch === null ? 'menu' : chosen)

/*
 * Electron has no word for the notch, but each screen tells AppKit: the top
 * of its safe area is the notch's height, and the two areas either side of
 * it end where the notch begins and ends. osascript reads them through
 * JavaScript's bridge to AppKit, with nothing to build and no permission to
 * ask, in a few tenths of a second. Each screen comes back in AppKit's
 * terms: from the primary screen's bottom left, upwards.
 */
const SCREENS = `
ObjC.import('AppKit')
const all = $.NSScreen.screens
const out = []
for (let i = 0; i < all.count; i++) {
  const screen = all.objectAtIndex(i)
  const frame = screen.frame
  const left = screen.auxiliaryTopLeftArea
  const right = screen.auxiliaryTopRightArea
  out.push({
    frame: [frame.origin.x, frame.origin.y, frame.size.width, frame.size.height],
    top: screen.safeAreaInsets.top,
    left: [left.origin.x, left.size.width],
    right: [right.origin.x, right.size.width],
  })
}
JSON.stringify(out)
`

interface ScreenReading {
  readonly frame: readonly [number, number, number, number]
  readonly top: number
  readonly left: readonly [number, number]
  readonly right: readonly [number, number]
}

const isNumbers = (value: unknown, length: number): value is ReadonlyArray<number> =>
  Array.isArray(value) && value.length === length && value.every((n) => typeof n === 'number' && Number.isFinite(n))

const isReading = (value: unknown): value is ScreenReading => {
  if (typeof value !== 'object' || value === null) return false
  const { frame, top, left, right } = value as Record<string, unknown>
  return isNumbers(frame, 4) && typeof top === 'number' && isNumbers(left, 2) && isNumbers(right, 2)
}

/**
 * The first screen's notch from what osascript said, in Electron's points
 * (from the primary screen's top left, downwards), or null where no screen
 * has one or what it said can't be read.
 */
export const notchIn = (said: string, primaryHeight: number): Notch | null => {
  let screens: unknown
  try {
    screens = JSON.parse(said)
  } catch {
    return null
  }
  if (!Array.isArray(screens)) return null
  for (const screen of screens) {
    if (!isReading(screen) || screen.top <= 0 || screen.left[1] <= 0 || screen.right[1] <= 0) continue
    const [, frameY, , frameHeight] = screen.frame
    const x = screen.left[0] + screen.left[1]
    const width = screen.right[0] - x
    if (width <= 0) continue
    return { x, y: primaryHeight - (frameY + frameHeight), width, height: screen.top }
  }
  return null
}

/** Asks AppKit for the notch; null off a Mac, on a Mac without one, or if asking fails. */
export const findNotch = (primaryHeight: number): Promise<Notch | null> =>
  process.platform !== 'darwin'
    ? Promise.resolve(null)
    : new Promise((resolve) => {
        execFile('osascript', ['-l', 'JavaScript', '-e', SCREENS], { timeout: 5_000 }, (error, said) =>
          resolve(error === null ? notchIn(said, primaryHeight) : null),
        )
      })

/*
 * Whether the system shows a tray to put the mark in. A Mac has its menu bar
 * and Windows its tray beside the clock. On Linux Electron hands the mark to
 * the session bus's StatusNotifierWatcher, as KDE's panel, Ubuntu's GNOME,
 * Cinnamon's, Xfce's and most others keep one; stock GNOME keeps none, and the
 * mark goes nowhere, which Electron doesn't say. So the bus is asked, as
 * Chromium asks it before it hands the mark over: whether the watcher is
 * there, and only then, so none is started for the asking, whether a tray
 * shows what it holds.
 */
const WATCHER = 'org.kde.StatusNotifierWatcher'
const WATCHED = ['call', '--session', '--dest', 'org.freedesktop.DBus', '--object-path', '/org/freedesktop/DBus']
const HOSTED = ['call', '--session', '--dest', WATCHER, '--object-path', '/StatusNotifierWatcher']
const HAS_WATCHER = [...WATCHED, '--method', 'org.freedesktop.DBus.NameHasOwner', WATCHER]
const HAS_TRAY = [...HOSTED, '--method', 'org.freedesktop.DBus.Properties.Get', WATCHER, 'IsStatusNotifierHostRegistered']

/** Whether gdbus printed a yes: `(true,)` from a method, `(<true>,)` from a property. */
export const saidYes = (said: string): boolean => /^\(<?true>?,\)$/.test(said.trim())

/** Runs gdbus with `args`, for what it prints; fails where it can't be run, fails, or takes more than two seconds. */
const gdbus = (args: ReadonlyArray<string>): Promise<string> =>
  new Promise((resolve, reject) => {
    execFile('gdbus', [...args], { timeout: 2_000, killSignal: 'SIGKILL' }, (error, said) =>
      error === null ? resolve(said) : reject(error),
    )
  })

/** Whether the system shows a tray, asked afresh: always on a Mac and on Windows, elsewhere as the session bus says; no where it can't be asked. */
export const findTray = async (
  platform: NodeJS.Platform,
  ask: (args: ReadonlyArray<string>) => Promise<string> = gdbus,
): Promise<boolean> => {
  if (platform === 'darwin' || platform === 'win32') return true
  try {
    return saidYes(await ask(HAS_WATCHER)) && saidYes(await ask(HAS_TRAY))
  } catch {
    return false
  }
}

/** The mark's picture in resources/tray: a template on a Mac, light for a dark panel and dark for a light one elsewhere. */
export const markFile = (platform: NodeJS.Platform, dark: boolean, yours: boolean): string => {
  const ink = dark ? 'Light' : 'Dark'
  return `mark${yours ? 'Yours' : ''}${platform === 'darwin' ? 'Template' : ink}.png`
}

/** What the tray's menu holds off a Mac, where the mark itself may not take a click: open, what waits, quit. */
export type TrayItem = { readonly label: string; readonly action: 'open' | 'quit' } | { readonly separator: true }

export const trayItems = (waiting: number): readonly TrayItem[] => {
  const open = { label: words.main.app.edge.open, action: 'open' } as const
  const quit = { label: words.main.app.edge.quit, action: 'quit' } as const
  if (waiting === 0) return [open, { separator: true }, quit]
  const label = words.main.app.edge.waiting(waiting)
  return [open, { label, action: 'open' }, { separator: true }, quit]
}
