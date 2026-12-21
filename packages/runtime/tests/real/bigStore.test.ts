import { randomBytes } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { StatementSync } from 'node:sqlite'
import { monitorEventLoopDelay } from 'node:perf_hooks'
import { MessageChannel, Worker } from 'node:worker_threads'

import { Api, clientProtocol, emitterPort } from '@althar/contracts'
import { describe, it } from '@effect/vitest'
import { Context, Duration, Effect, Layer } from 'effect'
import { RpcClient } from 'effect/rpc'
import { SqlClient } from 'effect/sql'

import { connection, services } from '../../src/api/api'
import * as Runtime from '../../src/runtime'
import { Folders } from '../../src/workspace/projects/folders'
import { Projects } from '../../src/workspace/projects/projects'
import { Secrets } from '../../src/connections/secrets'
import { fakeAgents, fakeConnectors, repository, ROOMY, until } from '../support/support'
import { profiled, stalledOn, stalls } from './load'

/*
 * Home on a store the size of the person's (3 GB), run by hand:
 *
 *   cd packages/runtime
 *   ALTHAR_BIG_STORE=/tmp/big bunx vp test run --config vite.real.config.ts tests/real/bigStore.test.ts
 *
 * The store is made once in ALTHAR_BIG_STORE and kept, so a later run times the same one; without it, one is made and
 * dropped. It holds a few projects, each with its tasks and a long history of tool calls and messages in their threads
 * (ALTHAR_BIG_ITEMS, a million by default, about 2 KB each), observations of their pull requests, and the change feed's
 * rows. Then a window opens as the app does at start, every call it makes at once, and each is timed, with how late the
 * runtime's loop ran and every statement on the writer (the runtime's own thread) that took long, by its SQL.
 */

const ITEMS = Number(process.env.ALTHAR_BIG_ITEMS ?? '1000000')
const PROJECTS = Number(process.env.ALTHAR_BIG_PROJECTS ?? '4')
const TASKS = Number(process.env.ALTHAR_BIG_TASKS ?? '60')
const OBSERVATIONS = Number(process.env.ALTHAR_BIG_OBSERVATIONS ?? '300000')
const CHANGES = Number(process.env.ALTHAR_BIG_CHANGES ?? '2000000')
/** A writer statement longer than this is named. */
const SLOW_MS = Number(process.env.ALTHAR_BIG_SLOW_MS ?? '20')
const ROUNDS = Number(process.env.ALTHAR_BIG_ROUNDS ?? '3')

const kept = process.env.ALTHAR_BIG_STORE
const folder = kept ?? mkdtempSync(join(tmpdir(), 'althar-big-'))
mkdirSync(folder, { recursive: true })
const database = join(folder, 'althar.sqlite')
const made = existsSync(database)

/** Each writer statement that took long, by its SQL's first words, in this process's thread (the readers are workers). */
const slow = new Map<string, { n: number; ms: number; worst: number }>()
const watch = (method: 'all' | 'get' | 'run' | 'iterate') => {
  const prototype = StatementSync.prototype as unknown as Record<string, (...args: Array<unknown>) => unknown>
  const original = prototype[method]
  if (original === undefined) return
  prototype[method] = function (this: StatementSync, ...args: Array<unknown>) {
    const at = performance.now()
    try {
      return original.apply(this, args)
    } finally {
      const ms = performance.now() - at
      if (ms > SLOW_MS) {
        const key = this.sourceSQL.replace(/\s+/g, ' ').trim().slice(0, 220)
        if (ms > 100) console.warn(`A writer statement took ${Math.round(ms)} ms: ${key}`)
        const one = slow.get(key) ?? { n: 0, ms: 0, worst: 0 }
        slow.set(key, { n: one.n + 1, ms: one.ms + ms, worst: Math.max(one.worst, ms) })
      }
    }
  }
}
for (const method of ['all', 'get', 'run', 'iterate'] as const) watch(method)

/**
 * Each reader statement that took long, by its SQL: the time from its answer back to the one before it from the same
 * worker, or to when it was sent where the worker was idle, so what it waited behind isn't counted as its own.
 */
