# @althar/contracts after the move

The API's areas in `api/` stay exactly as they are. What lay flat beside them goes into folders that sit either under `api/` (what its areas import) or over it (what is built on the merged API), never both, so no folder and `api/` import each other. `src/` keeps `index.ts`; `testing/` (the `./testing` entry) is unchanged. Tests mirror the folders.

## Folders

Under `api/`, what the areas' calls are made of:

| Folder | What it holds |
| --- | --- |
| `src/versions/` | What a client of another version reads: unions a newer home may add to (`open.ts`), and what went wrong as a stable code, which an `ApiError` carries (`errorCodes.ts`) |
| `src/homes/` | A home and reaching it: its identity apart from its process, machine or URL (`identities.ts`), pairing a device by the operator's code (`pairing.ts`), what counts as a local address (`localAddress.ts`), the names a home answers to at Althar's relay (`relayNames.ts`), and the cloud's pass that it may hold them (`relayPass.ts`) |
| `src/agents/` | A person's own ACP executable and its options (`agentCatalog.ts`), how a model is named where agents' models meet (`models.ts`), and the host an account signs in on (`signInHost.ts`) |
| `src/messages/` | What a message carries beside its words: the person's files and folders (`files.ts`), a goal as the whole composer message (`goals.ts`), and comments on lines of a diff (`lineComments.ts`) |
| `src/pictures/` | What a picture's bytes say it is and what a message's images may be (`pictures.ts`), and a task's screenshots as a collection (`screenshots.ts`) |
| `src/attention/` | What waits on the person: what a home nudges about (`attention.ts`), the one rule every place counts (`waiting.ts`), and what stands between a ready change and merging it (`standing.ts`) |
| `src/automations/` | Automations as the window and the coordinator see them (`automations.ts`), and when one runs (`schedules.ts`) |
| `src/canvases/` | A project's canvases, as every side reads them (`canvases.ts`) |
| `src/settings/` | The Settings screens' sections by the ids their addresses name (`settings.ts`) |
| `src/elsewhere/` | What other tools left for a project's repositories, and what of it a project brings in (`elsewhere.ts`) |
| `src/workers/` | A worker as the window names it and places work on it (`workerPlacement.ts`), its previews (`workerPreview.ts`) and snapshots (`workerSnapshot.ts`) |

The areas, unchanged:

| Folder | What it holds |
| --- | --- |
| `src/api/` | One module per area of calls, with `shared.ts`, `rpc.ts` and `internal.ts` (26 files) |

Over `api/`:

| Folder | What it holds |
| --- | --- |
| `src/protocol/` | The API as one: its areas merged, its version, lanes and who a call comes from (`api.ts`, today's `Api.ts`); Effect RPC over a message port (`transport.ts`); and versioned structured values for a port without structured clone (`wire.ts`) |
| `src/words/` | What a client says: of an error, from its code (`errorWords.ts`), and of a tool call (`toolWords.ts`) |
| `src/projects/` | A project's ink, picked when it is made without one (`inks.ts`), its tasks' branch and title names by a pattern (`names.ts`), and its lead's sandbox as its rules write it (`sandbox.ts`) |

## Renames

`Api.ts` becomes `protocol/api.ts`, a case change with the move.

## Judgment calls

- `api/` keeps 26 files directly, over the cap of 20, as the person decided; nothing is added to it. `Api.ts` doesn't go into it: the lint rule for the areas' rules (`althar/call-rules`) runs over `api/**`, and the merged API isn't an area.
- Today `src/` and `src/api/` import each other (the areas read `open.ts`, `identities.ts` and more beside `Api.ts`, which reads them). After the move no folder does: each one is wholly under `api/` or wholly over it. That is why `errorCodes.ts` (under: `api/shared.ts` reads it) and `errorWords.ts` (over: it reads `ApiError`) are apart, and `inks.ts`, which reads `ProjectInk` from `api/shared.ts`, is in `projects/` and not with `settings.ts` or `elsewhere.ts`, which areas read.
- `open.ts` sits with `errorCodes.ts` in `versions/`: both are how a client reads a home of another version (an error code is an open union of stable names).
- `canvases/`, `settings/` and `elsewhere/` hold one file each: each is a domain of its own that an area reads, named as the runtime names it.
- `relayNames.ts` and `relayPass.ts`, added after the plan was first written, go with `homes/`: identities and pairing codes carry the relay's names, and the pass is a home's. `relay.test.ts` mirrors `homes/`.
- `api.test.ts` covers the areas, so it mirrors `api/`; `apiSchema.test.ts` and `versions.test.ts` (`homeVersionWords`) mirror `protocol/`; `gallery.test.ts` mirrors `pictures/`.

## Checks

Every file placed once, no two at one place, no folder over 20 but `api/`, names as the rule says, tests in folders `src/` has. Folder cycles: one today (`src` ⇄ `src/api`), none after.

## Paths named elsewhere

- `vite.config.ts` (the root's lint): `althar/calls-in-areas` is set on `packages/contracts/src/Api.ts`, which becomes `packages/contracts/src/protocol/api.ts`.
- `.github/scripts/wire.py` names `src/Api.ts` and `src/open.ts`.
- `tests/apiSchema.test.ts` reads `join(import.meta.dirname, '../api.schema.json')`: from `tests/protocol/` it gains a `../`. `scripts/apiSchema.ts` and `scripts/snapshot.ts` name the test's path in their comments.
- `packages/testing/durations.json` keys the tests by their paths.
- AGENTS.md, ARCHITECTURE.md ("What it holds"), `docs/decisions/foundations.md` and `docs/plans/refactor.md` name `Api.ts` and `open.ts`.
