# Sync, clients, devices, cloud and multiplayer: a survey for the native (GPUI) client's data layer

Read-only survey of `/home/user/althar` (main at `ecd9541`, "This Mac's workspace passes all of its workers' hooks on…", #1610) and `/home/user/althar-mobile` (its `vendor/althar` submodule is **not checked out** here; its git pin is `3ce960b`, 16 Dec 2026, but the phone's own code still speaks **API v1**, see §5). Written 20 Dec 2026.

Words: the code and docs say **home** and **workspace** for the same thing (the projects one Althar runtime holds). The shape plan renames home → workspace in 0.13; the contract is already mostly renamed (`WorkspaceId`, prefix still `home_`). "Runtime" is the Node/TypeScript process that holds a workspace and is its only writer.

Where I could not confirm something, it says so in place, marked **(unconfirmed)**.

---

## 0. The direction in one page (the plans' own words)

The repository already has a decided target for exactly the "multiplayer, sync-based, cloud" future the owner describes. Two plan documents, both from 7–8 Dec 2026, are the source of truth; the native client should be designed to *them*, not to today's Electron window:

- `docs/plans/sync.md:3-4` — "The plan for one live record that everyone in a project sees on every client, as Althar becomes collaborative and real time."
- `docs/plans/sync.md:14-16` — "It assumes Althar becomes a lot more collaborative and real time: many people in one project, each seeing what the others and the agents do as it happens."
- `docs/plans/sync.md:26-30` — "**Every client keeps a store of the objects it may see.** The workspace keeps it current by pushing the objects themselves, in one order, over the one socket each client already has. Screens read the store, and never wait on the network to show what is known. This is Linear's read path."
- `docs/plans/sync.md:41-48` — "**There are three kinds of write.** A field of a shared record shows at once and holds until confirmed. The workspace orders it, and the last writer wins… Text several people type in at once goes through Yjs. Anything that starts work or reaches outside Althar (start, stop, send, answer, merge, ship) stays a command, as now. It carries its id and, where it decides on what was read, an expected revision. It is never queued to run later while offline."
- `docs/plans/sync.md:49-52` — "**One writer per project stays.** A workspace on a laptop holds a person's projects. In Althar Cloud, an organization's workspace holds its projects, behind the cloud's sync service… The protocol is the same."
- `docs/plans/sync.md:711-718` — Not doing: "GraphQL for clients' calls. CRDTs for anything but long text. Queuing intents offline. Clients reading raw tables or working out cards. A second database on workers. Two-way sync between workspaces."
- `docs/plans/shape.md:29-31` — "**A workspace's runtime stays the only writer of its projects, and does their work.**"
- `docs/plans/shape.md:41-43` — "**Each project has its own log.** Positions, catching up and snapshots are per project, not per workspace. That lets a project be served apart, copied, and moved to another workspace or runtime."
- `docs/plans/shape.md:47-54` — "**One protocol for every client:** subscribe to a project from a position; send commands with ids; a live lane for streaming and presence. A runtime speaks it to its workspace's clients. In Althar Cloud, the cloud's sync service speaks it on the runtimes' behalf, so a client never connects to a runtime there."
- `docs/plans/shape.md:55-58` — "**Every client keeps the sync plan's store.** Reads never wait on the network, and writes show at once. **Postgres is the cloud's control plane's alone:** people, organizations, access and billing. It is never a project's authority."
- `docs/plans/shape.md:243-246` — "One connection carries every project a client may see in one workspace… A person in two organizations has two connections there, and a person's own projects in the cloud count as an organization of one."
- `docs/plans/shape.md:263-266` — "**Signing in** is the cloud's control plane's: the desktop, the phone and the command line show a code, and the person confirms it at althar.ai/device. A session lives on the device's own key. A workspace on a person's own computer needs no account."
- `docs/plans/shape.md:278-282` — "**Rust now:** the worker, the relay and `althar-access`, as now. **TypeScript:** the runtime, the clients and the contract. Rule 4 stays in one language, which the phone also runs. Hermes has no WebAssembly…" ← **a native Rust client contradicts this line; see §6 open question 1.**
- `docs/architecture/07-persistence-security-and-cloud.md:411-436` — "Decided, 8 Dec 2026: every project has one workspace, the TypeScript runtime, as its only writer, wherever it runs. This replaces … a multiplayer Postgres authority…"
- `docs/decisions/desktop-app.md:68-70` (now superseded by the sync plan) — "A full replica of the store in the window, as Linear keeps, isn't worth a second copy of the domain while the runtime is on the same machine." The sync plan (`sync.md:86-101`, "The premise moved") explicitly reverses this.

What's built vs planned, by phase (`sync.md` phases 0–4, `shape.md` phases 0–3 + 0.13):

| Step | State (main `ecd9541`) | Evidence |
|---|---|---|
| Shape 0 (measures) | Built | `docs/research/shape-phase-0.md`, `docs/research/what-spans-projects.md` |
| Shape 1.1 — a log per project, positions per log, API v2 | **Built** | `shape.md:511-514`; migration 0123; `FeedPositions` in `packages/contracts/src/workspaces/identities.ts:86`; `API_VERSION = 2` (`protocol/api.ts:64`) |
| Sync 1.1 — actor + command beside each change | **Built** | table `change_log_causes` (`persistence-sqlite/schema.sql:437`), `ChangeCause` in `persistence-sqlite/src/writes/ledger.ts` |
| Sync 1.2/1.3 — objects on the feed (`card`, `item`, `project`, `gone`), `projections` | **Built** | `contracts/src/sync/objects.ts`, `runtime/src/read/queries/objects.ts` (`PROJECTIONS = { card: 1, item: 1, project: 1 }`, line 58) |
| Sync 1.5 — presses let go by cause (`Changed.command`) | **Built** | `contracts/src/api/workspace.ts:255`, `runtime/src/api/workspace.ts` (`command` only to the sender's actor) |
| Shape 1.3 — live lane apart (`WatchLive`, `live: false`), presence (`SayPresence`) | **Built** (presence said by the desktop, **shown nowhere yet**) | `shape.md:515-524` |
| Shape 1.4 — protocol conformance suite | **Built** | `contracts/src/conformance/*`, run by `runtime/tests/api/conformance.test.ts` |
| Sync 2.0–2.2 — `@althar/client-store`, `GetCollections` | **Built** | `packages/client-store`, `contracts/src/api/collections.ts` |
| Sync 2.4 — desktop on the store | **Partly**: boards, Home, threads' items, cards by id; kept **in memory only** (IndexedDB "for later") | `apps/desktop/src/renderer/data/synced.ts:83-94` |
| Sync 2.3 — phone on the store | **Not built**; phone still on API v1 reads | `althar-mobile/README.md:28`, `src/data/link.ts:264` |
| Sync 3.1 — fan-out by access (gates any member connecting) | **Not built** | `runtime/src/policy/permissions/callAccess.ts:12-16` ("Today's connections … act for the profile's one person and don't consult it") |
| Sync 3.2–3.5 — who did it on screen, presence UI, "pressed together", load | Not built | — |
| Sync 4 — field edits (`EditTask`…), pending edits on disk, Yjs | **Not built** (`EditProjectNote` exists, without a revision: `contracts/src/api/projects.ts:729`) | — |
| Shape 0.13 — desktop signs in to an Althar account; rename | Account calls built **behind a feature flag** (`runtime/src/connections/cloudAccount.ts`, "off until accounts ship"); rename partly done | `contracts/src/api/cloud.ts` |
| Althar Cloud's sync service, hosted workspaces | Not in this repository (althar-cloud's own plan; per the phone's plan "written in Rust", `althar-mobile/DEVELOPMENT.md:106`) **(unconfirmed: repository not available)** | — |
| Multiplayer membership, project grants, `ScopeJoined`/`ScopeLeft` | Not built | `docs/decisions/foundations.md:52` |

---

## 1. How a client stays current today

### 1.1 The record and its logs (runtime side)

All in one SQLite file per profile (`packages/persistence-sqlite/schema.sql`), written only by the runtime:

- `change_log` (`schema.sql:415`): `cursor INTEGER PRIMARY KEY AUTOINCREMENT` (the workspace's **one global order**), `project_id`, `aggregate_type`, `aggregate_id`, `aggregate_revision`, `changed_at`, `checkpoint` (32 hex, random per change, unique; detects restored/divergent history).
- `change_log_places` (`schema.sql:460`): `cursor`, `log` (`''` = the workspace's own log, else `proj_…`), `sequence` (1, 2, 3… per log), filled by trigger `change_log_place` in the same statement. **This is the per-project log of shape 1.1.**
- `change_log_causes` (`schema.sql:437`): `cursor`, `actor_id` (`act_…`), `command_id` (`cmd_…` or null). Who made it and why (sync 1.1).
- `change_log_of` (`schema.sql:451`): the task and thread a change is of (index by thread+cursor, used by `GetCollections … since`).
- `record_events` (facts, kept for good) and `api_commands` / `command_receipts` (idempotency, §4.3).

Writes go through `Ledger` (`packages/persistence-sqlite/src/writes/ledger.ts`): `record(event)` (a fact + a feed change in one transaction) or `notify(change)` (feed change only, e.g. an item growing as an agent streams), and `listen` (a wake queue offered after commit). The **AGENTS.md** rule "Every write must go through the log" is the runtime's (Linear's January 2024 lesson, `sync.md:212-214`).

### 1.2 Positions, cursors, checkpoints — exact schemas

`packages/contracts/src/workspaces/identities.ts`:

```ts
FeedLog       = /^[a-z]+_[0-9a-f]{32}$/      // a project's id (proj_…) or the workspace's own (home_… = WorkspaceId)
FeedCheckpoint= /^[0-9a-f]{32}$/
FeedPosition  = { log: FeedLog, sequence: Int 0..MAX_SAFE, checkpoint: FeedCheckpoint | null }  // null only at sequence 0
FeedPositions = { workspaceId: WorkspaceId, logs: FeedPosition[] }   // line 86
```

- A client keeps **one position per log** (the workspace's own + each non-archived project). The `cursor` (an `Int ≥ 0`, `api/shared.ts:41`) on reads and changes is "the feed's order inside the workspace, never a place to resume from" (`contracts/ARCHITECTURE.md`, Principles).
- Reads that give positions (`positions: FeedPositions`, optional on older workspaces): `GetConnectionInfo` (`ConnectionInfo.positions`, required), `ListProjects`, `GetHome` (`HomeSnapshot.positions`), `GetThread` (`ThreadSnapshot.positions`, `api/threads.ts:240`, plus `conversationVersion` at :235 and `cursor` at :238), and `GetCollections` (`CollectionsRead.positions` + `cursor`).
- The desktop checks positions before watching from them (`apps/desktop/src/renderer/data/checkedWatch.ts`): `workspaceId` must be the expected workspace (`HomeMismatch` otherwise) and each `(sequence === 0) === (checkpoint === null)`.

### 1.3 The calls a client of the feed uses

All in `packages/contracts/src/api/workspace.ts` (group `WorkspaceApi`) and `api/collections.ts`, `api/devices.ts`:

| Call | Kind | Payload | Answer | Rules |
|---|---|---|---|---|
| `GetConnectionInfo` (`devices.ts`) | call | `{}` | `ConnectionInfo { identity, hostDeviceId, apiVersion, appVersion, positions, calls?, has?, relays?, projections? }` (`identities.ts:112-145`) | socket |
| `WatchFrom` (`workspace.ts:504`) | stream | `{ positions: FeedPositions, deltas?: bool, objects?: ObjectsWanted, live?: bool }` | `HeardEvent` | socket |
| `Watch` (`workspace.ts:540`) | stream | `{ deltas?, objects?, live? }` — from **now**, for a client with no places | `HeardEvent` | socket |
| `WatchLive` (`workspace.ts:551`) | stream | `{ deltas? }` — the live lane alone | `HeardLiveLaneEvent` | socket |
| `SayPresence` (`workspace.ts:559`) | call (not a command: no receipt) | `{ projectId?, threadId? }` | void | socket |
| `GetCollections` (`collections.ts:111`) | call | `{ collections: CollectionAsk[1..32] }` | `CollectionsRead { cursor, positions, collections: CollectionRead[] }` | socket, `lane: 'background'` |

`ObjectsWanted` (`sync/objects.ts:27`): `{ kinds: string[] (≤16), threads?: string[] (≤200) }` — the object kinds to be sent with each change, and the threads whose items to send. "To follow others, a client opens a new watch from where it stands and closes this" (no call mutates a running watch, `sync.md:977-980`).

**Events** (`workspace.ts:226-409`), `HeardEvent = OpenUnion('_tag', WatchEvent.members, 'Unknown')` — an unknown `_tag` decodes as `Unknown` and is passed over:

- `Changed` (`:226`): `cursor`, `log`, `sequence (≥1)`, `checkpoint`, `aggregateType`, `aggregateId`, `projectId | null`, `threadId | null`, `renamedTo?`, `renamedByAgent?`, `objects?: FeedObject[]` (only to a watch that asked; each object goes once per batch, with the last change that moved it; **absent where the workspace can't tell cheaply what it moved** — then the client re-reads what it touched), `command?: CommandId` (only to the watches of the **actor** who caused it, i.e. all of that person's devices; never to another person's).
- `SnapshotRequired` (`:286`): `{ log, why: 'moved'|'elsewhere'|'mismatch'|'too_old'|'unheld'|unknown, position: FeedPosition | null }` — that one log must be re-read; the others go on. `position` is where the watch continues in it; `null` = no such log any more (forget it).
- Live lane (`LiveLaneEvent`, `:366`), never logged, no position: `Streaming { threadId, itemId, sequence, kind, agentId, text, offset? }` (with `deltas`, `text` is what came after `offset`; `offset: 0` = whole), `Context`, `Commands`, `Background`, `Launches`, `Terminals`, `PlanUsage` (whole each time), `CloudAccount` (a nudge only), `Drafting`, `Output`, `Presence { id (per connection), actorId, deviceId, at: PresencePlace | null }`. `PRESENCE_LASTS = 60_000` ms; a client re-says it every third of that (`workspace.ts:306`).

### 1.4 What the runtime does for `WatchFrom` (exact semantics a client relies on)

`packages/runtime/src/api/workspace.ts`, `from` and `changes`:

1. Reads where the feed stands (`cursorNow`) and every log's head (`queries.logs`).
2. For each position the client sent: unknown log → `SnapshotRequired elsewhere, position null`; `sequence > head` → `elsewhere`; older than the log keeps → `too_old`; checkpoint doesn't match the change at that sequence → `mismatch`. Each of those is followed by "go on from the head".
3. Logs the client didn't name: archived or empty → just followed; begun after the watch → **from their start** (a project made meanwhile); otherwise → `SnapshotRequired unheld` with the head.
4. Places of another workspace refuse the whole watch (`SnapshotRequired` failure, `elsewhere`).
5. Then pages the feed in batches of 500 changes from the earliest needed cursor; per log, skips what the client has; a gap in a log's sequence → `SnapshotRequired moved`. Waits for `ledger.listen` or a 1 s fallback poll (`FEED_FALLBACK`).
6. With `objects`, each batch's objects are made once for every watch (`queries.objectsFor`, `read/queries/objects.ts`; kept in memory up to `KEPT_BYTES = 32 MB`, `MADE_AT_ONCE = 8`), on the store's readers.
7. Merged with the live lane unless `live: false`; the live lane sends only the **newest** of each key to a slow watch (`newestOf`), and with `deltas` only what was added (`deltasFor`).

The conformance cases (`packages/contracts/src/conformance/`: `subscribing.ts`, `restarts.ts`, `commands.ts`, `objects.ts`, `liveLane.ts`) state these as wire-level properties, e.g. "a change names the command that caused it to its sender's watch, and to no other person's", "a retry with the same id is answered from the first one's receipt, and changes nothing again". They test **servers** (runtime today, the cloud's sync service later), via an adapter (`conformance/server.ts`: `connect(who: 'person'|'device'|'actor')`, `settled`, `project`, `trim`, `jump`, `lapse`, `agent`, `turnsAt?`).

### 1.5 Objects and collections (what a replica is made of)

`packages/contracts/src/sync/objects.ts` — `OBJECT_KINDS = ['card', 'item', 'project']`, plus `gone`. Every object carries `at: Cursor` (where the global order stood as it was made; "of an object and a read of the same thing, a client keeps whichever is newer by `at`").

- `CardObject` (`:40`): `{ kind:'card', id (task id; or the project's id for a project's own calls), projectId, at, task: BoardTask | null, calls: KnownArray<BoardCall>, onHome: bool, settled: bool, turnsAt: string | null, here?: { deviceId, localTaken: { taskId } | null } }`. `onHome` and `settled` are the **runtime's rules** sent as fields (rule 4: "one rule decides"), so a client never computes them. `turnsAt` = when the clock alone changes the card next. `here` = what differs on the workspace's own computer.
- `ItemObject` (`:70`): `{ kind:'item', id, threadId, at, item: KnownOrNull<ThreadItem> }` — `null` for an item kind the client doesn't know.
- `ProjectObject` (`:81`): `{ kind:'project', id, at, project: ProjectSummary, settledTotal: Int }`.
- `GoneObject` (`:94`): `{ kind:'gone', of: 'card'|'item'|'project'|unknown, id, at }`.

`packages/contracts/src/sync/collections.ts` — **one rule for where an object belongs**, shared by runtime and client:

- `CollectionKey` (`:24`): `{of:'items', threadId}` | `{of:'open', projectId}` | `{of:'settled', projectId}` | `{of:'projects'}`; `collectionName()` (`:57`) → `items:<id>`, `open:<id>`, `settled:<id>`, `projects`.
- `CollectionPlace` (`:44`): array (≤4) of string|number, compared term by term (`comparePlaces`, `:109`); an item's is `[sequence]`, an open card's `[createdAt, id]` (a project's own card `['', projectId]` first), a settled card's `[settledAt ?? createdAt, id]`, a project's `[id]`.
- `collectionsOf(object)` (`:78`) — membership; a withdrawn user message and unknown items are in none; an artifact's chat only while open.
- `collectionsTouched(change, coordinatorsOf)` (`:128`) and `touches(change)` (`sync/touches.ts`) — for a change that came **without** objects: which collections/screens it may have moved.

`packages/contracts/src/api/collections.ts`:

- `CollectionAsk` (`:36`): one of `{key, limit?}` (newest part), `{key, limit?, before: CollectionPlace}` (older page), `{key, limit?, since: {cursor, version|null}}` (what moved since). `COLLECTION_PAGE = { most: 200, unsaid: 50 }`; open cards and projects are always read whole.
- `CollectionRead` (`:95`, open union): `Range { members: FeedObjects, from: CollectionPlace | null (null = reaches the start → whole), version: Int|null, log: FeedLog|null, restarted?: 'far'|'version'|'unfilled'|'ahead'|'whole' }` | `Changes { members, version, log }` | `NotFound` | `Unknown`.
- A collection the record can rewrite has a **version** (a thread's `conversationVersion`, moved by undo/clear/restore): a part held at another version is dropped and re-read.

Measured size (`docs/research/shape-phase-0.md:38-41`, measure 0.5): a whole project as objects is **7,920–8,984 objects, 2.7–3.3 MB of JSON, 4.6–5.5 MB of JS heap**; items are 84–87% of it; objects load in 22–26 ms vs 5–24 s for today's queries.

### 1.6 The client store (`packages/client-store`) — the reference implementation

Depends on `@althar/contracts` and Effect only; `src/` checked with web globals so it runs in the renderer and (planned) on Hermes. ~2,300 lines of source (plus a 530-line fake workspace in its `testing` entry) and ~2,250 of tests (incl. `tests/sync/oracle.test.ts`, `tests/store/tanstack.test.ts`; runtime holds it to the real thing in `packages/runtime/tests/api/clientStore.test.ts`). Its README is a good spec.

**What it holds** (`src/store/store.ts`, `objects.ts`, `collections.ts`, `presses.ts`, `snapshot.ts`):

- `synced` objects by key `kind:id`, each with `holds` (the cursor it is valid for) and `at`; **gone tombstones** (`gone` map) so an older read can't resurrect what the feed said is gone, pruned once no older read can land (`prune`, `inFlight` marks); indexes by parent (thread → items, project → cards, `'projects'`), and each project's coordinator thread.
- `held` collections (`Held`, `collections.ts`): `from` (where the held part begins: `null` = whole, `undefined` = not read), `version`, `log`, `asOf`, `staleFrom`, `truncated`, `readAfter`, `checkAfter`, `failed`, `missing`, `holders`, `usedAt`; plus a sorted `placement` per collection.
- `positions` per log, `workspaceId`, `cursor`, `projections`, `touches` (last 4,096 changes it couldn't keep collections current through, for reads landing behind them), `holdings` (presses).
- Immutable `Snapshot` (`snapshot.ts`): `cards`, `projects`, `items` (by thread), `collections` (each a `CollectionView { key, members, from, read, whole, stale, failed, missing, version }`), `presses`. A new snapshot reuses every unchanged part (structural sharing) for `useSyncExternalStore`.

**Applying the feed** (`store.heard(events, now)`):

- For each `Changed`: if the log's stored position is the same change → skip; if `sequence !== position.sequence + 1` → treat as `SnapshotRequired` (`moved`/`mismatch`) **client-side**; else advance the position, `put` each object with `holds = max(object.at, event.cursor)`, attach the command (§1.7), and mark out of date every collection the change touched that its objects don't cover (all touched ones if it came without objects; a thread's items if the watch doesn't follow that thread; a `thread` aggregate change always marks its items, since its version may have moved).
- `SnapshotRequired`: set/forget the log's position and **truncate** the collections that log moves (keep showing what was held, marked, until a fresh newest read replaces it in one update — TanStack DB's truncate); `elsewhere` = every collection, the order itself may have gone back (`forgetOrder`).
- Then let go presses whose cause arrived, then commit one snapshot.

**Driving it** (`src/sync/driver.ts`, `makeSync(workspace, { kept?, pages? })`):

- `Workspace` port (`src/sync/workspace.ts`): `getCollections(asks)`, `watchFrom(positions, objects)`, `projections`. A client supplies it from its RPC client (`workspaceOf`).
- Opens on what was kept (`Kept.read`), drops kinds whose projection number changed, then **one** watch: `WatchFrom(store.positions(), { kinds: OBJECT_KINDS, threads: followed })`. To follow a different set of threads it interrupts the old watch and opens a new one from the store's positions (a semaphore makes it one at a time). The watch restarts after `AGAIN = 1 s` when it ends; refused whole with `SnapshotRequired` → `store.startOver()`.
- Screens `hold(key)` / `release(key)` collections. A held thread's items are **followed** (sent with the watch); after release they linger `LET_GO = 5 s`, then are kept unfollowed and marked out of date on their next change, catching up with `since` when held again. At most `KEPT_UNHELD = 16` unheld collections are kept (LRU); at most `FOLLOWED_AT_ONCE = 200` threads.
- Reads are gathered for `GATHER = 20 ms` and sent ≤32 per `GetCollections` (`src/sync/loader.ts`); a need already in flight is awaited, not re-asked; a failed or unchanged read waits `AGAIN` before asking again.
- Keeps changes to `Kept` `KEEP_AFTER = 2 s` after they happen, incrementally (`KeptChanges { whole, positions, cursor, projections, objects, objectsGone, collections, collectionsGone }`); whole again after a failed write. **Objects and positions are written together** (the phone's acceptance test: a kill mid-apply never leaves the disk ahead of what it holds).
- Screens read selectors (`src/screens/selectors.ts`): `board(projectId)`, `home()` (a filter over every project's open cards, by `onHome`), `thread(threadId)`, `cardsById(ids)`, `pressesHeld()`; each `HeldPart { read, whole, stale, failed, missing }` — **a list is empty only when whole** (never draw "not read" as empty).

### 1.7 Optimistic presses and how they are reconciled

Two mechanisms coexist in the window today.

**(a) Presses over the store** — `client-store/src/store/presses.ts`, used via `synced.press({ commandId, edits }, send)` (`apps/desktop/src/renderer/data/synced.ts`), e.g. moving a card (`features/board/useWorkActions.ts:188-191`), task renames (`features/task/useTask.ts`), asides:

```ts
interface Edit {
  kind: 'card'|'item'|'project'; id: string
  to: (synced: KeptObject | undefined) => KeptObject | null   // the object as shown, recomputed over each new synced object; null hides it
  made?: true | { madeAs: (object) => boolean }              // an object the press creates itself (e.g. a message on its way)
  until?: (synced) => boolean                                // for effects that land in steps
}
interface Press { commandId: string; edits: Edit[] }
type Standing = sent | answered | lost | named(cursor) | checking(after, names)
WAITS = { sent: 15_000, answered: 5_000, lost: 5_000, named: 5_000, checking: 10_000 }
```

- Shown at once: every snapshot computes `shown(key) = edits applied in press order over the synced object` (TanStack DB's `recomputeOptimisticState`), so another person's/agent's change to the same object still shows under the press.
- **"Held until a change names its command"**: when a `Changed` arrives with `command === press.commandId`, the press becomes `named(cursor)`; objects that came with that change are its `caused` set. It is let go **in the same update** as the last of its objects arrives as new as that change (or as `until` says), so the old value never flashes.
- Refused by the workspace with an error **code** (`refusalOf`), other than `ConnectionClosed` or `CommandRefused{why:'outcome_unknown'}` → taken back at once. A transport failure → `lost`, held until named or its wait ends.
- Wait ends with nothing naming it (a command that changed nothing, or whose change Althar writes later with no command) → the collections it shows in are re-read (`checking`), and it goes in the update that brings that read.

**(b) `usePress`** (`apps/desktop/src/renderer/data/press.ts`, 55 lines) for everything not in the store (settings, TanStack Query cache): `show(at)` synchronously, `send()`, `kept(answer)`, `back(failure)` — with "latest wins" ordering for presses on one thing. Plus per-feature holds that the sync plan says should retire into (a): `useAsideMoves`, `useGoneAtOnce` (`data/goneAtOnce.ts`), `useSetting`.

Rules these implement — `docs/decisions/foundations.md:185-191`, "The UI is instant": (1) a press changes the window first; (2) what the window showed holds until a read confirms it, never taken back by an older read; (3) what failed is taken back with a line; (4) one rule decides on both sides (`@althar/domain`, `@althar/contracts`, or a field the runtime sends); (7) the window names what it makes (`proj_`/`task_` + UUIDv7 made client-side, `data/client.ts` `newProjectId`, `newTaskId`; `cmd_` + 32 hex via `newCommandId`). Lint enforces (1) (`althar/press-at-once`).

### 1.8 What is *not* in the store yet, and how it stays current

`apps/desktop/src/renderer/data/feed.ts` (`follow`): everything else (~50 TanStack Query keys in `data/reads.ts`: projects, home's events, rules, notes, connections, settings, skills, agent tools, automations, canvases, a thread's **head** (`GetThread`, whose answer still carries a page of items; the window takes its items from the store), coordinator snapshot, plan usage, cloud account, search, outputs, documents…) is re-read by the contract's `touches(change)` → places → query keys. On screen: re-read after `GATHER = 60 ms`; off screen: marked, re-read on return (or with the `x-althar-lane: background` header via `client.behind`). A read in flight when a change touches it is re-read once more when it lands (never cancelled). `SnapshotRequired` for a log re-reads every query of that log (`restartReads`). `PlanUsage` is put in the cache whole; `CloudAccount` invalidates the account queries. A thread's head waits for the store to have caught up to the head's `cursor` before both show (`caughtUp`, `synced.ts`, `CATCH_UP = 2 s` bound).

The sync plan intends this part to shrink to "what isn't synced" (settings, connections, diffs, outputs: `sync.md:604-606`); still open whether thread heads and Home's `HomeEvent`s become objects (`sync.md:1011-1014`).

### 1.9 Offline, reconnect, catching up after a gap

- **Desktop, its own computer's runtime**: commands that got no answer (not a refusal) are retried once after 300 ms with the same id (`retryingCommand`, `data/client.ts`); the store's watch restarts after 1 s from its positions; `WatchLive` restarts after 1 s and re-reads plan usage/folders/account (nothing of the lane is replayed). The kept store is **memory only, per page** (`keptFor`, `synced.ts:83-94`): a reload or restart starts cold.
- **Desktop window on another computer's workspace**: commands are **sent once, never replayed** (`data/client.ts`: "Remote commands are sent once and never replayed automatically"); a watch that ends or breaks (other than `SnapshotRequired`) **closes the connection**, and the window connects again; the kept store survives the reconnect (same page) so it resumes with `WatchFrom` from its positions.
- **Catching up after a gap**: per log, `WatchFrom` resumes from the position; a log the workspace can't continue → `SnapshotRequired` for that log only; collections held unfollowed catch up with `GetCollections … since { cursor, version }`, which the runtime answers with `Changes` or with a `Range` restarted (`far`, `version`, `unfilled`, `ahead`, `whole`).
- **Phone**: see §5 — API v1, re-reads everything on screen on reconnect, keeps dated reads on disk without positions.
- **Offline intents are never queued** (`sync.md:536-537`; phone plan `DEVELOPMENT.md:337-338`). Only field edits (Phase 4, unbuilt) are planned to persist and replay.

### 1.10 The wire, for a Rust implementation

A Rust client of this wire already exists as a spike: `/home/user/gpui-spike/kit/src/althar.rs` (180 lines, serde_json only), which read `GetThread` from a real runtime over its local socket "the first time it ran" (`/home/user/gpui-spike/RESULTS.md`, "Test 2"). The pieces:

1. **Framing (sockets, SSH bridge, WSS binary messages)**: 4-byte big-endian length + UTF-8 body (`packages/transport-node/src/stream/streamPort.ts`); auth frames ≤16 KiB, RPC frames ≤96 MiB.
2. **Body codec** — `packages/contracts/src/protocol/wire.ts` `encodeWire`: `{"version":1,"data":<v>}` where `null|string|bool|finite number` pass through, `undefined → {"type":"undefined","value":null}`, bigint → `{"type":"bigint","value":"…"}`, `Uint8Array → {"type":"bytes","value":<base64>}`, arrays → `{"type":"array","value":[…]}`, plain objects → `{"type":"object","value":[[key, v], …]}` (duplicate keys refused; depth ≤64; ≤1,000,000 values). On a `MessagePort` (Electron) structured clone is used instead — irrelevant to a native client.
3. **Authentication before RPC** (transport-specific, §2): first frames are a hello/proof and an `Authenticated { type, identity: ClientIdentity, apiVersion }` frame (`stream/authentication.ts:19`).
4. **Effect RPC worker protocol** (`contracts/src/protocol/transport.ts`): client sends `[0, request]` or `[1]` (close); server sends `[0]` (ready) then `[1, response]`. Requests: `{_tag:'Request', id (string ≤128 or safe int), tag, payload (schema-encoded), headers: [[k,v]…] (≤128), traceId?, spanId?, sampled?}`, `{_tag:'Ack', requestId}`, `{_tag:'Interrupt', requestId}`, `{_tag:'Ping'}`, `{_tag:'Eof'}`. Responses: `{_tag:'Chunk', requestId, values:[…]}` (stream elements), `{_tag:'Exit', requestId, exit:{_tag:'Success', value} | {_tag:'Failure', cause:[…]}}`, `Defect`, `Pong`, `ClientProtocolError`.
   - **Streams need acks**: Effect 4.1.7's worker-runner server protocol sets `supportsAck: true` (`node_modules/.bun/effect@4.1.7/node_modules/effect/src/rpc/RpcServer.ts:1752`) and holds each stream behind a latch per request (`:475`), so a client must send `Ack {requestId}` after each `Chunk` or the stream stalls. (Confirmed in Effect's source; not exercised by the spike, which only made a non-stream call.)
5. **Headers**: every request carries `x-althar-api-version: 2` (`API_VERSION_HEADER`, refused otherwise with `ApiVersionMismatch`); reads nobody waits on carry `x-althar-lane: background` (`LANE_HEADER`).
6. **Errors**: `ApiError { reason, message, code?: ErrorCode, … }` — decide by `code` (`refusedAs`/`refusalOf`, `versions/refusals.ts`), never by words; words are the client's (`@althar/words` → `errorWords`). Codes are an open union (`Unknown`).
7. **The wire as data**: `packages/contracts/api.schema.json` (1.05 MB; 352 RPCs, 428 `$defs`), written by `bun run snapshot`, checked by CI's wire check (`.github/scripts/wire.py`). Each RPC lists `kind` (call/command/stream), `socket`, `admin`, `here`, `lane`, payload/success/error schemas. **Open unions are recognisable**: an `anyOf` whose last branch is `{ "_tag": { "allOf": [{ "not": { "enum": [known…] } }] } }` (e.g. `HeardEvent`). This is the natural source for generated Rust types.
8. **Version rules a client must keep** (`foundations.md` "Clients of another version", `:132-169`; `contracts/ARCHITECTURE.md`): decode answers leniently (unknown fields dropped; unknown union members → fallback / dropped from lists / `null`), encode payloads strictly; never make a call the workspace doesn't list in `ConnectionInfo.has` (absent = has everything); for a socket, only calls in `calls`; refuse a different `apiVersion` and say which side to update.

---

## 2. Who can be a client

### 2.1 Identities (all `prefix_` + 32 hex, `identities.ts:7-15`)

`WorkspaceId` (`home_…`), `ClientDeviceId` (`dev_…`), `PersonId` (`act_…`, also agents and Althar itself as actors), `OrganizationId` (`org_…`), `ProjectIdentity` (`proj_…`); `CommandId` `cmd_…`. `ClientIdentity = { workspaceId, actorId, deviceId, role }` with `ClientRole = 'window' | 'paired_device' | 'socket' | 'internal'` — **"Established by authenticated ingress. None of these fields are accepted from an ordinary RPC payload."** (`identities.ts:24`; `foundations.md:29`).

**Today every connection acts as the profile's one person** (`runtime/src/api/api.ts:189-196`: `actorId: instance.personId`). Devices differ (`deviceId`), roles differ (authority), but there is no second human actor yet: "Registered devices currently act for that profile's owner and can reach all its projects. They are not organization members or project guests." (`foundations.md:34`).

### 2.2 Authority levels (call rules, `contracts/src/api/rpc.ts`)

- **window** — the person's word (answering asks, pushing, merging, posting…). The local Electron window, the CLI's own in-process task, and a `paired_device` (the person's window enrolled as the workspace's **owner** over SSH, ADR-120; `desktop/src/main/workspaces/owner.ts`).
- **socket** — may make only calls marked `socket: true`; "can never give the person's word" (`foundations.md:29-31`). Since 1 Dec 2026 a socket may do most everyday things (settings, start/stop tasks, goals), but not answer, merge, post, publish, or undo the irreversible.
- **admin** (`AdminOnly`) — only the person's own clients (window, or a workspace service's own operator socket): pairing, relay, workers.
- **here** (`HereOnly`) — only a window on the runtime's own computer: the Althar Cloud account calls (`api/cloud.ts`), opening an editor there, measuring its disk.
- `GetConnectionInfo.calls` tells a socket what it may call; `has` lists every call the workspace has; the client refuses before sending (`refusingCalls`, `workspaceTooOldFor`, `refusedHere` in `desktop/src/renderer/data/client.ts`).

### 2.3 Clients, transports and authentication

| Client | Transport | How it authenticates | Role it gets | Store? |
|---|---|---|---|---|
| Desktop window → its own computer's runtime | Electron `MessagePort` from main to the runtime's utility process (`main/runtimeProcess/runtimeProcess.ts`) | None: process ancestry; identity set by the host | `window` | client-store, memory |
| Desktop window → workspace over **SSH** | Main forks a "workspace connection process" (`connectWorkspaceProcess`, `main/workspaces/main.ts:486-540`) running `openSshConnection` → host's `connect-stdio` bridge → private socket; bridged to the renderer by a `MessagePort` | SSH proves the OS account (socket authority via the local endpoint's launch secret); or, where the workspace enrolled this window's key as owner (`claim-owner`, ADR-120), the bridge opens the socket raw and the client answers the workspace's challenge with its Ed25519 key end to end | `socket`, or `paired_device` (owner) | client-store, memory |
| Desktop window → workspace over **HTTPS/WSS** (pairing code) | Same connection process; `openHttpsConnection` (`transport-node/src/https/webSocket.ts`): TLS pinned to the workspace's SPKI (+ operator cert as trust anchor); POST `/v1/connections/challenge {homeId, deviceId}` → `ClientChallenge`; sign `clientChallengeMessage` with the device's Ed25519 key; `wss://…/v1/api` with `authorization: Althar-Device <base64url(JSON{challenge, signature})>` | Ed25519 device key registered by a one-use pairing invitation (`IssueDevicePairing`/`RegisterClientDevice`, `PairingRegistration`); keys in the OS keyring via main (`main/workspaces/credentials.ts`) | `socket` (the client **requires** `role === 'socket'` here) | client-store, memory |
| …the same, **through Althar's relay** | `WorkspaceDial`: dial `<region>.althar-relay.net:443`, SNI `h-<workspace hex>.<region>.<domain>`; TLS still end to end, pinned to the workspace's key (`apps/relay/PROTOCOL.md` §1-4) | Same challenge | `socket` | — |
| Desktop window → **WSL** distro workspace | `wsl.exe` stdio bridge (`transport-node/src/wsl/`) | As SSH | `socket`/owner | — |
| **CLI**, own task | In-process runtime over a port (`apps/cli/src/local/local.ts`) — can't run while the app holds the profile | Process | `window` ("the command line's own task has a window's powers") | No (re-reads, `WatchFrom` with deltas) |
| **CLI** attached | Desktop's private local socket (`profile/api/endpoint.json` + launch secret; on unless turned off, `foundations.md:36`) or SSH (`apps/cli/src/attachment/attachment.ts`, `WatchFrom`) | Launch secret / SSH | `socket` | No |
| **Phone** (althar-mobile) | Native pinned HTTPS + binary WSS (`modules/home-transport`: URLSession / OkHttp), directly or through the relay | Ed25519 key in Keychain/Keystore (`modules/device-key`), signed challenge | `socket` (connection-only) | Its own read cache (§5) |
| Phone with an **approval key** (proposed) | Same + `BeginApproval` challenge signed by a P-256 Secure Enclave/StrongBox key (`docs/decisions/proposed/119-…`) | One-use signed challenge per act, enrolled by the owner | Person's word per act | — |
| **Workers** | gRPC + Protobuf, mutual TLS to the workspace's own CA (`foundations.md:114`, and "Adding a worker, 23 Nov 2026", `:119-125`) | P-256 client cert | Not an API client | — |
| **Cloud's sync service** (planned) | Speaks the same protocol to every client, one connection per organization, via Cloudflare + gateway (`althar-mobile/DEVELOPMENT.md:101-111`) | Althar account session on the device's key (device grant, RFC 8628, signed; `runtime/src/connections/cloudAccount.ts`) | Member, by `@althar/access` | Every client's store |

Revocation ends live connections and refuses reconnects; an admitted command still finishes ("disconnect is not cancellation", `foundations.md:36`).

### 2.4 Access rules — `@althar/access`

- Rust crate `packages/access/core` (`althar-access`), also built to **WebAssembly** and checked in (`packages/access/src/rules/wasm.ts`), called with one JSON request/answer (`core/src/ops.rs`). Althar Cloud links the crate; homes run the WASM. A native client can link the crate directly.
- Holds: permissions catalogue and built-in roles (org: Owner, Admin, Member, Billing manager, Auditor; project: View, Contribute, Maintain, Admin), `authorize`, `visibleProjects(index, actor, now)`, the **signed access list** a cloud control plane compiles for a home (Ed25519, `accessList/sign.ts`), setup reach (presets/skills/MCP), teamwork (`overlap.ts`: tasks touching the same files; `wakes.ts`: agents messaging teammates' agents). Rules: access only adds up; private projects by grants alone; grants can expire and be limited to repositories; a service account never gives the person's word; "answer not found for what someone can't see, never forbidden".
- The runtime has a full per-call table (`runtime/src/policy/permissions/callAccess.ts`: each call `open | visible | organization | project(locator) | personal`), **not applied to today's connections**. Sync 3.1 (fan-out by access) is the gate before any member connects (`sync.md:817-818`).

---

## 3. Multiplayer and cloud today: built vs planned

**Built**
- Several **clients per person** on one workspace: windows on this computer, windows on other computers (SSH/HTTPS/WSL/relay), the CLI, the phone. Each change carries its actor and command (`change_log_causes`); `Changed.command` goes to all of that actor's devices, so a press on one device lets go when the change arrives there, and the other devices just see the change.
- **Presence** wire: `SayPresence { projectId?, threadId? }`, `Presence` events on the live lane, kept in memory (`runtime/src/store/instance/presence.ts`), expiring after 60 s or on disconnect, only to connections that may see the place, never to its own connection. The desktop says where it looks (`renderer/features/tabs/presence.ts`). **Nothing draws presence yet** (`shape.md:523-524`).
- **Relay** (`apps/relay`, Rust): a blind TLS passthrough so phones/windows reach a workspace behind NAT; the workspace holds one outbound link (`transport-node/src/relay/relayLink.ts`, ALPN `althar-link/1`, HTTP/2 `CONNECT` per client); passes signed by Althar Cloud. "The relay keeps no project state" (`07-…cloud.md:438`).
- **Althar account** (cloud control plane client) in the runtime, behind a flag: device-code sign-in, session bound to a device key, profile/passkeys/places/deletion (`contracts/src/api/cloud.ts`, all `here: true`). Signing in uploads nothing.
- **Access rules** engine, signed access lists, the per-call access table (unused for connections).
- **Organization concepts in the schema of identities**: `OrganizationId`, `ProjectOwner = person | organization` (`identities.ts:16-19`).

**Planned (not built)** — with the plans' statements
- **Members connecting**: "No member connects to a workspace before this lands" (fan-out by access, `sync.md:817-818`); scopes: a project the actor may see, the workspace's own, the person's own (drafts, asides, pins, their computer's chats) (`sync.md:299-307`); `ScopeJoined` / `ScopeLeft` (client deletes the project's objects in memory and on disk) (`sync.md:313-323`); grants checked at expiry.
- **Who did it on screen** (3.2), **presence UI** (3.3: "who is in a project, on a task or in a thread; who is typing in a composer or a field; and where they are on a canvas", `sync.md:551-555`), **pressed together** (3.4: one wins via `move`, the other refused "with a code that says who moved it first", `sync.md:542-547`).
- **Editing together** (Phase 4): editable fields per kind with a permission and **one function that applies the edit, shared by client and workspace**; `EditTask` (folds `RenameTask`), `EditProjectNote` with the revision seen; pending edits kept on disk with ids, resent after a drop, re-applied over each arriving object, let go when an object names the edit as its cause; last writer wins per field; "tells the editor who changed it meanwhile" (`sync.md:478-500`). **Yjs** for a task's description and a project's notes, merged on the workspace, plain text written back into the record for agents, typing positions on presence — "This comes last (4.4)" (`sync.md:518-529`).
- **Coordinator per person within a project** under multiplayer; its chat in the person's scope (`shape.md:199-203`).
- **Althar Cloud**: an organization's workspace on the same TypeScript runtime, possibly several runtimes per workspace by moving projects by their logs; the **sync service** fans out objects by access, speaks the same protocol, runs the same conformance suite; clients never connect to a hosted runtime (`shape.md:150-162`, `:247-250`). Postgres only for the control plane. Cloud workers for any workspace.
- **Web client later** — "browsers can't pin its runtime's own TLS key, so it needs an encrypted channel inside the relay's connection" (`shape.md:495-497`).
- Messages between projects via outbox/inbox (`shape.md:204-206`).

What the architecture README still lists as a non-goal for the first demo: "CRDT-based collaboration" (`docs/architecture/README.md:284`) — superseded in spirit by sync 4.4's Yjs-for-long-text.

---

## 4. Conflict and authority model

### 4.1 Authority
- **The runtime is the one writer** of its workspace's record, everywhere (laptop, server, cloud): `shape.md:29-40`, ADR-103 "One project authority, several clients" (`docs/decisions/proposed/103-…md:88-119`: "Do not put it on a network share, replicate a writable copy to each client…"). SQLite with an exclusive lock; one file per profile; `synchronous = NORMAL`.
- **Clients hold read replicas of server-made views** (objects), never of tables, and never compute views themselves: "Clients work out every view from raw models — **Change.** The workspace keeps working out the views: cards, items, calls. Their inputs include git, sessions and code hosts, which no client holds." (`sync.md:203`). Objects are immutable from the client's side; replaced whole by revision/`at`.
- A project moves between workspaces only as a stopped, versioned export/import with the old writer fenced (ADR-103; `docs/architecture/07-persistence-security-and-cloud.md:448-450`). No two-way sync between workspaces.

### 4.2 Conflicts
- **Intents** (start, stop, send, answer, merge, ship): server-ordered commands. Row state moves through `move` (`runtime/src/store/records/records.ts`) "from the states that allow it", each edge checked against its lifecycle in `@althar/domain` — so of two concurrent presses one wins; the loser is refused (today by a code; 3.4 adds who). Some commands carry an **expected revision** (compare-and-set): `revision` on `PostReviewDraft`, `FileIssueDraft`, `TurnOnAutomation`, `RunAutomationNow` (refused `DraftChanged`), `expectedRevision` on project-rules changes (`desktop/src/renderer/data/client.ts` `ProjectRulesChange`).
- **Fields** (planned): last writer wins per field, in arrival order at the workspace, the client re-applying its pending edits over what arrives.
- **Long text** (planned): Yjs. Nothing CRDT/OT exists in the code today (no `yjs`/`automerge` dependency anywhere).
- **Messages to one lead from two people**: ordered by the runtime (`accepting` decides now vs queued), `sync.md:546-547`.

### 4.3 Idempotency
- Every command payload has `commandId: /^cmd_[0-9a-f]{32}$/` made by the client (`rpc.ts` `command()`, `IsCommand`).
- `api_commands` (`schema.sql:125`): `(actor_id, command_id)` primary key, bound to `method`, `request_digest`, `workspace_id`, `device_id`, `role`, state `pending|succeeded|failed|uncertain`; `command_receipts` (`schema.sql:500`): result kept. A retry with the same id returns the first result; same id with a different payload → `CommandRefused { why: 'id_reused' }`; a crash mid-command → `CommandRefused { why: 'outcome_unknown' }` (`versions/errorCodes.ts:448`) rather than running an external effect twice (`foundations.md:38`).
- Clients: the local window retries once with the same id; remote clients never replay; the phone journals the exact command (id included) on disk before sending and offers an explicit retry with the original id after reconciliation (`althar-mobile/DEVELOPMENT.md:321-333`; `src/data/inputJournal.ts`).
- Ids for new things are made by the client (UUIDv7 projects/tasks), so a retried create is the same entity.

### 4.4 Versions between clients and workspaces
`foundations.md:132-169` and `contracts/ARCHITECTURE.md`: one major `API_VERSION` (2 since 9 Dec 2026, because positions became per log); within a major, any client works with any workspace: open unions on decode (`versions/open.ts`: `OpenLiterals`, `OpenUnion`, `KnownArray`, `KnownOrNull`), strict encode, optional fields only, `has`/`calls` gating, error codes with client-side words, `projections` per object kind (a workspace raises a kind's number when it changes how it works the kind out; clients drop and re-read that kind; `sync.md:575-579`), the store's own disk format versioned and dropped rather than migrated (`sync.md:580-581`). The CI wire check judges both directions. Known gap: a newer client's payload to an older workspace isn't judged.

---

## 5. The mobile client's architecture (althar-mobile)

- **Stack** (`docs/decisions/0001-stack.md`): Expo SDK 58 / React Native 0.88 / Hermes, TypeScript, `@althar/contracts` read **from source** from the `vendor/althar` submodule via Metro, sharing one Effect. Two native modules: `modules/home-transport` (pinned HTTPS + binary WSS, URLSession/OkHttp, relay dial) and `modules/device-key` (Ed25519 in Keychain / Android Keystore). Contracts of both in `src/client/native.ts` and faked in tests. Encrypted SQLite (SQLCipher via expo-sqlite, key in SecureStore) in `src/data/disk.ts`.
- **"Not chosen"** (`0001-stack.md:38-40`): "Fully native Swift and Kotlin, Flutter and Kotlin Multiplatform would each need a second copy of the contract kept in step by hand." The sync plan agrees: "A native engine per mobile platform — **Leave.** One TypeScript store runs on the renderer and on Hermes." (`sync.md:208`).
- **API version**: "This beta uses API v1" (`README.md:28`); `src/data/link.ts:264` calls `WatchFrom({ position: connected.info.position })` (the pre-shape single position). It still uses pre-rename names (`homeTooOldFor`). So the phone has **not** moved to API v2, per-log positions, objects or the client store.
- **How it syncs today** (`src/data/link.ts`, `queries.ts`, `persist.ts`, `pages.ts`): one live link to the open workspace; states `idle | connecting | live | reconnecting | offline | stopped` (offline after 20 s, steady after 10 s, backoff ≤30 s with jitter); on each `Changed` it marks reads stale by its own map (Home on every change; `sync.md:127-130` calls this out), re-reads what's on screen; re-reads everything on reconnect; keeps ≤80 reads per workspace/device scope on disk (≤2 MB each, ≤14 days, shown dated, never treated as current) **with no feed position** — so it can't resume; streaming kept in memory (≤16 threads × 8 items × 96 KB); earlier pages of a thread by hand (`pages.ts`).
- **Its own plan for data integrity** (`DEVELOPMENT.md:263-348`) is the strictest statement of client rules in either repo and applies 1:1 to a native desktop client: distinguish unpaired/connecting/live/reconnecting/offline-with-cache/revoked/incompatible/outcome-unknown; "Successful TCP/TLS connection alone must never mark the app Live"; scope cache, drafts, positions and pending commands by workspace and device; "Commit updated cached records, or durable invalidations identifying what must be fetched again, atomically with the matching feed position" (`:292-301`); `SnapshotRequired` → fresh snapshot, never fall back to a numeric cursor; stop retrying on auth/identity/pin/version failure; journal a command's id+intent before the first send; never silently replay; pending commands bound to their workspace/device, never retried under a re-paired identity; enforce payload limits natively before bridging into JS.
- **Its roadmap** (`README.md`, `DEVELOPMENT.md:648-698`): milestone 5 trusted approvals (ADR-119), 6 push, then **7 accounts, 8 the client store, 9 cloud projects**, in that order; cloud projects via one connection per organization to the sync service.

**What a shared client core would have to cover** (if one were written, in any language):
1. Transport adapters: local stdio/socket, SSH bridge, HTTPS/WSS with SPKI pinning and operator cert, relay dial (SNI-only names), later the cloud gateway; the auth handshakes (launch secret, Ed25519 challenge, owner challenge, approval challenge); heartbeat; frame limits per platform.
2. The wire codec (`encodeWire`), Effect RPC envelope with acks/interrupts, version header, lane header, `has`/`calls` gating, error codes.
3. The contract's types with open-union decoding — today Effect Schemas in TS; for Rust, generated from `api.schema.json`.
4. The client store: objects with `at`/`holds` and gone tombstones, collections with ranges/versions/staleness/truncation, positions per log with continuity checks, the loader (gather, batch ≤32, in-flight dedupe), one watch with followed threads and rewatch, projections, `Kept` persistence with objects+positions atomic, presses (and later field edits) with cause-based let-go.
5. The contract's shared rules the store calls: `collectionsOf`, `comparePlaces`, `collectionsTouched`, `touches`, `refusalOf`/`refusedAs`, `workspaceTooOldFor`, plus the domain rules screens use (`waitingOn`, `taskStatusOf`, `readyWordOf`, …) — rule 4.
6. Live lane: delta reassembly (`wholeAgain`, `data/client.ts`), presence say/expire.
7. Command journal (phone's `inputJournal.ts`) and the connection state machine.
8. Persistence per scope (workspace+device today; organization+device in the cloud) with deletion on revocation/`ScopeLeft`.

Today items 2–6 exist **once, in TypeScript** (`@althar/contracts`, `@althar/client-store`), deliberately so the desktop renderer and Hermes share them; the phone has not adopted 4 yet. A Rust core shared by a GPUI desktop and the phone would mean the phone moving to Rust via UniFFI/JSI — a reversal of mobile ADR 0001 and of `shape.md:279-282` (see §6, Q1–Q2).

---

## 6. Implications for the native desktop client

### 6.1 Recommendation for its data layer

Design the native client as **the sync plan's client, not today's window**: a persistent local replica of server-made objects, kept current by `WatchFrom` + `GetCollections`, with optimistic commands held until their cause arrives, everything scoped by connection (workspace+device now, organization+device in the cloud). Concretely:

1. **A Rust "client core" in its own crates, UI-free** (so it can be tested headless and, if the owner chooses, shared later):
   - `wire`: framing, `encodeWire`/`decodeWire`, Effect RPC envelope (Request/Ack/Interrupt/Ping/Eof ↔ Chunk/Exit/Defect/Pong), request ids, version + lane headers, per-transport auth (local launch secret or inherited pipe, SSH bridge, HTTPS challenge with SPKI pin, relay dial). Start from `/home/user/gpui-spike/kit/src/althar.rs`.
   - `contract`: Rust types **generated from `packages/contracts/api.schema.json`** (serde), with the open-union fallback branch turned into an `Unknown`/`#[serde(other)]` variant, `KnownArray` as "skip unknown elements", `KnownOrNull` as "null if unknown", optional fields accepting absent/`null`/`{"type":"undefined"}`; regenerated in CI and diffed, so the wire check guards Rust too. Hand-port the handful of pure contract functions the store needs (`collectionsOf`, `comparePlaces`, `collectionName`, `collectionsTouched`, `touches`, `refusalOf`/`refusedAs`, `workspaceHas`/`workspaceTooOldFor`) and **hold them to the TS by shared test vectors** (JSON fixtures generated from the TS functions).
   - `store`: a faithful port of `@althar/client-store`'s `store/` (objects, gone tombstones, collections/ranges/versions, truncation, positions per log with the sequence-continuity check, presses with the `sent/answered/lost/named/checking` life and `WAITS`). Its `store/` folder is ~1,500 lines of logic with an oracle test suite; port the cases of `tests/store/store.test.ts`, `tests/sync/oracle.test.ts`, `tests/sync/driver.test.ts` as fixtures, and run the runtime's `tests/api/clientStore.test.ts` scenario against the Rust store too (e.g. a small Node harness that drives a real runtime and records event streams).
   - `sync`: the driver (hold/release, `LET_GO`, `KEPT_UNHELD`, followed threads ≤200, one watch + rewatch on change, `GATHER` 20 ms batching ≤32, `AGAIN` backoff, projections check on every (re)watch, `SnapshotRequired` handling) plus a **separate** `WatchLive` task with delta reassembly and presence (re-say every 20 s).
   - `persist`: SQLite per scope (`<workspaceId>/<deviceId>`): `objects(kind, id, holds, at, blob)`, `collections(name, from, version, log, as_of, stale_from)`, `positions(log, sequence, checkpoint)`, `meta(format_version, cursor, projections)`, and later `pending_edits` / `command_journal`. **Write objects and positions in one transaction** (the phone plan's rule); version the format and drop on change.
   - `queries`: a small typed cache for what isn't synced (settings, connections, rules, notes, automations, canvases, thread heads, diffs, outputs), invalidated by the contract's `touches()` exactly as `feed.ts` does (on-screen re-read after 60 ms; off-screen mark; in-flight re-read once; `SnapshotRequired` per log → `restartReads`; background lane header for off-screen).
2. **Memory**: keep in RAM only collections held by visible screens plus a bounded LRU; everything else lives in SQLite and is paged in on `hold`. That is the main memory lever on the data side (a whole project is ~3 MB JSON / ~5 MB JS heap today; a Rust representation should be smaller, but threads' items dominate, so evict per collection). Don't keep `GetThread`-sized snapshots per screen as the TanStack Query cache does.
3. **Persist even for this computer's workspace.** The plan says memory for the local workspace and IndexedDB for remote (`sync.md:594-597`) — a web-era split. Natively, SQLite costs little, gives instant cold start (shape budget "a read on any client: no network"), and lets RAM stay small. Encryption-at-rest is an open question (the phone uses SQLCipher).
4. **Several workspaces**: one sync engine per connection scope, owned by a `Workspaces` registry; the UI shows one at a time (as the desktop's "Workspaces in one window", `desktop-app.md:976-1027`) while parked ones keep a light watch for "what waits elsewhere" counts (today main hears them via separate connections, `main/workspaces/attention.ts`), or are disconnected and resume from their kept positions when shown. Each scope's data is separate and deleted on revoke/forget.
5. **Several people (design for it now, even though the server lacks it)**: carry `actorId` in the client's model of changes and objects (sync 3.2); a presence model (live lane, per connection id, expiring); handle `ScopeJoined`/`ScopeLeft` by reading/deleting a project's scope (sync 3.1) — keep data partitioned **by project** in the store and on disk so a scope can be dropped atomically; keep a **pending-edits layer per field** (not per row: `sync.md:633-640` is why TanStack DB was rejected), persisted, re-applied over arriving objects, released by cause — the same shape as presses; plan for Yjs documents via `yrs` (Rust Yjs) for descriptions/notes when 4.4 lands; and never queue intents offline.
6. **Cloud**: the same protocol, so the same core; a connection per organization to the sync service; an account session held **by the client** for the cloud (today the session is held by the local runtime behind `here: true` calls — a native client that talks to the sync service directly needs its own, on its device key).
7. **Commands**: one `press` API for the UI, two backings: (a) store edits + `commandId` (cause-based let-go), (b) query-cache edits with "hold until a read confirms" (rule 2). Generate command ids client-side; retry once on the local runtime with the same id; never replay to a remote workspace; journal ids for anything the person typed (as the phone does).

### 6.2 What to carry over vs redesign

| Today (renderer) | Verdict | Why |
|---|---|---|
| `@althar/client-store` `store/` (objects, collections, presses, snapshot) | **Carry over its semantics exactly** (port, held to its tests) | It *is* the sync plan's Phase 2, already oracle-tested against the runtime; it encodes many subtle orderings (`at` vs `holds`, tombstones, truncate-then-replace, let-go in the same update) |
| `client-store` `sync/driver.ts`, `sync/loader.ts` | Carry over (port) | Same; constants (`GATHER`, `LET_GO`, `KEPT_UNHELD`, `AGAIN`, `KEEP_AFTER`) are tuned |
| `client-store` `screens/selectors.ts` | Carry over the *rules* (Home = filter over open cards by `onHome`; empty only when whole; `HeldPart`), re-express as GPUI models/observers | `useSyncExternalStore` structural-sharing tricks are React-specific |
| `client-store` `kept/` (`keptInMemory`) | **Redesign**: SQLite per scope from day one | Memory and cold start |
| `data/synced.ts` (promise wrapper, `useHeld`, `useView`, `caughtUp`) | Rewrite in GPUI terms; keep `caughtUp`'s rule (a thread head waits for the store to reach its cursor) | Framework glue |
| `data/press.ts` `usePress` and per-feature holds (`useAsideMoves`, `useGoneAtOnce`, `useSetting`) | Redesign into one press facility with the two backings above | The plan retires per-feature holds (`sync.md:538-541`) |
| `data/feed.ts` (touches-based invalidation of non-synced reads) | Carry over the rules, shrink over time | Still needed for settings, connections, heads, diffs |
| `data/client.ts` (contract-derived call methods, retry policy, `refusingCalls`, `wholeAgain`, `refusedHere`, `canCall`, `setsGoals`) | Carry over the policies; generate methods from the schema | Policy is product behaviour |
| `data/checkedWatch.ts` | Carry over | Identity safety |
| Electron main ↔ "workspace connection process" ↔ renderer `MessagePort` bridging; per-workspace storage partitions; homes.json in main | **Redesign**: connections live in the native process (async runtime, e.g. tokio, off the UI thread); keys in the OS keychain directly; saved workspaces file read compatibly (`homes.json` v2 keys `homes`/`homeId`) if both apps coexist | The bridging exists only because a renderer can't hold sockets/keys |
| TanStack Query cache of whole screens | Redesign into a typed query cache | Memory; the plan shrinks it anyway |

Keep off the UI thread: decoding (a 96 MiB frame is allowed), store application, SQLite writes (rule 6, "nothing heavy on a thread that answers the person").

### 6.3 Open questions for the owner

1. **The contract in a second language.** `shape.md:279-282` says the clients and the contract stay TypeScript so "rule 4 stays in one language", and the review rejected porting to Rust (`shape.md:331`). A native Rust client is a second copy of the contract and of every rule the window predicts with (`@althar/domain`, `waitingOn`, `taskStatusOf`, `readyWordOf`, `collectionsOf`, `touches`…). Options: (a) generate types from `api.schema.json` + hand-port pure rules held to TS-generated vectors (recommended); (b) embed a JS engine running `@althar/client-store` and the contract (keeps one copy, costs memory — counter to the goal); (c) move shared rules into Rust (`althar-access` style) built to WASM for TS — reverses the shape plan's decision. Which, and does the shape plan get amended?
2. **One client core for desktop and phone?** Mobile ADR 0001 and `sync.md:208` chose one TypeScript store on Hermes. Should the phone keep that (two store implementations: TS on the phone, Rust on the desktop, both held to the same vectors/conformance), or move to a Rust core via UniFFI (reverses ADR 0001; iOS native builds cost 10× CI minutes, per `althar-mobile/AGENTS.md`)? The phone hasn't adopted the store yet (milestone 8), so this is the cheapest moment to decide.
3. **How the native window gets *window* authority on its own computer.** Today it's Electron's `MessagePort` into the runtime's utility process. The private local socket gives only **socket** authority by design ("nothing on this computer tells the person's own client from an agent", `foundations.md:36`). Options: the native app spawns the runtime (Node + bundle) as its child and speaks over an inherited pipe/fd (ancestry = window, like today); or enrol the native app's keychain key as the owner (`paired_device`, ADR-120 style). The runtime still needs Node (adapters run on a Node the app ships, `foundations.md:15`), and its ~120–160 MB stays (`gpui-spike/RESULTS.md`).
4. **Local persistence and encryption**: SQLite on disk for the local workspace too (recommended)? Encrypted (SQLCipher with a keychain key, as the phone) or OS file protection only? Retention bounds per collection?
5. **Several workspaces at once**: keep every saved workspace connected (for attention counts and notifications, as main does today) or only the shown one plus a lightweight attention watch?
6. **The cloud account session**: today the runtime holds it (`here: true`). When clients talk to the cloud's sync service directly, the client must hold its own session on its device key. Should the native client own sign-in from the start (and the local runtime read it from the client, or keep its own)?
7. **Sequencing with the server roadmap**: field edits (Phase 4), fan-out by access (3.1), scopes and presence UI are unbuilt and will change the wire (`EditTask`, `ScopeJoined`/`ScopeLeft`, `actor` on objects, `GetCollections` additions). Build the native client to API v2 as it is now and grow with it, or wait/co-design? Who owns keeping the Rust client in step (it will be a client of another release, so the open-union/`has` rules apply to it in both directions)?
8. **Which views become objects**: thread heads (what `GetThread` says beside its items), `HomeEvent`, settings — still "left open" (`sync.md:1009-1020`). More objects means less query-cache code in the native client.
9. **Presence UI design**: where presence shows (sync 3.3 lists project/task/thread/typing/canvas) and how agents appear (`sync.md:1019-1020`).
10. **Rename timing (0.13)**: wire still carries `homeId` in some encodings (`ClientChallenge` encodes `workspaceId` as `homeId`, `identities.ts:97`; `homes.json` keys). Land the rename before or after the native client?
11. **Client conformance**: the conformance suite tests *servers*. Should there be a client-side conformance/oracle suite (store behaviour as JSON vectors, run against the TS store and the Rust store), so two store implementations can't drift the way the shape plan fears two servers could (`shape.md:248-250`)?
12. **API v1**: the phone and older desktops still speak v1; the native client should be v2-only and refuse v1 with the "which to update" words — confirm.

---

## Summary (15 lines)

1. The repo already decided the future: `docs/plans/sync.md` (Linear-style objects pushed in one order, client store, field edits LWW, Yjs for long text, intents stay commands) and `docs/plans/shape.md` (one TS runtime writer per workspace, a log per project, one protocol, cloud sync service, Postgres only for the control plane).
2. Built: per-project logs + `FeedPositions` (API v2), objects on the feed (`card`/`item`/`project`/`gone` with `at`), actor+command per change, `Changed.command` to the sender's actor, `GetCollections`, live lane (`WatchLive`, `SayPresence`), conformance suite, `@althar/client-store`.
3. A client: read positions (`GetConnectionInfo`/`GetCollections`), `WatchFrom{positions, objects:{kinds,threads≤200}, live:false}`, `WatchLive{deltas}` apart, handle `SnapshotRequired` per log, catch collections up with `since`, check sequence continuity per log.
4. Presses: `{commandId, edits}` shown over synced objects, let go in the update where a change naming the command brings its objects; refused-by-code → taken back; lost → held then re-read (`WAITS`).
5. Wire for Rust: 4-byte BE frames, `encodeWire` tagged JSON, Effect RPC worker protocol (acks per stream chunk), `x-althar-api-version: 2`; a 180-line Rust spike client already works; `api.schema.json` (352 RPCs) can generate types incl. open unions.
6. Clients today: local window (MessagePort, window role), remote windows via SSH/HTTPS/WSL/relay (socket, or paired_device owner), CLI, phone (socket); everyone is the one person — no members yet.
7. `@althar/access` (Rust + WASM) has roles, grants, signed access lists, `visibleProjects`; the runtime's per-call table exists but isn't applied; fan-out by access gates any member connecting.
8. Not built: members, scopes join/leave, presence UI, who-did-it, field edits, Yjs, cloud sync service (althar-cloud, reportedly Rust), hosted workspaces.
9. Authority: runtime is the only writer; clients hold read replicas of server-made views; conflicts via lifecycle `move`, expected revisions, idempotent `commandId` receipts, `outcome_unknown` instead of replays.
10. Versions: one major; open unions on decode, strict encode, `has`/`calls` gating, error codes with client words, `projections` per kind.
11. Phone: Expo/Hermes with TS contract from a submodule, native transport+keys, still API v1, read cache without positions; its ADR rejected a second contract copy; store/accounts/cloud are its milestones 7–9.
12. Recommendation: a UI-free Rust core (wire, generated contract, faithful port of client-store, driver, SQLite persistence per scope, touches-based query cache), held to TS-generated vectors and the runtime.
13. Persist locally even for the local workspace; keep only held collections in RAM; partition by project for future scope deletion; add a per-field pending-edit layer and presence model now.
14. Carry over client-store semantics, feed/touches rules, client.ts policies; redesign the Electron bridging, TanStack cache, in-memory `Kept`, per-feature holds.
15. Owner must decide: a Rust copy of the contract vs shape.md's "TypeScript clients", whether the phone shares a Rust core, how the native window gets window authority, encryption, multi-workspace connectivity, who holds the cloud session, and sequencing with sync Phases 3–4.
