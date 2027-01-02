/*
 * What feel.ts does to an app and sees of it, from inside: for a system where no program may press on the display or look
 * at it, as a Mac's runner, which has a graphics card where Linux's has none. The same acts as seen.c's, by the same
 * words: each app is given them as the system's events would come to it (the native app by its driver, `felt`; Electron by
 * its inspector's `Input`), and says when each frame was handed to the system: the native app's window by its own clock,
 * Electron's by Chromium's trace (`Swap`, its compositor's). So a frame counts whether or not it changed anything, and
 * neither says when the screen showed it.
 */

import type { CDPSession } from 'playwright'

import type { ElectronDriver } from './electron'
import type { NativeDriver } from './native'

/** What is seen of an act: seen.c's answer. */
export interface Seen {
  readonly first: number | null
  readonly whole: number | null
  /** The first change outside what was pressed, and the last of all, as seen.c says them. */
  readonly apart?: number | null
  readonly last?: number | null
  readonly over: boolean
  readonly frames: ReadonlyArray<number>
  readonly letters: ReadonlyArray<number>
  /** How late each notch of the native app's wheel left, in ms: by what held its window's thread. */
  readonly late?: ReadonlyArray<number>
  /** What each frame was of, for judder.ts. */
  readonly showed?: ReadonlyArray<Showed>
  /**
   * Who says when each was seen: the `display`, that it was; the graphics `card` or the `window`, that it was done with it, and the
   * display's next beat is when it was seen, which is what Chromium says of its own on a Mac.
   */
  readonly seenBy?: string
  /** When it began by the clock of the native app's log, in ms (`landed`). */
  readonly clock?: number
}

/** A frame that was seen, in ms from when the act began. */
export interface Showed {
  /** When it was seen: by the system's word where it gives one, else by the display's own beat. */
  readonly at: number
  /** The moment what moves was drawn at. */
  readonly timed: number
  /** How far what is scrolled had gone, in px. */
  readonly scrolled: number
  /** How long the native app's window worked on it, in ms. */
  readonly worked?: number
  /** How often the display shows one, in ms. */
  readonly every: number
}

/** No frame for so long is as it stays: shorter than seen.c's, which can tell a frame that changed little, as a clock's. */
const STAYS = 150
/** Nothing drawn for so long is rest, as in felt.rs; and how long what an act changes may take to begin to show. */
const QUIET = 350
const FIRST = 1500
/** A notch of the wheel, in px. */
const NOTCH = 100

const seen = (frames: ReadonlyArray<number>, letters: ReadonlyArray<number> = []): Seen => {
  const after = frames.findIndex((at, i) => (frames[i + 1] ?? Number.POSITIVE_INFINITY) - at > STAYS)
  return { first: frames[0] ?? null, whole: frames[after] ?? null, over: false, frames, letters }
}

const numbers = (words: ReadonlyArray<string>) => words.map(Number)

/** X's names of keys, as feel.ts writes them, in each app's own. The system's own key is ⌘ on a Mac. */
const mac = process.platform === 'darwin'
const NATIVE: Record<string, string> = {
  Return: 'enter',
  BackSpace: 'backspace',
  Escape: 'escape',
}
const PLAIN: Record<string, string> = { bracketleft: '[', bracketright: ']', colon: ':', slash: '/' }
const nativeKey = (name: string) =>
  name
    .replace(/^control\+grave$/, 'ctrl-`')
    .replace(/^ctrl\+/, mac ? 'cmd-' : 'ctrl-')
    .replace(/^\w+$/, (one) => NATIVE[one] ?? PLAIN[one] ?? one)
const ELECTRON: Record<string, string> = { Return: 'Enter', BackSpace: 'Backspace', space: ' ' }
const electronKey = (name: string) =>
  name
    .replace(/^control\+grave$/, 'Control+Backquote')
    .replace(/^ctrl\+/, mac ? 'Meta+' : 'Control+')
    .replace(/^\w+$/, (one) => ELECTRON[one] ?? PLAIN[one] ?? one)

/** The display's beat a frame is seen at where the system doesn't say: the one it was for, or the first after it was handed over late. */
export const beatAfter = (handed: number, at: number, every: number) => at + Math.max(0, Math.ceil((handed - at) / every)) * every

