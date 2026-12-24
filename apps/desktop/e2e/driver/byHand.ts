import { execFileSync, spawn, spawnSync } from 'node:child_process'
import { join } from 'node:path'

import type { App } from './app'
import { expect, type Loc } from './driver'
import type { Hand } from './hand'
import { waylandHand } from './waylandHand'
import { xHand } from './xHand'

/*
 * What a person does with a Linux desktop itself, by its own pointer and keyboard and past the app's driver: a press on a
 * part of the native app's window, words typed into whatever is in front, and the desktop's other windows. Only on a desktop of
 * the run's own (scripts/onADesktop.sh), on X or on Wayland.
 */

/** Whether the desktop is a Wayland one, with no X beside it. */
export const onWayland = process.env.WAYLAND_DISPLAY !== undefined && process.env.DISPLAY === undefined
const hand: Hand = onWayland ? waylandHand : xHand

/** The windows that show, by what they say they are. */
export const windowsOf = (named: string) => hand.windowsOf(named)

/** Presses a part of the app's window where it is drawn, once the pointer is there, as a hand does. */
export const press = async (app: App, part: Loc): Promise<void> => {
  await expect(part).toBeVisible()
  await part.scrollIntoViewIfNeeded()
  const box = await part.boundingBox()
  if (box === null) throw new Error('Nothing to press')
  hand.press(app, Math.round(box.x + box.width / 2), Math.round(box.y + box.height / 2))
}

/** Presses keys (`ctrl+shift+Escape`), one chord after another, in whatever window is in front. */
export const keys = (...chords: ReadonlyArray<string>) => hand.keys(chords)

/** Types into whatever window is in front. */
export const types = (words: string) => hand.types(words)

const PICKER = 'xdg-desktop-portal-gtk'

/** The system's file picker, once it is there, brought to the front; none is up when it is asked for. */
export const picker = async (): Promise<void> => {
  await expect.poll(() => windowsOf(PICKER).length).toBe(1)
  hand.forward(windowsOf(PICKER)[0]!)
}

/** Says a path in the picker that is up, and takes it. */
export const picks = async (path: string): Promise<void> => {
  await picker()
  keys('ctrl+l', 'ctrl+a')
  types(path)
  // GTK looks in the folder as a path is typed, and completes it with what it finds, chosen: that goes first.
  spawnSync('sleep', ['0.6'])
  keys('Delete', 'Return')
  await expect.poll(() => windowsOf(PICKER).length).toBe(0)
}

/** Whether the app's window is the one in front. */
export const inFrontNow = (app: App): boolean => hand.inFront(app)

/** Another app's window, which the person goes to. */
export const anotherApp = async () => {
  const before = new Set(windowsOf(hand.other.named))
  const app = spawn(hand.other.program, [...hand.other.asked], { stdio: 'ignore' })
  const own = () => windowsOf(hand.other.named).find((one) => !before.has(one))
  await expect.poll(own).toBeTruthy()
  const window = own()!
  return { comesForward: () => hand.forward(window), quits: () => app.kill() }
}

/** How many notifications the desktop shows. */
export const noticed = (): number => hand.noticed()

/** Takes away what an earlier app left there. */
export const clearsNotices = () => hand.clearsNotices()

/** Presses the newest. */
export const pressNotice = () => hand.pressNotice()

/** What a launcher gives what it starts, by which that may come to the front. */
export const launching = () => hand.launching()

/** The words on the desktop's clipboard, as another program finds them. */
export const copied = (): string => hand.copied()

/** Another program copies, and stays behind to give it. */
export const copies = (kind: string, what: string | Buffer) => hand.copies(kind, what)

/** What is asked of the tray, over the session's bus as the panel asks it. */
const WATCHER = ['--dest', 'org.kde.StatusNotifierWatcher', '--object-path', '/StatusNotifierWatcher']
const bus = (...args: ReadonlyArray<string>) => execFileSync('gdbus', ['call', '--session', ...args], { encoding: 'utf8' })

/** Althar's mark, by where it is on the bus, once the panel's tray has it. */
export const mark = async (): Promise<string> => {
  const asks = [...WATCHER, '--method', 'org.freedesktop.DBus.Properties.Get', 'org.kde.StatusNotifierWatcher']
  let found: string | undefined
  await expect
    .poll(() => (found = /'([^'@/]+)(?:@?\/StatusNotifierItem)?'/.exec(bus(...asks, 'RegisteredStatusNotifierItems'))?.[1]))
    .toBeTruthy()
  return found!
}

/** Clicks the mark, as the panel does. */
export const clickMark = (mark: string) =>
  bus('--dest', mark, '--object-path', '/StatusNotifierItem', '--method', 'org.kde.StatusNotifierItem.Activate', '0', '0')

/** Plays the recording at `path` in the room, where the microphone hears it, until it is stopped. */
export const plays = (path: string) => {
  const playing = spawn('paplay', ['--device=room', path], { stdio: 'ignore' })
  return () => playing.kill()
}

/** A screen reader starts, as it tells the desktop: apps give what they have only from then on. */
export const startsScreenReader = () => {
  const status = ['--dest', 'org.a11y.Bus', '--object-path', '/org/a11y/bus', '--method', 'org.freedesktop.DBus.Properties.Set']
  bus(...status, 'org.a11y.Status', 'IsEnabled', '<true>')
}

/** The system's own Python, which has what AT-SPI's clients are written on. */
const PYTHON = process.env.ALTHAR_E2E_PYTHON ?? '/usr/bin/python3'
const reads = (...asked: ReadonlyArray<string>) =>
  spawnSync(PYTHON, [join(import.meta.dirname, '..', 'fixtures', 'screenReader.py'), ...asked], { encoding: 'utf8' })

/** The parts of Althar's window as the screen reader has them, a role and a name each; none until Althar gives them. */
export const read = (): ReadonlyArray<string> => reads().stdout.split('\n')

/** Presses a part by its role and its name, through the screen reader; whether there was one to press. */
export const pressByReader = (role: string, name: string): boolean => reads(role, name).status === 0

const MOCK = 'org.freedesktop.DBus.Mock'

/** The computer goes to sleep, as logind says it. */
export const sleeps = () => {
  const at = ['--dest', 'org.freedesktop.login1', '--object-path', '/org/freedesktop/login1', '--method', `${MOCK}.EmitSignal`]
  const said = ['org.freedesktop.login1.Manager', 'PrepareForSleep', 'b', '[<true>]']
  execFileSync('gdbus', ['call', '--system', ...at, ...said])
}

const SESSION = ['--dest', 'org.gnome.SessionManager', '--object-path', '/org/gnome/SessionManager', '--method']

/** Has the desktop's session take what holds this computer awake; gives how many hold it now. */
export const heldAwake = () => {
  const manager = 'org.gnome.SessionManager'
  bus(...SESSION, `${MOCK}.AddMethod`, manager, 'Inhibit', 'susu', 'u', 'ret = 7')
  bus(...SESSION, `${MOCK}.AddMethod`, manager, 'Uninhibit', 'u', '', '')
  bus(...SESSION, `${MOCK}.ClearCalls`)
  return (): number => {
    const calls = bus(...SESSION, `${MOCK}.GetCalls`)
    return (calls.match(/'Inhibit'/g) ?? []).length - (calls.match(/'Uninhibit'/g) ?? []).length
  }
}
