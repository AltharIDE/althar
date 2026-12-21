import { lstat, realpath, stat } from 'node:fs/promises'
import { basename, dirname, join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { SqliteClient, SqliteMigrator } from '@effect/sql-sqlite-node'
import { Cause, Clock, Duration, Effect, Exit, Layer, Schema } from 'effect'
import { SqlClient, SqlError } from 'effect/sql'
import { camelToSnake, snakeToCamel } from 'effect/String'

import { BackupFailed, backUpBeforeMigrating, latestBackup, reasonOf } from './backups'
import { idOf, loaderFor, type Migration, MIGRATIONS_TABLE, migrations } from '../migrations'
import { keepMade, madeBefore } from './inMemory'
import { type Checkpointing, checkpointApart } from './checkpoints'
import { checkMaintenance, DatabaseInMaintenance } from './maintenance'
import { ReadLane } from './readLane'

export { ReadLane }
export { ReadPriority } from './readLane'

/**
 * How many prepared statements the store keeps: more than the runtime has, with room for it to grow. It keeps only
 * what it has run, so room costs nothing until it's used.
 */
export const PREPARED = 3_000

/** Timings stay in the runtime log even if opening or migration fails. */
const timed = <A, E, R>(stage: string, effect: Effect.Effect<A, E, R>): Effect.Effect<A, E, R> =>
  Effect.gen(function* () {
    const at = yield* Clock.currentTimeMillis
    yield* Effect.logInfo('Startup').pipe(Effect.annotateLogs({ stage, phase: 'start', at_ms: at }))
    return yield* effect.pipe(
      Effect.onExit((exit) =>
        Effect.flatMap(Clock.currentTimeMillis, (end) =>
          Effect.logInfo('Startup').pipe(
            Effect.annotateLogs({ stage, phase: Exit.isSuccess(exit) ? 'done' : 'failed', duration_ms: end - at, at_ms: end }),
          ),
        ),
      ),
    )
  })

export { BackupFailed }
export { DatabaseInMaintenance }

export interface DatabaseOptions {
  /** A file path, or `:memory:` for tests. */
  readonly filename: string
  /** The migrations to run. Tests pass extra ones; the runtime never does. */
  readonly migrations?: ReadonlyArray<Migration>
  /** Where the store copies itself before it migrates (the profile's `backups`); without it, no copy is made. */
  readonly backups?: string
  /** How long a statement waits for a lock another connection holds before it gives up: the client's five seconds unless a test asks for less. */
  readonly busyTimeout?: Duration.Duration
  /** Supplied by a trusted host during its reserved update; never accepted from RPC or environment. */
  readonly maintenanceToken?: string
  /** How the store's checkpoints, made apart from the writer (checkpoints.ts), run and are told: as Althar runs them unless a test asks. */
  readonly checkpoints?: Omit<Checkpointing, 'filename'>
}

/** Older code must not open a database whose recorded schema is newer than it understands. */
export class DatabaseSchemaTooNew extends Schema.TaggedError<DatabaseSchemaTooNew>()('DatabaseSchemaTooNew', {
  filename: Schema.String,
  applied: Schema.Int,
  supported: Schema.Int,
}) {}

/** Another runtime has the database open. One runtime at a time writes a profile (docs/architecture/02). */
export class DatabaseInUse extends Schema.TaggedError<DatabaseInUse>()('DatabaseInUse', {
  filename: Schema.String,
}) {}

/** Migrations left rows pointing at nothing. The database is not opened. */
export class ForeignKeyViolations extends Schema.TaggedError<ForeignKeyViolations>()('ForeignKeyViolations', {
  tables: Schema.Array(Schema.String),
  /** The newest copy from before migrations ran, where there is one. */
  backup: Schema.NullOr(Schema.String),
}) {}

/**
 * A migration didn't finish. The migrator runs every pending migration in one
 * transaction, so none of them took effect, and the database is not opened.
 */
export class MigrationFailed extends Schema.TaggedError<MigrationFailed>()('MigrationFailed', {
  filename: Schema.String,
  /** The copy made before migrating; null where none was made, as for a new store. */
  backup: Schema.NullOr(Schema.String),
  /** What went wrong, as the migrator and SQLite said it. */
  reason: Schema.String,
}) {}

/*
 * Foreign keys are off while migrations run, because rebuilding a table that
 * others reference is impossible otherwise, and SQLite ignores the pragma
 * inside the migrator's transaction. So it is set before the migrator starts.
 * Afterwards every foreign key is checked, and only then are they turned on
 * for the rest of the connection's life (SQLite's documented procedure for
 * schema changes).
 *
 * The check reads every row of the store: 35 seconds on one of 3 GB, on the
 * thread that answers the person, before anything can. Only migrations write
 * with foreign keys off, so it runs where one ran, and on every launch after
 * until it passes: the store keeps the last migration it passed at as its
 * `user_version`, so a launch with nothing new reads nothing.
 */
/*
 * A file is held in exclusive locking mode, so a second runtime can't open the
 * profile while one has it: it would take the first one's live sessions for
 * an earlier launch's and reconcile them. The lock is taken by the first
 * statement and held until the connection closes.
 */
const beforeMigrations = (filename: string, maintenanceToken?: string, exclusive = true) =>
  Layer.effectDiscard(
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* checkMaintenance(filename, maintenanceToken)
      if (filename !== ':memory:') {
        // A commit waits for nothing but the write: the WAL is synced at its checkpoints (SQLite's own advice for WAL), not on
        // every commit, which on a disk agents' builds keep busy took up to a second each, with the runtime's one thread
        // waiting. The store stays whole after any crash; one of the computer itself may lose the last moment's commits.
        yield* sql`PRAGMA synchronous = NORMAL`
        if (exclusive) {
          yield* sql`PRAGMA locking_mode = EXCLUSIVE`
          yield* sql`BEGIN IMMEDIATE`.pipe(
            Effect.andThen(sql`COMMIT`),
            Effect.catchTag('SqlError', (error): Effect.Effect<never, SqlError.SqlError | DatabaseInUse> =>
              /locked|busy/i.test(String(error.cause)) ? Effect.fail(new DatabaseInUse({ filename })) : Effect.fail(error),
            ),
          )
        }
      }
      // A caller may have waited for the previous writer after passing the first
      // check. Recheck while owning SQLite's exclusive lock, before any migration.
      yield* checkMaintenance(filename, maintenanceToken)
      yield* sql`PRAGMA foreign_keys = OFF`
    }),
  )

