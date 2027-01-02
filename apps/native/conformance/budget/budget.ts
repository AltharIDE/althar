/*
 * C4's memory budget (docs/plans/native.md, "C4. Budgets"; budget/README.md). For each scenario named (scenarios.ts):
 * its profile, seeded as the desktop's end-to-end specs seed theirs (seed.ts); the app under test launched on it once
 * to warm V8's compile cache and, on Linux, Mesa's shaders, as a person's launches are after the first of a version, and
 * brought to the scenario's screen, its memory there said beside the rest and held to nothing (`first`); the profile put
 * back with those caches kept; then launched again and brought to the scenario's screen (electron.ts, native.ts); and the window side's
 * memory sampled once the screen has settled, and again after the scenario's interaction where it has one (memory.ts):
 * on Linux each page its processes map counted once among them and divided with none outside (`alone`, which the budget
 * holds to), beside PSS and its parts and USS, each process's share by its role, the runtime left out, and the window
 * and the runtime together. Each run is written to out/budget/<scenario>/<app>.json and printed as a table; --compare
 * holds the native app's results beside Electron's to the budget, and exits non-zero where one fails, or can't be
 * compared (result.ts).
 *
 *   bun conformance/budget/budget.ts <scenario…|all> [--app electron|native] [--window 1100x800] [--settle 45]
 *     [--samples 5] [--every 5] [--wait 600] [--reseed] [--build] [--shots] [--undriven] [--cold] [--runtime <regex>]
 *     [--node <path>] [--out <dir>] [--maps] [-- <the native app's command…>]
 *   bun conformance/budget/budget.ts --compare [<scenario…>] [--out <dir>]
 *   bun conformance/budget/budget.ts --list
 *
 * --settle is the seconds the screen is left before its first sample, --samples how many are taken a phase and --every
 * the seconds between them: Electron's processes collect their garbage some 10 to 35 s after the screen goes still,
 * so the samples start after that. PSS shares a page among all who map it, so another program running the app's own
 * executable (another agent's end-to-end run, from the same build) makes it read low: a phase waits up to --wait
 * seconds for there to be none, and the result says where there was one all the same. --reseed seeds the profiles again rather than putting back the kept ones; --build builds
 * the desktop app first, as `bun run test:e2e` does; --shots saves what the window shows after each phase beside the
 * result, and --maps, on Linux, the kernel's list of what the app's first process has mapped, for kinds.ts to say by kind.
 * --cold skips the warm launch and launches with neither cache, as the first launch of a version.
 * The native app's command is, unless given, `althar-native` in Cargo's folder of what ships, `dist` (CARGO_TARGET_DIR, or
 * apps/native/target); --runtime picks its runtime by its command line, and --node gives it the Node to run its runtime
 * on (`ALTHAR_NODE`). --undriven measures the native app's window as it opens where its driver can't take the
 * scenario's steps yet, and says so.
 *
 * On Linux it runs on an Xvfb display of its own that no one sees, as the end-to-end run does (apps/desktop/scripts/
 * display.ts), drawing in software. It runs one app at a time, and stops what it started as it ends, however it ends.
 */

import { execFileSync, spawnSync } from 'node:child_process'
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, statSync } from 'node:fs'
import { cpus, release, tmpdir, totalmem } from 'node:os'
import { join, resolve } from 'node:path'
import { parseArgs } from 'node:util'

import { heldBy } from '../../scripts/order/holds'
import { chooseDisplay, displayEnv, onPath, startXvfb, type Xvfb } from '../../../desktop/scripts/display'
import { type Driver, isCannotTake } from './driver'
import { foreign, MEASURE, sample, type Sample } from './memory'
import { NATIVE_RUNTIME } from './native'
import {
  type App,
  columns,
  compare,
  type Phase,
  readResult,
  type Result,
  summarise,
  table,
  VERDICT_HEAD,
  VERDICT_WORDS,
  writeResult,
} from './result'
import { type Scenario, SCENARIOS, scenarioNamed } from './scenarios'

const native = resolve(import.meta.dir, '../..')
const repository = resolve(native, '../..')
const desktop = join(repository, 'apps/desktop')

const say = (what: string) => process.stdout.write(`${what}\n`)
const warn = (what: string) => process.stderr.write(`${what}\n`)

