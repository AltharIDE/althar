import { execFileSync } from 'node:child_process'
import { join } from 'node:path'

import { expect } from '@playwright/test'

/*
 * The native app's window on Wayland, as a headless sway holds it (scripts/onWayland.sh), in place of what xdotool and ImageMagick do
 * on X: found by its process, shot by grim, its keys and its pointer the seat's (seat.py). A Wayland client can ask none of
 * this of its compositor for itself, so only sway has it said.
 */

/** Whether the specs run on Wayland alone, with no X display beside it. */
export const onWayland = () =>
  process.platform === 'linux' && (process.env.WAYLAND_DISPLAY ?? '') !== '' && (process.env.DISPLAY ?? '') === ''

interface Rect {
  readonly x: number
  readonly y: number
  readonly width: number
  readonly height: number
}
interface Node {
  readonly id: number
  readonly name: string | null
  readonly pid?: number
  readonly app_id?: string | null
  readonly focused: boolean
  readonly rect: Rect
  readonly nodes?: ReadonlyArray<Node>
  readonly floating_nodes?: ReadonlyArray<Node>
}

const run = (...words: ReadonlyArray<string>) => execFileSync('swaymsg', words, { encoding: 'utf8', maxBuffer: 1 << 26 })

const under = (node: Node): ReadonlyArray<Node> => [node, ...[...(node.nodes ?? []), ...(node.floating_nodes ?? [])].flatMap(under)]

/** Every window of a process that sway has, the one with the keys first. */
export const swayWindows = (pid: number): ReadonlyArray<Node> =>
  under(JSON.parse(run('-r', '-t', 'get_tree')) as Node)
    .filter((node) => node.pid === pid)
    .toSorted((one, other) => Number(other.focused) - Number(one.focused))

export const swayWindow = (pid: number): Node => {
  const [window] = swayWindows(pid)
  if (window === undefined) throw new Error('Sway has no window of the native app’s')
  return window
}

const tell = (...words: ReadonlyArray<string | number>) => void run('--', words.join(' '))

export const swayFocus = (pid: number) => tell(`[con_id=${swayWindow(pid).id}]`, 'focus')

export const swayMove = (pid: number, x: number, y: number) => tell(`[con_id=${swayWindow(pid).id}]`, 'move', 'absolute', 'position', x, y)

/** Waits for the window and puts the person in it, with a key of the keyboard's own, Shift alone, which does nothing there. */
export const swayTouched = async (pid: number) => {
  await expect.poll(() => swayWindows(pid).length).toBeGreaterThan(0)
  swayFocus(pid)
  seat('key', 'shift')
}

/** The window's picture as sway has it on its output, a PNG. */
export const swayShot = (pid: number, path: string) => {
  const { x, y, width, height } = swayWindow(pid).rect
  execFileSync('grim', ['-g', `${x},${y} ${width}x${height}`, path])
}

/** The keyboard and the pointer that are plugged in (seat.py), told in its words. */
export const seat = (...words: ReadonlyArray<string | number>): string =>
  execFileSync('python3', [join(import.meta.dirname, 'seat.py'), ...words.map(String)], { encoding: 'utf8' }).trim()

/** How the seat is told to put its pointer at a place of the outputs, which may be under no window. */
export const swayAt = (x: number, y: number): ReadonlyArray<string | number> => {
  const outputs = JSON.parse(run('-r', '-t', 'get_outputs')) as ReadonlyArray<{ readonly rect: Rect }>
  const [width, height] = [
    Math.max(...outputs.map(({ rect }) => rect.x + rect.width)),
    Math.max(...outputs.map(({ rect }) => rect.y + rect.height)),
  ]
  return ['to', Math.round(x), Math.round(y), width, height]
}

/** The scale of the screen most of the window is on. */
export const swayScale = (pid: number): number => {
  const { rect } = swayWindow(pid)
  const [x, y] = [rect.x + rect.width / 2, rect.y + rect.height / 2]
  const outputs = JSON.parse(run('-r', '-t', 'get_outputs')) as ReadonlyArray<{ readonly rect: Rect; readonly scale: number }>
  const on = outputs.find(({ rect: one }) => x >= one.x && x < one.x + one.width && y >= one.y && y < one.y + one.height)
  if (on === undefined) throw new Error('The window is on no screen')
  return on.scale
}
