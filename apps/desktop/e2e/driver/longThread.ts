import type { Locator } from '@playwright/test'

import type { App, Loc, Win } from './app'
import { ELECTRON } from './electron'
import { NATIVE } from './native'

/*
 * A long conversation scrolled back, as earlierTurns.spec.ts reads it: how much of it is read and drawn, where a turn
 * stands, and a sweep up through it. The web's from its page; the native app's from its hooks (hooks/back.rs).
 */

/** The turn first in view, and where its top was. */
interface Turn {
  readonly id: string
  readonly top: number
}

interface Swept {
  readonly frames: number
  /** The turns drawn once it got to the start. */
  readonly items: number
  readonly p95: number
  readonly worst: number
}

/** The conversation on show, as it scrolls back. */
export interface LongThread {
  /** How many turns are drawn. */
  drawn(): Promise<number>
  /** How much of it is read, which grows as an earlier page comes in. */
  read(): Promise<number>
  /** Scrolls it to near its start, the turns there drawn, an earlier page not asked for yet. */
  near(): Promise<void>
  /** Scrolls it `px` down, and says which turn is first in view then, before the scroll is handled. */
  scrollTo(px: number): Promise<Turn>
  topOf(id: string): Promise<number>
  end(): Promise<void>
  /** Selects all of it, a turn of it pressed last. */
  selectAll(): Promise<void>
  /** From its end up to its start, a little each frame, and how long the frames took, in ms. */
  sweep(): Promise<Swept>
}

const timed = (times: ReadonlyArray<number>, items: number): Swept => {
  const sorted = times.slice(1).sort((a, b) => a - b)
  return {
    frames: sorted.length,
    items,
    p95: Math.round(sorted[Math.floor(sorted.length * 0.95)]!),
    worst: Math.round(sorted.at(-1)!),
  }
}

interface Line {
  readonly text: string
  readonly bounds: { readonly y: number; readonly height: number }
}

const native = (window: Win, turn: RegExp, asks: (command: string) => Promise<Record<string, unknown>>): LongThread => {
  const standing = async () => (await asks('back')) as unknown as { rows: number; scrolled: number; top: number; height: number }
  // A turn's row says no id in the tree: each is known by its own words, which no other has.
  const turnsOf = (tree: Record<string, unknown>) =>
    ((tree.texts ?? []) as ReadonlyArray<Line>)
      .filter((line) => turn.test(line.text))
      .map(({ text, bounds }) => ({ id: text, top: bounds.y, bottom: bounds.y + bounds.height }))
  const turns = async () => turnsOf(await asks('tree'))
  return {
    drawn: async () => (await turns()).length,
    read: async () => (await standing()).rows,
    // Over a view from its start, where an earlier page is asked for, and near enough for the list to know where it is.
    near: async () => void (await asks(`back to ${(await standing()).height * 1.2}`)),
    scrollTo: async (px) => {
      const { top: edge } = await standing()
      const first = turnsOf(await asks(`back to ${px}`)).find((one) => one.bottom > edge)
      if (first === undefined) throw new Error('No turn is in view')
      return first
    },
    topOf: async (id) => {
      const found = (await turns()).find((one) => one.id === id)
      if (found === undefined) throw new Error(`The turn ${id} isn’t drawn`)
      return found.top
    },
    end: async () => void (await asks('conversation end')),
    selectAll: () => window.keyboard.press('ControlOrMeta+a'),
    sweep: async () => {
      // Four times as far a frame as the page's: a machine that draws without a graphics card takes 50 ms over each, and
      // both sweeps at 40 px would take the whole of a test's time.
      const { times } = await asks('back sweep 160')
      return timed(times as ReadonlyArray<number>, (await turns()).length)
    },
  }
}

const web = (thread: Locator): LongThread => {
  /** The thread's scroller, found afresh each time. */
  const scroller = () =>
    thread.evaluateHandle((element) => {
      let box = element.parentElement!
      while (!/(auto|scroll)/.test(getComputedStyle(box).overflowY)) box = box.parentElement!
      return box
    })
  return {
    drawn: () => thread.locator('[data-item]').count(),
    // It draws only what is near the view: an earlier page shows as the column growing above it.
    read: async () => (await scroller()).evaluate((box) => box.scrollHeight),
    near: async () =>
      (await scroller()).evaluate((box) => {
        box.scrollTop = box.clientHeight * 1.5
        return new Promise<void>((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve())))
      }),
    scrollTo: async (px) =>
      (await scroller()).evaluate((box, to) => {
        box.scrollTop = to
        const edge = box.getBoundingClientRect().top
        const item = [...box.querySelectorAll<HTMLElement>('[data-item]')].find((one) => one.getBoundingClientRect().bottom > edge)!
        return { id: item.dataset.item!, top: item.getBoundingClientRect().top }
      }, px),
    topOf: (id) => thread.locator(`[data-item="${id}"]`).evaluate((one) => one.getBoundingClientRect().top),
    end: async () =>
      (await scroller()).evaluate((box) => {
        box.scrollTop = box.scrollHeight
      }),
    selectAll: () => thread.page().evaluate(() => void document.execCommand('selectAll')),
    sweep: async () => {
      const { times, items } = await (
        await scroller()
      ).evaluate(
        (box, step) =>
          new Promise<{ times: number[]; items: number }>((resolve) => {
            box.scrollTop = box.scrollHeight
            const times: number[] = []
            let last = performance.now()
            const frame = (now: number) => {
              times.push(now - last)
              last = now
              if (box.scrollTop <= 0) return resolve({ times, items: box.querySelectorAll('[data-item]').length })
              box.scrollTop -= step
              requestAnimationFrame(frame)
            }
            requestAnimationFrame(frame)
          }),
        40,
      )
      return timed(times, items)
    },
  }
}

/** The conversation on show, with what is in it as the driver finds it; `turn` is what each of its turns starts with, on a line of its own. */
export const longThread = (app: App, turn: RegExp): { readonly thread: LongThread; readonly within: Loc } => {
  const asks = NATIVE.get(app)
  if (asks !== undefined) {
    const { window } = app
    return { thread: native(window, turn, asks), within: window.getByRole('region', { name: /^(Conversation|Thread)$/ }).first() }
  }
  const electron = ELECTRON.get(app)
  if (electron === undefined) throw new Error('Not an app of the driver')
  const section = electron.page.locator('section[data-arrivals]').filter({ visible: true }).first()
  return { thread: web(section), within: electron.locate(section) }
}
