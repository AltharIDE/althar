/*
 * A run's result: what was measured, on what, and its samples, summed by phase and by role; written as JSON under
 * out/budget/<scenario>/<app>.json, printed as a table, and the two apps' results held to the plan's budget
 * (docs/plans/native.md, "C4. Budgets").
 */

import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

import { type Holds, saidOf } from '../../scripts/order/holds'
import { type Once, type Sample, UNCOUNTED } from './memory'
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

/** What some processes hold with each page counted once among them (memory.ts, `Once`), over a phase's samples. */
export type OnceStat = Readonly<Record<keyof Once, Stat>>

/** The samples of one phase: the screen settled, or after the scenario's interaction. */
export interface Phase {
  readonly name: string
  readonly samples: ReadonlyArray<Sample>
  /** The window side, as the platform counts it: PSS on Linux. */
  readonly total: Stat
  /** The total's detail (on Linux: PSS's anon, file and shmem parts, and the RSS and private memory summed). */
  readonly detail: Readonly<Record<string, Stat>>
  /** The window side, each page counted once among its processes, by kind: what the budget holds to, where measured. */
  readonly alone?: OnceStat
  readonly roles: Readonly<Record<string, RoleStat>>
  /** The runtime beside the window, left out of `total`, as the platform counts it. */
  readonly runtime: Stat
  /** The window and the runtime together: their PSS summed, and each page once among all their processes. */
  readonly whole: { readonly total: Stat; readonly alone?: OnceStat }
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
  /** What the runtime ran on: its engine's version and whether V8 compresses its pointers there. */
  readonly runtime?: { readonly on: string; readonly node: string; readonly v8: string; readonly pointerCompression: boolean }
  /** Whether V8's compile cache was warm as it launched, as a person's is after the first launch of a version. */
  readonly compileCache?: 'warm' | 'cold'
  readonly machine: {
    readonly platform: string
    readonly release: string
    readonly cpus: number
    readonly memoryMb: number
    /** Its processor, and on a runner its image: two runs of one build on unlike machines may be megabytes apart. */
    readonly kind?: string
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
  /** The launch before, which warmed the caches, on the same screen: a version's first. Said beside the rest, held to nothing. */
  readonly first?: Phase
  readonly startedAt: string
  /** Whether every step of the scenario was taken: a run without its driver measures only the window as it opened. */
  readonly driven: boolean
  /** What of the functions' order the native program still has, where it was linked with it here (scripts/order/holds.ts). */
  readonly order?: Holds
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

const ONCE_PARTS = ['total', 'anon', 'file', 'shmem', 'driver', 'filesOut', 'idle', 'held'] as const

/** Each part of what the samples hold counted once, where every sample says; else undefined. */
const onceStat = (each: ReadonlyArray<Once | undefined>): OnceStat | undefined => {
  if (each.length === 0 || each.some((one) => one === undefined)) return undefined
  const known = each as ReadonlyArray<Once>
  return Object.fromEntries(ONCE_PARTS.map((part) => [part, stat(known.map((one) => one[part]))])) as OnceStat
}

const tenths = (one: Once): Once => Object.fromEntries(ONCE_PARTS.map((part) => [part, tenth(one[part])])) as Record<keyof Once, number>

/**
 * A phase's samples, summed: the window side's total and its detail, each role's (its processes summed in each
 * sample), the runtime's.
 */
export const summarise = (name: string, samples: ReadonlyArray<Sample>): Phase => {
  const roles = [...new Set(samples.flatMap((one) => one.processes.map((process) => process.role)))]
  const ofRole = (role: string) => samples.map((one) => one.processes.filter((process) => process.role === role))
  const details = [...new Set(samples.flatMap((one) => one.processes.flatMap((process) => Object.keys(process.detail))))]
  const summed = (one: Sample, detail: string) => one.processes.reduce((sum, process) => sum + (process.detail[detail] ?? 0), 0)
  const alone = onceStat(samples.map((one) => one.alone))
  const wholeAlone = onceStat(samples.map((one) => one.whole.alone))
  return {
    name,
    samples: samples.map((one) => ({
      ...one,
      at: tenth(one.at),
      total: tenth(one.total),
      ...(one.alone === undefined ? {} : { alone: tenths(one.alone) }),
      runtime: tenth(one.runtime),
      whole: { total: tenth(one.whole.total), ...(one.whole.alone === undefined ? {} : { alone: tenths(one.whole.alone) }) },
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
    ...(alone === undefined ? {} : { alone }),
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
    whole: { total: stat(samples.map((one) => one.whole.total)), ...(wholeAlone === undefined ? {} : { alone: wholeAlone }) },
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

/** The parts of a macOS footprint the table shows, largest first: each kind of a MiB or more in some phase, and what isn't counted last. */
const footprintKinds = (result: Result): ReadonlyArray<string> => {
  if (result.machine.platform !== 'darwin') return []
  const most = (kind: string) => Math.max(...result.phases.map((phase) => phase.detail[kind]?.median ?? 0))
  const kinds = [...new Set(result.phases.flatMap((phase) => Object.keys(phase.detail)))]
  const counted = kinds.filter((kind) => kind !== UNCOUNTED && most(kind) >= 1)
  return [...counted.toSorted((a, b) => most(b) - most(a)), ...kinds.filter((kind) => kind === UNCOUNTED)]
}

/**
 * A result as a table: each role's median and largest sample in each phase, the total and its parts, what the window
 * side holds alone and its parts, the runtime left out, and the window and the runtime together.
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
  const has = (pick: (phase: Phase) => Stat | undefined) => result.phases.some((phase) => pick(phase) !== undefined)
  const sum = (a: Stat | undefined, b: Stat | undefined): Stat | undefined =>
    a === undefined || b === undefined ? undefined : { median: a.median + b.median, min: a.min + b.min, max: a.max + b.max }
  const alone = has((phase) => phase.alone?.total)
  return [
    `${result.scenario} on ${result.app}: in MiB, the window side, ${alone ? 'held to each page once, without the software graphics driver' : `as ${result.measure}`}; a phase is ${result.sampling.samples} samples ${result.sampling.everySeconds} s apart, after ${result.sampling.settleSeconds} s to settle`,
    ...columns([
      head,
      ...roles.map((role) => row(role, most(role), (phase) => phase.roles[role])),
      row(result.machine.platform === 'linux' ? 'PSS' : 'total', String(processes), (phase) => phase.total),
      ...PARTS.filter((part) => has((phase) => phase.detail[part])).map((part) => row(`  ${part}`, '', (phase) => phase.detail[part])),
      ...footprintKinds(result).map((kind) => row(`  ${kind}`, '', (phase) => phase.detail[kind])),
      ...(has((phase) => phase.detail.anon)
        ? [row('PSS of anon and shmem', '', (phase) => sum(phase.detail.anon, phase.detail.shmem))]
        : []),
      ...(has((phase) => phase.detail.private) ? [row('USS', '', (phase) => phase.detail.private)] : []),
      ...(alone
        ? [
            row('alone: each page once', '', (phase) => phase.alone?.total),
            ...PARTS.map((part) => row(`  ${part}`, '', (phase) => phase.alone?.[part as 'anon'])),
            row('of these, the software driver’s files', '', (phase) => phase.alone?.driver),
            row('without them', '', (phase) => phase.alone?.filesOut),
            row('what the driver holds with nothing asked of it', '', (phase) => phase.alone?.idle),
            row('held to: without either', '', (phase) => phase.alone?.held),
          ]
        : []),
      row('the runtime, left out (PSS)', '', (phase) => phase.runtime),
      row('window + runtime, PSS', '', (phase) => phase.whole.total),
      ...(has((phase) => phase.whole.alone?.total)
        ? [row('window + runtime, each page once', '', (phase) => phase.whole.alone?.total)]
        : []),
    ]),
    [
      `timings (ms): ${Object.entries(result.timings)
        .map(([name, ms]) => `${name} ${Math.round(ms)}`)
        .join(', ')}`,
      ...(result.runtime === undefined
        ? []
        : [
            `runtime on ${result.runtime.on} (Node ${result.runtime.node}, V8 ${result.runtime.v8}${result.runtime.pointerCompression ? ', pointers compressed' : ''})`,
          ]),
      ...(result.compileCache === undefined ? [] : [`compile cache ${result.compileCache}`]),
    ].join('; '),
    ...(result.first === undefined
      ? []
      : [`first launch, its caches cold (held to nothing): ${mb(held(result.first, result.first.alone !== undefined).median)}`]),
    ...(result.order === undefined ? [] : [saidOf(result.order)]),
    `on ${machineOf(result)}`,
    ...result.notes.map((note) => `note: ${note}`),
  ].join('\n')
}

const machineOf = ({ machine }: Result) =>
  `${machine.release}, ${machine.cpus} processors${machine.kind === undefined ? '' : `, ${machine.kind}`}`

export interface Verdict {
  readonly passed: boolean
  /** A row a phase: scenario, phase, Electron's median, the native app's, pass or FAIL, why, and both in full, then with their runtimes. */
  readonly rows: ReadonlyArray<ReadonlyArray<string>>
  /** What is said beside the rows and held to nothing: the first launch's memory, and how the functions' order has aged. */
  readonly beside: ReadonlyArray<string>
  /** Why the two couldn't be compared, where they couldn't. */
  readonly problems: ReadonlyArray<string>
}

export const VERDICT_HEAD = [
  'scenario',
  'phase',
  'electron',
  'native',
  '',
  'budget',
  'without its files alone: electron',
  'native',
  'with the software driver: electron',
  'native',
  'with runtime too: electron',
  'native',
]

/** The verdicts' columns of words. */
export const VERDICT_WORDS = [0, 1, 4, 5]

/**
 * What a phase is held to: the window side alone (each page once among its processes), less the software graphics driver's
 * files and what it holds with nothing asked of it, where measured; else as the platform counts it.
 */
const held = (phase: Phase, fair: boolean): Stat => (fair && phase.alone !== undefined ? phase.alone.held : phase.total)

/** The same with only the driver's files left out, as the budget was held to until 25 December. */
const filesOut = (phase: Phase, fair: boolean): Stat => (fair && phase.alone !== undefined ? phase.alone.filesOut : phase.total)

/** The same in full, the driver counted. */
const full = (phase: Phase, fair: boolean): Stat => (fair && phase.alone !== undefined ? phase.alone.total : phase.total)

/** The window and the runtime together, as `full` counts the window. */
const heldWhole = (phase: Phase, fair: boolean): Stat | undefined => (fair ? phase.whole.alone?.total : phase.whole.total)

/**
 * The native app's result held to the budget beside Electron's on the same scenario: in each phase, its median at most
 * `SHARE` of Electron's, and where the scenario has a ceiling, no sample of any phase above it; each counted alone,
 * where both were. Results measured differently (another platform, measure, window, seed or compile cache), or the
 * native app's without its driver, aren't compared.
 */
export const compare = (scenario: string, electron: Result | undefined, native: Result | undefined): Verdict => {
  const refused = (problems: ReadonlyArray<string>): Verdict => ({ passed: false, rows: [], beside: [], problems })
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
    ['compile cache', electron.compileCache ?? 'unsaid', native.compileCache ?? 'unsaid'],
  ].filter(([, a, b]) => a !== b)
  if (unlike.length > 0)
    return refused(unlike.map(([what, a, b]) => `${scenario}: measured on another ${what} (electron ${a}, native ${b})`))
  // A run that sampled nothing, or never took the scenario's interaction, is under any budget.
  const wanted = scenarioNamed(scenario)?.interaction === undefined ? 1 : 2
  const empty = [electron, native].flatMap(({ app, phases }) => [
    ...(phases.length < wanted ? [`${scenario}: ${app} was measured in ${phases.length} of the ${wanted} phases it has`] : []),
    ...phases.filter(({ total }) => !(total.median > 0)).map(({ name }) => `${scenario}: ${app} held nothing in the phase ${name}`),
  ])
  if (empty.length > 0) return refused(empty)
  const fair = [...electron.phases, ...native.phases].every((phase) => phase.alone !== undefined)
  const ceiling = scenarioNamed(scenario)?.ceiling
  const rows = electron.phases.map((phase) => {
    const theirs = native.phases.find((one) => one.name === phase.name)
    if (theirs === undefined)
      return { passed: false, cells: [scenario, phase.name, mb(held(phase, fair).median), '', 'FAIL', 'the native app has no such phase'] }
    const share = held(theirs, fair).median / held(phase, fair).median
    const passed = share <= SHARE && (ceiling === undefined || held(theirs, fair).max <= ceiling)
    const why = [
      `${Math.round(share * 100)}% of electron's, at most ${Math.round(SHARE * 100)}%`,
      ...(ceiling === undefined ? [] : [`largest ${mb(held(theirs, fair).max)}, at most ${ceiling}`]),
    ].join('; ')
    return {
      passed,
      cells: [
        scenario,
        phase.name,
        mb(held(phase, fair).median),
        mb(held(theirs, fair).median),
        passed ? 'pass' : 'FAIL',
        why,
        mb(filesOut(phase, fair).median),
        mb(filesOut(theirs, fair).median),
        mb(full(phase, fair).median),
        mb(full(theirs, fair).median),
        mb(heldWhole(phase, fair)?.median),
        mb(heldWhole(theirs, fair)?.median),
      ],
    }
  })
  const beside = [
    ...(electron.first === undefined || native.first === undefined
      ? []
      : [
          `${scenario}, a version’s first launch, its caches cold (held to nothing): electron ${mb(held(electron.first, fair).median)}, native ${mb(held(native.first, fair).median)}, ${Math.round((held(native.first, fair).median / held(electron.first, fair).median) * 100)}%`,
        ]),
    ...(native.order === undefined ? [] : [`${scenario}: ${saidOf(native.order)}`]),
    ...(native.machine.kind === undefined ? [] : [`${scenario}: measured on ${machineOf(native)}; compare it with a run on the like`]),
  ]
  return { passed: rows.every((one) => one.passed), rows: rows.map((one) => one.cells), beside, problems: [] }
}