const dashes = process.argv.indexOf('--', 2)
const { values, positionals } = parseArgs({
  args: process.argv.slice(2, dashes === -1 ? undefined : dashes),
  allowPositionals: true,
  options: {
    app: { type: 'string', default: 'electron' },
    window: { type: 'string', default: '1100x800' },
    settle: { type: 'string', default: '45' },
    samples: { type: 'string', default: '5' },
    every: { type: 'string', default: '5' },
    wait: { type: 'string', default: '600' },
    reseed: { type: 'boolean', default: false },
    build: { type: 'boolean', default: false },
    shots: { type: 'boolean', default: false },
    undriven: { type: 'boolean', default: false },
    cold: { type: 'boolean', default: false },
    runtime: { type: 'string' },
    node: { type: 'string' },
    out: { type: 'string' },
    compare: { type: 'boolean', default: false },
    list: { type: 'boolean', default: false },
    maps: { type: 'boolean', default: false },
  },
})
const out = resolve(values.out ?? join(native, 'conformance/out/budget'))

const named = (names: ReadonlyArray<string>): ReadonlyArray<Scenario> => {
  if (names.length === 0 || names.includes('all')) return SCENARIOS
  return names.map((name) => {
    const found = scenarioNamed(name)
    if (found === undefined) fail(`No scenario ${name}: ${SCENARIOS.map((one) => one.name).join(', ')}, or all`)
    return found
  })
}

if (values.list) {
  for (const one of SCENARIOS) say(`${one.name.padEnd(12)}  ${one.what}`)
  process.exit(0)
}

if (values.compare) {
  const verdicts = named(positionals).map((one) =>
    compare(one.name, readResult(out, one.name, 'electron'), readResult(out, one.name, 'native')),
  )
  const rows = verdicts.flatMap((one) => one.rows)
  if (rows.length > 0) say(columns([VERDICT_HEAD, ...rows], VERDICT_WORDS).join('\n'))
  for (const beside of verdicts.flatMap((one) => one.beside)) say(beside)
  for (const problem of verdicts.flatMap((one) => one.problems)) say(`FAIL ${problem}`)
  process.exit(verdicts.every((one) => one.passed) ? 0 : 1)
}

const app: App =
  values.app === 'native' ? 'native' : values.app === 'electron' ? 'electron' : fail(`--app is electron or native, not ${values.app}`)
const [width, height] = values.window.split('x').map(Number)
if (width === undefined || height === undefined || !(width > 0 && height > 0)) fail(`--window is <width>x<height>, not ${values.window}`)
const size = { width: width ?? 0, height: height ?? 0 }
/** A number of the options', at least `least`. */
const number = (name: 'settle' | 'samples' | 'every' | 'wait', least: number) => {
  const value = Number(values[name])
  return Number.isFinite(value) && value >= least ? value : fail(`--${name} is a number, at least ${least}, not ${values[name]}`)
}
const settle = number('settle', 0)
const count = Math.round(number('samples', 1))
const every = number('every', 0)
const wait = number('wait', 0)
const command =
  dashes === -1
    ? [
        join(
          process.env.CARGO_TARGET_DIR ?? join(native, 'target'),
          'dist',
          process.platform === 'win32' ? 'althar-native.exe' : 'althar-native',
        ),
      ]
    : process.argv.slice(dashes + 1)
const scenarios = named(positionals)

function fail(why: string): never {
  warn(why)
  process.exit(2)
}

/* What runs, and what it ran on. */

if (app === 'electron' && values.build) {
  say('Building the desktop app, as the end-to-end run does…')
  if (spawnSync('bun', ['run', 'build'], { cwd: desktop, stdio: 'inherit' }).status !== 0) fail('The desktop app didn’t build')
}
const built = app === 'electron' ? [join(desktop, 'dist/main/main.js'), join(desktop, 'dist/runtime/runtime.js')] : command.slice(0, 1)
for (const path of built)
  if (!existsSync(path)) fail(app === 'electron' ? `No ${path}: build the desktop app (--build)` : `No native app at ${path}`)
/** What runs, as it is when a run starts: others may build the desktop app again between runs. */
const build = () => ({
  path: app === 'electron' ? join(desktop, 'dist') : (command[0] ?? ''),
  madeAt: new Date(Math.max(...built.map((path) => statSync(path).mtimeMs))).toISOString(),
  command: app === 'electron' ? ['electron', desktop] : command,
})

const git = (...args: ReadonlyArray<string>) => execFileSync('git', ['-C', repository, ...args], { encoding: 'utf8' }).trim()
const commit = git('rev-parse', 'HEAD')
const dirty = git('status', '--porcelain', '--untracked-files=no') !== ''

/* A display of its own: Xvfb on Linux, as the end-to-end run's. The specs' helpers read it as they load, so they load after. */

let screen: Xvfb | undefined
let driver: Driver | undefined
let shown = 'the computer’s own'

const runWith = (next: Readonly<Record<string, string | undefined>>) => {
  for (const name of Object.keys(process.env)) if (!(name in next)) delete process.env[name]
  for (const [name, value] of Object.entries(next))
    if (value === undefined) delete process.env[name]
    else process.env[name] = value
}

