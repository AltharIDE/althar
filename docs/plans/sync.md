# Sync

> **Temporary.** The plan for one live record that everyone in a project
> sees on every client, as Althar becomes collaborative and real time. Delete
> this file when the last phase ships. Keep the rules that lasted in the
> decisions it amends: [How the window reads](../decisions/desktop-app.md#how-the-window-reads),
> [ADR-103's one project authority, several clients](../decisions/proposed/103-projects-live-locally-or-on-a-host-and-place-work-in-pools.md#one-project-authority-several-clients),
> [The UI is instant](../decisions/foundations.md#the-ui-is-instant), and the
> phone's plan (althar-mobile's `DEVELOPMENT.md`, "Connection state and data
> integrity").

Proposed on 7 December 2026. It comes from a read of main at `d9f024b` and
althar-mobile at `f23f320`, and from what Linear has written about its sync
engine (Sources, at the end). It assumes Althar becomes a lot more
collaborative and real time: many people in one project, each seeing what
the others and the agents do as it happens. Once written, it was checked against the
code and Linear's record to prove it wrong. What that found is folded in, and
listed with the plan's weak points in [Review](#review).

It is now one part of [the shape plan](shape.md), which says where workspaces run
as Althar grows: positions become per project there (1.1), and in Althar
Cloud the cloud's sync service speaks this protocol on its workspaces' behalf.

## In short

1. **Every client keeps a store of the objects it may see.** The workspace keeps
   it current by pushing the objects themselves, in one order, over the one
   socket each client already has. Screens read the store, and never wait on
   the network to show what is known. This is Linear's read path. The store
   is our own, built on TanStack DB's design, and doesn't use MobX.
2. **Lists are collections.** A thread's items, a project's cards, its
   settled tasks: each knows how much of itself the client holds. So a screen
   tells empty from not yet read, loads the rest a page at a time, and catches
   up by what changed. These are Linear's lazy collections, one level deep.
3. **There are two kinds of object.** The first is records people edit
   together: a task's title and description, who is on it, a project's notes
   and rules. The second is views the workspace works out: a task's card, a
   thread's item, a call. Clients edit the first and only read the second.
   What the workspace works out from git, sessions and code hosts stays on the
   workspace, written once.
4. **There are three kinds of write.**
   - A field of a shared record shows at once and holds until confirmed. The
     workspace orders it, and the last writer wins. This is Linear's write path.
   - Text several people type in at once goes through Yjs.
   - Anything that starts work or reaches outside Althar (start, stop, send,
     answer, merge, ship) stays a command, as now. It carries its id and,
     where it decides on what was read, an expected revision. It is never
     queued to run later while offline.
5. **One writer per project stays.** A workspace on a laptop holds a person's
   projects. In Althar Cloud, an organization's workspace holds its projects,
   behind the cloud's sync service ([the shape plan](shape.md)). The
   protocol is the same.
6. **It builds on what is there.** That means the change feed's cursor and
   checkpoint, `WatchFrom` and `SnapshotRequired`, command ids and their
   receipts, ids the window makes, held changes, the cards the workspace already
   keeps, and `@althar/access`.
7. **No GraphQL.** One socket already carries every call at once, and loads
   of several collections go together in one call. The
   contract's checks (the wire check, open unions, a call's rules) are built
   on RPC.

```mermaid
flowchart LR
  subgraph Home["Home: the one writer"]
    Commands["Commands and edits<br/>ids, receipts, revisions"] --> Record[("The record<br/>SQLite today")]
    Record --> Log[("change_log<br/>cursor and checkpoint")]
    Outside["git, sessions, code hosts"] --> Makers
    Log --> Makers["What makes objects<br/>cards, items, projects, records"]
    Makers --> Made["Each object made once<br/>by kind, id and revision"]
    Made --> Fanout["Fan-out by scope<br/>@althar/access"]
    Text["Shared text<br/>Yjs documents"] --> Record
    Presence["Presence and streaming<br/>never in the log"] --> Fanout
  end
  Fanout <-->|"WatchFrom: one socket, one order"| Store
  subgraph Client["Every client: desktop, phone, command line, later the web"]
    Store["@althar/client-store<br/>objects by kind and id,<br/>collections by parent"] --> Screens["Screens read the store"]
    Pending["Pending edits<br/>held over the store"] --> Screens
    Store <--> Disk[("Kept on disk<br/>with its position")]
    Screens -->|"a press"| Pending
    Pending -->|"commands and edits"| Commands
  end
```

## Why now

### The premise moved

The window's reads were decided for one person on one machine: "A full
replica of the store in the window, as Linear keeps, isn't worth a second
copy of the domain while the runtime is on the same machine"
([desktop-app.md](../decisions/desktop-app.md#how-the-window-reads)). That
was right then. It no longer holds:

| | One person, one machine | Many people, many machines, live |
|---|---|---|
| Where a read goes | A utility process on the same disk | Across the relay, a VPS or cellular, hundreds of milliseconds away |
| Who changes things | The person and their agents | Every member and every member's agents |
| Clients per workspace | A window or two | Every member's windows, phones and command lines |
| What a change costs the workspace | One re-read per window | One re-read per client per change, so it grows with people times activity |
| Conflicts | None | Two people edit one task, press Start together, or type in one description |
| What a client must know | What this person did | What anyone did, who did it, and who is here now |

### What it costs today

Today the feed says which record changed (`Changed`, with `aggregateType`,
`aggregateId` and a cursor), and every client reads again the screens that
change touches.

```mermaid
sequenceDiagram
  participant A as Agent
  participant H as Home
  participant R as Relay
  participant P as Phone
  A->>H: writes a thread item
  H->>H: change_log grows, the card is worked out again
  H-->>R: Changed thread_item, Changed card (ids only)
  R-->>P: passed through
  P->>P: marks Home, the board, the coordinator and the thread stale, gathered for 120 ms
  P->>R: reads again whichever of them is on screen (GetBoard, GetThread)
  R->>H: passed through
  H->>H: works those screens out again on its readers, git included
  H-->>P: whole snapshots, through the relay
  Note over P,H: Every change costs each client another round trip and whole screens. Every client costs the workspace its projections again.
```

- **The phone marks Home stale on every change in the workspace,** and every read
  keyed to that project and that thread (`althar-mobile/src/data/queries.ts`,
  `link.onChange`). Whatever of them is on screen is read again whole, as
  often as every 120 ms while agents work.
- **The phone starts over on every reconnect.** It re-reads everything on
  screen (`link.onLive`). It keeps up to 80 reads on disk, of up to 2 MB and
  14 days each (`src/data/persist.ts`), and shows them dated. It keeps no
  feed position with them, so it can't resume, though its plan asks that
  the cache and the cursor be committed together.
- **Two maps from changes to screens are kept by hand.** The desktop's is
  `apps/desktop/src/renderer/data/feed.ts` (`BOARD`, `HOME`, `PROJECTS`,
  `CARDS`, `AUTOMATIONS` and the rest); the phone's is a cruder copy. A new
  screen edits both, and each must stay true to what the runtime's
  projections read.
- **Every client re-runs the workspace's projections.** These are
  `packages/runtime/src/read/queries/`: `standing.ts` and `thread.ts` are
  over 1,100 lines each, git included. The responsiveness run's
  `window.board` showed what one window's re-reads cost under agents' work.
  Every member's device multiplies it.
- **The desktop window starts cold.** Its cache lives in memory for the
  window's life (TanStack Query). As a client of a remote workspace, it opens by
  reading across the network.

### What is there already

Most of what a Linear-style engine needs on the server is built:

| Linear | Althar today |
|---|---|
| An ordered sync log, `lastSyncId` | `change_log.cursor`, added in the transaction that makes the change (`Ledger.record`, `Ledger.notify`) |
| Catch up from a cursor, a full bootstrap when too far behind | `WatchFrom` from a place in each log, or `SnapshotRequired` for one log (`elsewhere`, `mismatch`, `too_old`) in `packages/runtime/src/api/workspace.ts` |
| Nothing like it | A checkpoint on each entry, so a restored or moved workspace is caught rather than skipped (`FeedPosition`) |
| Ids made on the client | The window makes a project's id (`proj_` and a UUIDv7) |
| No id to de-duplicate a resent transaction | Every command carries an id, and a retry is answered from the first one's receipt |
| A local change held until the server's update has it | `usePress`, and rule 2 of [The UI is instant](../decisions/foundations.md#the-ui-is-instant) |
| Model logic shared by client and server | `@althar/domain` and `@althar/contracts` (rule 4) |
| An object worked out on the server and pushed | Partly: the card watcher keeps each task's card (`board_card_views`) and says `card` only where it came out different (`read/queries/cardWatcher.ts`) |
| Only the latest of a fast-changing value | `Streaming` with `offset` deltas, and `newestOf` for what is sent whole |
| Sync groups | `@althar/access`: roles, project access levels, `visibleProjects(index, actor, now)`, a signed access list the workspace enforces |
| Lazy collections that know whether they are whole | Made by hand for each screen: a thread's earlier pages, merged and dropped when its conversation's version moves (the desktop's `useConversation`, the phone's `src/data/pages.ts`); a board's newest settled, `GetOlderSettled` and `settledTotal` |

What is missing: the feed names what changed but never carries it, and
clients keep reads by screen rather than objects by kind and id, in
collections that know what they hold.

## What Linear does, and what we take

Linear's client keeps every model the person may see in an object pool,
persisted in IndexedDB and loaded at bootstrap or lazily. Edits are
transactions on a model's fields. They apply at once, are kept on disk until
sent, and are sent as batched mutations. The server orders every change in a
per-workspace log, and sends each action with the whole entity and the
fields that changed. Clients apply actions in order, and re-apply their own
unconfirmed edits on top, so the server's order decides, last writer wins.

A model's to-many relation is a collection (`OneToMany`, which makes a
`LazyReferenceCollection`). One loaded at bootstrap is there at once. A lazy
one fills as it is first read: from memory, then IndexedDB, then partial
indexes that say whether the disk holds all of it, then the server, through
a batch loader that gathers requests over tens of milliseconds. Members carry
their parent's key, so one that arrives joins its collection.

Descriptions and documents are Yjs documents (since December 2023). Sync
groups decide who receives what. Since 2026, "sync subscriptions narrow that
further to the models and views the client currently needs". Its largest
workspaces make close to a million actions a day.

| | What we do with it |
|---|---|
| A store of objects on every client, read synchronously | **Take.** `@althar/client-store`, on the desktop and the phone alike |
| The server pushes data, in one order | **Take.** Objects on the feed, ordered by `change_log`'s cursor |
| Edits shown at once, kept on disk, re-applied over what arrives | **Take**, for fields of shared records |
| Last writer wins per field; Yjs for long text | **Take** |
| Sync groups and subscriptions | **Take**, as scopes (a project the person may see) and followed collections |
| Full, partial and lazy loading | **Take**, as eager and lazy collections per scope |
| Collections that know whether they are whole, filled from memory, disk, then the server, in batches | **Take**, one level deep: a parent and its members. Not Linear's nested partial indexes, and no query language on the client |
| Clients work out every view from raw models | **Change.** The workspace keeps working out the views: cards, items, calls. Their inputs include git, sessions and code hosts, which no client holds. |
| The log stores each action's entity | **Change.** The log stays identities. Objects are made as they are sent, once per revision, and only the newest of each goes. |
| A schema hash forces a reload | **Change.** We can't make every client reload, since workspaces, desktops and phones ship apart. We use open unions, the wire check, and a projection number per kind instead. |
| Edits replayed offline | **Leave** for intents (start, stop, send, answer, merge). Keep for fields. |
| GraphQL mutations | **Leave.** One socket already carries every call at once. |
| A native engine per mobile platform | **Leave.** One TypeScript store runs on the renderer and on Hermes. |

Linear's incidents say what to build in from the start:

- **Every write must go through the log.** In January 2024 a migration
  deleted data outside the application. It sent no sync actions, and caches
  hid the loss for about 30 minutes.
- **The access filter decides what is copied onto devices.** In March 2026 a
  bug in a sync-group resolver put private teams' data into about 7,000 full
  bootstraps. The fix was to make every client drop its cache.
- **Making every client reload at once overloads the server.**

## The design

### The workspace: one order, each object made once

The log stays as it is: a cursor, a checkpoint, and the record's kind, id,
revision and project. Each change also gains its **actor** (a person,
a service account, an agent by role, or Althar) and the **command** that
caused it. They go in a table beside it, as `change_log_of` does, never in
columns of `change_log`. That table is never trimmed, and adding a column to
it reads every row (0112's lesson in [the refactor](refactor.md), 2.4).

An **object** is what a screen is made of, of a kind the contract names:

| Kind | What it is | Made by |
|---|---|---|
| `card` | A task as Home and its board show it (`BoardTask` with its project), with the calls it waits on, and where it shows: on Home or not, open or among the recently settled on its board. Or a project's own calls | The card watcher, which already has the card and its calls in hand when it decides to say `card`. Where it shows is the runtime's rule (`onHome`), so the workspace says it rather than each client working it out |
| `item` | A thread's item (`ThreadItem`) | What `GetThreadItems` reads (`read/queries/items.ts`) |
| `project` | A project as listed (`ProjectSummary`), with the counts its board shows (`settledTotal`) | The projects' read |
| `task` | The fields of a task people edit: title, description, who is on it | The record (Phase 4) |
| `note` | A project note | The record (Phase 4) |
| `member` | A member of the project, with their access | The access list (Phase 3) |

- **Made as sent, once.** An object is made from the record as it stands,
  on the store's readers, once for each kind, id and revision. It is encoded
  once and shared by every watch that may see it. Several changes to one
  object in a batch go as its newest.
- **Ordered by revision.** Each object carries its revision and the cursor
  it was made at. A client keeps the newer.
- **Gone is an object too.** A task settled off the board, a hidden item or
  a removed project goes as `gone`.
- **What changes with nothing recorded is caught, as now.** A commit made by
  hand or a code host's checks: the watcher works the card out again within
  `KEPT_FOR` (10 s) and says `card` where it differs.
- **Nothing changes an object except through the ledger** (`Ledger.record`,
  `Ledger.notify`) **or a watcher that says so.** A migration that changes
  what an object would say raises that kind's projection number
  ([Versions](#versions)).

On the wire, all of this is additive within API version 2, which the
shape's 1.1 began ([shape](shape.md)). A client older than version 2 is
refused, with words that say which to update (`ApiVersionMismatch`), as a
watch from one cursor can't go on in many logs.

- `WatchFrom` takes `objects`: the kinds it wants and the collections it
  follows (threads' items, to start with). So does `Watch`.
- `WatchFrom` takes `deltas`, as `Watch` does (1.1 added it), so an agent's
  message as it grows isn't sent whole each time.
- `Changed` gains an optional `object`, an open union by kind, or
  `gone: true`.
- `ConnectionInfo` gains `projections`, a number per kind.

A client of version 2 that doesn't ask for objects gets none and re-reads as
now. To follow other threads, a client opens a new watch from the places it
holds, one in each log, and closes the old one. The checkpoints mean nothing
is missed between them. Only the streaming text, which isn't in the log,
starts whole again.

```mermaid
sequenceDiagram
  participant A as Agent
  participant H as Home
  participant D as Ana's window
  participant P as Ana's phone
  participant B as Ben's window
  A->>H: writes a thread item
  H->>H: change_log grows, and the card is worked out again, once
  par each watch that may see it
    H-->>D: card and item, with the cursor
    H-->>P: card (and the item, if it follows that thread)
    H-->>B: card and item
  end
  D->>D: the store applies them, and screens redraw what changed
  P->>P: the store applies them, saved with the cursor
  B->>B: the store applies them
  Note over D,B: No client reads again. The workspace works the card out once, however many are watching.
```

### Scopes: who gets what

A **scope** is what a watch is given. There are three:

- **A project** the actor may see (`visibleProjects(index, actor, now)`).
- **The workspace's own:** the projects as listed, plan usage, and this device.
- **The person's own:** their drafts and asides, and their pins (`pins`,
  one person's mark on a task, never the task's). Their chats with no
  project are their device's too: a place of the computer's own
  (`projects.kind` `computer`, with its `device_id`), on no workspace's
  log and in no other device's scope ([tasks](../decisions/tasks.md#chats-with-no-project)).

The fan-out checks access with the same functions the reads do. A test
holds every object a watch is sent to the read that would return it to that
actor (`policy/permissions/callAccess.ts`).

- **Join.** A grant added: the workspace says `ScopeJoined`. The client reads that
  project's eager collections (`GetCollections`) and carries on from its
  position.
- **Leave.** A grant removed, a grant expired, or the project removed: the
  workspace says `ScopeLeft`, and the client deletes that project's objects, in
  memory and on disk. Grants have a time, and nothing is written when one
  runs out. So the workspace checks each at its expiry, on a loop started by name
  (`every`).
- **A device offline when it leaves** deletes on its next connect. Until
  then, only bounded retention protects what it holds. The phone's plan
  already says revocation can't reach an offline cache.

```mermaid
flowchart TB
  Device["A member's device"] --> Access["@althar/access<br/>visibleProjects(actor, now)"]
  Access --> A["Project A"]
  Access --> B["Project B"]
  Own["The workspace's own<br/>projects as listed, plan usage, this device"] --> Eager
  A --> Eager["Eager collections, read at once<br/>open cards, calls, members,<br/>the newest settled"]
  A --> Lazy["Lazy collections, read as opened<br/>a thread's items, older settled"]
  Lazy -->|"while it is open"| Follow["Followed<br/>its members pushed"]
  A --> Asked["Read when asked, as now<br/>diffs, outputs, canvases"]
```

On a phone each collection has a bound, set in Phase 2 from Phase 0's
measures: the newest settled cards of each project, the newest pages of the
threads last opened, a total size and an age.

### Collections: lists that know what they hold

A **collection** is a parent and its members of one kind, in an order. Every
list a screen shows is one, or a filter over one:

| Collection | Members, in order | Eager or lazy | What puts a member in it |
|---|---|---|---|
| A project's open cards | Its tasks not settled, in the order the workspace gives | Eager | Where the card shows, which the workspace says |
| A project's settled cards | Its settled tasks, newest first | The newest page eager, older pages lazy | Where the card shows |
| A project's calls | Calls that wait on the person | Eager | The call's project |
| A thread's items | Its items, by sequence | Lazy, newest page first | The item's thread |
| A project's members | Its members (Phase 3) | Eager | The access list |
| A project's notes | Its notes (Phase 4) | Lazy | The note's project |

Home is a filter over every project's open cards and calls: a card shows
there where the workspace says it does. The coordinator's cards are cards by id.

- **Each collection knows its range:** which part of it the client holds, and
  as of which position. That is either all of it, or from one member to the
  newest. The feed sends every change in a scope, so a range that reaches the
  newest stays whole as members arrive. Each older page read extends it.
  Every order is total (a sequence, or a time and then an id), so a range
  ends at one member, never inside a tie. TanStack DB's prefixes take in
  every tie at their boundary for the same reason.
- **A list is empty only when its collection is whole.** Otherwise the screen
  shows what is held and the place's outline for the rest. The window must
  already never draw what it hasn't read as empty
  ([How the window reads](../decisions/desktop-app.md#how-the-window-reads)),
  and the range is how a store knows.
- **One rule says where an object belongs** (`collectionsOf`, in the
  contract): an item's thread and sequence, a card's project and where it
  shows. A card that settles leaves the open cards and joins the settled ones
  at their head, with no read.
- **A collection the record can rewrite has a version.** A task's thread
  moves its version when an undo rewrites it (`conversationVersion`). A
  coordinator's moves when its view is cleared, opened on what came earlier,
  restored or forgotten (`ConversationView.version`). Then the collection's range is dropped and
  read again, as both clients do by hand now.
- **It fills from the nearest place first:** memory, then disk, then the
  workspace. Loads asked for within about 20 ms go in one `GetCollections` call,
  naming several collections and the range each needs, and the workspace answers
  on its readers. This is the batching Linear's loader does, without GraphQL.
- **What is open is followed.** A collection a screen holds is followed by
  the watch, so its members are pushed. One closed is let go after a short
  wait, so going back and forth doesn't follow it again each time.
- **A kept collection catches up by what changed.** The feed still names
  changes to a thread no watch follows, with the thread, so the store marks
  that collection out of date from that cursor. Opened again, it asks
  `GetCollections` with `since`, and the workspace sends only the members changed
  after it. That reads changes by thread (`change_log_of`'s `thread_id`),
  which needs an index on the thread and the cursor, in a migration. Past a
  bound, it reads the newest page again.
- **Screens wait as they do now.** A route's loader awaits the range it shows
  (`ensure`). That answers at once from memory or disk, and goes to the home
  only for what isn't held.
- **The phone lets whole collections go,** least recently opened first, with
  their ranges.

```mermaid
flowchart LR
  Open["A screen opens a thread"] --> Ensure{"Is the range it shows held?"}
  Ensure -->|"in memory"| Show["Shown at once"]
  Ensure -->|"on disk"| Disk[("Read from disk")]
  Disk --> Show
  Ensure -->|"partly, or out of date"| Gather["Gathered for 20 ms<br/>with other loads"]
  Gather --> Get["GetCollections<br/>a range, or since a position"]
  Get --> Home["The workspace, on its readers"]
  Home --> Write["Members and range written<br/>with the position"]
  Write --> Show
  Show --> Follow["Followed while open:<br/>new members pushed"]
```

```mermaid
stateDiagram-v2
  state "Not read" as Unread
  state "Newest pages held" as Newest
  state "Whole" as Whole
  state "Out of date" as Stale
  [*] --> Unread
  Unread --> Newest: newest page read
  Newest --> Newest: a member arrives, or an older page is read
  Newest --> Whole: an older page reaches the start
  Whole --> Whole: a member arrives
  Newest --> Stale: changed while not followed
  Whole --> Stale: changed while not followed
  Stale --> Newest: caught up since its position
  Stale --> Unread: too far behind, or SnapshotRequired
  Newest --> Unread: its version moved, or let go
  Whole --> Unread: its version moved, or let go
```

### Bootstrap, resume, and starting over

- **A scope is read as its eager collections,** in one `GetCollections`
  call, each a page at a time. It takes the position before its first read,
  as every read does today.
- **Objects and their position are written together,** in one transaction.
  A crash between the two leaves the store at the older position, never
  ahead of what it holds.
- **On launch and reconnect a client resumes** from the places it kept,
  one in each log (`WatchFrom`). After `SnapshotRequired` it reads the scope again. For a kind
  whose projection number changed, it drops what it kept of that kind and
  reads it again.
- **Reading again is spread out.** After a workspace is restored or moved, or
  raises a projection number, every client reads again at once. They wait a random moment
  first, and the workspace answers scopes on the background lane, a few at a time.
  Linear's forced reload overloaded its API.

```mermaid
stateDiagram-v2
  [*] --> Cold
  Cold --> Reading: nothing kept, or that kind's projection number changed
  Cold --> Resuming: kept, with its position
  Reading --> Live: the scope read, position taken before it
  Resuming --> Live: WatchFrom catches up
  Resuming --> Reading: SnapshotRequired (elsewhere, mismatch, too_old)
  Live --> Reconnecting: the socket dropped
  Reconnecting --> Resuming: the workspace answers
  Live --> Reading: ScopeJoined
  Live --> Live: ScopeLeft, its objects deleted
  Live --> Refused: access refused
  Refused --> [*]: everything kept for this workspace deleted
```

### Writes

```mermaid
flowchart TD
  Press["A person changes something"] --> Which{"What is it?"}
  Which -->|"a field of a shared record:<br/>a title, who is on it, a note"| Field["Field edit<br/>shown at once, kept until confirmed,<br/>sent in order, last writer wins"]
  Which -->|"text several people type in:<br/>a description, the project's notes"| Text["Shared text<br/>a Yjs update merged on the home,<br/>plain text kept for agents and search"]
  Which -->|"what starts work or reaches outside:<br/>start, stop, send, answer, merge, ship"| Intent["A command<br/>its id and expected revision,<br/>never queued while offline"]
  Field --> Home["The workspace orders it, records it,<br/>and pushes the object to everyone"]
  Text --> Home
  Intent --> Home
```

#### Field edits

- **Each kind says which of its fields may be edited.** It names the
  permission needed and one function that applies the edit, in the contract.
  Both the workspace and the client store run that function (rule 4).
- **Edits are calls in their area's module**, as every call is
  (`EditTask`, `EditProjectNote`, …): the fields changed and the revision the
  editor saw. `RenameTask` folds into `EditTask`, and `EditProjectNote` takes
  the revision its editor saw.
- **A pending edit is applied over the store at once.** It is kept on disk
  with its id and sent in order. After a drop it is sent again with the same
  id, and the receipt answers it. The phone's `src/data/inputJournal.ts`
  already keeps a draft and the exact command it may have sent, id and all,
  across a killed app.
- **The workspace applies edits in the order they arrive. The last writer wins,
  field by field.** Where the field changed after the revision the editor
  saw, the workspace still applies the edit, and tells the editor who changed it
  meanwhile.
- **A client re-applies its pending edits over each object that arrives.**
  It lets an edit go once an object names that edit as its cause.
- **An edit the workspace refuses is taken back, with a line** (rule 3). Refused
  edits are a lack of access or a record that is gone.
- **Undo** is another edit: each edit keeps the value it replaced.

```mermaid
sequenceDiagram
  participant Ana as Ana's window
  participant H as Home
  participant Ben as Ben's phone
  Ana->>Ana: title "Fix sign-in", shown at once (pending e1)
  Ben->>Ben: title "Fix SSO sign-in", shown at once (pending e2)
  Ana->>H: EditTask e1 (title, saw r4)
  Ben->>H: EditTask e2 (title, saw r4)
  H->>H: e1 makes r5, then e2 makes r6, in the order they came
  H-->>Ana: task r5 (caused by e1), then r6 (caused by e2, by Ben)
  H-->>Ben: task r5 (caused by e1, by Ana), then r6 (caused by e2)
  Ana->>Ana: e1 confirmed, shows "Fix SSO sign-in" and that Ben changed it
  Ben->>Ben: r5 arrives under pending e2, which still shows, and r6 confirms e2
```

#### Shared text

- **A task's description and a project's notes become Yjs documents.** Each
  is kept on the workspace beside its record. On each merge the workspace writes the
  plain text into the record, so agents, search and older clients read text
  as now.
- **An agent's edit to that text is a Yjs update made on the workspace,** so it
  merges with what people type.
- **Updates travel on the socket for the documents open.** Who is typing,
  and where, goes on the presence channel.
- **This comes last** (4.4), and only where people do type in the same
  text. Until then, the whole text is a field, and the last writer wins.

#### Intents

- **What starts work or reaches outside stays a command** (`usePress`, rule
  1). It carries an expected revision where the decision depends on what was
  read (ADR-103).
- **It is never queued to run later while offline** (the phone's plan). A
  press that needs the connection says so while there is none.
- **A held change lets go once an object names its command as the cause.**
  One rule then covers every press, and the holds written per feature
  (`useAsideMoves`, `useGoneAtOnce`) retire as their screens move to the
  store.
- **Two people pressing at once:** a row moves with `move`, from the states
  that allow it, so one press wins. The other is taken back with a line that
  says who moved it first: a code with who in its facts
  ([One error](../../packages/contracts/ARCHITECTURE.md#principles)). Two
  people writing to one lead are ordered by the runtime, which decides
  whether each message goes now or waits (`accepting`).

### Real time: presence and streaming

- **Presence says who is here.** That covers who is in a project, on a task
  or in a thread; who is typing in a composer or a field; and where they are
  on a canvas. It is never written to the log. It goes to the watches of
  that scope, only the newest for each person and place (as `newestOf` does
  for streaming), and expires after silence or a disconnect.
- **Agents' streaming goes as deltas to every watch** (`deltas: true`). Only
  `Watch` takes it now, so 1.3 gives it to `WatchFrom`.
- **On a phone, live is a foreground thing** (its plan): iOS and Android stop
  a socket in the background. Resuming from the kept position is what makes
  coming back show what changed at once.
- **Who did it.** Each object and change carries its actor. A screen says
  who moved what under someone's eyes: a card that moved, or a title that
  changed while they read it.
- **Overlap is said live.** `@althar/access`'s teamwork (`teamwork/overlap.ts`)
  already says when two people's tasks touch the same files. Presence can say
  it as it happens.

### Versions

- **Object kinds are an open union.** A client passes over a kind it
  doesn't know, and re-reads what that change touched, as now. A field an
  object gains is optional. The wire check covers objects, since they are
  stream elements in `packages/contracts/api.schema.json`
  ([Clients of another version](../decisions/foundations.md#clients-of-another-version)).
- **Each kind has a projection number,** in `ConnectionInfo`. A workspace that
  changes how it works out an object, rather than the object's shape, raises
  its kind's number, and clients drop and re-read that kind. This is
  Linear's schema hash and database version, one per kind, for clients we
  can't make reload.
- **The store's own format on disk has a version.** An update that changes
  it drops what was kept and reads it again, never migrating in place.

### The client store

- **`@althar/client-store`** (`packages/client-store`) depends only on the
  contract and Effect, so it runs in the renderer and on Hermes. The phone's
  Metro config would read it from `vendor/althar`, beside the contract.
- **It holds:**
  - objects by kind and id;
  - collections by parent, each with its order, range, version, and whether
    it is followed;
  - the pending edits over them, and each scope's position;
  - subscriptions for screens (`useSyncExternalStore`).
- **Where it keeps objects:**
  - memory, for a desktop on its own computer's workspace;
  - SQLite, on the phone, as `src/data/disk.ts` does now;
  - IndexedDB, for a desktop on a remote workspace.
- **Screens are selectors over it:**
  - Home: a filter over every project's open cards and calls;
  - a board: a project's open and settled cards, and its calls;
  - the coordinator's cards: cards by id;
  - a thread: its items' collection, with the thread's own read (its head
    and session) until that is an object too.
- **What isn't synced stays as it is:** diffs, outputs, settings and
  connections stay with TanStack Query on the desktop and with
  `src/data/queries.ts` on the phone.
- **Screens subscribe by key, not through MobX.** Linear's models are MobX
  observables because a Linear client works out its own graph: it follows
  references between models and edits their fields in place. Here the workspace
  works out the views and sends each one whole, made once per revision. So
  the store keeps read-only objects and replaces one when it changes. A
  screen subscribes to what it reads (an object, a collection, or a selector
  over them) through `useSyncExternalStore`. The window already does this
  in 103 places. A screen renders again when what it reads changes, and for
  nothing else. A value a screen works out from several objects is a
  selector, kept by its inputs. MobX would cost three things:
  - **A second model of each kind.** The contract's objects are read-only
    Effect schemas, and the rules over them are `@althar/domain`'s (rule 4).
    Made observable, they become a model of their own beside the contract's,
    with their own way of changing.
  - **A press the lint can't read.** A press shows at once through
    `usePress`, and `althar/press-at-once` reads it. The lint doesn't see an
    assignment to an observable as a change, so every edit would be flagged
    as a press that waits, or need a line saying why it doesn't.
  - **No React Compiler.** The compiler can't compile `observer` components.
    React's docs tell them to opt out with `"use no memo"`. That would matter
    if the window ever took the compiler.
- **The store is our own, built on TanStack DB's design. The package isn't
  used.** TanStack DB is MIT-licensed and close to this store. Read at
  `1.0.0-rc.1.7`, the package is about 53,000 lines. What this store needs
  is its collection core, about 10,000 lines (`src/collection`). The package
  doesn't fit, for five reasons:
  - **It would hide other people's changes behind a pending edit.** Its
    pending layer keeps the whole row as the editor changed it
    (`mutation.modified`, in `src/collection/state.ts`). So while an edit
    waits, someone else's change to another field of the same record
    doesn't show. Here an edit is kept as the fields it changes, and applied
    again over each object as it arrives (Field edits). Edits wait on disk
    through a drop or a restart, so that wait can be long. The pending layer
    is the heart of its state, so changing this would mean a fork.
  - **More than half of it is a query engine we wouldn't use.** That means a
    builder, a compiler and optimizer, joins, grouping, and incremental
    views (`@tanstack/db-ivm`). A client that works out its own views needs
    them. Here the workspace works the views out, and a screen filters the
    objects it was sent. Bundled with esbuild, minified, with React left
    out, `createCollection` alone is 118 KB (36 KB gzipped). With
    `useLiveQuery` it is 235 KB (73 KB gzipped).
  - **We wouldn't use its persistence either.** On React Native it goes
    through op-sqlite, and it marks the protocol between collections and
    their persistence internal and unstable. The phone's data stays in its
    encrypted database.
  - **It was a release candidate when read.** The store is what every screen
    reads, and its base shouldn't shift under it.
  - **It is neither Effect nor the contract.** Its writes are its own
    transactions. `usePress` would have to wrap them, and
    `althar/press-at-once` would have to learn them.

  **What would change this:** screens that need joins or grouping worked out
  on the client, such as a web client querying a cloud project freely. Then
  its query engine would earn its place, and it would sit behind the store's
  own API.

  We take its design, and copy its code where it fits, keeping its licence
  notice:

  | What we take | In TanStack DB | Here |
  |---|---|---|
  | A sync transaction | `begin`, `write` and `commit`, with `truncate` and `markReady`. A snapshot replaces every row | A batch from the feed is applied whole at its position. `SnapshotRequired` is a truncate |
  | Synced rows under pending ones | `syncedData` under `optimisticUpserts` and `optimisticDeletes`, worked out again from the open transactions | Objects under pending edits, worked out again as each object arrives. Each edit is kept as its fields, not as the row it made |
  | A write's life | `pending`, `persisting`, then `completed` or `failed`. A failure rolls back | `usePress`: shown at once, sent, then confirmed or taken back with a line |
  | Letting go in one step | A confirmed row is held until the sync that carries it, and both show together | A pending edit lets go in the same update as the object that names it as its cause, so the old value never flashes |
  | Ordered prefixes | A load with an order serves every row from its start to a boundary, ties included, and all count as loaded | A collection's range |
  | Subsets held by an owner | `loadSubset` and `unloadSubset`, for the subscription that asked | A collection followed while a screen holds it, and let go after a wait |
  | Checks against an oracle | Property tests that hold transactions, subsets and truncates to a model | The Risks table's random changes, held to a fresh read |

  What we leave out:
  - **The query engine.**
  - **Its stores and its persistence.** The phone keeps its own encrypted
    database: expo-sqlite under SQLCipher, keyed from the keychain
    (`src/data/disk.ts`).
  - **Editing through drafts.** In TanStack DB that is
    `collection.update(key, (draft) => …)`. Here a field edit is a call that
    names its fields and the revision its editor saw (Field edits).

  Copied code gets rewritten in this repo's idiom anyway. TanStack DB's
  files are kebab-case classes that don't use Effect. `althar/file-names`
  and a package's structure table hold `@althar/client-store` to this
  repo's names. So most of what we copy is the design, and the cases its
  tests cover. Its fixes won't reach us through updates, so 2.0 reads its
  tests as well as its code.
- **The command line's attachment** (`apps/cli/src/attachment/attachment.ts`)
  can hold one in memory, where it shows more than a thread.

### In the cloud

- **[The shape plan](shape.md) decides where projects live there:** a workspace
  per project, and the cloud's sync service, which speaks this protocol to
  every client and fans objects out by access with `althar-access`, the
  same rules every workspace runs.
- **No Postgres authority.** An earlier version of this plan ended with a
  cloud workspace on Postgres, as doc 07 had. The desktop can't run Postgres, and
  each project would still have one running workspace, so every workspace keeps
  SQLite.
- **Zero isn't used.** Its 1.0 shipped in June 2026, and its
  server-authoritative mutators are this design's. But it needs Postgres and
  can't serve the workspace on a person's own computer, so it would split one
  protocol in two.
- **Linear's scale work comes with Linear's scale:** cached bootstrap dumps,
  change data capture, and an index for the read path.

### Not doing

- GraphQL for clients' calls.
- CRDTs for anything but long text.
- Queuing intents offline.
- Clients reading raw tables or working out cards.
- A second database on workers.
- Two-way sync between workspaces.

## Phases

Sizes are effort, not dates: S is days, M a week or two, L several weeks.
Every step keeps reading again as the fallback, so a client or a workspace of
another release, or a kind not yet pushed, works as now.

```mermaid
flowchart LR
  P0["Phase 0<br/>Measure, one rule,<br/>the phone resumes"] --> P1["Phase 1<br/>Objects on the feed"]
  P1 --> P2["Phase 2<br/>A store on every client"]
  P1 --> G["3.1 Fan-out by access<br/>before any member connects"]
  G --> P3["Phase 3<br/>Many people:<br/>who did it, presence, load"]
  P2 --> P3
  P3 --> P4["Phase 4<br/>Editing together:<br/>field edits, then shared text"]
  P4 -.-> P5["The shape plan<br/>an organization's workspace<br/>in Althar Cloud"]
```

### Phase 0: measure, one rule, the phone resumes

- **0.1 Measure (S).** For each client: reads per change, bytes a minute,
  and the time from a change to the screen. For the workspace: read time per
  extra watching client. Measure on a phone through the relay with three
  agents at work, and on the responsiveness run's store: 400 tasks, a thread
  of 5,000 items, a coordinator of 2,000, and a million changes. What can be
  counted goes in `.github/measures.json`.
- **0.2 One rule for what a change touches (S).** `touches(change)` goes in
  the contract: the places a change can move (Home, a project's board, the
  projects, a coordinator, a thread, the connections, …). The desktop's
  `feed.ts` and the phone's `queries.ts` both use it. The phone stops
  marking Home stale on changes that don't move it.
- **0.3 The phone resumes (M).**
  - Each kept read keeps the position it was read at.
  - On launch and reconnect the phone watches from the oldest one kept, and
    re-reads only what changed after each.
  - Reads and positions are written together, and `SnapshotRequired`
    re-reads all.
  - The acceptance test is the one the phone's plan names: an app killed
    while it applies changes.

Done when the phone's re-reads per change and per reconnect are measured
down, with no change to the wire.

### Phase 1: objects on the feed

- **1.1 Who and why beside each change (S).** Each change's actor and the
  command that caused it, in a table beside `change_log`, written by the
  ledger from the command's context.
- **1.2 Each object made once (M).** The workspace keeps what it made by kind,
  id and revision. `card` comes from the watcher, `item` from `items.ts`,
  `project` from the projects' read. Each is encoded once per revision.
- **1.3 On the wire (S).** `objects` on `Watch` and `WatchFrom`, `deltas` on
  `WatchFrom`, `Changed`'s `object` and `gone`, the open union, and
  `projections`. Then `bun run snapshot`, and the wire check.
- **1.4 Clients patch what they hold (M).** The desktop's cache and the
  phone's reads take a card into every read that shows it (Home, the board,
  the coordinator's cards), and an item into its thread, rather than reading
  again. Reading again stays the fallback.
- **1.5 Held changes let go by cause (S).** A held change lets go once an
  object names its command.
- **1.6 An object equals its read (S).** In the runtime's tests, for every
  object the feed sends, a read at the same cursor gives the same object.

Done when a card that moves makes no read on a phone, and the workspace's read
time per extra watching client stays flat.

### Phase 2: a store on every client

- **2.0 The store's core, from TanStack DB's design (S).** Read its
  collection core and its oracle tests. Write ours from them for a thread's
  items and a board, on the phone and in the window. Port the cases its tests
  cover that the store shares: sync batches, truncates, pending writes
  settling and failing, ordered prefixes, and subsets let go. Measure renders
  while an agent streams. Neither the package nor MobX is used
  ([The client store](#the-client-store)).
- **2.1 `@althar/client-store` (M):** objects and collections, with memory
  and SQLite, tested against a fake workspace (the phone's `tests/fakeHome.ts`).
  Screens read it only through its own API.
- **2.2 `GetCollections` (M).** Several collections in one call, each by
  range or since a position, with the position it read at. Its `since` needs
  an index on `change_log_of` by thread and cursor, in a migration.
- **2.3 The phone on the store (M).** Home, boards, the coordinator's cards
  and threads' items. It reads every project it holds offline, not only the
  screens it visited. Bounds are set from 0.1.
- **2.4 The desktop on the store (M).** The same screens, in IndexedDB on a
  remote workspace and in memory on its own computer's.
- **2.5 Hand-kept maps retire (S).** `feed.ts`'s sets shrink to what isn't
  synced, and a measure of them falls.
- **2.6 Pages made by hand retire (S).** The phone's `useEarlier`
  (`src/data/pages.ts`) and the merging of pages in the desktop's
  `useConversation` give way to a thread's collection, and the board's settled
  pages to its settled collection.

Done when no screen made of synced kinds waits on the network to show what
was known, and a cold phone shows every visible project's board.

### Phase 3: many people

- **3.1 Fan-out by access (M). No member connects to a workspace before this
  lands.**
  - Every watch carries its actor. Objects, changes, streaming and presence
    go only where `visibleProjects` allows.
  - A test holds each to the read's check.
  - Scopes join and leave as grants are added, removed or run out, and a
    client deletes what it left.
- **3.2 Who did it (S).** The actor on objects and changes. Screens say who
  moved what under you.
- **3.3 Presence (M).** A channel per scope, never in the log: who is here,
  on what, typing where, at a bounded rate.
- **3.4 Pressed together (S).** A press another member got to first is
  refused with a code that says who moved it.
- **3.5 Load (M).**
  - Objects are made on the readers, encoded once, and sent off the writer.
  - A watch that falls behind gets only the newest of what isn't logged,
    and resumes the log from its position.
  - Measured with many simulated clients on the responsiveness run's store.

Done when 20 watching clients cost the workspace about what two do (the number is
set from 0.1), and no test finds an object sent where its read is refused.

### Phase 4: editing together

- **4.1 Editable fields (M).** Each kind says which fields a member may
  edit, and its permission. The function that applies an edit is shared by
  both sides. `EditTask` and `EditProjectNote` are first, and `RenameTask`
  folds into `EditTask`.
- **4.2 Pending edits (M).**
  - Applied over the store and kept on disk.
  - Sent in order, and sent again with their id after a drop.
  - Re-applied as objects arrive.
  - Taken back with a line where refused.
- **4.3 Changed under you (S).** From the revision the editor saw, the editor
  is told who changed the field meanwhile.
- **4.4 Shared text (L).** Yjs for descriptions and notes:
  - each document kept on the workspace, its plain text written into the record;
  - agents' edits made through it;
  - who is typing, and where, on presence.
  Only once 4.1–4.3 have shipped, and people are measured typing in the same
  text.
- **4.5 Undo of edits (S).**

Done when two people editing one task's fields and description converge,
and nothing either typed is lost without a line saying so.

### Then: the cloud

An organization's workspace in Althar Cloud, and the cloud's sync service
speaking the same protocol, with positions per project. That is [the shape
plan](shape.md)'s, not this one's.

## Measures

| Measure | Today | Falls to |
|---|---|---|
| Reads a client makes per change, while agents work | Every read on screen the change touches, whole; the phone marks Home stale on every change | None for synced kinds |
| Reads a phone makes per reconnect | Every read on screen | Those whose objects changed past the kept position |
| Home read time per extra watching client | One more run of each projection per change | Flat: objects are made once |
| Bytes to a phone a minute, three agents at work | Measured in 0.1 | A fraction of it, set in 0.1 |
| Screens a cold phone can show | Those visited, up to 80 reads | Every visible project's Home, board and coordinator cards |
| Invalidation rules kept by hand | `feed.ts`'s sets and the phone's copy | Only what isn't synced |
| Holds written per feature | `useAsideMoves`, `useGoneAtOnce` and others | One rule, by cause |
| Opening a thread kept on disk | Its newest page read again whole | Only the items changed since its position |
| Paging written by hand | A thread's pages in each client, a board's settled pages | None: collections page themselves |

## Risks

| Risk | What holds it |
|---|---|
| An object differs from what its read would say | 1.6: every object pushed equals a read at the same cursor |
| A collection says it is whole when it isn't, and a list shows empty | A test runs changes at random and holds every whole collection to a fresh read; `SnapshotRequired`, a version that moves, or a watch that ends with a gap drops ranges |
| Something changes what an object says without a change | Only the ledger or a watcher that says so; `KEPT_FOR`; projection numbers for a migration |
| An object goes where its read is refused (Linear, March 2026) | 3.1 holds every fan-out to the read's check, and gates members connecting |
| Every client reads again at once (Linear, January 2024) | A random wait, scopes on the background lane, a projection number per kind rather than one for all |
| A phone holds too much | Bounds per collection, the least recently opened let go first, and only followed collections pushed |
| A client and a workspace of other releases | Objects are additive; open union of kinds; reading again is the fallback |
| Two ways to keep a screen current, for ever | Reading again is today's way, kept small; per kind, it goes once every supported client takes objects |
| The workspace's thread under many watchers | Objects made on the readers, encoded once, sent off the writer (3.5) |
| Our store meets bugs TanStack DB has already fixed | 2.0 ports the cases its oracle tests cover, and the random test above holds every whole collection to a fresh read |
| Pending edits replayed after a re-pair, under another identity | Pending edits are bound to their home and device. After a re-pair they are shown for the person to send again, never sent by themselves (the phone's plan) |

## Review

Once written, the plan was checked against the code and against Linear's
record, to prove it wrong. Every file and call it names was looked up, and
every diagram drawn with mermaid itself.

What the check found, and what changed:

1. **The phone's cost was overstated.** The phone marks Home stale on every
   change, but reads again only what is on screen; the rest waits until it
   shows. "What it costs today" and its diagram now say so. The cost that
   stays is real: whole screens again, as often as every 120 ms, through the
   relay.
2. **A client patching Home would need the runtime's rule for what Home
   shows** (`onHome`, in `read/queries/cards.ts`), which no client has. Rule 4
   says one rule decides, on both sides. So the card says where it shows,
   worked out on the home.
3. **`WatchFrom` takes no `deltas`.** Only `Watch` does, so the phone and a
   window on a remote workspace are sent an agent's message whole each time it
   grows. 1.3 adds it, since every member's device would be sent the same.
4. **A window on its own computer's workspace watches with `Watch`, not
   `WatchFrom`.** Objects go on both.
5. **A board's settled count would go stale once cards are patched in rather
   than read.** The `project` object carries the counts a board shows.
6. **Two diagrams didn't parse,** as mermaid's sequence diagrams take `;` to
   end a line. Both are fixed, and every diagram draws.

Raised after the plan was pushed:

- **The plan had lists but no collections.** It named indexes (cards by
  project, items by thread) and pages read as opened, but not how much of a
  list a client holds. A store without that can't tell empty from not read,
  which the window's own rule forbids drawing. And every screen would go on
  making its pages by hand, as both clients do now (`useConversation`, the
  phone's `pages.ts`, the board's settled pages). Collections are now part of
  the design, Linear's lazy collections one level deep, with a range, a
  version and catching up `since` a position (Collections, 2.2, 2.6).
- **Linear keeps its models in MobX. Should the store?** No. MobX fits
  models a client edits in place and follows references between. This
  plan's objects come whole from the workspace, and screens subscribe to them by
  key, as the window already does. MobX would add a second model of each
  kind beside the contract's. It would also hide edits from
  `althar/press-at-once`, and React Compiler can't compile `observer`
  components. MobX did raise a real question: build the store, or take
  TanStack DB. See the next point.
- **TanStack DB: the package, or its design?** Its design, with its code
  copied where it fits; the package isn't used. Two findings decided it.
  First, its pending layer keeps an edited row whole, so while your edit
  waits, a change someone else made to another field stays hidden. Many
  people editing the same records is the premise of this plan, so that
  difference rules the package out unless we fork its state core. Second,
  more than half of it is a query engine that the workspace's views make
  unnecessary: 118 KB minified for collections alone, 235 KB with live
  queries. What we lose is fixes arriving with updates, so 2.0 ports the
  cases its tests cover. It is worth asking again if clients ever need
  joins worked out on their side ([The client store](#the-client-store)).

Choices it weighed, and kept:

7. **The actor and the command go in a table beside `change_log`, not in
   columns of it.** That table is never trimmed, and adding a column to it
   reads every row: 2.2 s a column on two million changes, which is why 0112
   added `change_log_of`.
8. **Fan-out by access (3.1) gates any member connecting, whatever else has
   landed.** Once watches carry data rather than ids, a leak through the
   fan-out puts data on a device, as Linear's March 2026 incident did.
9. **Objects are made as sent, not stored in the log as Linear stores them.**
   At a million changes, with items rewritten every couple of seconds as
   agents stream, storing them copies the record many times over. A client
   catching up gets the newest of each object, which is all a screen needs.
   History stays in the record (thread items, notices), where the person
   reads it.
10. **Grants are checked at their expiry.** An expired grant writes nothing,
    so scopes left only on a change would leave a former member's devices
    holding the project.
11. **A projection number per kind, not one for everything.** One number
    would make each change to a projection a full re-read for every client,
    Linear's herd.
12. **To follow other threads, a client opens a new watch from its position.**
    A call that changes a running watch would be a second stream of state.
    The cursor and checkpoint already guarantee nothing is missed. Streaming
    text starts whole again, as it does after any drop today.
13. **Shared text comes last** (4.4), behind a measure. Earlier, it would add
    a second write path for descriptions before field edits had shown what
    people edit together.
14. **Pending edits are bound to their home and device,** as the phone's
    plan binds pending commands. After a re-pair, the person decides.
15. **Phase 1 isn't wasted once Phase 2 lands.** Objects on the feed are what
    the store is made of. Patching what clients hold (1.4) pays on its own if
    Phase 2 waits, and the store then replaces it.
16. **A desktop on its own computer's workspace gets the store too, in memory.**
    Reads there are fast, and the decision this amends was right about that.
    But the store removes the maps kept by hand and the re-reads under
    agents' work, and with members connected, that window is one of many.

Where the plan is weakest:

- **Whether today's cost is worth Phases 1 and 2 is not yet measured.** If
  0.2 and 0.3 bring the phone's reads and bytes down enough, Phase 1 can wait
  for members, which make it necessary.
- **Last writer wins loses an edit.** Until 4.4, a description is one
  field, so two people saving it at once keep only the later. The other is
  told, by name, but their words are only in their own undo.
- **Screens the workspace makes no objects for gain nothing:** settings,
  connections and a thread's head stay read again. That is most screens by
  count, if few by traffic.
- **It is months of work.** Phases 2, 3 and 4 are each several weeks, and
  Linear spent half a year on its sync before its product. Each phase pays
  for itself, so the plan can stop after any of them.

Left open:

- Whether a thread's own read (its head, its session, its usage) becomes
  objects, or stays read again on its few changes. Decide after 2.3, from
  how often it changes.
- Whether what the loop did, on Home (`HomeEvent`), becomes an object kind.
- Whether any collection needs a second level, such as a task's helpers or a
  card's calls as their own collection. Linear nests up to three; one is
  enough for every screen named here.
- The phone's bounds, set from 0.1.
- How presence says agents. Their cards say who leads already, so presence
  may need nothing for them.

## Where it stands

Proposed on 7 December 2026. The shape plan's 1.1 is built, a log per
project, which this plan's Phase 1 sends its objects on
([shape](shape.md#where-it-stands)). The desktop's part of 0.1 is measured
there too ([the numbers](../research/shape-phase-0.md)).

## Sources

Read on 7 December 2026. The talks' recordings couldn't be fetched; what
they say is taken from Linear's own posts and Tuomas Artman's comments.

- Linear, [Scaling the Linear Sync Engine](https://linear.app/now/scaling-the-linear-sync-engine) (2023).
- Linear, [Rebuilding the delta sync read path](https://linear.app/now/rebuilding-delta-sync-read-path) (2026): the per-workspace log, sync groups and subscriptions, close to a million actions a day.
- Linear, [Incident on 24 January 2024](https://linear.app/now/linear-incident-on-jan-24th-2024): data deleted outside the log, caches that hid it, forced reloads that overloaded the API.
- Linear, [Incident on 24 March 2026](https://linear.app/now/linear-incident-on-mar-24th-2026): a sync-group filter skipped, private data in about 7,000 bootstraps.
- Linear, [Get the app](https://linear.app/docs/get-the-app): offline is a failsafe, and pending changes survive a restart.
- Linear, [Editor improvements](https://linear.app/changelog/2023-12-06-editor-improvements) (December 2023): descriptions and documents edited together.
- wzhudev, [Reverse engineering Linear's sync engine](https://github.com/wzhudev/reverse-linear-sync-engine): the object pool, bootstrap kinds, load strategies, the transaction queue and rebasing. Tuomas Artman called it correct.
- [localfirst.fm #15](https://www.localfirst.fm/15/transcript), with Tuomas Artman: the half year spent on sync before the product, and where the approach fits.
- React, [incompatible-library](https://react.dev/reference/eslint-plugin-react-hooks/lints/incompatible-library): MobX's `observer` and React Compiler.
- TanStack DB, read at `1.0.0-rc.1.7` (MIT), in its source and its [overview](https://tanstack.com/db/latest/docs/overview.md), [SQLite persistence](https://tanstack.com/db/latest/docs/guides/sqlite-persistence) and [a collection's options](https://tanstack.com/db/latest/docs/guides/collection-options-creator): collections, live queries, a sync of one's own, op-sqlite on React Native.
- Rocicorp, [Zero: when to use](https://zero.rocicorp.dev/docs/when-to-use) and [mutators](https://zero.rocicorp.dev/docs/mutators).
