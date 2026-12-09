/// <reference types="vite/client" />
import { execFile } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { cpus, tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import type { FakeService } from '@althar/connectors/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Fiber, Layer, Option, Tracer } from 'effect'
import { SqlClient } from 'effect/sql'
import { vi } from 'vitest'

import * as ApiModule from '../../src/api/api'
import { Connections } from '../../src/connections/connections'
import { failuresLayer } from '../../src/store/instance/failures'
import { Folders } from '../../src/workspace/projects/folders'
import { Instance } from '../../src/store/instance/instance'
import { Nudges } from '../../src/read/host/nudges'
import { Projects } from '../../src/workspace/projects/projects'
import * as QueriesModule from '../../src/read/queries/queries'
import * as Runtime from '../../src/runtime'
import { Sessions } from '../../src/sessions/sessions'
import { recorder } from '../../src/store/threads/threads'
import { UsageData } from '../../src/read/usage/usageData'
import { fakeConnectors, HOST, runtime, until } from '../support/support'
import type * as AtOnce from '../../src/kit/machine/atOnce'
import { BUDGETS, counted, loop, type Row, table, timed } from './budgets'
import { cardReads } from './cardReads'
import { follows } from './follow'
import { lag, type Priority, profiled, spans, spawns, stalledOn, stalls, stress, summary } from './load'
import { objects, noted } from './objects'
import { ended, git, history, idle, lengthen, lengthenCoordinator, type Made, onGitHub, ready, settled } from './seed'
import { stormingAgents } from './storm'
import type { Answer, WindowSetup, WindowStats } from './window'
import { openWindows } from './windows'

const { Queries } = QueriesModule

/*
 * Places among the agents at work, from `ALTHAR_PLACES` (the environment only: this is read before anything else is):
 * unless it says, the test support's roomy machine's, which Althar's most at once caps at 16 (kit/machine/atOnce.ts).
 * More stands for agents at work on the workspace's workers, whose streams come through this runtime all the same, as a
 * team's do in the cloud. Places are taken as an agent starts: a run whose agents started as it seeded may give their
 * sessions turns past them (a run of 12 agents with 4 places had 10.7 in a turn at once).
 */
vi.mock('../../src/kit/machine/atOnce', async (original) => {
  const actual = await original<typeof AtOnce>()
  const places = Number(process.env.ALTHAR_PLACES ?? '0')
  if (!(places > 0)) return actual
  return {
    ...actual,
    atOnceFor: (machine: AtOnce.Machine) => ({ ...actual.atOnceFor(machine), count: places }),
    clamp: (count: number) => Math.max(1, Math.floor(count)),
  }
})
/** The lane reads behind a screen queue in (api/api.ts `Behind`), as the app gives it: a commit from before had none, so none. */
const behind = ((ApiModule as Partial<typeof ApiModule>).Behind?.layer ?? Layer.empty) as typeof ApiModule.Behind.layer

/*
 * How quickly the runtime answers the window while the computer is busy, run
 * by hand, never in CI:
 *
 *   cd packages/runtime
 *   ALTHAR_PHASES=idle ALTHAR_RESPONSIVENESS_OUT=idle.json bun run test:responsiveness   # idle only
 *   ALTHAR_RESPONSIVENESS_OUT=before.json bun run test:responsiveness                    # idle, then every core and the disk busy
 *   bun tests/real/compare.ts before.json after.json                                     # two runs' summaries, row by row
 *
 * A commit from before these files had them is timed the same way with them copied into its checkout's tests/real/
 * (and `bunx vp test run --config vite.real.config.ts tests/real/responsiveness.test.ts` where it has no script for it):
 * what a commit has only later (the lane, GetThreadItems, cards kept and their spans) is looked for, and what the
 * windows do is read off that checkout's renderer (follow.ts), so each commit's app is the one followed.
 *
 * It builds a profile the size of a real one on a store on disk: a project of
 * 400 tasks, one with 5,000 items and 500 turns in its thread, a coordinator's
 * thread of 2,000 items with its task cards, and a million rows of the change
 * feed's history. Then it opens the app's windows, each a thread of its own
 * with its own connection to the API, following the feed as the app's do
 * (follow.ts: the board, the home and the projects read again on what
 * feed.ts says; a task's and a coordinator's thread item by item), and the
 * edge; and sets agents to work (storm.ts: message after message streamed,
 * a tool call between each). With nothing else running, and again with every
 * core busy and the disk written to as agents' builds do, it times what the
 * person waits on, from the window: a task's view opening, the coordinator,
 * the board, the home, the projects, a burst of items, search, settings and
 * rules; and presses, from the call to its answer: send, take back, a model
 * picked, a rename, stop, Done and Ship. It counts what the agents' work
 * makes the runtime do (the change feed's rows, the cards it works out, the
 * windows' reads, how late its loop runs), what one tool call's update
 * costs in all, and what each window is sent. Each is held to its budget
 * (budgets.ts) in a table at the end; `ALTHAR_STRICT=1` fails the run on any
 * over it. All it found goes to `ALTHAR_RESPONSIVENESS_OUT`, as JSON whose
 * `summary` compare.ts reads.
 */

/*
 * What it runs, from the environment, else from `test-results/responsiveness-run.json`, so it can be run on a line of its
 * own, outside an agent's sandbox, where processes' priorities can be set.
 */
const file = join(import.meta.dirname, '../../test-results/responsiveness-run.json')
const kept: Readonly<Record<string, string>> = existsSync(file) ? (JSON.parse(readFileSync(file, 'utf8')) as Record<string, string>) : {}
const setting = (name: string, otherwise: string) => process.env[name] ?? kept[name] ?? otherwise

// None (`ALTHAR_PHASES=`) for a run of the ramp alone.
const PHASES = setting('ALTHAR_PHASES', 'idle,load')
  .split(',')
  .filter((one) => one !== '') as ReadonlyArray<'idle' | 'load' | 'load-bg'>
const REPEATS = Number(setting('ALTHAR_REPEATS', '6'))
const PRESSES = Number(setting('ALTHAR_PRESSES', String(REPEATS)))
const SHIPS = Number(setting('ALTHAR_SHIPS', '3'))
const DONES = Number(setting('ALTHAR_DONES', '2'))
const ITEMS = Number(setting('ALTHAR_ITEMS', '5000'))
const TURNS = Number(setting('ALTHAR_TURNS', '500'))
const COORDINATOR_ITEMS = Number(setting('ALTHAR_COORDINATOR_ITEMS', '2000'))
const CHANGES = Number(setting('ALTHAR_CHANGES', '1000000'))
/** Agents' sessions long over, as the person's store has them: the models' catalogue reads its agents' latest. */
const SESSIONS = Number(setting('ALTHAR_SESSIONS', '3000'))
/**
 * Windows of the app, each following the feed: the first on its project's screen (the board and the coordinator), the
 * second on the long task's, and so on in turn, each with the projects in its sidebar.
 */
const WINDOWS = Math.max(1, Number(setting('ALTHAR_WINDOWS', '2')))
/** The edge: `1` seen (the notch), `hidden` (the menu bar's sheet between clicks), `0` none. */
const EDGE = setting('ALTHAR_EDGE', '1')
/** Agents at work at once, each in a task of its own. */
const AGENTS = Number(setting('ALTHAR_AGENTS', '8'))
/**
 * Projects in the runtime, each a repository of its own on the fake GitHub with its own coordinator; the agents' tasks
 * are shared among them as evenly as they go, and the first holds the rest: the long task, the presses', Ship's, Done's
 * and the settled ones.
 */
const PROJECTS = Math.max(1, Number(setting('ALTHAR_PROJECTS', '1')))
/**
 * Steps of agents at work before the phases, idle: so many of them at once (`8,40,160`), each step for `RAMP_SECONDS`
 * with nothing else pressed but a rename, a board and a task opened again once a second, the windows following the
 * feed. Where the loop and the calls leave their budgets says how many agents a runtime holds. None unless said.
 */
const RAMP = setting('ALTHAR_RAMP', '')
  .split(',')
  .filter((one) => one !== '')
  .map(Number)
const RAMP_SECONDS = Number(setting('ALTHAR_RAMP_SECONDS', '30'))
/**
 * What each step times once a second (`ALTHAR_RAMP_PROBES`): a rename, a board read and a task opened again. Each waits for the
 * one before, so where a board read takes minutes, leave it out and the step keeps its length; the windows read the board still.
 */
const RAMP_PROBES = new Set(setting('ALTHAR_RAMP_PROBES', 'rename,board,task').split(','))
/**
 * Each step again with the windows still (`ALTHAR_RAMP_STILL=1`), as `ramp-<n>-still`: they hear the feed and the probes
 * are made, but no window reads a screen again. The agents run on the runtime's thread (in process), so what the step
 * costs without the windows' reads is what the agents and the feed cost; the difference is what the windows add.
 */
const RAMP_STILL = setting('ALTHAR_RAMP_STILL', '0') === '1'
/**
 * A command that keeps the steps' times to the run alone, on a machine others share (`ALTHAR_RAMP_QUIET`): run with
 * `wait` before each step, it returns once nothing else is at work; with `since <ms>` after, it fails where something
 * else was, and the step is taken again, at most three times in all. None unless said.
 */
const RAMP_QUIET = setting('ALTHAR_RAMP_QUIET', '')
/** Whether `ALTHAR_RAMP_QUIET` answered with success, given these words. */
const quietly = (words: string) =>
  Effect.promise(
    () => new Promise<boolean>((resolve) => execFile('bash', ['-c', `${RAMP_QUIET} ${words}`], (error) => resolve(error === null))),
  )
/** Count what Queries reads besides the store (cardReads.ts): a run that counts, not one that times. */
const COUNT_READS = setting('ALTHAR_COUNT_READS', '0') === '1'
/** The project as the objects a client would hold, read and weighed once the store is made (objects.ts). */
const OBJECTS = setting('ALTHAR_OBJECTS', '0') === '1'
/** The project's notes, written where it has none, for the objects to weigh. */
const NOTES = Number(setting('ALTHAR_NOTES', '40'))
/** Tasks open: the long one, Ship's, the presses', the agents' and Done's for each phase. The rest of the 400 settled. */
const OPEN = 3 + AGENTS + DONES * PHASES.length
const SETTLED = Number(setting('ALTHAR_SETTLED', String(Math.max(0, Number(setting('ALTHAR_TASKS', '400')) - OPEN))))
/** Each agent's turn: messages, chunks of each, characters a chunk, ms between chunks. */
const [CALLS = 8, CHUNKS = 30, SIZE = 40, EVERY = 15] = setting('ALTHAR_STORM', '8,30,40,15').split(',').map(Number)
/** Items read at once, as a task's view reads what changed while it was away. */
const BURST = Number(setting('ALTHAR_BURST', '50'))
/** The load: processes keeping a core busy each, and writers syncing the disk. */
const [CORES = cpus().length, DISKS = 2] = setting('ALTHAR_STRESS', `${cpus().length},2`).split(',').map(Number)
const STRICT = setting('ALTHAR_STRICT', '0') === '1'
const PROFILE = setting('ALTHAR_PROFILE_CPU', '0') === '1'
const OUT = setting('ALTHAR_RESPONSIVENESS_OUT', join(import.meta.dirname, '../../test-results/responsiveness.json'))
/** Whether cards are kept between reads, as Althar keeps them (`0` to read every one afresh, as before they were). */
const KEEP = setting('ALTHAR_KEEP_CARDS', '1') === '1'
/**
 * How long Althar keeps a card between reads (`KEPT_FOR`), given the runtime as Althar runs it: none where
 * `ALTHAR_KEEP_CARDS=0`, and nothing to give on a commit from before cards were kept, so the same run times both.
 * Looked for where the cards are kept (read/queries/cards.ts), else in read/queries/queries.ts, as a commit from before it was split by
 * screen has it.
 */
const keptFor = [
  ...Object.values(import.meta.glob<{ readonly KEPT_FOR?: Duration.Duration }>('../../src/read/queries/cards.ts', { eager: true })),
  QueriesModule as { readonly KEPT_FOR?: Duration.Duration },
].find((module) => module.KEPT_FOR !== undefined)?.KEPT_FOR
const keeping = keptFor === undefined ? {} : { keptFor: KEEP ? keptFor : Duration.zero }
/** How far away the host is: each of its API's calls waits this long, as GitHub's took on average in the person's log. */
const HOST_MS = Number(setting('ALTHAR_HOST_MS', '400'))

/** A line of what it found, on stdout, where the run's output is read. */
const say = (...what: ReadonlyArray<unknown>) =>
  void process.stdout.write(`${what.map((one) => (typeof one === 'string' ? one : JSON.stringify(one, null, 1))).join(' ')}\n`)

/**
 * Statements the runtime runs for what the run counts, where no span names it: the card watcher's look at what changed,
 * once a round at 9cde0f5 (Queries `cardsMoved`); and the first a card worked out runs, wherever it is worked out (a
 * board, the workspace, an item, the watcher), at 9cde0f5 and since (Queries `cardFor`), so cards count alike on both.
 */
const SIGNATURES = {
  cardRound: /^sql:\s+SELECT c\.cursor, c\.project_id, CASE c\.aggregate_type WHEN 'task'/,
  cardFor: /^sql:\s+SELECT k\.state, \(SELECT count\(\*\) FROM external_links l WHERE l\.task_id = k\.id AND l\.kind = 'change'\)/,
}

/** A card worked out, where a span names each (read/queries/queries.ts `Queries.card`, as load.ts names it: kept, or not and why). */
const CARD_SPAN = /^Queries\.card\b/

/**
 * The cards worked out, by the statement each starts with, alike on every commit; and where a span names each, as many
 * by their spans, and how many of those were kept for the next read.
 */
const cardsWorkedOut = () => {
  const spanned = traced.count(CARD_SPAN).n
  return {
    n: traced.count(SIGNATURES.cardFor).n,
    by: 'cardFor’s first statement',
    ...(spanned > 0 ? { spans: spanned, kept: traced.count(/^Queries\.card: kept$/).n } : {}),
  }
}

/**
 * The card watcher's rounds: by a span of their own where one names them, else by the statement each starts with at
 * 9cde0f5; neither where a later commit shares that look at the feed with reads and names no round (`undefined`).
 */
const cardRounds = () => {
  const named = Object.entries(traced.named()).filter(([name]) => /card/i.test(name) && /round|moved|watch/i.test(name))
  if (named.length > 0)
    return {
      n: sum(named.map(([, list]) => list.length)),
      times: named.flatMap(([, list]) => list),
      by: named.map(([name]) => name).join(', '),
    }
  const n = traced.count(SIGNATURES.cardRound).n
  return n > 0 ? { n, times: undefined, by: 'its first statement, as at 9cde0f5' } : undefined
}

/** The runtime's statements, not those the run reads the feed by while it waits for an update's cost to settle. */
const STATEMENTS = /^sql:(?!.*AS probe FROM change_log)(?!.*count\(\*\) AS n FROM change_log)/

const store = join(mkdtempSync(join(tmpdir(), 'althar-responsive-')), 'althar.sqlite')
const traced = spans()
const started = spawns()
/** What Queries reads besides the store, where the run counts it. */
const counting = COUNT_READS ? cardReads() : undefined
/** No wait on the host while the store is made: making it would take minutes more. */
let hostMs = 0

/** The runtime's services as the app makes them for its windows (api/api.ts `services`), the agents playing `[storm]` turns. */
const runtimeWith = (github: FakeService) =>
  Layer.mergeAll(Nudges.layer, UsageData.layer, Folders.layer, behind).pipe(
    Layer.provideMerge(counting === undefined ? Queries.layer : Queries.layer.pipe(Layer.provide(counting.layer))),
    Layer.provideMerge(
      runtime(
        store,
        {},
        {
          connectors: fakeConnectors({ github }),
          agents: stormingAgents({ calls: CALLS, chunks: CHUNKS, size: SIZE, every: EVERY }),
          // Cards kept between reads as Althar keeps them, where it does; a test otherwise reads each afresh.
          ...keeping,
        },
      ),
    ),
    Layer.provideMerge(failuresLayer),
    Layer.provideMerge(Layer.succeed(Tracer.Tracer, traced.tracer)),
  )

const commandId = () => `cmd_${randomBytes(16).toString('hex')}`

const timedHere = <A, E, R>(effect: Effect.Effect<A, E, R>) =>
  Effect.gen(function* () {
    const began = performance.now()
    yield* effect
    return performance.now() - began
  })

/** Agents at work in other tasks: each given a turn of work as soon as it has none, as long as the run lasts. */
const working = (threads: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    for (let index = 0; ; index += 1) {
      for (const threadId of threads) {
        if (yield* sessions.busy(threadId)) continue
        const body = `Keep going ${index}. [storm]`
        const live = Option.isSome(yield* sessions.running(threadId))
        yield* Effect.ignore(sessions.send({ envelope: yield* Runtime.envelope('thread.send', { threadId, body }), threadId, body }))
        if (!live) yield* Effect.ignore(sessions.startLast(threadId))
      }
      yield* Effect.sleep(Duration.millis(500))
    }
  })

