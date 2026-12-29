# Persistence, Security, Scale, and Cloud

## Local persistence

The commercial boundary agreed on 14 Nov 2026 is independent of identity and
authorization: local singleplayer is free; singleplayer mobile is undecided
between free and a one-time purchase; managed singleplayer Pro has a monthly
fee with included compute and metered overage; multiplayer cloud charges per
organization seat and includes mobile. Self-hosted multiplayer pricing is
undecided. Billing and entitlement enforcement are not implemented by the
shared API foundation. A plan never supplies project permission or approval
authority. Person-owned and organization-owned projects must coexist, and a
person's memberships, devices, execution machines and payer remain separate.

Use one SQLite database per local Althar profile and one
content-addressed artifact store.

The runtime is the sole database writer. The renderer, Electron main process,
provider children, skills, and MCP servers never open the database directly.

SQLite is appropriate for the initial control plane if the implementation
enforces:

- foreign keys;
- WAL mode;
- bounded busy timeout;
- one application writer queue;
- short transactions with no filesystem, Git, provider, or network I/O;
- pagination for every unbounded query;
- explicit checkpoint policy based on WAL size and idle opportunity;
- append-only forward migrations;
- online backup plus artifact-manifest verification;
- routine integrity checks and tested restoration.

A generic Postgres repository abstraction inside the local runtime would add
indirection without making SQLite behavior distributed.

## Canonical data model

Minimum table families:

```text
identity and scope
  profiles, devices, actors, projects, memberships, scope_refs

source and folders
  repository_bindings, repository_locations
  task_repository_requirements
  folders, folder_snapshots
  change_sets, repository_changes

work and workflow
  tasks, runs, run_attempts
  workflow_definitions, workflow_versions
  workflow_executions, execution_graph_revisions
  nodes, node_attempts, graph_patch_proposals

agent interaction
  interaction_threads, user_inputs, turn_deliveries
  provider_installations, provider_principals
  provider_sessions, runtime_instances, processes

attention and knowledge
  permission_requests, attention_requests, findings, decisions
  knowledge_claims, claim_relations

integrations and capabilities
  integration_connections, external_resource_bindings
  external_identities, sync_cursors, webhook_subscriptions
  external_observations, external_mutation_receipts
  mcp_servers, mcp_tool_grants
  credential_refs, execution_grants

skills
  skill_definitions, skill_versions, skill_bindings
  skill_resolution_snapshots

evidence and operations
  observations, artifacts, artifact_links
  record_events, change_log, command_receipts
  leases, schema_migrations
```

This is a conceptual minimum, not a demand that the first local release creates
one table per line. The important point is preserving distinct identities and
lifetimes when those capabilities exist.

Use globally unique sortable IDs, integer aggregate revisions, UTC timestamps,
and explicit terminal/tombstone facts. Store external provider IDs as data,
never as Althar primary keys.

### Schema rules

The local schema follows these rules; `@althar/persistence-sqlite` tests the
ones that can be tested.

- **Vocabularies are lookup tables** (`vocab_<name>`), so a new word is an
  insert. SQLite cannot alter a `CHECK`, and rebuilding a referenced table is
  the expensive way to add a state.
- **Every row that changes state has a revision,** and a change records the new
  revision in the record and the feed.
- **Every project-scoped row carries its project,** and references between
  them are composite, `(id, project_id)`, so no row can point into another
  project. The record, the feed and artifacts carry it too; in a workspace that
  holds several projects it is the filter for each member's feed, and it is
  the export boundary when a project moves to another workspace.
- **Device-only data stays in device-keyed tables,** such as where a device
  keeps its worktrees, so moving a project to another workspace, the cloud
  included, never carries it.
- **Every reference to an artifact,** including one inside a JSON column, also
  has an `artifact_links` row, so cleanup marks what is used without parsing
  JSON.
- **"One active" rules are partial unique indexes:** one active attempt per
  run, one unfinished attempt per node, one active turn per thread.
- **Migrations run with foreign keys off,** then `PRAGMA foreign_key_check`,
  then on: SQLite's procedure for rebuilding a table others reference.

## Transaction and effect pattern

External effects do not occur inside database transactions.

Use a durable intent/receipt pattern:

1. Validate a command and expected revision.
2. Commit canonical intent, record event, outbox/work item, and command receipt.
3. A worker claims the work under a fenced controller generation.
4. Perform the external effect with idempotency metadata where available.
5. Commit the observation and mutation receipt.
6. Project the result and schedule verification/reconciliation.

The local runtime may implement the outbox as ordinary SQLite tables. It does
not require a message broker.