const stop = async () => {
  const going = driver
  driver = undefined
  await going?.close().catch((error: unknown) => warn(`Closing the app: ${String(error)}`))
  screen?.stop()
  screen = undefined
}
process.on('exit', () => screen?.stop())
for (const signal of ['SIGINT', 'SIGTERM'] as const)
  process.on(signal, () => {
    void stop().finally(() => process.exit(130))
  })

const display = chooseDisplay(process.platform, process.env, (program) => onPath(program))
if (display.kind === 'fail') fail(display.message)
if (display.kind === 'xvfb') {
  screen = startXvfb(display.program)
  const x = { display: await screen.ready, authority: screen.authority }
  runWith(displayEnv(display, process.env, x))
  shown = `Xvfb ${x.display} at 1280×1024×24, drawn in software`
} else if (display.kind === 'headless') {
  runWith(displayEnv(display, process.env))
  shown = 'Chromium’s headless display, drawn in software'
}

const { seeded } = await import('./seed')
const { electronDriver } = await import('./electron')
const { nativeDriver } = await import('./native')

/* Each scenario in turn. */

/** Where V8 keeps its compiled code in a profile: the runtime's, and Electron's main process's (startup/compileCache.ts). */
const compiledIn = (home: string) => join(home, 'profile', 'window', 'compile-cache')

/** Whether Mesa kept a shader in its folder: more than the index and the marker it makes as it starts. */
const keptIn = (shaders: string) =>
  readdirSync(shaders, { recursive: true, withFileTypes: true }).some((one) => one.isFile() && !['index', 'marker'].includes(one.name))

/** How long a warm launch stays open once ready: the runtime writes its compiled code 5 s after it opens (runtime.ts). */
const WARM_FOR = 8_000

/**
 * A phase: the screen left to settle, and until no program outside the app runs its executable (memory.ts), or for
 * --wait seconds at most; then its samples, each with what the app says its processes are as it is taken.
 */
const phase = async (name: string, on: Driver, taken = count, settling = settle * 1000): Promise<Phase> => {
  await Bun.sleep(settling)
  const others = foreign(on.root())
  if (others > 0) {
    warn(`Waiting up to ${wait} s for ${others} processes outside the app running its executable to end…`)
    for (const end = Date.now() + wait * 1000; foreign(on.root()) > 0 && Date.now() < end;) await Bun.sleep(2000)
  }
  const samples: Sample[] = []
  const first = performance.now()
  for (let i = 0; i < taken; i++) {
    if (i > 0) await Bun.sleep(every * 1000)
    const roles = await on.roles()
    samples.push(sample(on.root(), on.runtime, roles, (performance.now() - first) / 1000))
  }
  return summarise(name, samples)
}

/** Keeps what the app's first process has mapped as a phase ends, for kinds.ts to read. */
const keepMaps = (folder: string, name: string, on: Driver) => {
  if (values.maps && process.platform === 'linux') copyFileSync(`/proc/${on.root()}/smaps`, join(folder, `${app}-${name}.smaps`))
}

