import { Worker } from 'node:worker_threads'

import { Context, Effect, Layer, Semaphore, Stream } from 'effect'
import { Reactivity } from 'effect/reactivity'
import { SqlClient, type SqlConnection, SqlError, Statement } from 'effect/sql'
import { camelToSnake, snakeToCamel } from 'effect/String'

/** How many statements a lane holds, the one its worker runs among them. One past that waits for room, in the order it came. */
const MAX_WAITING = 32

// Shared by the desktop, host and CLI bundles. The worker opens a read-only
// connection and never borrows the writer connection or its transaction.
const READER = `
const { parentPort, workerData } = require('node:worker_threads')
const { DatabaseSync } = require('node:sqlite')
const db = new DatabaseSync(workerData, { readOnly: true })
db.exec('PRAGMA query_only = ON; PRAGMA busy_timeout = 100')
const prepared = new Map()
parentPort.on('message', ({ id, query, params }) => {
  try {
    let statement = prepared.get(query)
    if (statement === undefined) {
      statement = db.prepare(query)
      if (prepared.size >= 64) prepared.delete(prepared.keys().next().value)
      prepared.set(query, statement)
    }
    parentPort.postMessage({ id, rows: statement.all(...params) })
  } catch (error) {
    parentPort.postMessage({ id, failed: { message: error.message, errcode: error.errcode } })
  }
})`

type Rows = ReadonlyArray<Record<string, unknown>>

type Reply =
  | { readonly id: number; readonly rows: Rows }
  | { readonly id: number; readonly failed: { readonly message: string; readonly errcode?: number } }

interface Job {
  readonly id: number
  readonly query: string
  readonly params: ReadonlyArray<unknown>
  readonly finish: (result: Effect.Effect<Rows, SqlError.SqlError>) => void
}

/** A statement, as SQL and its parameters, read to its rows as SQLite names their columns. */
type Run = (query: string, params: ReadonlyArray<unknown>) => Effect.Effect<Rows, SqlError.SqlError>

const errorOf = (cause: unknown) =>
  new SqlError.SqlError({ reason: SqlError.classifySqliteError(cause, { message: 'Could not read the store', operation: 'execute' }) })
// Names as the writer's client takes and gives them (Database.ts): snake_case in SQL, camelCase in TypeScript.
const camel = Statement.defaultTransforms(snakeToCamel).array

const lane = (filename: string) => {
  let worker: Worker | undefined
  let running: Job | undefined
  let next = 0
  const waiting: Job[] = []
  // Held from the moment a statement joins the lane until it is answered: so the lane never holds more than MAX_WAITING.
  const room = Semaphore.makeUnsafe(MAX_WAITING)
  let closed = false

  const failed = (source: Worker | undefined, error: unknown) => {
    if (source !== worker) return
    worker = undefined
    const cause = Effect.fail(errorOf(error))
    const jobs = waiting.splice(0)
    if (running !== undefined) jobs.unshift(running)
    running = undefined
    for (const job of jobs) job.finish(cause)
    return source?.terminate()
  }

  const send = () => {
    if (closed || running !== undefined) return
    const job = waiting.shift()
    if (job === undefined) return
    running = job
    try {
      if (worker === undefined) {
        const started = new Worker(READER, { eval: true, workerData: filename, execArgv: [] })
        worker = started
        started.on('error', (error) => void failed(started, error))
        started.on('exit', () => void failed(started, new Error('The database reader stopped.')))
        started.on('message', (reply: Reply) => {
          const current = running
          if (worker !== started || current?.id !== reply.id) return
          running = undefined
          current.finish('failed' in reply ? Effect.fail(errorOf(reply.failed)) : Effect.succeed(reply.rows))
          if (waiting.length === 0) started.unref()
          send()
        })
      }
      worker.ref()
      worker.postMessage({ id: job.id, query: job.query, params: job.params })
    } catch (error) {
      void failed(worker, error)
    }
  }

  /*
   * A statement read on the lane's worker, after those before it. A full lane never refuses one, nor sends it to the
   * writer: it waits for room, so however many reads come at once, each is answered, and the thread that answers the
   * person runs none of them. One whose caller stops waiting meanwhile leaves the lane.
   */
  const run: Run = (query, params) =>
    room.withPermit(
      Effect.callback<Rows, SqlError.SqlError>((resume) => {
        if (closed) {
          resume(Effect.fail(errorOf(new Error('The database reader closed.'))))
          return
        }
        const id = (next += 1)
        waiting.push({ id, query, params, finish: resume })
        send()
        return Effect.sync(() => {
          const index = waiting.findIndex((job) => job.id === id)
          if (index >= 0) waiting.splice(index, 1)
        })
      }),
    )

  return {
    run,
    close: () => {
      closed = true
      return failed(worker, new Error('The database reader closed.'))
    },
  }
}

