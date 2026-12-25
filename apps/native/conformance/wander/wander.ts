/*
 * The native app used at random: a seeded walk through one real window on a seeded workspace, its fake agents at work, that
 * presses what is shown, opens and closes, writes in fields, takes every key and shortcut, scrolls, drags and resizes, and
 * asks after each step whether anything went wrong (steps.ts's `wrongIn`, and below). What it finds is printed with its
 * seed and its last steps, and cut down to the shortest walk that still shows it.
 *
 *   bun run wander [--seed 1] [--steps 1000 | --minutes 60] [--quiet] [--app native|electron] [--take <file>]
 *     [--shrink <minutes>] [--out <dir>] [--no-stale] [--less-motion] [--dark] [--size <w>x<h>] [--zoom <steps>]
 *
 * --no-stale doesn't look for what is drawn stale; --less-motion, --dark, --size and --zoom (steps of the View menu's, out
 * where negative) start the native window so, which the walk's own steps may then change.
 * --quiet has no agent at work, so that a window at rest can be held to asking for no frame; --minutes walks one seed after
 * another, `--steps` each, until its time is up; --take takes the steps of a file this wrote again, in either app, to see
 * whether a fault is Electron's too, or is gone; --shrink is how long a fault may be cut down for (0 to leave it).
 *
 * The native app is `ALTHAR_NATIVE_APP`, or the release build with `--features test-hooks`, on the desktop's built runtime
 * (`vp run @althar/desktop#build`); on Linux it needs a display (`xvfb-run`). It exits 1 where it found something.
 */