/** The change feed's rows after `from`, by what changed. */
const feedSince = (from: number) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ type: string; n: number }>`
      SELECT aggregate_type AS type, count(*) AS n FROM change_log WHERE cursor > ${from} GROUP BY aggregate_type ORDER BY n DESC`
    return Object.fromEntries(rows.map((row) => [row.type, row.n]))
  })

const sum = (values: Iterable<number>) => [...values].reduce((all, one) => all + one, 0)

/** What the windows read of their own, following the feed, by what, all windows together. */
const followed = (seen: ReadonlyArray<WindowStats>) => {
  const by = new Map<string, Array<number>>()
  for (const window of seen) for (const [what, times] of Object.entries(window.reads)) by.set(what, [...(by.get(what) ?? []), ...times])
  return by
}

/** The windows' whole reads, as against those of an item or a thread's head. */
const WHOLE = ['projects', 'home', 'board', 'edge.home', 'coordinator.whole', 'connections', 'rules', 'automations']

/** The runtime's spans for the reads the windows call, by the call's name. */
const READ_CALLS = /^(Get|List|Search)[A-Za-z]+$/

/**
 * What each window was sent and read for the changes it heard, and how soon: how many of its own reads each change cost,
 * what it was sent a minute (its watch's events and its reads' answers, as JSON), and the time from each change, as the
 * change feed dates it in the transaction that makes it, to the window hearing it, and to each of its screens having
 * read it (its read answered).
 */