/** Where there is no reader, a statement runs on the writer, read-only, so one that would write fails as it would on a reader. */
const readOnly =
  (writer: SqlClient.SqlClient): Run =>
  (query, params) =>
    Effect.scoped(
      Effect.flatMap(writer.reserve, (connection) =>
        Effect.acquireUseRelease(
          connection.execute('PRAGMA query_only = ON', [], undefined),
          () => connection.execute(query, params, undefined),
          () => Effect.orDie(connection.execute('PRAGMA query_only = OFF', [], undefined)),
        ),
      ),
    )

/**
 * A client whose statements outside a transaction are read by `run`, with the names the writer's client gives. A transaction
 * is the writer's, and so is every statement in it, wherever it was made; what isn't a plain read goes to the writer too.
 */
const readsOn = (writer: SqlClient.SqlClient, run: Run) =>
  Effect.gen(function* () {
    const writers = <A>(use: (connection: SqlConnection.Connection) => Effect.Effect<A, SqlError.SqlError>) =>
      Effect.scoped(Effect.flatMap(writer.reserve, use))
    const read: SqlConnection.Connection['execute'] = (query, params, transformRows) =>
      transformRows === undefined ? run(query, params) : Effect.map(run(query, params), transformRows)
    const connection: SqlConnection.Connection = {
      execute: read,
      executeUnprepared: read,
      executeRaw: (query, params) => writers((one) => one.executeRaw(query, params)),
      executeValues: (query, params) => writers((one) => one.executeValues(query, params)),
      executeValuesUnprepared: (query, params) => writers((one) => one.executeValuesUnprepared(query, params)),
      // As the writer's: the store streams no rows.
      executeStream: () => Stream.die('executeStream not implemented'),
    }
    const client = yield* SqlClient.make({
      driver: writer.driver,
      acquirer: Effect.succeed(connection),
      borrower: (on) => on(connection),
      compiler: Statement.makeCompilerSqlite(camelToSnake),
      // A statement made here that runs inside the writer's transaction runs on it, as the writer's own do.
      transactionService: writer.transactionService,
      spanAttributes: [['db.system.name', 'sqlite']],
      transformRows: camel,
    }).pipe(Effect.provide(Reactivity.layer))
    return Object.assign(client, { withTransaction: writer.withTransaction, reserve: writer.reserve, afterCommit: writer.afterCommit })
  })

interface Reader {
  /** One statement read on a reader: `mode`'s, else the one `ReadPriority` names. */
  readonly read: <A>(
    statement: Statement.Statement<A>,
    mode?: 'background' | 'interactive',
  ) => Effect.Effect<ReadonlyArray<A>, SqlError.SqlError>
  /**
   * The store's client for what a screen reads, made from the writer's. A statement outside a transaction goes to the
   * reader `ReadPriority` names: it reads what was committed, never waits for the writer, and runs off the thread that
   * answers the person. A transaction, and every statement in it, is the writer's, so a read that keeps something as it
   * reads still can. Where the store has no readers, as one in memory, its statements run on the writer, read-only.
   */
  readonly client: SqlClient.SqlClient
}

export const ReadPriority = Context.Reference<'background' | 'interactive'>('@althar/persistence-sqlite/ReadPriority', {
  defaultValue: () => 'background',
})

export class ReadLane extends Context.Service<ReadLane, Reader>()('@althar/persistence-sqlite/ReadLane') {
  static layer(filename: string | null): Layer.Layer<ReadLane, never, SqlClient.SqlClient> {
    return Layer.effect(
      ReadLane,
      Effect.gen(function* () {
        const writer = yield* SqlClient.SqlClient
        if (filename === null) return { read: (statement) => statement, client: yield* readsOn(writer, readOnly(writer)) } satisfies Reader
        const { foreground, background } = yield* Effect.acquireRelease(
          Effect.sync(() => ({ foreground: lane(filename), background: lane(filename) })),
          (lanes) => Effect.promise(() => Promise.all([lanes.foreground.close(), lanes.background.close()])),
        )
        const on = (mode: 'background' | 'interactive' | undefined) =>
          Effect.map(ReadPriority, (current) => ((mode ?? current) === 'interactive' ? foreground : background))
        const run: Run = (query, params) => Effect.flatMap(on(undefined), (one) => one.run(query, params))
        return {
          read: <A>(statement: Statement.Statement<A>, mode?: 'background' | 'interactive') =>
            Effect.flatMap(on(mode), (one) => {
              const [query, params] = statement.compile()
              return Effect.map(one.run(query, params), (rows) => camel(rows) as ReadonlyArray<A>)
            }),
          client: yield* readsOn(writer, run),
        } satisfies Reader
      }),
    )
  }
}
