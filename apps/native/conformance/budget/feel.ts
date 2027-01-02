/*
 * What the app is like to use, as a person feels it and with Electron's beside it (budget/README.md): how long a key, a
 * press or a drag takes to show, and how evenly what moves is drawn, on a profile as full as a person's after months
 * (`full`, scenarios.ts). Both apps are timed alike. On Linux from outside: real input to the display, and the pixels that
 * change on it (seen.c), on a virtual display, where both draw with the processor: what it says is how the two compare on
 * this machine, and before and after a change, not how fast either is on a screen of its own. Elsewhere, or with `--inside`,
 * from inside each app (inside.ts): when it handed each frame to the system, on whatever draws there, which it says.
 *
 * `evenness` is how evenly what moves is seen to (judder.ts), and always from inside.
 *
 *   bun conformance/budget/feel.ts [--app native,electron] [--only evenness,turns,streaming,typing,flick,opening,finder,dragging,board,resizing]
 *     [--window 1440x900] [--rounds 3] [--out <dir>] [--program <native app>] [--shots] [--inside]
 *     [--node <path>] [--read]
 *
 * With `--before` the native app is measured as it moved before its frames were drawn for when they are seen, in a column of its own.
 *
 * With `--read` something asks the native app what its window holds, as dictation and launchers do on a Mac: it is slower then
 * only by what that costs.
 *
 * Written to out/budget/feel.json, or feel-inside.json, each app's beside what is there of the other's, and printed as a table.
 */

import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { parseArgs } from 'node:util'

import { chooseDisplay, displayEnv, onPath, startXvfb } from '../../../desktop/scripts/display'
import { insideElectron, insideNative, type Seen } from './inside'
import { flick, type Flick, type Judder, type Shown, shownTo, movedUnevenly, scrolledUnevenly, share } from './judder'
import { held, tree } from './memory'
import { built, type Watcher, watched, windowOf } from './outside'
import { scenarioNamed, TALKED_TASKS } from './scenarios'

const ROWS = [
  'evenness',
  'turns',
  'motions',
  'flights',
  'screens',
  'typing',
  'flick',
  'opening',
  'finder',
  'dragging',
  'board',
  'resizing',
  'streaming',
  'working',
  'busy',
] as const

const native = resolve(import.meta.dir, '../..')
const { values } = parseArgs({
  options: {
    app: { type: 'string', default: 'electron,native' },
    before: { type: 'boolean', default: false },
    only: { type: 'string', default: ROWS.join(',') },
    window: { type: 'string', default: '1440x900' },
    rounds: { type: 'string', default: '3' },
    out: { type: 'string' },
    program: { type: 'string' },
    shots: { type: 'boolean', default: false },
    inside: { type: 'boolean', default: process.platform !== 'linux' },
    node: { type: 'string' },
    read: { type: 'boolean', default: false },
  },
})
const inside = values.inside
if (process.platform !== 'linux' && !inside) throw new Error('feel.ts times an app from outside on an X display: Linux’s alone')
const out = resolve(values.out ?? join(native, 'conformance/out/budget'))
const [width = 0, height = 0] = values.window.split('x').map(Number)
/** The size the window is brought to and back: no less than its least. */
const [lessWide, lessHigh] = [Math.max(880, width - 440), Math.max(600, height - 200)]
const rounds = Number(values.rounds)
const only = values.only.split(',')
const program = resolve(
  values.program ??
    join(
      process.env.CARGO_TARGET_DIR ?? join(native, 'target'),
      'release',
      process.platform === 'win32' ? 'althar-native.exe' : 'althar-native',
    ),
)

/** A frame of a 60 Hz screen, and the longest between two changes before one was missed: half of another late. */
const FRAME = 1000 / 60
const MISSED = FRAME * 1.5
/** Nothing new for so long, in ms, and what moved has come to rest (judder.ts). */
const STILL = 100

const say = (what: string) => process.stdout.write(`${what}\n`)
mkdirSync(out, { recursive: true })

const seenAt = inside ? '' : built(out)

const display = chooseDisplay(process.platform, { ...process.env, DISPLAY: undefined }, (name) => onPath(name))
if (process.platform === 'linux' && display.kind !== 'xvfb') throw new Error('feel.ts needs Xvfb: it takes the pointer and the keys')
let screen: ReturnType<typeof startXvfb> | undefined
if (display.kind === 'xvfb') {
  // The larger of the specs' two screens, which holds the window whole.
  const asked = process.env.ALTHAR_E2E_APP
  process.env.ALTHAR_E2E_APP = 'native'
  screen = startXvfb(display.program)
  if (asked === undefined) delete process.env.ALTHAR_E2E_APP
  else process.env.ALTHAR_E2E_APP = asked
  const x = { display: await screen.ready, authority: screen.authority }
  for (const [name, value] of Object.entries(displayEnv(display, process.env, x)))
    if (value === undefined) delete process.env[name]
    else process.env[name] = value
}
process.on('exit', () => screen?.stop())
// The native app says how long its own thread was at each frame.
process.env.GPUI_MEASUREMENTS = '1'

const { seeded } = await import('./seed')
const { NATIVE_RUNTIME, nativeDriver } = await import('./native')
const { electronDriver, go } = await import('./electron')

const full = scenarioNamed('full')
if (full === undefined) throw new Error('No scenario full')

