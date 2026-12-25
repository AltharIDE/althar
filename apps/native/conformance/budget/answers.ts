/*
 * That every press answers at once (budget/README.md, "Every press"; docs/decisions/foundations.md, "The UI is instant"): each
 * kind of press a person makes, in both apps on one profile as full as a person's after months (`full`) with ten agents at
 * work, from the button or the key to the first frame that shows what it did, and to the last. Pressed and seen from outside,
 * on the display (seen.c), so both are timed alike; what moves by itself meanwhile is left out. The parts are found as the
 * end-to-end specs find them, through their driver, by the same names in both.
 *
 *   bun conformance/budget/answers.ts [--app native,electron] [--only settings,diff,…] [--rounds 10] [--shots] [--out <dir>]
 *
 * Written to out/budget/answers.json, each app's beside what is there of the other's, and printed as a table, the slowest first.
 * Linux alone, with no graphics card: what it says is how the two compare there, and before and after a change.
 */

import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { parseArgs } from 'node:util'

import { chooseDisplay, displayEnv, onPath, startXvfb } from '../../../desktop/scripts/display'
import type { App, Loc, Win } from '../../../desktop/e2e/driver/app'
import type { Seen } from './inside'
import { built, watched, windowOf } from './outside'
import { scenarioNamed } from './scenarios'

const native = resolve(import.meta.dir, '../..')
const { values } = parseArgs({
  options: {
    app: { type: 'string', default: 'electron,native' },
    only: { type: 'string' },
    rounds: { type: 'string', default: '10' },
    out: { type: 'string' },
    shots: { type: 'boolean', default: false },
  },
})
const out = resolve(values.out ?? join(native, 'conformance/out/budget'))
const rounds = Number(values.rounds)
const only = values.only?.split(',')
const [WIDTH, HEIGHT] = [1440, 900]

/** The promise, in ms: what a press shows first, at its middle and at its worst; and a frame of a 60 Hz screen. */
const FIRST = 50
const WORST = 100
const FRAME = 1000 / 60
/** How long a part has to be there to be pressed, in ms. */
const SOON = 8000

const say = (what: string) => process.stdout.write(`${what}\n`)
mkdirSync(out, { recursive: true })
const seenAt = built(out)

// The larger of the specs' two screens, for both, which holds the window whole.
const display = chooseDisplay(process.platform, { ...process.env, DISPLAY: undefined }, (name) => onPath(name))
if (display.kind !== 'xvfb') throw new Error('answers.ts needs Xvfb: it takes the pointer and the keys')
process.env.ALTHAR_E2E_APP = 'native'
const screen = startXvfb(display.program)
process.on('exit', () => screen.stop())
const x = { display: await screen.ready, authority: screen.authority }
for (const [name, value] of Object.entries(displayEnv(display, process.env, x)))
  if (value === undefined) delete process.env[name]
  else process.env[name] = value
process.env.ALTHAR_FAKE_LOAD = '0.3'

const { seeded } = await import('./seed')
const { launch } = await import('../../../desktop/e2e/driver/driver')

/** What was timed of a kind of press, each round's. */
interface Timed {
  readonly first: ReadonlyArray<number>
  readonly last: ReadonlyArray<number>
  /** The rounds in which it showed nothing in a second and a half. */
  readonly nothing: number
}
const results: Record<string, Record<string, Timed>> = {}

const round = (n: number) => Math.round(n)
const median = (all: ReadonlyArray<number>) => all.toSorted((a, b) => a - b)[Math.floor(all.length / 2)] ?? Number.NaN
const worst = (all: ReadonlyArray<number>) => (all.length === 0 ? Number.NaN : Math.max(...all))

/** What is pressed: a part, a key as X names it, or a part held and brought to a place. */
type Press = (() => Loc) | string
interface Told {
  /** What it does shows on the part itself, as a switch's does, so its own change is the answer. */
  readonly itself?: boolean
  /** It is somewhere else each round: found again before each. */
  readonly again?: boolean
}

/** An app under a hand. */
interface Hand {
  readonly page: Win
  readonly rounds: number
  readonly act: (what: string) => Promise<Seen>
  /** Presses a part or a key, and says what was seen of it. */
  readonly press: (what: Press, told?: Told) => Promise<Seen>
  /** The same, timed as a row. */
  readonly timed: (row: string, what: Press, told?: Told) => Promise<void>
  /** Two presses by turns, each a row of its own: what one opens the other closes. */
  readonly turns: (one: string, press: Press, other: string, back: Press, told?: Told) => Promise<void>
  readonly rests: () => Promise<void>
  readonly project: (name: string) => string
  readonly thread: (title: string) => string
}

const kept = (app: string, row: string, seen: Seen, told: Told | undefined) => {
  const first = told?.itself === true ? seen.first : seen.apart
  const before = results[row]?.[app] ?? { first: [], last: [], nothing: 0 }
  ;(results[row] ??= {})[app] =
    first === null || first === undefined
      ? { ...before, nothing: before.nothing + 1 }
      : { ...before, first: [...before.first, first], last: [...before.last, seen.last ?? first] }
}