const synced = (seen: ReadonlyArray<WindowStats>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    let low = Number.POSITIVE_INFINITY
    let high = 0
    for (const window of seen)
      for (const [cursor] of [...window.heard, ...Object.values(window.shown).flat()]) {
        low = Math.min(low, cursor)
        high = Math.max(high, cursor)
      }
    const dated =
      high === 0
        ? []
        : yield* sql<{
            cursor: number
            changedAt: string
          }>`SELECT cursor, changed_at FROM change_log WHERE cursor BETWEEN ${low} AND ${high}`
    const at = new Map(dated.map((row) => [row.cursor, Date.parse(row.changedAt)]))
    const after = (list: ReadonlyArray<readonly [number, number]>) =>
      summary(
        list.flatMap(([cursor, when]) => {
          const then = at.get(cursor)
          return then === undefined ? [] : [when - then]
        }),
      )
    return seen.map((window) => {
      const minutes = window.ms / 60_000
      const changes = sum(Object.values(window.changed))
      const reads = sum(Object.values(window.reads).map((list) => list.length))
      const watched = sum(Object.values(window.watched).map((one) => one.bytes))
      const answered = sum(Object.values(window.readBytes))
      return {
        name: window.name,
        changes,
        reads,
        readsPerChange: reads / Math.max(1, changes),
        itemsPerChange: sum(Object.values(window.items)) / Math.max(1, changes),
        sentKbPerMinute: watched / 1000 / minutes,
        readKbPerMinute: answered / 1000 / minutes,
        kbPerMinute: (watched + answered) / 1000 / minutes,
        heard: after(window.heard),
        shown: Object.fromEntries(Object.entries(window.shown).map(([what, list]) => [what, after(list)])),
      }
    })
  })

type Synced = Effect.Success<ReturnType<typeof synced>>

/** The rows of what the windows were sent and how soon, with no budget: a change is on every screen within 100 ms, as the plan holds it, once objects are sent. */
const syncRows = (phase: string, sync: Synced): ReadonlyArray<Row> =>
  sync.flatMap((window) => [
    counted(
      phase,
      'sync',
      `${window.name} reads per change`,
      window.readsPerChange,
      'n',
      `${window.reads} reads, ${window.changes} changes`,
    ),
    counted(phase, 'sync', `${window.name} items per change`, window.itemsPerChange, 'n'),
    counted(
      phase,
      'sync',
      `${window.name} KB a minute`,
      window.kbPerMinute,
      'KB/min',
      `${Math.round(window.sentKbPerMinute)} sent, ${Math.round(window.readKbPerMinute)} read`,
    ),
    timed(
      phase,
      'sync',
      `${window.name} change heard`,
      window.heard,
      null,
      'from when the change was noted (its changed_at, stamped as the ledger notes it, before its commit) to the window',
    ),
    ...Object.entries(window.shown).map(([what, lag]) =>
      timed(
        phase,
        'sync',
        `${window.name} change shown, ${what}`,
        lag,
        null,
        'from when the first change it shows was noted to its read answered; the plan holds 100 ms',
      ),
    ),
  ])

