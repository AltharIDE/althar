/*
 * What the native app's window draws while nothing is asked of it, held to a budget (budget/README.md): its views drawn
 * anew, the frames it shows and the processor's time over a few idle seconds, on each screen, with work running in
 * view, and with the window put away. A screen where nothing moves draws nothing. What moves for as long as work runs is
 * moved by the scene alone, its views drawn once (crates/kit/src/foundations/looped.rs), 60 frames a second at most. A
 * window no one can see shows none.
 *
 *   bun conformance/budget/frames.ts [--window 1100x800] [--for 10] [--only standing] [--node <path>] [--out <dir>] [-- <command…>]
 *
 * `--only standing` counts what stands open over a screen or beside it alone, by the same budget, and passes or fails by it.
 *
 * On `ten-tasks`' seeded profile (seed.ts), with the app's build of its driver's hooks (crates/app/src/hooks.rs). Written to
 * out/budget/frames.json and printed as a table; it exits non-zero where something is past its budget.
 */

import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, join, resolve } from 'node:path'
import { parseArgs } from 'node:util'

import { chooseDisplay, displayEnv, onPath, startXvfb, type Xvfb } from '../../../desktop/scripts/display'
import type { NativeDriver } from './native'
import type { Facts } from './seed'
import { scenarioNamed } from './scenarios'

/** What it may cost a second: its views drawn anew, the frames it shows, and the processor's time, in ms. */
interface Allowed {
  readonly drawn: number
  readonly shown: number
  readonly cpu: number
  /** The least it shows: what moves is seen moving. */
  readonly moves?: number
}

/** Nothing moves: a frame now and then, as what is on show is told of a change. */
const STILL: Allowed = { drawn: 1, shown: 1, cpu: 30 }
/**
 * Work runs: its views aren't drawn for it. A frame costs a little of the processor where a graphics card draws it; Linux's
 * and Windows' runners have none, and there it draws every pixel itself, 9 frames a second.
 */
const RUNNING: Allowed = { drawn: 1, shown: 62, moves: 5, cpu: process.platform === 'darwin' ? 250 : 1000 }
/**
 * Home's light drifts while its window is the active one, and rests otherwise, as the runners' mostly is: the scene moves it,
 * and its views stay as drawn. The light asks for 60 frames a second, as an idea does that turns there, a second and a half of
 * every 24. The owner wants both as they look.
 */
const DRIFTING: Allowed = { drawn: 1, shown: 62, cpu: process.platform === 'darwin' ? 100 : 500 }
/** The same where a run's window has to be made the active one, on Linux, whose runner draws every pixel itself. */
const IN_FRONT: Allowed = { ...DRIFTING, cpu: 1000 }
/** A computer's meters ease to each reading of what it is at, two in three seconds, a few frames each. */
const READING: Allowed = { drawn: 16, shown: 16, cpu: 250 }
/** A field's caret blinks, from three seconds after a word is typed until it comes to rest: twice a second, and nothing else. */
const BLINKING: Allowed = { drawn: 3, shown: 3, moves: 1, cpu: process.platform === 'darwin' ? 100 : 250 }
/** No one can see it. */
const HIDDEN: Allowed = { drawn: 1, shown: 0.2, cpu: 30 }

interface Row {
  readonly screen: string
  readonly drawn: number
  readonly shown: number
  readonly cpu: number
  readonly allowed: Allowed
}

const native = resolve(import.meta.dir, '../..')
const dashes = process.argv.indexOf('--', 2)
const { values } = parseArgs({
  args: process.argv.slice(2, dashes === -1 ? undefined : dashes),
  options: {
    window: { type: 'string', default: '1100x800' },
    for: { type: 'string', default: '10' },
    node: { type: 'string' },
    only: { type: 'string' },
    out: { type: 'string' },
  },
})
const out = resolve(values.out ?? join(native, 'conformance/out/budget'))
const idle = Number(values.for)
/** What stands open alone: the rest is neither counted nor asked of the run. */
const standingOnly = values.only === 'standing'
const [width = 0, height = 0] = values.window.split('x').map(Number)
const program = process.platform === 'win32' ? 'althar-native.exe' : 'althar-native'
const command =
  dashes === -1 ? [join(process.env.CARGO_TARGET_DIR ?? join(native, 'target'), 'dist', program)] : process.argv.slice(dashes + 1)

