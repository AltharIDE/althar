# @althar/client-store

What a client keeps of its workspace ([docs/plans/sync.md](../../docs/plans/sync.md), 2.2): the objects the feed sends, by kind and id; the collections screens show, each knowing how much of itself it holds; the presses held until what they caused arrives; and where it stands in each of the workspace's logs. It depends on the contract and Effect alone, so the desktop's window and the phone keep one store.

## Use it

```ts
import { type Edit, workspaceOf, makeSync, screensOf } from '@althar/client-store'

// In a scope: its watch and timers end with it. `kept` is the client's own storage (kept/kept.ts), if it has one.
const sync = yield* makeSync(workspaceOf(client), { kept })
yield* sync.hold({ of: 'open', projectId }) // done once what it lacked is read, or the read failed
const view = screensOf(sync.store).board(projectId) // the same view each time it is asked
// In React: useSyncExternalStore(view.subscribe, view.getSnapshot)
// A press: what it shows of each object, over the object as the workspace last said it, and the call that sends it.
const renamed: Edit = { kind: 'card', id: taskId, to: (card) => (card?.kind === 'card' && card.task !== null ? { ...card, task: { ...card.task, title } } : null) }
const answer = yield* sync.press({ commandId, edits: [renamed] }, client.RenameTask({ commandId, taskId, title }))
yield* sync.release({ of: 'open', projectId })
```

A screen holds each collection it shows (`hold`) and lets it go when it closes (`release`). What the store kept of it shows at once; what it lacks is read, gathered with what else is asked within a moment. It reads through its view (`screensOf(store)`: a board, Home, a thread, cards by id, the presses held), which gives the same value while what it is made from is the same.

Each part a screen shows says how much of it is held (`HeldPart`): not read yet, which it draws as its outline, never as empty; `read`, and `whole` where it holds all of it; `stale`, out of date from a change it couldn't follow, while it is read again; `failed`, its last read failed or answered what this client can't use, and it is asked again in a moment; and `missing`, the workspace has none of it (a thread or project it doesn't have), which is asked again when the feed says it may be there.

A press shows at once, before anything waits, and its answer is the send's own, failure too. It is let go in the update that brings what it caused: the objects as new as the change that names its command. Where the workspace refuses it by a code, it is taken back at once. Where the send fails otherwise or is interrupted, or the workspace answers and nothing names it, it stays until its wait is out (`WAITS`), then goes with the read of what it shows that it waits for (store/presses.ts).

`@althar/client-store/testing` has a fake workspace that keeps the contract, objects in the workspace's shape, the store kept in memory, and a seeded random for tests that change the workspace at random.

## Work on it

From `packages/client-store`:

| Command | What it does |
| --- | --- |
| `bun run check` | Format, type-aware lint and type checks |
| `bun run test` | The tests |
| `bun run test:coverage` | The tests with the coverage gate: 90% of lines and branches |
| `bun run verify` | Check and coverage, as CI runs them |

Its `src` is checked with the web's globals and none of Node's (`src/tsconfig.json`), as the window and the phone run it. Its tests run on a test clock: the moment reads are gathered in, how long a thread is followed after it is let go and how long a press waits are moved by the test, never waited out. The runtime's `tests/api/clientStore.test.ts` holds the store to the runtime itself.
