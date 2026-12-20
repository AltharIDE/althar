# How an Althar workspace talks to a worker

The workspace keeps track of a run. The worker starts and stops the command. This package defines the messages they exchange, so the Node workspace and the Rust worker can agree on who is connecting, which run they're talking about and what happened.

If you're here to try a worker, start with the downloadable demo. Use this page when you're setting up a relay or working on the protocol. [Host and worker test guide](../../apps/host/preview/README.md)

## Follow one run

1. The worker connects to the home. They both show TLS certificates. The workspace checks the worker certificate against its enrollment, and the worker checks the workspace's identity. Then they choose a protocol version and the features both sides support.
2. The workspace offers a run. It gives the worker an **attempt ID** for that run and a **fence**, the value the workspace uses to recognize messages for this attempt. The workspace saves one permission to start before it sends it.
3. The worker writes down that it started before launching the process. It saves the result before reporting it. If a connection drops, the worker can report that saved result when it reconnects. An attempt with a spent start grant and no saved result settles as `unknown`.

```mermaid
sequenceDiagram
    participant W as Rust worker
    participant H as Node workspace
    participant L as Home ledger
    participant J as Worker journal
    W->>H: Mutual TLS and Protobuf hello
    H->>L: Check enrollment and persist offer
    H-->>W: Attempt, fence and lease
    W->>H: Claim
    H->>L: Commit one start grant
    H-->>W: Start
    W->>J: Sync start marker
    W->>W: Run the diagnostic or project command
    W->>J: Sync result
    W->>H: Report and replay if needed
    H->>L: Commit result for matching fence
```

The listener is opt-in and uses gRPC with mutual TLS. The workspace stores enrollment in its private SQLite ledger. The worker opens the stream, and both sides check the workspace and worker IDs and the negotiated version. Handshake messages are capped at 4 KiB. Older handshake-only clients can still negotiate.

A workspace serves a worker one protocol version behind its own, in that worker's version, so a workspace updated before its workers keeps them until it has brought them to its own release, which it names as each connects (`AgentWorkerUpdate.release`). A change to the protocol keeps the version before it working for that reason. A worker further behind, or ahead of its home, is refused in words that say which of the two to update, and the home's list of its workers says it too.