/** How busy the store was, and what it read for the windows, a second, from the spans since they were cleared. */
const runtimeRows = (phase: string, seconds: number, agents: number): ReadonlyArray<Row> => {
  const commits = traced.commits()
  const calls = traced.count(READ_CALLS)
  const statements = traced.count(STATEMENTS)
  return [
    counted(
      phase,
      'store',
      'commits',
      commits.all / seconds,
      '/s',
      `${commits.transactions} transactions, ${commits.alone} writes alone; ${commits.readOnly} that only read left out`,
    ),
    counted(phase, 'store', 'commits per agent-minute', (commits.all / Math.max(1, agents)) * (60 / seconds), 'n'),
    counted(phase, 'store', 'statements', statements.n / seconds, '/s'),
    counted(phase, 'store', 'statement ms', statements.ms / seconds, 'ms/s'),
    counted(phase, 'store', 'read calls', calls.n / seconds, '/s'),
    counted(phase, 'store', 'read call ms', calls.ms / seconds, 'ms/s', 'the runtime’s time on the windows’ reads, waits included'),
  ]
}

/** The change feed's rows per agent-minute, by what changed. */
const perAgentRows = (phase: string, feed: Readonly<Record<string, number>>, seconds: number, agents: number): ReadonlyArray<Row> => [
  counted(phase, 'per agent', 'change log rows a minute', (sum(Object.values(feed)) / Math.max(1, agents)) * (60 / seconds), 'n'),
  ...Object.entries(feed).map(([type, n]) =>
    counted(phase, 'per agent', `${type} rows a minute`, (n / Math.max(1, agents)) * (60 / seconds), 'n'),
  ),
]