Unknown effects are a first-class state. They are not flattened into `failed`.

## Record, change feed, and raw protocol data

Keep three concerns separate:

### Operational record

User-inspectable, durable facts:

- run admitted;
- folder prepared;
- approval requested/answered;
- external mutation confirmed;
- verification failed;
- graph revision accepted;
- skill snapshot resolved.

Records are normalized and redacted. They should remain intelligible after
provider logs are deleted.

### Client change feed

A compact resumable invalidation stream:

- monotonically increasing local cursor;
- aggregate/type/ID/revision;
- retention and snapshot recovery;
- no promise of permanent audit semantics.

### Raw/diagnostic protocol capture

Optional, bounded, encrypted where appropriate, and more aggressively redacted.
It lives in its own file, not the canonical database, and keeps raw bytes: it
neither bloats the canonical database's backups and WAL, nor refuses a
malformed line, which is exactly what a protocol violation needs to show.
It records enough to debug adapter/version failures but is not canonical state
or an automatic cloud-sync format.

## Artifacts

Store bytes by cryptographic hash:

1. write to a temporary file;
2. flush;
3. compute/verify size and hash;
4. atomically rename into the content-addressed store;
5. commit the database metadata/reference.

Artifact metadata includes:

- media type and size;
- content hash;
- producing run/node/attempt;
- provenance and external source;
- visibility;
- sensitivity and redaction state;
- retention class;
- encryption/key reference where required.

Use mark-and-sweep garbage collection from canonical references. A mutable
refcount alone is too fragile after crashes, restore, or partial migration.

Provider transcripts, tool output, patches, screenshots, logs, and generated
files may contain secrets. Default retention must differ by artifact class.

A command that fails keeps a bounded excerpt of what it printed on its thread
item, written as it ends failed and before anything the agent says next, so a
process that exits before the agent explains the failure doesn't take the
evidence with it, and the agent that takes over reads it in its brief. Only
what the command printed, the output fields of what came back, the tool's
error and the exit code are eligible: never a whole object, a read or edit
tool's result, or a command that reads files or the environment. What looks
like a credential (keys, tokens, bearer and basic credentials, private keys,
passwords in URLs) is taken out before the excerpt is cut to its first and
last few thousand characters. This is best-effort filtering, not a guarantee
that no secret remains, and the excerpt is what the tool reported, not why it
failed. The whole output stays in the artifact store, marked as possibly
holding secrets.

## Backup, export, and restore

A backup is not successful until restoration is tested.

- Use SQLite's online backup mechanism.
- Capture an artifact manifest with hashes.
- Include schema/application compatibility metadata.
- Never copy a live database file and WAL independently as an ad hoc backup.
- Verify restored references and report missing/corrupt blobs explicitly.
- Export project records with stable IDs and provenance, but strip local paths,
  credential locators, process IDs, and device grants by default.
- A project export does not imply a runnable project on another device.

## Security boundaries

### Renderer

- context isolation on;
- sandbox on where Electron permits;
- Node integration off;
- narrow preload API;
- schema validation on both IPC sides;
- no arbitrary command, SQL, path, URL, or secret APIs;
- navigation, new-window, permission, and external-protocol allowlists: the
  only web permission granted is the microphone, for audio alone, in Althar's
  own windows, for dictation (ADR-017);
- strict CSP and no remote privileged content.

### Runtime

- all paths resolved and checked against registered roots;
- symlink and traversal behavior tested;
- executable resolution cannot be shadowed by an untrusted repository;
- child environment is allowlisted;
- process groups/job objects are owned and fenced;
- logs and errors are redacted before persistence/client delivery;
- database and keychain operations stay inside audited modules.

### Repository/workspace

Repository content is hostile input. It may contain:

- executable hooks/scripts;
- malicious filenames and symlinks;
- huge trees or watcher bombs;
- prompt injection;
- folder configuration that tries to broaden tools;
- build steps that exfiltrate environment or credentials.

The MVP is trusted-host execution under the user's OS account. Althar must
say so. It constrains its own operations but cannot honestly claim to sandbox a
provider or arbitrary build process without an OS/container isolation layer.