const say = (what: string) => process.stdout.write(`${what}\n`)

let screen: Xvfb | undefined
let driver: NativeDriver | undefined
const stop = async () => {
  const going = driver
  driver = undefined
  await going?.close()
  screen?.stop()
  screen = undefined
}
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

const { seeded } = await import('./seed')
const { NATIVE_RUNTIME, nativeDriver } = await import('./native')

const rows: Row[] = []
/** How many places said something changed as they were drawn. */
let changedAsDrawn = 0

// The load meter reads a computer always as busy: what a runner does beside the app would move it, and is no part of what a
// screen that stands still costs.
process.env.ALTHAR_FAKE_LOAD = '0.3'

/** What is asked of the app, written as it goes and beside the table: where a run stops short, the last line says at what. */
const asks = (what: string) => process.stderr.write(`${new Date().toISOString().slice(11, 23)} ${what.slice(0, 100)}\n`)
/** The same driver, each thing asked of it said first. */
const heard = (app: NativeDriver): NativeDriver => ({
  ...app,
  ask: (command: string) => {
    asks(command)
    return app.ask(command)
  },
})

/** Launches the app on `facts`' profile, a profile no one has set up yet where `first`, and counts on each screen `take` brings it to. */
const on = async (facts: Facts, log: string, first: boolean, take: (on: NativeDriver) => Promise<void>) => {
  driver = nativeDriver(
    facts,
    { width, height },
    { command, runtime: NATIVE_RUNTIME, log: join(out, log), ...(values.node === undefined ? {} : { node: values.node }) },
  )
  asks(`launch, its output in ${log}`)
  await driver.launch()
  asks('launched')
  // What the runtime reads as it starts, and the window hears of, is over: half a minute of it.
  if (!first) await Bun.sleep(30_000)
  await take(heard(driver))
  const done = driver
  driver = undefined
  asks('close')
  await done.close()
  asks('closed')
}

/** What the window does over the idle seconds, a second. */
const count = async (app: NativeDriver, name: string, allowed: Allowed, after = 11_000, seconds = idle) => {
  // What an entrance or a read left is over, and the caret of a field the screen opens on has come to rest (main.rs,
  // `CARET_RESTS`): until ten seconds after the person last wrote, it blinks, twice a second.
  await Bun.sleep(after)
  const counted = async (within: number) => {
    const said = await app.ask(`idle ${within * 1000}`)
    const each = (field: string) => Number(said[field]) / within
    return { said, within, row: { screen: name, drawn: each('drawn'), shown: each('shown'), cpu: each('cpuMs'), allowed } }
  }
  let taken = await counted(seconds)
  // What is on show is told of a change now and then, as the computers are read again, and that alone can be past the limit over a few
  // seconds: a whole screen drawn by the processor, or a little work on Windows, which counts in steps of 15.6 ms. So where nothing else
  // is over, it is counted over as long as the rest are, and held to the same: what costs all the while is past it there too.
  if (seconds < idle && Number(taken.said.drawn) <= 1 && taken.row.cpu > allowed.cpu) {
    say(
      `     ${name.slice(0, 44).padEnd(44)} drew ${taken.said.drawn} in ${seconds} s, ${taken.row.cpu.toFixed(1)} ms a second: counted over ${idle}`,
    )
    taken = await counted(idle)
  }
  const { said, within, row } = taken
  rows.push(row)
  const over = (['drawn', 'shown', 'cpu'] as const).filter((what) => !(row[what] <= allowed[what]))
  const stands = row.shown < (allowed.moves ?? 0)
  // What said it changed as it was drawn has its window drawn again, and says it again: a fault, whatever it cost here.
  const asDrawn = (said.asDrawn ?? []) as ReadonlyArray<string>
  for (const by of asDrawn) say(`FAIL ${name}: said to have changed as it was drawn, by ${by}`)
  changedAsDrawn += asDrawn.length
  const reads = Object.entries((said.reads ?? {}) as Record<string, number>).map(([read, times]) => `${read} ${times}`)
  const figures = (['drawn', 'shown', 'cpu'] as const).map((what) => `${row[what].toFixed(1).padStart(7)} of ${allowed[what]}`)
  say(
    `${over.length === 0 ? 'ok  ' : 'FAIL'} ${name.slice(0, 44).padEnd(44)} ${figures.join('  ')}${over.length === 0 ? '' : `  over: ${over.join(', ')}`}`,
  )
  if (stands) {
    const { visibility, reducedMotion } = await app.ask('window')
    say(`FAIL ${''.padEnd(44)} nothing moved: the window is ${visibility}, ${reducedMotion === true ? 'with less motion' : 'motion on'}`)
  }
  // What it shows, for what moves on it to be seen: two pictures, a moment apart.
  if (over.length > 0)
    for (const at of ['a', 'b'])
      await app.shot(join(out, `frames-${name.replace(/[^a-z0-9]+/gi, '-').toLowerCase()}-${at}.png`)).catch(() => undefined)
  // What a window past its budget was told meanwhile.
  if (over.length > 0) say(`       read in ${within} s: ${reads.length === 0 ? 'nothing' : reads.join(', ')}`)
}