const on = async (app: string) => {
  process.env.ALTHAR_E2E_APP = 'electron'
  const full = scenarioNamed('full')
  if (full === undefined) throw new Error('No scenario full')
  const facts = await seeded(full, out, false)
  process.env.ALTHAR_E2E_APP = app
  const opened: App = await launch(facts.home)
  const page = opened.window
  let watcher: ReturnType<typeof watched> | undefined
  try {
    await page.setSize(WIDTH, HEIGHT)
    // What the runtime reads as it starts, and the window hears of, is over.
    await Bun.sleep(8000)
    watcher = watched(seenAt, await windowOf(app, WIDTH, HEIGHT), WIDTH, HEIGHT)
    const { act } = watcher
    /** Read by assistive technology, the native app draws whole frames until a while after it was last asked. */
    const rests = async () => void (await act(app === 'native' ? 'wait 3500' : 'wait 1500'))
    const places = new Map<Press, string>()
    const place = async (what: () => Loc, again: boolean) => {
      const had = places.get(what)
      if (had !== undefined && !again) return had
      const part = what()
      await part.waitFor({ timeout: SOON })
      const box = await part.boundingBox()
      if (box === null) throw new Error('What is pressed isn’t there')
      const [left, top, wide, high] = [box.x, box.y, box.width, box.height].map(Math.round)
      const at = `${Math.round(box.x + box.width / 2)} ${Math.round(box.y + box.height / 2)} ${left} ${top} ${wide} ${high}`
      places.set(what, at)
      await rests()
      return at
    }
    const press = async (what: Press, told: Told = {}) => {
      const does =
        typeof what === 'string' ? (what.includes(' ') ? what : `key ${what}`) : `click ${await place(what, told.again === true)}`
      await act('still 700')
      return act(does)
    }
    let shot = 0
    const timed = async (row: string, what: Press, told?: Told) => {
      const seen = await press(what, told)
      const first = results[row]?.[app] === undefined
      kept(app, row, seen, told)
      if (!first) return
      say(
        `  ${row}: ${round((told?.itself === true ? seen.first : seen.apart) ?? Number.NaN)} ms, whole at ${round(seen.last ?? Number.NaN)}`,
      )
      if (values.shots) {
        await page.screenshot({ path: join(out, `answers-${app}-${String(++shot).padStart(3, '0')}.png`) })
        await rests()
      }
    }
    const hand: Hand = {
      page,
      rounds,
      act,
      press,
      timed,
      turns: async (one, forth, other, back, told) => {
        for (let n = 0; n < rounds; n++) {
          await timed(one, forth, told)
          await timed(other, back, told)
        }
      },
      rests,
      project: (name) => `#/projects/${facts.projects.find((each) => each.name === name)?.id}`,
      thread: (title) => `#/threads/${facts.tasks.find((each) => each.title === title)?.threadId}`,
    }
    say(app)
    const { busy, KINDS } = await import('./answersOf')
    await busy(hand)
    for (const [kind, take] of Object.entries(KINDS)) {
      if (only !== undefined && !only.includes(kind)) continue
      say(` ${kind}`)
      try {
        await take(hand)
      } catch (error) {
        // One kind that can't be reached leaves the others to be timed, and is said at the end.
        failed.push(`${app}, ${kind}: ${String(error).split('\n').slice(0, 3).join(' ')}`)
        say(`  ${failed.at(-1)}`)
        await page.screenshot({ path: join(out, `answers-${app}-${kind}-lost.png`) }).catch(() => undefined)
      }
      places.clear()
      await act('key Escape')
      await act('key Escape')
    }
  } finally {
    watcher?.stop()
    await opened.quitAnyway().catch(() => opened.close())
  }
}

export type { Hand }

const failed: string[] = []
const file = join(out, 'answers.json')
for (const app of values.app.split(',')) {
  await on(app)
  const before = existsSync(file) ? (JSON.parse(readFileSync(file, 'utf8')) as typeof results) : {}
  for (const [row, by] of Object.entries(results)) before[row] = { ...before[row], ...by }
  writeFileSync(file, `${JSON.stringify(before, undefined, 1)}\n`)
}

const all = JSON.parse(readFileSync(file, 'utf8')) as typeof results
const figures = (one: Timed | undefined) =>
  [one?.first ?? [], one?.last ?? []]
    .flatMap((each) => [median(each), worst(each)])
    .map((each) => (Number.isNaN(each) ? '' : String(round(each))))
const rows = Object.entries(all).toSorted(([, a], [, b]) => median(b.native?.first ?? []) - median(a.native?.first ?? []))
say(`\n${''.padEnd(58)}${'electron, first'.padStart(18)}${'last'.padStart(12)}${'native, first'.padStart(18)}${'last'.padStart(12)}`)
for (const [row, { electron, native: ours }] of rows) {
  const [a, b, c, d] = figures(electron)
  const [e, f, g, h] = figures(ours)
  const [middle, most] = [median(ours?.first ?? []), worst(ours?.first ?? [])]
  const why = [
    middle > FIRST ? `over ${FIRST} ms` : '',
    most > WORST ? `its worst over ${WORST}` : '',
    middle > median(electron?.first ?? []) + FRAME ? 'slower than Electron' : '',
    (ours?.nothing ?? 0) > 0 ? `nothing ${ours?.nothing} times` : '',
    (electron?.nothing ?? 0) > 0 ? `nothing ${electron?.nothing} times in Electron` : '',
  ].filter((one) => one !== '')
  const pair = (one = '', other = '', wide = 18) => (one === '' ? '' : `${one} (${other})`).padStart(wide)
  say(`${row.padEnd(58)}${pair(a, b)}${pair(c, d, 12)}${pair(e, f)}${pair(g, h, 12)}  ${why.join(', ')}`)
}
for (const one of failed) say(`Not timed: ${one}`)
screen.stop()
process.exit(0)