Git hooks are disabled for Althar-owned automated operations unless a
specific workflow grants them. Repository-local binaries and configuration are
not trusted as runtime dependencies. Two of Althar's own workflows do run
repository code, outside any agent's sandbox: running the project when the
person asks, and setting up each new task's worktree before its lead starts,
which replays the setup a lead recorded for it, or installs what its
lockfile names, install scripts included
([setting up a task's folder](../decisions/folders-and-runs.md#setting-up-a-tasks-folder)).

### Provider, connector, MCP, and skill boundaries

- Provider output is an observation, not proof of an effect.
- Connector payloads and webhooks are untrusted and tenant-bound.
- MCP tool metadata and results are untrusted; tool availability is not
  permission.
- Skill instructions are untrusted content; skill scripts are untrusted code.
- Every credential has a custodian, principal, scope, host, and expiry/revocation
  path.
- A capability cannot be broadened by prompt text or a dependency declaration.

## Threats requiring explicit tests

1. Path traversal through provider artifact paths.
2. Symlink escape from an allowed folder.
3. Repository-local executable shadowing a provider or Git binary.
4. Secret leakage through logs, environment, process lists, artifacts, or
   diagnostic export.
5. Prompt injection requesting broader MCP or integration authority.
6. Replayed/forged webhook crossing tenant boundaries.
7. Malicious skill update or dependency substitution.
8. Stale controller/process writing after replacement.
9. Renderer compromise invoking privileged IPC.
10. Backup/export containing machine paths or credentials.
11. External URL or custom protocol opening unsafe handlers.
12. Artifact decompression/archive bombs and oversized tool results.

## Approval integrity

An approval is a capability grant for an exact action, not a chat sentiment.

Persist:

- request and action type;
- normalized parameters and digest;
- affected resources;
- input/diff/artifact hashes;
- actor and principal;
- policy version;
- decision and reasoning;
- expiry and consumption.

Any relevant change invalidates the approval. “Approve all” must still be
bounded by action class, resources, duration, and run.

## Scheduling and scalability

The MVP target envelope:

- 100 projects;
- 500 repository bindings/locations;
- 16 concurrently active runs;
- 1,000,000 operational record events;
- 10 GB referenced local artifacts;
- UI change delivery p95 below 250 ms while healthy;
- command commit p95 below 100 ms excluding external work;
- ordinary restart reconciliation below 30 seconds.

These are validation targets, not marketing limits.

### Admission control

Use separate bounded pools for:

- provider sessions;
- Git/workspace preparation;
- verification/build processes;
- connector/network calls;
- artifact hashing/indexing.

Each task receives project/user priority, resource estimate, and budget.
Interactive attention responses should not wait behind background hydration.

Backpressure is visible:

- queued reason;
- estimated position or blocking resource;
- concurrency/budget control;
- pause/cancel;
- no unbounded in-memory promise or event queues.

### Observation

Use targeted watchers only while a folder is active. Debounce/coalesce
filesystem invalidations and verify state with Git before recording a durable
fact. Poll low-frequency facts when watchers are less reliable.

Metrics:

- queue wait and active duration by node type;
- provider event lag and dropped/degraded events;
- process/resource use;
- DB transaction/checkpoint latency and WAL size;
- artifact bytes and GC;
- connector rate-limit/retry state;
- reconciliation and uncertain-effect counts;
- attention wait time;
- graph repairs and approval frequency.

Metric labels use bounded cardinality; IDs belong in traces/logs, not metric
dimensions.

### Diagnostics

A diagnostic bundle is user-reviewed and redacted. It includes:

- app/runtime/adapter versions;
- OS/architecture;
- schema migration state;
- capability and support matrices;
- process-lifecycle summary;
- bounded structured logs;
- database integrity summary;
- missing artifact report;
- configurable project/resource identifiers.

It excludes credentials, raw environment, arbitrary source files, and unredacted
provider transcripts by default.

## Local authority

In the MVP, the local runtime is canonical for the local profile. If two devices
receive copies of a project export, they are independent forks—not synchronized
writable replicas.

Backup/mirroring and shared collaboration are different products:

- **Backup/mirror:** one canonical writer; copies restore or inspect.
- **Shared project:** still one writer, the project's workspace, which orders every
  change; its members reach it as clients (below).

Do not market file synchronization of SQLite/artifacts as collaboration.

## Cloud authority

**Decided, 8 Dec 2026** ([the shape](../plans/shape.md)): every project has
one workspace, the TypeScript runtime, as its only writer, wherever it runs. This
replaces the direction this section used to set: a multiplayer Postgres
authority, one cloud command authority ordering aggregate revisions,
authority split by operation or aggregate, and the cloud leasing work to the
person's devices or local runners.

- **On the person's own computer or server,** one workspace holds all their
  projects, in one SQLite file, with a log per project. Their clients
  connect to it directly, or from the phone through the relay.
- **An organization may run a workspace on its own server,** holding many
  projects. Its members reach it directly or through the relay, and it
  checks every call against the organization's signed access list from
  Althar Cloud's control plane
  ([`@althar/access`](../../packages/access/README.md)).
- **In Althar Cloud, an organization's projects live in its home there,**
  as a Linear workspace holds its teams: the same runtime, holding many
  projects, and each member sees only those their access reaches. Clients
  reach them through Althar Cloud's sync service, which speaks the same
  protocol as a workspace and applies the same access rules; they never connect
  to a hosted workspace directly. How the cloud runs is its own.
- **Postgres is only for Althar Cloud's control plane:** accounts,
  organizations, access and billing. It is never a project's authority.
- **Cloud workers stay.** Any workspace, the person's own included, may send a
  task to a worker in Althar Cloud, as it sends one to a worker of its own
  (Run in cloud). Agents' tasks in the cloud run in sandboxes of their own.

The relay keeps no project state
([ADR-048](../decisions/foundations.md#where-the-runtime-runs-and-who-may-reach-it)):
a workspace dials out to it, and a paired phone talks to the home through it,
encrypted end to end. A project that must go on with the laptop shut moves
to a workspace that stays up, on the person's own server or in Althar Cloud.
[ADR-103](../decisions/proposed/103-projects-live-locally-or-on-a-host-and-place-work-in-pools.md)
proposes the workspaces and workers; its SSH/relay paths, leases and
provider-support policy amend the laptop-first sequence and blanket
subscription restriction below if accepted.

Do not copy SQLite files between workspaces, or to the cloud. A project moves to
another workspace as a stopped, versioned export and import, with the old writer
fenced first.

### Worker leases

A lease is held where the attempt is canonical: the project's workspace. It
leases an attempt to a worker, one of its own or one in Althar Cloud; how a
worker claims work is DEV-130's ADR.

A worker in the cloud takes only credentials that may be used remotely: API
keys from storage on the cloud side, never a subscription's sign-in or one
of the person's own computers' (doc 03, rules 5–8). Work on a subscription
stays on the person's own computers.

A run leased to a worker requires:

- device registration and user-visible trust;
- declared provider/repository/skill/integration capabilities;
- short-lived lease with fencing token;
- heartbeats and expiry;
- command/result idempotency;
- artifact upload/download policy;
- secret delivery scoped to attempt and host;
- cancellation and disconnection semantics;
- stale-runner writes retained only as observations.

Lease expiry alone cannot prove the process stopped. A later stale result may be
diagnostically useful but cannot advance canonical state without reconciliation.

### Link, share, and unlink

These are separate actions:

1. Authenticate an account.
2. Register/trust a device.
3. Create a project in the cloud, or move one there.
4. Choose metadata/artifact/source visibility.
5. Invite collaborators and assign roles.
6. Optionally let a workspace send tasks to workers in the cloud.

Unlinking must state whether it:

- removes only this device association;
- leaves or deletes remote project data;
- creates/retains a local fork;
- revokes runner capability;
- affects other collaborators.

Login never implies upload, scanning, cloning, or sharing.

## Deletion and revocation

Deletion semantics are explicit and reference-aware:

- archive hides an object from ordinary selection;
- detach stops future use but preserves history;
- revoke prevents future authority;
- tombstone preserves identity for sync/reconciliation;
- erase removes eligible content under retention/legal/security policy.

Revoking a skill, connection, credential, or repository does not falsify old
runs. Historical references retain metadata/content hashes while secret
material and future capability disappear.

## Verification gates

- Only the runtime can write SQLite.
- Crash tests never produce a record event without its canonical state change.
- One million record events meet query and change-feed targets.
- Active backup restores with every referenced blob or a precise missing report.
- Secret canaries are absent from DB records, renderer errors, logs, bundles,
  and process arguments.
- Symlink/path traversal cannot escape registered roots in Althar-owned
  operations.
- Sixteen-run soak tests keep queues bounded and UI responsive.
- Stale controller and lease tokens cannot advance state.
- Two exported copies are never presented as synchronized collaboration.
- Account login alone uploads nothing.
- Cloud linking excludes local paths and credential references.

## References

- [Electron process model](https://www.electronjs.org/docs/latest/tutorial/process-model)
- [Electron security checklist](https://www.electronjs.org/docs/latest/tutorial/security)
- [Electron utility process API](https://www.electronjs.org/docs/latest/api/utility-process)
- [SQLite write-ahead logging](https://sqlite.org/wal.html)
- [SQLite online backup API](https://sqlite.org/backup.html)
- [OAuth 2.0 for native apps, RFC 8252](https://www.rfc-editor.org/rfc/rfc8252.html)