/** An app under a hand: what differs between the two is only how a part is found, and how a place is opened untimed. */
interface Hand {
  readonly driver: {
    readonly root: () => number
    readonly runtime: (one: ReturnType<typeof tree>[number]) => boolean
    readonly shot: (path: string) => Promise<void>
  }
  /** The middle of a button or a field on show, by its name, or of the one field of a list, as the finder's is. */
  readonly at: (name: RegExp | 'combobox') => Promise<{ readonly x: number; readonly y: number; readonly box: string }>
  readonly open: (place: { readonly project: string } | { readonly thread: string }) => Promise<void>
  /** Goes to an address of the window's, the same in both. */
  readonly go: (address: string) => Promise<void>
  readonly act: (what: string) => Promise<Seen>
  /** Has the native app move as it did before its frames were drawn for when they are seen, or as it does. */
  readonly before: (on: boolean) => Promise<void>
  /** Has each act answered after so many ms at the most, though what goes on by itself has frames come on. */
  readonly within: (ms: number) => Promise<void>
  /** Watches the window's first pixels alone, so many across and down. */
  readonly watch: (width: number, height: number) => void
}

const middle = (at: { readonly x: number; readonly y: number; readonly width: number; readonly height: number }) => ({
  x: Math.round(at.x + at.width / 2),
  y: Math.round(at.y + at.height / 2),
  box: [at.x, at.y, at.width, at.height].map(Math.round).join(' '),
})

/** One figure of a row, less being better. */
type Figures = Record<string, number | string>
const results: Record<string, Record<string, Figures>> = {}
/** What each app's last run wrote. */
const kept = join(out, inside ? 'feel-inside.json' : 'feel.json')

const round = (n: number) => Math.round(n * 10) / 10
const sorted = (all: ReadonlyArray<number>) => all.toSorted((a, b) => a - b)
const median = (all: ReadonlyArray<number>) => sorted(all)[Math.floor(all.length / 2)] ?? Number.NaN
const worst = (all: ReadonlyArray<number>) => Math.max(...all)

/** The frames of a movement of `ms`, or to its rest: how far apart what showed was, a frame drawn in two halves counted once. */
const evenness = (all: ReadonlyArray<Seen>, ms = Number.POSITIVE_INFINITY): Figures => {
  const gaps = all.flatMap(({ frames }) => {
    const whole = frames.filter((at, i) => at <= ms && (i === 0 || at - (frames[i - 1] ?? 0) > 4))
    return whole.slice(1).map((at, i) => at - (whole[i] ?? 0))
  })
  const late = all.flatMap((one) => one.late ?? [])
  return {
    'frames shown': gaps.length,
    'median apart, ms': round(median(gaps)),
    'over 16.7 ms by half': gaps.filter((gap) => gap > MISSED).length,
    'worst, ms': round(worst(gaps)),
    ...(late.length === 0 ? {} : { 'its wheel left late, ms': round(median(late)), 'at most, ms': round(worst(late)) }),
  }
}

/**
 * How long 30 notches of a wheel take, in ms: what is drawn after the last moves nothing that shows. The native app brings what
 * is out of sight up to date then, a few rows a frame, which read as its gaps.
 */
const TURNS = 30 * 16

/** How evenly it moved, over all the times it was done: the middle of them, and the worst of any. */
const evenly = (all: ReadonlyArray<Judder>, unit: 'px' | 'ms', seen: ReadonlyArray<Seen>): Figures => {
  const worked = seen.flatMap(({ showed = [] }) => showed.flatMap((one) => one.worked ?? []))
  return {
    'seen, by the word of': seen[0]?.seenBy ?? '',
    'display, Hz': round(1000 / (seen.flatMap(({ showed = [] }) => showed)[0]?.every ?? Number.NaN)),
    frames: median(all.map(({ frames }) => frames)),
    missed: median(all.map(({ missed }) => missed)),
    'behind, ms': round(median(all.map(({ lag }) => lag))),
    [`off its place, ${unit}`]: round(median(all.map(({ off }) => off))),
    [`uneven steps, ${unit}`]: round(median(all.map(({ uneven }) => uneven))),
    [`worst step, ${unit}`]: round(worst(all.map(({ unevenMost }) => unevenMost))),
    ...(worked.length === 0
      ? {}
      : {
          'work a frame, ms': round(median(worked)),
          'work a frame at 95%, ms': round(share(worked, 0.95)),
          'frames worked on for longer than 8.3 ms': worked.filter((ms) => ms > 1000 / 120).length,
          of: worked.length,
          'most, ms': round(worst(worked)),
        }),
  }
}

/** What the native app's own thread did for each frame since last asked, from its log: all a frame costs it where a graphics card draws. */
const work = (() => {
  let read = 0
  const ms = (said: string) => Number.parseFloat(said) * (said.endsWith('µs') ? 1e-3 : said.endsWith('ns') ? 1e-6 : 1)
  return (log: string): Figures => {
    const all = readFileSync(log)
    const said = all.subarray(read > all.length ? 0 : read).toString()
    read = all.length
    const each = [...said.matchAll(/frame phases: asked (\S+), laid out (\S+), painted (\S+);/g)].map(([, ...of]) =>
      of.reduce((sum, one) => sum + ms(one), 0),
    )
    return each.length === 0 ? {} : { 'its own work a frame, ms': round(median(each)), 'its most, ms': round(worst(each)) }
  }
})()

/** A process's processor time so far, in ms, as macOS's `ps` says it, `minutes:seconds`; nothing on Windows, which isn't asked. */
const clocked = (pid: number) => {
  if (process.platform !== 'darwin') return 0
  try {
    const said = execFileSync('ps', ['-o', 'time=', '-p', String(pid)], {
      encoding: 'utf8',
    }).trim()
    return said.split(':').reduce((sum, part) => sum * 60 + Number(part), 0) * 1000
  } catch {
    return 0
  }
}