/** Acts in the native app, through its driver. */
export const insideNative = (driver: NativeDriver) => {
  const felt = async (what: string) => {
    const { frames, letters, late, showed, seen_by, clock } = (await driver.ask(`felt ${what}`)) as {
      frames: number[]
      letters: number[]
      late: number[]
      seen_by: string
      clock: number
      showed: {
        began: number
        handed: number
        waited: number
        planned: number | null
        done: number | null
        seen: number | null
        every: number | null
        timed: number
        scrolled: number
      }[]
    }
    return {
      ...seen(frames, letters),
      late,
      seenBy: seen_by,
      clock,
      showed: showed.flatMap(({ began, handed, waited, planned, done, seen: at, every, timed, scrolled }) => {
        // One never shown, of a display that says which were, was seen by no one.
        if (planned === null || every === null || (seen_by === 'display' && at === null)) return []
        return [{ at: at ?? beatAfter(done ?? handed, planned, every), timed, scrolled, worked: handed - began - waited, every }]
      }),
    }
  }
  return async (what: string): Promise<Seen> => {
    const [does = '', ...rest] = what.split(' ')
    if (does === 'key' || does === 'send') return felt(`${does === 'key' ? 'keys' : does} ${JSON.stringify(rest.map(nativeKey))}`)
    if (does === 'type') return felt(`type ${rest[0]} ${rest[1]}`)
    if (does === 'size') return felt(`size ${rest.slice(1).join(' ')}`)
    if (does === 'wheel') {
      const [notches = 0, every, x, y] = numbers(rest)
      return felt(`wheel ${Math.abs(notches)} ${every} ${x} ${y} ${Math.sign(notches) * NOTCH}`)
    }
    return felt(what)
  }
}

export interface Traced {
  readonly name: string
  readonly ph: string
  readonly pid?: number
  /** Which event's its stages are, one after another. */
  readonly id2?: { readonly local?: string; readonly global?: string }
  /** In µs. */
  readonly ts: number
  readonly args: {
    readonly event_latency?: { readonly event_type?: string }
    readonly scroll_deltas?: { readonly provided_to_compositor_delta_x?: number; readonly provided_to_compositor_delta_y?: number }
  }
}

/**
 * The frames of the page `felt` was marked in, as Chromium's trace has them: each `PipelineReporter` is of one, and begins at
 * the time all that moves in it is drawn at; the compositor has it as it stands when it is submitted, and it is seen when it
 * is presented. What is scrolled is where the last scroll the compositor took before then put it. What the page's own
 * thread draws may be of the frame before, which the trace doesn't say.
 */
export const showedIn = (heard: ReadonlyArray<Traced>, since: number, every: number): ReadonlyArray<Showed> => {
  const page = heard.findLast(({ name }) => name === 'felt')?.pid
  const ours = heard.filter(({ pid }) => pid === page).toSorted((one, other) => one.ts - other.ts)
  // Summed as the native app's are: an offset would be of whichever box took it.
  let to = 0
  const scrolls = ours.flatMap(({ name, ts, args }) => {
    const by = name === 'InputHandlerProxy::HandleGestureScrollUpdate_Result' && args.scroll_deltas?.provided_to_compositor_delta_y
    if (typeof by !== 'number' || ts < since) return []
    to += by + (args.scroll_deltas?.provided_to_compositor_delta_x ?? 0)
    return [{ ts, to }]
  })
  const begun = new Map<string, { timed: number; submitted?: number }>()
  const shown: Showed[] = []
  for (const { name, ph, id2, ts } of ours) {
    const id = id2?.local ?? id2?.global ?? ''
    if (name === 'PipelineReporter' && ph === 'b') begun.set(id, { timed: ts })
    const frame = begun.get(id)
    if (frame === undefined) continue
    if (name === 'SubmitCompositorFrameToPresentationCompositorFrame' && ph === 'b') frame.submitted = ts
    if (name === 'PipelineReporter' && ph === 'e') {
      begun.delete(id)
      if (frame.submitted === undefined || ts < since) continue
      const { submitted, timed } = frame
      const gone = scrolls.findLast((scroll) => scroll.ts <= submitted)?.to ?? 0
      shown.push({ at: (ts - since) / 1000, timed: (timed - since) / 1000, scrolled: Math.abs(gone), every })
    }
  }
  // The compositor's and the page's own part of one frame are each told of: what is seen is the later of the two.
  const seen: Showed[] = []
  for (const one of shown.toSorted((a, b) => a.at - b.at || a.timed - b.timed)) {
    const last = seen.at(-1)
    if (last === undefined || one.at - last.at > every / 4) seen.push(one)
    else seen[seen.length - 1] = { ...last, timed: Math.max(last.timed, one.timed), scrolled: Math.max(last.scrolled, one.scrolled) }
  }
  return seen
}

