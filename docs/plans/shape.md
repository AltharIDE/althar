# Shape

> **Temporary.** The shape Althar grows into as it goes from one person on a
> laptop to teams on every client, locally and through Althar Cloud, and the
> order of the work that gets it there. Delete this file when the last phase
> ships. Keep the rules that lasted in the decisions it amends:
> [Where the runtime runs](../decisions/foundations.md#where-the-runtime-runs-and-who-may-reach-it),
> [doc 07's cloud authority](../architecture/07-persistence-security-and-cloud.md#cloud-authority),
> [ADR-103](../decisions/proposed/103-projects-live-locally-or-on-a-host-and-place-work-in-pools.md),
> and althar-cloud's `docs/stack.md` and `docs/plainly.md`.

Proposed on 7 December 2026. It comes from a read of main at `d9f024b`,
althar-mobile at `f23f320`, and althar-cloud's open pull request #13 ("Where
the cloud runs"). It builds on [the sync plan](sync.md), which becomes one
part of it.

A first draft had a Rust keeper per project as the only writer, beside a
TypeScript orchestrator that did the work. An independent review tried to
prove that draft wrong, and largely did. What it found changed the shape
([What the review changed](#what-the-review-changed)). Rust is still where
load grows with people. The writer stays where the code already is.

There are practically no users yet, so a step that breaks compatibility is
acceptable. Where a migration path is cheap, this plan takes it. Where it
isn't, it says so.

## In short

1. **A home stays the only writer of its projects, and does their work.**
   - A home is today's TypeScript runtime: the record and the work in one
     process, with today's transactions.
   - Locally, one home holds a person's projects in one SQLite file.
   - In Althar Cloud, each project has a home of its own, in its own
     microVM, asleep when idle.
2. **Each project has its own log.** Positions, catching up and snapshots
   are per project, not per home. That lets a project be served separately,
   replicated, and moved between homes.
3. **A home makes what screens show and writes it to its log,** as objects
   by kind, id and revision (the sync plan). A screen is worked out from the
   log, the live lane, who is looking and the time.
4. **One protocol for every client:**
   - subscribe to a project from a position;
   - send commands with ids;
   - a live lane for streaming and presence.

   A home speaks it to its own clients. In the cloud, a sync service speaks
   it on the homes' behalf.
5. **In the cloud, a Rust sync service serves every reader.** Load grows
   with people there, so each home has one subscriber instead of hundreds.
   - Organizations share it. Each is a partition of its own inside it, as
     each Linear workspace has its own log.
   - It follows each project home's log and keeps the newest objects.
   - It serves bootstrap, catching up, fan-out checked against access,
     presence and the live lane.
   - It is where projects meet: a person's Home across projects, badges and
     notices, messages between projects, and limits per person.
6. **Every client keeps the sync plan's store.** Reads never wait on the
   network, and writes show at once.
7. **Reliability comes from the sync service's copy.**
   - A home ships each transaction's changes with its log entry. The sync
     service keeps them and acknowledges them.
   - A home acts outside Althar only on what is acknowledged, and clients
     only see what is.
   - A home that is lost is restored from its snapshot and that copy. An
     epoch the control plane hands out fences off the old one.
8. **Postgres stays the control plane's:** people, organizations, access,
   billing and audit. It is never a project's authority.
9. **Rust goes where it pays now:** the sync service, beside the worker, the
   relay, the access rules and the control plane. A Rust writer waits for a
   measurement showing a TypeScript home can't hold a project.
10. **Locally, nothing gets heavier.** One process, one file and no native
    module. The window talks to its home directly.

```mermaid
flowchart TB
  Clients["Clients: desktop, phone, command line, web later<br/>each with one store, and a connection per organization"]
  CP["Control plane: Rust and Postgres<br/>people, organizations, access lists, billing,<br/>audit, where each home runs, epochs"]
  subgraph Org["Althar Cloud"]
    Sync["Sync service: Rust, shared,<br/>each organization a partition of its own<br/>newest objects per project, fan-out by access,<br/>catching up, presence, the live lane,<br/>a person's Home across projects"]
    Kept[("Each project's entries and changes,<br/>kept and acknowledged")]
    subgraph Homes["Project homes: TypeScript, one microVM each, asleep when idle"]
      H1["Home of project A<br/>the only writer: record and work"]
      H2["Home of project B"]
    end
    Sync --> Kept
  end
  Workers["Workers: Rust, one microVM per task"]
  Archive[("Object storage<br/>snapshots and archived logs")]
  Clients <-->|"subscribe from a position, commands,<br/>the live lane"| Sync
  Sync <-->|"entries, changes and the live lane in,<br/>commands out, wakes a home"| Homes
  Homes <-->|"leases, results, output"| Workers
  Clients -.->|"sign in"| CP
  CP -->|"signed access lists, epochs"| Org
  Kept -.-> Archive
```

## Why the shape changes

Althar was built for one person on one computer. That premise has moved:

| | Built for | Growing into |
|---|---|---|
| People in a project | One | Teams of 20, organizations of 2,000 |
| Where a project lives | The person's computer | Their computer, their server, or Althar Cloud |
| Clients | A window, then a phone | Desktop, phone, command line, and later the web |
| Load a home is tested at | One person with 8 agents (`packages/runtime/tests/real/`) | A project's whole team, its agents, and everyone watching |
| What a failure costs | One person's afternoon | A team's work, and promises to customers |

Some things are right and stay:
- **A TypeScript home as the project's authority** ([Remote connections and native workers](../decisions/foundations.md#remote-connections-and-native-workers)).
- **SQLite inside the home.**
- **The change log**, with its cursor and checkpoint.
- **Commands with ids and receipts.**
- **Workers, the relay and the access rules in Rust.**

The shape adds the pieces a team needs around the home, and changes nothing
a single person on a laptop relies on.

## Words

- **Home:** a running Althar runtime. It is the only writer of the projects
  it holds, and it does their work: agents, git and code hosts. It runs on
  the person's computer, their server, or in Althar Cloud.
- **A project's log:** the project's changes in order, with their positions
  and checkpoints.
- **Object:** what a screen shows, by kind, id and revision (the sync plan).
- **Sync service:** in the cloud, a Rust service that serves every client on
  its homes' behalf. Organizations share it, each in a partition of its own.
- **Live lane:** streaming agent output and presence. It is never written
  to a log.
- **Epoch:** a number that says which home may write a project now. The
  control plane hands it out.

## The pieces

### Homes

**The home stays whole: the record and the work in one process.** The review
measured where the boundary between them would fall, and there is no seam:
- The read layer sits above the work layers in `packages/runtime/layers.js`.
  `read/queries/standing.ts` imports about fifteen modules from them: runs,
  changes, reviews, sessions and others.
- About 1,440 of the runtime's 1,734 SQL statements are in the work layers:
  workflow, coordinator, sessions, workspace, agents, connections and policy.
- The record side (`store` and `read`) is about 11% of the runtime's code.

Splitting record from work would make every write the work does a
compare-and-set against a copy that lags behind. Today one writer gets that
for free.

**Locally:**
- One home holds all a person's projects, in one SQLite file, with a log per
  project.
- The window talks to it directly, as it does now.
- Nothing is added to the desktop app: no second runtime and no native
  module.

**In the cloud: a home per project, in a microVM of its own.**
- `plainly.md` already planned this: "the coordinator, the agent sessions
  and the scheduler all live in one running home per project".
- The cloud's stack puts one Firecracker microVM per home, as "a hard wall
  between customers".
- A home sleeps when no one has sent it anything, nothing runs and no
  automation is due. A command, a webhook or an automation wakes it.
- Clients reading a sleeping project don't wake it: the sync service serves
  them.

**What a home does that it doesn't today:**
- It keeps a log per project (1.1).
- It writes objects to the log (1.2).
- In the cloud, it ships each transaction's changes, acts outside Althar
  only on what is acknowledged, and writes only while it holds the current
  epoch ([Reliability](#reliability)).

**A home's load is one project's agents, not an organization's.** One home
per project in the cloud caps that load. A hot project could still be too
much: a monorepo with many people's agents at once. 0.7 measures a home at a
team's size before hosted homes launch.

### A log per project

- **Positions are per project.** Today `FeedPosition` is one cursor per
  home (`packages/contracts/src/homes/identities.ts`). It becomes a cursor
  and checkpoint per project. `SnapshotRequired` is per project too.
- **Locally, the logs stay in one file.** `change_log` gains a sequence per
  project in a migration. One file stays one backup.
- **It is the expensive decision to reverse.** Moving, serving and
  replicating a project apart all depend on it, so it comes first (1.1).

**What spans projects needs an owner.** 47 of the 114 tables have no
`project_id`. Some belong to a project through their parent. Accounts,
usage, settings, connections, devices, model preferences and the finder's
index genuinely span projects. 0.4 counts every read and write of them.
- **Locally,** they stay in the home's profile, as now.
- **In the cloud:**
  - A person's things (devices, preferences, sign-ins) live with the person:
    on their devices, or in the control plane.
  - An organization's things (usage, budgets, limits) live in the control
    plane.
  - A project's settings live with its home.
- **The coordinator is per project.** The product says every project has
  one ([The coordinator](../decisions/coordinator.md#always-on)). Under
  multiplayer, it is per person within a project. Its chat stays in the
  project's home, in a scope only its person reads: the sync plan's
  "person's own" scope.
- **Messages between projects** go through an outbox in one home and an
  inbox in another, keyed so a message given twice arrives once. The sync
  service routes them in the cloud; locally, the home routes them itself.
  This is how FollowUps already work within a home.

### What screens show

- **A home makes the objects,** as the sync plan says: cards from the card
  watcher, items, projects, tasks, notes and members. Each is written only
  where it differs, as `board_card_views` is now.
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

  One connection carries every project a client may see in one
  organization. A person in two organizations has two connections, and a
  person's own projects count as an organization of one.
- **Who speaks it:** a home speaks it to its own clients (its window, and a
  phone through the relay); the sync service speaks it in the cloud. One
  conformance suite runs the same cases against both, so the two can't
  drift.
- **It is decided first** (Phase 1), because it is what is expensive to
  reverse.

### The sync service

A Rust service in `althar`, beside the relay, so that an organization that
runs its own servers can run it too.

- **Shared, with each organization a partition of its own.**
  - An organization's state is one unit in the service: its projects'
    objects, positions and index, under its own key. No code path reaches
    from one organization's unit into another's.
  - A connection is bound to one organization when it is made, and its
    subscriptions resolve only inside that organization.
  - Tests try to cross, and fail: a connection of one organization asks for
    another's projects, by every route the protocol has.
  - **How organizations are packed is configuration, not code.** Many share
    a process to start. An organization gets a process of its own when it is
    big, noisy, or its contract asks for that wall. Figma runs a Rust
    process per document, because Rust "used so little memory", so a
    process per organization stays affordable whenever it is wanted.
  - **A small organization costs memory, not a machine.** It holds its
    loaded projects' objects and its connections while someone is
    connected, and only its disk when no one is. 0.5 measures the memory a
    project takes.
- **It follows each home's log** and keeps three things:
  - the entries and their changes, for restoring a home;
  - the newest objects per project;
  - each client's position.
- **It serves readers without waking homes:**
  - bootstrap and catching up from what it holds, so Monday morning's
    clients don't wake every project;
  - fan-out checked against access, with `althar-access` linked natively,
    the same rules every home runs;
  - presence and the live lane;
  - commands and edits, which it passes to the project's home and wakes it.
- **It is where an organization's projects meet:**
  - a person's index: their Home across projects, their badges, and notices,
    sent through the control plane's push;
  - messages between project homes;
  - limits per person and per pair, such as how often a teammate's agents
    may wake yours.
- **A big organization** gets a process of its own, then is sharded by
  project once one process isn't enough. 0.5 and 0.6 say when.
- **It serves hosted homes only.** A home on someone's own computer or
  server isn't served through it, so the cloud never holds that project's
  content.
- **The web client talks to it.** A home on someone's own machine is
  reachable from the web only if the relay later carries an encrypted
  channel inside its connection. Browsers can't pin a home's own TLS key.

#### Where it runs in the cloud

- **There is one sync service for all of Althar Cloud, run as a few nodes
  per region.** It isn't one per organization or one per project. Every node
  runs the same Rust binary. To start there are two per region, and either
  can carry the other's load.
- **Each organization's partition lives on one node at a time.** The control
  plane records which node, as it records where each home runs.
- **Each client connects to the node that holds its organization.** The
  connection comes through Cloudflare to the gateway. althar-cloud's
  `docs/stack.md` already plans the gateway to route a connection to its
  home; here it routes by organization, to the node that holds it.
- **Each project home connects to the same node.** A home, in its microVM,
  keeps one link to that node over the region's private network.
- **When a node fails,** the control plane moves its partitions to another
  node. Each reloads from object storage, and each home ships again what the
  new node lacks, since the homes hold everything. Clients reconnect and
  resume from their positions.
- **It runs on ordinary servers, not microVMs.** It runs no agent and reads
  no repository.
- **A big organization** gets a node of its own. A very big one is sharded
  by project across several.

```mermaid
flowchart LR
  Clients["Clients"] --> Edge["Cloudflare,<br/>then the gateway"]
  Edge -->|"by organization"| Sync
  subgraph Sync["Sync service: one binary, a few nodes per region"]
    N1["Node 1<br/>Acme, and hundreds<br/>of small organizations"]
    N2["Node 2<br/>hundreds of<br/>small organizations"]
    N3["Node 3<br/>Bigcorp alone"]
  end
  subgraph Hosts["Home hosts: bare metal, a microVM per project home"]
    A1["Acme, project A<br/>awake"]
    A2["Acme, project B<br/>asleep"]
    B1["Bigcorp's<br/>project homes"]
  end
  N1 <-->|"a link per home"| A1
  N1 -.->|"wakes it for a command"| A2
  N3 <--> B1
  CP["Control plane: which node holds each organization,<br/>where each home runs, the epochs"]
  CP -.-> Sync
  CP -.-> Hosts
```

### Clients

- **Every client keeps the sync plan's store:** our own, on TanStack DB's
  design ([The client store](sync.md#the-client-store)).
- **Which way a client connects:**
  - to its own computer's home, directly;
  - to a home on a server, directly or through the relay;
  - to a project in the cloud, through the sync service.

```mermaid
flowchart LR
  subgraph Local["On your own computer"]
    W1["Desktop window"] <--> LH["Home: all your projects<br/>one SQLite file, a log per project"]
    LH <--> LS["Local sandboxes"]
  end
  subgraph Own["On your own server"]
    P2["Phone and laptop"] <-->|"directly, or through the relay"| SH["Home: the same runtime"]
    SH <--> SW["Workers"]
  end
  subgraph Cloud["In Althar Cloud"]
    P3["Every client"] <--> SS["Sync service<br/>shared, a partition<br/>per organization"]
    SS <--> CH["A home per project"]
    CH <--> CW["Workers"]
  end
```

### Reliability

**What is shipped.** Each transaction's changes are recorded as a changeset,
using SQLite's session extension through `node:sqlite` (`createSession`,
`applyChangeset`). The changeset goes with its log entry. This was checked:
a changeset made on one copy applies on another, row for row. Filtered
objects can't restore a home: they are views, and miss what only the home's
tables hold. So the sync service keeps the changesets.

**The rules:**
- **Clients see only what the sync service has kept.**
- **A home acts outside Althar only on an acknowledged entry.** That covers
  pushing, merging, starting an agent and posting. The outward receipts
  (`store/records/outward.ts`) make an act that may run twice safe.
- **Only the current epoch may write.** The control plane hands out the
  epoch, and the sync service refuses entries from an older one. That is
  the fence.

**What a failure costs:**
- **When a home is lost,** only entries never acknowledged are lost. No one
  saw them and nothing acted on them. Their clients send the commands again,
  with the same ids.
- **Restoring a home** means starting a microVM from the last snapshot and
  applying the changes kept since. `plainly.md` estimates about two minutes;
  0.8 measures it.
- **When the sync service is lost,** the homes still hold everything. Each
  ships again from the last position it had acknowledged.
- **The sync service's copy** sits on local disk, written in batches and
  archived to object storage. A second copy in another zone comes when a
  promise to customers needs it.

**Why this isn't consensus:** each project has one writer and one fence. The
hard part, choosing who writes, is the control plane handing out the epoch,
once. Durable Objects and Raft were weighed ([Alternatives](#alternatives-weighed)).

**Locally,** `synchronous = NORMAL` stays
(`packages/persistence-sqlite/src/database/database.ts`). A sync on every
commit took up to a second on a disk busy with agents' builds. A crash of
the computer may lose its last moment, as now. In the cloud, durability
comes from the sync service's copy, so a cloud home keeps `NORMAL` too.

```mermaid
sequenceDiagram
  participant Ana as Ana's phone
  participant S as Sync service
  participant H as Home of project A, epoch 4
  participant GH as Code host
  Ana->>Ana: Ship shows at once (pending c7)
  Ana->>S: ShipTask c7
  S->>H: c7, waking the home if it sleeps
  H->>H: checks, applies, logs entry 812 with its changes
  H->>S: entry 812, its changes and its objects, at epoch 4
  S->>S: epoch 4 is current, keeps 812
  S-->>H: kept up to 812
  S-->>Ana: task at revision 9, caused by c7, and to everyone it may reach
  H->>GH: pushes and opens the pull request, owed by 812, now kept
```

```mermaid
sequenceDiagram
  participant CP as Control plane
  participant Old as Home, epoch 4
  participant S as Sync service
  participant New as Home, epoch 5
  Old->>S: entries up to 812, kept
  Old--xS: entry 813, made by command c8, then its machine fails before it is kept
  CP->>CP: the home is lost, so the project's epoch is 5
  CP->>S: only epoch 5 writes project A
  CP->>New: start from the last snapshot
  S-->>New: the changes kept since that snapshot, up to 812
  New->>New: applies them and goes on from 812
  Old->>S: if it comes back, entry 813 at epoch 4
  S-->>Old: refused
  Note over Old,New: No one saw 813 and nothing acted on it. Its client sends c8 again, with the same id
```

### Postgres

- **The control plane's own data:** people, organizations, access lists,
  billing, audit and where each home runs.
- **Never a project's authority.** The desktop can't run Postgres, so making
  it the authority would mean two stores for good (`plainly.md`). And each
  project would still have one running home, so Postgres would only change
  where that home writes.
- **Search across an organization** lives in its sync service, under the
  organization's key, not in the control plane.

### Where Rust goes, and when it goes further

- **Rust now:**
  - the sync service (new);
  - the worker, the relay, `althar-access` and the control plane (as now).
- **TypeScript:** the home, the clients and the contract. Rule 4 stays in
  one language, which the phone also runs. Hermes has no WebAssembly, so
  rules written in Rust could reach the phone only through native modules,
  and iOS native builds cost ten times Linux's CI minutes.
- **A Rust writer comes later, by measurement.** It comes only if a home at
  a team's size (0.7) can't hold its project's agents within budget. Two
  cheaper moves come first: put agents' streams on the live lane, and move
  git off the writer. If they aren't enough:
  - It is written straight in Rust, not in TypeScript first, with today's
    home as its oracle: every object equals a read at the same position
    (sync plan, 1.6).
  - It stays thin on rules: a log, objects by kind, id and revision,
    receipts, compare-and-set, field edits from a declarative schema,
    lifecycle edges generated from one source, Yjs, and `althar-access`.

## Scale

**What grows with what:**

| Grows with | Lands on | Scales by |
|---|---|---|
| Agents at work | A project's home | A home per project; for a hot project, moving streams and git off the writer, then a Rust writer |
| People watching | The sync service | Rust, shared. A big organization gets a process of its own, then shards by project |
| Projects | Homes, mostly asleep | Sleeping costs almost nothing; waking is measured (0.8) |
| Organizations | Partitions of the sync service, and the control plane | A partition each; the control plane on Postgres |

**What 20 and 2,000 people look like:**
- **20 people:** a few project homes awake, and a partition of the sync
  service fanning out to some dozens of clients, sharing a process with
  other organizations.
- **2,000 people:** hundreds of project homes, most of them asleep, behind
  a sync service process of their own, or a few sharded by project. The
  control plane is unchanged.

**What decides the limit isn't the commit rate.** SQLite with the home's
settings took about 12,000 small commits a second on a 4-core container
(80 µs each, at `synchronous = NORMAL`), and about 3,600 with a sync on
every commit (270 µs). That is far above what a project's agents write.
The limits are:
- fan-out to many clients;
- the memory a project's objects take;
- how far a bug can reach;
- one hot project's home.

The phases measure each one.

## Budgets

| What | Budget | Held where |
|---|---|---|
| A read on any client | No network | The store (sync plan) |
| A press | Shows in the same frame | [The UI is instant](../decisions/foundations.md#the-ui-is-instant), `usePress` |
| A command, server side, to an awake home | Applied and kept within 10 ms at p99, in the region | 0.7 and the sync service's tests |
| A sleeping home | Its wake time on top | 0.8 |
| A change on every watching screen | Within 100 ms of being kept, plus the client's network | 0.6 |
| A part worked out from git | Its own budget, shown as being checked | 0.3 |
| A home that is lost | Restored in minutes, with nothing lost that anyone saw | 5.3 |

### What a hosted project costs

A first look, on 7 December 2026. 0.8 measures a home at work.

- **A home idles at about 210 MB.** That was measured on a home built from
  main (`althar-host serve`): one Node process with 14 threads. It was the
  same with a one-file repository and with Althar's own. A microVM adds
  Firecracker's own memory, at most 5 MiB by its specification, and a small
  guest kernel. Budget about 0.3 GB for an idle home, and 0.5 GB for one at
  work.
- **Memory is what costs.** On 7 December 2026, Hetzner lists an AX102
  (16 cores, 128 GB) at €259 a month before VAT. `plainly.md` priced it at
  €122.30 in April. About 110 GB is left for microVMs, so a GB costs about
  €2.35 a month, or €0.0032 an hour.
- **An awake home** therefore costs about €0.70 a month if it never
  sleeps, or €1.40 with the machine half full. A home at work for 220
  hours a month, about a working week's hours, and asleep otherwise, costs
  about €0.35.
- **A sleeping home** costs only its disk: its snapshot, its database and
  its repository's mirror. That is cents a month.
- **Workers cost more than homes.** A worker is a microVM of about 4.5 GB
  that builds and tests, and it runs while an agent works. At this price a
  worker-hour costs about €0.013 with the machine full, and €0.025 with it
  half full.
- **A home per project costs a process per project.** Projects in one home
  would share its 210 MB. That saving matters only once there are many idle
  projects that are often awake, so it stays [left open](#left-open).
- **A home written in Rust** would save most of that 210 MB, about €0.50 a
  month for a home that never sleeps. That isn't a reason to write one.

## What the review changed

The first draft was reviewed by an agent asked to prove it wrong, with the
code, this plan, the sync plan and the cloud's documents. What it found, and
what changed:

| It found | What changed |
|---|---|
| A record/work split follows no seam in the runtime and turns one serializable process into a distributed system | No split. The home stays the writer of its record and does its work |
| "A screen is the log alone" moves the problem: cards read session memory, time, the device, git and other projects | A screen is the log, the live lane, the viewer and the time. The home makes objects. `KEPT_FOR` stays. Objects carry their deadlines |
| A project is a leaky partition, and keepers had no way to talk to each other | Owners for what spans projects. The coordinator's chat stays in its project. An outbox and an inbox between projects. A person's index in the sync service |
| Keepers of every customer in one process contradict the cloud's wall between customers | Keepers are gone. The sync service runs no agent and reads no repository, and keeps each organization a partition of its own, with a process of its own when that wall is wanted. Homes are one microVM per project |
| Porting to Rust is large, and rule 4 would live in two languages for good | Nothing is ported. A Rust writer comes later, by measurement, written straight in Rust and thin on rules |
| Reliability was consensus built by hand, and a standby can't be fed filtered objects | One writer per project and one fence, the epoch. Changesets are kept, not objects. A home acts only on what is kept |
| The case against Postgres compared unlike numbers, and the 20 and 2,000 people arithmetic used different loads per person | Both numbers are now given. The partition is argued from fan-out, memory, how far a bug reaches and hot projects. That arithmetic is dropped |
| An orchestrator per team brings back today's bottleneck, twenty times over | A home per project |
| Per-project files and a native module make a local user worse off | Locally: one process, one file, no native module |
| The riskiest refactor came before what people would see | The protocol first, then the store, then the cloud's pieces |

The review preferred this shape "for the next 6 to 12 months". After that,
the measurements decide whether a Rust writer is needed.

## Alternatives weighed

- **A Rust keeper per project beside a TypeScript orchestrator (the first
  draft).** Weighed above. It may yet become the Rust writer, if 0.7 says
  so.
- **Postgres as the projects' authority** (doc 07's earlier direction). It
  means two stores for good, and each project would still have one running
  home.
- **A Postgres database per customer.** The same rewrite, plus thousands of
  databases to run (`plainly.md`).
- **A sync service process per organization** (the review's proposal).
  It is a strong wall, but every small organization would pay for a
  process and its supervision from day one. A partition per organization
  keeps the same unit in the code, so the process can come later, for those
  who want it.
- **Durable Objects as the sync service's host.** They give one instance
  per id, a reply held until its write is durable, and hibernating sockets.
  But they run only on Cloudflare: an organization's own servers couldn't
  run the same service, and the EU jurisdiction needs checking. Worth
  looking at again if running the sync service costs more than it should.
- **Zero or ElectricSQL.** Both need Postgres as the authority.
- **A home per team instead of per project.** Per project matches the
  coordinator, `plainly.md` and a smaller blast radius. A team's view comes
  together in the sync service's index for each person. If idle microVMs
  cost too much, a small team's projects could share a home later.

## Phases

Sizes are effort: S is days, M a week or two, L several weeks. Locally,
everything keeps working through each phase.

```mermaid
flowchart LR
  P0["Phase 0<br/>Measure"] --> P1["Phase 1<br/>The protocol:<br/>a log per project, objects,<br/>the live lane"]
  P1 --> P2["Phase 2<br/>The store on every client"]
  P1 --> P3["Phase 3<br/>Between projects"]
  P2 --> P4["Phase 4<br/>The sync service"]
  P3 --> P4
  P4 --> P5["Phase 5<br/>Hosted homes,<br/>one per project"]
  P5 --> P6["Phase 6<br/>Many people"]
  P6 --> P7["Phase 7<br/>Editing together"]
  P0 -.->|"if a home can't hold a project"| RW["Later<br/>A Rust writer"]
```

### Phase 0: measure (S each)

Smallest first, as the review listed them.

- **0.1 The store's commits, honestly.** With a sync on every commit, and
  `fullfsync` on a Mac under build load. Batch sizes for writing in groups.
  Postgres from UpCloud's Frankfurt to PlanetScale, for comparison.
- **0.2 Commits per agent at work,** from a dogfood store's `change_log`.
- **0.3 What a card reads.** Every read of session state, places, holds and
  the time during the responsiveness run, with their rates. Also how long a
  git status takes per tool call on large repositories.
- **0.4 What spans projects.** Every query and command that touches the 47
  tables with no project.
- **0.5 A project in memory.** The responsiveness run's project as objects:
  the memory it takes, and the time to load it.
- **0.6 Fan-out.** Subscribers times changes times access checks, in Rust.
- **0.7 A home at a team's size.** 160 scripted agents on one project, with
  the event loop held to the responsiveness run's budgets.
- **0.8 Waking a home.** A microVM from its snapshot to its first command.
  The memory a home takes at work, and so what an awake project costs
  ([What a hosted project costs](#what-a-hosted-project-costs)).

### Phase 1: the protocol (M)

This is the phase that is expensive to reverse.

- **1.1 A log per project.** A cursor and checkpoint per project, and
  `SnapshotRequired` per project. `change_log` gains a sequence per project
  in one migration.
- **1.2 Objects on the log.** This is the sync plan's Phase 1, with:
  - deadlines in objects;
  - fields that differ by device kept apart;
  - other projects named by id only.
- **1.3 The live lane.** Streaming and presence, never logged.
- **1.4 A conformance suite** for the protocol, run against the home.

**Migration:**
- A client of an older version reads again once (`SnapshotRequired`).
- A profile gains its sequences per project in one migration.
- Nothing else moves.

### Phase 2: the store on every client (M to L)

The sync plan's Phase 2: the store, `GetCollections`, the phone and the
desktop on it, and the hand-kept maps and pages retired.

### Phase 3: between projects (M)

- **3.1 Owners for what spans projects,** from 0.4: the person's, the
  organization's, or the project's.
- **3.2 An outbox and an inbox** between projects, keyed so a message given
  twice arrives once.
- **3.3 The coordinator's chat in a person's scope** within its project.

### Phase 4: the sync service (L)

- **4.1 The service,** in Rust: following homes, keeping entries and
  changesets, the newest objects, and the epoch's fence. It passes the
  conformance suite.
- **4.2 Fan-out by access,** with `althar-access` linked natively, held to
  the home's own check by the same tests.
- **4.3 A person's index:** Home across projects, badges, and notices.
- **4.4 Run first beside a remote home** on a server, before any hosted
  home depends on it.

### Phase 5: hosted homes, one per project (L)

This is the part of the cloud's plan that its open pull request leaves for
later.

- **5.1 A microVM per project home,** sleeping and woken through the sync
  service.
- **5.2 Acting only on kept entries,** and the epoch from the control plane.
- **5.3 Restore** from a snapshot plus the kept changes. A drill in CI
  restores a home and compares it with the original, row for row.

### Phase 6: many people

The sync plan's Phase 3, in both the home and the sync service. Fan-out by
access gates any member connecting.

### Phase 7: editing together

The sync plan's Phase 4.

### Later, by measurement

- **A second copy of the sync service in another zone,** when a promise to
  customers needs it.
- **A Rust writer,** if 0.7 says a home can't hold its project.

## Measures

| Measure | Today | Falls to |
|---|---|---|
| Subscribers a project home serves in the cloud | Every client | One: its sync service |
| Projects a client wakes to show Home | Every project it may see | None: the person's index |
| What a lost home costs | The disk's last copy | Nothing anyone saw |
| Server processes a local user runs | One | One |
| Languages each domain rule is written in | One | One |

## Risks

| Risk | What holds it |
|---|---|
| A TypeScript home can't hold a hot project | 0.7 gates hosted homes. Streams go to the live lane and git off the writer. A Rust writer follows if needed |
| A bug in the sync service crosses organizations | Each organization is a partition of its own, and a connection is bound to one. Tests try to cross. A process of its own for an organization that needs the wall |
| A bug in the sync service crosses projects within an organization, as Linear's did in March 2026 | Fan-out is held to the read's check, by random tests (sync plan, 3.1) |
| The two servers of one protocol drift | One conformance suite, in CI, against both |
| Changesets don't restore a home exactly | The restore drill, in CI, row for row (5.3) |
| Acting only on kept entries delays what a home does outside Althar | Keeping an entry takes milliseconds in the region. 0.7 measures it |
| A home per project multiplies microVMs | They sleep. 0.8 prices an idle project. Projects can share a home later |
| What spans projects keeps growing | 0.4's census, and an owner for each |

## What this amends

| Document | Change |
|---|---|
| [foundations.md, Remote connections and native workers](../decisions/foundations.md#remote-connections-and-native-workers) | Unchanged: the TypeScript home stays the authority. Adds the sync service |
| [ADR-103](../decisions/proposed/103-projects-live-locally-or-on-a-host-and-place-work-in-pools.md) | Locally, unchanged: one home and one file for many projects. In the cloud, a home per project |
| [Doc 07, Cloud authority](../architecture/07-persistence-security-and-cloud.md#cloud-authority) | Its Postgres authority for multiplayer is replaced by homes per project and the sync service |
| [The sync plan](sync.md) | Its "cloud home on Postgres" is replaced by this shape. Its positions become per project. Its fan-out runs in the home and the sync service |
| althar-cloud's `plainly.md`, 17 | An AX102 now costs €259 a month, not €122.30, so a VM-hour costs about twice as much ([What a hosted project costs](#what-a-hosted-project-costs)) |
| althar-cloud's `docs/stack.md` | Hosted homes are per project. Adds the sync service: a few nodes per region, shared, with a partition per organization. The gateway routes a client's connection by organization to its node, not to a home |
| althar-cloud's `docs/plainly.md` | Consistent: a home per project, a continuous copy, and failover built in-house |
| althar-cloud's `docs/relay.md` | Cloud projects no longer go through the relay. Homes on people's own machines still do |

## Left open

- **Agent sign-ins in a hosted project home.** They are never shared
  (althar-cloud's `docs/multiplayer.md`). How does a home use a person's
  sign-in without holding everyone's?
- **Whether a small team's projects share a home,** once idle microVMs are
  priced.
- **The web client** reaching a home on someone's own machine.
- **Where the sync service runs for an organization on its own servers:**
  beside its homes, or not at all, with homes serving their clients
  directly.

## Where it stands

Proposed on 7 December 2026. Nothing is built. The sync plan's Phase 0 can
start now; it needs none of this.

## Sources

- The independent review of the first draft, run on 7 December 2026 against
  althar `d9f024b`, althar-mobile `f23f320` and althar-cloud's pull request
  #13. Its findings are in [What the review changed](#what-the-review-changed).
- althar-cloud's `docs/stack.md` (as of pull request #13), `docs/plainly.md`,
  `docs/multiplayer.md` and `docs/relay.md`.
- SQLite, [the session extension](https://sqlite.org/sessionintro.html), and
  Node's [`node:sqlite`](https://nodejs.org/api/sqlite.html).
- Linear, [Rebuilding the delta sync read path](https://linear.app/now/rebuilding-delta-sync-read-path) (2026): "Each workspace has its own immutable ordered sync action log", and a search namespace per workspace "keeping tenant data and query work isolated". It doesn't say how its sync servers are deployed.
- Linear, [Incident on 24 March 2026](https://linear.app/now/linear-incident-on-mar-24th-2026): private teams' data reached other members of the same workspace. "No data was exposed to anyone outside each workspace."
- Figma, [How Figma's multiplayer technology works](https://www.figma.com/blog/how-figmas-multiplayer-technology-works/) (2019) and [Rust in production at Figma](https://www.figma.com/blog/rust-in-production-at-figma/) (2018): "a separate process for each multiplayer document", practical because the Rust process "used so little memory".
- Hetzner, [AX102](https://www.hetzner.com/dedicated-rootserver/ax102), read on 7 December 2026: "€ 259.00 per month, excl. VAT", 128 GB.
- Firecracker, [its specification](https://github.com/firecracker-microvm/firecracker/blob/main/SPECIFICATION.md): its own threads take at most 5 MiB for a 1 vCPU, 128 MiB microVM.
- The sources of [the sync plan](sync.md#sources).