/*
 * Before any pending migration runs, the store is copied into the profile's
 * backups (backups.ts); a copy that can't be made stops it there, unmigrated.
 * A migration that fails, or migrations that leave rows pointing at nothing,
 * keep the database closed and say where the copy is, so whoever opened it
 * never goes on with a store that isn't up to date.
 */
const migrate = (options: DatabaseOptions) =>
  Layer.effectDiscard(
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const list = options.migrations ?? migrations
      // A test's store in memory, with the store's own migrations, is made as the first one this process migrated (inMemory.ts).
      const asBefore = options.filename === ':memory:' && options.migrations === undefined
      const made = asBefore ? madeBefore() : undefined
      if (made !== undefined) yield* sql.withTransaction(Effect.forEach(made, (statement) => sql.unsafe(statement), { discard: true }))
      const tables = yield* sql<{ name: string }>`SELECT name FROM sqlite_schema WHERE type = 'table' AND name = ${MIGRATIONS_TABLE}`
      if (tables.length > 0) {
        const [row] = yield* sql<{ latest: number | null }>`SELECT max(migration_id) AS latest FROM ${sql(MIGRATIONS_TABLE)}`
        const supported = Math.max(0, ...list.map(idOf))
        if ((row?.latest ?? 0) > supported)
          return yield* new DatabaseSchemaTooNew({ filename: options.filename, applied: row?.latest ?? 0, supported })
      }
      const backups = options.filename === ':memory:' ? undefined : options.backups
      const copy = backups === undefined ? null : yield* backUpBeforeMigrating(backups, list)
      yield* SqliteMigrator.run({ loader: loaderFor(list), table: MIGRATIONS_TABLE }).pipe(
        Effect.catchCause((cause): Effect.Effect<never, MigrationFailed> =>
          Cause.hasInterruptsOnly(cause)
            ? Effect.interrupt
            : Effect.fail(new MigrationFailed({ filename: options.filename, backup: copy, reason: reasonOf(Cause.squash(cause)) })),
        ),
      )
      const [{ latest } = { latest: 0 }] = yield* sql<{ latest: number | null }>`
        SELECT coalesce(max(migration_id), 0) AS latest FROM ${sql(MIGRATIONS_TABLE)}`
      const [{ userVersion: checked } = { userVersion: 0 }] = yield* sql<{ userVersion: number }>`PRAGMA user_version`
      if (checked !== latest) {
        const violations = yield* sql<{ table: string }>`PRAGMA foreign_key_check`
        if (violations.length > 0) {
          return yield* new ForeignKeyViolations({
            tables: [...new Set(violations.map((violation) => violation.table))].toSorted(),
            // On a later launch nothing is pending, so nothing is copied: the copy from before is the newest one.
            backup: copy ?? (backups === undefined ? null : latestBackup(backups)),
          })
        }
        yield* sql.unsafe(`PRAGMA user_version = ${Number(latest ?? 0)}`)
      }
      if (asBefore && made === undefined) yield* keepMade
      yield* sql`PRAGMA foreign_keys = ON`
    }),
  )

/**
 * The profile's database: one connection, which the runtime alone writes
 * through (docs/architecture/07). WAL and the busy timeout are set by the
 * client. Columns are snake_case in SQL and camelCase in TypeScript. The layer
 * is ready only once every migration has run and foreign keys are on.
 */
