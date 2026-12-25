# Install an Althar workspace over SSH

If you already have SSH access to a Linux server, Althar can use that login to set up a workspace. On Windows, it can set one up in a WSL distro on the same PC the same way ([In a WSL distro](#in-a-wsl-distro)). Setup checks the machine, verifies the host download, installs the service and waits for it to be ready. It can carry on when the SSH connection drops, and you can reconnect to see how far it got.

Start with a regular user on a 64-bit Linux server with Git, systemd and OpenSSH. Server-side download uses `curl`. The desktop can upload the verified archive if the server can't download it. If your server gives you root access first, setup can create a dedicated `althar` user, add your SSH public key and switch to that login.

Setup needs a published signed release and a public release key you trust. To try the downloadable preview and connect to it from the desktop, use the [test guide](../preview/README.md#connect-the-desktop-to-a-test-workspace-over-ssh).

## Desktop protocol version 1

The desktop verifies the SSH host key and passes `ssh.sh` to `sh -s -- <operation> <arguments>`. Quote each argument separately. Continue with the same login and its usual home and XDG directories once you have selected the installation user. Read progress as JSON lines on stdout. For errors before the script starts, check SSH on the desktop.

1. **Check the server.** Send `probe`. The `look done` event reports `os`, `arch`, `login`, `root`, `systemdUserManager`, `freeKiB`, `git` and `linger`. The script reports unsupported systems, a missing user manager and insufficient disk space separately. It checks space against the actual release again before transfer.

2. **Choose the installation user.** If `root` is true, send `root-login <public-key>` with the key type and base64 data from your SSH public key. Leave off its comment. The script creates the `althar` user, adds that key and enables lingering. When it reports `login: "althar"`, reconnect with the same SSH key as that user. An existing unrelated `althar` account produces `AccountConflict`.

   For a regular login with lingering off, `look done` includes `action.code: "LingerOff"` and the exact `loginctl` command. The current SSH session can install and start the workspace. Ask the server administrator to run the command so the user service can survive the last logout and start after a reboot.

3. **Verify the release on the desktop.** Check the Ed25519 signature with a trusted release key, then verify the platform, architecture, freshness and manifest format. Use the digest, compressed size, unpacked size and URL from the verified manifest. Send the original envelope and the pinned public key as standard, single-line base64. Stop with `SignatureMismatch` if the signature fails. [Release verifier](../src/updates/release.ts)

4. **Transfer the archive.** Start with a server-side download. `get progress` reports `bytes` and `totalBytes`.

   ```text
   install download <sha256> <bytes> <unpackedBytes> <url> <envelope-base64> <key-base64>
   ```

   After `CannotDownload`, the desktop can fetch and verify the archive, prepare an upload and send it by SFTP to the returned `uploadPath`. Use the upload ID to complete the install. Report upload progress from SFTP.

   ```text
   prepare-upload <bytes> <unpackedBytes>
   install upload <sha256> <bytes> <unpackedBytes> <uploadId> <envelope-base64> <key-base64>
   ```

   The server checks the archive's size and digest before extracting and running it. A truncated or mismatched archive produces `SignatureMismatch`.

5. **Follow progress.** After `setup started` with `detached: true`, send `status` under the same login. Before the release is staged this can return the saved transfer events. Once the host exists, it runs `althar-host setup status --json` and returns `protocol`, `state`, `events` and `rawOutput`. The final `identity done` event reports `homeId`, `hostDeviceId`, `apiVersion` and `version`.

6. **Pick up where setup stopped.** If the archive is staged, send `resume` to run `althar-host setup --resume --json`. Before staging, retry the transfer with the verified manifest. If you see `LockHeld`, check status. A rerun preserves the workspace ID and any updater settings. A new installation asks for explicit update application by default.

The setup state is one of `absent`, `queued`, `running`, `interrupted`, `failed` or `done`.

## Events and failure codes

Events have `protocol: 1`, `step`, and `state`. The steps are `reach`, `look`, `get`, `setup`, `start`, and `identity`. The states are `started`, `progress`, `done`, and `failed`. A failed event has a `code`. Subprocess diagnostics are kept in the setup status and the systemd journal. Setup only enables the workspace service after configuration finishes, and verifies the private API identity before reporting success.

| Code | What the desktop can say |
| --- | --- |
| `UnsupportedOS`, `UnsupportedArchitecture` | Choose a supported 64-bit Linux server. |
| `NoSystemd`, `NoUserManager` | Choose a systemd host with a working user login session. |
| `CannotDownload` | The server could not fetch the archive. Try uploading it from the desktop. |
| `SignatureMismatch`, `ReleaseExtractionFailed` | The release could not be authenticated or unpacked. Stop and verify the release source. |
| `NotEnoughDisk`, `DiskUnavailable` | Check the server’s available disk space. |
| `LockHeld` | Setup is already running. Reconnect to its status. |
| `SetupLaunchFailed`, `InstallFailed`, `ServiceFailedToStart`, `IdentityMismatch` | Show the recorded stage and diagnostics. The user can resume where setup stopped. |
| `DedicatedUserRequired`, `AccountConflict`, `AccountCreationFailed`, `AccountKeyFailed`, `AccountLingerFailed`, `InvalidPublicKey` | Show the account or public-key issue before connecting again. |
| `InvalidRequest`, `InvalidLogin`, `UnsafeState`, `SetupNotFound` | Check the operation, login, or setup state before retrying. |

Once setup returns the workspace identity, use the SSH connection to open that workspace. The default launcher is `${XDG_DATA_HOME:-$HOME/.local/share}/althar-host-program/launcher`.

## In a WSL distro

On Windows, the desktop sets a workspace up in a Linux distro under WSL 2 on the same PC, with the same protocol and the same events. WSL is the way in, so there's no host key, no SSH key and no password for root: what a server's administrator does by hand, the desktop does itself and says each step. Each script goes to `wsl.exe --distribution <distro> [--user <user>] --cd ~ --exec /bin/sh -s` on stdin, with its operation and arguments set before it (`set -- <operation> <arguments>`), because Windows caps wsl.exe's command line at 32,767 characters and a signed manifest goes past it. wsl.exe gets `WSL_UTF8=1`; a WSL from before it answers in UTF-16, which the desktop reads too. [Setup in a distro](../../desktop/src/main/workspaces/wsl/wslSetup.ts)

1. **Start the distro and find its user.** Run `id -un && id -u` as the distro's default user. This starts a stopped distro. The desktop keeps it running while it's open, so the workspace runs as long as Althar does.

2. **Make it ready, as root.** Send `wsl.sh prepare <login>` as `--user root`. It checks that systemd runs in the distro, turns lingering on for the login, and waits for the login's user manager. If the default user is root, it makes a user of its own, `althar`, as `root-login` does on a server, and continues as that user: `setup done` reports `login: "althar"`, and every later step runs `--user althar`. An existing `althar` that Althar didn't make produces `AccountConflict`.

   If systemd is off, the desktop can turn it on. `wsl.sh wsl-conf` prints the distro's `/etc/wsl.conf`. The desktop sets `systemd=true` in its `[boot]` section, keeps every other line, and sends the whole file back as base64 to `wsl.sh systemd <base64>`. Then it runs `wsl.exe --terminate <distro>`, so the distro starts again with systemd. If systemd is on in `wsl.conf` but the distro hasn't restarted since, `prepare` fails with `SystemdPending`. The desktop offers to restart the distro.

3. **Set it up, as the user.** Run `ssh.sh`'s steps from `probe` onwards, as on a server. Each script runs with `XDG_RUNTIME_DIR=/run/user/$(id -u)`, because WSLg points it at a folder where `systemctl --user` finds nothing. The distro downloads the release itself. After `CannotDownload`, the desktop fetches and checks the archive, runs `prepare-upload`, and copies the archive to the returned `uploadPath` through `/mnt` (`wslpath -u`). It then completes with `install upload`, without asking.

4. **Open it.** Its connection runs the launcher through wsl.exe, as the same user, and starts `althar-host.service` first if it isn't running (`systemctl --user start` waits until the service is ready). [WSL transport](../../../packages/transport-node/src/wsl/wsl.ts)

In a distro, `NoSystemd` and `SystemdPending` mean systemd is off, or on but not started yet, and `NoUserManager` means lingering is on but no user manager came up. The desktop adds its own codes for what wsl.exe says: `WslNotInstalled` (WSL isn't installed), `WslWontStart` (WSL or the distro won't start) and `WslDistroMissing` (the distro was removed or renamed).

## Workers

A worker installs from the same signed release a workspace does, with the same script, through operations named `worker-…`. Its program goes in `${XDG_DATA_HOME:-$HOME/.local/share}/althar-worker-program` and its own files in `…/althar-worker`, beside any workspace on the same login. The desktop runs these in order from **Settings › Computers › Add a worker** (`apps/desktop/src/main/workspaces/workerSetup.ts`):

1. `probe`, and `root-login <public-key>` for a root login, exactly as for a workspace. A regular login whose `look done` says `linger: false` then gets `worker-linger`: it turns lingering on with `sudo -n` where it may, and otherwise fails `look` with `LingerOff` and the `command` for the administrator, before anything is installed. A worker is a user service, and without lingering it stops when the login ends.
2. `worker-install download|upload …`, with the same arguments as `install` (and `worker-prepare-upload` before an upload). Once the release is staged and checked, it points `current` at it and runs `althar-host worker install`, which makes the worker's own P-256 key where it has none and reports `key done` with `publicKey` (SPKI DER, base64url) and `release`.
3. The desktop's window has its home sign that key (`AddWorker`) and gets the worker's grant: its ID, the workspace's ID, the workspace's authority certificate, the worker's certificate, the name the workspace's certificate carries, its port and the addresses it may be reached at.
4. `worker-enroll <grant-base64url> <here>`. `here` is `1` where the window's workspace is the computer running SSH, so the address the login came from goes first. It writes the grant, the agents (from the release, for any project the workspace grants), and the `althar-worker.service`, `althar-worker-check.service` (its check, which each start of the service runs) and `althar-worker-update.service` (its update to the release its home names as it connects) user units, starts the worker, and reports `start done` with `agents`, each with `signedIn`.

5. The enroll ends with the worker's check (`althar-host worker check`): it links the release's own bubblewrap, ripgrep and socat (`tools/bin`) into the worker's `bin`, starts bubblewrap as a run would (in a user unit with no new privileges), lists the tools on its PATH, and starts each signed-in agent once, which says its models. It reports `check done` with `sandbox` (`starts`, or `problem` and the `fix` an administrator runs), `tools` and `agents`, and keeps it in `readiness`, which the worker sends its home. `worker-check` runs it again; `worker-sandbox` runs the fix with `sudo -n` where the login may, then checks again, and otherwise fails with `NeedsAdministrator`. A root login's `root-login` writes the AppArmor rule itself where the kernel restricts user namespaces (`sandboxRule` in `setup done`).

Later, `worker-agents` lists which agents are signed in again, and `worker-check` checks the worker as its setup did, each signed-in agent started once (the window's Check after a sign-in in a terminal runs it, so an agent that can't say whether it is signed in is proven by starting); `worker-reach <worker-id> [<host:port>…]` asks the worker whether its home takes it (`althar-host worker reach`): where the computer is enrolled as another worker now, as with another workspace, it fails with `OtherEnrollment`, trying, writing and starting nothing; else it gives the worker the addresses passed, the workspace's now, first (where that changed them, the worker tries them as it tries its home next, and its service is started where it isn't running, never started again where it is, since it may hold runs it kept going), then tries each address its enrollment names at once as its own connection is made (TCP, TLS by its workspace's authority with its own certificate, then the workspace's first HTTP/2 settings) and reports `reach done` with `tried` (each `address` and its `result`: `answered`, `no-answer`, `refused`, `no-route`, `no-name`, `not-home` (something else answers there), `rejected` (its home didn't take its certificate, with TLS's word in `detail`) or `failed`) and `own` (its `addresses`, and whether it is on `tailscale`), which the window says as why it hasn't connected and what to do; and `worker-sign-in <agent> browser|device` runs an agent's own sign-in. Its steps come as JSON lines (`kind`: `browser`, `device`, `open`, `refused`, `done`, `failed`); a code the browser's page shows goes back on stdin as `{"paste":"…"}`, and `{"cancel":true}` stops it. The desktop sends the script as the SSH command for this one, so stdin stays free.

`worker-sign-in <agent> <browser|device>` signs an agent in, its input left open. Its steps come as `sign-in` lines, by `kind`; a code pasted back goes in as `{"paste":"…"}`, and `{"cancel":true}` stops it. Where the agent's page sends the browser back to the agent's own loopback on the worker, its `open` and `browser` lines say `callback: true`: the desktop takes the browser's request on this computer and sends `{"callback":"/?…"}`, its path and query, and the worker asks its agent and answers `called-back` with `status` and, where there is one to show, `page`. It takes only the page's own path and `state`, once, and says `400` for anything else.

**Without SSH**, the release publishes this script as `althar-worker.sh` and the release's public key as `althar-host-release.pub`. `sh -s -- join <code>` takes the newest release for the machine's architecture from beside the script, checks the archive's size and digest against its manifest, installs it as `worker-install download` would and enrolls with the code (`althar-host worker join`). Once enrolled, it tries its own connection on the worker port, and fails with `JoinedUnreachable` where only the enrollment port got through. Where no address the code gives answers, it stops saying each one and what came back, the machine's own network and whether it is on Tailscale, and what to do, as a plain line on stderr beside its JSON. Set `ALTHAR_RELEASE_BASE` to take them from elsewhere.

Further failure codes: `LingerOff`, `NoWorker` (the release carries no worker), `WorkerNotInstalled`, `InvalidCode`, `NoKey`, `WrongKey` (the workspace signed another key), `Expired`, `Refused` and `Unreachable` (a code's workspace refused or couldn't be reached).