/**
 * How long each letter took, in ms, from its key to the swap of the frame it is in, as Chromium's trace follows it there: the
 * next swap may be of something already moving, as the finder's highlight, that hasn't the letter yet.
 */
export const lettersIn = (heard: ReadonlyArray<Traced>, since: number): ReadonlyArray<number> => {
  const same = (one: Traced, other: Traced) =>
    one.pid === other.pid && one.id2?.local === other.id2?.local && one.id2?.global === other.id2?.global
  return heard
    .filter(
      ({ name, ph, ts, args }) =>
        name === 'EventLatency' && ph === 'b' && ts >= since && /KEY_PRESSED|KEY_DOWN/.test(args.event_latency?.event_type ?? ''),
    )
    .toSorted((one, other) => one.ts - other.ts)
    .flatMap((key) => {
      // An event's number is another's once it has ended.
      const stages = heard.filter((one) => one.ts >= key.ts && same(one, key)).toSorted((one, other) => one.ts - other.ts)
      const ended = stages.findIndex(({ name, ph }) => name === 'EventLatency' && ph === 'e')
      const swap = stages.slice(0, ended + 1).find(({ name, ph }) => name === 'StartDrawToSwapStart' && ph === 'e')
      return swap === undefined ? [] : [(swap.ts - key.ts) / 1000]
    })
}

