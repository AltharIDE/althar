# @althar/domain — Architecture

The shared vocabulary of the runtime side: what Althar's identities, states and commands are, written once as Effect schemas and used at every boundary. The repository's [ARCHITECTURE.md](../../ARCHITECTURE.md) sets the general engineering target; the product architecture is in [docs/architecture](../../docs/architecture/README.md).

- **Owner:** Repository maintainers
- **Consumers:** `@althar/persistence-sqlite`, and the runtime, adapters and app–runtime contract to come. Never `@althar/ui`. The runtime in Rust has it as the crate `althar-domain` (`apps/runtime/crates/domain`), generated from it (below).
- **Dependency direction:** depends on `effect` alone. Nothing it imports reads files, starts processes or opens a database.

## What it holds

In three folders under `src/`, beside its entry, `index.ts`; [structure.js](structure.js) is the same table, which lint holds the folders to.

| Folder | What it defines |
| --- | --- |
| `values/` | What every record carries: one branded id per identity and `newId` (`ids.ts`), and `Timestamp` with `now` from the Effect clock (`time.ts`) |
| `states/` | Every state and kind the store records (`vocabulary.ts`), and the node-attempt, provider-session, run, task, attention-request and issue-change lifecycles as data, with `transition` (`lifecycles.ts`) |
| `commands/` | `CommandEnvelope`, the shape of every request to change state (`commands.ts`) |

`commands` imports `values`; `states` imports neither.

## Principles

- **Schemas are the source of truth.** Types come from schemas (`typeof X.Type`), and the same schema validates untrusted data wherever it enters: from the app, from an agent, or from the database.
- **Every identity has its own kind of id.** An id is a prefix, an underscore and a UUIDv7 as 32 hex digits (`task_0192f0b3…`). Ids sort by creation time, say what they identify, and cannot be passed where another kind is expected. The store checks the prefix too.
- **The words are the architecture's.** `suspended`, `cancelled`, `attention_request`: the interface uses other words for some of them, listed in [the glossary](../../docs/glossary.md).
- **Every vocabulary has one list.** The store keeps each vocabulary in a lookup table with the same words, and a test in `@althar/persistence-sqlite` fails if the two differ. Adding a word means a new migration that inserts it.
- **Lifecycles are data.** A state moves only along a listed edge; a state with no edges is terminal. Tests check that every state is reachable and that nothing leaves a terminal state. The diagrams in docs/architecture 03 and 05 draw the same edges, and 06 says the issue changes' in words ("Changing issues").
- **Time and randomness are services.** `now` reads the Effect clock and `newId` uses the `Crypto` service, so tests can fix both.

## The crate in Rust

The runtime in Rust (docs/plans/native/runtime.md, 1.2) has this package as `althar-domain`, in `apps/runtime/crates/domain`. What it holds as data, each vocabulary, each lifecycle and each kind of id with its prefix, `scripts/rust.ts` writes into the crate's `src/generated/` from this package's own values, with their doc comments; `bun scripts/rust.ts` writes them, and `--check` fails where they aren't what it would write. What the package does with them, the crate does by hand: `transition`, `newId` (byte for byte as Effect's `SecureRandom.uuidV7`, given the same bytes and clock), `now`, the patterns an id and a timestamp are checked by, and the edge checks of the runtime's `move` and `make`. The tests here hold the two to the same answers: `lifecycles.test.ts`, `ids.test.ts` and `time.test.ts` keep what the TypeScript answers in the crate's `tests/vectors/` (`@althar/testing/vectors`), which its tests read. A change to a word, an edge, a prefix or what one of them answers is made here, then the crate is written again (`bun scripts/rust.ts`) and the vectors with it (`ALTHAR_WRITE_VECTORS=1 bun run test`).

## Checks

`bun run check` runs format, type-aware lint and type checks, then `bun scripts/rust.ts --check`; lint and format settings are in the repository root's `vite.config.ts`. `bun run test:coverage` runs Vitest with `@effect/vitest`, gated at 90% of lines and branches; it fails where the vectors the crate reads aren't what the TypeScript answers now.

## Gaps

- **Entities are not modelled yet.** Tasks, runs and nodes exist as tables and vocabularies, not as schema classes. They arrive with the runtime code that reads and writes them.
- **Command payloads** have no schemas yet. Each command's payload schema arrives with the command.
