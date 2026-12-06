# @althar/domain after the move

The runtime side's vocabulary stays small, in three folders. `src/` keeps its entry, `index.ts`. Tests mirror the folders; `tests/crypto.ts`, the fixed `Crypto` the id tests share, stays at the root of `tests/`.

## Folders

| Folder | What it holds |
| --- | --- |
| `src/values/` | What every record carries: one branded id per identity and `newId` (`ids.ts`), and `Timestamp` with `now` from the Effect clock (`time.ts`) |
| `src/states/` | Every state and kind the store records (`vocabulary.ts`), and the lifecycles as data with `transition` (`lifecycles.ts`) |
| `src/commands/` | `CommandEnvelope`, the shape of every request to change state (`commands.ts`) |

`commands` imports `values`; `states` imports nothing of the others (`lifecycles.ts` reads the vocabulary's types only from beside it).

## Renames

None.

## Judgment calls

- `ids.ts` and `time.ts` share a folder: both are values made from a service (`Crypto`, the clock) so tests can fix them, which is the one principle ARCHITECTURE.md gives them together.
- `commands/` holds one file. It is the package's other kind of thing, the envelope every request comes in, and its payload schemas arrive beside it (ARCHITECTURE.md, Gaps).

## Checks

Every file placed once, no two at one place, no folder over 20, names as the rule says, tests in folders `src/` has, no cycle between folders.

## Paths named elsewhere

- `packages/testing/durations.json` keys the four tests by their paths.
- ARCHITECTURE.md's table names the modules by file name only; its map becomes the table above.
