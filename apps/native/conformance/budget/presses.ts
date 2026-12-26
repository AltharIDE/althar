/*
 * What a frame costs in the native app's window where a person is at work (budget/README.md): how long a press takes to
 * show, how long each frame takes to draw, and the processor's time, on the screens that hold the most: the full model
 * picker open over Settings, idle and with every core busy; Home; a long thread as an answer comes in; a board of many
 * cards as the pointer goes over them; and a busy board beside a long conversation, as keys are pressed over it. Reported beside each other before and after a change, never held to a limit: the
 * specs hold the press (`modelBrowser.spec.ts`).
 *
 *   bun conformance/budget/presses.ts [--only picker,pointer,home,thread,board,busy] [--window 1180x900] [--out <dir>] [--app <program>]
 *
 * On the scenarios' seeded profiles (seed.ts), with the app's build of its driver's hooks. A frame's time is the app's own
 * (`GPUI_MEASUREMENTS`), read from its log. Written to out/budget/presses.json and printed as a table.
 */

import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { availableParallelism } from 'node:os'
import { join, resolve } from 'node:path'
import { parseArgs } from 'node:util'

import { chooseDisplay, displayEnv, onPath, startXvfb, type Xvfb } from '../../../desktop/scripts/display'
import { held } from './memory'
import type { NativeDriver } from './native'
import { scenarioNamed } from './scenarios'

const native = resolve(import.meta.dir, '../..')
const { values } = parseArgs({
  options: {
    only: { type: 'string', default: 'picker,pointer,home,thread,board,busy' },
    window: { type: 'string', default: '1180x900' },
    out: { type: 'string' },
    app: { type: 'string' },
  },
})
const out = resolve(values.out ?? join(native, 'conformance/out/budget'))
const [width = 0, height = 0] = values.window.split('x').map(Number)
const command = [resolve(values.app ?? join(process.env.CARGO_TARGET_DIR ?? join(native, 'target'), 'release', 'althar-native'))]

const say = (what: string) => process.stdout.write(`${what}\n`)
const sleep = (ms: number) => Bun.sleep(ms)

let screen: Xvfb | undefined
process.on('exit', () => screen?.stop())
const display = chooseDisplay(process.platform, process.env, (name) => onPath(name))
if (display.kind === 'fail') throw new Error(display.message)
if (display.kind === 'xvfb') {
  screen = startXvfb(display.program)
  const x = { display: await screen.ready, authority: screen.authority }
  for (const [name, value] of Object.entries(displayEnv(display, process.env, x)))
    if (value === undefined) delete process.env[name]
    else process.env[name] = value
}
process.env.GPUI_MEASUREMENTS = '1'
process.env.ALTHAR_FAKE_LOAD = '0.3'

const { seeded } = await import('./seed')
const { NATIVE_RUNTIME, nativeDriver } = await import('./native')

interface Row {
  readonly what: string
  readonly presses?: { readonly median: number; readonly p95: number }
  readonly frames: { readonly count: number; readonly median: number; readonly p95: number; readonly worst: number }
  readonly cpuMsPerS?: number
  readonly heldMB: number | undefined
}
const rows: Row[] = []

const at = (sorted: ReadonlyArray<number>, share: number) =>
  sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * share))] ?? Number.NaN
const ordered = (all: ReadonlyArray<number>) => all.toSorted((a, b) => a - b)
const round = (ms: number) => Math.round(ms * 10) / 10

/** A duration as Rust prints one, in ms. */
const ms = (said: string) => {
  const [, figure = '', unit = ''] = /^([\d.]+)(ns|µs|ms|s)$/.exec(said) ?? []
  return Number(figure) * ({ ns: 1e-6, µs: 1e-3, ms: 1, s: 1000 }[unit] ?? Number.NaN)
}

interface Part {
  readonly label?: string | null
  readonly role?: string
  readonly visible?: boolean
  readonly bounds: { readonly x: number; readonly y: number; readonly width: number; readonly height: number }
}

/** The app on one scenario's profile, and what is measured of it. */
const on = async (scenario: string, take: (app: NativeDriver, tools: ReturnType<typeof toolsOf>) => Promise<void>) => {
  const seed = scenarioNamed(scenario)
  if (seed === undefined) throw new Error(`No scenario ${scenario}`)
  const facts = await seeded(seed, out, false)
  const log = join(out, `presses-${scenario}.log`)
  const app = nativeDriver(facts, { width, height }, { command, runtime: NATIVE_RUNTIME, log })
  try {
    await app.launch()
    await app.ask('motion full')
    await app.ask('activate')
    // What the runtime reads as it starts, and the window hears of, is over.
    await sleep(8000)
    await take(app, toolsOf(app, log))
  } finally {
    await app.close()
  }
}

