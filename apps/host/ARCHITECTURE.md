# @althar/host — Architecture

**Owner:** repository maintainers. A Linux composition root for `@althar/runtime`, independent of Electron, clients and service subscriptions. The repository [engineering target](../../ARCHITECTURE.md) applies. [ADR-103](../../docs/decisions/proposed/103-projects-live-locally-or-on-a-host-and-place-work-in-pools.md) describes the later remote-host and worker product; this app supplies its unattended single-host lifecycle.

## Ownership and flow

`src/` holds the two entries, `main.ts` (the workspace's release) and `worker.ts` (a worker's), and the code in folders ([structure.js](structure.js) names them), from the bottom up:

| Folder | What it holds |
| --- | --- |
| `config/` | What the host is told and keeps: its options, its configured paths, files only this account reads, the release it is, and how it fails |
| `worker/` | What a worker does for itself: checks itself, reaches its home, installs a project's tools, and runs its agents |
| `service/` | The workspace as a system service: its systemd user unit, its vault's keys, and its status |
| `network/` | Reaching the workspace: its listener and certificates, pairing a device, approval keys, phones through Althar's relay, and the stdio bridge an SSH account comes in by |
| `updates/` | A release staged, checked, published, run and kept |
| `workerPort/` | The workspace's side of its workers: opening its worker port, and its ledger |
| `workspace/` | Serving the workspace: started with what it is given, its agents' stderr in its journal, how its agents run, and its terminals' environment |
| `setup/` | Setting another computer up: a workspace over SSH, and a worker from a signed release, published beside the workspace's |
| `commands/` | The command line: each command and what it runs |

`service/` and `network/` read `config/`; `updates/` reads `config/`, `service/` and `worker/`; `workerPort/` reads `updates/`; `workspace/` reads `workerPort/`, `network/` and `service/`; `setup/` reads `updates/`, `worker/` and `workspace/`; `commands/` reads them all.

`config/options.ts` validates command input. `commands/commands.ts` executes commands through an injectable output/service interface. `main.ts` captures delivered credential paths, strips supervisor-only environment capabilities, routes structured runtime logs to stderr and owns signal interruption. Serving, it first takes its account's login shell's environment (`workspace/loginEnvironment.ts`: asked once, asynchronously and bounded to ten seconds, keeping the service's identity, systemd's handles, Althar's own controls and Node's options), so agents and the MCP servers they start find what a terminal there finds; agents' stderr goes to the journal (`workspace/agentLog.ts`). `workspace/workspace.ts` starts the runtime through its Host port (`startHost` in `@althar/runtime/host`) with durable per-profile paths and the host's `Secrets` layer, and opens projects and listens through the `Host` it gets, never a service inside. The default runtime startup has no desktop first-screen gate, GUI callbacks or desktop telemetry dependencies.

```mermaid
flowchart LR
  systemd[systemd user manager] -->|delivered key, lifecycle| Host[Node host]
  Host -->|one owning scope| Runtime[Shared runtime]
  Runtime --> DB[(Locked profile and SQLite)]
  Runtime --> Agents[Local ACP agents and worktrees]
  Client[Authenticated client] <-->|versioned socket or HTTPS/WSS API| Runtime
  Runtime --> Vault[Encrypted secret files]
  Host -->|separate master key| Vault
```

One profile is one persistent workspace owned by one person. A server can run separate profiles/units; no server-wide organization or tenant model is implied. Home, actor and device identities come from the shared runtime. Projects, approvals, commands, receipts and reconciliation remain there. This app imports only public package APIs and does not implement a second scheduler, API or permission model. Clients disconnect independently of the host scope. Shutdown closes runtime resources before zeroing the in-memory vault key. Restart reconciles interrupted work through the existing runtime; it does not replay external effects as if they had never happened.

## Agent execution on workers

The workspace keeps task and approval authority. An operator grants an enrolled worker access to a project, and the worker advertises the providers its own operator has configured. A held plan can select an eligible Linux worker for its lead. The selected worker lives in the plan’s durable parameters. The worker uses its own provider account.