const run = async (scenario: Scenario) => {
  const startedAt = new Date().toISOString()
  const ran = build()
  const facts = await seeded(scenario, out, values.reseed)
  const folder = join(out, scenario.name)
  mkdirSync(folder, { recursive: true })
  rmSync(join(folder, `${app}-failed.png`), { force: true })
  const driverOf = (log: string) =>
    app === 'electron'
      ? electronDriver(facts, size)
      : nativeDriver(facts, size, {
          command,
          runtime: values.runtime === undefined ? NATIVE_RUNTIME : new RegExp(values.runtime),
          log: join(folder, log),
          ...(values.node === undefined ? {} : { node: values.node }),
        })
  // Mesa's, which is in the home otherwise and would go back with it: a folder of the run's own for both launches.
  const shaders = process.platform === 'linux' ? mkdtempSync(join(tmpdir(), 'althar-shaders-')) : undefined
  if (shaders !== undefined) process.env.MESA_SHADER_CACHE_DIR = shaders
  // The seed's own compile cache is Electron's, from when it was seeded: none is kept, and each app makes its own.
  rmSync(compiledIn(facts.home), { recursive: true, force: true })
  const notes: string[] =
    app === 'electron'
      ? ['Launched as the end-to-end specs launch it, through Playwright: its main process carries Playwright’s loader and an inspector.']
      : []
  const timings: Record<string, number> = {}
  const phases: Phase[] = []
  let driven = true
  /** Takes steps, or, where the app's driver can't yet and the run allows it, says so and goes on. */
  const taking = async (on: Driver, steps: Scenario['screen']) => {
    try {
      return await on.take(steps)
    } catch (error) {
      if (!isCannotTake(error)) throw error
      if (!values.undriven) throw new Error(`${error.message}. --undriven measures the window as it opens, and says so.`)
      driven = false
      notes.push(`${error.message}: measured as it was.`)
      return undefined
    }
  }
  let first: Phase | undefined
  if (!values.cold) {
    say('Launching once to warm the caches…')
    const warming = driverOf('native-warm.log')
    driver = warming
    try {
      await warming.launch()
      await taking(warming, scenario.screen)
      first = await phase('first', warming, 1, Math.max(settle * 1000, WARM_FOR))
    } finally {
      driver = undefined
      await warming.close()
    }
    if (app === 'native' && shaders !== undefined && !keptIn(shaders))
      throw new Error(`Mesa kept no shaders in ${shaders} from the first launch, so the next would be measured compiling them again`)
    const compiled = mkdtempSync(join(tmpdir(), 'althar-compiled-'))
    try {
      if (existsSync(compiledIn(facts.home))) cpSync(compiledIn(facts.home), compiled, { recursive: true })
      await seeded(scenario, out, false)
      rmSync(compiledIn(facts.home), { recursive: true, force: true })
      cpSync(compiled, compiledIn(facts.home), { recursive: true })
    } finally {
      rmSync(compiled, { recursive: true, force: true })
    }
  }
  const on = driverOf('native.log')
  driver = on
  let engine: Awaited<ReturnType<Driver['engine']>> = undefined
  try {
    const launched = await on.launch()
    if (launched.window === undefined) notes.push('The app didn’t say when its first frame was drawn.')
    if (launched.ready === undefined) notes.push('The app didn’t say when its first screen showed as itself.')
    Object.assign(timings, launched)
    engine = await on.engine()
    const reached = await taking(on, scenario.screen)
    if (reached !== undefined) timings.screen = reached
    phases.push(await phase('settled', on))
    keepMaps(folder, 'settled', on)
    if (values.shots) await on.shot(join(folder, `${app}-settled.png`))
    if (scenario.interaction !== undefined && driven) {
      const took = await taking(on, scenario.interaction.steps)
      if (took !== undefined) {
        timings[scenario.interaction.name] = took
        phases.push(await phase(scenario.interaction.name, on))
        keepMaps(folder, scenario.interaction.name, on)
        if (values.shots) await on.shot(join(folder, `${app}-${scenario.interaction.name}.png`))
      }
    }
  } catch (error) {
    // What the window showed as it failed, for whoever finds out why.
    await on.shot(join(folder, `${app}-failed.png`)).catch(() => undefined)
    throw error
  } finally {
    driver = undefined
    await on.close()
    if (shaders !== undefined) rmSync(shaders, { recursive: true, force: true })
  }
  const sharing = Math.max(0, ...phases.map((one) => one.foreign))
  if (sharing > 0)
    notes.push(
      `Up to ${sharing} processes outside the app ran its executable while it was sampled: PSS shares its file pages with them, so the file part reads low.`,
    )
  const order = app === 'native' && command[0] !== undefined ? heldBy(command[0]) : undefined
  const result: Result = {
    scenario: scenario.name,
    what: scenario.what,
    app,
    commit,
    dirty,
    build: ran,
    ...(engine === undefined ? {} : { runtime: engine }),
    compileCache: values.cold ? 'cold' : 'warm',
    machine: {
      platform: process.platform,
      release: release(),
      cpus: cpus().length,
      memoryMb: Math.round(totalmem() / 1024 / 1024),
      kind: [cpus()[0]?.model.trim(), process.env.ImageOS, process.env.ImageVersion].filter(Boolean).join(', '),
      display: shown,
    },
    measure: MEASURE,
    unit: 'MiB',
    window: size,
    sampling: { settleSeconds: settle, samples: count, everySeconds: every },
    seed: {
      version: facts.version,
      seededAt: facts.seededAt,
      tasks: facts.tasks.length,
      items: facts.tasks.reduce((sum, one) => sum + one.items, 0),
    },
    timings: Object.fromEntries(Object.entries(timings).map(([name, ms]) => [name, Math.round(ms)])),
    phases,
    ...(first === undefined ? {} : { first }),
    startedAt,
    driven,
    ...(order === undefined ? {} : { order }),
    notes,
  }
  say(table(result))
  say(`→ ${writeResult(out, result)}\n`)
}

try {
  for (const scenario of scenarios) {
    say(`== ${scenario.name} on ${app}: ${scenario.what}`)
    await run(scenario)
  }
} catch (error) {
  warn(error instanceof Error ? (error.stack ?? error.message) : String(error))
  process.exitCode = 1
} finally {
  await stop()
}
