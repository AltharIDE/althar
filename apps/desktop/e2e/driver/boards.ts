import sharp from 'sharp'

import { canvasView } from '../canvasViews'
import type { App, Box, Loc } from './app'
import { ELECTRON, locatorOf } from './electron'
import { NATIVE } from './native'
import type { Mark } from './nativeTree'

/*
 * The person's pointer and keys on a canvas of boards, one movement at a time: which button is down, Space held, and
 * where, in the pixels of the canvas's own page. `App.canvas` has the rest: a script in its page, its address, a
 * picture. Electron sends them to the canvas's view; the native app's window hears them as it does the person's.
 */

export interface At {
  readonly x: number
  readonly y: number
}

export type Button = 'left' | 'middle'
export type HeldKey = 'Space' | 'Escape'

/** A pointer and the keys with it. Each has been drawn before it is answered, as between a person's own movements. */
export interface Hand {
  /** Moves there, with `held` down on the way. */
  move(at: At, held?: Button): Promise<void>
  down(at: At, button: Button): Promise<void>
  up(at: At, button: Button): Promise<void>
  /** Presses a key and holds it. */
  hold(key: HeldKey): Promise<void>
  letGo(key: HeldKey): Promise<void>
}

export interface Boards extends Hand {
  /** Moved there and pressed with the left button. */
  press(at: At): Promise<void>
  /** Space pressed and let go, typed where what has the keys takes it. */
  space(): Promise<void>
  /** Whether the canvas is drawn over `part`, which the window shows. */
  covers(part: Loc): Promise<boolean>
  /**
   * The hand that finds a page of another site inside a board, as the person's does: Electron's is a browser's tools', as
   * what is sent to its view goes no further than the view's own pages. The native window has the one.
   */
  readonly reaching: Hand
}

export const boardsOf = (app: App): Boards => {
  if (app.kind === 'native') return nativeBoards(app)
  return electronBoards(app)
}

const nativeBoards = (app: App): Boards => {
  const asks = NATIVE.get(app)
  if (asks === undefined) throw new Error('Not a native app of the driver')
  const drawn = () => app.canvas.run<boolean>('new Promise((done) => requestAnimationFrame(() => done(true)))')
  /** Where a point of the canvas's page is in the window. */
  const placed = async (at: At) => {
    const { bounds } = (await asks('web where')) as { bounds: Box | null }
    if (bounds === null) throw new Error('The canvas isn’t laid out in the window')
    return `${String(bounds.x + at.x)} ${String(bounds.y + at.y)}`
  }
  const does = async (command: string) => {
    await asks(command)
    await drawn()
  }
  const hand: Hand = {
    move: async (at, held) => does(`hand move ${await placed(at)}${held === undefined ? '' : ` ${held}`}`),
    down: async (at, button) => does(`hand down ${await placed(at)} ${button}`),
    up: async (at, button) => does(`hand up ${await placed(at)} ${button}`),
    hold: (key) => does(`hand hold ${key.toLowerCase()}`),
    letGo: (key) => does(`hand let-go ${key.toLowerCase()}`),
  }
  return {
    ...hand,
    press: async (at) => {
      await hand.move(at)
      await hand.down(at, 'left')
      await hand.up(at, 'left')
    },
    space: async () => {
      await hand.hold('Space')
      await hand.letGo('Space')
    },
    // Painted into the window with the rest of it, and what opens over it after it.
    covers: () => Promise.resolve(false),
    reaching: hand,
  }
}

const electronBoards = (app: App): Boards => {
  const found = ELECTRON.get(app)
  if (found === undefined) throw new Error('Not an Electron app of the driver')
  const { electronApp } = found
  /** Sends the canvas's view the person's mouse and keys, one after another. */
  const input = (...events: ReadonlyArray<object>) =>
    electronApp.evaluate(async ({ webContents }, list) => {
      const contents = webContents.getAllWebContents().find((one) => one.getURL().startsWith('althar-canvas://'))
      if (contents === undefined) throw new Error('No canvas view.')
      for (const event of list) {
        contents.sendInputEvent(event as Electron.MouseInputEvent)
        await contents.executeJavaScript('new Promise((done) => requestAnimationFrame(() => done(true)))')
      }
    }, events)
  const mouse = (type: string, at: At, more: object = {}) => {
    const [x, y] = [Math.round(at.x), Math.round(at.y)]
    return { type, x, y, globalX: x, globalY: y, ...more }
  }
  const pressed = (type: string, at: At, button: Button) => mouse(type, at, { button, clickCount: 1 })
  const tools = () => {
    const canvas = electronApp.windows().find((one) => one.url().startsWith('althar-canvas://'))
    if (canvas === undefined) throw new Error('No canvas page.')
    return canvas
  }
  const named = (key: HeldKey) => (key === 'Space' ? ' ' : key)
  return {
    move: (at, held) => input(mouse('mouseMove', at, held === undefined ? {} : { button: held, modifiers: [`${held}buttondown`] })),
    down: (at, button) => input(pressed('mouseDown', at, button)),
    up: (at, button) => input(pressed('mouseUp', at, button)),
    hold: (keyCode) => input({ type: 'keyDown', keyCode }),
    letGo: (keyCode) => input({ type: 'keyUp', keyCode }),
    press: (at) => app.canvas.press(at, app.window.getByRole('main')),
    space: () => input({ type: 'keyDown', keyCode: 'Space' }, { type: 'char', keyCode: ' ' }, { type: 'keyUp', keyCode: 'Space' }),
    // Its view is over all the window's page has, so nothing shows over it until it steps aside.
    covers: async (part) => (await part.isVisible()) && (await canvasView(electronApp)) !== null,
    reaching: {
      move: (at) => tools().mouse.move(at.x, at.y),
      down: async (at, button) => {
        await tools().mouse.move(at.x, at.y)
        await tools().mouse.down({ button })
      },
      up: async (at, button) => {
        await tools().mouse.move(at.x, at.y)
        await tools().mouse.up({ button })
      },
      hold: (key) => tools().keyboard.down(named(key)),
      letGo: (key) => tools().keyboard.up(named(key)),
    },
  }
}

export type Rgb = readonly [number, number, number]

/** The colour of a pixel of a picture, a PNG or a JPEG. */
export const colourAt = async (bytes: Buffer, x: number, y: number): Promise<Rgb> => {
  const { data, info } = await sharp(bytes).removeAlpha().raw().toBuffer({ resolveWithObject: true })
  const at = (y * info.width + x) * info.channels
  return [data[at]!, data[at + 1]!, data[at + 2]!]
}

/** Whether `part`, a card, shows a picture of Althar's, which has no role as the card says what it is of. */
export const hasPicture = async (app: App, part: Loc): Promise<boolean> => {
  const asks = NATIVE.get(app)
  if (asks === undefined) return locatorOf(part).locator('img').isVisible()
  const box = await part.boundingBox()
  if (box === null) return false
  const { marks } = (await asks('tree')) as { marks: ReadonlyArray<Mark> }
  return marks.some(
    ({ tag, attrs, bounds, visible }) =>
      tag === 'img' &&
      visible &&
      attrs.src?.startsWith('althar-picture://') === true &&
      bounds.x < box.x + box.width &&
      box.x < bounds.x + bounds.width &&
      bounds.y < box.y + box.height &&
      box.y < bounds.y + bounds.height,
  )
}