A separate mutual TLS stream carries each task's folder and what runs in it. The workspace reserves the worker and folder in its private ledger before sending a start. The worker records the systemd control group before letting anything run there. A worker's streams share one connection, which one heartbeat keeps; a run is the worker's, and outlives that connection dropping, for its next to take up again ([An agent run belongs to its worker](../../packages/worker-protocol/README.md#an-agent-run-belongs-to-its-worker)). The workspace releases the reservation once the worker says the run ended, or comes back without it.

The workspace sends a Git bundle of an isolated task worktree, leaving out the history the worker’s copy of the project already holds (`apps/worker/src/agent_history.rs`). Before a turn finishes or an Althar tool acts, the workspace checks its current Git tree and receives the worker’s new commits and working files. The tool bridge reaches the session’s loopback MCP endpoint using its existing role token. A checkout that needs recovery stays on the worker.

The standalone service and the Desktop utility process use the same worker
listener, enrollment ledger and execution adapter in the runtime. Each
listener belongs to the active workspace identity and the profile that owns it.
Desktop loads the transport when its profile has a worker configuration.
The application can keep serving its local projects if an optional worker
listener fails to start. The local CLI checks the running workspace's identity
and project list before writing an enrollment grant.

## Storage and secrets

`config/configuration.ts` stores version 1 configuration and refuses automatic worktree relocation or replacement of missing storage. `service/vault.ts` stores version 1 metadata, a key fingerprint, a random vault id and AES-256-GCM envelopes. Each secret uses a fresh 96-bit nonce; additional authenticated data binds format version, vault and secret name. Secret plaintext is limited to 1 MiB. Invalid/tampered ciphertext is unreadable, not silently absent. Initialization can create a random 32-byte key only before vault metadata exists. A missing/wrong key, desktop ciphertext without host metadata, unsafe ownership or permission modes fail closed. Changes to persisted formats need explicit versioned migration and recovery.

`config/privateFiles.ts` reads bounded regular files without following final symlinks, rejects multiply linked master keys, and publishes private temporary files only after fsync. Initial creation is atomic and cannot overwrite an existing key. Replacements rename atomically and fsync the containing directory. Retried creation/deletion repeats the directory barrier even when the earlier change is already visible, so a failed fsync cannot be mistaken for durable success. Vault operations serialize through a semaphore and complete their bounded filesystem work before scope cleanup zeroes the key; an escaped service reference refuses use after its scope closes. JavaScript strings and provider SDK copies cannot be reliably erased; key buffers and intermediate plaintext buffers are erased where owned.

The master key is outside the profile/backups/worktree roots, including canonicalized aliases. Operators must also keep it outside original source repositories, images and other exported folders. User input supplies paths, never raw secret values on command lines. Error messages do not echo unknown exceptions or sealed contents. Connector secrets use this vault; provider login stores remain the provider tools' own responsibility. Copying both key and ciphertext defeats this protection.

## Trust and lifecycle

A fresh private socket launch secret grants `socket` authority. SSH access is not person authority. The host does not create a window connection, protected paired-client key or an approval bypass. Its owner's window is the person (ADR-120): `network/owner.ts` enrolls that window's key (`claim-owner`) only with the service stopped, by the store's own lock (`enrollOwner`, `@althar/runtime/host`), and starts it again, so no agent on the workspace can claim it first; `connect-stdio --device-id` then opens a raw bridge (`BridgeOpened`) through which the window answers the workspace's own challenge with that key, the bridge signing nothing for it. Signed owner keys, version negotiation, revocation, durable admission and feed positions use the shared API's existing contracts. A public/private-network TLS listener is optional and separate from the private socket, as is a link to Althar's relay; no remote filesystem is added. API health authenticates and reads connection information rather than probing agents; it is bounded to 10 seconds, or 30 seconds with readiness retry. Disk/crypto work uses asynchronous filesystem operations; no blocking subprocess runs on the host thread. Parsing is bounded by private-file size limits.

The systemd unit delivers a private or OS-sealed credential, announces actual API readiness, rate-limits restart loops and terminates the full cgroup on shutdown. Helper arguments are passed without shell interpolation; unit paths escape systemd quoting/specifiers and suppress environment expansion in ExecStart. A small generated shell launcher uses fixed, quoted arguments and selects one immutable release for both Node and JavaScript. Installer writes only marked managed user units, reloads, and starts the workspace only when asked. It never changes lingering policy.