/** Acts in Electron's window, through its page's inspector. */
export const insideElectron = async (driver: ElectronDriver) => {
  const page = driver.page()
  const cdp: CDPSession = await page.context().newCDPSession(page)
  let heard: Traced[] = []
  const every = await driver.every()
  /** The compositor scrolls by the display's own pixels. */
  const dense = await page.evaluate(() => devicePixelRatio)
  cdp.on('Tracing.dataCollected', ({ value }) => heard.push(...(value as unknown as Traced[])))
  const mark = () => page.evaluate(() => performance.mark('felt')).then(() => undefined)
  /** Sent without a wait for its answer, which comes once the page has heard it: a hand waits for nothing. */
  const mouse = (type: 'mouseMoved' | 'mousePressed' | 'mouseReleased' | 'mouseWheel', x: number, y: number, more: object = {}) =>
    void cdp.send('Input.dispatchMouseEvent', { type, x, y, ...more }).catch(() => undefined)
  const LEFT = { button: 'left', buttons: 1, clickCount: 1 } as const
  const until = (at: number) => Bun.sleep(Math.max(0, at - performance.now()))
  const press = async (names: ReadonlyArray<string>) => {
    for (const name of names) await page.keyboard.press(electronKey(name))
  }

  /** Until no frame came for a while: the page asks for none of its own, so they are counted as they are traced after. */
  const does = async (what: string): Promise<{ readonly input: RegExp | undefined; readonly undo?: () => Promise<void> }> => {
    const [act = '', ...rest] = what.split(' ')
    if (act === 'key' || act === 'send') {
      await mark()
      await press(rest)
      return { input: rest.length === 1 ? /KEY_(PRESSED|DOWN)$/ : undefined }
    }
    if (act === 'type') {
      const every = Number(rest[0])
      await mark()
      const began = performance.now()
      for (const [n, letter] of [...(rest[1] ?? '')].entries()) {
        await until(began + n * every)
        void page.keyboard.press(letter)
      }
      await until(began + (rest[1]?.length ?? 0) * every)
      return { input: undefined }
    }
    const [a = 0, b = 0, c = 0, d = 0, e = 0] = numbers(rest)
    if (act === 'click') {
      mouse('mouseMoved', a, b)
      await Bun.sleep(400)
      await mark()
      mouse('mousePressed', a, b, LEFT)
      mouse('mouseReleased', a, b, { ...LEFT, buttons: 0 })
      return { input: /MOUSE_RELEASED/ }
    }
    if (act === 'wheel') {
      mouse('mouseMoved', c, d)
      await Bun.sleep(300)
      await mark()
      const began = performance.now()
      for (let n = 0; n < Math.abs(a); n++) {
        await until(began + n * b)
        mouse('mouseWheel', c, d, { deltaX: 0, deltaY: Math.sign(a) * NOTCH })
      }
      return { input: undefined }
    }
    if (act === 'flick') {
      mouse('mouseMoved', a, b)
      await Bun.sleep(300)
      const deltas = JSON.parse(what.slice(what.indexOf('['))) as ReadonlyArray<readonly [number, number, number]>
      await mark()
      const began = performance.now()
      for (const [, at, by] of deltas) {
        await until(began + at)
        const turned = at / 90
        const [x, y] = rest.includes('wandering') ? [a + 12 * Math.sin(turned), b + 12 * (Math.cos(turned) - 1)] : [a, b]
        if (rest.includes('wandering')) mouse('mouseMoved', x, y)
        mouse('mouseWheel', x, y, rest.includes('across') ? { deltaX: by, deltaY: 0 } : { deltaX: 0, deltaY: by })
      }
      return { input: undefined }
    }
    if (act === 'drag') {
      mouse('mouseMoved', a, b)
      mouse('mousePressed', a, b, LEFT)
      await Bun.sleep(300)
      await mark()
      const began = performance.now()
      for (let along = 0; along < 1;) {
        along = Math.min(1, (performance.now() - began) / e)
        mouse('mouseMoved', a + (c - a) * along, b + (d - b) * along, LEFT)
        await Bun.sleep(8)
      }
      return {
        input: undefined,
        undo: async () => {
          await page.keyboard.press('Escape')
          mouse('mouseReleased', c, d, { ...LEFT, buttons: 0 })
        },
      }
    }
    if (act === 'size') {
      await mark()
      await driver.size([b, c], [d, e], Number(rest[5]))
      return { input: undefined }
    }
    if (act === 'wait' || act === 'watch') {
      await mark()
      await Bun.sleep(a)
      return { input: undefined }
    }
    throw new Error(`Nothing inside does ${what}`)
  }

  return async (what: string): Promise<Seen> => {
    heard = []
    await cdp.send('Tracing.start', {
      transferMode: 'ReportEvents',
      traceConfig: {
        includedCategories: ['viz', 'input', 'input.scrolling', 'benchmark', 'blink.user_timing'],
        excludedCategories: ['*'],
      },
    })
    const { input, undo } = await does(what)
    const act = what.split(' ')[0]
    // Longer than any of its places takes to come, as what is still to come can't be asked: the frames past its rest are cut below.
    if (act !== 'watch' && act !== 'send')
      await Bun.sleep(act === 'wheel' || act === 'flick' || act === 'type' || act === 'size' ? FIRST : FIRST + 1000)
    const ended = new Promise((done) => cdp.once('Tracing.tracingComplete', done))
    await cdp.send('Tracing.end')
    await ended
    await undo?.()
    const at = (names: (one: Traced) => boolean) =>
      heard
        .filter(names)
        .map(({ ts }) => ts / 1000)
        .toSorted((one, other) => one - other)
    const marked = at(({ name }) => name === 'felt').at(-1)
    if (marked === undefined) throw new Error(`Chromium traced nothing of ${what}`)
    const events = (type: RegExp) =>
      at(({ name, ph, args }) => name === 'EventLatency' && ph === 'b' && type.test(args.event_latency?.event_type ?? '')).filter(
        (one) => one >= marked,
      )
    const began = (input === undefined ? undefined : events(input)[0]) ?? marked
    const swaps = at(({ name }) => name === 'Swap').filter((one) => one > began)
    const rests = swaps.findIndex((one, i) => (swaps[i + 1] ?? Number.POSITIVE_INFINITY) - one > QUIET)
    const kept = act === 'key' || act === 'click' ? swaps.slice(0, rests + 1) : swaps
    const letters = act === 'type' ? lettersIn(heard, marked * 1000) : []
    return {
      ...seen(
        kept.map((one) => one - began),
        letters,
      ),
      seenBy: 'chromium',
      showed: showedIn(heard, began * 1000, every).map((one) => ({ ...one, scrolled: one.scrolled / dense })),
    }
  }
}
