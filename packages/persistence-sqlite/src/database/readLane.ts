import { Worker } from 'node:worker_threads'

import { Clock, Context, Effect, Layer, Option, Semaphore, Stream } from 'effect'
import { Reactivity } from 'effect/reactivity'
import { SqlClient, type SqlConnection, SqlError, Statement } from 'effect/sql'
import { camelToSnake, snakeToCamel } from 'effect/String'

/** How many statements a lane holds, those sent to its worker among them. One past that waits for room, in the order it came. */
const MAX_WAITING = 32

/**
 * How many statements a lane sends its worker at once. The worker reads them one after another, in the order sent, so it
 * needn't wait for the runtime's thread to take each answer before it reads the next: a busy thread takes several at once.
 */
const SENT_AT_ONCE = 8

/** How long a read may wait for room before the log says so, as the app logs a window's call that long; once in a while at most. */
const WAITED_LONG = 250
const TOLD_EVERY = 5_000

// Shared by the desktop, host and CLI bundles. The worker opens a read-only
// connection and never borrows the writer connection or its transaction. It
// waits for a lock as long as the writer does, and keeps as many prepared
// statements, the one used longest ago going first.
const READER = `
const { parentPort, workerData } = require('node:worker_threads')
const { DatabaseSync } = require('node:sqlite')
const db = new DatabaseSync(workerData.filename, { readOnly: true })
db.exec('PRAGMA query_only = ON; PRAGMA busy_timeout = ' + workerData.busyTimeout)
const prepared = new Map()
parentPort.on('message', ({ id, query, params }) => {
  try {
    let statement = prepared.get(query)
    if (statement === undefined) {
      statement = db.prepare(query)
      if (prepared.size >= workerData.keep) prepared.delete(prepared.keys().next().value)
    } else prepared.delete(query)
    prepared.set(query, statement)
    parentPort.postMessage({ id, rows: statement.all(...params) })
  } catch (error) {
    parentPort.postMessage({ id, failed: { message: error.message, errcode: error.errcode } })
  }
})`

/** Where the readers read, how long they wait for a lock, and how many prepared statements each keeps: as the writer does. */
export interface Readers {
  readonly filename: string
  readonly busyTimeout: number
  readonly keep: number
}

/** A reader's worker, started for a lane. */
export const reader = ({ filename, busyTimeout, keep }: Readers) =>
  new Worker(READER, { eval: true, workerData: { filename, busyTimeout: Math.round(busyTimeout), keep }, execArgv: [] })

type Rows = ReadonlyArray<Record<string, unknown>>

/** A statement's rows, and which of the lane's workers, counted from its first, read them. */
interface Answer {
  readonly rows: Rows
  readonly worker: number
}

type Reply =
  | { readonly id: number; readonly rows: Rows }
  | { readonly id: number; readonly failed: { readonly message: string; readonly errcode?: number } }

interface Job {
  readonly id: number
  readonly query: string
  readonly params: ReadonlyArray<unknown>
  readonly finish: (result: Effect.Effect<Answer, SqlError.SqlError>) => void
}

/** A statement, as SQL and its parameters, read to its rows as SQLite names their columns. */
type Run = (query: string, params: ReadonlyArray<unknown>) => Effect.Effect<Rows, SqlError.SqlError>

const errorOf = (cause: unknown) =>
  new SqlError.SqlError({ reason: SqlError.classifySqliteError(cause, { message: 'Could not read the store', operation: 'execute' }) })
// Names as the writer's client takes and gives them (database.ts): snake_case in SQL, camelCase in TypeScript.
const camel = Statement.defaultTransforms(snakeToCamel).array

/**
 * One lane, `name`'s: a worker that reads the statements sent to it one after another, started again as the next
 * statement comes if it stopped. How long a read waited is told by `clock`, the one the lane was made with, never the one
 * a read is under: a card read the time it worked out by would not be kept (the runtime's standsOn.ts).
 */
