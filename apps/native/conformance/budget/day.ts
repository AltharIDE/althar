/*
 * What a day at Althar leaves in memory, beside Electron's (budget/README.md, "A day"): the day the end-to-end spec
 * `longDay.spec.ts` plays in each app, on its own profile, one after the other, and what each held at every moment it
 * sampled, printed as a table and written to out/budget/day.json.
 *
 * Held to, once both are there: at rest, on Home with all it opened closed, native holds at most `AT_REST` of what
 * Electron does at the end of each hour. A page open beside a conversation starts a Chromium of native's own, which
 * Electron's window is already: said, and held to nothing. As root on Linux, as the budget is.
 *
 *   bun conformance/budget/day.ts [--app electron|native|both] [--hours 2] [--only tasks,turns,screens,finder,pages,window]
 *     [--out <dir>] [-- <the native app's program>]
 */

import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { parseArgs } from 'node:util'

import type { App } from './result'

/** The most native may hold at rest, as a share of Electron's: 59% to 63% over eight hours on 24 December. */
const AT_REST = 0.7

const native = resolve(import.meta.dir, '../..')
const desktop = resolve(native, '../desktop')
const dashes = process.argv.indexOf('--', 2)
const { values } = parseArgs({
  args: process.argv.slice(2, dashes === -1 ? undefined : dashes),
  options: {
    app: { type: 'string', default: 'both' },
    hours: { type: 'string', default: '2' },
    only: { type: 'string' },
    out: { type: 'string' },
  },
})
if (!['electron', 'native', 'both'].includes(values.app)) throw new Error(`--app is electron, native or both, not ${values.app}`)
if (!(Number(values.hours) >= 1)) throw new Error(`--hours is how many to play, not ${values.hours}`)
const apps: ReadonlyArray<App> = values.app === 'both' ? ['electron', 'native'] : [values.app as App]
const out = resolve(values.out ?? join(native, 'conformance/out/budget'))
const program = process.platform === 'win32' ? 'althar-native.exe' : 'althar-native'
const command =
  (dashes === -1 ? undefined : process.argv[dashes + 1]) ?? join(process.env.CARGO_TARGET_DIR ?? join(native, 'target'), 'dist', program)

/** A moment of the day, as the spec writes it: MiB, each of the window side's pages once. */
interface Moment {
  readonly hour: number
  readonly when: string
  readonly held: number
  readonly anon?: number
  readonly runtime: number
}
interface Day {
  readonly moments: ReadonlyArray<Moment>
  /** The steps that went wrong, the day going on. */
  readonly wrong: ReadonlyArray<string>
}

const played = (app: App): Day => {
  const written = join(desktop, `test-results/long-day-${app}.jsonl`)
  // Not the last run's, where this one stops before its first sample.
  rmSync(written, { force: true })
  const run = Bun.spawnSync(['bun', 'run', 'test:e2e', 'e2e/longDay.spec.ts', '--trace', 'off', '--retries=0'], {
    cwd: desktop,
    env: {
      ...process.env,
      LONG_DAY_HOURS: values.hours,
      ...(values.only === undefined ? {} : { LONG_DAY_ONLY: values.only }),
      ALTHAR_E2E_APP: app,
      ...(app === 'native' ? { ALTHAR_NATIVE_APP: resolve(command) } : {}),
    },
    stdio: ['ignore', 'inherit', 'inherit'],
  })
  if (run.exitCode !== 0) throw new Error(`The day in ${app} stopped before its end`)
  const lines = readFileSync(written, 'utf8').trim().split('\n').filter(Boolean)
  const said = lines.map((line) => JSON.parse(line) as Moment | { readonly wrong: string })
  return {
    moments: said.filter((one): one is Moment => 'when' in one),
    wrong: said.flatMap((one) => ('when' in one ? [] : [one.wrong])),
  }
}

const say = (what: string) => process.stdout.write(`${what}\n`)
const days = new Map(apps.map((app) => [app, played(app)] as const))
mkdirSync(out, { recursive: true })
writeFileSync(
  join(out, 'day.json'),
  `${JSON.stringify({ hours: Number(values.hours), only: values.only, platform: process.platform, days: Object.fromEntries(days) }, null, 2)}\n`,
)

const first = days.get(apps[0]!)!
const beside = (hour: number, when: string) => (app: App) => days.get(app)!.moments.find((one) => one.hour === hour && one.when === when)
const failed: string[] = []
say(`\nMiB, the window side alone (its own)   ${apps.map((app) => app.padEnd(16)).join('')}${apps.length === 2 ? 'native’s share' : ''}`)
for (const { hour, when } of first.moments) {
  const found = apps.map(beside(hour, when))
  const cells = found.map((one) =>
    (one === undefined ? 'not reached' : `${one.held.toFixed(0)} (${one.anon?.toFixed(0) ?? '?'})`).padEnd(16),
  )
  const [electron, natively] = [beside(hour, when)('electron'), beside(hour, when)('native')]
  const share = apps.length === 2 && electron && natively ? natively.held / electron.held : undefined
  const over = share !== undefined && when === 'at rest' && share > AT_REST
  if (over) failed.push(`Hour ${hour}, at rest: native holds ${Math.round(share * 100)}% of Electron’s, over ${Math.round(AT_REST * 100)}%`)
  say(
    `${`hour ${hour}, ${when}`.padEnd(37)}  ${cells.join('')}${share === undefined ? '' : `${Math.round(share * 100)}%`}${over ? '  over' : ''}`,
  )
}
for (const [app, { moments, wrong }] of days) {
  if (moments.filter((one) => one.when === 'at rest').length !== Number(values.hours))
    failed.push(`${app} wasn’t sampled at each hour’s end`)
  // A step missed holds less than it would have.
  for (const one of wrong) failed.push(`${app}: ${one}`)
}
for (const one of failed) say(one)
if (failed.length > 0) process.exitCode = 1
else if (apps.length === 2) say(`Held: at rest, at most ${Math.round(AT_REST * 100)}% of Electron’s at each hour’s end.`)