export const layer = (
  options: DatabaseOptions,
): Layer.Layer<
  SqlClient.SqlClient | SqliteClient.SqliteClient | ReadLane,
  MigrationFailed | BackupFailed | SqlError.SqlError | ForeignKeyViolations | DatabaseInUse | DatabaseInMaintenance | DatabaseSchemaTooNew
> => {
  const connection = (filename: string) =>
    SqliteClient.layer({
      filename,
      prepareCacheSize: PREPARED,
      transformQueryNames: camelToSnake,
      transformResultNames: snakeToCamel,
      ...(options.busyTimeout === undefined ? {} : { busyTimeout: options.busyTimeout }),
    })
  const opened = (filename: string, exclusive: boolean) =>
    Layer.fromBuildMemo((memo, scope) => timed('store-migrations', Layer.buildWithMemoMap(migrate(options), memo, scope))).pipe(
      Layer.provideMerge(beforeMigrations(filename, options.maintenanceToken, exclusive)),
      Layer.provideMerge(
        Layer.fromBuildMemo((memo, scope) => timed('store-open', Layer.buildWithMemoMap(connection(filename), memo, scope))),
      ),
    )
  const readable = options.filename !== ':memory:' && (options.migrations ?? migrations).some(({ key }) => key === '0097_finder_index')
  const live = Layer.unwrap(
    Effect.gen(function* () {
      yield* checkMaintenance(options.filename, options.maintenanceToken)
      // The readers' client is made from the writer's, once the store is open and migrated.
      if (options.filename === ':memory:') return ReadLane.over(opened(options.filename, false), null)
      const filename = yield* canonicalDatabase(options.filename)
      yield* ownDatabase(filename)
      yield* checkMaintenance(filename, options.maintenanceToken)
      if (!readable) return ReadLane.over(opened(filename, true), null)

      // Acquire the original SQLite lock on upgrades so an older executable cannot
      // start against the old schema. Once migrated, older executables reject the
      // new schema and this process holds the separate ownership lock until exit.
      yield* Effect.scoped(Layer.build(opened(filename, true)))
      return ReadLane.over(
        Layer.effectDiscard(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            yield* sql`PRAGMA synchronous = NORMAL`
            yield* sql`PRAGMA foreign_keys = ON`
            yield* checkMaintenance(filename, options.maintenanceToken)
            // Its commits never copy the WAL back into the file: a worker does, off the thread that answers the person.
            yield* checkpointApart({ ...options.checkpoints, filename })
          }),
        ).pipe(Layer.provideMerge(connection(filename))),
        // The readers wait for a lock as long as the writer, and keep as many statements.
        { filename, busyTimeout: Duration.toMillis(options.busyTimeout ?? Duration.seconds(5)), keep: PREPARED },
      )
    }),
  )
  return live.pipe(
    // Opening a file another runtime holds fails as the client sets it up, before any statement of ours.
    Layer.catchCause((cause) =>
      /database is locked|SQLITE_BUSY/i.test(Cause.pretty(cause))
        ? Layer.effectContext(Effect.fail(new DatabaseInUse({ filename: options.filename })))
        : Layer.effectContext(Effect.failCause(cause)),
    ),
  )
}

const openError = (cause: unknown) =>
  new SqlError.SqlError({ reason: SqlError.classifySqliteError(cause, { message: 'Could not open the store', operation: 'connect' }) })

const canonicalDatabase = (filename: string) =>
  Effect.tryPromise({
    try: async () => {
      const canonical = await realpath(filename).catch((error: NodeJS.ErrnoException) => {
        if (error.code !== 'ENOENT') throw error
        return undefined
      })
      if (canonical !== undefined) {
        const file = await stat(canonical)
        if (!file.isFile() || file.nlink > 1) throw new Error('The database must be a regular file with one link.')
        return canonical
      }
      // Reject a dangling symlink, which could create data elsewhere under this path's lock.
      const exists = await lstat(filename).then(
        () => true,
        (error: NodeJS.ErrnoException) => {
          if (error.code !== 'ENOENT') throw error
          return false
        },
      )
      if (exists) throw new Error('The database path does not lead to an existing file.')
      return join(await realpath(dirname(filename)), basename(filename))
    },
    catch: openError,
  })

/** SQLite keeps this kernel lock for the life of the connection, including across crashes. */
const ownDatabase = (filename: string) =>
  Effect.acquireRelease(
    Effect.try({
      try: () => {
        const lock = new DatabaseSync(`${filename}.owner`)
        try {
          lock.exec('BEGIN EXCLUSIVE')
          return lock
        } catch (error) {
          lock.close()
          throw error
        }
      },
      catch: openError,
    }),
    (lock) => Effect.sync(() => lock.close()),
  )