export const lane = (name: string, readers: Readers, clock: Clock.Clock, start: (readers: Readers) => Worker = reader) => {
  let worker: Worker | undefined
  let started = 0
  // Those sent to the worker and not answered yet, in the order sent, which is the order it answers them.
  const sent = new Map<number, Job>()
  let next = 0
  const waiting: Job[] = []
  // Held from the moment a statement joins the lane until it is answered: so the lane never holds more than MAX_WAITING.
  const room = Semaphore.makeUnsafe(MAX_WAITING)
  let closed = false
  // Why its worker last stopped, until a read the stop failed has said so; and when a wait for room was last said.
  let stopped: unknown
  let toldWaited = -Infinity

  const failed = (source: Worker | undefined, error: unknown) => {
    if (source !== worker) return
    worker = undefined
    if (!closed) stopped = error
    const cause = Effect.fail(errorOf(error))
    const jobs = [...sent.values(), ...waiting.splice(0)]
    sent.clear()
    for (const job of jobs) job.finish(cause)
    return source?.terminate()
  }

  const send = () => {
    while (!closed && sent.size < SENT_AT_ONCE) {
      const job = waiting.shift()
      if (job === undefined) return
      sent.set(job.id, job)
      try {
        if (worker === undefined) {
          const one = start(readers)
          const number = (started += 1)
          worker = one
          one.on('error', (error) => void failed(one, error))
          one.on('exit', () => void failed(one, new Error('The database reader stopped.')))
          one.on('message', (reply: Reply) => {
            const answered = sent.get(reply.id)
            if (worker !== one || answered === undefined) return
            sent.delete(reply.id)
            answered.finish('failed' in reply ? Effect.fail(errorOf(reply.failed)) : Effect.succeed({ rows: reply.rows, worker: number }))
            if (sent.size === 0 && waiting.length === 0) one.unref()
            send()
          })
        }
        worker.ref()
        worker.postMessage({ id: job.id, query: job.query, params: job.params })
      } catch (error) {
        void failed(worker, error)
        return
      }
    }
  }

  /** A read that waited long for room, said in the log, at most once in a while. */
  const waited = (asked: number) =>
    Effect.flatMap(clock.currentTimeMillis, (now) => {
      if (now - asked < WAITED_LONG || now - toldWaited < TOLD_EVERY) return Effect.void
      toldWaited = now
      return Effect.logWarning('A read waited for room on a store reader').pipe(Effect.annotateLogs({ lane: name, waited_ms: now - asked }))
    })

  /** A worker that stopped, said in the log once: by the first read it failed, or else by the next read, which starts another. */
  const told = Effect.suspend(() => {
    if (stopped === undefined) return Effect.void
    const why = stopped
    stopped = undefined
    return Effect.logWarning('A store reader stopped; the next read starts another', why).pipe(Effect.annotateLogs({ lane: name }))
  })

  /*
   * A statement read on the lane's worker, after those before it. A full lane never refuses one, nor sends it to the
   * writer: it waits for room, so however many reads come at once, each is answered, and the thread that answers the
   * person runs none of them. One whose caller stops waiting before it is sent leaves the lane; one sent is read, and its
   * answer goes nowhere.
   */
  const ask = (query: string, params: ReadonlyArray<unknown>) =>
    Effect.flatMap(Effect.andThen(told, clock.currentTimeMillis), (asked) =>
      room.withPermit(
        Effect.andThen(
          waited(asked),
          Effect.callback<Answer, SqlError.SqlError>((resume) => {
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
        ),
      ),
    ).pipe(Effect.tapError(() => told))

  return {
    run: ((query, params) => Effect.map(ask(query, params), (answer) => answer.rows)) satisfies Run,
    /*
     * Where the store stands as this lane's connection sees it: SQLite's count of what other connections committed, as
     * this one saw it, with which of the lane's workers it is, since a new one counts afresh.
     */
    version: Effect.map(ask('PRAGMA data_version', []), ({ rows, worker }) => `${worker} ${String(rows[0]?.['data_version'])}`).pipe(
      Effect.withSpan('ReadLane.version', { attributes: { lane: name } }),
    ),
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
  /**
   * One statement read on a reader: `mode`'s, else the one `ReadPriority` names. Inside a transaction of the writer's too,
   * it reads what was committed, not what the transaction wrote. Where the store has no readers, as one in memory, it is
   * the transaction's there, as the writer's own statements are, so it never waits for the writer the transaction holds.
   */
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
  /**
   * Where the store stands, as the reader `ReadPriority` names sees it: the same twice only where nothing was committed
   * between, so whatever was read after the first saw all the second would. Where the store has no readers, the writer's
   * count of the rows it changed, which waits for a write under way.
   */
  readonly version: Effect.Effect<string, SqlError.SqlError>
}

export const ReadPriority = Context.Reference<'background' | 'interactive'>('@althar/persistence-sqlite/ReadPriority', {
  defaultValue: () => 'background',
})

type Lanes = { readonly [Mode in 'background' | 'interactive']: ReturnType<typeof lane> } | null
const Lanes = Context.Service<Lanes>('@althar/persistence-sqlite/ReadLane/Lanes')

export class ReadLane extends Context.Service<ReadLane, Reader>()('@althar/persistence-sqlite/ReadLane') {
  /**
   * The store's readers beside its writer: two lanes, one for what the person waits on and one for the rest, with the
   * client made from the writer once it is open. Started before the writer, they close after it, as before they took the
   * screens' reads: what Althar closes above the store is closed before either. Without a file, there are none, and
   * reads run on the writer, read-only.
   */
  static over<A, E, R>(writer: Layer.Layer<A, E, R>, readers: Readers | null) {
    const lanes = Layer.effect(
      Lanes,
      readers === null
        ? Effect.succeed(null)
        : Effect.acquireRelease(
            Effect.map(Clock.Clock, (clock) => ({
              interactive: lane('interactive', readers, clock),
              background: lane('background', readers, clock),
            })),
            (both) => Effect.promise(() => Promise.all([both.interactive.close(), both.background.close()])),
          ),
    )
    const made = Layer.effect(
      ReadLane,
      Effect.gen(function* () {
        const writer = yield* SqlClient.SqlClient
        const both = yield* Lanes
        const on = (mode?: 'background' | 'interactive') =>
          Effect.map(ReadPriority, (current) => (both === null ? null : both[mode ?? current]))
        const run =
          (mode?: 'background' | 'interactive'): Run =>
          (query, params) =>
            Effect.flatMap(on(mode), (one) => (one === null ? readOnly(writer)(query, params) : one.run(query, params)))
        return {
          read: <A>(statement: Statement.Statement<A>, mode?: 'background' | 'interactive') =>
            Effect.flatMap(Effect.serviceOption(writer.transactionService), (transaction) => {
              const [query, params] = statement.compile()
              // In a transaction that has ended, as a fiber it left going finds it, the read fails as the writer's would.
              const rows =
                both === null && Option.isSome(transaction)
                  ? Effect.flatMap(SqlClient.activeTransactionConnection(transaction.value), (connection) =>
                      connection.execute(query, params, undefined),
                    )
                  : run(mode)(query, params)
              return Effect.map(rows, (read) => camel(read) as ReadonlyArray<A>)
            }),
          client: yield* readsOn(writer, run()),
          version: Effect.flatMap(ReadPriority, (mode) =>
            both === null
              ? Effect.map(writer<{ written: number }>`SELECT total_changes() AS written`, ([row]) => String(row?.written ?? 0))
              : Effect.map(both[mode].version, (version) => `${mode} ${version}`),
          ),
        } satisfies Reader
      }),
    )
    return made.pipe(Layer.provideMerge(writer), Layer.provide(lanes))
  }
}
