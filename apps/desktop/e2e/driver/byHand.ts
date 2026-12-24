import { execFileSync, spawn, spawnSync } from 'node:child_process'
import { join } from 'node:path'

import type { App } from './app'
import { expect, type Loc } from './driver'
import { xWindow } from './frame'

/*
 * What a person does with a Linux desktop itself, by its own pointer and keyboard and past the app's driver: a press on a
 * part of the native app's window, words typed into whatever is in front, and the desktop's other windows. Only on a desktop of
 * the run's own (scripts/onADesktop.sh).
 */

const does = (...args: ReadonlyArray<string>) => execFileSync('xdotool', [...args], { encoding: 'utf8' })

/** The windows that show, by their class. */
export const windowsOf = (named: string): ReadonlyArray<string> => {
  const found = spawnSync('xdotool', ['search', '--onlyvisible', '--class', named], { encoding: 'utf8' })
  if (found.error !== undefined) throw found.error
  return found.stdout.split('\n').filter((line) => line !== '')
}

/** Presses a part of the app's window where it is drawn, once the pointer is there, as a hand does. */
export const press = async (app: App, part: Loc): Promise<void> => {
  await expect(part).toBeVisible()
  await part.scrollIntoViewIfNeeded()
  const box = await part.boundingBox()
  if (box === null) throw new Error('Nothing to press')
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2].map((one) => String(Math.round(one)))
  does('mousemove', '--sync', '--window', xWindow(app), x!, y!, 'sleep', '0.1', 'click', '1')
}

/** Presses keys, by xdotool's names, in whatever window is in front. */
export const keys = (...chords: ReadonlyArray<string>) => does('key', '--delay', '40', ...chords)

/** Types into whatever window is in front. */
export const types = (words: string) => does('type', '--delay', '8', words)

/** The system's file picker, once it is there and in front; none is up when it is asked for. */
export const picker = async (): Promise<string> => {
  await expect.poll(() => windowsOf('xdg-desktop-portal-gtk').length).toBe(1)
  const [window] = windowsOf('xdg-desktop-portal-gtk')
  does('windowactivate', '--sync', window!)
  return window!
}

/** Says a path in the picker that is up, and takes it. */
export const picks = async (path: string): Promise<void> => {
  await picker()
  keys('ctrl+l')
  keys('ctrl+a')
  types(path)
  // GTK looks in the folder as a path is typed, and completes it with what it finds, chosen: that goes first.
  does('sleep', '0.6', 'key', 'Delete', 'Return')
  await expect.poll(() => windowsOf('xdg-desktop-portal-gtk').length).toBe(0)
}

/** Whether the app's window is the one in front. */
export const inFrontNow = (app: App): boolean =>
  spawnSync('xdotool', ['getactivewindow'], { encoding: 'utf8' }).stdout.trim() === xWindow(app)

/** Another app's window, which the person goes to: X's own event viewer, as any would do. */
export const anotherApp = async () => {
  const app = spawn('xev', ['-name', 'another app'], { stdio: 'ignore' })
  await expect.poll(() => spawnSync('xdotool', ['search', '--onlyvisible', '--name', '^another app$']).status).toBe(0)
  const [window] = does('search', '--onlyvisible', '--name', '^another app$').split('\n')
  return { comesForward: () => does('windowactivate', '--sync', window!), quits: () => app.kill() }
}

/** How many notifications the desktop's server shows. */
export const noticed = (): number => Number(execFileSync('dunstctl', ['count', 'displayed'], { encoding: 'utf8' }))

/** Takes away what an earlier app left there. */
export const clearsNotices = () => execFileSync('dunstctl', ['close-all'])

/** Presses the newest. */
export const pressNotice = () => execFileSync('dunstctl', ['action', '0'])

/** The words on the desktop's clipboard, as another program finds them. */
export const copied = (): string => spawnSync('timeout', ['2', 'xclip', '-o', '-selection', 'clipboard'], { encoding: 'utf8' }).stdout

/** Another program copies: xclip, which stays behind to give it. */
export const copies = (kind: string, what: string | Buffer) => {
  const asked = ['-i', '-selection', 'clipboard', ...(kind === 'text/plain' ? [] : ['-t', kind])]
  execFileSync('xclip', asked, { input: what, stdio: ['pipe', 'ignore', 'ignore'] })
}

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