const slowReads = new Map<string, { n: number; ms: number; worst: number }>()
{
  const sent = new WeakMap<Worker, Map<number, { query: string; at: number }>>()
  const lastAnswer = new WeakMap<Worker, number>()
  const post = Reflect.get(Worker.prototype, 'postMessage') as Worker['postMessage']
  Worker.prototype.postMessage = function (this: Worker, message: unknown, ...rest: Array<never>) {
    const asked = message as { id?: number; query?: string }
    if (typeof asked.id === 'number' && typeof asked.query === 'string') {
      const mine = sent.get(this) ?? new Map()
      mine.set(asked.id, { query: asked.query, at: performance.now() })
      sent.set(this, mine)
    }
    return post.call(this, message, ...rest)
  }
  const on = Reflect.get(Worker.prototype, 'on') as Worker['on']
  Worker.prototype.on = function (this: Worker, event: string | symbol, listener: (...args: Array<any>) => void) {
    if (event !== 'message') return on.call(this, event, listener)
    return on.call(this, event, (reply: { id?: number }, ...rest: Array<unknown>) => {
      const job = typeof reply?.id === 'number' ? sent.get(this)?.get(reply.id) : undefined
      if (job !== undefined && reply.id !== undefined) {
        sent.get(this)?.delete(reply.id)
        const now = performance.now()
        const ms = now - Math.max(job.at, lastAnswer.get(this) ?? 0)
        lastAnswer.set(this, now)
        if (ms > SLOW_MS) {
          const key = job.query.replace(/\s+/g, ' ').trim().slice(0, 220)
          if (ms > 100) console.warn(`A reader statement took ${Math.round(ms)} ms: ${key}`)
          const one = slowReads.get(key) ?? { n: 0, ms: 0, worst: 0 }
          slowReads.set(key, { n: one.n + 1, ms: one.ms + ms, worst: Math.max(one.worst, ms) })
        }
      }
      listener(reply, ...rest)
    })
  } as typeof Worker.prototype.on
}

const command = () => ({ commandId: `cmd_${randomBytes(16).toString('hex')}` })

const TEXT = 'All 42 tests passed. '.repeat(90)

/** A project's threads made long: tool calls (one in forty stopped by the sandbox), messages and thoughts, over sixty days. */
const inflate = (projectId: string, items: number) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const threads = yield* sql<{ id: string }>`SELECT id FROM threads WHERE project_id = ${projectId}`
    const per = Math.ceil(items / Math.max(1, threads.length))
    for (const [index, thread] of threads.entries()) {
      const [{ top } = { top: 0 }] = yield* sql<{ top: number | null }>`
        SELECT coalesce(max(sequence), 0) AS top FROM thread_items WHERE thread_id = ${thread.id}`
      for (let from = 0; from < per; from += 50_000) {
        const count = Math.min(50_000, per - from)
        yield* sql.unsafe(
          `WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?)
           INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, tool_call_id, content, created_at)
           SELECT 'item_' || lower(hex(randomblob(16))), ?, ?, ? + i,
             CASE i % 4 WHEN 0 THEN 'agent_message' WHEN 1 THEN 'agent_thought' ELSE 'tool_call' END,
             CASE WHEN i % 4 IN (2, 3) THEN 'call-' || ? || '-' || (? + i) END,
             CASE i % 4
               WHEN 0 THEN json_object('text', ?)
               WHEN 1 THEN json_object('text', substr(?, 1, 400))
               ELSE json_object('toolCallId', 'call-' || (? + i), 'title', 'bun run test', 'kind', 'execute',
                 'status', 'completed', 'rawInput', json_object('command', 'bun run test --filter runtime'),
                 'content', json_array(json_object('type', 'content', 'content', json_object('type', 'text', 'text', ?))),
                 'stopped', CASE WHEN i % 40 = 2 THEN 'network' END)
             END,
             strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-' || ((? + i) % 86400 * 60) || ' seconds')
           FROM n`,
          [count, projectId, thread.id, (top ?? 0) + from, `${index}`, from, TEXT, TEXT, from, TEXT, index * per + from],
        )
      }
    }
  })