/** Whether a report can go with a picture of the window: Linux has none here, with nothing compositing the run's display. */
let pictured = process.platform === 'linux'
const picture = async (app: NativeDriver) => {
  const { picture: taken } = (await app.ask('picture')) as { picture: { width: number; height: number; colours: number } | null }
  pictured ||= taken !== null && taken.width > 100 && taken.height > 100 && taken.colours >= 16
  say(
    `${pictured ? 'ok  ' : 'FAIL'} its picture, as a report has it: ${taken === null ? 'none' : `${taken.width}x${taken.height}, ${taken.colours} colours`}`,
  )
}

/** A PNG of one point. */
const POINT = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==', 'base64')

/** A picture of Althar's saved on this computer, as Download on it saves one: whole, under the name its dialog offers. */
let saved = false
const saves = async (app: NativeDriver, home: string) => {
  // Where the store keeps a file by its digest (the runtime's `artifactPath`).
  const png = POINT
  const digest = createHash('sha256').update(png).digest('hex')
  const folder = join(home, 'profile', 'artifacts', digest.slice(0, 2))
  mkdirSync(folder, { recursive: true })
  writeFileSync(join(folder, digest), png)
  const into = mkdtempSync(join(tmpdir(), 'althar-saved-'))
  await app.ask(`save into ${into}`)
  await app.ask(`save picture althar-picture://shot/${digest} One point.jpeg`)
  const { offered } = (await app.ask('saves')) as { offered: ReadonlyArray<string> }
  const written = join(into, 'One point.png')
  saved = existsSync(written) && readFileSync(written).equals(png) && offered.length === 1 && basename(offered[0] ?? '') === 'One point.png'
  say(`${saved ? 'ok  ' : 'FAIL'} a picture saved on this computer, offered as ${offered.join(', ') || 'nothing'}`)
}

/** Those of them something moves on: Althar's light drifts behind its own tab, and a computer's meters are read as they show. */
const ALTHAR = "Althar's tab"
const COMPUTERS = 'Settings, computers'

/** The screens past the four a person is on most, by their addresses (crates/window/src/navigation/place.rs). */
const screens = (project: string) => [
  ...['board', 'both', 'automations', 'artifacts'].map((room) => [`A project, ${room}`, `#/projects/${project}?room=${room}`] as const),
  ['A new automation', `#/projects/${project}?room=automations&automation=new`] as const,
  ...['general', 'code', 'tasks', 'rules', 'running', 'instructions', 'notes'].map(
    (section) => [`A project's settings, ${section}`, `#/projects/${project}?room=settings&section=${section}`] as const,
  ),
  ...`account agents mcp-servers skills instructions code-hosts tasks pull-requests computers this-mac notifications appearance
    editor-and-browser about`
    .split(/\s+/)
    .map((section) => [`Settings, ${section}`, `#/settings/${section}`] as const),
  ['A new project', '#/new'] as const,
  [ALTHAR, '#/althar'] as const,
]

/** The step of the first run its main buttons end at, on a computer with no repository: its first project; and how far it came. */
const FIRST_PROJECT = 6
let reached = 0