import { execFileSync } from 'node:child_process'
import { appendFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { parseArgs } from 'node:util'

import { type App, expect, type Loc } from '../../../desktop/e2e/driver/driver'
import { ELECTRON, launchElectron } from '../../../desktop/e2e/driver/electron'
import { connectGitHub, openFirstProject, say, startTask } from '../../../desktop/e2e/driver/flows'
import { launchNative, NATIVE, PROCESS } from '../../../desktop/e2e/driver/native'
import { keystroke, nameOf, type Tree } from '../../../desktop/e2e/driver/nativeTree'
import { author, repository } from '../../../desktop/tests/repository'
import { chanceOf, chosen, onlyLater, partsOf, saidOf, shortest, type Step, whereStale, wrongIn } from './steps'

const { values } = parseArgs({
  options: {
    seed: { type: 'string', default: '1' },
    steps: { type: 'string', default: '1000' },
    minutes: { type: 'string' },
    quiet: { type: 'boolean', default: false },
    app: { type: 'string', default: 'native' },
    take: { type: 'string' },
    shrink: { type: 'string', default: '5' },
    out: { type: 'string' },
    'no-stale': { type: 'boolean', default: false },
    'less-motion': { type: 'boolean', default: false },
    dark: { type: 'boolean', default: false },
    size: { type: 'string', default: '1280x840' },
    zoom: { type: 'string', default: '0' },
  },
})
const out = resolve(values.out ?? join(import.meta.dir, '../out/wander'))
const print = (words: string) => void process.stdout.write(`${words}\n`)

/** How long a step may take to be answered, and the window drawn after it, in ms. */
const ANSWERS = 2000
/** How often, in steps, everything is put away and the window looked at as it rests. */
const RESTS = 50
/** The most frames a window at rest asks for in `IDLE` ms: a caret blinks twice a second. */
const [IDLE, FRAMES] = [2000, 6]
/** Words beside what moves without end, by design. */
const BREATHES = /needs? you|waits? on you|running|ready to accept|finished|in progress|working/i
/** How often, in steps, the walk comes back to Home, for what the app holds there. */
const HOMES = 250

/** This run's own, so several walk at once; gone as it ends. */
const PLACE = mkdtempSync(join(tmpdir(), 'althar-wander-'))
const HOME = join(PLACE, 'home')
const KEPT = join(PLACE, 'kept')
const REMOTE = join(HOME, 'api.git')
const env = {
  ...(values['no-stale'] ? {} : { ALTHAR_STALE: process.env.ALTHAR_STALE ?? '1' }),
  ALTHAR_FAKE_LOAD: '0.35',
  ALTHAR_FAKE_REMOTE: REMOTE,
}

const launched = (kind: string) => (kind === 'electron' ? launchElectron : launchNative)(HOME, env, {})

/**
 * The home walked through: a project with a task done and its pull request, one that asks the person, and one at work; or,
 * quiet, one where nothing works and nothing waits.
 */
const seeded = async (kind: string) => {
  rmSync(HOME, { recursive: true, force: true })
  mkdirSync(HOME, { recursive: true })
  const repo = repository(HOME)
  const git = (...args: ReadonlyArray<string>) => execFileSync('git', args, { cwd: repo, env: { ...process.env, ...author } })
  writeFileSync(join(repo, 'refunds.ts'), 'export const refund = (order: Order) => pay(-order.total)\n')
  git('add', '.')
  git('commit', '-q', '-m', 'Refunds')
  git('init', '-q', '--bare', '-b', 'main', REMOTE)
  git('remote', 'add', 'origin', 'https://github.test/kestrel/api.git')
  git('push', '-q', REMOTE, 'main')
  const app = await launched(kind)
  const { window } = app
  try {
    await window.setSize(1280, 840)
    await openFirstProject(app, repo)
    await connectGitHub(window)
    if (values.quiet) await say(window, 'What does this repository do?')
    else {
      await startTask(window, 'Round refunds to the cent', '[lead:finish] [lead:edit]')
      await expect(window.getByText('PR #1')).toBeVisible({ timeout: 120_000 })
      await startTask(window, 'Ask before a partial refund', '[lead:ask] [lead:finish]')
      await startTask(window, 'Count what the partners owe', '[lead:wait]')
    }
    await window.still()
  } finally {
    await app.close()
  }
  // Not the links to git, Node and Bun each launch makes in its home, nor what it answers on.
  const kept = (path: string) => !/(\.e2e-path|\.sock)$/.test(path)
  cpSync(HOME, KEPT, { recursive: true, verbatimSymlinks: true, filter: kept })
}

const putBack = () => {
  rmSync(HOME, { recursive: true, force: true })
  cpSync(KEPT, HOME, { recursive: true, verbatimSymlinks: true })
}

/** What went wrong, and after which step. */
interface Fault {
  readonly at: number
  readonly what: string
}
interface Walk {
  readonly steps: ReadonlyArray<Step>
  readonly faults: ReadonlyArray<Fault>
  /** What the app held as it began, at rest on Home, and each time the walk came back there, in MB. */
  readonly memory: ReadonlyArray<number>
}

/** What a fault is of, whatever its numbers and names are this time: faults of one kind are said once. */
const kindOf = (what: string) =>
  what
    .replace(/\d+(\.\d+)?/g, '#')
    .replace(/"(?:[^"\\]|\\.)*"/g, '…')
    .slice(0, 160)

/** What a line of a log that says something went wrong has in it; and those that say so of what the walk
 * asked for: the sound library's, where there is no sound, the computer not kept awake where there is no bus, a worker
 * added that isn’t there, the speech model removed. */
const WRONG = /panicked|\bpanic\b|stale in the window|\berror\b/i
const OTHERS =
  /^ALSA lib |name="Althar speech" reason=killed|This computer can’t be kept awake|Adding a worker stopped|find out whether a release can add a worker/

/** Panics, errors and what was drawn stale, of what was logged since it was last asked. */
const logs = () => {
  const files = [join(HOME, 'native.log'), join(HOME, 'profile/logs/main.log')]
  const read = files.map((file) => (existsSync(file) ? readFileSync(file, 'utf8').length : 0))
  return () =>
    files.flatMap((file, index) => {
      if (!existsSync(file)) return []
      const all = readFileSync(file, 'utf8')
      const since = all.slice(read[index])
      read[index] = all.length
      return since.split('\n').filter((line) => WRONG.test(line) && !OTHERS.test(line))
    })
}

const wait = (ms: number) => new Promise((done) => setTimeout(done, ms))