/** The window side's processor time so far, in ms: every process of the app's but the runtime and what it started. */
const spent = (hand: Hand) => {
  const all = tree(hand.driver.root())
  const left = new Set(all.filter((one) => hand.driver.runtime(one)).flatMap((one) => tree(one.pid).map(({ pid }) => pid)))
  return all
    .filter(({ pid }) => !left.has(pid))
    .reduce((sum, { pid }) => {
      if (process.platform !== 'linux') return sum + clocked(pid)
      try {
        const [, after = ''] = readFileSync(`/proc/${pid}/stat`, 'utf8').split(') ')
        const fields = after.split(' ')
        return sum + (Number(fields[11]) + Number(fields[12])) * 10
      } catch {
        return sum
      }
    }, 0)
}

/** How far a page scrolled went in Electron, in px, for the native app to be judged no further: from this run, or the one before where
 * each app is run by itself. */
const endOf = (what: string): number | undefined => {
  const of = (all: typeof results) => all[`${what}, a trackpad's flick`]?.electron?.[ENDS]
  const end = of(results) ?? of(existsSync(kept) ? (JSON.parse(readFileSync(kept, 'utf8')) as typeof results) : {})
  return typeof end === 'number' ? end : undefined
}
const ENDS = 'its page ends, px'
/** One that goes less far than this, in px, says nothing of a scroll. */
const REACHES = 100