/** What a caret costs while it blinks: a letter typed to the coordinator, then taken back. */
const types = async (app: NativeDriver) => {
  const { elements } = (await app.ask('tree')) as {
    elements: ReadonlyArray<{ label?: string | null; bounds: { x: number; y: number; width: number; height: number } }>
  }
  const field = elements.find((one) => one.label === 'Tell the coordinator something')
  if (field === undefined) throw new Error('The project has no field to type in')
  await app.ask(`click ${field.bounds.x + field.bounds.width / 2} ${field.bounds.y + field.bounds.height / 2}`)
  await app.ask('key a')
  await count(app, 'A project, a caret blinking in its field', BLINKING, 3000, 6)
  await app.ask('key backspace')
}

interface Shows {
  readonly label?: string | null
  readonly visible?: boolean
  readonly bounds: { readonly x: number; readonly y: number; readonly width: number; readonly height: number }
}

/** What is opened, as a person does, the name it is there by, and how it is put away. */
type Standing = readonly [what: string, open: () => Promise<unknown>, name: RegExp, close: () => Promise<unknown>]

/** What is on show now that has a name, and each line of words. */
const onShow = async (app: NativeDriver): Promise<ReadonlyArray<Shows>> => {
  const { elements, texts } = (await app.ask('tree')) as unknown as {
    elements: ReadonlyArray<Shows>
    texts?: ReadonlyArray<Omit<Shows, 'label'> & { readonly text: string }>
  }
  return [...elements, ...(texts ?? []).map((one) => ({ ...one, label: one.text }))].filter(
    ({ label, visible }) => visible !== false && Boolean(label),
  )
}

/** The part on show by this name now. */
const named = async (app: NativeDriver, name: RegExp) => (await onShow(app)).find(({ label }) => name.test(label ?? ''))

/** The part on show by this name, once it shows; nothing where it never does. */
const shows = async (app: NativeDriver, name: RegExp): Promise<Shows | undefined> => {
  for (let tries = 0; tries < 20; tries++) {
    const one = await named(app, name)
    if (one !== undefined) return one
    await Bun.sleep(250)
  }
  return undefined
}

const press = async (app: NativeDriver, name: RegExp) => {
  const one = await shows(app, name)
  if (one === undefined) throw new Error(`Nothing on show is named ${name}`)
  await app.ask(`click ${one.bounds.x + one.bounds.width / 2} ${one.bounds.y + one.bounds.height / 2}`)
}

/** What was to stand open and never did: what is counted then is something else. */
const unopened: string[] = []

/**
 * What a person leaves open over a screen or beside it, at rest. Each is opened as a person does, is there by its name before it is
 * counted, and is put away by what it gives: one that says something changed as it is drawn is drawn without end, which a
 * screen with nothing open never shows.
 */
const standing = async (app: NativeDriver, where: string, back: string, all: ReadonlyArray<Standing>) => {
  for (const [what, open, name, close] of all) {
    const row = `${where}, ${what}`
    await app.ask(back)
    await Bun.sleep(700)
    try {
      // A name that is there with nothing open would pass for it.
      const before = new Set((await onShow(app)).map(({ label }) => label))
      if ([...before].some((label) => name.test(label ?? ''))) throw new Error(`${name} is there before it is open`)
      await open()
      if ((await shows(app, name)) === undefined) {
        const came = new Set((await onShow(app)).flatMap(({ label }) => (label && !before.has(label) ? [label.slice(0, 40)] : [])))
        throw new Error(`nothing came by the name ${name}, but: ${[...came].slice(0, 40).join(' | ') || 'nothing'}`)
      }
    } catch (why) {
      unopened.push(row)
      say(`FAIL ${row}: never open, ${why instanceof Error ? why.message : String(why)}`)
      await app.shot(join(out, `frames-${row.replace(/[^a-z0-9]+/gi, '-').toLowerCase()}-unopened.png`)).catch(() => undefined)
      continue
    }
    // Past the rest of a field's caret, where it has one.
    await count(app, row, STILL, 11_000, 4)
    await close()
    await Bun.sleep(700)
  }
  await app.ask(back)
}