/** The walk natively: the steps `next` gives from what shows, until it gives none. */
const native = async (
  name: string,
  next: (tree: Tree, taken: number) => Step | undefined,
  stops?: (fault: Fault) => boolean,
): Promise<Walk> => {
  putBack()
  const app = await launched('native')
  const ask = NATIVE.get(app)!
  const [steps, faults]: [Array<Step>, Array<Fault>] = [[], []]
  const heard = logs()
  let stopped = false
  let gone = false
  const found = (what: string) => {
    if (faults.some((one) => kindOf(one.what) === kindOf(what))) return
    const fault = { at: steps.length, what }
    faults.push(fault)
    if (stops?.(fault) === true) stopped = true
  }
  /** Asks, and says where it wasn't answered in time or the app went. */
  const asked = async (command: string) => {
    if (gone) return undefined
    const started = performance.now()
    let late: ReturnType<typeof setTimeout> | undefined
    const never = new Promise<never>((_, fail) => {
      late = setTimeout(() => fail(new Error('no answer')), 15_000)
    })
    try {
      return await Promise.race([ask(command), never])
    } catch (error) {
      const why = error instanceof Error ? error.message : String(error)
      if (why === 'no answer' || /went before/.test(why)) {
        gone = true
        // Nothing asks it again, nor waits for it to quit.
        const pid = PROCESS.get(app)?.()
        if (why === 'no answer' && pid !== undefined) process.kill(pid, 'SIGKILL')
        found(why === 'no answer' ? `the app stopped answering at: ${command.slice(0, 60)}` : `the app went: ${why.slice(0, 600)}`)
      }
      return undefined
    } finally {
      clearTimeout(late)
      const took = performance.now() - started
      if (took > ANSWERS && !gone) found(`slow to answer ${command.split(' ')[0]}: ${Math.round(took)} ms`)
    }
  }
  let shot = 0
  /** A picture of the window as a fault is found in it. */
  const pictured = async () => {
    if (faults.length === shot || stops !== undefined || gone) return
    shot = faults.length
    await app.window.screenshot({ path: join(out, `${values.quiet ? 'quiet-' : ''}${name}-${shot}.png`) }).catch(() => {})
  }
  const tree = async () => (await asked('tree')) as unknown as Tree | undefined
  const resting = async () => {
    for (let time = 0; time < 8; time++) await asked('key escape')
    await wait(500)
    const now = await tree()
    const layer = now?.elements.find((one) => one.visible && ['dialog', 'alertdialog', 'menu'].includes(one.role ?? ''))
    if (layer !== undefined) found(`a ${layer.role} stays after Escape: ${JSON.stringify(layer.label)}`)
    if (!values.quiet || now === undefined) return
    // What waits on the person, or works, breathes for as long as it does (`LiveDot`), and what the walk asked for may.
    const breathes = (one: string | null) => one !== null && BREATHES.test(one)
    if (now.elements.some((one) => one.visible && breathes(one.label)) || now.texts.some((one) => one.visible && breathes(one.text))) return
    let idle: Record<string, unknown> | undefined
    // Whatever it was doing has a while to end.
    for (let time = 0; time < 6; time++) {
      idle = await ask(`idle ${IDLE}`).catch(() => undefined)
      if (idle === undefined || Number(idle.shown) <= FRAMES) return
    }
    const place = await asked('state')
    const size = await asked('window')
    const moves = await asked(`moving 0 0 ${String(size?.width)} ${String(size?.height)} 600`)
    found(
      `at rest it asks for frames: ${String(idle?.shown)} in ${IDLE} ms, on ${String(place?.asked)}: ${JSON.stringify(moves).slice(0, 1500)}`,
    )
  }
  const held = async () => {
    await asked('go #/')
    await wait(1500)
    return Number((await asked('memory'))?.mb)
  }
  const memory: Array<number> = []
  try {
    const [width, height] = values.size.split('x').map(Number)
    await app.window.setSize(width!, height!)
    if (values['less-motion']) await asked('motion reduce')
    if (values.dark) await asked('appearance dark')
    const zoom = Number(values.zoom)
    for (let time = 0; time < Math.abs(zoom); time++) await asked(`zoom ${zoom > 0 ? 'in' : 'out'}`)
    // What would leave the window is caught, and the system's pickers answer at once.
    const [picked, saved] = [join(HOME, 'kestrel'), join(HOME, 'saved')]
    mkdirSync(saved, { recursive: true })
    for (const caught of ['outside', 'attention', 'buttons']) await asked(`${caught} catch`)
    await asked(`choose folder ${JSON.stringify([picked])}`)
    await asked(`pick files ${JSON.stringify([join(picked, 'README.md')])}`)
    await asked(`save into ${saved}`)
    memory.push(await held())
    let now = await tree()
    while (now !== undefined && !gone && !stopped) {
      const step = next(now, steps.length)
      if (step === undefined) break
      steps.push(step)
      await take(step, now, asked)
      if (name === 'taken' && !gone) {
        // As the step leaves it, and once it has been drawn whole: what isn't the same was stale (`tree` draws it whole too).
        for (const [when, ms] of [
          ['', 250],
          ['-rested', 900],
        ] as const) {
          await wait(ms)
          await app.window.screenshot({ path: join(out, 'native', `${String(steps.length).padStart(3, '0')}${when}.png`) }).catch(() => {})
        }
      }
      // A moment, as a person takes; now and then long enough for the window to be drawn whole (settling.rs).
      await wait(steps.length % 5 === 0 ? 600 : 40)
      const before = now
      now = await tree()
      if (now !== undefined) for (const what of wrongIn(now)) found(what)
      for (const line of heard()) {
        // Whole, as what is drawn differently is past what a fault says of it.
        if (stops === undefined) appendFileSync(join(out, 'heard.log'), `${name} ${steps.length} ${line}\n`)
        const where = /stale in the window/.test(line) ? whereStale(line, before, now ?? before) : undefined
        if (where === undefined) found(line.trim())
        else if (!onlyLater(where)) found(`stale in the window: ${where}; ${line.trim().slice(0, 60)}`)
      }
      if (steps.length % RESTS === 0 && !gone && !stopped) {
        await resting()
        if (steps.length % HOMES === 0) memory.push(await held())
        now = await tree()
      }
      await pictured()
    }
  } finally {
    if (!gone) await app.window.screenshot({ path: join(out, 'last.png') }).catch(() => {})
    await app.close().catch((error: unknown) => {
      if (!gone) found(`as it closed: ${error instanceof Error ? error.message : String(error)}`)
    })
  }
  return { steps, faults, memory }
}