const taken = async (app: string, hand: Hand, facts: Awaited<ReturnType<typeof seeded>>) => {
  const { act, at, open } = hand
  /** Every frame a figure is of, for one that is doubted. */
  const keep = (what: string, seen: ReadonlyArray<Seen>) =>
    writeFileSync(
      join(out, `feel-frames-${app}-${what.replace(/[^a-z]+/gi, '-')}.json`),
      JSON.stringify(seen.map(({ showed, late, clock }) => ({ showed, late, clock }))),
    )
  const row = (what: string, figures: Figures) => {
    const all = app === 'electron' ? figures : { ...figures, ...work(log) }
    ;(results[what] ??= {})[app] = all
    say(
      `  ${what}: ${Object.entries(all)
        .map(([name, figure]) => `${name} ${figure}`)
        .join(', ')}`,
    )
  }
  const shot = async (name: string) => {
    // The native app's driver takes a path with no space in it, where it saves its own.
    if (values.shots) await hand.driver.shot(join(out, `feel-${app}-${name.replaceAll(' ', '-')}.png`))
  }
  const project = facts.projects.find(({ name }) => name === 'kestrel')?.id ?? ''
  const thread = (title: string) => {
    const found = facts.tasks.find((one) => one.title === title)
    if (found === undefined) throw new Error(`No task ${title}`)
    return found.threadId
  }
  const click = async (name: RegExp) => {
    const one = await at(name)
    return act(`click ${one.x} ${one.y}`)
  }
  const [long = '', other = '', ...unopened] = TALKED_TASKS
  /** Types letters into the field that has the keys, found by its name. */
  const rest = () => act('wait 1500')
  /** Where something is, once finding it is over: read by assistive technology, the native app draws whole frames, until a
   * while after it was last asked. */
  const found = async (name: RegExp | 'combobox') => {
    const place = await at(name)
    await act('wait 3500')
    return place
  }
  const type = async (field: RegExp | 'combobox', every: number, letters: string) =>
    act(`type ${every} ${letters} ${(await found(field)).box}`)
  /** The board beside its conversation, whichever of them the project was left on. */
  const both = () => hand.go(`#/projects/${project}?room=both`)
  const log = join(out, 'feel-native.log')
  /** What is measured begins: what was drawn to come to it isn't its. */
  const begins = () => {
    if (app !== 'electron') work(log)
  }

  const every = (seen: Seen) => seen.showed?.[0]?.every ?? FRAME
  /**
   * A flick back and forward over (x, y): each frame against where the fingers had it, to where the page ends, past which
   * nothing moves. Electron's frames say where it stood, and it goes first; the native app's say how far it was asked to go.
   */
  const flicked = async (what: string, x: number, y: number, way: '' | ' across' | ' wandering' = '', first: 1 | -1 = 1) => {
    const seen: Seen[] = []
    const all: { frames: ReadonlyArray<Shown>; hand: Flick; every: number }[] = []
    begins()
    for (let n = 0; n < rounds * 2; n++) {
      const hand = flick({ seed: n + 1 })
      const turn = n % 2 === 0 ? first : -first
      const deltas = hand.deltas.map(({ felt, heard, by }) => [round(felt), round(heard), by * turn])
      const one = await act(`flick ${Math.round(x)} ${Math.round(y)}${way} ${JSON.stringify(deltas)}`)
      const frames = (one.showed ?? []).map(({ at, scrolled }) => ({ at, stands: Math.abs(scrolled) }))
      seen.push(one)
      all.push({ frames, hand, every: every(one) })
    }
    const end =
      app === 'electron' ? Math.min(...all.map(({ frames }) => frames.at(-1)?.stands ?? 0)) : (endOf(what) ?? Number.POSITIVE_INFINITY)
    const said: Figures = app === 'electron' ? { [ENDS]: round(end) } : {}
    if (end < REACHES) {
      if (app === 'electron') row(`${what}, a trackpad's flick`, said)
      say(`  ${what}: left out, it goes ${round(end)} px`)
      return
    }
    const judged = all.map((one) => scrolledUnevenly(shownTo(one.frames, end), one.hand, one.every))
    keep(what, seen)
    row(`${what}, a trackpad's flick`, { ...evenly(judged, 'px', seen), ...said })
  }

  /** What moves by itself after an act: each frame's own time against when it was seen. */
  const moved = async (what: string, acts: ReadonlyArray<string | (() => Promise<Seen>)>) => {
    const seen: Seen[] = []
    begins()
    for (let n = 0; n < rounds; n++) for (const one of acts) seen.push(await (typeof one === 'string' ? act(one) : one()))
    const all = seen
      .filter(({ showed = [] }) => showed.length > 4)
      .map((one) => {
        // What is still moving is one run of frames: a rest between two is no unevenness.
        const frames = (one.showed ?? []).map(({ at, timed }) => ({ at, stands: timed }))
        const rests = frames.findIndex(({ at }, i) => (frames[i + 1]?.at ?? Number.POSITIVE_INFINITY) - at > STILL)
        return movedUnevenly(frames.slice(0, rests + 1), every(one))
      })
    keep(what, seen)
    // From the press to the first frame seen after it, in both apps by what says when a frame is seen: felt as much as evenness.
    const began = seen.flatMap(({ showed = [] }) => showed[0]?.at ?? [])
    const pressed = { 'press to first frame, ms': round(median(began)), 'press to first frame, most, ms': round(worst(began)) }
    if (all.length > 0) row(what, { ...evenly(all, 'ms', seen), ...pressed })
  }

  // Each overlay, menu, dialog, panel and change of place, as answersOf.ts names them: what each frame of the whole of it costs.
  // `pages` is those of them a page's first frame is in, few enough to be taken many times by turns.
  const pages = only.includes('pages')
  // The two of them what is read lands in the midst of, few enough to be taken by turns too.
  const flights = only.includes('flights') && !only.includes('motions')
  if ((only.includes('motions') || pages || flights) && inside) {
    // Where it is was asked of the tree, after which the native app draws whole pages for a while: that is waited out.
    const press = (name: RegExp) => async () => {
      const one = await found(name)
      return act(`click ${one.x} ${one.y}`)
    }
    /** One whose part isn't on show at this size is said and left out: the rest are measured all the same. */
    const swept = async (what: string, acts: Parameters<typeof moved>[1]) => {
      try {
        await moved(what, acts)
      } catch (why) {
        say(`  ${what}: left out, ${why instanceof Error ? why.message : String(why)}`)
        await act('key Escape')
        await rest()
      }
    }
    const onProject = [
      ['the finder', 'key ctrl+k', 'key Escape'],
      ['quick settings', press(/^Althar settings/), 'key Escape'],
      ['a project’s menu', press(/^More$/), 'key Escape'],
      ['the model picker', press(/Claude Small/), 'key Escape'],
      ['the menu of computers', press(/^Computers$/), 'key Escape'],
      ['a card’s menu', press(/^The team$/), 'key Escape'],
      ['a lane folding', press(/^Collapse Up next$/), press(/^Expand Up next/)],
      ['Artifacts and back', press(/^Artifacts/), press(/^Tasks/)],
      ['Automations and back', press(/^Automations/), press(/^Tasks/)],
      ['a project’s settings and back', press(/^Settings/), press(/^Tasks/)],
    ] as const
    await open({ project })
    await rest()
    const theirs = onProject.filter(([what]) => !pages || what.endsWith(' and back'))
    for (const [what, ...acts] of flights ? [] : theirs) await swept(what, acts)
    await open({ thread: thread(long) })
    await rest()
    if (!pages && !flights) {
      await swept('a task’s outputs and back', [press(/^Outputs/), press(/^Conversation/)])
      await swept('a task’s graph and back', [press(/^Graph/), press(/^Conversation/)])
      await swept('a task’s menu', [press(/^More for this task$/), 'key Escape'])
      await swept('a task’s outputs, from its conversation', [press(/^Outputs/)])
    }
    // The changes are its outputs' to open.
    if (pages || flights) await swept('a task’s outputs, from its conversation', [press(/^Outputs/)])
    await swept('the changes', ['key ctrl+d', 'key Escape'])
    if (!pages && !flights) {
      await swept(
        'another thread opening, from the finder',
        [other, long].map((title) => async () => {
          await act('key ctrl+k')
          await act(`key ${[...title].map((letter) => (letter === ' ' ? 'space' : letter)).join(' ')}`)
          return act('key Return')
        }),
      )
    }
    // Each is there no more for the next: last, and one of those that are done with by a press.
    await hand.go(`#/projects/${project}?room=board`)
    await rest()
    await swept('a card moving to another lane', [press(/^Done$/)])
  }

  // The other screens a person scrolls: what a frame costs there is what to read of them.
  if (only.includes('screens') && inside) {
    const places = [
      ['Home', '#/'],
      ['the automations page', `#/projects/${project}?room=automations`],
      ['settings', '#/settings/general'],
      ['a board alone', `#/projects/${project}?room=board`],
    ] as const
    for (const [what, address] of places) {
      await hand.go(address)
      await rest()
      await shot(what.replaceAll(' ', '-'))
      // Over the lane that holds more than shows: the others have nothing to scroll.
      await flicked(what, width * (what === 'a board alone' ? 0.15 : 0.6), height * 0.6)
    }
    await flicked('a board alone, sideways', width * 0.6, height * 0.6, ' across')
    await open({ thread: thread(long) })
    await rest()
    await click(/^Outputs/)
    await rest()
    await act('key ctrl+d')
    await rest()
    await shot('a-diff')
    await flicked('a long diff', width * 0.65, height / 2)
    await flicked('its tree of files', width * 0.12, height / 2)
    await act('key Escape')
  }

  if (only.includes('evenness') && inside) {
    await open({ thread: thread(long) })
    await rest()
    await flicked('a long thread', width / 2, height / 2, '', -1)
    await both()
    await rest()
    // Over Up next, long enough for a flick never to come to its end, beside its rows: so narrow, one is less high as it is
    // pointed at, in either app, and out from under a pointer at its foot it is pointed at in every other frame, for ever.
    // A window too narrow for both has the board alone, which is next.
    const edge = await found(/^Width of the conversation$/).catch(() => undefined)
    if (edge === undefined) say('  a full board: left out, the window is too narrow for it beside the conversation')
    else await flicked('a full board', (await found(/^Move Plan the next change, part \d+ in the line$/)).x, height / 2)
    // On its own, a row is as high whether it is pointed at or not, and those that go by under the pointer are lit.
    await hand.go(`#/projects/${project}?room=board`)
    await rest()
    await flicked('a board alone', width * 0.15, height * 0.6)
    // As a hand's pointer does that isn't quite still.
    await flicked('a board alone, the pointer moving', width * 0.15, height * 0.6, ' wandering')
  }

  // Whether what moves is more even for being drawn for when it is seen, or one run is only not another: by turns in one app.
  if (only.includes('turns') && inside && app !== 'electron') {
    await hand.go(`#/projects/${project}?room=board`)
    await rest()
    for (const turn of [1, 2, 3])
      for (const how of ['as it moved before', 'as it moves']) {
        await hand.before(how === 'as it moved before')
        await flicked(`a board alone, turn ${turn}, ${how}`, width * 0.15, height * 0.6)
      }
  }

  if (only.includes('dragging')) {
    await open({ project })
    await rest()
    await shot('board')
    begins()
    const seen: Seen[] = []
    for (let n = 0; n < rounds; n++) {
      const grip = await found(/^Move Plan the next change, part \d+ in the line$/)
      // Down the lane and back, twice.
      const foot = height - 150
      seen.push(await act(`drag ${grip.x} ${grip.y} ${grip.x + 10} ${foot} 1500`))
      await rest()
    }
    row('dragging a card over 60', evenness(seen, 1500))
  }

  // Straight from one task to another by the finder, its title typed and Enter timed.
  if (only.includes('opening')) {
    await open({ thread: thread(long) })
    await rest()
    const by = async (title: string) => {
      await act('key ctrl+k')
      await act(`key ${[...title].map((letter) => (letter === ' ' ? 'space' : letter)).join(' ')}`)
      return act('key Return')
    }
    const told = (all: ReadonlyArray<Seen>) => ({
      'first change, ms': round(median(all.map(({ first }) => first ?? Number.NaN))),
      'whole, ms': round(median(all.map(({ whole }) => whole ?? Number.NaN))),
      'worst whole, ms': round(worst(all.map(({ whole }) => whole ?? Number.NaN))),
    })
    const first: Seen[] = []
    begins()
    for (const title of unopened) {
      first.push(await by(title))
      if (title === unopened[0]) await shot('opened')
    }
    row('opening a task never opened', told(first))
    await by(other)
    const again: Seen[] = []
    begins()
    for (let n = 0; n < rounds * 2; n++) again.push(await by(n % 2 === 0 ? long : other))
    row('switching between two', told(again))
  }

  if (only.includes('typing')) {
    await open({ thread: thread(long) })
    await rest()
    await click(/^Tell /)
    await type(/^Tell /, 120, 'ab')
    const letters: number[] = []
    begins()
    for (let n = 0; n < rounds; n++) letters.push(...(await type(/^Tell /, 120, 'thequickbrownfoxjumps')).letters)
    await shot('typed')
    row('typing under a long conversation', {
      'key to frame, ms': round(median(letters)),
      'worst, ms': round(worst(letters)),
    })
    for (let n = 0; n < rounds * 21 + 2; n += 20) await act(`key ${Array.from({ length: 20 }, () => 'BackSpace').join(' ')}`)
  }

  if (only.includes('flick')) {
    await open({ thread: thread(long) })
    await rest()
    const seen: Seen[] = []
    begins()
    const [x, y] = [Math.round(width / 2), Math.round(height / 2)]
    for (let n = 0; n < rounds; n++) {
      seen.push(await act(`wheel -40 16 ${x} ${y}`))
      if (n === 0) await shot('flicked')
    }
    row('a flick back through 282 items', evenness(seen))
    seen.length = 0
    for (let n = 0; n < rounds; n++) seen.push(await act(`wheel 40 16 ${x} ${y}`))
    row('and forward again', evenness(seen))
  }

  if (only.includes('finder')) {
    await open({ project })
    await rest()
    begins()
    const opened: number[] = []
    const letters: number[] = []
    const listed: number[] = []
    for (let n = 0; n < rounds; n++) {
      opened.push((await act('key ctrl+k')).whole ?? Number.NaN)
      const typed = await type('combobox', 120, ['check', 'refun', 'invoi', 'baske', 'deliv'][n % 5] ?? '')
      letters.push(...typed.letters)
      // From the last letter to the list as it stays.
      listed.push((typed.whole ?? Number.NaN) - 4 * 120)
      if (n === 0) await shot('finder')
      await act('key Escape')
      await act('key Escape')
    }
    row('the finder among 2,000', {
      'open and whole, ms': round(median(opened)),
      'letter to frame, ms': round(median(letters)),
      'worst letter, ms': round(worst(letters)),
      'last letter to its list, ms': round(median(listed)),
    })
  }

  /** The window brought to its less and back, each in a second, over what is on show. */
  const sized = async () => {
    hand.watch(lessWide, lessHigh)
    const seen: Seen[] = []
    begins()
    for (let n = 0; n < rounds; n++) {
      seen.push(await act(`size WINDOW ${width} ${height} ${lessWide} ${lessHigh} 1000`))
      seen.push(await act(`size WINDOW ${lessWide} ${lessHigh} ${width} ${height} 1000`))
    }
    hand.watch(width, height)
    return evenness(seen, 1000)
  }

  // A project's board beside its conversation: its lanes wheeled, the edge between the two taken aside and back, and sized.
  if (only.includes('board')) {
    await both()
    await rest()
    const edge = await found(/^Width of the conversation$/)
    const middleOf = Math.round(height / 2)
    const over = await found(/^Move Plan the next change, part \d+ in the line$/)
    const wheeled: Seen[] = []
    begins()
    for (let n = 0; n < rounds; n++) wheeled.push(await act(`wheel ${n % 2 === 0 ? 30 : -30} 16 ${Math.round(over.x)} ${middleOf}`))
    row('scrolling a board', evenness(wheeled, TURNS))
    const pulled: Seen[] = []
    begins()
    for (let n = 0; n < rounds * 2; n++) {
      const [from, to] = n % 2 === 0 ? [edge.x, edge.x + 200] : [edge.x + 200, edge.x]
      pulled.push(await act(`drag ${from} ${middleOf} ${to} ${middleOf} 1000`))
      await rest()
    }
    await shot('divided')
    row('dragging the board’s edge', evenness(pulled, 1000))
    row('resizing over a board', await sized())
    await rest()
  }

  if (only.includes('resizing')) {
    await open({ thread: thread(long) })
    await rest()
    await click(/^Outputs/)
    await rest()
    await shot('outputs')
    await act('key ctrl+d')
    await rest()
    await shot('diff')
    const over: Seen[] = []
    const [x, y] = [Math.round(width * 0.6), Math.round(height / 2)]
    begins()
    for (let n = 0; n < rounds; n++) over.push(await act(`wheel ${n % 2 === 0 ? 30 : -30} 16 ${x} ${y}`))
    row('scrolling a diff', evenness(over, TURNS))
    // Within its least size: the window's edge moves by itself, whether or not the app has laid itself out to it.
    row('resizing over a diff', await sized())
    await rest()
    await act('key Escape')
  }

  if (only.includes('streaming')) {
    await open({ project })
    await rest()
    await click(/^Tell /)
    await act('key m o r e space bracketleft s t r e a m s colon 4 0 bracketright')
    // Its answer is 26 s of words: watched once they are coming, and not until they end.
    await act('send Return')
    await act('watch 4000')
    begins()
    const before = spent(hand)
    const from = performance.now()
    const seen = await act('watch 12000')
    const cpu = (spent(hand) - before) / ((performance.now() - from) / 1000)
    await shot('streaming')
    const showed = (seen.showed ?? []).map(({ at, timed }) => ({ at, stands: timed }))
    if (only.includes('evenness') && showed.length > 0)
      row('words and marks as they come', evenly([movedUnevenly(showed, seen.showed?.[0]?.every ?? FRAME)], 'ms', [seen]))
    row('words streaming to a coordinator of 280 items', {
      'its CPU, ms a second': round(cpu),
      ...evenness([seen]),
    })
  }
  // The board as its person has it: an agent writing in two of its tasks, whose cards and threads change as they do.
  if (only.includes('working')) {
    for (const title of [long, other]) {
      await open({ thread: thread(title) })
      await rest()
      await click(/^Tell /)
      // Over two minutes of words.
      await act('key m o r e space bracketleft s t r e a m s colon 2 0 0 bracketright')
      await act('send Return')
      await act('watch 1500')
    }
    await hand.go(`#/projects/${project}?room=board`)
    await act('watch 3000')
    await shot('working')
    await flicked('a board alone, an agent at work in two', width * 0.15, height * 0.6)
    begins()
    const seen = await act('watch 6000')
    row('a board with an agent at work in two, left alone', evenness([seen]))
  }

  // As it is used, which none of the others is: the same acts with nothing going on, and then with an agent's answer coming in the
  // thread on show, two more at work in tasks on the board, and a terminal printing.
  if (only.includes('busy') && inside) {
    const late = (seen: ReadonlyArray<Seen>, from: number, to: number): Figures => {
      const steps = seen.flatMap((one) => {
        const shown = (one.showed ?? []).filter(({ at: when }) => when >= from && when <= to)
        return shown.slice(1).map((next, i) => Math.max(1, Math.round((next.at - (shown[i]?.at ?? next.at)) / every(one))))
      })
      const of = (least: number) => round((steps.filter((one) => one >= least).length / steps.length) * 100)
      const whole = steps.reduce((sum, one) => sum + one, 0)
      return {
        'display, Hz': round(1000 / every(seen[0] ?? { first: null, whole: null, over: false, frames: [], letters: [] })),
        frames: steps.length,
        'late, %': of(2),
        'late by more than one step, %': of(3),
        'steps with nothing new, %': round(((whole - steps.length) / whole) * 100),
        'worst, ms': round(worst(steps) * every(seen[0] ?? { first: null, whole: null, over: false, frames: [], letters: [] })),
      }
    }
    /** A flick one way and the other, while what is scrolled moves: judged from under way until it creeps. */
    const scrolls = async (what: string, x: number, y: number, first: 1 | -1 = 1) => {
      const seen: Seen[] = []
      begins()
      for (let n = 0; n < rounds * 2; n++) {
        const hand = flick({ seed: n + 1 })
        const turn = n % 2 === 0 ? first : -first
        const deltas = hand.deltas.map(({ felt, heard, by }) => [round(felt), round(heard), by * turn])
        seen.push(await act(`flick ${Math.round(x)} ${Math.round(y)} ${JSON.stringify(deltas)}`))
      }
      keep(what, seen)
      row(what, late(seen, 60, 1100))
    }
    /** What an act has move, from its first frame until `lasts` ms after it: what goes on by itself meanwhile is no part of it. */
    const moves = async (what: string, lasts: number, acts: ReadonlyArray<string | (() => Promise<Seen>)>) => {
      const seen: Seen[] = []
      begins()
      try {
        for (let n = 0; n < rounds; n++) for (const one of acts) seen.push(await (typeof one === 'string' ? act(one) : one()))
      } catch (why) {
        say(`  ${what}: left out, ${why instanceof Error ? why.message : String(why)}`)
        return
      }
      keep(what, seen)
      row(what, late(seen, 0, lasts))
    }
    const press = (name: RegExp) => async () => {
      const one = await found(name)
      return act(`click ${one.x} ${one.y}`)
    }
    const all = async (how: string) => {
      await open({ thread: thread(long) })
      await rest()
      await shot(`busy-thread-${how}`)
      await scrolls(`${how}: back through the thread`, width / 2, height / 2, -1)
      await moves(`${how}: the finder`, 400, ['key ctrl+k', 'key Escape'])
      await click(/^Outputs/)
      await rest()
      await moves(`${how}: the changes`, 600, ['key ctrl+d', 'key Escape'])
      await act('key ctrl+d')
      await rest()
      await shot(`busy-diff-${how}`)
      await scrolls(`${how}: a diff`, width * 0.65, height / 2)
      await act('key Escape')
      await hand.go(`#/projects/${project}?room=board`)
      await rest()
      await shot(`busy-board-${how}`)
      await scrolls(`${how}: the board`, width * 0.15, height * 0.5)
      // Each is there no more for the next.
      await moves(`${how}: a card moving to another lane`, 600, [press(/^Done$/)])
    }
    await hand.within(3000)
    await all('calm')
    const began = Date.now()
    for (const title of [other, unopened[0] ?? other, long]) {
      await open({ thread: thread(title) })
      await rest()
      await click(/^Tell /)
      // Some ten minutes of it, more than all that follows takes.
      await act('key w o r k space bracketleft w o r k s colon 9 0 bracketright')
      await act('send Return')
      await act('watch 1500')
    }
    // And a shell printing ten lines a second, its drawer put away: a press on what it stands over would be the drawer's.
    const prints = '/tmp/prints'
    writeFileSync(prints, 'n=0; while :; do n=$((n+1)); echo "built in $n ms, and watching for changes"; sleep 0.1; done\n')
    await act('key control+grave')
    await act('wait 2500')
    await act('key s h space slash t m p slash p r i n t s')
    await act('send Return')
    await act('wait 1000')
    await act('key control+grave')
    await act('wait 1000')
    await all('at work')
    // And its drawer up, over the foot of what is scrolled.
    await open({ thread: thread(long) })
    await act('key control+grave')
    await rest()
    await shot('busy-terminal')
    await scrolls('at work, a terminal up: back through the thread', width / 2, height * 0.35, -1)
    await hand.go(`#/projects/${project}?room=board`)
    await rest()
    await scrolls('at work, a terminal up: the board', width * 0.15, height * 0.35)
    // And once the answer has come in for five minutes: what it costs to move is no more for its length.
    await open({ thread: thread(long) })
    await act('key control+grave')
    while (Date.now() - began < 300_000) await act('wait 2000')
    await rest()
    await shot('busy-five-minutes')
    await scrolls('at work, five minutes in: back through the thread', width / 2, height / 2, -1)
    await moves('at work, five minutes in: the finder', 400, ['key ctrl+k', 'key Escape'])
    await hand.within(15_000)
  }

  row('memory held at the end', {
    MB: round(
      tree(hand.driver.root())
        .filter(
          (one) =>
            !tree(hand.driver.root()).some((other) => hand.driver.runtime(other) && tree(other.pid).some(({ pid }) => pid === one.pid)),
        )
        .reduce((sum, one) => sum + (held(one.pid)?.mb ?? 0), 0),
    ),
  })
}