This is a trusted personal OS-user boundary. Same-user agents can access the user's files; mode 0700/0600 and environment stripping do not provide process or tenant isolation. Shared workers, remote credential delegation, SSH bootstrap, protected enrollment, provider validation, remote files and previews remain separate release work. No billing or organization authorization depends on this process layout.

## Immutable releases and recovery

`updates/release.ts` authenticates bounded Ed25519 envelopes before using payload fields. The operator pins keys independently; HTTPS adds transport protection, not signing authority. Metadata binds semver, monotonically increasing sequence, expiry, Linux architecture, updater protocol, API/storage fingerprint, digest, compressed/unpacked size and file count. Previously installed authentic code can boot offline after expiry; activation checks freshness and anti-rollback again. The local bootstrap is explicitly trusted local code, with its entry digest recorded. Signing never changes runtime/client permission authority.

A published release runs on the runtime in Rust (`apps/runtime/crates/host`, held to this code by `apps/runtime/compare/{host,worker,updates}.test.ts`): its `dist/althar-host.js`, or a worker's `dist/althar-worker.js`, becomes `bin/althar-runtime`, so the units, the launcher and the release before start it as they start any. This code assembles and signs it, and is what a source build runs.

`bundle.ts` captures bundled Node and its license plus the actual installed/locked, patched ACP dependency graph, preserving nested resolution. The build emits the application license and the notices of the third-party modules included in its JavaScript; both are required release assets. Releases target native Linux glibc x64/arm64. `preflight.ts` checks exact adapter versions and probes native binaries in an empty workspace with a minimal environment. `network/network.ts` streams bounded HTTPS downloads with timeouts, constrained redirects and digest verification. `archive.ts` validates the complete tar before extraction: no links, traversal, duplicates, special modes or path/type collisions; bounded inventory, decompression and metadata; private files and fsync before publication. `publish.ts` signs with a protected release-CI key held in memory and emits immutable archive/manifest assets. It never passes that key to provider subprocesses.

```mermaid
flowchart TD
  Timer[Timer or explicit request] --> Controller[Independent updater unit / kernel flock]
  Feed[Signed HTTPS release] --> Verify[Authenticate, download, validate and stage]
  Controller --> Verify
  Verify --> Staged[Immutable staged release]
  Staged --> Choice{Explicit apply or optional next start?}
  Choice --> Reserve[Reserve database and stop workspace]
  Reserve --> Backup[SQLite snapshot]
  Backup --> Prepare[Storage-only candidate preparation]
  Prepare --> Start[Start selected release]
  Start --> Ready[Authenticated API readiness]
  Ready --> Current[Commit healthy current release]
  Prepare -->|failure| Restore[Restore pre-start snapshot and old code]
  Start -->|compatible failure| Old[Old code; preserve newer writes]
  Start -->|incompatible failure| Halt[Stay stopped; preserve data for corrected release]
```

`store.ts` journals prepared/stopped/migrating/starting/recovery-required with Linux boot id and process start identity, so PID reuse is not ownership. `reservation.ts` reserves the canonical single-link database across the stop/migrate/start interval; shared SQLite opening checks it before client creation and again after exclusive lock acquisition. Only a validated managed executable receives an explicit permit, never RPC or environment input. Shared persistence rejects newer recorded schemas. Missing or foreign reservations forbid automatic restoration. `prepare.ts` opens storage and validates the existing home/vault without constructing the runtime. Snapshot restore is allowed only before runtime startup; compatible failure rolls back binaries alone, incompatible post-start failure stays stopped for rollforward. A corrected release failing preparation cannot re-enable old incompatible code.

The controller runs outside the host cgroup; stopping the host cannot kill it. The stable launcher recovers abandoned transactions under `flock` before boot. A durable request plus `.path` level trigger avoids lost wakeups; receipts reconcile interrupted requests without replaying applied or failed maintenance. Background checks never stop a running service. Default apply is explicit and may interrupt agents; optional automatic activation happens only on the next service start and only for fresh, compatible, non-quarantined releases. Idle-time automatic application awaits a real admission/drain barrier. `current` changes only after the candidate's authenticated self-probe, before systemd notification. `active` selects a prepared candidate; crash recovery repairs pointers from the durable state.