describe.runIf(setting('ALTHAR_RUN', 'responsiveness') === 'responsiveness')('the runtime under load', () => {
  it.live(
    'answers the window as quickly busy as idle',
    () => {
      const { working: checkout, bare, github, checkouts } = onGitHub(() => hostMs, PROJECTS)
      return Effect.gen(function* () {
        const connections = yield* Connections
        const instance = yield* Instance
        const queries = yield* Queries
        const sessions = yield* Sessions
        const sql = yield* SqlClient.SqlClient
        const results: Record<string, unknown> = {}
        const rows: Array<Row> = []
        const skipped: Array<{ readonly what: string; readonly why: string }> = []
        const { follows: following, variant } = follows()
        say('the windows follow the feed as', JSON.stringify(variant))

        yield* connections.connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
        const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: checkout })
        const projectId = project.projectId
        const others: Array<string> = []
        for (const path of checkouts.slice(1))
          others.push((yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path })).projectId)
        /** How many of the agents work in each project: as evenly as they go, the first project's first. */
        const share = (at: number) => Math.floor(AGENTS / PROJECTS) + (at < AGENTS % PROJECTS ? 1 : 0)
        const seeding = performance.now()
        const made = yield* ready(projectId, 3 + share(0))
        const [long, shipped, pressed, ...first] = made
        if (long === undefined || shipped === undefined || pressed === undefined) return assert.fail('no tasks')
        const agents = [...first]
        for (const [at, other] of others.entries()) agents.push(...(yield* ready(other, share(at + 1))))
        const doneable = DONES > 0 ? yield* ready(projectId, DONES * PHASES.length, true) : []
        yield* lengthen(long.threadId, ITEMS, TURNS)
        const old = yield* settled(long, SETTLED)
        if (SESSIONS > 0 && SETTLED > 0) yield* ended(long, SESSIONS)
        const { cardEvery, threadId: coordinatorThread } = yield* lengthenCoordinator(projectId, COORDINATOR_ITEMS, [
          ...made.map((one) => one.taskId),
          ...doneable.map((one) => one.taskId),
          ...old,
        ])
        yield* history(CHANGES)
        hostMs = HOST_MS
        const page = yield* queries.coordinator(projectId)
        const seeded = {
          projects: PROJECTS,
          agents: agents.length,
          tasks: made.length + doneable.length + old.length + agents.length - first.length,
          open: made.length + doneable.length,
          items: ITEMS,
          turns: TURNS,
          coordinatorItems: COORDINATOR_ITEMS,
          // A card in so many of the coordinator's items, as it made them; and those its latest page holds, which a window
          // showing it reads again, one by one, on a change of its project's tasks.
          cardEvery,
          cardsOnPage: page.items.filter((item) => item.kind === 'task').length,
          changes: CHANGES,
          seconds: Math.round((performance.now() - seeding) / 1000),
        }
        say('seeded', seeded)

        // The project as the objects a client would hold: read through today's queries, and as encoded JSON, and weighed.
        if (OBJECTS) {
          yield* noted(projectId, instance.personId, NOTES)
          const held = yield* objects(projectId, coordinatorThread)
          results.objects = held
          say('objects', held)
          rows.push(
            counted('objects', 'objects', 'objects', held.objects, 'n', `${held.threads} threads, ${held.pages} pages of them`),
            counted('objects', 'objects', 'JSON', held.jsonBytes / 1e6, 'MB'),
            counted('objects', 'objects', 'held decoded', held.heapBytes / 1e6, 'MB', 'the heap they take, read back from their store'),
            counted('objects', 'objects', 'their store', held.storeBytes / 1e6, 'MB'),
            counted('objects', 'objects', 'read through queries', held.throughQueriesMs, 'ms'),
            counted(
              'objects',
              'objects',
              'read as objects',
              held.fromObjectsMs.p50,
              'ms',
              `the middle of 5; ${held.fromObjectsMs.min} to ${held.fromObjectsMs.max}`,
            ),
            ...Object.entries(held.byKind).flatMap(([kind, one]) => [
              counted('objects', kind, 'n', one.n, 'n'),
              counted('objects', kind, 'JSON', one.jsonBytes / 1000, 'KB', `${one.meanBytes} B each, at most ${one.maxBytes}`),
              counted('objects', kind, 'held decoded', one.heapBytes / 1000, 'KB'),
              counted('objects', kind, 'read through queries', one.readThroughQueriesMs, 'ms'),
            ]),
          )
        }

        // What each read starts, with nothing else at work: the git commands and the statements a read runs.
        yield* Effect.sleep(Duration.seconds(3))
        const quiet: Record<string, unknown> = {}
        const alone: ReadonlyArray<readonly [string, Effect.Effect<unknown, unknown>]> = [
          ['open', queries.thread(long.threadId, { fresh: true })],
          ['open again', queries.thread(long.threadId)],
          ['coordinator', queries.coordinator(projectId)],
          ['board', queries.board(projectId)],
          ['home', queries.home()],
        ]
        for (const [what, read] of alone) {
          started.clear()
          traced.clear()
          const ms = yield* timedHere(read)
          quiet[what] = { ms: Math.round(ms), sql: traced.count(/^sql:/), spawned: started.top(12), spans: traced.top(8) }
        }
        say('quiet', quiet)

        // The windows: the first on the project's screen, its board and its coordinator's thread, the second on the long
        // task's, and so on, each with the projects in its sidebar and the workspace held off screen; and the edge.
        const setups: Array<WindowSetup> = Array.from({ length: WINDOWS }, (_, index) => ({
          name: `window-${index + 1}`,
          kind: 'window' as const,
          projectId,
          follows: following,
          ...(index % 2 === 0
            ? { coordinator: true, shows: ['projects', 'board'] as const }
            : { thread: long.threadId, shows: ['projects'] as const }),
        }))
        if (EDGE !== '0') setups.push({ name: 'edge', kind: 'edge', projectId, follows: following, seen: EDGE !== 'hidden' })
        const windows = yield* openWindows(setups)
        // What this commit's app and API do, as the windows run them.
        const batched = following.batched && windows.features.items
        results.variant = {
          ...variant,
          api: windows.features,
          screens: setups.map((setup) => ({
            name: setup.name,
            shows: setup.shows ?? [],
            thread: setup.thread !== undefined,
            coordinator: setup.coordinator === true,
            seen: setup.seen,
          })),
        }
        say('and their API has', JSON.stringify(windows.features))
        const press = (method: string, payload: Record<string, unknown> = {}, want = false) =>
          windows.call(0, method, { commandId: commandId(), ...payload }, want)
        const read = (method: string, payload?: unknown, want = false) => windows.call(0, method, payload, want)

        // Agents at work in steps, idle, with only a rename, a board and a task opened again once a second besides.
        const plan = RAMP.flatMap((step) => (RAMP_STILL ? [[step, false] as const, [step, true] as const] : [[step, false] as const]))
        const tries = new Map<string, number>()
        for (let next = 0; next < plan.length; next += 1) {
          const [step, still] = plan[next]!
          const phase = still ? `ramp-${step}-still` : `ramp-${step}`
          const at = agents.slice(0, step)
          if (RAMP_QUIET !== '') yield* quietly('wait')
          const wall = Date.now()
          yield* windows.still(still)
          yield* windows.stats(true)
          counting?.read(true)
          traced.clear()
          started.clear()
          const from = yield* queries.cursor
          const delay = lag()
          const busy = yield* Effect.forkChild(working(at.map((one) => one.threadId)))
          const began = performance.now()
          const times = new Map<string, Array<number>>()
          const atWork: Array<number> = []
          const probe = (what: string, answer: Answer) => {
            if (answer.ms !== undefined) times.set(what, [...(times.get(what) ?? []), answer.ms])
          }
          for (let index = 0; performance.now() - began < RAMP_SECONDS * 1000; index += 1) {
            const tick = performance.now()
            if (RAMP_PROBES.has('rename'))
              probe('rename', yield* press('RenameTask', { taskId: pressed.taskId, title: `Pressed, ${phase} ${index}` }))
            if (RAMP_PROBES.has('board')) probe('board', yield* read('GetBoard', { projectId }))
            if (RAMP_PROBES.has('task')) probe('task open again', yield* read('GetThread', { threadId: long.threadId }))
            atWork.push(sum(yield* Effect.forEach(at, (one) => Effect.map(sessions.busy(one.threadId), (working) => (working ? 1 : 0)))))
            const left = 1000 - (performance.now() - tick)
            if (left > 0) yield* Effect.sleep(Duration.millis(left))
          }
          const loopDelay = delay.read()
          yield* Fiber.interrupt(busy)
          const seconds = (performance.now() - began) / 1000
          const to = yield* queries.cursor
          const feed = yield* feedSince(from)
          const seen = yield* windows.stats(true)
          const sync = yield* synced(seen)
          const cards = cardsWorkedOut()
          const inTurn = sum(atWork) / Math.max(1, atWork.length)
          const measured = {
            agents: step,
            atWork: Math.round(inTurn * 10) / 10,
            seconds: Math.round(seconds),
            feed,
            rows: to - from,
            commits: traced.commits(),
            cards: cards.n,
            reads: Object.fromEntries([...times].map(([what, list]) => [what, summary(list)])),
            eventLoopDelay: loopDelay,
            sync,
            spans: traced.top(20),
            spawned: started.top(10),
            ...(counting === undefined ? {} : { cardReads: counting.read(true) }),
          }
          const tried = (tries.get(phase) ?? 0) + 1
          tries.set(phase, tried)
          if (RAMP_QUIET !== '' && tried < 3 && !(yield* quietly(`since ${wall}`))) {
            say(`${phase}: something else was at work, so it is taken again`)
            for (const one of at) yield* idle(one.threadId)
            yield* Effect.sleep(Duration.seconds(2))
            next -= 1
            continue
          }
          results[phase] = { ...measured, tries: tried }
          say(JSON.stringify({ phase, tries: tried, ...measured }, null, 1))
          rows.push(
            ...loop(phase, 'loop', loopDelay),
            timed(phase, 'command', 'rename', summary(times.get('rename') ?? [])),
            timed(phase, 'read', 'board', summary(times.get('board') ?? [])),
            timed(phase, 'read', 'task open again', summary(times.get('task open again') ?? [])),
            counted(phase, 'activity', 'agents given work', step, 'n'),
            counted(phase, 'activity', 'agents in a turn', inTurn, 'n', 'the mean of a look each second'),
            counted(phase, 'activity', 'change log rows', (to - from) / seconds, '/s'),
            counted(phase, 'activity', 'cards worked out', cards.n / seconds, '/s'),
            ...runtimeRows(phase, seconds, inTurn),
            ...perAgentRows(phase, feed, seconds, inTurn),
            ...syncRows(phase, sync),
          )
          // Their turns over, before the next step is timed.
          for (const one of at) yield* idle(one.threadId)
          yield* Effect.sleep(Duration.seconds(2))
        }
        yield* windows.still(false)

        for (const [at, phase] of PHASES.entries()) {
          const load =
            phase === 'idle' ? undefined : stress(phase === 'load-bg' ? ('background' satisfies Priority) : 'normal', CORES, DISKS)
          // Its processes take a moment to take the cores.
          yield* Effect.sleep(Duration.seconds(2))
          // What one tool call's update makes the runtime and the windows do, before the agents start, once all is at rest:
          // on the task the second window has open, so its screen reads what changed as it would.
          const amplification = yield* amplify(long, projectId, phase, windows.stats)
          yield* windows.stats(true)
          traced.clear()
          started.clear()
          counting?.read(true)
          const from = yield* queries.cursor
          const began = performance.now()
          const delay = lag()
          const still = stalls()
          const profile = PROFILE ? yield* Effect.promise(profiled) : undefined
          const busy = yield* Effect.forkChild(working(agents.map((one) => one.threadId)))
          // The agents at work before anything is timed.
          yield* Effect.sleep(Duration.seconds(2))

          const times = new Map<string, Array<number>>()
          const failures = new Map<string, { n: number; why: string }>()
          const missing = new Set<string>()
          const keep = (what: string, answer: Answer) => {
            if (answer.missing === true) return void missing.add(what)
            if (answer.ok !== true)
              failures.set(what, { n: (failures.get(what)?.n ?? 0) + 1, why: failures.get(what)?.why ?? answer.error ?? '' })
            if (answer.ms !== undefined) times.set(what, [...(times.get(what) ?? []), answer.ms])
            return answer
          }

          // What a window waits on, as the person opens it: each from the window, to its answer.
          const opened = yield* read('GetThread', { threadId: long.threadId, limit: BURST }, true)
          // Its newest items: as many as `BURST`, whatever the page held.
          const latest = ((opened.value as { items?: ReadonlyArray<{ id: string }> } | undefined)?.items ?? [])
            .map((item) => item.id)
            .slice(-BURST)
          for (let index = 0; index < REPEATS; index += 1) {
            keep('task open', yield* read('GetThread', { threadId: long.threadId, fresh: true }))
            keep('task open again', yield* read('GetThread', { threadId: long.threadId }))
            keep('coordinator open', yield* read('GetCoordinator', { projectId }))
            keep('board', yield* read('GetBoard', { projectId }))
            keep('home', yield* read('GetHome', {}))
            keep('projects', yield* read('ListProjects'))
            // The items a screen reads of what changed, as this commit's screens read them: in one call, or one call each.
            if (batched) keep('item burst', yield* read('GetThreadItems', { threadId: long.threadId, itemIds: latest }))
            else {
              const burst = yield* windows.burst(
                0,
                'GetThreadItem',
                latest.map((itemId) => ({ threadId: long.threadId, itemId })),
              )
              keep('item burst', burst)
              for (const ms of burst.each ?? []) times.set('item', [...(times.get('item') ?? []), ms])
            }
            keep('search', yield* read('SearchTasks', { text: 'retry' }))
            keep('settings', yield* read('GetSettings', {}))
            keep('rules', yield* read('GetProjectRules', { projectId }))
          }

          // The model picker in full: what it reads as it opens and again after each change, and its two changes, each
          // a model's default effort set and a model switched off or on again.
          const catalog = yield* read('GetModels', {}, true)
          const offered = (
            (catalog.value ?? []) as ReadonlyArray<{
              agentId: string
              models: ReadonlyArray<{ id: string; efforts?: ReadonlyArray<{ id: string }> }>
            }>
          ).flatMap((agent) => agent.models.map((model) => ({ agentId: agent.agentId, model })))
          const tuned = offered.find((one) => (one.model.efforts?.length ?? 0) > 0) ?? offered[0]
          for (let index = 0; index < PRESSES; index += 1) {
            keep('models', yield* read('GetModels', {}))
            if (tuned === undefined) continue
            const efforts = tuned.model.efforts ?? []
            const effort = efforts[index % Math.max(1, efforts.length)]?.id ?? 'high'
            keep('default effort', yield* press('SetDefaultEffort', { agentId: tuned.agentId, model: tuned.model.id, effort }))
            keep(
              'model switched',
              yield* press('SetModelBlocked', { agentId: tuned.agentId, model: tuned.model.id, blocked: index % 2 === 0 }),
            )
          }
          if (tuned !== undefined) yield* press('SetModelBlocked', { agentId: tuned.agentId, model: tuned.model.id, blocked: false })

          // Presses, from the call to its answer, while the agents work and the windows read behind them.
          const head = yield* read('GetThread', { threadId: pressed.threadId, limit: 0 }, true)
          const models = (head.value as { session?: { models?: ReadonlyArray<string> } | null } | undefined)?.session?.models ?? []
          for (let index = 0; index < PRESSES; index += 1) {
            keep('rename', yield* press('RenameTask', { taskId: pressed.taskId, title: `Pressed, ${phase} ${index}` }))
            if (models.length > 0)
              keep('set model', yield* press('SetModel', { threadId: pressed.threadId, model: models[index % models.length] }))
            // Said to its lead, which works on it until it is stopped; said again while it works, which waits its turn, and
            // taken back; and the turn stopped.
            yield* idle(pressed.threadId)
            const live = Option.isSome(yield* sessions.running(pressed.threadId))
            keep(
              'send',
              yield* press('Send', {
                threadId: pressed.threadId,
                body: `Look again, ${phase} ${index}. [storm:until-stopped]`,
                disposition: 'after_current',
              }),
            )
            if (!live) yield* Effect.ignore(sessions.startLast(pressed.threadId))
            yield* until(sessions.busy(pressed.threadId), (working) => working, 'the turn under way')
            keep(
              'send queued',
              yield* press('Send', { threadId: pressed.threadId, body: `And then this, ${phase} ${index}.`, disposition: 'after_current' }),
            )
            // Which item waits, read from the store: what the window would hold of it, without a read of its own to time.
            const [queued] = yield* sql<{ id: string }>`
              SELECT i.id FROM thread_items i JOIN user_inputs u ON u.id = i.user_input_id
              WHERE i.thread_id = ${pressed.threadId} AND u.state = 'queued' ORDER BY i.sequence DESC LIMIT 1`
            if (queued === undefined) failures.set('take back', { n: (failures.get('take back')?.n ?? 0) + 1, why: 'nothing queued' })
            else keep('take back', yield* press('TakeBack', { itemId: queued.id }))
            keep('interrupt', yield* press('Interrupt', { threadId: pressed.threadId }))
            yield* idle(pressed.threadId)
          }
          // Done, on tasks whose lead built nothing, which it settles as they are.
          for (const task of doneable.slice(at * DONES, (at + 1) * DONES)) {
            keep('done', yield* press('MarkTaskDone', { taskId: task.taskId }))
            yield* press('SettledWithOnePress', { taskId: task.taskId, action: 'done' })
          }
          // Ship: what the person asked of the lead after its review, committed in a turn and held for it.
          const answered: Array<number> = []
          const up: Array<number> = []
          for (let index = 0; index < SHIPS; index += 1) {
            const body = `Tidy it, ${phase} ${index}. tidy pls [lead:commit]`
            const live = Option.isSome(yield* sessions.running(shipped.threadId))
            yield* sessions.send({
              envelope: yield* Runtime.envelope('thread.send', { threadId: shipped.threadId, body }),
              threadId: shipped.threadId,
              body,
            })
            if (!live) yield* Effect.ignore(sessions.startLast(shipped.threadId))
            yield* until(
              sql<{ heldAt: string | null }>`SELECT held_at FROM folders WHERE task_id = ${shipped.taskId}`,
              (rows) => rows[0]?.heldAt != null,
              'the commit held',
            )
            yield* idle(shipped.threadId)
            const before = git(bare, 'rev-parse', shipped.branch)
            const pressedAt = performance.now()
            const shipping = keep('ship answered', yield* press('Ship', { taskId: shipped.taskId }))
            if (shipping?.ms !== undefined) answered.push(shipping.ms)
            // Up once the host has the branch as it is here: what the turn committed, and anything the round added.
            yield* until(
              Effect.sync(() => {
                const there = git(bare, 'rev-parse', shipped.branch)
                return there !== before && there === git(shipped.path, 'rev-parse', 'HEAD')
              }),
              (up) => up,
              'the commit on the host',
            )
            up.push(performance.now() - pressedAt)
            yield* until(
              sql<{ state: string }>`SELECT state FROM runs WHERE task_id = ${shipped.taskId} ORDER BY created_at DESC, rowid DESC LIMIT 1`,
              (rows) => rows[0]?.state !== 'running',
              'the ship over',
            )
            yield* idle(shipped.threadId)
          }

          const loopDelay = delay.read()
          still.stop()
          const cpu = profile === undefined ? undefined : yield* Effect.promise(() => profile.stop())
          yield* Fiber.interrupt(busy)
          const seconds = (performance.now() - began) / 1000
          const to = yield* queries.cursor
          const feed = yield* feedSince(from)
          const seen = yield* windows.stats(true)
          const sync = yield* synced(seen)
          const commits = traced.commits()
          const cardRead = counting?.read(true)
          const reads = followed(seen)
          const named = traced.named()
          const phaseSpans = traced.top(30)
          const phaseSpawns = started.top(30)
          const rounds = cardRounds()
          const cards = cardsWorkedOut()
          const per = (n: number) => n / seconds
          const itemsRead = sum(seen.flatMap((window) => Object.values(window.items)))
          const marked = (what: string) => sum(seen.map((window) => window.marked[what] ?? 0))

          // The agents' turns over, before the next phase's are timed.
          for (const one of [pressed, ...agents]) yield* idle(one.threadId)

          load?.stop()
          const of = (what: string) => summary(times.get(what) ?? [])
          results[phase] = {
            seconds: Math.round(seconds),
            reads: Object.fromEntries([...times].map(([what, list]) => [what, summary(list)])),
            failed: Object.fromEntries(failures),
            missing: [...missing],
            shipUp: summary(up),
            windows: Object.fromEntries(
              seen.map((window) => [
                window.name,
                {
                  reads: Object.fromEntries(Object.entries(window.reads).map(([what, list]) => [what, summary(list)])),
                  items: window.items,
                  marked: window.marked,
                  failed: window.failed,
                  watched: window.watched,
                  changed: window.changed,
                  broke: window.broke,
                },
              ]),
            ),
            activity: {
              agents: agents.length,
              feed,
              rows: to - from,
              rounds: rounds === undefined ? null : { n: rounds.n, by: rounds.by },
              cards,
              named: Object.fromEntries(Object.entries(named).map(([name, list]) => [name, summary(list)])),
            },
            amplification,
            sync,
            commits,
            ...(cardRead === undefined ? {} : { cardReads: cardRead }),
            eventLoopDelay: loopDelay,
            spans: phaseSpans,
            spawned: phaseSpawns,
            longTransactions: traced.long(),
            stalls: still.windows(),
            ...(cpu === undefined ? {} : { cpu: cpu.top, stalledOn: stalledOn(cpu.profile, still.windows()) }),
          }
          say(JSON.stringify({ phase, ...(results[phase] as object) }, null, 1))

          // Its rows: what a window waits on, the presses, the windows' own reads, the loop, the agents' work and what it costs.
          for (const what of [
            'task open',
            'task open again',
            'coordinator open',
            'board',
            'home',
            'projects',
            'item',
            'search',
            'settings',
            'rules',
            'models',
          ])
            rows.push(
              timed(
                phase,
                'read',
                what,
                of(what),
                BUDGETS.call,
                missing.has(what)
                  ? 'no such call on this commit'
                  : what === 'item' && batched
                    ? 'a screen reads items in one call here: the item burst'
                    : undefined,
              ),
            )
          rows.push(
            timed(
              phase,
              'read',
              'item burst',
              of('item burst'),
              batched ? BUDGETS.call : null,
              `${latest.length} items at once, ${batched ? 'in one call' : 'one call each, all answered'}`,
            ),
          )
          for (const what of [
            'rename',
            'set model',
            'default effort',
            'model switched',
            'send',
            'send queued',
            'take back',
            'interrupt',
            'done',
            'ship answered',
          ])
            rows.push(
              timed(
                phase,
                'command',
                what,
                of(what),
                BUDGETS.call,
                failures.has(what) ? `${failures.get(what)?.n} failed: ${failures.get(what)?.why.slice(0, 60)}` : undefined,
              ),
            )
          rows.push(timed(phase, 'command', 'ship up', summary(up), null, 'to its commit on the host'))
          for (const what of [...reads.keys()].sort()) rows.push(timed(phase, 'window', what, summary(reads.get(what) ?? [])))
          rows.push(...loop(phase, 'loop', loopDelay))
          rows.push(
            ...runtimeRows(phase, seconds, agents.length),
            ...perAgentRows(phase, feed, seconds, agents.length),
            ...syncRows(phase, sync),
          )
          if (cardRead !== undefined)
            for (const [what, n] of Object.entries(cardRead)) rows.push(counted(phase, 'reads besides the store', what, n / seconds, '/s'))
          rows.push(counted(phase, 'activity', 'agents at work', agents.length, 'n'))
          rows.push(counted(phase, 'activity', 'change log rows', per(to - from), '/s'))
          rows.push(counted(phase, 'activity', 'card notifies', per(feed.card ?? 0), '/s'))
          rows.push(
            counted(
              phase,
              'activity',
              'card rounds',
              rounds === undefined ? undefined : per(rounds.n),
              '/s',
              rounds?.by ?? 'no span names a round, and its look at the feed is shared with reads here',
            ),
          )
          rows.push(counted(phase, 'activity', 'cards worked out', per(cards.n), '/s', `by ${cards.by}`))
          if (cards.spans !== undefined) {
            rows.push(counted(phase, 'activity', 'cards worked out, by span', per(cards.spans), '/s', 'Queries.card'))
            rows.push(counted(phase, 'activity', 'cards worked out and kept', per(cards.kept ?? 0), '/s'))
          }
          if (rounds?.times !== undefined) rows.push(timed(phase, 'activity', 'card round', summary(rounds.times), null, rounds.by))
          else {
            rows.push(counted(phase, 'activity', 'card round', undefined, 'ms', 'no span names a round on this commit'))
            if (at === 0)
              skipped.push({
                what: 'card round duration',
                why: 'no span names the card watcher’s round on this commit (Queries `cardsMoved`): rounds counted by their statement where it is theirs alone',
              })
          }
          rows.push(counted(phase, 'activity', 'whole re-reads', per(sum(WHOLE.map((what) => reads.get(what)?.length ?? 0))), '/s'))
          for (const what of ['board', 'home', 'projects', 'edge.home'])
            rows.push(counted(phase, 'activity', `${what} re-reads`, per(reads.get(what)?.length ?? 0), '/s'))
          // Those only marked: off screen, or the edge hidden, to be read as they next show.
          for (const what of ['board', 'home', 'projects', 'edge.home'])
            if (marked(what) > 0) rows.push(counted(phase, 'activity', `${what} marked`, per(marked(what)), '/s'))
          rows.push(counted(phase, 'activity', 'items re-read', per(itemsRead), '/s'))
          rows.push(
            counted(
              phase,
              'activity',
              'item read calls',
              per(sum([...reads].filter(([what]) => what.endsWith('.item') || what.endsWith('.items')).map(([, list]) => list.length))),
              '/s',
              batched ? 'several items a call' : 'one item a call',
            ),
          )
          for (const window of seen) {
            const streamed = window.watched.Streaming ?? { n: 0, bytes: 0 }
            const all = Object.values(window.watched)
            rows.push(counted(phase, 'fan-out', `${window.name} events`, sum(all.map((one) => one.n)) / (window.ms / 1000), '/s'))
            rows.push(counted(phase, 'fan-out', `${window.name} KB`, sum(all.map((one) => one.bytes)) / 1000 / (window.ms / 1000), 'KB/s'))
            rows.push(counted(phase, 'fan-out', `${window.name} streaming events`, streamed.n / (window.ms / 1000), '/s'))
            rows.push(counted(phase, 'fan-out', `${window.name} streaming KB`, streamed.bytes / 1000 / (window.ms / 1000), 'KB/s'))
            if (window.broke !== null) rows.push(counted(phase, 'fan-out', `${window.name} broke`, 1, 'n', window.broke.slice(0, 80)))
          }
          if (amplification === undefined)
            rows.push(counted(phase, 'amplification', 'one tool call update', undefined, 'n', 'no session to update'))
          else
            for (const [what, value] of Object.entries(amplification.counts))
              rows.push(
                counted(
                  phase,
                  'amplification',
                  what,
                  value,
                  what.endsWith('ms') || what === 'settled in' ? 'ms' : what.endsWith('per s') ? '/s' : 'n',
                  what === 'settled in' && !(amplification.atRest && amplification.settled)
                    ? `the runtime ${amplification.atRest ? 'never settled after it' : 'was not at rest before it'}`
                    : what === 'card rounds' && value === undefined
                      ? 'no span names a round, and its look at the feed is shared with reads here'
                      : undefined,
                ),
              )
          yield* Effect.sleep(Duration.seconds(2))
        }

        results.version = 1
        // Where it ran: the checkout's commit, or what `ALTHAR_COMMIT` names, for a tree that isn't a checkout.
        results.commit =
          process.env.ALTHAR_COMMIT ??
          Effect.runSync(
            Effect.orElseSucceed(
              Effect.try(() => git(import.meta.dirname, 'rev-parse', 'HEAD')),
              () => 'unknown',
            ),
          )
        results.settings = {
          // Whether cards are kept between reads: null on a commit that keeps none.
          keepCards: keptFor === undefined ? null : KEEP,
          phases: PHASES,
          repeats: REPEATS,
          presses: PRESSES,
          ships: SHIPS,
          dones: DONES,
          windows: WINDOWS,
          edge: EDGE,
          agents: AGENTS,
          projects: PROJECTS,
          places: Number(process.env.ALTHAR_PLACES ?? '0') || null,
          ramp: RAMP,
          rampSeconds: RAMP_SECONDS,
          rampProbes: [...RAMP_PROBES],
          rampStill: RAMP_STILL,
          rampQuiet: RAMP_QUIET !== '',
          countReads: COUNT_READS,
          storm: { calls: CALLS, chunks: CHUNKS, size: SIZE, every: EVERY },
          burst: BURST,
          stress: { cores: CORES, disks: DISKS },
          hostMs: HOST_MS,
          cores: cpus().length,
        }
        results.seeded = seeded
        results.quiet = quiet
        results.skipped = skipped
        results.summary = rows
        const over = rows.filter((row) => row.verdict === 'OVER')
        say(
          `\n${table(rows)}\n\n${over.length} over budget${skipped.length === 0 ? '' : `; not measured here: ${skipped.map((one) => one.what).join(', ')}`}`,
        )
        mkdirSync(dirname(OUT), { recursive: true })
        writeFileSync(OUT, JSON.stringify(results, null, 2))
        say(`written to ${OUT}`)
        if (STRICT)
          assert.deepStrictEqual(
            over.map((row) => row.id),
            [],
            'every measurement within its budget',
          )
      }).pipe(
        Effect.scoped,
        Effect.provide(runtimeWith(github)),
        // The time, where the run counts its reads: every fiber's clock, made from this one's.
        (effect) => (counting === undefined ? effect : counting.clock(effect)),
        // Its store goes once the runtime has closed it: hundreds of MB at the person's size.
        Effect.ensuring(Effect.sync(() => rmSync(dirname(store), { recursive: true, force: true }))),
      )
    },
    // An hour unless it says: a wait gives up near it, so a short one, for a run that tries a setting, fails sooner.
    Number(setting('ALTHAR_MINUTES', '60')) * 60_000,
  )
})

