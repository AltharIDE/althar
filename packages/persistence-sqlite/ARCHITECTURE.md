# @althar/persistence-sqlite — Architecture

The profile's SQLite store, as described in [docs/architecture/07](../../docs/architecture/07-persistence-security-and-cloud.md). The repository's [ARCHITECTURE.md](../../ARCHITECTURE.md) sets the general engineering target.

- **Owner:** Repository maintainers
- **Consumers:** the runtime, which is the database's only writer. The renderer, Electron main, agents and MCP servers never open it.
- **Dependency direction:** depends on `@althar/domain`, `effect` and `@effect/sql-sqlite-node`. The runtime and the standalone host's storage-only update preparation consume its public database API.

## The schema

- **[schema.sql](schema.sql)** is the readable copy of the whole schema, generated from the migrations by `tests/schema.test.ts`, which fails when the two differ: each vocabulary's words at the top, then each table with its indexes and triggers, in the order of their names, one column a line. Two migrations that change different tables change different lines of it. Review schema changes there.
- **Migrations are append-only.** Each one is a file of SQL statements, `NNNN_name.ts`, which the store finds by its name and runs in the order of its number (`src/migrations/index.ts`: Vite's `import.meta.glob`, and the folder on the disk for code run without Vite). A change to the schema is a new file; nothing else lists it, so two pull requests that each add one change no file in common but `schema.sql`.
- **Once main has a migration, it is frozen,** shipped or not. No renumbering and no edits, not even to fix one: a fix is a new migration after it. A profile records the migrations it ran by number and never runs one again, so a migration that changed would leave profiles that ran the old one apart from new ones, and one renumbered would run twice or never. CI's `numbers` check holds every file of main's migrations to main's, byte for byte, and a migration imports only from `src/migrations`, so nothing elsewhere can change one.
- **A number is taken once, one after another.** Two pull requests can each take the next number and pass alone. CI's `numbers` check (`.github/scripts/numbers.py`) refuses, on the pull request and in the merge queue, a number main or an entry ahead already has, one of main's migrations renumbered, removed or changed, a number below 0001 or a skipped one (a store that ran a later one would never run it) and a migration that imports from outside `src/migrations`. Nothing a store records changes ([foundations § Numbers that can't collide](../../docs/decisions/foundations.md#numbers-that-cant-collide)).
- **Migrations run with foreign keys off,** then `PRAGMA foreign_key_check`, and only then are foreign keys turned on; the database refuses to open with rows pointing at nothing. This is SQLite's procedure for rebuilding a table others reference, which a test performs.
- **Every table is `STRICT`,** so SQLite enforces column types. The one exception is a full-text index: `task_search` is an FTS5 virtual table over the STRICT `task_search_rows`, whose integer key is the index's, and its shadow tables are SQLite's own. Triggers keep the index in step with its rows, and reference nothing else, so rebuilding any other table never meets them.
- **Vocabularies are lookup tables,** `vocab_<name> (word)`, and columns reference them. A new word is an `INSERT` in a later migration. A test compares every lookup table with `@althar/domain`'s lists, both ways.
- **Every project-scoped row carries `project_id`,** and references between project rows are composite, `(id, project_id)`, so no row can point into another project. The record, the feed and artifacts carry it too, for the cloud.
- **Device-only data stays in device-keyed tables,** such as `device_project_settings`, never in shared ones.
- **Ids are checked:** a primary key must be its kind's prefix, an underscore and 32 lowercase hex digits.
- **Timestamps** are text in UTC with milliseconds, checked by pattern, so they sort in time order.
- **JSON columns** are checked with `json_valid`. Every artifact a JSON column refers to also gets an `artifact_links` row.
- **Every row that changes state has a revision.** `revisionedTables` lists them, a test checks the list against the schema, and `bumpRevision` moves one on or fails with `RevisionConflict`.
- **"One active" rules are partial unique indexes:** one active attempt per run, one unfinished attempt per node, one active turn per thread, one thread per task and per step.
- **Distinct identities stay distinct,** as docs/architecture/01 requires. A task's workspace is shared by its runs and attempts on a device; `workspace_snapshots` records which code each attempt saw. A step's thread spans its review rounds.
- **Restarts can be reconciled:** each app launch is a `runtime_instances` row; run attempts name the instance holding their controller generation; processes are recorded as `launching` before they are spawned, with the OS start time; work-item claims name their holder and a lease.
- **Permission decisions** record Althar's outcome and scope apart from the option sent to the agent, which is never an "always" option.
- **Columns are snake_case** in SQL and camelCase in TypeScript; the client translates.

## Writes

- **One writer, one runtime.** Transactions begin `IMMEDIATE`. An exclusive lock on the canonical database's adjacent `.owner` file lasts for the runtime's lifetime. Hard-linked database files are refused because each link would otherwise name its own lock and WAL. Migrations run against the exclusively locked database. Once the new schema is recorded, the runtime opens its writer in normal WAL mode, and bounded read-only workers can read committed snapshots independently. A second runtime fails with `DatabaseInUse`.
- **Reads that needn't wait for the writer go to the readers** (`readLane.ts`): two workers, each with a read-only connection, one for what the person waits on (`ReadPriority` `interactive`) and one for the rest. Each runs one statement at a time and holds 32; one past that waits for room, in the order it came, rather than fail or go to the writer. `ReadLane.client` is a client made from the writer's, for what a screen reads: a statement outside a transaction goes to a reader and reads what was committed; a transaction, and every statement in it, is the writer's. A store in memory has no readers, so its statements run on the writer with `query_only` on, and one that would write fails there as on a reader.
- **No I/O inside a transaction.** Effects outside the database go through `work_items` as intent first, and a worker performs them after commit (docs/architecture/07, the intent and receipt pattern).
- **`Commands.execute`** runs a command and stores its receipt in one transaction. Receipts are kept per actor. A retry of the same command by the same actor gets the first result back without running again; the same id with a different command fails with `CommandIdReused`; another actor's id reveals nothing. A command an agent issues for a person records both. A failed command leaves nothing behind.
- **`Ledger.record`** adds a fact to the operational record and a change to the client feed, inside the caller's transaction. `Ledger.notify` adds only the change, for what isn't a fact a person would look up, such as a thread item growing as an agent streams. `Ledger.changesSince` pages through the feed from a cursor, and `Ledger.listen` wakes a reader when the feed grows, once what grew it is committed (a transaction's as it ends, and never one rolled back), so a reader on any connection, the writer's or a reader's, reads what woke it.

## Updates

An update that brings migrations changes the person's store on its first launch. It never leaves them without a way back.

- **A copy first.** Before any pending migration runs, `Database.layer` copies the store into the folder it is given, the profile's `backups`, as `althar-<migration it was at>-<UTC date and time>.sqlite` (`backups.ts`). The copy is made with SQLite's backup API on the store's own connection, so it is consistent with anything in the WAL, and written aside and renamed into place, so a copy that stopped half way is never taken for one. The newest three are kept; anything else in the folder is left alone. Nothing is copied when nothing is pending, or for a store no migration has touched yet, a new profile's.
- **No copy, no migration.** A copy that can't be made fails the layer with `BackupFailed`, and the store stays as it was.
- **A failed migration changes nothing.** The migrator runs every pending migration in one transaction, so one that fails undoes them all. The layer fails with `MigrationFailed`, with the copy and what went wrong. Migrations that leave rows pointing at nothing fail it with `ForeignKeyViolations`, with the newest copy, on that launch and every one after. Either way the database isn't opened, so nothing runs on a store that isn't up to date: the runtime doesn't start, and the desktop app says what happened and where the copy is.
- **The copy opens in the build before.** It is at the migration the store was at, so the version that was installed before the update opens it as it is.
- **Older code refuses newer schema records.** Before migrations or backups, the largest recorded migration id is compared with the supported set. `DatabaseSchemaTooNew` keeps an older build from opening newer data. This guards downgrades; migration ids still require append-only discipline.
- **Managed maintenance reserves the database.** A private, regular single-link `<canonical database>.maintenance` marker blocks opening with `DatabaseInMaintenance`, before constructing the client and again after obtaining the exclusive lock. The managed host passes a matching explicit `maintenanceToken` only after validating its executable and update journal. RPC and environment variables never supply the permit. The reservation spans the updater's stopped/migrating/starting phases; a trusted same-user administrator can still bypass it with another SQLite tool. The standalone host may restore its own snapshot only during pre-runtime preparation; compatible post-start rollback retains writes and incompatible post-start recovery requires corrected code.

## Checks

`bun run check` runs format, type-aware lint and type checks. `bun run test:coverage` runs Vitest with `@effect/vitest` against in-memory and temporary databases, gated at 90% of lines and branches.

## Gaps

- **Fencing by controller generation** is in the schema (the columns exist) but not yet enforced on writes.
- **The artifact store** for bytes, content-addressed on disk, is not built; only artifact metadata is.
- **WAL checkpoints, integrity checks, and backups other than before a migration,** which 07 requires, are not built.
- **Desktop restoration remains by hand:** quit Althar and restore a compatible copy deliberately. The standalone host's managed updater has bounded pre-start automatic restoration; it is not a desktop or whole-profile recovery system.
- **Raw protocol capture** is not in this database. The agent adapter hands it over frame by frame; writing it to a separate bounded file (docs/architecture/07) is not built yet.
