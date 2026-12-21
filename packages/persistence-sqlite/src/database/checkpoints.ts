import { Worker } from 'node:worker_threads'

import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

/*
 * The store's checkpoints, off the thread that answers the person. In WAL mode
 * SQLite copies what was committed back into the database file, and syncs it,
 * as a checkpoint; by default the connection whose commit passes a thousand
 * pages in the WAL does it there and then, inside that commit. The writer is
 * the runtime's one thread: on a store of 3 GB a commit that checkpointed took
 * 340 ms, against a tenth of a millisecond for the rest, and on a disk agents'
 * builds keep busy, seconds. So the writer never checkpoints (its
 * `wal_autocheckpoint` is 0), and a worker of its own, with a connection of its
 * own, checkpoints every second: passively, so it never waits for the writer or
 * a reader, nor holds either up, and copies what no reader still reads. Where
 * the worker stops, the writer checkpoints for itself again, as SQLite would,
 * rather than let the WAL grow.
 */

/** How often the worker checkpoints, in ms. */
export const CHECKPOINT_EVERY = 1_000

/** A thousand pages: where SQLite's own connection checkpoints as it commits, which the writer goes back to. */
const AUTOCHECKPOINT = 1_000

// Shared by the desktop, host and CLI bundles, as the readers' worker is (readLane.ts).
const CHECKPOINTER = `
const { parentPort, workerData } = require('node:worker_threads')
const { DatabaseSync } = require('node:sqlite')
const db = new DatabaseSync(workerData.filename)
db.exec('PRAGMA busy_timeout = 0')
const checkpoint = db.prepare('PRAGMA wal_checkpoint(PASSIVE)')
const round = () => {
  try {
    const { busy, log, checkpointed } = checkpoint.get()
    if (workerData.told) parentPort.postMessage({ busy, log, checkpointed })
  } catch {
    // Busy, or the store closing: the next round tries again.
  }
}
setInterval(round, workerData.every)`

export interface Checkpointing {
  readonly filename: string
  /** How often it checkpoints, in ms: `CHECKPOINT_EVERY` unless a test asks for less. */
  readonly every?: number
  /** What each checkpoint came to, as SQLite says it, for a test that watches it. */
  readonly told?: (said: { readonly busy: number; readonly log: number; readonly checkpointed: number }) => void
}

/**
 * Checkpoints the store from a worker for as long as the scope lasts, the writer's own turned off first. The scope's end
 * stops it, before the writer closes, whose close checkpoints what is left.
 */
export const checkpointApart = ({ filename, every = CHECKPOINT_EVERY, told }: Checkpointing) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const services = yield* Effect.context<never>()
    yield* sql`PRAGMA wal_autocheckpoint = 0`
    let closed = false
    const start = () => {
      const worker = new Worker(CHECKPOINTER, { eval: true, workerData: { filename, every, told: told !== undefined }, execArgv: [] })
      worker.unref()
      if (told !== undefined) worker.on('message', told)
      worker.on('error', () => undefined)
      worker.on('exit', () => {
        if (closed) return
        Effect.runForkWith(services)(
          Effect.andThen(
            sql.unsafe(`PRAGMA wal_autocheckpoint = ${AUTOCHECKPOINT}`),
            Effect.logWarning('The store’s checkpoints stopped: its writer makes them again, as it commits'),
          ).pipe(Effect.ignore),
        )
      })
      return worker
    }
    yield* Effect.acquireRelease(Effect.sync(start), (worker) =>
      Effect.promise(async () => {
        closed = true
        await worker.terminate()
      }),
    )
  })