/**
 * Takes the bar's meter out of the profile, for both apps: it is read every 3 s, and a reading that moves fades its dots for
 * a third of a second, which by chance falls in what is timed and is counted as its frames.
 */
const withoutMeter = (kept: string) => {
  const was = existsSync(kept) ? (JSON.parse(readFileSync(kept, 'utf8')) as object) : {}
  writeFileSync(kept, JSON.stringify({ ...was, showLoad: false }, null, 2))
}

/** Launches an app and gives it to `taken`. */
const on = async (app: string) => {
  const facts = await seeded(full, out, false)
  withoutMeter(join(facts.home, 'profile', 'desktop.json'))
  const size = { width, height }
  const electron = app === 'electron' ? electronDriver(facts, size) : undefined
  const driven = nativeDriver(facts, size, {
    command: [program],
    runtime: NATIVE_RUNTIME,
    log: join(out, 'feel-native.log'),
    ...(values.node === undefined ? {} : { node: values.node }),
  })
  const driver = electron ?? driven
  let watcher: Watcher | undefined
  try {
    await driver.launch()
    // What the runtime reads as it starts, and the window hears of, is over: each finds 2,000 rows to index.
    await Bun.sleep(12_000)
    await driver.roles()
    if (electron === undefined) await driven.ask('motion full')
    if (app === 'before') await driven.ask('felt before on')
    // Something reads the window, as a Mac's dictation or a launcher does, from here on.
    if (values.read && electron === undefined) await driven.ask('aloud')
    // A window that isn't the active one is drawn 30 times a second at most by the native app, which isn't what is timed.
    const id = process.platform === 'linux' ? await windowOf(app, width, height) : undefined
    if (inside && electron === undefined) {
      if (id === undefined) await driven.ask('activate')
      await Bun.sleep(1000)
      say(`  its window: ${JSON.stringify(await driven.ask('window'))}`)
    }
    const watches =
      inside || id === undefined
        ? undefined
        : (w: number, h: number) => {
            watcher?.stop()
            watcher = watched(seenAt, id, w, h)
            return watcher.act
          }
    let told = watches?.(width, height) ?? (electron === undefined ? insideNative(driven) : await insideElectron(electron))
    const act = (what: string) => told(what)
    const hand: Hand = {
      driver,
      act,
      watch: (w, h) => {
        if (watches !== undefined) told = watches(w, h)
      },
      before: async (on) => {
        await driven.ask(`felt before ${on ? 'on' : 'off'}`)
      },
      within: async (ms) => {
        if (electron === undefined) await driven.ask(`felt longest ${ms}`)
      },
      go: async (address) => {
        if (electron === undefined) await driven.ask(`go ${address}`)
        else await go(electron.page(), address)
        await act('wait 1000')
      },
      open: async (place) => {
        if (electron === undefined) await driven.ask('project' in place ? `open project ${place.project}` : `open thread ${place.thread}`)
        else await go(electron.page(), 'project' in place ? `#/projects/${place.project}` : `#/threads/${place.thread}`)
        await act('wait 1000')
        // A finished task opens on what it made: its conversation is the header's other face.
        if ('thread' in place) {
          const face = await hand.at(/^Conversation/)
          await act(`click ${face.x} ${face.y}`)
        }
      },
      at: async (name) => {
        for (let tries = 0; ; tries++) {
          if (electron === undefined) {
            const { elements } = (await driven.ask('tree')) as unknown as {
              elements: ReadonlyArray<{
                label?: string | null
                role?: string
                visible?: boolean
                bounds: { x: number; y: number; width: number; height: number }
              }>
            }
            const one = elements.find(
              (part) => (name === 'combobox' ? part.role === name : name.test(part.label ?? '')) && part.visible !== false,
            )
            if (one !== undefined) return middle(one.bounds)
          } else {
            for (const role of name === 'combobox' ? [name] : (['button', 'radio', 'textbox', 'separator'] as const)) {
              const box = await electron
                .page()
                .getByRole(role, name === 'combobox' ? {} : { name })
                .filter({ visible: true })
                .first()
                .boundingBox({ timeout: 300 })
                .catch(() => null)
              if (box !== null) return middle(box)
            }
          }
          if (tries > 20) {
            await driver.shot(join(out, `feel-${app}-lost.png`))
            throw new Error(`Nothing on show in ${app} is named ${name}`)
          }
          await Bun.sleep(200)
        }
      },
    }
    say(app)
    await taken(app, hand, facts)
  } finally {
    watcher?.stop()
    await driver.close()
  }
}

