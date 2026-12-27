/*
 * What the app is like to use, as a person feels it and with Electron's beside it (budget/README.md): how long a key, a
 * press or a drag takes to show, and how evenly what moves is drawn, on a profile as full as a person's after months
 * (`full`, scenarios.ts). Both apps are timed alike. On Linux from outside: real input to the display, and the pixels that
 * change on it (seen.c), on a virtual display, where both draw with the processor: what it says is how the two compare on
 * this machine, and before and after a change, not how fast either is on a screen of its own. Elsewhere, or with `--inside`,
 * from inside each app (inside.ts): when it handed each frame to the system, on whatever draws there, which it says.
 *
 *   bun conformance/budget/feel.ts [--app native,electron] [--only streaming,typing,flick,opening,finder,dragging,resizing]
 *     [--window 1440x900] [--rounds 3] [--out <dir>] [--program <native app>] [--shots] [--inside]
 *     [--node <path>] [--read]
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
import { held, tree } from './memory'
import { built, type Watcher, watched, windowOf } from './outside'
import { scenarioNamed, TALKED_TASKS } from './scenarios'

const ROWS = ['typing', 'flick', 'opening', 'finder', 'dragging', 'resizing', 'streaming', 'glide'] as const

const native = resolve(import.meta.dir, '../..')
const { values } = parseArgs({
  options: {
    app: { type: 'string', default: 'electron,native' },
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

const { seeded, GRAPHED } = await import('./seed')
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
  readonly act: (what: string) => Promise<Seen>
  /** Watches the window's first pixels alone, so many across and down. */
  readonly watch: (width: number, height: number) => void
}

const middle = (at: { readonly x: number; readonly y: number; readonly width: number; readonly height: number }) => ({
  x: Math.round(at.x + at.width / 2),
  y: Math.round(at.y + at.height / 2),
  box: [at.x, at.y, at.width, at.height].map(Math.round).join(' '),
})

/** One figure of a row, less being better. */
type Figures = Record<string, number>
const results: Record<string, Record<string, Figures>> = {}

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

