# Desktop Application and Local Runtime

[ADR-103](../decisions/proposed/103-projects-live-locally-or-on-a-host-and-place-work-in-pools.md)
proposes remote project workspaces and worker pools alongside this local topology.
Its persistent headless service is a proposed exception to the no-service
deployment below; the local utility process stays. No remote host is built yet.

## Purpose

This document explains how the local desktop application is divided, why that
division exists, and how the pieces communicate and recover.

The intended reader is comfortable building web or mobile applications but
does not need prior process-management knowledge.

## A web/mobile mental model

The desktop application has a UI and a local backend:

| Althar component | Useful analogy | Responsibility |
|---|---|---|
| Electron renderer | A React web application or Flutter widget tree | Render state and collect user intent |
| Electron main process | A thin native mobile application shell | Create windows, handle application lifecycle, expose a narrow native bridge |
| Althar runtime process | A backend service running only on the user's computer | Own domain rules, workflows, persistence, integrations, and long-running work |
| SQLite | The runtime's local relational database | Store canonical structured state |
| Artifact store | Local object storage | Store patches, logs, reports, and other large immutable files |
| Provider child process | A locally launched worker | Run Claude Code, Codex, OpenCode, Git, tests, or another tool |

The renderer should feel like a normal frontend talking to a typed backend API.
The main difference is deployment: both client and backend ship inside the
desktop product and communicate locally rather than over the public internet.

## The renderer