/** What stands open over any screen. */
const overAny = (app: NativeDriver): ReadonlyArray<Standing> => [
  ['a terminal open', () => app.ask('key ctrl-`'), /^Runs and terminals drawer$/, () => app.ask('key ctrl-`')],
  ['the finder open', () => app.ask('finder'), /^(Search|Find|Go to) (?!message)/, () => app.ask('finder')],
  ['quick settings open', () => press(app, /^Althar settings/), /^All settings/, () => press(app, /^Althar settings/)],
]

/** And over a task, or beside it: `page` and `picture` are this run's own. */
const overATask = (app: NativeDriver, page: string, picture: string): ReadonlyArray<Standing> => [
  ...overAny(app),
  ['its menu open', () => press(app, /^More for this task$/), /^(Copy link|Abandon|Delete|Archive)/, () => app.ask('key escape')],
  ['a file of its beside it', () => press(app, /^Open src\/checkout\.ts/), /^Close the panel$/, () => press(app, /^Close the panel$/)],
  [
    'a picture attached',
    async () => {
      await app.ask(`pick files ${JSON.stringify([picture])}`)
      await press(app, /^Add files$/)
    },
    /^1 attachment to send$/,
    // Left there: it is the last.
    async () => undefined,
  ],
  // The built-in browser draws by an engine of its own, which a run is given where it has one.
  ...(process.env.ALTHAR_NATIVE_WEB === undefined
    ? []
    : ([['a page beside it', () => app.ask(`page open ${page}`), /^Address/, () => app.ask('page close')]] as const)),
]

/** Gives the window the keys, as a window manager does the one in front: the run's own display has none. */
const inFront = (app: NativeDriver) => {
  const found = execFileSync('xdotool', ['search', '--onlyvisible', '--pid', String(app.root())], { encoding: 'utf8' })
  for (const id of found.split('\n').filter((line) => line.trim() !== '')) execFileSync('xdotool', ['windowfocus', id.trim()])
}

/** Puts the window away, as a person minimises it: with no window manager on the run's own display, X takes it off itself. */
const away = async (app: NativeDriver) => {
  if (process.platform !== 'linux') return void (await app.ask('minimise'))
  const found = execFileSync('xdotool', ['search', '--onlyvisible', '--pid', String(app.root())], { encoding: 'utf8' })
  for (const id of found.split('\n').filter((line) => line.trim() !== '')) execFileSync('xdotool', ['windowunmap', id.trim()])
}