/** A step taken natively, on the window as `tree` has it; one whose part isn't there is let go. */
const take = async (step: Step, tree: Tree, ask: (command: string) => Promise<unknown>) => {
  const place = ([x, y]: readonly [number, number]) => `${Math.round(x * (tree.width - 1))} ${Math.round(y * (tree.height - 1))}`
  switch (step.do) {
    case 'press':
    case 'write': {
      const part = partsOf(tree, nameOf).find((one) => one.role === step.role && one.name === step.name && one.nth === step.nth)
      if (part === undefined) return
      const { x, y, width, height } = part.box
      await ask(`click ${x + width / 2} ${y + height / 2}`)
      if (step.do === 'write') await ask(`insert ${JSON.stringify(step.words)}`)
      return
    }
    case 'key':
      return ask(`key ${keystroke(step.chord)}`)
    case 'scroll':
      return ask(`scroll ${place([step.x, step.y])} 0 ${-step.by} pixels`)
    case 'drag': {
      const middle = [(step.from[0] + step.to[0]) / 2, (step.from[1] + step.to[1]) / 2] as const
      await ask(`down ${place(step.from)}`)
      await ask(`move ${place(middle)}`)
      await ask(`move ${place(step.to)}`)
      return ask(`up ${place(step.to)}`)
    }
    case 'resize':
      return ask(`resize ${step.width} ${step.height}`)
    case 'scheme':
      return ask(`appearance ${step.scheme}`)
  }
}

