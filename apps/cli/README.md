# Talk to Althar from a terminal

Use the CLI to open a project and talk to its agent, or to join a workspace that's already running. A workspace can be on your computer or on a Linux server you reach over SSH. [Try a Linux workspace](../host/preview/README.md)

## Use it

Build the CLI from `apps/cli`. Run the result with Node, which provides the SQLite support the local runtime needs.

```sh
bun run build
node dist/althar.js ~/work/meridian --task "Retry the checkout" --agent codex
```

Choose a Git checkout and describe the task. Sign in to the agent's own tool first, for example with `codex login`, `claude auth login` or `opencode auth login`. The CLI tells you which sign-in command to use if it needs one.

This starts a local runtime and a task in its own worktree. Type a message and press Enter to send it after the agent's current turn.

| Command | What it does |
| --- | --- |
| `/interrupt <text>` | Stop the current turn and send this message first |
| `/model <id>` | Change the model from the next turn and carry on with the session |
| `/agent <id> [model]` | Hand the task and its conversation to another agent |
| `/allow [reason]`, `/reject [reason]` | Answer a permission request in local mode. Answer an agent's question or a stuck task in the Althar window |
| `/stop` | Stop the session |
| `/quit` or Ctrl-C | Leave the CLI and stop its local runtime |

| Option | Default |
| --- | --- |
| `--agent` | `claude-code`. You can also choose `codex` or `opencode`. |
| `--model` | The agent's default |
| `--profile` | `~/Library/Application Support/Althar` on macOS, or the path you set in `$ALTHAR_PROFILE` |
| `--worktrees` | `~/Althar`, or the path you set in `$ALTHAR_WORKTREES` |

If a command fails and says the log has the details, read `logs/cli.log` in the profile: it keeps the warnings and errors of the last week. If the Althar app already has that profile open, the CLI says so: use `inspect --profile` and `attach --profile` to join its work while it's open, or choose another profile for a separate local session.

## Attach to a running workspace

Use `attach` when the project and its agent are already on an Althar workspace. The workspace keeps its database and runs the agent, so your terminal can come and go.

1. Open the checkout on the workspace first. For a server, check that `ssh my-vps` works with your SSH key. Use the name or alias that you normally connect with in place of `my-vps`.
2. Inspect the workspace and compare its `homeId` with `althar-host status --json` on the server. Set `HOME_ID` to that value before you run the second command. For an unpacked preview, include `--remote-launcher /absolute/path/to/althar-host` on each SSH command. Use `--remote-profile` if you set up a custom profile.

   ```sh
   node dist/althar.js inspect --ssh my-vps
   node dist/althar.js inspect --ssh my-vps --workspace "$HOME_ID"
   ```

3. Start a new task using a project ID from the list, or join a task using its existing thread ID. Set `PROJECT_ID` or `THREAD_ID` to the ID you looked up, then run the matching line.

   ```sh
   node dist/althar.js attach --ssh my-vps --workspace "$HOME_ID" --project "$PROJECT_ID" --task "Retry checkout" --agent codex
   node dist/althar.js attach --ssh my-vps --workspace "$HOME_ID" --thread "$THREAD_ID"
   ```

For a workspace on this machine, use `--profile /absolute/path/to/profile` in place of the SSH target. The Althar app listens for the CLI while it's open, unless you turned off **Let the command line reach Althar** in Settings › Work on this computer. You can also supply `--workspace` to verify the local identity. `--ssh-config` and `--ssh-port` are available for a different OpenSSH setup. [Host guide](../host/README.md#ssh-clients)

In an attached session, `/quit`, Ctrl-C and a closed terminal disconnect your view and let the workspace's work continue. Rejoin with the printed thread ID. Use `/stop` to stop the agent's session. SSH connections have a restricted role, so use a trusted desktop window for permission answers.

If the connection fails while creating a task, reuse the printed `--command-id cmd_…` with the same options to recover the creation receipt. For an existing task, use its thread ID. The terminal shows the latest 100 items, up to 65,536 characters each. Use the desktop for older history and files.

## Connect a worker to the Desktop workspace

The Desktop app can use the same Linux workers as a standalone Linux workspace.
The worker connects to Desktop's built-in workspace, where your project and its task
history already live. Use a worker certificate issued by the CA you configure
for this workspace. Keep the worker and workspace private keys on their respective machines.
[Worker certificates and routes](../host/README.md#native-worker-diagnostic)

Use the CLI under the same OS account and with the same profile and worktree
paths as Desktop. Desktop lets the CLI look up that workspace's identity and
projects while it's open, unless you turned off **Let the command line reach
Althar** in Settings › Work on this computer.

```sh
node dist/althar.js workers configure --address "$PRIVATE_IP" \
  --ca "$TLS/home-ca.pem" --certificate "$TLS/home.pem" --key "$TLS/home.key"
node dist/althar.js inspect
node dist/althar.js workers enroll --certificate "$TLS/worker.pem" --project "$PROJECT_ID"
```

Restart Desktop after changing the listener configuration. Enrollment prints
the workspace and worker IDs for the worker's connection arguments. Use the name on
the home certificate and port 6770 by default. The worker appears in **Run on**
when a held plan can use it. To cut off a certificate, use
`workers revoke --worker <id>`. To turn off the listener, use `workers disable`
and restart Desktop. [Start an agent on the worker](../host/README.md#run-an-althar-task-on-a-separate-worker)

For an outbound worker relay on both machines, give `workers configure` the
workspace link file with `--relay <file>` and leave its address at the default
`127.0.0.1`. The worker connects with its own relay credentials. [Relay setup](../../packages/worker-protocol/README.md#outbound-worker-relay)

## Work on it

Run these from `apps/cli`.

| Command | What it does |
| --- | --- |
| `bun run build` | Builds `dist/althar.js` |
| `bun run check` | Checks formatting, lint and types |
| `bun run test:coverage` | Runs the suite with a 90% line and branch coverage gate |
| `bun run verify` | Runs the checks and coverage, as CI does |

See the [CLI architecture](ARCHITECTURE.md) for where the pieces live.


### Save a file made on the worker

While a worker task is running, you can bring back a build output or log by
giving its path inside the task checkout. This works even for ignored or
untracked files. Use the running Desktop profile and the thread ID printed by
`attach`. You can also give `--project` and `--task`. For a secondary
repository, add `--folder` with that checkout's ID.

```sh
node dist/althar.js workers fetch-file --thread "$THREAD_ID" \
  --path dist/report.json --out "$PWD/report.json"
```

For a Linux workspace, add `--ssh my-vps --workspace "$HOME_ID"` with the workspace ID
from `inspect`. Use any SSH options from [Attach to a running workspace](#attach-to-a-running-workspace).
The output is saved on the computer that runs the CLI.

The runner accepts regular files up to 16 MiB inside the checkout. It verifies
the file before saving it under the name you choose. If that name already
exists, choose another one.


### Run a check on this computer

`workers test-copy` saves a fresh Git copy and runs the command you put
after `--` in it. The copy includes staged and unstaged edits and untracked
files. Use `--folder` to choose a different repository in the task.

```sh
node dist/althar.js workers test-copy --thread "$THREAD_ID" \
  --into "$PWD" -- node --test
```

Use a project you trust when running its code on this computer. The command
uses your local toolchain. The CLI prints the copy’s path and keeps it even
if the command fails or you stop it. It leaves the original checkouts alone.
Use the same SSH flags as `fetch-file` when your home is on another computer.
