# @althar/persistence-sqlite after the move

The store in three folders: opening it, writing through it, and the migrations, which stay exactly as they are. `src/` keeps `index.ts`. Tests mirror the folders; the tests of the schema the migrations make mirror `migrations/`. `tests/fixtures.ts` and `tests/support.ts` stay at the root of `tests/`.

## Folders

| Folder | What it holds |
| --- | --- |
| `src/database/` | Opening the store: the writer, its lock and the layer that migrates (`database.ts`), the readers' lanes (`readLane.ts`), managed maintenance's reservation (`maintenance.ts`), and the copy before a migration (`backups.ts`) |
| `src/writes/` | What a write goes through: commands run once with their receipts (`commands.ts`), the record and the change feed (`ledger.ts`), revisions (`revisions.ts`), JSON with its keys sorted, so equal values write equal text (`canonicalJson.ts`), the conflicts a write can meet (`errors.ts`), and the task and thread each change in the feed is of (`changeOf.ts`) |
| `src/migrations/` | Unchanged: each migration `NNNN_name.ts` (or a folder of its name, as `0001_initial/`), and the loader that finds them by name (`index.ts`) |

`database` imports `migrations`; `writes` imports neither.

## Renames

Case changes only: `Commands.ts` → `writes/commands.ts`, `Database.ts` → `database/database.ts`, `Ledger.ts` → `writes/ledger.ts`, `Revisions.ts` → `writes/revisions.ts`.

## Judgment calls

- `migrations/` stays as it is, over the cap (112 files) and with its numbered names, as decided. Its `index.ts` is not a barrel but the loader, and `.github/scripts/numbers.py` names it (`LOADER`), so it keeps its name.
- `changeOf.ts`, added after the plan was first written, is the ledger's: it keeps what each change is of as it adds the change.
- `errors.ts` (`RevisionConflict`, `RowNotFound`, `CommandIdReused`) is a write's: no read raises them.
- `schema.test.ts`, `constraints.test.ts`, `outsideProjects.test.ts` and `taskSearch.test.ts` check what the migrations make, so they mirror `migrations/`; `heldStore`, `writerGivenUp` and `backupCopies` mirror `database/`.

## Checks

Every file placed once, no two at one place, no folder over 20 (the migrations aside), names as the rule says (the migrations aside), tests in folders `src/` has, no cycle between folders.

## Paths named elsewhere

- `tests/schema.test.ts` reads `../schema.sql` (`toMatchFileSnapshot`) and `new URL('../src/migrations/', import.meta.url)`: from `tests/migrations/` both gain a `../`. `schema.sql`'s header names the test's path.
- `packages/testing/durations.json` keys the tests by their paths.
- ARCHITECTURE.md and README name `Database.ts`, `readLane.ts` and `tests/schema.test.ts`.
