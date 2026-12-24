/*
 * Each app opened for launch.ts: timed from its program's start until its first screen shows and until a press on it does
 * something, and left on the place the next opens on. The same parts by the same roles and names in both, read from
 * Electron's page through Playwright and from the native app's tree through its driver, and pressed where they are, with
 * neither driver waiting for them to be pressable first.
 */

import { launch } from '../../../desktop/e2e/support'
import { NATIVE_RUNTIME, nativeDriver } from './native'
import { KESTREL } from './scenarios'
import type { Facts } from './seed'

/** In ms from the program's start: its window, its first screen, and a press that did something. */
export interface Moments {
  readonly window: number
  readonly screen: number
  readonly pressed: number
}

export interface Opened {
  /** Opened on Home: its project pressed, until that shows. */
  readonly home: () => Promise<Moments>
  /** Opened on a project: its settings pressed, until those show. */
  readonly project: () => Promise<Moments>
  /** Leaves it on a place: Home, or its project with Home closed. */
  readonly leave: (place: 'Home' | 'A project') => Promise<void>
  readonly close: () => Promise<void>
}

/** A part on show, by its role and its name. */
interface Part {
  readonly role: 'button' | 'radio' | 'radiogroup' | 'navigation' | 'textbox'
  readonly name: RegExp
  /** In the window's bar. */
  readonly bar?: boolean
}
interface Point {
  readonly x: number
  readonly y: number
}
/** What launch.ts asks of an app's window: where a part is now, if it shows, and a press there. */
interface Hand {
  readonly find: (part: Part) => Promise<Point | undefined>
  readonly press: (at: Point) => Promise<void>
}

const TAB: Part = { role: 'button', name: new RegExp(`^${KESTREL}`), bar: true }
const HOME_TAB: Part = { role: 'button', name: /^Home/, bar: true }
const CLOSE_HOME: Part = { role: 'button', name: /^Close Home$/, bar: true }
const HOME: Part = { role: 'textbox', name: /^Ask anything$/ }
const VIEWS: Part = { role: 'radiogroup', name: /^View$/ }
const TO_SETTINGS: Part = { role: 'radio', name: /^Settings$/ }
const SETTINGS: Part = { role: 'navigation', name: /^Project settings$/ }

/** How tall the window's bar is, in px. */
const BAR = 44
const LONGEST = 60_000

const until = async <T>(what: string, look: () => Promise<T | undefined>): Promise<T> => {
  for (const by = performance.now() + LONGEST; performance.now() < by;) {
    const found = await look()
    if (found !== undefined) return found
    await new Promise((resolve) => setTimeout(resolve, 8))
  }
  throw new Error(`${what} didn’t show in ${LONGEST / 1000} s`)
}

/** Presses `part` until `shows` does, wherever it is by then: what is over it takes a press, and it takes the next. */
const pressing = (hand: Hand, part: Part, shows: Part) =>
  until(`What ${part.name} opens`, async () => {
    const at = await hand.find(part)
    if (at !== undefined) await hand.press(at)
    return hand.find(shows)
  })

const opened = (hand: Hand, started: number, shown: number, ready: (part: Part) => Promise<number>, close: () => Promise<void>): Opened => {
  const since = () => performance.now() - started
  const timed = async (first: Part, part: Part, shows: Part): Promise<Moments> => {
    const screen = await ready(first)
    await pressing(hand, part, shows)
    return { window: shown, screen, pressed: since() }
  }
  return {
    home: () => timed(HOME, TAB, VIEWS),
    project: () => timed(VIEWS, TO_SETTINGS, SETTINGS),
    leave: async (place) => {
      await pressing(hand, place === 'Home' ? HOME_TAB : TAB, place === 'Home' ? HOME : VIEWS)
      if (place === 'A project') {
        const at = await hand.find(CLOSE_HOME)
        if (at !== undefined) await hand.press(at)
      }
      // Its tabs are kept.
      await new Promise((resolve) => setTimeout(resolve, 1500))
    },
    close,
  }
}

export const openElectron = async (facts: Facts): Promise<Opened> => {
  const started = performance.now()
  const { electronApp, page } = await launch(facts.home)
  const shown = performance.now() - started
  const hand: Hand = {
    find: async ({ role, name, bar }) => {
      for (const one of await page.getByRole(role, { name }).filter({ visible: true }).all()) {
        const box = await one.boundingBox({ timeout: 1000 }).catch(() => null)
        if (box !== null && (bar !== true || box.y < BAR)) return { x: box.x + box.width / 2, y: box.y + box.height / 2 }
      }
      return undefined
    },
    press: ({ x, y }) => page.mouse.click(x, y),
  }
  const ready = async (part: Part) => {
    await until('The first screen', () => hand.find(part))
    return performance.now() - started
  }
  return opened(hand, started, shown, ready, () => electronApp.close().then(() => undefined))
}

export const openNative = async (
  facts: Facts,
  size: { readonly width: number; readonly height: number },
  options: { readonly command: ReadonlyArray<string>; readonly log: string; readonly node?: string },
): Promise<Opened> => {
  const driver = nativeDriver(facts, size, { ...options, runtime: NATIVE_RUNTIME, atOnce: true })
  const started = performance.now()
  const { window = Number.NaN, ready: screen = Number.NaN } = await driver.launch()
  interface Tree {
    readonly elements: ReadonlyArray<{
      readonly role: string
      readonly label?: string | null
      readonly visible: boolean
      readonly bounds: { readonly x: number; readonly y: number; readonly width: number; readonly height: number }
    }>
  }
  const named = {
    button: /^button$/,
    radio: /^radiobutton$/,
    radiogroup: /^radiogroup$/,
    navigation: /^navigation$/,
    textbox: /textinput$/,
  }
  const hand: Hand = {
    find: async ({ role, name, bar }) => {
      const { elements } = (await driver.ask('tree')) as unknown as Tree
      const one = elements.find(
        (each) => each.visible && named[role].test(each.role) && name.test(each.label ?? '') && (bar !== true || each.bounds.y < BAR),
      )
      return one && { x: one.bounds.x + one.bounds.width / 2, y: one.bounds.y + one.bounds.height / 2 }
    },
    press: async ({ x, y }) => void (await driver.ask(`click ${x} ${y}`)),
  }
  const ready = async (part: Part) => {
    // The driver says when: the part is only looked for, that it is the first screen meant.
    await until('The first screen', () => hand.find(part))
    return screen
  }
  return opened(hand, started, window, ready, driver.close)
}
