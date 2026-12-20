# Shape

> **Temporary.** The shape Althar grows into as it goes from one person on a
> laptop to teams on every client, on their own computers and servers and in
> Althar Cloud, and the order of althar's work that gets it there. Delete
> this file when the last phase ships. Keep the rules that lasted in the
> decisions it amends ([What this amends](#what-this-amends)).

Decided on 8 December 2026. It builds on [the sync plan](sync.md), which
becomes one part of it. It covers what this repository builds: the runtime,
a log per project, the protocol every client speaks, and the store every
client keeps. How Althar Cloud runs its part is the cloud's own plan.

It calls a home a workspace, as Linear does. Until 0.13's rename, althar's
code and its other documents call a workspace a home.

A first draft had a Rust keeper per project as the only writer, beside a
TypeScript orchestrator that did the work. An independent review tried to
prove that draft wrong, and largely did. What it found changed the shape
([What the review changed](#what-the-review-changed)). The writer stays
where the code already is.

There are practically no users yet, so a step that breaks compatibility is
acceptable. Where a migration path is cheap, this plan takes it. Where it
isn't, it says so.

## In short

1. **A workspace's runtime stays the only writer of its projects, and does
   their work.**
   - A workspace is the projects one Althar holds, with their members and
     their access, as a Linear workspace holds its teams.
   - Its runtime is today's TypeScript runtime: the record and the work in
     one process, with today's transactions.
   - On a person's own computer or server, one runtime holds their
     workspace in one SQLite file. An organization's own server works the
     same way.
   - In Althar Cloud, an organization's projects are its workspace there, on
     the same runtime. Each member reaches only the projects their teams and
     grants give them.
2. **Each project has its own log.** Positions, catching up and snapshots
   are per project, not per workspace. That lets a project be served apart,
   copied, and moved to another workspace or runtime.
3. **A runtime makes what screens show and writes it to its log,** as
   objects by kind, id and revision (the sync plan). A screen is worked out
   from the log, the live lane, who is looking and the time.
4. **One protocol for every client:**
   - subscribe to a project from a position;
   - send commands with ids;
   - a live lane for streaming and presence.

   A runtime speaks it to its workspace's clients. In Althar Cloud, the
   cloud's sync service speaks it on the runtimes' behalf, so a client never
   connects to a runtime there.
5. **Every client keeps the sync plan's store.** Reads never wait on the
   network, and writes show at once.
6. **Postgres is the cloud's control plane's alone:** people,
   organizations, access and billing. It is never a project's authority.
7. **Locally, nothing gets heavier.** One process, one file and no native
   module. The window talks to the runtime on its computer directly.
8. **0.13 is the first step:** the desktop signs in to an Althar account,
   the runtime keeps a log per project, and the desktop reads through the
   client store from the workspace on its computer ([Phases](#phases)).

```mermaid
flowchart TB
  subgraph Own["On a person's or an organization's own computer or server"]
    W1["Desktop, phone, command line<br/>each with one store"] <-->|"directly, or the phone<br/>through the relay"| LH["Workspace: all its projects<br/>one runtime, one SQLite file,<br/>a log per project"]
  end
  subgraph Cloud["In Althar Cloud"]
    C1["Desktop, phone, command line, web later<br/>each with one store"] <-->|"the same protocol"| SS["The cloud's sync service"]
    SS <--> CH["A workspace per organization<br/>on one runtime or several,<br/>a log per project"]
  end
  CP["The cloud's control plane<br/>accounts, organizations, access lists"]
  W1 -.->|"sign in"| CP
  C1 -.->|"sign in"| CP
  CP -.->|"signed access lists"| LH
```

## Why the shape changes

Althar was built for one person on one computer. That premise has moved:

| | Built for | Growing into |
|---|---|---|
| People in a project | One | Teams of 20, organizations of 2,000 |
| Where a project lives | The person's computer | Their computer, their server, or Althar Cloud |
| Clients | A window, then a phone | Desktop, phone, command line, and later the web |
| Load a runtime is tested at | One person with 8 agents (`packages/runtime/tests/real/`) | A project's whole team and its agents |
| What a failure costs | One person's afternoon | A team's work, and promises to customers |

Some things are right and stay:
- **A TypeScript runtime as the project's authority** ([Remote connections and native workers](../decisions/foundations.md#remote-connections-and-native-workers)).
- **SQLite inside the runtime.**
- **The change log**, with its cursor and checkpoint.
- **Commands with ids and receipts.**
- **Workers, the relay and the access rules in Rust.**

The shape adds what a team needs around the runtime, and changes nothing a
single person on a laptop relies on.

## Words

- **Workspace:** the projects one Althar holds, with their members and
  their access: what people see, switch between and share, as in Linear. A
  person's own, on their computer or server; an organization's, on its own
  server or in Althar Cloud.
- **Runtime:** the running Althar process that holds a workspace. It is the
  only writer of its projects, and it does their work: agents, git and code
  hosts. On a computer or a server, one runtime holds one workspace.
- **A project's log:** the project's changes in order, with their positions
  and checkpoints.
- **Object:** what a screen shows, by kind, id and revision (the sync plan).
- **Live lane:** streaming agent output and presence. It is never written
  to a log.
- **Sync service:** Althar Cloud's service that serves every client of a
  project in the cloud on its runtime's behalf, with the same protocol and
  the same access rules.

## The pieces

### Workspaces

**The runtime stays whole: the record and the work in one process.** The
review measured where a boundary between them would fall, and there is no
seam:
- The read layer sits above the work layers in `packages/runtime/layers.js`.
  `read/queries/standing.ts` imports about fifteen modules from them: runs,
  changes, reviews, sessions and others.
- About 1,440 of the runtime's 1,734 SQL statements are in the work layers:
  workflow, coordinator, sessions, workspace, agents, connections and policy.
- The record side (`store` and `read`) is about 11% of the runtime's code.

Splitting record from work would make every write the work does a
compare-and-set against a copy that lags behind. Today one writer gets that
for free.

**On a person's own computer:**
- One runtime holds their workspace: all their projects, in one SQLite
  file, with a log per project.
- The window talks to it directly, as it does now.
- Nothing is added to the desktop app: no second runtime and no native
  module.

**On an organization's own server,** a runtime holds the organization's
workspace. Its members reach it directly or through the relay, signed
in to their Althar accounts, and it checks every call against the
organization's access list, which the cloud's control plane signs.

**In Althar Cloud, a workspace per organization,** as in Linear. An
organization is a tree of teams, and each of its projects belongs to one
team (`@althar/access`). Its workspace in the cloud holds the projects of
the whole tree, as on its own server, and some of its members can't see
some of them: a private project, or another team's that no grant opens to
them. Its runtime checks every call against the organization's access list,
and the sync service sends each person only the projects their access
reaches. A person's own projects in the cloud are a workspace of their own.

It is the same runtime, and does a little more there: it ships each
transaction's changes to the sync service and acts outside Althar only once
the sync service has kept them. That is the cloud's plan; the runtime gains
it behind a setting when the cloud needs it.

**What a runtime does that it doesn't today:**
- It keeps a log per project (1.1).
- It writes objects to the log (1.2).
- It keeps the live lane apart from the log (1.3).

**A runtime's load is its projects' agents.** Agents' tasks run on
workers, and each project keeps its own log, so a busy workspace's projects
can be spread across several runtimes, a project moving by its log. A hot
project could still be too much for one runtime: a monorepo with many
people's agents at once. 0.7 measures a runtime at a team's size.

### A log per project

- **Positions are per log.** `FeedPosition` was one cursor per workspace
  (`packages/contracts/src/workspaces/identities.ts`). Each project has a log,
  and the workspace one of its own for what has no project; a place in a
  log is its sequence and checkpoint. `SnapshotRequired` is per log too.
- **Locally, the logs stay in one file.** `change_log` keeps the store's one
  order, and each change gains its place in its log, in a table beside it
  (migration 0123). One file stays one backup.
- **It is the expensive decision to reverse.** Moving, serving and copying a
  project apart all depend on it, so it comes first (1.1).

**What spans projects needs an owner.** 47 of the 114 tables have no
`project_id`. Some belong to a project through their parent. Accounts,
usage, settings, connections, devices, model preferences and the finder's
index genuinely span projects. 0.4 counts every read and write of them.
- **On a person's own computer,** they stay in the runtime's profile, as
  now.
- **In Althar Cloud:**
  - a person's things (devices, preferences, sign-ins) live with the person:
    on their devices, or in the cloud's control plane;
  - an organization's things (usage, budgets, limits) live in the control
    plane;
  - a project's settings live with its workspace.
- **The coordinator is per project.** The product says every project has
  one ([The coordinator](../decisions/coordinator.md#always-on)). Under
  multiplayer, it is per person within a project. Its chat stays in the
  runtime that holds the project, in a scope only its person reads: the
  sync plan's "person's own" scope.
- **Messages between projects** go through an outbox in one project and an
  inbox in another, keyed so a message given twice arrives once. A runtime
  routes them itself, as FollowUps already work within one.

### What screens show

- **A runtime makes the objects,** as the sync plan says: cards from the
  card watcher, items, projects, tasks, notes and members. Each is written
  only where it differs, as `board_card_views` is now.
- **A screen is worked out from four things:** the log, the live lane, who
  is looking, and the time. The first draft said "from the log alone", and
  the review showed that cards read things the log doesn't hold.
  - **Things outside the record:** git, the disk, and agents' states that
    move with no change (`read/queries/cards.ts`). The card watcher still
    looks again (`KEPT_FOR`) and writes only what differs. That stays.
  - **Time:** an object carries the moments its rules turn on, such as when
    a question has waited long enough. So a client shows it by the clock,
    without needing the rule.
  - **Who is looking:** what differs by device (whether a task is taken on
    this computer, `localTakenFor`) is a field of its own that the client
    reads with its device id. It isn't part of the card everyone shares.
  - **Other projects:** a card that waits its turn names what it waits on by
    id only. Today it puts other tasks' titles from every project on the
    card (`standing.ts`). The client shows the titles it may see.
- **Each source has its own budget.** Objects from the record reach screens
  within 100 ms. Parts worked out from git have a budget of their own, and
  show as being checked until git answers. A git status on a large
  repository can take seconds.

### The protocol

- **What it carries:**
  - subscribe to a project from a position, and get its objects, and what
    has gone, in order;
  - `SnapshotRequired`, as now;
  - commands, with ids and receipts;
  - field edits (the sync plan);
  - the live lane.

  One connection carries every project a client may see in one workspace:
  one on a computer or a server, or an organization's in Althar Cloud. A
  person in two organizations has two connections there, and a person's own
  projects in the cloud count as an organization of one.
- **Who speaks it:** a runtime speaks it to its workspace's clients (its
  window, and a phone directly or through the relay); in Althar Cloud, the
  sync service speaks it. One conformance suite, in this repository, runs
  the same cases against both, so the two can't drift.
- **It is decided first** (Phase 1), because it is what is expensive to
  reverse.

### Clients

- **Every client keeps the sync plan's store:** our own, on TanStack DB's
  design ([The client store](sync.md#the-client-store)).
- **Which way a client connects:**
  - to the workspace on its own computer, directly;
  - to a workspace on a person's or an organization's server, directly or
    through the relay;
  - to a project in Althar Cloud, through the cloud's sync service.
- **Signing in** is the cloud's control plane's: the desktop, the phone and
  the command line show a code, and the person confirms it at
  althar.ai/device. A session lives on the device's own key. A workspace on
  a person's own computer needs no account.

### Durability on a person's computer

`synchronous = NORMAL` stays
(`packages/persistence-sqlite/src/database/database.ts`). A sync on every
commit took up to a second on a disk busy with agents' builds. A crash of
the computer may lose its last moment, as now. A project in the cloud is
kept safe by the cloud, from the changes its runtime ships.

### Where Rust goes, and when it goes further

- **Rust now:** the worker, the relay and `althar-access`, as now.
- **TypeScript:** the runtime, the clients and the contract. Rule 4 stays in
  one language, which the phone also runs. Hermes has no WebAssembly, so
  rules written in Rust could reach the phone only through native modules,
  and iOS native builds cost ten times Linux's CI minutes.
- **A Rust writer comes later, by measurement.** It comes only if a runtime
  at a team's size (0.7) can't hold its projects' agents within budget. Two
  cheaper moves come first: put agents' streams on the live lane, and move
  git off the writer. If they aren't enough:
  - It is written straight in Rust, not in TypeScript first, with today's
    runtime as its oracle: every object equals a read at the same position
    (sync plan, 1.6).
  - It stays thin on rules: a log, objects by kind, id and revision,
    receipts, compare-and-set, field edits from a declarative schema,
    lifecycle edges generated from one source, Yjs, and `althar-access`.

**Amended, 20 December 2026:** the runtime moves to Rust as a whole, with
today's runtime as its oracle throughout ([the runtime in Rust](native/runtime.md)).
The reasons are memory first (the runtime takes 127 MiB as Electron's utility
process and 268 MiB under Node, against a native window's ~150), then one
language with the worker, the relay, the native app and the cloud's sync
service, and a writer that isn't one thread. Latency at a team's size still
rests on objects first and cards worked out off the writer, not on the
language. The rules stay held as one: `althar-access` is Rust already, and the
phone's TypeScript copy is held to the same vectors.

## Scale

**What grows with what:**

| Grows with | Lands on | Scales by |
|---|---|---|
| Agents at work | The runtime that holds the project | Tasks' agents on workers; streams and git off the writer; in the cloud, a busy workspace's projects spread across runtimes; then a Rust writer |
| People watching | On a person's or an organization's server, its runtime; in the cloud, the sync service | Objects instead of reads again; in the cloud, a runtime has one subscriber |
| Projects | Workspaces and their runtimes | Locally, one file; in the cloud, a workspace per organization, on more than one runtime when it is busy |

**What decides the limit isn't the commit rate.** SQLite with the runtime's
settings took about 12,000 small commits a second on a 4-core container
(80 µs each, at `synchronous = NORMAL`), and about 3,600 with a sync on
every commit (270 µs). That is far above what a project's agents write.
The limits are fan-out to many clients, the memory a project's objects
take, and one busy runtime. The phases measure each one.

## Budgets

| What | Budget | Held where |
|---|---|---|
| A read on any client | No network | The store (sync plan) |
| A press | Shows in the same frame | [The UI is instant](../decisions/foundations.md#the-ui-is-instant), `usePress` |
| A command to a runtime | Applied and kept within 10 ms at p99 | 0.7 |
| A change on every watching screen | Within 100 ms of being kept, plus the client's network | The sync plan's 0.1 and Phase 3 |
| A part worked out from git | Its own budget, shown as being checked | 0.3 |

## What the review changed

The first draft was reviewed by an agent asked to prove it wrong, with the
code, this plan and the sync plan. What it found, and what changed here:

| It found | What changed |
|---|---|
| A record/work split follows no seam in the runtime and turns one serializable process into a distributed system | No split. The runtime stays the writer of its record and does its work |
| "A screen is the log alone" moves the problem: cards read session memory, time, the device, git and other projects | A screen is the log, the live lane, the viewer and the time. The runtime makes objects. `KEPT_FOR` stays. Objects carry their deadlines |
| A project is a leaky partition | Owners for what spans projects. The coordinator's chat stays in its project. An outbox and an inbox between projects |
| Porting to Rust is large, and rule 4 would live in two languages for good | Nothing is ported. A Rust writer comes later, by measurement, written straight in Rust and thin on rules |
| An orchestrator per team brings back today's bottleneck, twenty times over | Tasks' agents on workers and a log per project, so a busy workspace's projects spread across runtimes |
| Per-project files and a native module make a local user worse off | Locally: one process, one file, no native module |
| The riskiest refactor came before what people would see | The protocol first, then the store |

## Alternatives weighed

- **A Rust keeper per project beside a TypeScript orchestrator (the first
  draft).** Weighed above. It may yet become the Rust writer, if 0.7 says
  so.
- **Postgres as the projects' authority** (doc 07's earlier direction). It
  means two stores for good, since the desktop can't run Postgres, and each
  project would still have one runtime running it.
- **Zero or ElectricSQL.** Both need Postgres as the authority.
- **A file per project locally.** More files to back up and a process to
  open each, for nothing a person on a laptop needs. A sequence per project
  in one file gives the same positions.
- **A workspace per project in the cloud** (an earlier draft of this
  plan). It caps a runtime's load at one project's agents, but a workspace
  in the cloud would then differ from one anywhere else, which holds many
  projects; work across projects would cross workspaces; and every project
  would cost a runtime of its own. A workspace per organization, on several
  runtimes when it is busy, keeps one shape everywhere.

## Phases

Sizes are effort: S is days, M a week or two, L several weeks. Locally,
everything keeps working through each phase.

```mermaid
flowchart LR
  P0["Phase 0<br/>Measure"] --> P1["Phase 1<br/>The protocol:<br/>a log per project, objects,<br/>the live lane"]
  P1 --> P2["Phase 2<br/>The store on every client"]
  P1 --> P3["Phase 3<br/>Between projects"]
  A["Accounts<br/>in the desktop"] --> R["0.13"]
  P2 --> R
  P2 --> C["Then: Althar Cloud's<br/>sync service and hosted workspaces"]
  P3 --> C
  C --> P6["Many people,<br/>then editing together"]
  P0 -.->|"if a runtime can't hold a project"| RW["Later<br/>A Rust writer"]
```

### What 0.13 holds

- **The desktop signs in to an Althar account,** by a code it shows, and
  keeps its session on the device's key. Nothing needs an account to work
  locally.
- **The runtime keeps a log per project** (1.1) and writes objects to it
  (1.2), with the live lane apart (1.3).
- **The desktop reads through the client store from the workspace on its
  computer** (Phase 2's desktop part), and its hand-kept maps and pages go.
- **Home becomes workspace** in the code, the wire and the screens. First a
  task's folder, which the code calls a workspace (`workspaces`,
  `workspaceId`), becomes a folder there too, as the screens already say;
  then home becomes workspace: `HomeId`, the runtime, the desktop, the
  command line, the phone and the glossary's words. There are practically no
  users, so older clients read again once rather than carry both names.
- **Nothing in the cloud serves projects yet.** The cloud's sync service and
  hosted workspaces come after.

### Phase 0: measure (S each)

Smallest first, as the review listed them.

- **0.1 The store's commits, honestly.** With a sync on every commit, and
  `fullfsync` on a Mac under build load. Batch sizes for writing in groups.
- **0.2 Commits per agent at work,** from a dogfood store's `change_log`.
- **0.3 What a card reads.** Every read of session state, places, holds and
  the time during the responsiveness run, with their rates. Also how long a
  git status takes per tool call on large repositories.
- **0.4 What spans projects.** Every query and command that touches the 47
  tables with no project.
- **0.5 A project in memory.** The responsiveness run's project as objects:
  the memory it takes, and the time to load it.
- **0.7 A runtime at a team's size.** 160 scripted agents, on one project
  and across ten projects in one runtime, with the event loop held to the
  responsiveness run's budgets.

### Phase 1: the protocol (M)

This is the phase that is expensive to reverse.

- **1.1 A log per project,** and one of the workspace's own for what has
  no project. A place in each log is a sequence and a checkpoint, and
  `SnapshotRequired` is per log. Each change gains its place in one
  migration.
- **1.2 Objects on the log.** This is the sync plan's Phase 1, with:
  - deadlines in objects;
  - fields that differ by device kept apart;
  - other projects named by id only.
- **1.3 The live lane.** Streaming and presence, never logged.
- **1.4 A conformance suite** for the protocol, run against the runtime, and
  written so another server of the protocol can run it too.

**Migration:**
- A client of an older version is refused, with words that say which to
  update (`ApiVersionMismatch`): 1.1 is API version 2, as a watch from one
  cursor can't go on in many logs.
- The phone ships with the home, so the two move together.
- A profile gains its places per log in one migration (0123).
- Nothing else moves.

### Phase 2: the store on every client (M to L)

The sync plan's Phase 2: the store, `GetCollections`, the desktop and the
phone on it, and the hand-kept maps and pages retired. The desktop's part
is in 0.13.

### Phase 3: between projects (M)

- **3.1 Owners for what spans projects,** from 0.4: the person's, the
  organization's, or the project's.
- **3.2 An outbox and an inbox** between projects, keyed so a message given
  twice arrives once.
- **3.3 The coordinator's chat in a person's scope** within its project.

### Then: Althar Cloud

The cloud's sync service and an organization's workspace there, on its own
plan. What this repository adds for it: the runtime ships its changes and
acts outside Althar only on what is kept, behind a setting, and the
conformance suite runs against the sync service as well.

### Then: many people, and editing together

The sync plan's Phases 3 and 4, in the runtime, and in the cloud's sync
service on its plan.

### Later, by measurement

- **A Rust writer,** if 0.7 says a runtime can't hold its projects.

## Measures

| Measure | Today | Falls to |
|---|---|---|
| Positions a client keeps per workspace | One cursor for every project | One per project |
| Reads a client makes again after a change | Each read the change touched | None: the changed objects arrive |
| Server processes a local user runs | One | One |
| Languages each domain rule is written in | One | One |

## Risks

| Risk | What holds it |
|---|---|
| A TypeScript runtime can't hold a hot project | 0.7 measures it. Streams go to the live lane and git off the writer. A Rust writer follows if needed |
| The two servers of one protocol drift | One conformance suite, run against both |
| A bug in fan-out shows a project to someone who may not see it, as Linear's did in March 2026 | Fan-out is held to the read's check, by random tests (sync plan, 3.1) |
| What spans projects keeps growing | 0.4's census, and an owner for each |

## What this amends

| Document | Change |
|---|---|
| [foundations.md, Remote connections and native workers](../decisions/foundations.md#remote-connections-and-native-workers) | Unchanged: the TypeScript runtime stays the authority |
| [ADR-103](../decisions/proposed/103-projects-live-locally-or-on-a-host-and-place-work-in-pools.md) | On a person's own computer or server, unchanged: one runtime and one file for a workspace of many projects. In Althar Cloud, a workspace per organization, reached through the sync service |
| [Doc 07, Cloud authority](../architecture/07-persistence-security-and-cloud.md#cloud-authority) | Its Postgres authority for multiplayer, and the cloud's command authority, are replaced by an organization's workspace and the sync service |
| [The sync plan](sync.md) | Its "cloud home on Postgres" is replaced by this shape. Its positions become per project |
| [The glossary](../glossary.md) | Workspace, for what screens call a home until 0.13 |

## Left open

- **Agent sign-ins in a workspace in the cloud.** They are never shared.
  How does its runtime use a person's sign-in without holding everyone's?
- **The web client** reaching a workspace on someone's own machine:
  browsers can't pin its runtime's own TLS key, so it needs an encrypted
  channel inside the relay's connection.

## Where it stands

Decided on 8 December 2026.

- **Phase 0 is measured**
  ([the numbers](../research/shape-phase-0.md), and
  [what spans projects](../research/what-spans-projects.md) for 0.4). On 4
  cores, the runtime misses its budgets at 8 agents. The cost is its own
  work on each change, on its one thread, above all working cards out
  again. The windows, the agents, the writer and the language aren't the
  limit, so 1.2 comes before any Rust writer, and 0.7 is measured again
  after it.
- **1.1 is built.** Each change goes on one log: its project's, or the
  home's own for a change with no project (migration 0123). `WatchFrom`
  resumes from a place in each, as the reads a client watches from give
  them, and one log is read again on its own (API version 2).
- **1.3 is built.** What is streaming and who is looking where are the live
  lane, never logged. A message is still saved as it streams, so a crash
  loses only seconds, but its log has it only as it is made, once written
  whole, and where its first line, which a card shows, moved. `WatchLive`
  is the lane alone, apart from the changes on the wire, and a watch of the
  changes leaves it out with `live: false`. A client says where its person
  looks (`SayPresence`); the home keeps it in memory until the connection
  closes or it isn't said again within a minute, and the other clients that
  see the place hear it. The desktop says the task or project on show;
  nothing shows presence yet.
- **1.4 is built.** The protocol's conformance cases are the contract's
  `./conformance` entry, said over the wire alone, and the runtime runs them
  against a runtime in process (`tests/api/conformance.test.ts`).

## Sources

- The independent review of the first draft, run on 7 December 2026 against
  althar `d9f024b`. Its findings are in [What the review changed](#what-the-review-changed).
- Linear, [Incident on 24 March 2026](https://linear.app/now/linear-incident-on-mar-24th-2026): private teams' data reached other members of the same workspace.
- The sources of [the sync plan](sync.md#sources).
