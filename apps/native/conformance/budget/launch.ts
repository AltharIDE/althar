/*
 * How long each app takes to open (budget/README.md, "Launch"), from its program's start, on one seeded profile: until its
 * window shows (`window`), until its first screen is read and drawn (`screen`), and until a press on it does something
 * (`pressed`), which is made again and again from then until what it opens shows. The launch's veil is over the first
 * screen in both apps, so the last is what a person waits for.
 *
 * On two first screens, each as the person left it: Home, whose press goes to its project, and a project with Home closed,
 * whose press goes to its settings. And cold, with neither V8's compiled code nor Mesa's shaders kept, as the first launch
 * of a version, then warm, as every one after.
 *
 *   bun conformance/budget/launch.ts [--app electron|native|both] [--times 5] [--cold 2] [--window 1280x840]
 *     [--node <path>] [--out <dir>] [-- <the native app's command…>]
 *
 * Written to out/budget/launch.json and printed as a table of medians, each with its least and its most. It is held to
 * nothing: a runner's times move too much.
 */

import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { parseArgs } from 'node:util'

import { chooseDisplay, displayEnv, onPath, startXvfb, type Xvfb } from '../../../desktop/scripts/display'
import type { App } from './result'
import { scenarioNamed } from './scenarios'

const native = resolve(import.meta.dir, '../..')
const dashes = process.argv.indexOf('--', 2)
const { values } = parseArgs({
  args: process.argv.slice(2, dashes === -1 ? undefined : dashes),
  options: {
    app: { type: 'string', default: 'both' },
    times: { type: 'string', default: '5' },
    cold: { type: 'string', default: '2' },
    window: { type: 'string', default: '1280x840' },
    node: { type: 'string' },
    out: { type: 'string' },
  },
})
const out = resolve(values.out ?? join(native, 'conformance/out/budget'))
const [width = 0, height = 0] = values.window.split('x').map(Number)
const program = process.platform === 'win32' ? 'althar-native.exe' : 'althar-native'
const command =
  dashes === -1 ? [join(process.env.CARGO_TARGET_DIR ?? join(native, 'target'), 'dist', program)] : process.argv.slice(dashes + 1)
if (!['electron', 'native', 'both'].includes(values.app)) throw new Error(`--app is electron, native or both, not ${values.app}`)
const apps: ReadonlyArray<App> = values.app === 'both' ? ['electron', 'native'] : [values.app as App]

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

const { seeded } = await import('./seed')
const { openElectron, openNative } = await import('./opening')

const PLACES = ['Home', 'A project'] as const
type Place = (typeof PLACES)[number]
const MOMENTS = ['window', 'screen', 'pressed'] as const
type Moment = (typeof MOMENTS)[number]
interface Launched {
  readonly app: App
  readonly place: Place
  readonly caches: 'cold' | 'warm'
  readonly ms: Readonly<Record<Moment, number>>
}

const say = (what: string) => process.stdout.write(`${what}\n`)
const facts = await seeded(scenarioNamed('ten-tasks')!, out, false)
const compiled = join(facts.home, 'profile', 'window', 'compile-cache')
const launches: Launched[] = []

for (const app of apps) {
  // Each app starts from the same profile, on which it is as it leaves it from then on.
  if (app !== apps[0]) await seeded(scenarioNamed('ten-tasks')!, out, false)
  const shaders = mkdtempSync(join(tmpdir(), 'althar-shaders-'))
  process.env.MESA_SHADER_CACHE_DIR = shaders
  const forget = () => {
    rmSync(compiled, { recursive: true, force: true })
    rmSync(shaders, { recursive: true, force: true })
    mkdirSync(shaders)
  }
  mkdirSync(out, { recursive: true })
  const open = () =>
    app === 'electron'
      ? openElectron(facts)
      : openNative(
          facts,
          { width, height },
          { command, log: join(out, 'launch-native.log'), ...(values.node === undefined ? {} : { node: values.node }) },
        )
  /** Opens it, times it and closes it, `leave` first leaving it on the place the next opens on. */
  const time = async (place: Place, caches: Launched['caches'], counted: boolean) => {
    const on = await open()
    try {
      const ms = place === 'Home' ? await on.home() : await on.project()
      if (counted) {
        launches.push({ app, place, caches, ms })
        say(`${app.padEnd(8)}  ${place.padEnd(9)}  ${caches}  ${MOMENTS.map((moment) => `${moment} ${Math.round(ms[moment])}`).join('  ')}`)
      }
      // The runtime writes its compiled code 5 s after it opens (runtime.ts).
      if (caches === 'cold' || !counted) await Bun.sleep(8_000)
      await on.leave(place)
    } finally {
      await on.close()
    }
  }
  try {
    // As the seed left it, wherever that is: from then on it opens where it is left.
    const first = await open()
    try {
      await first.leave('Home')
    } finally {
      await first.close()
    }
    for (const place of PLACES) {
      if (place === 'A project') {
        const on = await open()
        try {
          await on.home()
          await on.leave(place)
        } finally {
          await on.close()
        }
      }
      for (let i = 0; i < Number(values.cold); i++) {
        forget()
        await time(place, 'cold', true)
      }
      if (!existsSync(compiled)) await time(place, 'warm', false)
      for (let i = 0; i < Number(values.times); i++) await time(place, 'warm', true)
    }
  } finally {
    rmSync(shaders, { recursive: true, force: true })
  }
}

/** The middle of them, with the least and the most. */
const middle = (all: ReadonlyArray<number>) => {
  const sorted = all.toSorted((a, b) => a - b)
  const at = (index: number) => Math.round(sorted[index] ?? Number.NaN)
  return { median: at(Math.floor((sorted.length - 1) / 2)), least: at(0), most: at(sorted.length - 1) }
}

const table = PLACES.flatMap((place) =>
  (['cold', 'warm'] as const).flatMap((caches) =>
    MOMENTS.map((moment) => {
      const of = (app: App) =>
        launches.filter((one) => one.app === app && one.place === place && one.caches === caches).map((one) => one.ms[moment])
      const said = apps.map((app) => {
        const { median, least, most } = middle(of(app))
        return `${`${median}`.padStart(6)} (${least}–${most})`.padEnd(20)
      })
      const [electron, natively] = [middle(of('electron')).median, middle(of('native')).median]
      const slower = apps.length === 2 && natively > electron ? '  native is slower' : ''
      return `${place.padEnd(10)} ${caches}  ${moment.padEnd(8)} ${said.join('  ')}${slower}`
    }),
  ),
)
say(`\nms from the program's start    ${apps.map((app) => app.padEnd(20)).join('  ')}`)
say(table.join('\n'))
writeFileSync(join(out, 'launch.json'), `${JSON.stringify({ window: { width, height }, platform: process.platform, launches }, null, 2)}\n`)
screen?.stop()