A diagnostic runs `/usr/bin/uname -s`. For a project run, the workspace sends a project ID and command name. The worker reads the checkout path, executable and arguments from its private local configuration. [Run a diagnostic](../../apps/host/README.md#native-worker-diagnostic) · [Run a project command](../../apps/host/README.md#run-a-project-command-on-a-linux-worker)

## An agent run belongs to its worker

A task's folder on a worker is the worker's, not a stream's. Its leads, helpers, commands and terminals run beside it. A run of a single agent is refused from version 2.

Each stream of the worker says in its hello which **connection** it is on (`connection_id`, `wcn_…`). All its streams name the same one until it dials again. One heartbeat keeps the connection: the worker sends it every second on the stream that waits for work, and the workspace answers it. No run has a lease, and nothing renews one.

- A stream that ends, or a connection that goes quiet, ends no run. The worker keeps each one, with its commands, helpers and terminals, however long its home is away. Nothing on the worker ends a run for that: its home stops it, or settles it once back. What they print, and what they're typed, waits on both sides.
- After 15 seconds without an answer, the worker gives the connection up and dials again. After 15 seconds without a heartbeat, the workspace ends the connection's streams and holds their runs as away. A hello on a newer connection ends an older connection's streams at once.
- On the next connection, the workspace asks for each run it holds as away (`resume`). The hello's `detached_runs` is only a hint: a run whose stream ended just after the hello was said isn't in it. The worker's answer is the last word. It takes the run up where it was, or says how it ended, as after it restarted, and that is the run's end. A run a stream of the older connection still serves is taken up once that stream lets go of it, within ten seconds.
- Taking a run up, the workspace says how much of each command's output it has, the worker says how much of its input it has, and each sends the rest in order. The workspace names 64 commands to a frame, and the worker answers for 32 to a frame, so a folder with more takes more frames. The worker's last frame has the rest of what it says of the run, its MCP servers among them, and no commands, so it is no larger than the run's first `ready` was.
- The workspace sends a stream's frames in order, at most 16 at a time that the worker hasn't read yet. The rest wait their turn, so a burst of its own, as a folder taken up with all its commands and terminals, never ends the stream. A worker that leaves 1,024 more unread isn't reading them, and its stream ends.
- A command's end, and what it printed before it, stay with the worker until the workspace says it has them (`managed_ended`). Where the connection drops in between, the worker sends them again on the next one.

```mermaid
sequenceDiagram
    participant W as Rust worker
    participant H as Node workspace
    W->>H: Hello on each stream, naming connection wcn_1
    loop Every second, on the stream that waits
        W->>H: Heartbeat
        H-->>W: Heartbeat
    end
    Note over W,H: The connection drops, or goes quiet for 15 s
    Note over W: Runs, commands and terminals carry on
    Note over H: Holds their runs as away
    W->>H: Hello naming connection wcn_2
    H-->>W: Resume each run held as away, with how much output it has
    alt The worker kept it
        W->>H: Resumed, with how much input it has
        W-->>H: The rest of each, in order
    else It no longer has it
        W->>H: How it ended
    end
    W->>H: A command's end
    H-->>W: Ended: the worker lets its output go
```

A worker of version 1 is served as before. Each of its streams is a connection of its own, kept for eight seconds by that stream's heartbeat. When one ends, the worker stops what ran on it and keeps only the task's folder, for the workspace to take up again.

## A worker fetches from its code host

A worker that says so in its hello (`fetches_from_code_host`, from the release that has it) fetches a task's repository from its code host itself, and the workspace sends only what the host hasn't. It needs no sign-in of its own: the workspace lends it the one it has (`remote.header`, `repository_check.header`), its code host connection's or its own git's, as one header git sends (`http.extraHeader`). The worker gives it to git in its environment for that one command and never writes it down. It goes only to that host (`http.<scheme://host/>.extraHeader`), never after a redirect, and git reads none of the worker's own settings meanwhile, so no `insteadOf` or proxy of the account's sends it elsewhere; for an address that isn't HTTP(S), none is lent. Where the workspace has none to lend, the header is empty and the worker's git signs in as its account does; for a code host Althar knows, such as GitHub, the workspace then names its HTTPS address, which the commands a refused check says (`gh auth setup-git`) sign in. The checkout's source names where (`remote.url`, an HTTPS address, `ssh://`, or `user@host:path`) and the host's commits the task builds on (`remote.have`, at most 64). The worker fetches the host's branches into its copy of the project's history, under a namespace of that address's own (`refs/althar/hosts/<key>/`), so two repositories of a project never mix, and each `have` it lacks by its id, then takes the bundle on them. The worker gives a repository's whole fetch, a second try and the commits it fetches by their ids included, one hour, and the workspace waits a minute more for a start, so a large first fetch never times it out. A source of size 0 carries no bundle: the task is the host's commit at `head`, with nothing changed or staged. The worktree gets `origin` and its branches, so a lead fetches as it would anywhere. Git runs as the worker's own account, with no prompt (`GIT_TERMINAL_PROMPT=0`), so a sign-in that's missing fails in git's words rather than waiting.

The workspace asks a worker whether it can fetch a repository with `repository_check` (`wrc_…`, the address), on any of its streams; the worker answers `repository_checked` with whether `git ls-remote` reached it and, where not, git's words. A check takes at most 30 seconds on the worker. A worker that doesn't say it fetches is never asked, is refused a start whose source names a remote, and takes all of a task's code from the workspace as before.

```mermaid
sequenceDiagram
    participant W as Rust worker
    participant H as Node workspace
    participant G as Code host
    H-->>W: repository_check (address, lent sign-in)
    W->>G: git ls-remote, with the sign-in the workspace lends
    W->>H: repository_checked (fetches, or git's words)
    H-->>W: Source: head, remote (address, have, lent sign-in), bundle of what the host hasn't, or none
    W->>G: git fetch branches, and each have it lacks
    W->>W: Take the bundle, make the worktree with origin
```

## A worker keeps each task's folder

A task placed on a worker is that worker's until it moves. A worker that says so in its hello (`keeps_task_folders`) keeps one folder for each task that runs there, `<project>/<folder>.task`. It opens that folder for every run of the task that the workspace starts with `task_folder`, rather than a folder of the run's own. The folder is the task's own copy of its work: it outlasts its runs and the restarts of both ends. When a run opens it again, the worker brings it to what the workspace sends, in place, rather than making it anew:

1. It makes the folder's git its own again before running any git there. An agent in the folder can write its `.git/config`, and a filter, a file system monitor or another work tree set there would run in the worker, outside the agent's sandbox. So the worker writes the config anew, puts its own guard against a push back in place, and refuses a `.git` that isn't a plain repository of its own.
2. It fetches into the folder and checks the commit the task builds on.
3. It sets aside what the workspace never had. The start names the commits the workspace has of where the folder may be (`source.known`): its own head, the last it took from there, what it pushed. The folder records what the workspace last brought it to (`.git/althar-applied`): the commit, and its files and what was staged, as trees. The folder may hold more, as after a crash, a forced stop, or a stop before its work came back: a commit none of those nor one the send builds on, or files and a staged state that aren't, as a pair, what the workspace last brought it to or what the send brings it to now. An edit the workspace staged and the lead unstaged is that: its files are the send's, and what is staged is its commit's, but not in the place the workspace had them. Then the worker keeps all of it first, as a commit in the shape of git's stash, under `refs/althar/set-aside/<run>`: its tree is everything the folder had that Git doesn't ignore, and its parents are the folder's commit and what was staged. `ready.set_aside` names each one the folder still has, this run's and any an earlier run set aside that the workspace hasn't taken, as where the worker stopped before that run was ready (at most 16 for each repository). The workspace brings each workspace under the same ref, durably, and then deletes it on the worker: until then, every start says it again. It says in the task's thread where it is and that `git stash apply <ref>` brings it back.
4. It sets the checkout to the workspace's commit (`reset --hard`, then `clean -d` without `-x`), so ignored files and builds stay.
5. It stages what the workspace staged, and sets `origin` and its branches again.

A folder is set up once, by a setup that ran there to its end and passed: exit 0, in time, each repository of a set too. The worker records that in the folder (`.git/althar-set-up`, or `.althar-set-up` above a set's repositories), as the digest of the setup. It removes the record before a setup runs, so one that fails or stops halfway runs again with the next run. A run that opens a folder set up by the same setup says so in `ready.kept`, and runs none. A run holds its folder by a lock on it (`flock`) while it lasts.

The workspace says which folders to keep with `folders_keep` (`wfk_…`). It names the projects it speaks for, and each folder of them to keep, by project and folder: those of its tasks placed on that worker that are still at work, and any open there now. It says so when a task's folder opens there, when a task settles, and when a task moves. The worker removes each other task folder of those projects that no run holds. It answers with `folders_kept`, naming those it removed. A worker that wasn't connected hears it the next time a folder opens there.

A worker that says so in its hello (`tears_down`) tears a task's folder down before it lets it go, as the workspace does with its own ([setting up a task's folder](../../docs/decisions/folders-and-runs.md#setting-up-a-tasks-folder)). Each start of the folder carries its teardown (`teardown`): what undoes what the setup started outside the folder, such as a Compose stack, laid out as the setup is, one repository's commands or each of a set's. The worker keeps the latest a start sent, and a start with none leaves none kept. It keeps it beside the folder, in the project's folder (`.<folder>.teardown`), never in it: an agent at work there can write the folder, and the teardown runs outside any sandbox. Each repository's folder is kept as a path from the task's folder, checked again as it runs, so a link an agent made there never takes it outside. As the folder goes, the worker holds it and runs its teardown first, each folder's side by side: each command in its own shell, one after another until one fails, from the repository's folder, as the worker's own account with its PATH, for two minutes at most, after which what it started, its whole process group, is stopped. A set's repositories each run theirs, one failing not stopping the next. The folder goes however it went, and the teardown with it, and `folders_kept` says how each went (`torn`), as a setup's result does; the workspace says one that didn't go through in the task's thread. The workspace waits five minutes for the answer.

Everything that runs in a task's folder there, its setup, its agent, its commands and terminals, and its teardown, has the folder's own Compose stack, `COMPOSE_PROJECT_NAME` set to the folder's ID (`ws_…`), which no other task's folder on the worker has. So a teardown of `docker compose down --volumes` takes that task's containers and volumes alone. A run's own folder, on a worker that keeps none, is named as before.

The task's branch goes up to its code host from that folder, with `branch_push` (`wbp_…`). It names the run, the repository of a set, the address, a lent sign-in, the commit, the branch, and a lease where the push replaces what is there. The commit is in the folder already. Where it isn't, the workspace brings it there first (`refs/althar/pushing/<branch>`), as when crediting rewrote it. The worker pushes from a scratch bare repository whose objects are the folder's (`objects/info/alternates`), so none of the folder's git settings or hooks run. It signs in as for a fetch. It never forces a push unless the workspace gives a lease (`--force-with-lease=refs/heads/<branch>:<lease>`); an empty lease means the branch must not exist there yet. The worker gives a push ten minutes, and answers with `branch_pushed`: whether the branch went and, where it didn't, git's words. A run that isn't its task's folder refuses the push. The workspace waits a minute longer than the worker gives it.

The workspace's copy takes all of the task's work before the push, as [an agent run](#an-agent-run-belongs-to-its-worker) keeps it. So where the worker can't be reached, or can't reach the host, the workspace pushes the same commits itself.

```mermaid
sequenceDiagram
    participant W as Rust worker
    participant H as Node workspace
    participant G as Code host
    H-->>W: Start, task_folder, the commits it has of the folder (known)
    W->>W: Open <folder>.task: what the workspace never had set aside, then brought to the workspace's send
    W->>H: ready (kept, set_aside)
    H->>W: Send what was set aside (refs/althar/set-aside/<run>)
    H-->>W: Delete it there, once the workspace has it
    H-->>W: folders_keep (the folders of its tasks there)
    W->>H: folders_kept (those it removed)
    H-->>W: branch_push (commit, branch, lent sign-in, lease)
    W->>G: git push from a scratch repository on the folder's objects
    W->>H: branch_pushed (pushed, or git's words)
```

## The person's MCP servers run on a worker

A worker that says so in its hello (`runs_mcp_servers`) runs the person's MCP servers that start as a command. The workspace gives its agents those servers as the agent's own input, as on the workspace: each with its arguments and environment, secrets among them. They travel only inside the helper's input, over the worker's authenticated stream, and the worker keeps none of it. A server at an address goes through the workspace, which keeps its credential, as before.

A worker the workspace set up (`reports_sign_in`) is told, in each reply to its heartbeats while it runs nothing, the programs those servers start (`wanted_server_programs`): each a bare name or an absolute path, never their arguments or environment. It looks for each with its release's own command (`althar-worker.js programs`), installs `npx`, `uvx`, `bunx` or `pnpx` into its own folder where it lacks them, without root, and says where each is with its check (`readiness.server_programs`), or none where it isn't there. It looks again when the list changes, and, while one is missing, after a minute, then longer, up to fifteen. The workspace gives a server whose program it has at that path, and leaves out one whose program it lacks or hasn't looked for yet; the task's thread says which, and why. A server its operator registered on the worker by name (`AgentWorkerMcpCommand`) still runs as they set it up. A worker set up by hand isn't asked for programs, and is given each server as it is. An older worker, which doesn't say so, is given only the servers registered on it, and an older workspace asks for no programs.

## The home shows a file of a checkout a part at a time

A viewer in the window reads a file of any size from where the task works. A worker that says so in its hello (`file_parts`) sends the part asked for (`AgentFileRequest.part`, 2 MB at most), with how large the whole file is and a version. The version changes as the file does, so a reader never joins two files into one. The parts a run is asked for wait their turn, one at a time. Where the worker has no such file it says so, and anything else fails the read: the workspace's older copy never stands in for it. An older worker sends the file whole, up to 16 MB, until the workspace has updated it.

## Execution leases

Diagnostics and project commands still run on leases. A **lease** is a short permission to keep running. The worker renews it on the same authenticated connection. The workspace checks the worker, attempt and fence before granting more time. The worker measures the grant from when it sent the request, so time spent waiting on the network counts.

A renewable grant lasts up to two seconds at a time. The diagnostic has a three-second budget, and a project run has one minute. The worker stops when it loses the connection or the grant expires. For a project run, systemd also stops the command's detached children. The worker confirms they're stopped before reporting `cancelled`. On reconnect, the worker can report a saved result or `unknown`. Each attempt has one start. Older version 1 peers can still use the single diagnostic grant.

## A busy ledger

The workspace's ledger is one SQLite file. An operator's command, such as `worker-cancel`, `worker-result` or `althar workers enroll`, opens it from its own process, and the ledger is busy while that command reads or writes. The workspace never waits for it on its event loop. A frame that finds the ledger busy waits, and the frames behind it wait too. The workspace stops reading the stream meanwhile and tries the frame again every 25 ms. A frame that finds the ledger busy for two seconds ends its stream as `UNAVAILABLE`, saying the workspace's worker ledger was busy, never that the worker sent something invalid.

The worker doesn't read the status a stream ends with. It reconnects after a pause, from one second up to 30. A project run or diagnostic loses its grant and settles `unknown` on reconnect. A task's folder carries on, and the workspace takes it up again when the worker reconnects ([An agent run belongs to its worker](#an-agent-run-belongs-to-its-worker)). A run the worker comes back without, as after it restarted, sends back what the workspace asks of its folder as it is reconciled: each checkout's changes since the workspace last took it (`AgentRunReconcile.checkouts`), and a repository set's canvases (`canvases`), from a worker that says it does (`AgentWorkerHello.brings_home`). They land on the workspace before the run's end is recorded, and so before the worker removes the folder; where any of it doesn't come whole or land, the end isn't recorded, the folder stays, and it is asked for again. Changes whose checkout on the workspace moved on meanwhile are kept beside it, at `refs/althar/kept/<run>`. A lead's start waits for a worker that isn't connected for ten of those 30-second rounds (`WORKER_RECONNECT_ROUND_MS`), long enough for a slow reboot.

## Live diagnostic output

Run `althar-host worker-log --attempt-id <id> --json` while a command is running or after reconnecting. It returns the run's state and the saved output as `bytesBase64`. Decode those bytes before assembling text. To fetch only new bytes, pass the returned `nextOffset` back as `--offset`.

The workspace accepts contiguous chunks of up to 256 bytes on the connection holding the current grant. It keeps the received prefix across disconnects and restarts. A diagnostic keeps up to 1 KiB of stdout in 16 chunks. A project run keeps up to 64 KiB of combined stdout and stderr in 1,024 chunks. Older peers report final diagnostic output through `worker-result`.

## Outbound worker relay

Use a relay if the workspace and worker can both reach a gateway but the worker can't reach the workspace directly. Each opens a secure WebSocket to the gateway. The gateway joins the two connections for that route and passes through the encrypted worker traffic. The workspace and worker still verify each other's original certificates.

The HTTPS name you pass to the worker is the name on the **workspace** certificate. The WSS address is the **gateway**. Give the gateway its own certificate and key and give the workspace and worker the CA that signed it.

### Set up one test route

1. In a private directory, generate two tokens and an expiring route. Save the route ID that this prints. The gateway will store the token hashes and can serve one active tunnel on the route. Routes can last up to 24 hours.

   ```sh
   umask 077
   node --input-type=module <<'JS'
   import { createHash, randomBytes } from 'node:crypto'
   import { writeFileSync } from 'node:fs'
   const id = 'wrl_' + randomBytes(16).toString('hex')
   const workspace = randomBytes(32).toString('base64url')
   const worker = randomBytes(32).toString('base64url')
   const digest = (token) => createHash('sha256').update(token).digest('hex')
   const create = (file, value) => writeFileSync(file, value, { flag: 'wx', mode: 0o600 })
   create('home-token', workspace)
   create('worker-token', worker)
   create('routes.json', JSON.stringify([{
     id, homeDigest: digest(workspace), workerDigest: digest(worker),
     expiresAt: Date.now() + 3600_000,
   }]))
   process.stdout.write(id + '\n')
   JS
   ```

2. On the gateway, run this from the worker protocol package. Keep the certificate, key and routes file private.

   ```sh
   bun run start:relay 0.0.0.0 7443 /private/relay.pem /private/relay.key /private/routes.json
   ```

3. Give the workspace its `home-token` privately. On the home, create a mode 0600 link file with the route ID and absolute paths. Add `--worker-relay /private/home-link.json` to the usual `configure-workers` command, bind the worker listener to loopback and restart the workspace.

   ```json
   {
     "url": "wss://relay.example:7443/v1/worker-relay/<route-id>/home",
     "tokenFile": "/private/home-token",
     "caFile": "/private/relay-ca.pem"
   }
   ```

4. Give the worker its own `worker-token` privately. Add these flags to its usual invocation with the same route ID. Keep the original workspace certificate name in the worker's HTTPS argument.

   ```sh
   --relay "wss://relay.example:7443/v1/worker-relay/$ROUTE_ID/worker" \
     /private/worker-token /private/relay-ca.pem
   ```

This guide sets up a relay you operate yourself. A private direct connection is enough for the preview.

## Work on the protocol

Use the pinned Bun and Rust toolchains. Run these from the repository root. The integration tests generate temporary certificates with OpenSSL.

```sh
bun install --frozen-lockfile --ignore-scripts --filter althar --filter @althar/worker-protocol --filter @althar/host
cargo test --locked -p althar-worker
cargo build --locked -p althar-worker --bins --examples
(cd apps/host && bun run build)
cd packages/worker-protocol
bun run generate
bun run check
bun run test:coverage --maxWorkers=1
bun run test:interop
bun run test:execution
```

`cargo llvm-cov --locked -p althar-worker` measures what the Rust's own tests reach: about 60% of its lines. The rest, its streams with the workspace and the units systemd runs, the integration tests here reach through the built binary, which that doesn't see; so CI runs `cargo test` for the worker and gates no coverage on it, as measuring it would build the worker a second time.

The TypeScript is in folders under `src/` by what passes between workspace and worker, beside its entry, `index.ts` ([structure.js](structure.js) names them):

| Folder | What it holds |
| --- | --- |
| `src/handshake/` | Mutual hello and version negotiation, capped at 4 KiB |
| `src/agentRuns/` | An agent run on a worker as the workspace keeps it: its stream and timing, the checkout sent, files, managed commands, previews, bytes received, skill files, tools, and frames that wait while the ledger is busy (the `./agent-runs` entry) |
| `src/grpc/` | The workspace's gRPC listener with mutual TLS: enrollment by certificate, the control and agent streams (the `./grpc` entry) |
| `src/relay/` | The outbound relay: a route's path, the workspace's side (the `./relay` entry) and the gateway that pairs two peers, which `relay/main.ts` starts |
| `src/gen/` | The bindings `buf generate` writes from `proto/` |

`tests/` holds the unit tests: the workspace's side of each stream against a fake of the worker's, in memory, and the relay on localhost with its own certificate (`tests/fixtures/tls`). `test:coverage` runs them with the package's gate, 90% of lines and branches outside `src/gen` ([vite.config.ts](vite.config.ts)), as `worker.yml` does. `integration/` holds the interop and execution runs against the Rust worker, which `test:interop` and `test:execution` run with `node --test`; they measure nothing.

When you edit the schema under `proto`, regenerate the checked-in TypeScript bindings. Cargo generates the Rust bindings during the build. CI checks the generated files and compares the schema with the base revision for compatibility.