const seed = (sql: SqlClient.SqlClient, projectId: string) =>
  Effect.gen(function* () {
    yield* sql.unsafe(
      `WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?)
       INSERT INTO observations (id, project_id, subject_type, subject_id, kind, payload, source, observed_at)
       SELECT 'obs_' || lower(hex(randomblob(16))), ?, 'pull_request', 'pr_' || (i % 500),
         CASE WHEN i % 200 = 0 THEN 'bot_spoke' ELSE 'check_run' END,
         json_object('id', ? || '-' || i, 'login', 'coderabbitai[bot]', 'name', 'CodeRabbit', 'summary', substr(?, 1, 600)), 'github',
         strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-' || i || ' seconds')
       FROM n`,
      [Math.round(OBSERVATIONS / PROJECTS), projectId, projectId, TEXT],
    )
  })

const opened = Effect.gen(function* () {
  const root = join(folder, 'root')
  mkdirSync(root, { recursive: true })
  const channel = new MessageChannel()
  yield* Effect.addFinalizer(() =>
    Effect.sync(() => {
      channel.port1.close()
      channel.port2.close()
    }),
  )
  const context = yield* Layer.build(
    services({
      database,
      worktreeRoot: join(root, 'worktrees'),
      accountsRoot: join(root, 'accounts'),
      appVersion: '0.0.0-test',
      deviceName: 'Big store',
      agents: fakeAgents(),
      secrets: Secrets.memory(),
      connectors: fakeConnectors({}),
      busy: { machine: ROOMY },
      countdown: Duration.hours(1),
      storage: { profile: folder, logs: join(root, 'logs') },
    }),
  )
  yield* Effect.forkScoped(
    Layer.launch(
      connection(
        emitterPort(channel.port1, (data) => data),
        { kind: 'window' },
      ),
    ).pipe(Effect.provideContext(context)),
  )
  const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
  const client = yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
  return { client, context }
})

const timed = <A, E, R>(name: string, effect: Effect.Effect<A, E, R>, times: Map<string, Array<number>>) =>
  Effect.gen(function* () {
    const at = performance.now()
    const exit = yield* Effect.exit(effect)
    const ms = performance.now() - at
    times.set(name, [...(times.get(name) ?? []), Math.round(ms)])
    if (exit._tag === 'Failure') console.warn(`${name} failed`, String(exit.cause).slice(0, 300))
  })

