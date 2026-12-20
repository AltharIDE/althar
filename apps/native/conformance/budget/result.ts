/*
 * A run's result: what was measured, on what, and its samples, summed by phase and by role; written as JSON under
 * out/budget/<scenario>/<app>.json, printed as a table, and the two apps' results held to the plan's budget
 * (docs/plans/native.md, "C4. Budgets").
 */

import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

import type { Sample } from './memory'
import { scenarioNamed, SHARE } from './scenarios'

export type App = 'electron' | 'native'

export interface Stat {
  readonly median: number
  readonly min: number
  readonly max: number
}

export interface RoleStat extends Stat {
  /** The most processes of the role in any one sample. */
  readonly processes: number
}

/** The samples of one phase: the screen settled, or after the scenario's interaction. */
export interface Phase {
  readonly name: string
  readonly samples: ReadonlyArray<Sample>
  readonly total: Stat
  /** The total's detail (on Linux: PSS's anon, file and shmem parts, and the RSS and private memory summed). */
  readonly detail: Readonly<Record<string, Stat>>
  readonly roles: Readonly<Record<string, RoleStat>>
  /** The runtime beside the window, left out of `total`. */
  readonly runtime: Stat
  /** The most processes outside the app that ran its executable as a sample was taken (memory.ts). */
  readonly foreign: number
}

export interface Result {
  readonly scenario: string
  readonly what: string
  readonly app: App
  /** The repository's commit, and whether it had changes beside it. */
  readonly commit: string
  readonly dirty: boolean
  /** What ran: the build's folder or binary, and when it was made. */
  readonly build: { readonly path: string; readonly madeAt: string; readonly command: ReadonlyArray<string> }
  readonly machine: {
    readonly platform: string
    readonly release: string
    readonly cpus: number
    readonly memoryMb: number
    readonly display: string
  }
  readonly measure: string
  readonly unit: 'MiB'
  /** The window's content size, in CSS pixels. */
  readonly window: { readonly width: number; readonly height: number }
  readonly sampling: { readonly settleSeconds: number; readonly samples: number; readonly everySeconds: number }
  /** What the profile was seeded with (seed.ts). */
  readonly seed: { readonly version: number; readonly seededAt: string; readonly tasks: number; readonly items: number }
  /** In ms: from the launch to its window, to the screen, to it settling, and what each interaction took. */
  readonly timings: Readonly<Record<string, number>>
  readonly phases: ReadonlyArray<Phase>
  readonly startedAt: string
  /** Whether every step of the scenario was taken: a run without its driver measures only the window as it opened. */
  readonly driven: boolean
  /** What the run couldn't do as the scenario says, and anything else a reader of the numbers needs. */
  readonly notes: ReadonlyArray<string>
}

const tenth = (value: number) => Math.round(value * 10) / 10

const median = (values: ReadonlyArray<number>) => {
  const sorted = values.toSorted((a, b) => a - b)
  const middle = Math.floor(sorted.length / 2)
  return sorted.length % 2 === 1 ? (sorted[middle] ?? 0) : ((sorted[middle - 1] ?? 0) + (sorted[middle] ?? 0)) / 2
}

const stat = (values: ReadonlyArray<number>): Stat => ({
  median: tenth(median(values)),
  min: tenth(Math.min(...values)),
  max: tenth(Math.max(...values)),
})

/**
 * A phase's samples, summed: the window side's total and its detail, each role's (its processes summed in each
 * sample), the runtime's.
 */
export const summarise = (name: string, samples: ReadonlyArray<Sample>): Phase => {
  const roles = [...new Set(samples.flatMap((one) => one.processes.map((process) => process.role)))]
  const ofRole = (role: string) => samples.map((one) => one.processes.filter((process) => process.role === role))
  const details = [...new Set(samples.flatMap((one) => one.processes.flatMap((process) => Object.keys(process.detail))))]
  const summed = (one: Sample, detail: string) => one.processes.reduce((sum, process) => sum + (process.detail[detail] ?? 0), 0)
  return {
    name,
    samples: samples.map((one) => ({
      ...one,
      at: tenth(one.at),
      total: tenth(one.total),
      runtime: tenth(one.runtime),
      processes: one.processes
        .toSorted((a, b) => b.mb - a.mb)
        .map((process) => ({
          ...process,
          mb: tenth(process.mb),
          detail: Object.fromEntries(Object.entries(process.detail).map(([detail, mb]) => [detail, tenth(mb)])),
        })),
    })),
    total: stat(samples.map((one) => one.total)),
    detail: Object.fromEntries(details.map((detail) => [detail, stat(samples.map((one) => summed(one, detail)))])),
    roles: Object.fromEntries(
      roles
        .map((role) => {
          const each = ofRole(role)
          return [
            role,
            {
              ...stat(each.map((processes) => processes.reduce((sum, one) => sum + one.mb, 0))),
              processes: Math.max(...each.map((one) => one.length)),
            },
          ] as const
        })
        .toSorted(([, a], [, b]) => b.median - a.median),
    ),
    runtime: stat(samples.map((one) => one.runtime)),
    foreign: Math.max(...samples.map((one) => one.foreign)),
  }
}

export const resultPath = (out: string, scenario: string, app: App) => join(out, scenario, `${app}.json`)

export const writeResult = (out: string, result: Result) => {
  const path = resultPath(out, result.scenario, result.app)
  mkdirSync(dirname(path), { recursive: true })
  writeFileSync(path, `${JSON.stringify(result, null, 2)}\n`)
  return path
}