/** The app's window on the display. */
const xWindow = (app: NativeDriver) =>
  execFileSync('xdotool', ['search', '--onlyvisible', '--pid', String(app.root())], { encoding: 'utf8', env: process.env })
    .trim()
    .split('\n')[0]

const toolsOf = (app: NativeDriver, log: string) => {
  const drawnSince = (from: number) =>
    [
      ...readFileSync(log)
        .subarray(from)
        .toString()
        .matchAll(/frame duration: (\S+)/g),
    ].map(([, said = '']) => ms(said))
  /** Says a row of what `act` took: the frames drawn meanwhile, and the presses it timed. */
  /**
   * Presses made by the pointer itself, in the window on the display, where `at` says for each: from the button's event to
   * the frame that shows what it did in the system's hands, by the engine's own clock (`Took::Press`).
   */
  const real = (times: number, at: (press: number) => Promise<string>, then?: () => Promise<unknown>) => async () => {
    const took: number[] = []
    const shown = xWindow(app)
    if (shown === undefined) throw new Error('The window isn’t on the display')
    execFileSync('xdotool', ['windowmove', shown, '0', '0'], { env: process.env })
    await sleep(300)
    for (let i = 0; i < times; i++) {
      const [x = '', y = ''] = (await at(i)).split(' ')
      execFileSync('xdotool', ['mousemove', x, y], { env: process.env })
      await sleep(600)
      await app.ask('presses')
      execFileSync('xdotool', ['click', '1'], { env: process.env })
      await sleep(700)
      const { presses } = (await app.ask('presses')) as unknown as { presses: ReadonlyArray<{ event: string; ms: number }> }
      const up = presses.findLast((press) => press.event === 'pointerup')
      if (up === undefined) throw new Error('The window heard no press of the pointer')
      took.push(up.ms)
      await then?.()
    }
    return took
  }
  /**
   * Keys pressed on the display, each timed as `real` times the pointer's; `before` is pressed untimed between them, or
   * first, before each, where `first` says.
   */
  const keys =
    (times: number, key: (press: number) => string, before?: string, first = false) =>
    async () => {
      const press = async (one: string) => {
        execFileSync('xdotool', ['key', one], { env: process.env })
        await sleep(900)
      }
      const took: number[] = []
      for (let i = 0; i < times; i++) {
        if (first && before !== undefined) await press(before)
        await app.ask('presses')
        await press(key(i))
        const { presses } = (await app.ask('presses')) as unknown as { presses: ReadonlyArray<{ event: string; ms: number }> }
        const down = presses.filter((one) => one.event === 'keydown').map((one) => one.ms)
        if (down.length === 0) throw new Error(`The window heard no ${key(i)}`)
        took.push(Math.max(...down))
        if (!first && before !== undefined) await press(before)
      }
      return took
    }
  const row = async (what: string, act: () => Promise<ReadonlyArray<number> | undefined>, seconds?: number) => {
    const from = statSync(log).size
    const presses = await act()
    await sleep(100)
    const frames = ordered(drawnSince(from))
    const idle = seconds === undefined ? undefined : await app.ask(`idle ${seconds * 1000}`)
    const one: Row = {
      what,
      ...(presses === undefined ? {} : { presses: { median: round(at(ordered(presses), 0.5)), p95: round(at(ordered(presses), 0.95)) } }),
      frames: { count: frames.length, median: round(at(frames, 0.5)), p95: round(at(frames, 0.95)), worst: round(at(frames, 1)) },
      ...(idle === undefined ? {} : { cpuMsPerS: round(Number(idle.cpuMs) / (seconds ?? 1)) }),
      heldMB: held(app.root())?.mb,
    }
    rows.push(one)
    const press = one.presses === undefined ? '' : `press ${one.presses.median} ms (p95 ${one.presses.p95})`
    const cpu = one.cpuMsPerS === undefined ? '' : `at rest ${one.cpuMsPerS} ms cpu/s`
    say(
      `${what.padEnd(46)} ${press.padEnd(28)} frame ${String(one.frames.median).padStart(5)} ms (p95 ${one.frames.p95}, worst ${one.frames.worst}, of ${one.frames.count})  ${cpu}  ${Math.round(one.heldMB ?? 0)} MB`,
    )
  }
  const parts = async () => ((await app.ask('tree')) as unknown as { elements: ReadonlyArray<Part> }).elements
  const middle = ({ bounds }: Part) => `${bounds.x + bounds.width / 2} ${bounds.y + bounds.height / 2}`
  /** The parts whose label is, once one is there. */
  const found = async (label: RegExp, role?: string) => {
    for (let tries = 0; ; tries++) {
      const all = (await parts()).filter(
        (part) => label.test(part.label ?? '') && part.visible !== false && (role === undefined || part.role === role),
      )
      if (all.length > 0) return all
      if (tries > 30) {
        await app.shot(join(out, 'presses-lost.png')).catch(() => undefined)
        throw new Error(`Nothing says ${label}, among ${(await parts()).map((part) => part.label).join(', ')}`)
      }
      await sleep(100)
    }
  }
  /** Clicks the `nth` part whose label is, brought into view first where it is past the window's foot. */
  const click = async (label: RegExp, nth = 0) => {
    for (let tries = 0; ; tries++) {
      const one = (await parts()).filter((part) => label.test(part.label ?? '')).at(nth)
      if (one !== undefined) {
        const y = one.bounds.y + one.bounds.height / 2
        if (one.visible !== false && y > 60 && y < height - 20) {
          await app.ask(`click ${middle(one)}`)
          await sleep(400)
          return
        }
        await app.ask(`scroll ${width * 0.6} ${height / 2} 0 ${height / 2 - y} pixels`)
      }
      if (tries > 30) {
        await app.shot(join(out, 'presses-lost.png')).catch(() => undefined)
        throw new Error(`Nothing says ${label}, among ${(await parts()).map((part) => part.label).join(', ')}`)
      }
      await sleep(150)
    }
  }
  return { row, real, keys, parts, found, click, middle }
}