describe('Home on a big store', () => {
  it.live(
    'opens at once',
    () =>
      Effect.scoped(
        Effect.gen(function* () {
          const seededAt = performance.now()
          const { client, context } = yield* opened
          const within = <A, E, R>(effect: Effect.Effect<A, E, R>) => Effect.provideContext(effect, context as Context.Context<R>)
          if (!made) {
            const projects = Context.get(context, Projects)
            for (let p = 0; p < PROJECTS; p += 1) {
              const grant = yield* Context.get(context, Folders).allow(repository())
              const project = yield* client.OpenProject({ ...command(), grant })
              for (let t = 0; t < TASKS; t += 1) {
                const title = `Task ${t + 1}`
                yield* within(
                  Effect.flatMap(Runtime.envelope('task.create', { projectId: project.id, title }), (envelope) =>
                    projects.createTask({ envelope, projectId: project.id, title }),
                  ),
                )
              }
              yield* within(inflate(project.id, Math.round(ITEMS / PROJECTS)))
              yield* seed(Context.get(context, SqlClient.SqlClient), project.id)
              console.warn(`project ${p + 1} of ${PROJECTS} made, ${Math.round(performance.now() - seededAt)} ms`)
            }
            yield* Context.get(context, SqlClient.SqlClient).unsafe(
              `WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?)
                   INSERT INTO change_log (project_id, aggregate_type, aggregate_id, aggregate_revision, changed_at)
                   SELECT NULL, 'thread_item', 'item_' || printf('%032x', i), 1, '2026-10-01T09:00:00.000Z' FROM n`,
              [CHANGES],
            )
            console.warn(`store made in ${Math.round(performance.now() - seededAt)} ms`)
          }
          // Home as the window first reads it, alone: its projects and what it shows, at once, from a runtime just started.
          const first = performance.now()
          const [{ projects }] = yield* Effect.all([client.ListProjects(), client.GetHome({ cached: true })], {
            concurrency: 'unbounded',
          })
          console.warn(`Home, first read alone as the runtime starts: ${Math.round(performance.now() - first)} ms`)
          const threads = yield* Context.get(context, SqlClient.SqlClient)<{ id: string }>`SELECT id FROM threads LIMIT 1`
          const threadId = threads[0]?.id ?? ''
          // What made the store or opened the runtime set going settles before the window opens: the change feed still a while.
          const still = Number(process.env.ALTHAR_BIG_SETTLE ?? '5') * 1_000
          let last = { cursor: -1, at: 0 }
          yield* until(
            Effect.map(
              Context.get(context, SqlClient.SqlClient)<{ cursor: number }>`SELECT coalesce(max(cursor), 0) AS cursor FROM change_log`,
              ([row]) => row?.cursor ?? 0,
            ),
            (cursor) => {
              if (cursor !== last.cursor) last = { cursor, at: performance.now() }
              return performance.now() - last.at > still
            },
            'the store at rest',
          )
          slow.clear()
          slowReads.clear()
          const loop = monitorEventLoopDelay({ resolution: 10 })
          loop.enable()
          const stood = stalls(200)
          const profile = process.env.ALTHAR_BIG_PROFILE === '1' ? yield* Effect.promise(() => profiled()) : undefined
          const times = new Map<string, Array<number>>()
          for (let round = 0; round < ROUNDS; round += 1) {
            const at = performance.now()
            yield* Effect.all(
              [
                timed('ListProjects', client.ListProjects(), times),
                timed('GetHome', client.GetHome({ cached: true }), times),
                ...projects.map((project) => timed('GetProjectRules', client.GetProjectRules({ projectId: project.id }), times)),
                ...projects.map((project) => timed('GetProjectPulse', client.GetProjectPulse({ projectId: project.id }), times)),
                timed('ListPresets', client.ListPresets({}), times),
                timed('Status', client.Status({}), times),
                timed('GetStorageSize', client.GetStorageSize({ place: 'profile', refresh: round === 0 }), times),
                timed('GetLoad', client.GetLoad({}), times),
                timed('GetWorkers', client.GetWorkers({}), times),
                timed('ListAgentCommands', client.ListAgentCommands({ threadId, agentId: 'claude-code' }), times),
              ],
              { concurrency: 'unbounded' },
            )
            console.warn(`round ${round + 1}: all answered in ${Math.round(performance.now() - at)} ms`)
          }
          loop.disable()
          stood.stop()
          if (profile !== undefined) {
            const { profile: taken } = yield* Effect.promise(() => profile.stop())
            console.warn(
              ['Where the loop stood still:', ...stalledOn(taken, stood.windows()).map((one) => `${one.ms} ms ${one.stack}`)].join('\n'),
            )
          }
          console.warn(
            `Stalls over 200 ms: ${stood
              .windows()
              .map((one) => one.ms)
              .join(', ')}`,
          )
          const rows = [...times].map(([name, each]) => `${name.padEnd(20)} ${each.join(', ')} ms`)
          console.warn(['Calls, each time it was made:', ...rows].join('\n'))
          console.warn(
            `Loop late: p50 ${Math.round(loop.percentile(50) / 1e6)} ms, p99 ${Math.round(loop.percentile(99) / 1e6)} ms, worst ${Math.round(loop.max / 1e6)} ms`,
          )
          const statements = [...slow].toSorted((a, b) => b[1].ms - a[1].ms)
          console.warn(
            [
              `Writer statements over ${SLOW_MS} ms:`,
              ...statements.map(
                ([key, one]) => `${String(one.n).padStart(4)}× worst ${Math.round(one.worst)} ms, all ${Math.round(one.ms)} ms: ${key}`,
              ),
            ].join('\n'),
          )
          const reads = [...slowReads].toSorted((a, b) => b[1].ms - a[1].ms).slice(0, 25)
          console.warn(
            [
              `Reader statements over ${SLOW_MS} ms:`,
              ...reads.map(
                ([key, one]) => `${String(one.n).padStart(4)}× worst ${Math.round(one.worst)} ms, all ${Math.round(one.ms)} ms: ${key}`,
              ),
            ].join('\n'),
          )
          if (kept === undefined) yield* Effect.addFinalizer(() => Effect.sync(() => rmSync(folder, { recursive: true, force: true })))
        }),
      ),
    { timeout: 60 * 60_000 },
  )
})