const taken = async (app: string, hand: Hand, facts: Awaited<ReturnType<typeof seeded>>) => {
  const { act, at, open } = hand
  const row = (what: string, figures: Figures) => {
    const all = app === 'native' ? { ...figures, ...work(log) } : figures
    ;(results[what] ??= {})[app] = all
    say(
      `  ${what}: ${Object.entries(all)
        .map(([name, figure]) => `${name} ${figure}`)
        .join(', ')}`,
    )
  }
  const shot = async (name: string) => {
    if (values.shots) await hand.driver.shot(join(out, `feel-${app}-${name}.png`))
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
  const log = join(out, 'feel-native.log')
  /** What is measured begins: what was drawn to come to it isn't its. */
  const begins = () => {
    if (app === 'native') work(log)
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
    row('scrolling a diff', evenness(over))
    // Within its least size: the window's edge moves by itself, whether or not the app has laid itself out to it.
    hand.watch(lessWide, lessHigh)
    const seen: Seen[] = []
    begins()
    for (let n = 0; n < rounds; n++) {
      seen.push(await act(`size WINDOW ${width} ${height} ${lessWide} ${lessHigh} 1000`))
      seen.push(await act(`size WINDOW ${lessWide} ${lessHigh} ${width} ${height} 1000`))
    }
    row('resizing over a diff', evenness(seen, 1000))
    hand.watch(width, height)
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
    row('words streaming to a coordinator of 280 items', {
      'its CPU, ms a second': round(cpu),
      ...evenness([seen]),
    })
  }
  if (only.includes('glide')) {
    /** The longest a movement went with nothing new shown: the round that is told of is the worst of them. */
    const gapOf = ({ frames }: Seen) => Math.max(0, ...frames.map((at, i) => at - (frames[i - 1] ?? at)))
    let stalls = 0
    const stalled = () => {
      const all =
        app === 'native'
          ? readFileSync(log, 'utf8')
              .split('\n')
              .filter((line) => line.startsWith('STALL'))
          : []
      for (const line of all.slice(stalls)) say(`    ${line}`)
      stalls = all.length
    }
    const [x, y] = [Math.round(width * 0.6), Math.round(height * 0.5)]
    const pid = hand.driver.root()
    // What a launcher or dictation does: asks what has the focus, about once a second.
    const lists = `tell application "System Events" to get count of (UI elements of UI elements of window 1 of (first process whose unix id is ${pid}))`
    const asker =
      process.env.ALTHAR_TRIAL_ASKED === undefined
        ? undefined
        : Bun.spawn(
            [
              'bash',
              '-c',
              'while kill -0 "$1" 2>/dev/null; do osascript -e "$2" >> "$3" 2>&1; sleep 0.8; done',
              'asker',
              String(process.pid),
              lists,
              join(out, 'feel-asked.txt'),
            ],
            { stdout: 'inherit', stderr: 'inherit' },
          )
    if (asker !== undefined) {
      Bun.spawnSync(['osascript', '-e', 'tell application "System Events" to launch'])
      await Bun.sleep(4000)
      const said = Bun.spawnSync(['osascript', '-e', lists])
      say(
        `  asked: ${said.stdout.toString().trim()} ${said.stderr.toString().trim()}; the asker is ${asker.exitCode === null ? 'at it' : 'gone'}`,
      )
      await Bun.sleep(3000)
    }
    const measured = async (what: string, movement: string, lasts: number) => {
      const seen: Seen[] = []
      let [cpu, over] = [0, 0]
      for (let n = 0; n < rounds; n++) {
        const [before, from] = [spent(hand), performance.now()]
        seen.push(await act(movement))
        cpu += spent(hand) - before
        over += performance.now() - from
      }
      const frames = seen.reduce((sum, one) => sum + one.frames.length, 0)
      stalled()
      row(what, {
        ...evenness(seen, lasts),
        'frames of the display missed, of 60 a second': Math.max(0, Math.round((rounds * lasts) / FRAME) - frames),
        'CPU, ms': round(cpu / rounds),
        'CPU a frame, ms': round(cpu / Math.max(1, frames)),
        'measured over, ms': round(over / rounds),
      })
      if (app === 'native')
        for (const [name, all] of Object.entries(seen.toSorted((one, other) => gapOf(other) - gapOf(one))[0]?.tried ?? {}))
          say(`    ${name.padEnd(90)} ${JSON.stringify(all)}`)
      if (app === 'native' && process.platform === 'darwin') {
        const into = join(out, `feel-sample-${what.replace(/\W+/g, '-')}.txt`)
        const sampling = Bun.spawn(['sample', String(pid), String(Math.ceil(lasts / 1000)), '1', '-file', into], {
          stdout: 'ignore',
          stderr: 'ignore',
        })
        await Bun.sleep(400)
        await act(movement)
        await sampling.exited
      }
    }
    const still = async (what: string) => {
      const before = spent(hand)
      const seen = await act('watch 5000')
      row(`${what}, nothing asked of it for 5 s`, { 'frames shown': seen.frames.length, 'CPU, ms': round(spent(hand) - before) })
      if (app === 'native') for (const [name, all] of Object.entries(seen.tried ?? {})) say(`    ${name.padEnd(90)} ${JSON.stringify(all)}`)
    }
    /** The window's corner taken by the screen's own pointer and moved in and back, as a person resizes it. */
    const EDGE = `
import ctypes, json, subprocess, sys, time
cg = ctypes.CDLL('/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics')
class Point(ctypes.Structure): _fields_ = [('x', ctypes.c_double), ('y', ctypes.c_double)]
cg.CGEventCreateMouseEvent.restype = ctypes.c_void_p
cg.CGEventCreateMouseEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint32, Point, ctypes.c_uint32]
cg.CGEventPost.argtypes = [ctypes.c_uint32, ctypes.c_void_p]
said = subprocess.run(['osascript', '-l', 'JavaScript', '-', sys.argv[1]], capture_output=True, text=True, input="""
  ObjC.import('CoreGraphics')
  function run([pid]) {
    const all = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, $.kCGNullWindowID)))
    const own = all.filter((one) => one.kCGWindowOwnerPID === Number(pid) && one.kCGWindowLayer === 0).map((one) => one.kCGWindowBounds)
    return JSON.stringify(own.map((at) => [at.X, at.Y, at.Width, at.Height]))
  }""").stdout
x, y, w, h = max(json.loads(said), key=lambda at: at[2] * at[3])
if len(sys.argv) > 2: print(json.dumps([x, y, w, h])); raise SystemExit
def post(kind, px, py): cg.CGEventPost(0, cg.CGEventCreateMouseEvent(None, kind, Point(px, py), 0))
cx, cy = x + w - 2, y + h - 2
post(5, cx, cy); time.sleep(0.4); post(1, cx, cy); time.sleep(0.1)
print('GO', flush=True)
began = time.time()
while (t := (time.time() - began) / 2) < 1:
    way = 1 - abs(2 * t - 1)
    post(6, cx - 110 * way, cy - 40 * way)
    time.sleep(0.008)
post(6, cx, cy); post(2, cx, cy)
`
    if (process.env.ALTHAR_TRIAL_HUNT !== undefined) {
      // The same two movements again and again: how often nothing new shows for most of a second.
      const WHEEL = `
import ctypes, sys, time
cg = ctypes.CDLL('/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics')
class Point(ctypes.Structure): _fields_ = [('x', ctypes.c_double), ('y', ctypes.c_double)]
cg.CGEventCreateMouseEvent.restype = ctypes.c_void_p
cg.CGEventCreateMouseEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint32, Point, ctypes.c_uint32]
cg.CGEventCreateScrollWheelEvent2.restype = ctypes.c_void_p
cg.CGEventCreateScrollWheelEvent2.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_uint32, ctypes.c_int32, ctypes.c_int32, ctypes.c_int32]
cg.CGEventPost.argtypes = [ctypes.c_uint32, ctypes.c_void_p]
cg.CGEventPost(0, cg.CGEventCreateMouseEvent(None, 5, Point(float(sys.argv[1]), float(sys.argv[2])), 0)); time.sleep(0.3)
print('GO', flush=True)
began = time.time()
for n in range(240):
    time.sleep(max(0, began + n / 120 - time.time()))
    cg.CGEventPost(0, cg.CGEventCreateScrollWheelEvent2(None, 0, 1, int(sys.argv[3]) * (1 if n < 120 else -1), 0, 0))
`
      const real = async (dy: number, x: number, y: number) => {
        const hands = Bun.spawn(['python3', '-c', WHEEL, String(x), String(y), String(dy)], { stdout: 'pipe', stderr: 'inherit' })
        await hands.stdout.getReader().read()
        const seen = await act('watch 2000')
        await hands.exited
        return seen
      }
      const where = () => JSON.parse(Bun.spawnSync(['python3', '-c', EDGE, String(pid), 'where']).stdout.toString()) as [number, number, number, number]
      const hunt = async (what: string, movement: string | (() => Promise<Seen>)) => {
        let [frames, long, longest] = [0, 0, 0]
        for (let n = 0; n < 30; n++) {
          const one = typeof movement === 'string' ? await act(movement) : await movement()
          stalled()
          const within = { ...one, frames: one.frames.filter((at) => at <= 2000) }
          frames += within.frames.length
          longest = Math.max(longest, gapOf(within))
          if (gapOf(within) > 300) {
            long++
            say(
              `    HELD ${Math.round(gapOf(within))} ms in round ${n + 1}, the wheel left ${Math.round(Math.max(0, ...(one.late ?? [])))} ms late`,
            )
            if (app === 'native')
              for (const [name, all] of Object.entries(one.tried ?? {}))
                if (name.endsWith('ms')) say(`      ${name.padEnd(60)} ${JSON.stringify(all)}`)
          }
        }
        row(what, { 'frames shown, of 3,600': frames, 'rounds of 30 held over 300 ms': long, 'longest, ms': round(longest) })
      }
      await open({ project })
      await rest()
      await hunt('the board scrolled 30 times', `pan 240 8.333 ${Math.round(width * 0.75)} ${y} 0 12`)
      await open({ thread: thread(long) })
      await rest()
      await hunt('the long thread scrolled 30 times', `pan 240 8.333 ${x} ${y} 0 -20`)
      if (process.platform === 'darwin') {
        const [left, top, w, h] = where()
        await hunt('the long thread by the real wheel 30 times', () => real(20, left + w * 0.6, top + h * 0.5))
        await open({ project })
        await rest()
        await hunt('the board by the real wheel 30 times', () => real(-12, left + w * 0.75, top + h * 0.5))
      }
      return
    }
    const resized = async (what: string) => {
      const seen: Seen[] = []
      const before = spent(hand)
      let least = ''
      for (let n = 0; n < rounds; n++) {
        const hands = Bun.spawn(['python3', '-c', EDGE, String(pid)], { stdout: 'pipe', stderr: 'inherit' })
        const said = hands.stdout.getReader()
        await said.read()
        const watching = act('watch 2000')
        if (n === 0) {
          await Bun.sleep(950)
          least = Bun.spawnSync(['python3', '-c', EDGE, String(pid), 'where'])
            .stdout.toString()
            .trim()
        }
        seen.push(await watching)
        await hands.exited
        await Bun.sleep(1500)
      }
      const frames = seen.reduce((sum, one) => sum + one.frames.length, 0)
      stalled()
      say(`  halfway its window is ${least}`)
      row(what, { ...evenness(seen, 2000), 'CPU a frame, ms': round((spent(hand) - before) / Math.max(1, frames)) })
      if (app === 'native')
        for (const [name, all] of Object.entries(seen.toSorted((one, other) => gapOf(other) - gapOf(one))[0]?.tried ?? {}))
          say(`    ${name.padEnd(90)} ${JSON.stringify(all)}`)
    }
    await open({ thread: thread(GRAPHED) })
    await act('key g')
    await rest()
    await act('wait 3500')
    await hand.driver.shot(join(out, `feel-${app}-graph.png`))
    // Over its first lane of cards.
    await measured('hovering over the graph', `hover ${Math.round(width * 0.25)} 215 ${width - 60} 215 2000`, 2000)
    await measured('panning the graph', `pan 240 8.333 ${x} ${y} 4 2`, 2000)
    await measured('zooming the graph', `zoom 240 8.333 ${x} ${y} 0 1`, 2000)
    await measured('dragging the graph', `drag ${x} ${height - 90} ${x - 260} ${height - 190} 2000`, 2000)
    await hand.driver.shot(join(out, `feel-${app}-graph-after.png`))
    await open({ project })
    await rest()
    await measured('scrolling the board', `pan 240 8.333 ${Math.round(width * 0.75)} ${y} 0 12`, 2000)
    const divider = await at(/^Width of the conversation/)
    await measured('dragging the divider beside the board', `drag ${divider.x} ${divider.y} ${divider.x + 150} ${divider.y} 2000`, 2000)
    await rest()
    await resized('resizing by its corner over the board')
    await click(/^Automations/)
    await rest()
    await hand.driver.shot(join(out, `feel-${app}-automations.png`))
    await still('the automations page')
    await measured('scrolling the automations page', `pan 240 8.333 ${x} ${y} 0 8`, 2000)
    await click(/^Tasks/)
    await open({ thread: thread(long) })
    await rest()
    await measured('scrolling the long thread', `pan 240 8.333 ${x} ${y} 0 -20`, 2000)
    await resized('resizing by its corner over the long thread')
    asker?.kill()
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

const kept = join(out, inside ? 'feel-inside.json' : 'feel.json')
if (!existsSync(program) && values.app.includes('native')) throw new Error(`No native app at ${program}`)
for (const app of values.app.split(',')) await on(app)
const before = existsSync(kept) ? (JSON.parse(readFileSync(kept, 'utf8')) as typeof results) : {}
for (const [what, by] of Object.entries(results)) before[what] = { ...before[what], ...by }
writeFileSync(kept, `${JSON.stringify(before, undefined, 2)}\n`)

say(`\n${''.padEnd(76)}${'electron'.padStart(10)}${'native'.padStart(10)}`)
for (const [what, by] of Object.entries(before))
  for (const figure of Object.keys(by.native ?? by.electron ?? {}))
    say(
      `${`${what}: ${figure}`.padEnd(76)}${String(by.electron?.[figure] ?? '').padStart(10)}${String(by.native?.[figure] ?? '').padStart(10)}`,
    )
screen?.stop()
process.exit(0)