/**
 * What follows one tool call's update in a task, written as its session writes it (store/threads/threads.ts `recorder`): the change
 * feed's rows it makes, the cards worked out again, the statements run, the git processes started and the windows' reads,
 * until nothing more comes; with no agent at work, so all of it is the update's, but for what the runtime does on its
 * timers, counted for as long before it as `idle sql` and `idle git`.
 */
const amplify = (
  task: Made,
  projectId: string,
  phase: string,
  windowStats: (reset: boolean) => Effect.Effect<ReadonlyArray<WindowStats>>,
) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const queries = yield* Queries
    const [session] = yield* sql<{
      id: string
    }>`SELECT id FROM provider_sessions WHERE thread_id = ${task.threadId} ORDER BY rowid DESC LIMIT 1`
    if (session === undefined) return undefined
    const writer = recorder({ projectId: projectId as never, threadId: task.threadId, sessionId: session.id })
    const toolCallId = `probe-${phase}-${randomBytes(4).toString('hex')}`
    yield* writer.record({
      _tag: 'ToolCall',
      toolCallId,
      title: 'Read README.md',
      kind: 'read',
      status: 'in_progress',
      rawInput: { path: 'README.md' },
    })
    /**
     * Until nothing has been recorded, no process started and no window read for `ms`, or `most` ms have gone: when the
     * last of it happened, and whether it all stopped.
     */
    const settle = (ms: number, most: number) =>
      Effect.gen(function* () {
        const now = () =>
          Effect.gen(function* () {
            const reads = sum((yield* windowStats(false)).map((window) => sum(Object.values(window.reads).map((list) => list.length))))
            // A statement of its own, which the count of what the update cost leaves out.
            const [top] = yield* sql<{ probe: number | null }>`SELECT max(cursor) AS probe FROM change_log`
            return `${top?.probe ?? 0} ${reads} ${started.count()}`
          })
        let last = { said: yield* now(), at: performance.now() }
        const began = performance.now()
        while (performance.now() - last.at < ms && performance.now() - began < most) {
          yield* Effect.sleep(Duration.millis(50))
          const said = yield* now()
          if (said !== last.said) last = { said, at: performance.now() }
        }
        return { at: last.at, still: performance.now() - last.at >= ms }
      })
    // At rest first: what the agents set going, reviews and rounds among it, over.
    const rest = yield* settle(1_500, 60_000)
    // What the runtime does on its own, for as long, with nothing to do.
    traced.clear()
    started.clear()
    const quietFor = performance.now()
    yield* Effect.sleep(Duration.seconds(1))
    const idleSql = traced.count(STATEMENTS).n / ((performance.now() - quietFor) / 1000)
    const idleGit = started.count(/^git/) / ((performance.now() - quietFor) / 1000)
    traced.clear()
    started.clear()
    yield* windowStats(true)
    const from = yield* queries.cursor
    const began = performance.now()
    yield* writer.record({ _tag: 'ToolCallUpdate', toolCallId, status: 'completed', rawOutput: { lines: 40 } })
    const wrote = performance.now() - began
    const over = yield* settle(800, 20_000)
    const feed = yield* feedSince(from)
    const after = yield* windowStats(true)
    const seen = followed(after)
    const reads = (matching: (what: string) => boolean) => sum([...seen].filter(([what]) => matching(what)).map(([, list]) => list.length))
    const cards = cardsWorkedOut()
    const counts: Readonly<Record<string, number | undefined>> = {
      'change log rows': sum(Object.values(feed)),
      'card notifies': feed.card ?? 0,
      'sql statements': traced.count(STATEMENTS).n,
      'sql ms': traced.count(STATEMENTS).ms,
      'card computations': cards.n,
      ...(cards.spans === undefined ? {} : { 'card computations, by span': cards.spans, 'cards kept': cards.kept }),
      'card rounds': cardRounds()?.n,
      'git processes': started.count(/^git/),
      'window whole re-reads': reads((what) => WHOLE.includes(what)),
      'window items re-read': sum(after.flatMap((window) => Object.values(window.items))),
      'window item read calls': reads((what) => what.endsWith('.item') || what.endsWith('.items')),
      'window head re-reads': reads((what) => what.endsWith('.head')),
      'idle sql per s': idleSql,
      'idle git per s': idleGit,
      'write ms': wrote,
      'settled in': over.at - began,
    }
    return {
      counts,
      atRest: rest.still,
      settled: over.still,
      feed,
      reads: Object.fromEntries([...seen].map(([what, list]) => [what, summary(list)])),
      cardComputationsBy: cards.by,
      spans: traced.top(20),
      spawned: started.top(10),
    }
  })
