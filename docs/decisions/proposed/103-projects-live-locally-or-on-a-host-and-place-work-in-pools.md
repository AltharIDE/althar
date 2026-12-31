# ADR-103: A project lives locally or on a host, and places its work across its pools

> The wider design remains a proposal. The shared API and host foundations below are built; the transport and language choices accepted on 16 Nov are recorded with their delivery status in [Foundations](../foundations.md#remote-connections-and-native-workers). Other proposed decisions would fold into [Foundations § Where the runtime runs, and who may reach it](../foundations.md#where-the-runtime-runs-and-who-may-reach-it).

- **Status:** Proposed
- **Date:** 2026-11-07
- **Updated:** 2026-12-30
- **Amended, 8 Dec 2026:** by [the shape](../../plans/shape.md). In Althar
  Cloud an organization's projects live in its home there, which clients
  reach through Althar Cloud's sync service; Postgres is never a project's
  authority.
  Where this proposal says otherwise, the shape holds.
- **Amended, 30 Dec 2026:** a task that runs elsewhere may use a person's own
  computer, with their word ([Attached computers](#attached-computers)). It
  replaces this proposal's rule that no remote agent drives a client's
  computer. Decided, not built.
- **Owner:** Runtime and desktop maintainers
- **Amends:** [ADR-048](../foundations.md#where-the-runtime-runs-and-who-may-reach-it),
  not replaces it: the local utility process, one writer per profile and
  separation of clients from agents stay. The headless host becomes a
  persistent service; remote project ownership need not wait for multiplayer;
  direct HTTPS/WSS works with or without a private network, SSH remains
  optional, and a relay may follow later; provider support decides which
  sign-ins a host can use.
  Also amends [ADR-003](../foundations.md#the-shell-and-the-runtime) (remote project connections),
  [ADR-028](../packaging.md#off-a-mac-windows-and-the-keyring) (headless sealing),
  [ADR-091](../folders-and-runs.md#local)
  (Local belongs to a particular computer), and
  [ADR-100](../desktop-app.md#a-web-page-beside-the-conversation)
  (forwarded previews). Except for the accepted subset recorded in Foundations,
  these remain proposed amendments.
- **Context:** Several leads, worktrees and builds exhaust the person's
  laptop. They want agents on their own VPS, controlled from Althar, with
  work continuing when that laptop sleeps. They also want to use another
  computer or a phone. This must leave the whole local app useful on its own
  and lead to managed cloud execution later.

  The questions in this task settled on project-assigned pools, automatic
  placement per task, shared hosts with separate worktrees and OS sandboxes,
  forwarded web previews, and an explicit local copy for platform testing.
  A VPS is one possible machine, never a prerequisite.

## Decision

Separate the project's workspace, its task compute and the device showing it.
The same app can show local, self-hosted and Althar-hosted projects.

| Part | Owns | Can run on |
| --- | --- | --- |
| Project workspace | Canonical state, conversations, always-on coordinator, scheduling and asks | This computer, another computer the person owns, an organization's own server, or Althar Cloud, with a workspace for each project there |
| Worker | The tasks placed on it: each task's folder, its agents, commands, builds and runs, and the push of its branch | This computer, personal remote hosts, or managed cloud hosts |
| Client | Presentation, the person's input, local editor and browser | Desktop, and later phone or web |

A workspace can also be a worker. In fully local use these parts stay on one
computer, with the utility process and MessagePorts Althar has today.
Nothing requires an account, relay or remote machine for that use.

```mermaid
flowchart TB
    subgraph Client[Desktop app on macOS, Windows or Linux]
        UI[Board and conversations]
        Native[Editor, built-in browser and local test copy]
        UI --- Native
    end
    Phone[Later: paired phone or web client]
    Relay[Later optional relay: encrypted transport]
    UI <-->|HTTPS/WSS: direct or private network| Home
    UI <-->|Optional SSH; MessagePort when local| Home
    Phone <-->|Later: direct HTTPS/WSS| Home
    UI -.-> Relay
    Phone -.-> Relay
    Relay -.-> Home
    Sync[Althar Cloud sync service: the only way to a workspace in the cloud]
    UI -.-> Sync
    Phone -.-> Sync
    Sync -.-> Home
    subgraph Authority[Project workspace: this computer, own host, or Althar Cloud with one per project]
        Home[TypeScript/Node workspace, coordinator and scheduler]
        DB[(SQLite and durable artifacts)]
        Home --> DB
    end
    Home <-->|Protobuf: leased work and results| Worker
    subgraph Pool[Project-assigned pool]
        Worker[Rust worker supervisor and execution agent]
        Worker --> Agents[Claude Code, Codex or OpenCode]
        Worker --> Work[Worktrees, builds and running services]
    end
    Work <-->|Authenticated preview forwarding| Native
    Work -. Snapshot for Run on this computer .-> Native
```

### One project authority, several clients

The workspace is the only writer of its project record. Desktop clients, CLI
clients and workers never open its SQLite file. On the person's own computer
or server, and on an organization's, its profile can hold several projects,
as now, with no database or process per project. In Althar Cloud too, an
organization's workspace holds its projects, the same runtime, and clients reach
it through Althar Cloud's sync service, never directly
([the shape](../../plans/shape.md)).
Project ids are resolved with their home, rather than treated as local paths.

Keep SQLite's exclusive lock and backups. Do not put it on a network share,
replicate a writable copy to each client, or have every worker start the
whole orchestration layer. Workers keep only their execution journal,
folder bytes and pending uploads. Several Macs see the same ordered
record through the API. Commands carry ids and expected revisions;
reconnection never blindly repeats a merge, push or other external effect.

The coordinator is always on at the workspace. Leads and the coordinator share
one pool of tools and MCP servers. Placement changes where a tool executes,
not which role is allowed to use it.

A remote workspace continues while a client sleeps, quits or updates. Reconnect
reads changes from a durable cursor, or refreshes a snapshot when that cursor
is too old, then resumes live events. Pending asks remain in their threads
and Needs you. A local workspace still depends on that computer being awake and
running; a relay or remote worker does not change that fact.

Moving a project workspace is a stopped, versioned export/import: state, artifact
manifest, repository bindings and pending inputs, with accounts rebound at
the destination. Fence and retire the old writer before enabling the new
one. No automatic migration or two-way database sync in the first slice.

### Pools and task placement

#### Worker ownership and access

Every pool has one owner, either a person or an organization. The
[existing project owner contract](../../../packages/contracts/src/workspaces/identities.ts)
already represents both kinds of owner. Use the durable person identity
for personal projects and private worker pools. Linking a cloud account
adds a login and billing relationship for managed services while retaining
the person's existing local identity. An organization has its own
ownership and billing records. Its members act through their individual
accounts with roles granted by the organization.

The workspace is the project writer and scheduler. A project and its home have
an owner scope, and projects in a workspace initially share that scope. Keep
ownership separate from the workspace ID, machine and endpoint. Moving the
workspace preserves project and pool ownership. One computer can serve a
personal workspace and attach as a client to a company workspace, one the
organization runs on its own server. The company's projects in Althar
Cloud are reached through its sync service instead. Each connection
uses the identity and grants for its own home.

A worker registration belongs to a pool. For private capacity the owner
administers its workers. For managed capacity Althar operates the
machines and allocates workers for the owner's pool. A pool grants
specific workspaces and projects access. Within a workspace, a project can use its
owner's approved pools, subject to the person's role and the project's
placement policy. Personal Linux workers enroll separately with each
workspace. One Linux user account can hold one active agent lease at a time,
including across workspaces. A shared managed pool will need an allocator that
reserves resources across workers and checks the project’s grants.

The selected project determines the owner scope before the workspace resolves
eligible pools. Check the authenticated person's permission, the project
and workspace grant, capacity, and the payer's limit before dispatch. A worker
receives credentials for the authorized project and attempt. Keep work,
secrets and artifacts within that scope. Revocation blocks new
admissions. The workspace applies the existing lease and cancellation policy
to work already admitted.

| Situation | Pool available to the project | Who pays |
| --- | --- | --- |
| Personal Pro user runs a personal project in Althar Cloud | Their personal managed pool, provided when they link their cloud account | Their personal cloud account |
| The same user runs a personal project on their own worker | Their personal private pool | They operate their machine |
| The same user opens a company project from the company workspace | A company pool approved for that project, subject to their company role | The company operates private capacity or pays for its managed capacity |

Managed admissions record the payer and cap with the project, workspace,
pool and attempt. Reuse the same reservation and receipt for delivery
retries. Membership changes affect future authorization while historic
receipts retain the payer recorded at admission. A personal plan can
include a monthly compute allowance. Allowances, prices and overage
terms remain product decisions.

Ship the personal managed path first with a default pool and a personal
budget. Keep the owner scope and grants explicit in the model so company
roles and pools can use the same placement and metering path when
collaboration ships.

#### Placement

The first worker placement contract uses a project's enrolled workers and
their connected providers and availability. The workspace reads repository
requirements from the task. Desktop uses the same eligibility rules as the
workspace and shows where the lead runs before Start. The workspace rechecks the
choice when it accepts the plan. Taking a plan back to Hold lets the person
choose its place again.

| Capability | On the home today | On an enrolled worker today |
| --- | --- | --- |
| Task shape | Worktree or existing checkout, one or several repositories, private copies | Implement lead in separate worktrees for up to eight repositories |
| Other roles | Coordinator, helpers, reviewers and pull request reviews | Helpers can join the lead’s checkout or use a separate copy on the same worker. A task's reviewer runs on its worker, beside the task's folder in a copy of what its round reads, where its agent runs there; else on the workspace. The workspace runs the coordinator, reviews after a merge and pull request reviews. |
| Execution environment | Althar-managed setup, runs, skills, configured MCP and local platform tools | The Linux worker’s installed toolchain, provider account and project setup. Built-in and selected HTTP MCP tools connect through the workspace. Selected command-based MCP tools use executables registered on the worker. Codex and Claude leads and helpers can load selected skills. |
| State and output | Task state, approvals, worktrees and managed runs | Agent messages, Git changes, managed command output, private HTTP and WebSocket previews, verified local Git copies and named files from an active checkout |
| Assignment | The task's own workspace | An available worker granted access to the project that advertises the lead's provider |

Linux workers now report their platform, architecture, usable CPU cores,
available memory and folder volume space over the authenticated lease.
The workspace offers automatic selection for an eligible project worker and
resolves that choice again at Start. The worker reserves one execution
lease. A Linux worker account takes a local lock before accepting the
checkout transfer. It checks the previous systemd unit and its process
group before admitting another run. Two workspaces with the same worker account
share this limit. A busy worker can refuse the start before the workspace sends
the checkout.
Mac and Windows worker services and requirements for specialized toolchains
still need their own platform support.

The worker must eventually describe the tools, folder shapes and
runtime safeguards it can provide. Placement can then explain the first
unmet requirement while keeping the person's choice and the workspace as the
authority for admission.

A project names the pools it may use. A pool supplies private workers or
managed capacity. Enrolled workers advertise OS, architecture, available
CPU, memory and disk, installed tools, provider/account capabilities and
reachable services. Access to repositories and secrets requires a
project-scoped grant.

Place each new task on an eligible worker across those pools. Check required
platform, repository access, credentials and capacity first; prefer prepared
source and caches, then available capacity. Reserve resources atomically at
the worker so two workspaces cannot both count the same spare memory. Limits
include host concurrency, disk reserve, per-project concurrency and any
person-set spending cap. An unavailable eligible worker leaves the task
waiting with its reason. Never spill into a pool the project isn't assigned,
or buy capacity beyond a cap, on the agent's initiative.

Keep the task's repositories and sessions together on that worker initially.
New tasks may go elsewhere when it fills. A running task stays put; load is
not a reason to duplicate it. Later handoff stops and fences the old attempt,
transfers a durable snapshot, and starts a new attempt. It is not live
migration of a process or a promise that provider sessions are portable.

**A worker checks it can run a task, and a task moves (26 Nov).** A worker's
release ships what its agents' sandbox needs (bubblewrap and ripgrep from
Codex's own package, socat built static), and adding one ends with a test run:
bubblewrap started as a run starts it and each signed-in agent started once,
which also says the models it offers there. Where newer Ubuntu keeps user
namespaces to programs AppArmor names, a root login writes one rule for the
worker's own bubblewrap; otherwise Add a worker offers one press with `sudo -n`,
or the command to copy. The worker repeats its check after each sign-in and
hourly, and reports it with its heartbeats. Placement reads it with the
project's own files: work goes only to a worker whose check finished, found its
sandbox starts and started the lead's agent there; one that hasn't checked (an
older release, or a check still running), whose sandbox can't start, whose lead's
agent isn't signed in or couldn't start there, with too little disk or no git is
greyed out with why, and refuses a run with the same words; Bun, Node, pnpm and uv it installs itself into its
own folder before a task's setup; anything else its lead installs into its own
folders, asking the person before root, and records as the project's setup for
workers. A worker task's model picker offers that worker's models only. A
running task moves between the workspace and its workers, or between workers, from
its menu, between its lead's turns: the worker sends the task's commits workspace
first (8 Dec, below), its lead starts afresh where it runs now with a handover,
and where its model isn't offered there the person picks one that is. Where
the worker can't send them, the task stays where it runs, its card saying
why. This is the handoff above, between turns rather than mid-attempt.

Pools express placement. Confidentiality also needs separate credentials,
storage and caches; unrelated customers cannot share a personal host's
trust boundary. A client's isolated pool never shares those with another
client's general pool merely because both belong to the same person.

### Local, runs, files and the editor

The first Desktop copy action downloads the workspace’s verified Git bundle for
each task repository. The worker returns its commit, working files and
staged files under one checkpoint. The workspace verifies all three before
packaging them and keeps its own staging area separate. Desktop verifies
each digest and keeps the copy in its own folder. If the worker cannot checkpoint, the
person can deliberately choose the workspace’s current mirror.

**Local keeps its meaning:** the person's existing checkout on a named
computer, with its simulators and services. It pins execution to that
computer. A clone on a VPS is a host checkout, never silently that Local
checkout. ADR-091's one-task checkout lock and refusal to stash, reset or
overwrite the person's changes remain. Automatic placement uses separate
worktrees by default.

**Run on this computer** makes a separate local test worktree from an
immutable task snapshot. Include its repository commits, unpushed objects,
staged and unstaged changes, deletions and ordinary untracked source. Record
the base, manifest and digest for every repository. Quiesce writers or take
a filesystem snapshot; detect changes and retry where that is unavailable.
Do not offer the copy if a consistent capture cannot be established.
Ignored dependencies, build products and secrets are not copied implicitly.
Run the setup recorded for this OS; obtain local env files and signing
identities on this computer. Setup records and prepared caches are qualified
by OS, architecture and inputs, not replayed across platforms blindly.

Results name the snapshot they tested. Remote work can continue. Updating
the test copy is explicit and never overwrites local edits; sending edits
back is a deliberate patch with a base and conflict handling. No continuous
two-way checkout mirror. Automated macOS or Windows checks use an enrolled
worker of that platform, or a computer attached to the task
([Attached computers](#attached-computers)); missing checks stay unverified.

`run_project` starts and supervises a service on the folder's worker.
Run's list names its place and opens a preview through an authenticated
tunnel. Forward HTTP, WebSockets, hot reload and the run's related API ports;
manage reconnects, origin mapping and cookies without exposing a public
worker port. An unauthenticated local process must not gain access through
a guessed forwarded address. Run data identifies host, task and attempt,
not just `localhost:3000`.

ADR-100's isolated browser still renders on the client. Its schemes,
permissions, downloads and sign-in handling stay. Client comments carry the
logical run URL and snapshot back to the task. A worker can capture its
own page headlessly at 1× without a connected client; the picture becomes
an artifact. This does not share the client's browser cookies or the
agent's browser session. Streamed remote browsers and native desktops come
later if needed.

Diffs and source reads execute where the folder lives. Replace bare paths
with host/workspace ids plus relative paths. Artifacts and attachments use
bounded, resumable transfers with hashes, permission checks and retention;
the workspace keeps their durable manifest and required bytes before calling a
result complete. Local file grants do not become remote path grants.
Uploads reject traversal and escaping links, retain existing size limits,
and make executable content inert until explicitly used. Offline clients
see cached data labelled as such.

**Open in VS Code** uses Remote-SSH for a remote folder; the local test
copy opens locally. Other editors use their supported remote integration
or the local copy. The runtime returns a folder reference; the client
validates it and constructs the editor action rather than executing a URL
or shell command supplied by a worker.

### Attached computers

> Decided on 30 December 2026, not built.

A task that runs in the cloud or on a server sometimes needs what only the
person's own computer has: Xcode and a simulator, a phone on USB, a service
on their network. The task stays where it is, and its agent may also run
commands on that one computer. Claude Code's cloud sessions do the same with
a folder the person shares.

This differs from its two neighbours. A **worker** owns the tasks placed on
it. **Run on this computer** is the person testing a copy themselves. An
attached computer owns nothing: the task, its record and its branch stay with
the task's worker and the workspace.

**The person's word, twice.** It is off until both are given:

1. **On the computer,** its person says in Althar's own window there which
   folders tasks from elsewhere may ask for. None is offered to start with,
   and never the home folder, a hidden folder in it or Althar's own profile.
2. **For the task,** the agent asks, saying what it needs the computer for.
   The card names the computer, the folder and what is allowed, and says that
   what the agent reads there leaves the computer. To begin with it is
   answered in Althar's own window on that computer, so the computer never
   takes the workspace's word that the person agreed. Nothing else answers it:
   not another agent, the coordinator, a socket or a service account. The person must own both the task and the computer: a
   teammate's task can't ask for it.

A grant is for one task, one computer and one folder. It ends with the task,
when the person disconnects it, or when either side is revoked. It is never
given for a whole project.

**What the agent gets.** Althar's own tools to run a command and to read and
write files there, offered only once the grant is given. Each call names the
computer, so an agent's ordinary shell never moves to it by accident. The
thread shows where each command ran.

**Where it works.** In a worktree Althar makes in that folder, brought to the
task's state as Run on this computer's snapshot is. Changes made there come
back as a patch, by the same rules. The person's own checkout is a separate
choice on the card, and keeps
[Local](../folders-and-runs.md#local)'s rules: one task at a time, and
nothing of theirs stashed, reset or overwritten.

**The computer keeps the boundary.** The agent may be steered by an untrusted
repository or web page, so the computer trusts neither it nor the workspace:

- It checks each command against the grant it keeps itself. A workspace can't
  widen a grant.
- Commands run in the OS sandbox, writing only the worktree, its temp folder
  and tool caches made for it. Keys, sign-ins and agents' own accounts stay
  unreadable. Where no sandbox holds, the computer can't be attached.
- The commands that start outside the sandbox for a task on a Mac
  ([its sandbox](../../architecture/03-agent-runtime-and-auth.md)), `open`,
  `osascript`, `docker` and the project's own scripts among them, don't here.
- **Xcode and simulators are allowed on their own line of the card.** They
  can't run inside the sandbox, and a build runs the repository's own scripts,
  so allowing them lets the task's code act as the person on that computer.
  The card says so. Before this ships, weigh a macOS user of its own, or a
  virtual machine, to hold it.
- The [irreversible list](../what-agents-may-do.md#what-asks) and the project's
  rules hold there as anywhere.
- The keychain gap in
  [the sandbox](../what-agents-may-do.md#the-sandbox-is-the-boundary) is closed
  first: on an attached computer it would be open to a remote task.

**Its connection.** The computer dials out to the workspace, so it opens no
port. It uses the worker protocol's enrollment, keys, journal and replay, with
a role of its own that can hold no task, and carries none of the person's
word. The worker is Linux's today, so this needs its command and file parts on
a Mac.

**When it goes away.** A laptop sleeps, closes or loses its network. The task
goes on with what doesn't need it, and says what waits. A command under way is
shown as unconfirmed until the computer says how it ended, and is never run
again by itself. A worker keeps its runs however long its workspace is away;
an attached computer doesn't, and after a bounded time stops what the task
started there. A computer coming back can wake a task that waits for it.

**Stopping it.** Disconnect, on the computer or on the task, refuses new
commands at once and stops the process trees the task started. The worktree
stays until what is in it has come back or the person removes it. The computer
and the task each keep a log of what ran, when and under which grant.

**First:** commands and files, in one folder, on a Mac, for a task on a worker
or a server. **Not in it:** the screen, the person's browser and its sign-ins,
their MCP servers, and a computer shared by an organization's members.

**Left open:**

- how long a grant lasts while its task sleeps;
- whether an organization may refuse attached computers for its projects;
- approving from another device, such as a phone, with a signature the
  computer checks itself, by
  [ADR-119](119-a-phone-answers-and-approves-by-signing-one-use-challenges.md)'s
  challenges;
- what the feature is called on screen, for the glossary.

### Connections and the person's word

Connect directly to a reachable workspace with HTTPS for pairing and connection
management, and WSS for commands, replies and streamed events. Carry the
shared versioned client API with bounded messages and backpressure; do not
create a second set of task or permission semantics. Local MessagePorts and
private sockets remain. Support Tailscale or another private network as a
route, and direct HTTPS with valid server identity without a VPN. Network
membership never authenticates a person or authorizes an approval.

SSH is an optional setup or connection route, not a prerequisite for normal
paired connections. Respect SSH config, pinned host keys and the person's
normal authentication, including proxy/jump configuration. The existing
SSH adapter uses system OpenSSH key/agent authentication without password
prompts. Installing a versioned, signed bundle, checking prerequisites and
starting a supervised user service remain separate setup work. Use systemd
with linger where needed so logging out does not stop it, and state which
setup step needs administrative access. A private-network route or SSH
tunnel need not expose a public API port.

The existing SSH path carries bounded, framed Effect RPC through the
private socket, adapted to `PortLike`; a native MessagePort cannot be sent
across a network. Authenticate before attaching any API or opening
preview/file channels. Never tunnel `ToolServer` as the client API. An SSH
login reaches the host; it is not proof of the person's own input.

Do not build a relay in the next slice. A later Connect service can provide
an outbound relay with end-to-end authenticated encryption between paired
endpoints. It holds routing and service entitlements, not project content
or approval authority. Local and direct connections remain independent of
an Althar account. Relay accounts can provide discovery without becoming
the keys that sign person commands. Phone and web access need not wait for
a relay, but their pairing, protected keys, origin trust and recovery need
review before shipping.

Each client has a revocable identity; record actor and device per command.
Bootstrap pairing is confirmed by a trusted owner client through an
expiring, single-use challenge, pinned to the home identity. Review the
initial owner enrollment and recovery path before release. Its private
device key stays on the client, outside host folders and agents' readable
files. The workspace verifies a connection challenge, command id and replay
protection. Several paired
devices can connect; revoking one stops its streams and future commands.
CLI/socket callers and worker tokens cannot claim to be a paired person.
If a client cannot protect its key from agents on its own computer, it has
socket authority until it can; calling its key paired is not a boundary.
Pairing authenticates a device, not physical human intent for every action.
The trusted approval path must preserve that distinction.

For direct HTTPS permission answers, the paired connection can request a
one-use confirmation for a specific open ask. The workspace presents the exact
decision on its own HTTPS origin and requires a WebAuthn assertion with
user verification from a security key linked to that device. An enrollment
produces a public key for the administrator to verify and install. It grants
authority only after the workspace reads its administrator-owned key list. The
device keeps socket authority throughout. The workspace checks revocation and the
open request again before applying the decision, and records the actor and
device with its receipt.

ADR-081/086's rule stays: fresh words from the window or a paired device,
or an authorized errand, supply the person's word in the turn they start.
Bind that provenance at authenticated ingress, not from a `byPerson` field
supplied by an agent. The workspace rechecks it, current state and cancellation
when an irreversible action is actually dispatched. Permission answers and
changes that loosen rules keep their existing person-only checks. Remote
execution creates no new approval category; permissive defaults and the
person's Never rules stay.

### Worker protocol, failure and recovery

Build the worker supervisor and small sandbox execution agent in Rust;
keep the existing TypeScript/Node workspace and scheduler. Define their separate
worker protocol in Protobuf, generating TypeScript and Rust bindings from
one versioned schema. gRPC is the initial transport candidate to validate
across the real boundary, including authentication, cancellation,
backpressure, reconnect and compatible upgrades. Do not convert the client
API to Protobuf just because the worker uses it. The worker can invoke
provider adapters and toolchains that still require Node; do not duplicate
the workspace runtime or claim the execution environment is Node-free.

Enrollment grants a worker identity scoped to its home and assigned work,
never person authority. Negotiate versions and capabilities before
admitting work. A decoded Protobuf message still needs bounds, semantic
validation and authorization. Pin generators/toolchains, verify generated
binding drift and test old/new peers before requiring a protocol feature.

The workspace issues an attempt id, controller generation, lease and fencing
token. The worker journals accepted commands and ordered events before
acknowledging them. Heartbeats renew the lease; reconnect resends unacknowledged
events by sequence. Tool requests to the home carry the session, project,
attempt and token. The workspace enforces their tool role and current lease;
the worker's loopback MCP gateway exposes only that session's tools.

Keep worker connection and enrollment separate from that execution
protocol. The personal-host diagnostic dials a reachable workspace and verifies
its certificate with mutual TLS. An operator-provisioned relay carries
the same encrypted connection over two outbound WSS links, and the workspace
can keep its worker port on loopback. Reuse that transport for the
desktop workspace and eventual managed workers. The Protobuf execution
messages, capability negotiation, journal and replay rules apply to each
route. See the [outbound worker relay guide](../../../packages/worker-protocol/README.md#outbound-worker-relay).
Verify both application identities and their grants across the gateway.
Bind a managed worker credential to its allocation, workspace and expiry, then
bind each start to the workspace-issued project, attempt, fence and execution
lease. Document the gateway's visibility into routed worker messages and
the separate storage used for scoped data transfers. A cloud account can
buy capacity. The workspace authorizes work and mediated actions, and the person
authorizes protected approvals.

A client disconnect does not end a task. Losing the worker's connection to
the home is different: after its bounded lease grace, it stops starting
work and stops owned processes, retaining source, logs and results for
reconciliation. It cannot approve its own ask while disconnected. The workspace
does not launch a replacement solely because a heartbeat expired: expiry
cannot prove an old process or external effect stopped. Stale results are
observations until reconciled, never current authority. Fence database
writes and mediated actions, and report unconfirmed external effects
without claiming exactly-once execution.

The workspace's own store already fences so, without a lease: a run attempt's
controller generation goes up when a launch takes it over or a resume makes the
next, a node attempt's move under an older one is refused in one place, and the
refused write is kept as an observation
([foundations](../foundations.md#only-the-current-controller-writes-to-a-run)).
A lease to a runner issues that same generation, with an expiry beside it; it
adds the mediated actions and the worker's side, not a second number.

Stopping a task cancels its attempts and complete process trees, including
runs and setup. An unreachable worker shows cancellation as unconfirmed.
After a host restart, reconcile the journal, process ownership, folder
and provider resume support before resuming. Retain unpushed work and
uploaded snapshots; neither a dead worker nor expired capacity means a
task is disposable. Loss of the only disk still loses unsnapshotted work.

### Sign-ins, secrets, MCP servers and skills

Host capabilities include Claude Code, Codex and OpenCode independently.
Sign in on the execution host using the provider's supported device flow
or browser flow with the callback forwarded there; otherwise offer its
documented terminal login over SSH. Never ship a laptop's vendor cache.
Validate subscription use on a personal headless host provider by provider.
Replace ADR-048's blanket refusal of remote subscriptions with that support
matrix. Managed cloud uses supported remote grants; a subscription is not
advertised there until its supported flow and terms are verified. A host
without a usable account is ineligible for that agent, not secretly on a
different paid API account.

Sign-in status and plan usage are read on the host holding that account,
including ADR-062's narrow usage-read exception. Send normalized limits and
freshness to the home, not tokens. Account admission and exhaustion track the
same provider principal across hosts, so a pool cannot multiply its apparent
allowance. Revocation invalidates future grants and affected sessions.

The desktop keeps safeStorage and its keyring. A headless host supplies a
different `Secrets` implementation: authenticated encryption of secret
files, with a generated master key delivered by the service manager from a
separate, tightly permissioned credential location. Use OS-sealed credentials
where available; never depend on an interactive desktop keyring or fall
back to plaintext secret values. Backup and recovery keep the key separate
from ciphertext. Automatic restart requires an available unsealing key;
passphrase-only sealing instead requires an unlock after reboot. Encryption
protects copied secret files only while the key stays separate, not a
compromised host administrator or a disk copy containing both. Keep agent
users away from the workspace profile, pairing keys and secret store.

Give workers project- and attempt-bound credentials over the authenticated
channel only where execution needs them. A worker's approved `gh`, `glab`
and SSH sign-ins can be the person's own, as ADR-097 permits. Prefer scoped
host grants; keep host keys pinned. Do not depend on forwarding the client's
SSH agent to keep work going when it sleeps. ADR-073's Flatpak bridge stays
on the device where git runs; it does not make that device a remote Git
credential service. Git guards and the person's-word checks still apply.

Build on #684's MCP/skills inventory, role choices and reversible sync,
not a second discovery system. Publish portable configuration and skill
content by digest to enrolled hosts; rebuild links and run projections
there. A symlink to a laptop folder is not a remote skill. Preserve local
hand edits and record precisely what Althar installed. Bind env references
to secrets on the target; never copy raw agent config files or embedded
credentials. Stdio servers need host-installed commands; `localhost` URLs
refer to that host. Mac-only servers stay unavailable to remote work until
an explicit service/worker capability exists. Name a missing capability
instead of silently dropping the person's tools.

### Isolation, updates and operations

Personal persistent hosts share installed toolchains and caches, with a
worktree and the supported OS sandbox per task. Probe Linux namespaces,
bubblewrap and other agent prerequisites by running them, not finding a
binary. Preserve ADR-071's guarantees only where they hold; otherwise use
ADR-097's existing trusted-host behavior and state it accurately. Separate
the supervisor/profile from agent processes with OS identities and scoped
IPC. A command reader or bearer token readable by those processes is not
that boundary.

Managed cloud needs an isolated task environment and a tenant boundary:
each organization's workspace runs on its own, and agents' tasks run in
sandboxes of their own. How Althar Cloud provides them is its own choice. Cache prepared
images and dependencies, restore snapshots and add credentials after
restoration.
Measure warm/cold allocation to first usable command and first useful agent
response, p50/p95, queue time, idle memory and active process-tree memory.
Include repository setup, caches, toolchains, provider startup and
authentication. Report the workspace, supervisor and guest process costs
separately. Do not infer task startup speed from VM boot or Rust alone.

Client, workspace and worker exchange protocol versions, build versions and
capabilities before use. Refuse incompatible commands with a route to
update; a stale client must not make a workspace migrate or downgrade its store.
The app manages signed host updates, backups and rollback of binaries.
The first standalone host checks/downloads/verifies automatically and applies
explicitly by default. Optional automatic activation happens on the next
service start before work begins, only for compatible releases. Explicit
maintenance stops agents; finish active work first. Idle-time application
needs a real admission/drain barrier and is not implemented. Schema rollback
may restore a snapshot only during storage-only preparation; after an
incompatible runtime may have acted, keep data and require a corrected
release. Installing a new desktop alone does not restart a remote workspace.
Roll out compatible workers before requiring their features.
The native worker needs its own signed artifact, version/capability checks
and process-ownership proof before updates may replace it. Reuse the host
release trust and recovery rules; the existing Node host updater does not
already provide a Rust worker rollout or an admission/drain barrier.

Keep structured logs on both sides with workspace, host, task, attempt, command
and event ids. Show connection loss, queue reason, last heartbeat, version,
disk pressure and failed setup where the person can act on them. Bound and
rotate logs, redact secrets, and export diagnostics deliberately. Headless
hosts send no desktop analytics or crash reports (ADR-036/048); operational
health and any managed-service metering are separate from product analytics.

### Local, Connect, Hosted and cloud workers

The proposed first paid product is **managed worker capacity for an
existing workspace**. A desktop workspace or a personally hosted workspace offers
**Run in cloud** for an eligible new task. Sustained capacity pressure can
surface that action when a task is likely to wait. The first release asks
the person to confirm placement and spend, and keeps running attempts on
their current worker.
Account linking enables allocation, a spending limit and a usage receipt
for the cloud run. Leave prices and plans open. Track compute separately
from model usage.

The cloud service provisions and retires an isolated runner, issues its
short-lived credential, connects it to the home and meters its compute.
The workspace owns scheduling, approval policy, conversations, project state
and the final task record. Give the runner the chosen source snapshot and only the
credentials and artifact access that attempt needs. Authorize each transfer
separately. Scope retention and cleanup to the attempt so a worker can be
retired after preserving its result. A desktop workspace still needs to be
awake to coordinate and respond to asks. If it goes offline, the worker
follows the bounded lease and reconciliation rules, and the workspace can pick
up retained results when it returns.

The proposed second paid product is **hosting a workspace**. In Althar Cloud an
organization's projects, or a person's own, live in a workspace there, the same
runtime, which keeps their coordinators and records available when the
person's devices are offline. Clients reach it through Althar Cloud's sync service, never
directly. Moving a project there and back, recovery and export belong to
that product.

Keep these independent: local/self-hosted single-player; optional **Connect**
relay access to running workspaces; **Hosted** for projects in Althar Cloud,
each with its own home; cloud workers as optional compute; and multiplayer
collaboration. This is a technical service boundary, not a relay pricing
decision. Direct use and managed hosting do not require a relay. Hosting
does not imply unlimited agent compute, model usage or artifacts. Service
entitlements cannot change who owns a local record, grant person authority
or force a self-hosted project through the relay.

A hosted project keeps one writer, its own home, isolated from other
projects and using the same runtime and SQLite, whether one person works in
it or an organization does. Backups and failover must fence the old writer
before a replacement opens it. Postgres holds only Althar Cloud's accounts,
organizations, access and billing, never a project's record: this replaces
the multiplayer Postgres authority doc 07 once proposed
([the shape](../../plans/shape.md)). How the cloud runs its workspaces is its
own. A pool's own provider bill stays with its owner.

## What changes, by package

Paths below are the existing seams to change, not features implemented here.
New hosts and protocols named here still have to be built.

| Package/app | Change and starting files |
| --- | --- |
| `apps/host` | Existing plain Node workspace, service lifecycle, secrets and signed updates. Add direct HTTPS/WSS and reviewed enrollment without moving project authority into a worker. Keep Electron imports out of the runtime. |
| Native worker and worker protocol (new; paths to choose in the first slice) | Rust supervisor and sandbox execution agent, canonical Protobuf schemas and generated TypeScript/Rust bindings. Build the authenticated execution/journal/recovery boundary, not another workspace. Pin toolchains and add language-specific CI before shipping. |
| `packages/transport-node` | Existing bounded socket/SSH clients; add the Node side of direct HTTPS/WSS while keeping authority, version and checked-feed rules shared with other client transports. |
| `apps/desktop` main/preload | Route local and remote connections in [`main.ts`](../../../apps/desktop/src/main/main.ts), `startRuntime` and `connect`; keep local supervision. Implement pairing, tunnels and client-side file/editor grants. Split native actions out of [`runtime.ts`](../../../apps/desktop/src/runtime/runtime.ts); route forwarded runs through [`browser/pages.ts`](../../../apps/desktop/src/main/browser/pages.ts). |
| `apps/desktop` renderer | Workspace-aware clients and caches in [`data/client.ts`](../../../apps/desktop/src/renderer/data/client.ts); host/pool setup, connection state, run location and local test copies. Never resolve a remote path with the client's filesystem. |
| `apps/cli` | [`main.ts`](../../../apps/cli/src/main.ts) attaches through the API (DEV-128), locally or remotely. An attached CLI is not the person's paired device merely because SSH authenticated it. |
| `packages/contracts` | [`transport.ts`](../../../packages/contracts/src/protocol/transport.ts), [`api.ts`](../../../packages/contracts/src/protocol/api.ts) and [`files.ts`](../../../packages/contracts/src/messages/files.ts): version handshake, authenticated connection roles, home/workspace references, durable cursors, file transfers and previews. Keep worker control separate from person commands. |
| `packages/domain` | Host, pool, placement, attempt/lease and snapshot identities, states and commands in [`src`](../../../packages/domain/src). Keep project authority distinct from folder location. |
| `packages/persistence-sqlite` | Migrations from [`schema.sql`](../../../packages/persistence-sqlite/schema.sql) for pool assignments, host locations, leases, acknowledgements and snapshots. Keep [`database.ts`](../../../packages/persistence-sqlite/src/database/database.ts)'s exclusive lock. |
| `packages/runtime` control | [`src/runtime.ts`](../../../packages/runtime/src/runtime.ts), [`config.ts`](../../../packages/runtime/src/store/instance/config.ts), [`api/api.ts`](../../../packages/runtime/src/api/api.ts), [`instance.ts`](../../../packages/runtime/src/store/instance/instance.ts) and [`toolServer.ts`](../../../packages/runtime/src/agents/tools/toolServer.ts): host services, actor provenance, placement, fenced worker dispatch and result reconciliation. The current tool server is loopback HTTP with per-session role tokens, not a remote UI endpoint. |
| `packages/runtime` execution/files | [`projects/projects.ts`](../../../packages/runtime/src/workspace/projects/projects.ts), [`local.ts`](../../../packages/runtime/src/workspace/worktrees/local.ts), [`sessions/sessions.ts`](../../../packages/runtime/src/sessions/sessions.ts), [`runs.ts`](../../../packages/runtime/src/workflow/runs/runs.ts), [`launches/launches.ts`](../../../packages/runtime/src/workspace/launches/launches.ts), [`projects/folders.ts`](../../../packages/runtime/src/workspace/projects/folders.ts), [`diffs.ts`](../../../packages/runtime/src/workspace/worktrees/diffs.ts), [`sentFiles.ts`](../../../packages/runtime/src/sessions/input/sentFiles.ts) and [`artifacts/artifacts.ts`](../../../packages/runtime/src/store/artifacts/artifacts.ts): move filesystem/process operations behind host-qualified execution and transfer interfaces. Today they assume local paths and processes. |
| `packages/provider-adapters`, `packages/skills` | [`agentConnection.ts`](../../../packages/provider-adapters/src/connection/agentConnection.ts) and [`projection.ts`](../../../packages/skills/src/runs/projection.ts): run ACP beside the agent, host capability probes, supported headless auth and portable skill projection. Extend #684's `agentTools.ts`, `mcpSync.ts`, `skillSync.ts` and `agentServers.ts` when it lands; those files are still on its branch at this writing. |
| Managed services | First, account linking, an outbound execution gateway, isolated worker allocation, bounded artifact transfer and metering. Later, a managed workspace for each hosted project, which clients reach through Althar Cloud's sync service, and the optional client relay. Preserve workspace and person authority across all three. |

The desktop host waits for the first screen before connector fetches,
seals through main, and asks main to draw screenshots. The headless host must
replace those dependencies or it will still depend on an open window.
Native attention now uses the shared typed API; pending asks remain durable
in the workspace rather than depending on notification delivery.
The CLI's present in-process layer uses `Secrets.none`; it is not a complete
remote host just by exposing a socket.

## Delivery phases and proof

**Foundation implemented, 14 Nov 2026:** the shared versioned API now has
persistent home/client identity, signed device attachment and revocation,
an opt-in private local socket, durable command admission/results, checked
home/cursor/checkpoint reconnect and typed native attention. See
[architecture 02](../../architecture/02-desktop-runtime.md#local-transport)
for the contracts and limits. This does not accept the rest of this proposal
or complete a usable remote project: SSH bootstrap, protected client keys,
remote files/previews, provider validation, pools and workers remain ahead.
Registered devices currently act for one profile owner; they are not a
multiplayer permission model. Pricing and entitlements remain separate.

**Host service foundation implemented, 15 Nov 2026:** [`apps/host`](../../../apps/host/README.md) now supplies a persistent Node workspace, versioned private API, separate-key authenticated encryption, health, restart/signal cleanup and a systemd user service with delivered credentials. Signed portable Linux releases and managed updates include independent supervision, verified staging, explicit application by default, optional compatible next-start activation and phase-aware database/code recovery. This is a trusted single-user process, with co-located agents rather than isolated workers. Production signing-key provisioning/publication, actual VPS/systemd reboot validation, provider headless login/refresh, protected client enrollment, SSH bootstrap and remote files/previews remain work before a usable remote project ships. No pools, worker leases, relay or multiplayer authorization are implied.

**SSH attachment implemented, 15 Nov 2026:** the host's `connect-stdio`
bridge and CLI attach through the private socket or system OpenSSH with
socket authority, expected home/API checks and checked feed positions.
[Desktop SSH attachment #982](https://github.com/AltharIDE/althar/pull/982)
merged on 17 Nov with socket authority.

**Connection-only direct access implemented, 16 Nov 2026:** opt-in HTTPS/WSS,
operator-issued five-minute invitations, encrypted desktop keys, paired-device
reconnect and immediate revocation now use the shared API. The first desktop
path retains socket authority: it cannot approve permissions, enroll trusted
approval devices or use desktop-local files/previews. A pin in the operator's
code authenticates a private TLS endpoint; changing the TLS key needs pairing
again. Invitations end on restart, while registrations remain durable. Host
setup/certificate provisioning, protected approvals and real provider/VPS
validation remain release work.

**Native worker diagnostic:** [the Protobuf foundation](https://github.com/AltharIDE/althar/pull/1026)
merged on 18 Nov. The opt-in Linux workspace listener authenticates a worker
using mutual TLS and a durable enrollment. The workspace can issue a single
fenced start grant for a fixed diagnostic. The worker journals the start
and result, and the workspace persists a replayed result or records an unknown
outcome after an interrupted attempt. The
[operator guide](../../../apps/host/README.md#native-worker-diagnostic)
covers certificate and journal setup.

**Workers added from the window, 23 Nov 2026:** a personal worker is added from Settings › Computers over SSH or with a one-time code; the workspace is its own certificate authority, signs the worker's own key and opens its worker port on demand; the worker runs from the signed release as a systemd user service that updates itself, offers its agents for any project the workspace grants, and says which are signed in. Projects are granted in the window. [Foundations](../foundations.md#remote-connections-and-native-workers) records the trust model; [the host README](../../../apps/host/README.md#add-a-worker) how it runs.

**Workers update when asked, 28 Nov 2026:** the window offers a worker's update against the newest worker release, in Settings › Computers and under the bar's Updates glyph. The workspace asks a worker that says it can (`AgentWorkerUpdate`, between runs, kept across its streams until it is idle or connects); the worker runs the updater its timer runs, in a unit of its own, and says how it ended (`AgentWorkerUpdateState`), or comes back on its new release. [Packaging](../packaging.md#every-update-under-one-glyph) records how the window shows it.

**A task on a worker works as one here does, 29 Nov 2026:** a worker that starts agents beside its run's own keeps a task's folder open while anything of the task uses it: its lead and helpers, each beside the run's own idle agent, and the commands the person runs there. Run opens the folder as the lead's start would, setup and all, and runs until it is stopped, whether or not the lead does; a lead started meanwhile joins that folder instead of waiting for it. The folder's work comes back every few seconds while it is open and once more as it closes, after the last of them ends, so diffs and files read on the home are the worker's. With nothing open there, a task's files and a copy of it come from the workspace's copy, which then holds all of its work, unless the worker dropped out first, which is said. Commands and helpers find the tools the task's setup installed, as its lead does. A canvas on a worker task works as one here does: `canvas_get` puts the version in the lead's folder there too (`AgentFilePut`, beneath the checkout's `.althar` folder only), with the `.gitignore` that keeps it out of the lead's commits, and the worker sends `.althar/canvases/` workspace with its checkpoints all the same, so `canvas_publish` publishes it in one call. A checkpoint takes whatever the workspace ignores as the worker has it, and lands whole or not at all; one that still can't land never refuses the lead's tools: the thread says why, once, and they act on the workspace's copy as it was. What still holds on an older release: one task at a time, eight commands at once, no terminals.

**Tasks run side by side on a worker, and its folders outlive the workspace's absence, 29 Nov 2026:** a worker of this release runs as many tasks at once as its home starts there. Each run holds a record of its own on the worker's login, rather than one reservation for all of it, and the worker keeps one stream waiting beside those at work, so a start goes to the waiting one, or to the next as the worker opens it; a lead never waits for a worker busy with other tasks, and the workspace's ledger keeps a run for each folder rather than one for each worker. A task's folder there opens with no agent of its own (`AgentRunStart.provider_id` empty, `keep`): its leads, helpers, commands and terminals start beside it, as many at once as the worker has room for. When the workspace's stream for it ends, a restart or a connection that drops, the worker stops what ran in it, as a workspace's own runs stop with it, and keeps the folder going for up to a week, its lease its own, naming it in each hello (`detached_runs`). The workspace keeps what taking it up again needs in its worker ledger, as each sync leaves it; once the worker is back, a waiting stream takes it up (`AgentRunResume`), the folder's work comes back at once, and it stays open ten minutes for the lead or a command to join as it was, setup, builds and all. One the workspace doesn't want any more is reconciled, and one the worker stopped keeping first is said behind. A worker task's terminal opens in its folder there: the person's shell in a pseudo-terminal of the worker's, held by the run's lease like any command, its size, what is typed and what runs in front of it going to and from the workspace's terminal as a local one's do. The canvases above a task's several repositories go to the worker as its folder opens and come back with its checkpoints, file by file (`file_list`, and reads and writes at a set's own folder), so `canvas_get` and `canvas_publish` work there as for one repository.

**A worker runs as many tasks as its own number, 30 Nov 2026:** the workspace's scheduler (`busy.ts`) follows the worker. Each worker has its own Agents at once in Settings › Computers, the person's number or a default from its own cores and memory by the formula this computer's comes from (it now says all the memory its runs may use, `total_memory_mib`; an older one's default is worked out from what is free). A task placed there waits only while as many other tasks have agents at work there as that number, or while the worker updates: never for a folder it keeps open for a task done, kept, stopped or abandoned. So capacity adds up: this computer's number plus each worker's. The window shows a worker as itself, how busy it is against its number ("2 of 3 at work"), and every task at work there, never as one task ([scheduling](../scheduling.md#on-the-workspaces-workers)). The desktop workspace also takes up and reconciles the runs a worker kept through a restart or a dropped connection, as the Linux host does, so one the workspace no longer wants stops holding the worker.

What still holds, each for a reason: a worker not connected takes nothing; an older release runs one task at a time, eight commands at once and no terminal, and says so with the update that changes it; what ran in a folder stops when its home goes, as a workspace's own runs do, while the folder itself and all of its work stay; a folder kept for a workspace that hasn't come back in a week stops, and its work since its last checkpoint goes with it, as the workspace's copy then says; and the worker's own restart, an update say, stops its runs, their folders kept until the workspace reconciles them.

**A worker that can't reach its home says why, 29 Nov 2026:** a worker calls its home on the addresses the workspace gave it, so only the worker can say which it reaches. Its release's `reach` command tries each on the workspace's worker port and says what came back, with its own network and whether it is on Tailscale; the window runs it over SSH (`worker-reach`). Adding a worker over SSH now ends with its connection: one that hasn't connected shortly after its check is asked why, and the step fails there with the likelier fix first, rather than ending done. The workspace keeps when each worker was last connected, so Computers tells a worker that never connected from one gone offline, and since when, and opens one that isn't connected on what it found. A code's `join` that reaches no address names each one and what to do, on the machine. A lead waiting on a worker that stays away gives up saying so, and where to look. The account-backed relay stays out of this.

**A worker's git is the task's own copy, and its work comes back as git commits, 8 Dec 2026:** as T3 Code and Orca keep a remote task's worktree where it runs, a task on a worker keeps its work in the worker's checkout. Before the workspace ships, merges or pushes such a task, settles a conflict round on it, moves it, or ends its turn where the project pushes by itself, the worker sends the commits the workspace hasn't as a git bundle over its own connection (`git bundle create HEAD ^<what the workspace has>`, base64 between two lines, so any terminal between carries it), and the workspace fetches from that bundle into its worktree. Nothing goes to the code host on the way: the branch the pull request follows goes up from the workspace's copy after what holds it (Held for Ship, the person's word, a fork's own source), as a task's here does, so work the person hasn't let go up never reaches the host, where a public repository would show even a ref no pull request follows; and the worker needs no sign-in of its own for it. What the workspace's copy had of its own is kept under `refs/althar/left/` first (its commits, what is staged, and what its files have, untracked included), never lost; where it can't be kept, nothing moves. Nothing is copied workspace as a patch any more: the 15-second sync, the checkpoint before each lead tool and at each turn's end, and the card's "hasn't sent the task's last work back yet" are gone, which ends a big change running past a fixed deadline and a case-only rename failing on a Mac's disk. A folder whose work isn't all sent stays open on its worker until each of its repositories is, nothing running, or its task settles, so the worker never deletes the only copy. A send that fails says git's words on the task's card, beside Try again. A worker is said gone only once no stream of it has come back within a lease's time, so one run's stream ending never marks the whole worker disconnected. The comparison this follows is in [Aligning with T3 Code and Orca](../../research/aligning-with-t3-code-and-orca.md).

**A run is its worker's, kept by one heartbeat, 9 Dec 2026:** as T3 Code's server and Orca's daemon own what runs there, a worker of protocol version 2 owns its runs, and losing contact with its home is no evidence they stopped. Its streams name one connection in their hellos (`connection_id`), and one heartbeat on the stream that waits for work keeps it: a run has no lease of its own, no renewal and no fence, and nothing per run expires, not even the week the 29 Nov entry kept a folder for: a workspace away however long finds its runs as it left them, and stops or settles each once back. A stream that ends, or a connection quiet for 15 seconds, ends no run: the worker keeps each task's folder with its leads, helpers, commands and terminals going and dials again. The workspace asks its next connection for each run it holds as away, whether or not that hello named it, since a stream that let go of one just after isn't named; the worker's answer, taken up or how it ended, is the last word. Each is taken up where it was, what each printed and was typed meanwhile sent on in order, a frame of its commands at a time however many it has, and a command's end stays with the worker until the workspace says it has it. This replaces, for agent runs, the lease grace and fence of [Worker protocol, failure and recovery](#worker-protocol-failure-and-recovery) and the 29 Nov entry's "the worker stops what ran in it": what the workspace holds while a worker is away is only that it is away. A run of version 2 is a task's folder; its agents run beside it as helpers. A worker of version 1 is served as before, one stream a connection and its runs on their leases, and shown one version behind. Diagnostics and project commands keep their leases and fences for now. A move off a worker with something running in the task's folder stops it and goes on, the first time. The protocol is in [the worker protocol's README](../../../packages/worker-protocol/README.md#an-agent-run-belongs-to-its-worker).

**The workspace brings a worker to its own release as it connects, 9 Dec 2026:** as T3 Code pins an SSH host to the desktop's own version and installs it into a versioned folder on connect, a worker runs its workspace's release. The workspace names it (`AgentWorkerUpdate.release`: `HOST_VERSION` on a Linux workspace, the worker release built beside the app on This Mac, which a desktop release requires to be published) to each worker that connects on another, and again when the workspace updates, as its workers connect to it anew; the worker's updater gets that version exactly, signed by its key, into a folder of its own (`bundle-<sha256>`), switches to it and comes back on it, or goes back to the release before where it doesn't stay up. While work runs there it waits and takes no new task, and **Update anyway** (`UpdateWorker`'s `anyway`) tells it now, on the stream that waits for work, stopping that work and moving only once it is seen stopped, as Orca defers while terminals run. A worker of 0.3.4 or before, whose updater takes no release it is named (its hello says none, `takes_named_release`), is asked as it connects all the same and takes no new task meanwhile, so its updater, finding no run holding it, moves to the newest release, whose updater takes its home's; a desktop release names a host release of 0.3.5 or later, the first whose workers do. Its hourly timer, its listing of the newest release on GitHub, the protocol hold it read from its home's hello and the run lock its updater took are gone, so it never waited behind tasks that kept starting again, as on host 0.3.4, and workspace and worker run different releases for no longer than a connect, or the work it waits for. The comparison is in [Aligning with T3 Code and Orca](../../research/aligning-with-t3-code-and-orca.md).

**A worker fetches a task's code from its code host, 9 Dec 2026:** as T3 Code's server and Orca's host run `git fetch origin` before `git worktree add`, a worker that says it can (its hello's `fetches_from_code_host`) fetches the project's repository from its code host itself into its copy of the project's history, with no sign-in of its own to set up: the workspace lends it the one it has for each fetch and check, its code host connection's, or, where no connection reaches the repository, what its own git signs in with over HTTPS (its credential helpers, `git credential fill`), as one header git sends (`http.extraHeader`), given to the worker's git in its environment for that command and never written down there, scoped to that host, never sent after a redirect, and with none of the worker's own git settings read meanwhile. Only where the workspace has nothing to lend, reaching the host by an SSH key alone, does the worker fetch with its own (the credential helpers and SSH keys of the account it runs as), over HTTPS where its code host's commands sign a computer's git in that way, so running them is what lets it. Each repository's branches go under a namespace of their own in the project's shared copy of the history, and the workspace waits for a start as long as the worker gives its fetches. It makes the task's worktree there with `origin` set; a lead's own fetch there later uses the worker's sign-in, which a private repository needs set up there. The workspace no longer streams what the host already has: it names where the worker fetches (the connected code host's HTTPS address of the repository, or the remote's own where no connection knows it) and the commits of the host the task builds on, and sends only what the host hasn't, as a thin git bundle on those commits, or nothing at all where the task's head is on the host and nothing is changed or staged. Work the person hasn't let go up stays off the host as the 8 Dec entry keeps it: the worker fetches and never pushes, and what isn't published goes from the workspace, over the worker's own connection. Whether a worker can fetch is its own check, `git ls-remote` of each repository of the projects it serves (`repository_check`, answered on any stream, within 30 seconds), never a push, which proves a sign-in only by writing. The workspace asks it behind the lists that show its workers, keeps what it found (ten minutes where it fetches, 30 seconds where it can't, so a sign-in shows soon), and a worker that can't fetch one of a project's repositories is not ready for that project's tasks: Runs on greys it out with "Can't fetch meridian/api", Any free worker passes over it, and a start there is refused before anything is sent (`PlacementRefused`, why `fetch`) with git's words and the commands that sign its git in, which each code host's adapter says (`Hosting.gitSignIn`: `gh auth login`, then `gh auth setup-git`, for GitHub); its sheet in Settings › Computers lists each such repository with those commands to copy. A repository with no remote a worker fetches from (a folder, or none), and a worker that doesn't say it fetches, take the whole of a task's code from the workspace as before. A commit the task builds on that the host no longer has fails the start with that said, rather than sending it, so the worker never builds on a guess. The protocol is in [the worker protocol's README](../../../packages/worker-protocol/README.md#a-worker-fetches-from-its-code-host).

**A task on a worker is reviewed there, 9 Dec 2026:** as T3 Code and Orca keep a remote task's work where it runs, a task's review runs on the worker the task runs on rather than on the workspace. Its round starts as before: the worker's commits come back, and the workspace snapshots what the round reads into its review copy, which its record keeps. The reviewer then opens beside the task's folder on the worker (`openReviewer`), opening that folder as the lead's start does where nothing of the task is open there, and reads in a copy of its own there, made from the code host and what the host lacks, as a helper's copy is: it builds and runs what it reviews where the task's toolchain is, and nothing it does reaches the task's folder. Where its agent can't run on that worker (not signed in there, or not offered its model), the task has several repositories, or the worker starts no agent beside its run's own, it reviews on the workspace as before, and its thread says why. Its brief gives the lead's text evidence in its own words, since it can't open what the workspace writes; a picture of the lead's stays on the workspace. Reviews after a merge and pull request reviews still run on the workspace.

**The computer a task runs on owns it, 9 Dec 2026:** as T3 Code's server and Orca's host keep a remote task's worktree where it runs and push from it, a task placed on a worker is that worker's until it moves. A worker that says it keeps task folders (its hello's `keeps_task_folders`) keeps one folder for each task, `<project>/<folder>.task`, which every run of the task opens, rather than a folder of the run's own. The folder outlasts the task's runs and the restarts of the workspace and of the worker, and only the workspace's word removes it. The workspace names the folders each worker is to keep (`folders_keep`): those of the tasks placed there that are still at work, and any open now. It says so as a task opens there, settles or moves, and the worker removes each other folder of those projects that no run holds; a run holds its folder by a lock on it while it lasts. Opened again, the folder is brought to what the workspace sends in place: its checkout set to the workspace's commit, its ignored files and builds kept, so nothing that is there already is fetched again, and the project's setup isn't run again once one ran there to its end and passed. What the folder has that the workspace never had, as after a crash, a forced stop or a stop before its work came back, is set aside there first, never lost: the workspace names the commits it has of where the folder may be, the folder records the files and staged state the workspace last brought it to, and anything else there (a commit, or files and a staged state that aren't, as a pair, what the workspace last brought it to or what it sends now) is kept as a commit in the shape of git's stash, under `refs/althar/set-aside/<run>`, brought back under the same ref, and said in the task's thread with how to bring it back (`git stash apply`). The worker keeps it there until the workspace has it and deletes it, so one that a crash left before the workspace took it is taken at the next start. Before any git runs in the folder, the worker writes its git settings anew, so nothing an agent set there (a filter, a file system monitor) runs outside the agent's sandbox. Ship, a push to the task's pull request and the branch's first publication push the task's branch from that folder (`branch_push`). The workspace lends its sign-in for that push alone, as for a fetch (its connection's, or its own git's); where it has none to lend, the worker's own git signs in. A commit the workspace made of the work, as crediting rewrites it, is brought there first. The worker pushes from a scratch repository that reads the folder's objects and none of its settings or hooks, never forced unless leased (`--force-with-lease`). Where nothing of the task is open there, the folder opens for the push as it would for a command, and closes after. The workspace's copy still takes all of the work first, as the 8 Dec entry says, so the same commits go up from the workspace where the worker keeps no task folders (an older release), can't be reached, or can't reach the host (its network, or, with nothing lent, its own sign-in). Where the host refuses what was pushed, nothing goes from the workspace behind it, and the card says git's words. A task moved to another worker becomes that worker's: its folder there opens from the workspace's copy, and the worker it left lets its folder go. Moved workspace, the workspace's worktree is its folder. This replaces "the branch the pull request follows goes up from the workspace's copy" of the 8 Dec entry, and "the worker fetches and never pushes" of the fetch entry above. The protocol is in [the worker protocol's README](../../../packages/worker-protocol/README.md#a-worker-keeps-each-tasks-folder).

**This Mac's workers do what the Linux host's do, 20 Dec 2026:** the desktop loads its worker transport only once the person adds a worker, or the profile keeps a worker configuration, so what the runtime gives its workers as it starts waits for it and is given it as it loads: where a worker fetches a task's code from, which task folders each keeps, how a task's folder opens there, and who hears what a folder set aside or how its teardown went as it was let go. Until now the desktop passed none of these on, nor a reviewer started on a worker, a branch pushed from a task's folder there, a check of what a worker can fetch, a folder barred as its task moved, or the release it brings its workers to. So on This Mac a worker took each task's code from the workspace, never let a task's folder go or tore it down, and a task there was reviewed and pushed on the Mac. Each now goes to the transport as on the host. With none loaded nothing of a task is on a worker: the workspace pushes its own copy and starts the reviewer itself.

Client enrollment, self-hosted projects and managed worker capacity can
advance independently where they share the existing workspace and execution
contract. The first paid release tests a managed worker from an existing
workspace. A hosted workspace follows as its own product. The following work remains
proposed beyond the accepted transport and language choices.

```mermaid
flowchart TD
    Existing[Shared API, identities and persistent Node workspace]
    Existing --> Direct[SSH setup and direct HTTPS pairing]
    Existing --> Worker[Enrolled Rust worker and recoverable diagnostic]
    Direct --> Approval[Verified security-key approvals]
    Worker --> Commands[Project work, isolation and process-tree cancellation]
    Commands --> Proof[One real project task on a separate worker]
    Proof --> Cloud[First paid product: managed workers for existing workspaces]
    Cloud --> Hosted[Second paid product: managed workspace and recovery]
    Approval --> Personal[Usable personal remote project]
    Proof --> Personal
    Proof --> Pools[Several assigned workers and local testing]
    Direct -. Later optional .-> Relay[Account-backed encrypted relay]
    Direct -. Key and origin review .-> Clients[Phone and web clients]
    Hosted -. Separate authorization work .-> Multiplayer[Organization and project collaboration]
```

1. **Finish trusted client enrollment.** Direct HTTPS/WSS, connection-only
   pairing, bounded streams, revocation and checked-feed reconnect are now
   implemented. Keep software-key clients at socket authority. Before
   granting person authority, review initial owner enrollment, protected key
   storage, recovery and approval provenance, and validate them on supported
   clients. Prove an unpaired process cannot answer an ask and reconnect
   cannot replay an external action. Direct transport alone does not close
   this approval-security gate.
2. **Extend the native worker execution path to project work.** Build on
   the locked Rust toolchain, shared Protobuf bindings and authenticated
   diagnostic. Add project-scoped authorization, renewable leases, bounded
   live logs, and process-tree cancellation with reconciliation of
   unconfirmed external effects. Add automated enrollment and a signed
   worker artifact. Capture the warm/cold and memory baseline described
   above with real project setup and provider startup.
3. **Managed workers for existing workspaces.** Prove one eligible Linux task
   initiated from a desktop workspace behind NAT. Reserve capped compute for a
   linked account, provision one isolated runner, transfer a scoped
   folder, and return logs and a durable result to the existing workspace.
   Offer the same execution path from a personal Node workspace. Prove retry
   deduplication for allocation and metering, credential expiry, cancellation
   and recovery, source and secret isolation, regional placement, provider
   sign-in, cleanup and recovery of unpushed work. Verify reusable images
   and snapshots are free of credentials. Measure time to useful work
   before widening the platform, provider or account matrix.
4. **One usable personal remote project.** Connect the client and worker
   paths. Co-locate a personal Linux workspace and worker initially; create a
   remote project and clone its repositories rather than silently moving a
   local one. Ship host-side agent login, setup, files/diffs/artifacts,
   run forwarding and editor handoff. Complete signed release publication
   and installation/bootstrap UX. Prove on a real VPS that a task builds
   and records its result with the desktop asleep, then reconnect. Gate
   each provider on supported headless sign-in, refresh and plan usage on
   that VPS. An unsupported provider remains unavailable there.
5. **Several workers and local testing.** Automatic placement across assigned
   pools, resource reservations, fenced leases, host outages and snapshots;
   Run on this computer and platform-qualified setup. Prove a saturated host
   sends a new task to another approved worker, unassigned pools stay unused,
   concurrent workspaces cannot overbook, a stale attempt cannot complete, and
   local verification includes uncommitted remote source without losing edits.
   Then **attached computers**: a task on a remote worker builds and tests on
   the person's Mac. Prove that a command outside the grant, a changed grant
   from the workspace and a read of a key are each refused on the computer;
   that a laptop closed mid-command is shown as unconfirmed and nothing runs
   twice; and that Disconnect leaves no process behind.
6. **Hosted single-player.** A managed workspace for each project, reached
   through Althar Cloud's sync service; recovery and export, secrets,
   independent updates and entitlements. Use the person's own pools first;
   distinguish coordinator availability, provider usage and worker
   capacity. Prove restore, key recovery, writer fencing, offline clients and
   a complete export back to a personal host. This does not wait for relay.

**Optional later connection work:** an encrypted relay can reuse the paired
client API after a routing, abuse-control, privacy and operating-cost review.
Prove relayed and direct commands have identical authority and revocation
rules; relay availability does not keep a sleeping local workspace running.
Phone/web clients additionally need their protected-key, recovery, origin
and input-provenance proof, whether they connect directly or through a relay.

**Separate later collaboration work:** organization membership, project
invites, roles and shared authority build on the actor/project identities.
Owner-device registration is not a substitute for that authorization model.
Collaboration need not block a managed single-player workspace, and a relay
account alone never grants access to someone's project.

Each slice includes focused contract/failure tests. Fake agents prove protocol
behavior, not Linux isolation, provider sign-in, real Git credentials or
preview behavior; those need live host checks. The foundation above does not
provide those deployment proofs.

## What stays as it is

- Electron and the local utility-process runtime; local single-player use.
- One writer per profile, versioned migrations, backups and the ledger.
- The always-on coordinator, shared tools, permissive defaults and the
  irreversible list. ADR-081/086's person/errand authority still holds.
- Provider-owned agent loops and supported sign-in, with no credential-cache
  copying. Plan usage's narrow exception stays narrow.
- Local checkout ownership, review and Git guards; ADR-073 on a Flatpak device.
- ADR-100's client-side browser isolation and ADR-036's desktop analytics path.

## Risks and open questions

- **Provider support:** verify each agent's headless subscription login,
  refresh and plan usage on a personal VPS, then separately in managed
  environments. DEV-130's old blanket subscription ban needs updating when
  this proposal is accepted; do not treat it as measured provider support.
- **Trust:** a personal VPS administrator can compromise its runtime and
  credentials. Paired-client keys protect the ingress distinction, not a
  malicious project workspace. Managed tenancy needs independent isolation checks.
- **Attached computers:** a steered agent gains a way to a person's computer.
  The grant, the computer's own checks and its sandbox hold it; Xcode's
  builds, which run outside the sandbox, are the weakest part.
- **Recovery:** choose lease grace, snapshot cadence, backup retention and
  recovery targets from failure tests. Do not promise zero loss of bytes that
  only exist on a failed worker. A workspace outage also pauses orchestration.
- **Resources:** measure idle and active coordinator footprint, MCP processes,
  sustained builds, disk growth and startup. Fast cloud task creation needs
  prepared capacity and compatible cache keys. No benchmark is claimed here.
- **Client security:** review pairing, key storage/recovery, web origin trust
  and preview authentication before exposing person commands on those clients.
- **Platforms:** Linux is the first remote service target. Native macOS and
  Windows worker services, toolchains and simulator ownership need their own
  live validation; they use the same protocol, not a Mac-specific helper.

## Alternatives and references

Keeping every project on the laptop and adding SSH workers relieves builds
but keeps orchestration dependent on it. Requiring a remote workspace for everyone
breaks local use. Per-host task databases create competing boards. A hosted
Postgres service first makes personal VPS use wait for multiplayer machinery.
The separation above avoids those dependencies while retaining a local path.

The researched product patterns support this split: Orca offers local,
SSH-worktree and full-server modes; Amp offers personal runners and explicit
copies of remote changes for local testing. These are documented behaviors,
not independent VPS tests:

- [Orca run modes](https://orca.dev/docs/ways-to-run),
  [SSH worktrees](https://orca.dev/docs/ssh),
  [remote servers](https://orca.dev/docs/remote-servers),
  [mobile connections](https://orca.dev/docs/mobile).
- [T3 remote access](https://github.com/pingdotgg/t3code/blob/main/docs/user/remote-access.md):
  direct LAN/Tailscale, optional SSH and account-backed Connect are separate
  connection routes. This is a product reference, not an Althar trust proof.
- [Amp runners](https://ampcode.com/docs/cli/runners),
  [local sync](https://ampcode.com/docs/orbs#sync-changes-to-your-computer).
- [DEV-128: CLI attachment](https://linear.app/althar/issue/DEV-128),
  [DEV-130: cloud runners](https://linear.app/althar/issue/DEV-130),
  [DEV-131: phone and relay](https://linear.app/althar/issue/DEV-131).
- [Desktop runtime](../../architecture/02-desktop-runtime.md),
  [agent runtime and auth](../../architecture/03-agent-runtime-and-auth.md),
  [persistence, security and cloud](../../architecture/07-persistence-security-and-cloud.md).