const only = values.only.split(',')

/** Keeps every core busy while `act` runs. */
const loaded = async (act: () => Promise<void>) => {
  const busy = Array.from({ length: availableParallelism() }, () => Bun.spawn(['node', '-e', 'for (;;) {}']))
  await sleep(500)
  try {
    await act()
  } finally {
    for (const one of busy) one.kill()
  }
}

try {
  mkdirSync(out, { recursive: true })
  if (!existsSync(command[0] ?? '')) throw new Error(`No native app at ${command[0]}`)
  for (const by of ['picker', 'pointer'].filter((one) => only.includes(one)))
    await on('ten-tasks', async (app, { row, real, found, click, middle }) => {
      await app.ask('open settings tasks')
      await sleep(1000)
      await click(/^Tune$/, 4)
      await click(/^Choose a model$/)
      await click(/^Lead: /)
      await click(/^All models/)
      const [first] = await found(/^Don’t use /)
      if (first === undefined) return
      const name = first.label ?? ''
      const press = (times: number) => async () => {
        const took: number[] = []
        const at: string[] = []
        for (let i = 0; i < times; i++) {
          await app.ask(`timed ${name}`)
          await app.ask(`click ${i === 0 ? middle(first) : at[(i - 1) % 2]}`)
          let ms: unknown = null
          for (let tries = 0; ms === null && tries < 100; tries++) {
            await sleep(20)
            ms = (await app.ask('took')).ms
          }
          took.push(Number(ms))
          await sleep(150)
          // Off, its row goes below the ones in use: the next press is of where it is now, read once, in frames of its own.
          if (i < 2) {
            const [again] = await found(new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}$`))
            if (again !== undefined) at[i] = middle(again)
            await sleep(150)
          }
        }
        return took
      }
      if (by === 'picker') {
        await row('Model picker over Settings, pressed', press(20))
        await loaded(() => row('The same, every core busy', press(20)))
        return
      }
      const at = async () => middle((await found(new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}$`)))[0] as Part)
      await row('Model picker, pressed by the pointer itself', real(12, at))
      await loaded(() => row('The same, every core busy', real(12, at)))
      await row('The pointer over its rows', async () => {
        for (let i = 0; i < 60; i++) {
          await app.ask(`move ${first.bounds.x - 200} ${300 + (i % 12) * 34}`)
          await sleep(30)
        }
        return undefined
      })
    })
  if (only.includes('home'))
    await on('ten-tasks', async (app, { row, found, middle }) => {
      await app.ask('open home')
      await sleep(6000)
      const [field] = await found(/^Ask anything$/)
      if (field !== undefined) await app.ask(`click ${middle(field)}`)
      await sleep(1000)
      await row(
        'Home, typed in',
        async () => {
          for (let i = 0; i < 40; i++) {
            await app.ask(`key ${'abcdefgh'[i % 8]}`)
            await sleep(40)
          }
          for (let i = 0; i < 40; i++) await app.ask('key backspace')
          await app.ask('blur')
          await sleep(4000)
          return undefined
        },
        10,
      )
    })
  if (only.includes('busy'))
    await on('board-200', async (app, { row, real, keys, found, middle }) => {
      const { projects } = JSON.parse(readFileSync(join(out, 'seeds', 'board-200.json'), 'utf8')) as {
        projects: ReadonlyArray<{ id: string }>
      }
      await app.ask(`open project ${projects[0]?.id}`)
      await sleep(6000)
      await row(
        'A board of 200 cards, ⌘K opens the finder',
        keys(8, () => 'ctrl+k', 'Escape'),
      )
      await row(
        'The same, Escape shuts it',
        keys(8, () => 'Escape', 'ctrl+k', true),
      )
      const [field] = await found(/^Tell the coordinator something$/)
      if (field === undefined) throw new Error('No composer beside the board')
      await app.ask(`click ${middle(field)}`)
      await sleep(1000)
      await row(
        'The same, a letter typed to its coordinator',
        keys(20, (i) => 'abcdefgh'[i % 8] ?? 'a'),
      )
      const tab = async (label: RegExp) => middle((await found(label, 'button'))[0] as Part)
      const away = async () => await app.ask(`click ${await tab(/^Home/)}`)
      await away()
      await row(
        'The same, come back to from Home',
        real(6, () => tab(/^kestrel/), away),
      )
    })
  if (only.includes('thread'))
    await on('thread-282', async (app, { row, found, middle }) => {
      const { tasks } = JSON.parse(readFileSync(join(out, 'seeds', 'thread-282.json'), 'utf8')) as {
        tasks: ReadonlyArray<{ threadId: string }>
      }
      await app.ask(`open thread ${tasks[0]?.threadId}`)
      await app.ask('thread end')
      await sleep(3000)
      const [field] = await found(/^Tell /)
      if (field === undefined) return
      await app.ask(`click ${middle(field)}`)
      const words = Array.from({ length: 12 }, (_, i) => `Sentence ${i} says a little more about the change to the checkout and why.`).join(
        ' ',
      )
      await app.ask(`type ${words}`)
      await sleep(500)
      await row('A long thread, a message sent and answered', async () => {
        await app.ask('key enter')
        await sleep(9000)
        return undefined
      })
      // As fast as an agent writes.
      await row('A long thread, words coming in', async () => {
        await app.ask('say 160 50')
        return undefined
      })
      await row('A long thread, typed in', async () => {
        for (let i = 0; i < 40; i++) {
          await app.ask(`key ${'abcdefgh'[i % 8]}`)
          await sleep(40)
        }
        return undefined
      })
      await row('A long thread, scrolled', async () => {
        for (let i = 0; i < 60; i++) {
          await app.ask(`scroll ${width * 0.6} ${height / 2} 0 ${i < 30 ? 60 : -60} pixels`)
          await sleep(30)
        }
        return undefined
      })
    })
  if (only.includes('board'))
    await on('board-1200', async (app, { row, real, found, middle }) => {
      const { projects } = JSON.parse(readFileSync(join(out, 'seeds', 'board-1200.json'), 'utf8')) as {
        projects: ReadonlyArray<{ id: string }>
      }
      await app.ask(`open project ${projects[0]?.id}`)
      await sleep(3000)
      await app.shot(join(out, 'presses-board.png')).catch(() => undefined)
      await row(
        'A board of many cards, the pointer over them',
        async () => {
          for (let i = 0; i < 80; i++) {
            await app.ask(`move ${width - 80 - (i % 5) * 60} ${140 + (i % 16) * 44}`)
            await sleep(30)
          }
          return undefined
        },
        5,
      )
      // Between two projects' tabs, and into a card's task and back.
      const button = async (label: RegExp) => middle((await found(label, 'button'))[0] as Part)
      await row(
        'A tab, pressed by the pointer itself',
        real(12, (press) => button(press % 2 === 0 ? /^Project 13$/ : /^Project 1$/)),
      )
      await row(
        'A card of the board, pressed so',
        real(
          8,
          () => button(/^Task 40$/),
          async () => {
            await app.ask(`open project ${projects[0]?.id}`)
            await sleep(500)
          },
        ),
      )
    })
} finally {
  screen?.stop()
  screen = undefined
  writeFileSync(join(out, 'presses.json'), `${JSON.stringify({ platform: process.platform, rows }, undefined, 2)}\n`)
}