The private program root is separate from profile, worktrees and master key. Retention keeps all bootstrap/current/active/staged/failed/high-water/transaction/pending-request references plus three historical releases, three historical snapshots and 100 completed receipts. Cleanup runs under the updater lock and cannot fail an otherwise healthy update. Logs use systemd journal policy. Recovery snapshots cover SQLite only; profile/key/provider/git export remains an operator responsibility.

**Decision owner:** repository maintainers. Prefer explicit maintenance and optional next-start activation to an idle-check/restart race. Prefer fail-closed incompatible recovery to erasing effects after runtime startup. Revisit when the runtime provides an admission/drain barrier or versioned reversible migrations. `host-release.yml` gates both native architectures and exact-main validation, requires protected signing approval and leaves publication manual. First public key provisioning and real VPS/provider validation remain release gates.

## Verification

`vite.config.ts` builds for Node 24 and uses the shared medium test budget. Unit tests exercise encryption, tamper/permission refusal, atomic files and injected disk-sync failures, signed releases, hostile archives, bounded downloads, argument handling and service generation. Integration tests use the actual runtime, git, SQLite and authenticated Unix sockets, including single-writer exclusion, client disconnect during an agent turn, restart persistence, migration recovery and preservation of post-start writes. Built-process tests use an empty fixture workspace, no stdin, no GUI and real SIGTERM/SIGINT, including signed upgrade/fallback through the stable launcher. They do not load a developer's credentials. Service calls are injected and no host user's service is deployed by CI. The portable-release smoke separately checks real native provider binaries and locked adapter packages outside workspace resolution. Systemd/reboot and provider headless sign-in need real VPS validation before release. The dedicated workflow gates this app and runs again in the merge queue; changed-test stress runs also build before tests.

There is no graphical interface in this app. Help, safe actionable errors, JSON command results and stderr diagnostics are its operator interface. Keep stdout suitable for automation. Maintain the shared 90% coverage floor in CI; process entry wiring is excluded from source instrumentation only because it runs as a separate built process, which its lifecycle tests exercise.

## Direct ingress and operator pairing

`network/network.ts` persists explicit origin, IP bind address, port and private TLS
file paths in versioned `network.json`. It validates the certificate/key pair
and canonical key location outside profile/worktree storage. The host reads
this configuration independently of service/update launcher flags. It starts
the configured network listener before publishing its private health endpoint,
so managed readiness cannot pass while network startup has failed. Listener
changes require an explicit restart; key rotation requires re-pairing clients.

The shared runtime's `DevicePairings` stores at most 32 invitation hashes for
five minutes, serialized claims and durable socket-authority registrations.
`network/pairing.ts` is the local operator API client for issuing codes, paged device
listing and revocation. The local OS-user boundary may issue connection-only
keys; it cannot mint person authority through this path. Both the invitation
and WSS proof bind the workspace, with one-use authentication nonces. Network
clients cannot issue invitations or manage credentials. No launch secret is
accepted over the network.

The HTTPS listener checks Host and Origin, bounds headers/bodies, applies
per-address request limits without trusting forwarded addresses, and caps
pending requests and live connections. It consumes the signed proof before
WebSocket upgrade, disables compression, owns keepalive/teardown and reuses
the shared RPC's admission, receipts, history and authorization. Device
revocation closes live connections and every call rechecks credentials.
Desktop/host updates remain independent; existing updater recovery rules hold.

## Phones through Althar's relay

`network/relay.ts` reads the private file `configure-network --relay` names, strictly:
a version, the pass and relay key paths, and optionally the relay's domain
and a certificate authority, nothing else. Each file is the host user's own,
mode 0600, one link, outside project storage, and the 32-byte relay key
outside the profile too, as the worker relay's files are. Configuring refuses
a pass that isn't one, is for another relay key, or has ended; the starting
workspace refuses one for another workspace, and waits for a renewal of one that has
ended since. The workspace serves the runtime's relayed door and link
(`serveRelay`) with the network listener's certificate and key, so a phone
pins the same key either way, and reads the pass file again for each
renewal. `pair` puts the running workspace's relay names, from its connection
information, in each code. The link and the door are bounded and described
in [transport-node](../../packages/transport-node/ARCHITECTURE.md#the-relay-link);
the relay's own contract is [PROTOCOL.md](../relay/PROTOCOL.md).