/** The steps taken in Electron, for a person to see what it does there: each that couldn't be is said. */
const inElectron = async (steps: ReadonlyArray<Step>) => {
  putBack()
  const app: App = await launched('electron')
  const { window } = app
  try {
    await window.setSize(1280, 840)
    await window.go('#/')
    await window.still()
    let size: readonly [number, number] = [1280, 840]
    for (const [at, step] of steps.entries()) {
      const place = ([x, y]: readonly [number, number]) => [x * size[0], y * size[1]] as const
      const part = (role: string, name: string, nth: number): Loc =>
        window
          .getByRole(role as 'button', { name, exact: true })
          .filter({ visible: true })
          .nth(nth)
      const does = async () => {
        if (step.do === 'press') await part(step.role, step.name, step.nth).click({ timeout: 2000 })
        else if (step.do === 'write') {
          await part(step.role, step.name, step.nth).click({ timeout: 2000 })
          await ELECTRON.get(app)!.page.keyboard.insertText(step.words)
        } else if (step.do === 'key') await window.keyboard.press(step.chord)
        else if (step.do === 'scroll') {
          await window.mouse.move(...place([step.x, step.y]))
          await window.mouse.wheel(0, step.by)
        } else if (step.do === 'drag') {
          await window.mouse.move(...place(step.from))
          await window.mouse.down()
          await window.mouse.move(...place(step.to), { steps: 3 })
          await window.mouse.up()
        } else if (step.do === 'resize') {
          size = [step.width, step.height]
          await window.setSize(...size)
        } else await window.emulate({ colorScheme: step.scheme })
      }
      const went = await does().then(
        () => '',
        (error: unknown) => `  — ${String(error).split('\n')[0]}`,
      )
      await wait(300)
      print(`${String(at + 1).padStart(4)}  ${saidOf(step)}${went}`)
      await window.screenshot({ path: join(out, 'electron', `${String(at + 1).padStart(3, '0')}.png`) })
    }
  } finally {
    await app.close()
  }
}

/** The steps written before, in turn. */
const again = (steps: ReadonlyArray<Step>) => (_: Tree, taken: number) => steps[taken]

/** Says what a walk came to, each fault with its steps, cut down where there is time. */
const reported = async (label: string, walk: Walk, until: number) => {
  print(`${label}: ${walk.steps.length} steps, ${walk.faults.length} faults; on Home it held ${walk.memory.join(', ')} MB`)
  for (const [index, fault] of walk.faults.entries()) {
    const name = `${values.quiet ? 'quiet-' : ''}${label}-${index + 1}`
    let steps = walk.steps.slice(0, fault.at)
    writeFileSync(join(out, `${name}.json`), `${JSON.stringify(steps)}\n`)
    print(`\n${name}, after ${fault.at} steps: ${fault.what}`)
    const by = Math.min(until, Date.now() + Number(values.shrink) * 60_000)
    // What is stale is of when it is looked at, and seldom in the same place: anything stale is the same fault.
    const kind = (what: string) => (what.startsWith('stale') ? 'stale' : kindOf(what))
    const same = (one: Fault) => kind(one.what) === kind(fault.what)
    const shows = async (some: ReadonlyArray<Step>) => (await native('', again(some), same)).faults.some(same)
    if (Date.now() < by) {
      if (await shows(steps)) {
        steps = [...(await shortest(steps, shows, () => Date.now() > by))]
        writeFileSync(join(out, `${name}.short.json`), `${JSON.stringify(steps)}\n`)
      } else print('  Not again from the same steps: it is of when they came.')
    }
    for (const step of steps.slice(-20)) print(`  ${saidOf(step)}`)
  }
  return walk.faults.length
}

const walked = async (seed: number, most: number, until: number) => {
  const chance = chanceOf(seed)
  const walk = await native(String(seed), (tree, taken) =>
    taken < most && Date.now() < until ? chosen(partsOf(tree, nameOf), chance) : undefined,
  )
  return reported(String(seed), walk, until)
}

for (const app of ['electron', 'native']) mkdirSync(join(out, app), { recursive: true })
// What is seeded is by the app walked, and kept while this runs.
await seeded(values.app)
if (values.take !== undefined) {
  const steps = JSON.parse(readFileSync(values.take, 'utf8')) as ReadonlyArray<Step>
  if (values.app === 'electron') await inElectron(steps)
  else if ((await reported('taken', await native('taken', again(steps)), Infinity)) > 0) process.exitCode = 1
} else {
  const until = values.minutes === undefined ? Infinity : Date.now() + Number(values.minutes) * 60_000
  let faults = 0
  let seed = Number(values.seed)
  do faults += await walked(seed++, Number(values.steps), until)
  while (Date.now() < until && until !== Infinity)
  if (faults > 0) process.exitCode = 1
}
rmSync(PLACE, { recursive: true, force: true })
process.exit()