/** What draws here: a graphics card, a virtual machine's, or the processor. */
const draws = () => {
  if (process.platform === 'linux') return 'the processor, through Mesa’s software Vulkan'
  const [of, args] =
    process.platform === 'darwin'
      ? (['sh', ['-c', 'ioreg -rd1 -c IOAccelerator | grep -E "IOClass|MetalPluginClassName|\\"model\\""; true']] as const)
      : (['powershell', ['-Command', 'Get-CimInstance Win32_VideoController | Format-List Name,CurrentRefreshRate']] as const)
  return execFileSync(of, args, { encoding: 'utf8' }).trim()
}
if (inside) say(`Drawn by: ${draws()}`)

if (!existsSync(program) && values.app.includes('native')) throw new Error(`No native app at ${program}`)
const before = existsSync(kept) ? (JSON.parse(readFileSync(kept, 'utf8')) as typeof results) : {}
try {
  for (const app of [...values.app.split(','), ...(values.before ? ['before'] : [])]) await on(app)
} finally {
  // What was measured before one that failed is kept all the same.
  for (const [what, by] of Object.entries(results)) before[what] = { ...before[what], ...by }
  writeFileSync(kept, `${JSON.stringify(before, undefined, 2)}\n`)
}

const apps = ['electron', 'before', 'native'].filter((app) => Object.values(before).some((by) => by[app] !== undefined))
say(`\n${''.padEnd(76)}${apps.map((app) => app.padStart(10)).join('')}`)
for (const [what, by] of Object.entries(before))
  for (const figure of Object.keys(by.native ?? by.before ?? by.electron ?? {}))
    say(`${`${what}: ${figure}`.padEnd(76)}${apps.map((app) => String(by[app]?.[figure] ?? '').padStart(10)).join('')}`)
screen?.stop()
process.exit(0)