The renderer is MVVM, organised by feature
([ADR-010](../decisions/foundations.md#the-desktop-apps-layers)):

```mermaid
flowchart TB
    Views["Views<br/>React, composing @althar/ui"]
    VM["View models<br/>hooks: state out, intents in"]
    Data["Data layer<br/>Effect: RPC client, change feed, caches"]
    Runtime["Runtime<br/>over MessagePort"]

    Views --> VM
    VM --> Data
    Data <--> Runtime
```

- **Views** render what their view model returns and call its intents. They
  hold no app logic.
- **View models are hooks.** They turn data into what a view shows, and user
  intent into commands.
- **The data layer** is the only code that talks to the runtime. It is written
  with Effect ([ADR-009](../decisions/foundations.md#effect-on-the-runtime-side)), but
  view models see plain values, promises and subscriptions.
- **Features are folders.** `apps/desktop/src/renderer/features/<feature>/` holds a
  feature's routes (TanStack Router), views, view models and tests together.

## What a process is

A **process** is a running program with its own memory and operating-system
identity. If one process crashes, another process can often remain alive.

Electron normally has at least:

- a **main process**, which owns windows and native application lifecycle;
- a **renderer process** for each window, which runs the web UI.

Althar adds a **runtime process** for durable application logic and launches
provider/tool **child processes** when work runs.

This is not microservices. There is one installed product and one local
database. Process separation is used for fault and security boundaries, not
independent organizational ownership or network scaling.

## Topology

```mermaid
flowchart LR
    Renderer["Renderer<br/>web UI"]
    Main["Electron main<br/>native shell"]
    Runtime["Althar runtime<br/>local backend"]
    DB[("SQLite")]
    Blobs[("Artifact store")]
    Children["Provider, Git, and<br/>verification processes"]

    Renderer <-->|"narrow typed bridge"| Main
    Main <-->|"versioned local protocol"| Runtime
    Runtime <--> DB
    Runtime <--> Blobs
    Runtime -->|"starts and supervises"| Children
```

| Component | Owns | Must not own |
|---|---|---|
| Renderer | Presentation state, navigation, forms, accessibility | Shell commands, arbitrary paths, SQLite, secrets, process handles |
| Electron main | Windows, deep links, application quit, updates, narrow IPC bridge | Workflow rules, provider sessions, project state |
| Runtime | Commands, queries, policy, workflow scheduling, persistence, process supervision | Provider model loop or window state |
| Provider child | Provider-native conversation, model/tool loop, provider context | Althar project or workflow truth |
| Speech process | Dictation's speech model: bringing it down, and turning speech into text on this machine (ADR-017) | Anything but speech; it starts when someone dictates and stops when idle |
| Page beside a conversation | A web page the person looks at with a lead: a task's run, a link from its thread (ADR-100) | Althar's bridge, the runtime's port, any of Althar's sessions, cookies or credentials, file or other schemes, web permissions |
| SQLite | Canonical local structured state | Large blobs or live process streams |
| Artifact store | Content-addressed immutable bytes | Mutable domain authority |

## Why the runtime is separate

Putting everything in the renderer would be familiar but unsafe:

- a UI bug or reload could interrupt long-running work;
- any cross-site scripting flaw would sit beside filesystem, shell, database,
  and credential APIs;
- multiple windows could accidentally become multiple writers;
- process cleanup and crash recovery would be coupled to component lifecycle;
- a future CLI or cloud/local runner could not reuse the control plane cleanly.

A separate runtime gives Althar:

1. **One owner of durable state.** Only the runtime writes SQLite.
2. **One owner of child processes.** The code that launches a provider is also
   responsible for observing and stopping it.
3. **A security boundary.** The renderer receives narrow operations rather than
   Node.js or shell access.
4. **A recovery point.** The runtime can compare persisted facts with processes
   and files after a crash.
5. **More than one client later.** The desktop UI and a diagnostic CLI can use
   the same typed contract.

The runtime runs in an Electron utility process (`utilityProcess`), which main
starts and supervises ([ADR-003](../decisions/foundations.md#the-shell-and-the-runtime)). The
runtime package imports nothing from Electron, so the same code runs under
plain Node for tests, the CLI, and a headless host for the CLI and cloud
runners (DEV-125). Althar installs no daemon or operating-system service: work
outlives the window, not the app, and [ADR-048](../decisions/foundations.md#where-the-runtime-runs-and-who-may-reach-it)
says when a daemon would become worth it.

## Why Electron

- **Node is needed either way.** All code is TypeScript
  ([ARCHITECTURE.md](../../ARCHITECTURE.md)), the ACP reference SDK is
  TypeScript, and `claude-agent-acp` runs on Node. Electron ships Node. Tauri
  would need a Rust core plus a bundled Node or Bun, so two runtimes, and most
  of its size advantage would be gone.
- **One browser engine.** Electron renders with Chromium on every platform,
  the engine Storybook already runs in. Tauri uses each system's web view:
  WebKit on macOS, WebView2 on Windows, WebKitGTK on Linux. The UI kit and its
  overlays would be tested against three engines.
- **The process model fits.** A utility process gives the runtime its own
  process, supervised by main, with direct `MessagePort` channels to the
  renderer.

The costs are a larger download and more memory than Tauri, and the hardening
this document already requires. Flutter would slow UI work and couldn't reuse
the UI kit; a native Swift app couldn't either, and would be macOS-only.
Electrobun is too young to build a product on today.

## Lifecycle walkthrough

### Application startup

1. Electron main starts.
2. It starts the runtime's utility process from the application bundle, not
   from the current repository or arbitrary `PATH`.
3. It gives the runtime the profile, the worktrees' folder and the app's
   version in its environment (`main.ts`, `startRuntime`).
4. The runtime copies the store, migrates SQLite, and reconciles work that was
   active before the previous shutdown.
5. Each window, as its page loads, gets one end of a `MessagePort` channel
   through the preload bridge, and the runtime the other (`connect`). A port
   that arrives before the runtime is ready waits (`runtime.ts`), so the
   renderer receives no project data before then.

Main and runtime don't exchange versions: they ship as one binary, so they
can't differ. A client that can (the CLI over the socket, a phone through the
relay) says which API version it speaks as it connects, and is refused where
it doesn't match (DEV-117, [ADR-048](../decisions/foundations.md#where-the-runtime-runs-and-who-may-reach-it)).

If a migration fails, the runtime tells main what stopped it, serves nothing,
and every window shows a recovery state (`store-failed`). It must not fall
back to partially opening the database itself.

### An ordinary UI action

When a user renames a project:

1. The renderer sends a typed command such as `RenameProject`.
2. The runtime validates the payload, actor, project revision, and policy.
3. SQLite commits the new name, record event, change notification, and command
   receipt atomically.
4. The runtime returns the receipt.
5. The renderer refreshes the affected projection.

This is conceptually the same as a web client calling an API. The transport is
local, but validation and concurrency rules still matter.

### Long-running work

When a workflow node starts an agent:

1. The runtime commits that the attempt was admitted.
2. It creates or selects the managed folder.
3. It launches the provider as an owned child process.
4. Structured provider events become durable Althar observations.
5. UI notifications update the visible projection.
6. The workflow interprets completion, failure, approval, or uncertainty.

The runtime never holds a SQLite transaction open while an agent, Git command,
test, or network call is running.

### The edge of the screen

While the person works in another app, Althar shows at the edge of the
screen: an island round the notch on a Mac that has one, otherwise its mark
in the menu bar or the system tray, with a sheet under it. A desktop with no
tray has no edge; Althar is then only in its window. Each is a page of its
own, given a port to the runtime as a window is, so it reads and answers
through the same API and holds no state the main process must keep. The
main process only places it: it finds the notch (AppKit knows it; Electron
doesn't), keeps the person's choice beside the app's icon, notes when the
system has no tray to give the mark, and, since a panel above the menu bar
isn't told when the pointer arrives while another app is active, watches the
pointer against where the island draws. Settings asks it where the edge is,
on every system, and offers a choice only where there is a notch. The island
never takes focus from what the person is typing in.

The tray's sheet is made only when it is wanted, since a page kept hidden all
day holds a process of its own and a watch on the runtime. It is made as the
pointer reaches the mark, where the system says so (a Mac's menu bar, a Windows
taskbar), and otherwise at the click. It is let go three minutes after it was
last hidden. Opened again within that time, it opens at once.

### Dictation

The composer's microphone records in the window, in memory. The first time
someone presses it, with no speech model on the machine, the composer offers
the model and its size; nothing comes down until they say so, and the
microphone is asked for first. The main process asks the system for the
microphone, reads whether the model is there from the profile's `speech/`
folder, and starts a speech utility process to bring it down and to turn
what was said into text. That process runs a native addon (sherpa-onnx), so
it is kept apart from the runtime, and stops once it has sat idle. Nothing
said leaves the machine (ADR-017).

### A page beside the conversation

A task's run, and a link in its thread, open on the conversation's
workbench, beside the thread and its composer (ADR-100). The page is not
part of the window's page. It is a `WebContentsView` the main process lays
over the window, at the place the window measures and sends each frame. It
runs in the task's own persistent partition (`persist:task-<id>`; beside
the coordinator, the project's), with no preload, sandboxed and
context-isolated, so nothing in it reaches the bridge, the runtime or what
Althar keeps.

```mermaid
flowchart LR
    Window["Window<br/>PagePanel: bar, frame, comment box"]
    Main["Main process<br/>browser/: pages, guards, devices"]
    View["WebContentsView<br/>persist:task-id, no preload"]
    Overlay["Overlay<br/>isolated world, closed shadow root"]
    Runtime["Runtime"]

    Window -- "open, place each frame, point, viewport" --> Main
    Main -- "state, keys pressed in the page" --> Window
    Main --> View
    Main -- "executeJavaScriptInIsolatedWorld" --> Overlay
    Overlay -- "element pointed at" --> Main
    Main -- "capturePage: crop, still" --> Window
    Window -- "Send: words, comments, crops" --> Runtime
    Runtime -- "tasks settled" --> Main
```

- **Its rules are the main process's** (`browser/guards.ts`):
  - **What loads.** Only `http:` and `https:` load, on navigation,
    redirect, frame and pop-up. A pop-up opens in the same view.
  - **What is sent out.** Sign-ins of Claude, GitHub, GitLab and Linear go
    to the person's browser. Downloads are refused, and offered to the
    person's browser.
  - **Permissions.** Every web permission is refused, but writing to the
    clipboard what the person copies.
- **Pointing at the page** runs an overlay script in an isolated world of
  the page. It hands back the element's selector, words, place and look,
  checked as untrusted. The main process crops the spot with `capturePage`.
  The comment is written in the window, over a picture of the page, and
  waits in the composer to go with the person's words.
- **The window's own menus and dialogs** would draw under the native view.
  While one is over the page's place, the window shows a picture of the
  page there, and the view steps aside.
- **Viewport** lays the page out at a device's size, drawn whole and
  smaller, through the DevTools protocol, with touch and a mobile browser's
  user agent for a tablet or a phone.
- **Cookies** are kept as the person chooses (Settings › Browser). The
  runtime tells the main process as tasks are done or abandoned and
  projects removed, and the main process clears their partitions where the
  person keeps cookies only that long. Their pages close then, and the
  windows hear it.
- **Pages are the main process's, not a window's.** A window that closes
  or reloads (as when the runtime restarts) leaves its pages hidden. The
  window keeps where each shows in its storage; one opened or reloaded
  after asks the main process which it still has and how each stands, and
  shows those where they were.

### Window close and application quit

Closing a window is not the same as quitting the application. On a Mac,
closing the last window leaves the runtime and its work running. On Windows
and Linux it does too where the system shows a tray (Windows' beside the
clock; on Linux, a StatusNotifierWatcher on the session bus with a tray
showing what it holds, `findTray` in `edge/edge.ts`): Althar stays there, and
the first time a notification says so, once for the profile (`quit/quit.ts`).
Where there is none, as on stock GNOME, closing the last window quits,
through the same question.

Quitting (`main.ts`, `before-quit`):

1. every quit, from the menu, ⌘Q, the edge or a window closing, is held while
   main asks the runtime what it would stop (`work`, `Host.work` in `@althar/runtime/host`):
   the leads and reviews at work as Busy counts them, the project runs still
   going, and what agents left running. With nothing at work it goes on at
   once; a runtime that doesn't answer in time is not nothing: the question
   is asked as "may stop work";
2. otherwise a window asks the person (`QuitWork` in the kit): quit anyway,
   keep working in the background where the edge keeps Althar in reach,
   round a notch or in a tray (the windows close, the runtime carries on,
   and closing the last window no longer quits until one opens again), or
   cancel. An update that waits says
   quitting installs it now. A second quit while the question is open is the
   person's yes;
3. main posts `shutdown` to the runtime;
4. the runtime closes its scope, which stops every session as Stop does: the
   turn ends, the agent's process group gets TERM, a grace period, then KILL,
   and both are recorded (`sessions/sessions.ts`, `stopProcessGroup` in
   `provider-adapters`);
5. main waits for the runtime to exit, at most 20 seconds, then kills it.

The turn a quit stopped is recorded as interrupted, and Althar carries the
task on when it opens again. What remains uncertain after a quit is still
recovery's to compare (below).

The product should never imply that work survives full application termination
unless an independent runner/daemon actually exists.

### Runtime crash

The main process may restart the runtime, but restart is not equivalent to
repeating work.

On recovery, the runtime compares:

- persisted attempt and controller identities;
- provider session identifiers;
- owned process observations;
- folder state;
- external mutation receipts;
- last committed event sequences.

An in-flight attempt becomes `reconciling`. It resumes, fails, or asks for
attention based on evidence. It does not silently start a duplicate provider or
repeat an external mutation.

## Communication model

Treat the local protocol like a private, typed API.

### Commands

A command asks the runtime to change authoritative state:

```ts
type CommandEnvelope<T> = {
  commandId: string
  commandType: string
  schemaVersion: number
  actorId: string
  deviceId: string
  aggregateId: string
  expectedRevision?: number
  issuedAt: string
  payload: T
}
```

The runtime:

- schema-validates every command;
- rejects stale `expectedRevision` values;
- uses `commandId` for idempotency;
- commits state and its receipt together;
- returns the previous receipt when a client safely retries the same command.

### Queries

Queries return projections shaped for screens. They do not expose SQL tables or
mutable domain objects directly. Every unbounded result is paginated.

Finding a task (`SearchTasks`, and the coordinator's `find_tasks`) reads a
full-text index kept in the store (SQLite's FTS5, ADR-035): one row of text a
task, holding its title; what the person asked of it, as they asked it and in
their later messages to its lead; its lead's step summaries and what it said
it built; its pull requests' numbers, its issue's key and its branches; and
the files its agents changed, as their tool calls name them. The runtime
writes a task's row in the transaction that changes one of those (`tasks/search.ts`:
the task made or renamed, a message from the person, a step's report, a pull
request, issue or new branch linked), so the files stand as of the lead's
last report; tasks made before the index get their rows in the background as
the runtime starts. Nothing reads git or a worktree to search. Each word
typed finds the words it begins, every word must be found, and results come
best first by bm25 (the title counting most), the most recently changed
first among those within a tenth of each other; in one project, or every one
not removed. Where a found task stands is read as its card's phase is, from
the store and the agents at work.

### Change notifications

Notifications tell the UI that a projection changed. They carry a resumable
cursor so a sleeping or reloaded renderer can catch up.

Do not conflate:

1. **Record events** — durable facts a user may inspect.
2. **Change notifications** — compact UI invalidation messages.
3. **Provider event capture** — diagnostic/adapter input.
4. **Exports** — a project's versioned snapshot, moved to another workspace.

They have different compatibility and retention requirements.

## Local transport

The desktop uses `MessagePort` channels: main creates each channel and hands
one end to the runtime and the other to a renderer. Main also owns an internal
API connection for `WatchAttention`; nudges, badge counts and work state no
longer use a separate untyped parent message. Main assigns the connection's
authority. Ordinary RPC payloads cannot choose their actor or device.

The runtime also exports `listenLocalApi`, `openApiSocket` and
`authenticateApiClient`. The desktop listens while it is open, unless the
person turned off Let the command line reach Althar in Settings › Work on this
computer (the `commandLine` preference): main tells the runtime once it has
read the preferences and again as the person switches it
(`runtime/localSocket.ts`). Each opening publishes
`<profile>/api/endpoint.json`: protocol, workspace, API version, address and a
fresh secret. The directory is private and the descriptor is
owner-readable/writable (0700/0600 on POSIX); the Unix socket lives in a fresh
short private temporary directory, or a random Windows named pipe. Turning it
off, or shutdown, closes its connections and removes that opening's descriptor
and socket; shut, the runtime removes a descriptor a crashed launch left. No
TCP interface is opened. The secret grants the restricted socket role, and the
desktop's listener takes no call only the person's own clients may make
(`admin`): pairing a device, adding a worker, phone access and the relay stay
in the window. A workspace's service keeps them, for its operator.

`socketPort` adapts Node sockets to `PortLike`: a four-byte big-endian length
and a versioned portable value envelope (`wire.ts`), preserving bytes and
request ids without collisions with user objects. Frames are limited to
16 KiB before authentication and 96 MiB afterwards, allowing the existing
bounded image-message payload. There are at most 32 socket connections,
32 queued messages per connection, a frame-sized receive queue, and a
128 MiB write-buffer limit. Invalid framing, UTF-8, value envelopes or RPC
metadata close the connection. Fragmented frames and the handshake-to-RPC
handoff are buffered. Pending client calls fail when the port closes.

Device attachment uses a registered Ed25519 public key. A signed challenge
binds the protocol, workspace, client device, API version, random nonce and expiry.
Challenges expire after 30 seconds, are consumed once, and are bounded to
eight per device and 512 per workspace. Attachment times out after ten seconds.
`ClientIdentities` checks current authority before each request and signals
live revocation. The same authentication helper can run over an SSH-protected
port; SSH/relay bootstrap and encryption are separate work and are not
provided by the portable framing protocol itself.

`runtime_workspaces` pins the profile owner and host device independently of
`client_devices`. `GetConnectionInfo` reports both authenticated client and
execution host. `CurrentClient` supplies actor/device provenance to command
envelopes; filesystem and process operations retain the execution device.
Registered clients are owner devices, not a membership system.

`ApiCommands` commits an admission before invoking a command carrying
`commandId`, outside any database transaction. It binds the method, canonical
decoded payload and identity, joins concurrent retries, and records encoded
success or `ApiError`. Its runtime scope survives the request's cancellation.
Admission is limited to 128 active commands per workspace and 16 per device;
completion frees capacity. A pending intent from a prior launch is marked
uncertain and never automatically executed. Receipts are retained with the
profile so an old retry cannot become a new action. Domain transaction
receipts remain the authority for atomic database mutations.

Restoring an older database can also remove receipts for external effects
that happened after that backup. A future host recovery procedure must fence
old writers and invalidate outstanding client command retries before serving
the restored workspace. Feed checkpoints detect projection divergence; they do not
make an external push or deployment transactional with SQLite.

The change log is read in logs: each project's, which holds every change of
the project, its own too, and the workspace's own, for what is of no project; a
change is on one. The snapshots a client watches from (the projects, the home,
a thread from its latest, the connection's info) carry `positions`: the workspace,
and a place in each log the client may see, the log, how many of its changes
came by then, and a random persistent checkpoint for the last of them. Clients
save the places and use `WatchFrom`, advancing each with the `Changed` events
of its log; a log that begins while they watch, a project made meanwhile,
comes from its start. A log that can't be resumed (a place ahead of it or of
no log here, missing retained history, a checkpoint mismatch, a log that moved
under the watch, or one with changes the client held no place in, whenever it
began) comes as a `SnapshotRequired` event for that log alone, with where the
watch goes on: discard what was read of it and read it again, while the other
logs stream on. Places of another workspace refuse the watch whole. Place zero has a null
checkpoint. The checkpoint detects divergent regrowth after restoring a backup
even if numbers are reused. Transient token and attention events are not
replayed; asks remain in snapshots and threads. `Watch` starts from now; the
numeric cursor orders changes inside the workspace and is never resumed from.

The CLI still starts its own runtime. A headless host, SSH bootstrap, phone,
relay and project-scoped multiplayer access remain future work
([authority decision](../decisions/foundations.md#where-the-runtime-runs-and-who-may-reach-it)).

Agents run as the person's OS user, so whatever a socket client can read, an
agent can too, and a per-launch secret doesn't tell them apart. A socket client
therefore can't give the person's word: answer a permission request or a
question, push, merge or post a review, or widen what agents may do. Those
stay with the window, and with a device paired from it.

Required properties:

- request/response correlation;
- schema and protocol version negotiation: a client says its API version as it
  connects and is refused where it doesn't match (DEV-117);
- a per-launch authentication secret for any socket, in a folder only the
  person can open;
- a role for each connection, which the runtime checks on every call;
- bounded message and stream sizes;
- cancellation;
- resumable change cursors;
- backpressure when the UI cannot consume events;
- structured errors rather than leaked stack traces;
- no listening on any network interface.

Until it attaches over the socket (DEV-128), the command-line client
(`apps/cli`) runs the runtime inside its own process. One runtime at a time may
use a profile, whichever host runs it. The runtime holds an exclusive SQLite
lock on the profile's ownership file. A second runtime fails to open the
profile before it can reconcile the first runtime's live sessions.

## Child processes and supervision

### Child process

A **child process** is another program launched by the runtime—for example
an agent, Git, or a test runner. Standard input/output (`stdio`) are byte
streams through which the runtime may send requests and receive structured
events. Agents speak ACP over `stdio`.

Bundled ACP adapters written for Node run on a Node the packaged app ships
(ADR-033), so Althar doesn't depend on a Node installed on the machine, and
its own binary never runs as Node: its `runAsNode` fuse is off. In
development they run on Electron's binary as Node (`ELECTRON_RUN_AS_NODE`).

Starting a process is easy. Owning its complete lifecycle is the hard part.

The runtime records:

- which attempt launched it;
- executable identity and version;
- operating-system process identity;
- start time;
- controller generation;
- redacted arguments and environment digest;
- provider session identity when available;
- last observed structured event.

### Process tree

A provider may launch shells, tools, language servers, or tests. Those form a
**process tree**. Stopping only the first process can leave descendants running.

On Unix-like systems, Althar uses an owned process group. On Windows it uses
a Job Object, through a keeper (`packages/provider-adapters/src/processes/keeper.ts`):
a small C# program, built at first use by the .NET Framework 4 compiler that
comes with Windows, as Node can't make a job without a native module. Althar
spawns the keeper with the command; the keeper starts it suspended, puts it in
a job that kills everything in it once the keeper has gone
(`KILL_ON_JOB_CLOSE`), lets it run and exits with its code. Everything the
command starts is in the job from its first instruction, whatever exits in
between, so the keeper running is the tree running, and killing the keeper
kills the tree; the tree also goes with Althar, as Node holds the children it
spawns in a job of its own. Unlike a process group, the tree doesn't outlive
the command: what it left running goes when it exits, where on Unix it goes
when Althar, seeing the exit, stops the group. On Windows the keeper is
spawned attached and hidden (`windowsHide`), never `detached`, and starts the
command in a new console whose window is created hidden. The console programs
the command starts share that console, even those that don't ask to be hidden,
so none opens a window; a command started with no console at all
(`CREATE_NO_WINDOW`) would have each of them open one.
The keeper also tells whether a file Althar has opened is the one beneath a
folder it is allowed in (`beneath`), walking there from the folder held open and
through no link: agents change those folders as Althar reads them, and Node
opens nothing from a held folder on Windows
(`packages/runtime/src/kit/files/openBeneath.ts`).

Cancellation is layered:

1. ask the provider to stop using its supported protocol;
2. allow a short grace period for cleanup;
3. terminate the owned process group/tree;
4. verify what actually exited;
5. persist any uncertain state.

Never kill by executable name, and never trust an old process ID without
verifying ownership; operating systems can reuse IDs.

### Supervisor

A **supervisor** is simply the component responsible for starting, observing,
restarting, and stopping another process. Electron main supervises the
Althar runtime. The runtime supervises provider/tool children.

Supervision does not mean “always restart.” Restart is correct for the runtime
after a crash; automatically rerunning an agent or deployment may duplicate an
effect. Domain reconciliation decides that separately.

### Controller generation and fencing

A run attempt can outlive the in-memory worker currently controlling it. When a
worker is replaced, Althar increments the attempt's **controller
generation**. Every later write includes the generation it belongs to; storage
rejects writes from older generations.

This is similar to optimistic concurrency on an API resource. The incrementing
number is a **fence**: it prevents a slow or disconnected old worker from
reporting success after a replacement worker has taken control.

As built (`packages/runtime/src/store/records/generations.ts`; the decision is
in [foundations](../decisions/foundations.md#only-the-current-controller-writes-to-a-run)):

- The number is `controller_generation`, on a run attempt and on a session. A
  run's first attempt and a thread's first session hold 1.
- It goes up when one is taken over. A launch takes over each run attempt an
  earlier launch left active as it reconciles: one generation up, the attempt
  now this launch's (`controller_instance_id`), and a `run_attempt.taken_over`
  fact. Resuming a stopped run makes a new run attempt one generation above
  every attempt the run had. A session that takes a thread over from the
  sessions before it starts one generation above them all.
- A run is read with its generation (`RunRow.generation`), and every move of a
  node attempt's state names it (`under`). The node attempts' module
  (`store/records/nodeAttempts.ts`) is the one place that checks: the run's
  generation is the highest any of its run attempts holds, and a move made
  under an older one fails (`StaleGeneration`) and changes nothing, its
  transaction taken back. A move that is made leaves its generation on the
  node attempt.
- A refused write is kept: a `stale_controller_write` observation with what it
  would have written, the generation it named and the one that holds. Every
  refusal goes through `refuse`: appended and synced to a file beside the
  store (`<store>.refused-writes.jsonl`) before the caller is told, since the
  store's writer is held by the transaction being taken back, then written to
  the store by a loop of its own. Only what the store has leaves the file: a
  line it won't take stays and is tried again, and a launch starts by writing
  what an earlier one left there.
- What a controller writes to its run beside an attempt's state, and each
  guard that asks whether the run is still going before a write (`going`),
  asks whether the run was taken over (`runRefuses`): then it is refused and
  kept, on the run attempt it was read at; a run that only stopped keeps
  nothing.
- What the workspace does itself, a stop, a removal, a skipped review, names
  the workspace instead of a generation and is not fenced: it is what ends or
  takes over an attempt.
- A session row is never taken over, only replaced by another row a generation
  up, so its generation records which of the thread's controllers it was, on
  its turns and processes too. A step's report is checked against it in the
  transaction that would write it (`sessionRefuses`): from a session a later
  one took the thread from, it is refused and kept. A session takes the thread
  as it connects (`external_session_id`), so a replacement whose start failed
  took nothing, and the lead it was to replace reports as before. A process no attempt or
  session owns, a probe, a judge's call, a setup, the project run by hand,
  keeps no generation.

A lease that hands an attempt to a runner, with an expiry, is not built; it
would issue the same number.

**Reconciliation** is the read-only investigation that happens before deciding
what to do next. Althar compares the database, process state, provider
session, folder, and external system rather than assuming that a timeout or
crash means nothing happened.

## In-memory versus durable state

Use a simple test:

> If losing this fact on restart could duplicate work, lose user intent, or
> make history misleading, persist it before acting on it.

Persist:

- accepted commands and chat input;
- run/node admissions and attempts;
- graph versions;
- approvals and authority grants;
- process/provider identities needed for reconciliation;
- external mutation intents and receipts;
- artifact references and evidence.

Keep ephemeral:

- open UI panels;
- transient animation state;
- replaceable caches;
- active stream buffers after their durable sequence is known.

The UI may optimistically render a requested change, but it reconciles against
the runtime's authoritative receipt.

## Source repository shape

One product repository keeps jointly changing contracts and implementations
together:

```text
apps/
  desktop/
    src/
      main/               # Electron's main process: windows, the runtime's process
      runtime/            # the runtime as the app starts it, in a utility process
      renderer/
        features/<feature>/ # routes, views, view models
        shared/             # what several features use
        data/               # the RPC client, the change feed, the cache
  cli/                    # a command-line client of the runtime
  host/                   # a persistent workspace on a Linux host
  worker/                 # an execution worker (Rust)
  report/                 # the Worker that files a problem report
  site/
packages/
  contracts/              # versioned client/runtime schemas
  documents/              # reads files for the viewer, each engine in a worker
  domain/                 # entities, commands, policies, projections
  runtime/                # composition root, the workflow, Althar's tools
  persistence-sqlite/
  provider-adapters/      # the ACP adapter, agent registry, native side channels
  connectors/             # code hosts and trackers, with their fakes
  skills/
  transport-node/         # local socket and SSH transports
  worker-protocol/        # the workspace's contract with its workers
  testing/                # how the tests run
  ui/
brand/
```

Runtime-side packages are written with Effect; `ui` never uses it
([ADR-009](../decisions/foundations.md#effect-on-the-runtime-side)).

These are package boundaries, not network services:

- `domain` imports no Electron, provider, connector, or SQLite implementation;
- adapters depend inward on domain ports and contracts;
- `runtime` composes implementations and owns side effects;
- `desktop` speaks through the control-plane contract;
- adapters and connectors keep their fakes and contract suites beside them;
- production UI primitives stay with the product until they need an independent
  release.

A private cloud repository is justified when the cloud service exists. It
shares only versioned wire contracts and deliberately exported pure policy
packages, not arbitrary desktop/runtime internals.

## Alternatives rejected

### Put everything in Electron main

This reduces packaging work but mixes window lifecycle, privileged IPC, domain
state, and long-running execution. It makes crashes and testing harder and
encourages renderer-specific APIs.

### Put everything in the renderer

This gives untrusted web content excessive authority and makes UI lifecycle the
owner of durable work.

### Install a permanent daemon immediately

A daemon can survive application quit and serve several clients, but adds
installation permissions, service management, upgrades, discovery, and support
burden before the product needs them. A background app (a login item, the
tray, a Quit that says what it stops) comes first, and ADR-048 says when a
daemon would become worth it.

### A separate runtime executable

Packaging the runtime as its own binary would let it outlive the app or serve
several clients, but a utility process already gives a separate, supervised
process. Keeping the runtime package free of Electron preserves the option,
which the headless host takes for the CLI and cloud runners.

### Split into local microservices

Independent processes for workflow, integrations, providers, and persistence
would introduce networking, version skew, distributed failure, and deployment
complexity without independent scale or team ownership.

## Architecture checks

- A renderer compromise cannot directly open SQLite, invoke a shell, read the
  keychain, or access arbitrary paths.
- Two windows cannot become competing database writers.
- Retrying one command returns the original receipt.
- Runtime restart rebuilds client projections and reconciles active work.
- Closing a window does not accidentally cancel work.
- Explicit quit explains and records interruption.
- Cancellation addresses the complete owned process tree.
- A stale controller cannot write after replacement.
- No transaction remains open during provider, Git, filesystem, or network I/O.
- The CLI can use the same versioned contract without importing runtime
  internals.
- A client on the local socket cannot answer a permission request or a
  question, even one holding the per-launch secret.

## References

- [Electron process model](https://www.electronjs.org/docs/latest/tutorial/process-model)
- [Electron security checklist](https://www.electronjs.org/docs/latest/tutorial/security)
- [Electron utility process API](https://www.electronjs.org/docs/latest/api/utility-process)
- [Electron MessagePorts](https://www.electronjs.org/docs/latest/tutorial/message-ports)