export const readResult = (out: string, scenario: string, app: App): Result | undefined => {
  const path = resultPath(out, scenario, app)
  return existsSync(path) ? (JSON.parse(readFileSync(path, 'utf8')) as Result) : undefined
}

/** Rows of cells as a table: the columns of words, `left`, to the left, and those of numbers to the right. */
export const columns = (rows: ReadonlyArray<ReadonlyArray<string>>, left: ReadonlyArray<number> = [0]) => {
  const widths = rows.reduce<number[]>((most, row) => row.map((cell, i) => Math.max(most[i] ?? 0, cell.length)), [])
  return rows.map((row) =>
    row
      .map((cell, i) => (left.includes(i) ? cell.padEnd(widths[i] ?? 0) : cell.padStart(widths[i] ?? 0)))
      .join('  ')
      .trimEnd(),
  )
}

const mb = (value: number | undefined) => (value === undefined ? '' : value.toFixed(1))

/** The total's detail the table shows: PSS's parts, which add up to it. */
const PARTS = ['anon', 'file', 'shmem']

/**
 * A result as a table: each role's median and largest sample in each phase, the total and its parts, and the runtime
 * left out.
 */
export const table = (result: Result): string => {
  const roles = [...new Set(result.phases.flatMap((phase) => Object.keys(phase.roles)))]
  const head = ['', 'n', ...result.phases.flatMap((phase) => [`${phase.name} median`, 'max'])]
  const row = (label: string, count: string, pick: (phase: Phase) => Stat | undefined) => [
    label,
    count,
    ...result.phases.flatMap((phase) => [mb(pick(phase)?.median), mb(pick(phase)?.max)]),
  ]
  const most = (role: string) => String(Math.max(...result.phases.map((phase) => phase.roles[role]?.processes ?? 0)))
  const processes = Math.max(...result.phases.flatMap((phase) => phase.samples.map((one) => one.processes.length)))
  return [
    `${result.scenario} on ${result.app}: ${result.measure} in MiB, the window side; a phase is ${result.sampling.samples} samples ${result.sampling.everySeconds} s apart, after ${result.sampling.settleSeconds} s to settle`,
    ...columns([
      head,
      ...roles.map((role) => row(role, most(role), (phase) => phase.roles[role])),
      row('total', String(processes), (phase) => phase.total),
      ...PARTS.filter((part) => result.phases.some((phase) => phase.detail[part] !== undefined)).map((part) =>
        row(`  ${part}`, '', (phase) => phase.detail[part]),
      ),
      row('the runtime, left out', '', (phase) => phase.runtime),
    ]),
    `timings (ms): ${Object.entries(result.timings)
      .map(([name, ms]) => `${name} ${Math.round(ms)}`)
      .join(', ')}`,
    ...result.notes.map((note) => `note: ${note}`),
  ].join('\n')
}

export interface Verdict {
  readonly passed: boolean
  /** A row a phase: scenario, phase, Electron's median, the native app's, pass or FAIL, and why. */
  readonly rows: ReadonlyArray<ReadonlyArray<string>>
  /** Why the two couldn't be compared, where they couldn't. */
  readonly problems: ReadonlyArray<string>
}

export const VERDICT_HEAD = ['scenario', 'phase', 'electron', 'native', '', 'budget']

/** The verdicts' columns of words. */
export const VERDICT_WORDS = [0, 1, 4, 5]

/**
 * The native app's result held to the budget beside Electron's on the same scenario: in each phase, its median at most
 * `SHARE` of Electron's, and where the scenario has a ceiling, no sample of any phase above it. Results measured
 * differently (another platform, measure, window or seed), or the native app's without its driver, aren't compared.
 */
export const compare = (scenario: string, electron: Result | undefined, native: Result | undefined): Verdict => {
  const refused = (problems: ReadonlyArray<string>): Verdict => ({ passed: false, rows: [], problems })
  if (electron === undefined || native === undefined)
    return refused([`${scenario}: no ${electron === undefined ? 'electron' : 'native'} result to compare`])
  if (!native.driven || !electron.driven)
    return refused([
      `${scenario}: the ${native.driven ? 'electron' : 'native'} app was measured without its driver, so not on the scenario's screen`,
    ])
  const unlike = [
    ['platform', electron.machine.platform, native.machine.platform],
    ['measure', electron.measure, native.measure],
    ['window', `${electron.window.width}×${electron.window.height}`, `${native.window.width}×${native.window.height}`],
    ['seed', String(electron.seed.version), String(native.seed.version)],
  ].filter(([, a, b]) => a !== b)
  if (unlike.length > 0)
    return refused(unlike.map(([what, a, b]) => `${scenario}: measured on another ${what} (electron ${a}, native ${b})`))
  const ceiling = scenarioNamed(scenario)?.ceiling
  const rows = electron.phases.map((phase) => {
    const theirs = native.phases.find((one) => one.name === phase.name)
    if (theirs === undefined)
      return { passed: false, cells: [scenario, phase.name, mb(phase.total.median), '', 'FAIL', 'the native app has no such phase'] }
    const share = theirs.total.median / phase.total.median
    const passed = share <= SHARE && (ceiling === undefined || theirs.total.max <= ceiling)
    const why = [
      `${Math.round(share * 100)}% of electron's, at most ${Math.round(SHARE * 100)}%`,
      ...(ceiling === undefined ? [] : [`largest ${mb(theirs.total.max)}, at most ${ceiling}`]),
    ].join('; ')
    return { passed, cells: [scenario, phase.name, mb(phase.total.median), mb(theirs.total.median), passed ? 'pass' : 'FAIL', why] }
  })
  return { passed: rows.every((one) => one.passed), rows: rows.map((one) => one.cells), problems: [] }
}