try {
  mkdirSync(out, { recursive: true })
  if (!existsSync(command[0] ?? '')) throw new Error(`No native app at ${command[0]}`)
  const scenario = scenarioNamed('ten-tasks')
  if (scenario === undefined) throw new Error('No scenario ten-tasks')
  const facts = await seeded(scenario, out, false)
  const [project] = facts.projects
  const [task] = facts.tasks
  if (project === undefined || task === undefined) throw new Error('Nothing in the seeded profile')
  say(`     ${'a second of'.padEnd(44)} ${['drawn', 'shown', 'cpu ms'].map((name) => name.padStart(10)).join('  ')}`)
  await on(facts, 'frames.log', false, async (app) => {
    // Whatever the computer it runs on asks for: what moves is counted moving.
    await app.ask('motion full')
    // In front, as a person at work has it: a window behind the others is one no one sees.
    await app.ask('activate')
    // What is left open on a screen: a page of this run's own beside it, and a picture from its disk.
    const serves = Bun.serve({
      hostname: '127.0.0.1',
      port: 0,
      fetch: () => new Response('<!doctype html><title>At rest</title><h1>At rest</h1>', { headers: { 'content-type': 'text/html' } }),
    })
    const onePoint = join(mkdtempSync(join(tmpdir(), 'althar-attached-')), 'one point.png')
    writeFileSync(onePoint, POINT)
    try {
      await standing(app, 'A project', `open project ${project.id}`, overAny(app))
      await standing(app, 'A task', `open thread ${task.threadId}`, overATask(app, String(serves.url), onePoint))
    } finally {
      await serves.stop(true)
    }
    if (standingOnly) return
    for (const [name, open] of [
      ['Home', 'open home'],
      ['A project', `open project ${project.id}`],
      ['Settings', 'open settings general'],
      ['A task', `open thread ${task.threadId}`],
    ] as const) {
      await app.ask(open)
      await count(app, name, name === 'Home' ? DRIFTING : STILL)
      // What only goes on in the active window: its light, and its ideas, one of which turns every 24 s. The rest are
      // counted with it active too.
      if (name === 'Home' && process.platform === 'linux') {
        inFront(app)
        await count(app, 'Home, its window active, an idea turning', IN_FRONT, 3000, 26)
      }
      if (name === 'A project') await types(app)
    }
    // Every other screen the window has, for less long: one that tells itself of a change as it draws is drawn without end.
    for (const [name, address] of screens(project.id)) {
      await app.ask(`go ${address}`)
      await count(app, name, name === ALTHAR ? DRIFTING : name === COMPUTERS ? READING : STILL, 4000, 3)
    }
    await app.ask(`open thread ${task.threadId}`)
    await picture(app)
    await saves(app, facts.home)
    await app.ask('running')
    await count(app, 'A task, work running', RUNNING)
    await app.ask('motion reduce')
    await count(app, 'The same, with less motion', STILL)
    await app.ask('motion full')
    await away(app)
    await count(app, 'The same, put away', HIDDEN)
  })
  // A task that changed something, which none of the ten did.
  const changed = scenarioNamed('readme-pictures')
  if (changed === undefined) throw new Error('No scenario readme-pictures')
  const changedFacts = await seeded(changed, out, false)
  const readme = changedFacts.tasks[0]
  if (readme === undefined) throw new Error('No task in the seeded profile')
  await on(changedFacts, 'frames-changes.log', false, async (app) => {
    await app.ask('motion full')
    await app.ask('activate')
    await standing(app, 'A task', `open thread ${readme.threadId}`, [
      [
        'its changes open',
        async () => {
          await press(app, /^Outputs/)
          await press(app, /^Open the diff of README\.md/)
        },
        /^Changes$/,
        () => app.ask('key escape'),
      ],
    ])
  })
  // A profile no one has set up yet: what the first run opens on.
  const home = mkdtempSync(join(tmpdir(), 'althar-first-'))
  try {
    if (!standingOnly)
      await on({ ...facts, home }, 'frames-first.log', true, async (app) => {
        await app.ask('motion full')
        await app.ask('activate')
        // Each of its steps, as far as its main button goes: its picture arrives, then stands, over Althar's light, which drifts.
        const step = async () => {
          const { texts } = (await app.ask('tree')) as { texts?: ReadonlyArray<{ readonly text: string }> }
          return texts?.map((one) => one.text).find((text) => /^Step \d of \d/.test(text))
        }
        for (let last: string | undefined, now = await step(); now !== undefined && now !== last; last = now, now = await step()) {
          await Bun.sleep(7000)
          await count(app, now, RUNNING)
          for (const label of ['Next', 'Set up Althar', 'Continue', 'Continue without one'])
            if (
              await app.ask(`click label:${JSON.stringify(label)}`).then(
                () => true,
                () => false,
              )
            )
              break
          await app.ask('still 2000').catch(() => undefined)
          reached = Number(/^Step (\d)/.exec(now)?.[1])
        }
        // A press that found nothing ends the walk as its last step does: each step counted, or this has counted too few.
        say(
          `${reached === FIRST_PROJECT ? 'ok  ' : 'FAIL'} the first run counted as far as step ${reached}, of the ${FIRST_PROJECT} there are to its project`,
        )
      })
  } finally {
    try {
      rmSync(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 })
    } catch (error) {
      // Windows lets go of what a program just ended had open in its own time: a folder of the run's, and its to clear.
      say(`     (its folder is still held: ${error instanceof Error ? error.message : String(error)})`)
    }
  }
} finally {
  await stop()
  writeFileSync(join(out, 'frames.json'), `${JSON.stringify({ platform: process.platform, seconds: idle, rows }, undefined, 2)}\n`)
}
const failed =
  unopened.length > 0 ||
  changedAsDrawn > 0 ||
  (!standingOnly && (!pictured || !saved || reached !== FIRST_PROJECT)) ||
  rows.some((row) => row.shown < (row.allowed.moves ?? 0)) ||
  rows.some((row) => (['drawn', 'shown', 'cpu'] as const).some((what) => !(row[what] <= row.allowed[what])))
process.exit(failed ? 1 : 0)
