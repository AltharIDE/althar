# Althar desktop, everything outside the renderer: an inventory for a GPUI port

Surveyed read-only at `/home/user/althar` on 2026-12-20, Electron 44.10.0, `@althar/desktop` 0.12.0. The folders covered are
`apps/desktop/src/{main,preload,channels,connection,runtime,speech,computer,overlay,startup,workspaces,logs}`, which is every
non-renderer folder under `apps/desktop/src`. The doc also covers `apps/desktop/{scripts,flatpak,resources}` for packaging, and
`apps/host` and `apps/cli` for other ways the runtime is hosted. Paths are relative to `apps/desktop/src` unless they begin
with `apps/` or `packages/`.

Docs read first: `AGENTS.md`, `apps/desktop/ARCHITECTURE.md` ("Processes", "How they talk", "The main process"),
`docs/architecture/02-desktop-runtime.md`.

---

## 1. Process model

### 1.1 Every process the desktop app starts

| # | Process | Started by / how | Entry | Given | Talks over | Lifetime |
|---|---|---|---|---|---|---|
| 1 | **Main** (Electron browser process) | OS / launcher; `package.json` `main` = `dist/main/main.js` built from `main/boot.ts` | `main/boot.ts` → `main/main.ts` | argv (`althar://` link, `--hidden` at login on Windows), env (`ALTHAR_PROFILE` …) | Electron IPC to renderers; `parentPort`/`MessagePort` to utility processes | App lifetime; single-instance lock per user-data folder |
| 2 | **Window renderer**, one per Althar window | `new BrowserWindow` (`main/windows/windows.ts:237`), `loadFile(renderer/index.html)` | `renderer/main.tsx`, preload `preload/preload.cjs` | `additionalArguments`: desktop chrome JSON (`CHROME_ARG`), `NO_SETUP_ARG`, `APP_VERSION_ARG` (`windows.ts:146-151`); partition `persist:althar-home-<id>` for a remote workspace (`ipc/policy.ts:8`) | IPC through the preload (§2); **a MessagePort straight to the runtime** (or to its workspace's connection process), handed over on every `dom-ready` | Until closed; a window can be "parked" (hidden, still connected) behind another (`windows/windowPlaces.ts`) |
| 3 | **Edge island renderer** (only on a Mac with a notch) | `new BrowserWindow` (`main/edge/edgeWindows.ts:183`) | `renderer/edge.html?place=island`, same preload | notch size in query | IPC + its own runtime MessagePort (`runtime.connect`) | Shown while Althar isn't in front; rebuilt when the screens change |
| 4 | **Tray sheet renderer** | `new BrowserWindow` (`edgeWindows.ts:302`), made lazily on pointer-enter (mac) / mouse-move (win) / click (linux) | `renderer/edge.html?place=menu` | — | IPC + its own runtime MessagePort | Destroyed 3 min after it was last hidden (`SHEET_KEPT`, `edgeWindows.ts:81`; about 65 MB each on Linux) |
| 5 | **Page views** (ADR-100), one per owner (task or project) | `new WebContentsView` (`main/browser/pages.ts:502`), laid over a window with `contentView.addChildView` | any http(s) site; overlay+driver injected into isolated world 7301, agent `evaluate` into world 7302 | partition `persist:task-<id>` (or the project's), no preload, sandbox | Main only: CDP through `webContents.debugger`, `executeJavaScriptInIsolatedWorld`, `capturePage` | At most 3 kept alive hidden (`KEPT_HIDDEN`, `pages.ts`); outlive window reloads; cookies cleared by policy |
| 6 | **Canvas views** (ADR-104), one per thread showing a canvas | `new WebContentsView` (`main/canvases/views.ts:221`) | `althar-canvas://…` served per project partition; ground/chip scripts injected in isolated worlds | project canvas partition, no preload | Main only | While shown |
| 7 | **Offscreen screenshot window** (agents' `screenshot` tool) | `new BrowserWindow({ offscreen: true })` (`main/browser/screenshotWindow.ts:42`) | the URL asked for | own non-cached session, muted, permissions refused | Main only | Per shot |
| 8 | **Canvas drawing window** (board download as PNG/JPG/PDF/SVG) | `new BrowserWindow({ offscreen: true })` (`main/canvases/download.ts:196`) | canvas board | canvas session; `printToPDF` / capture | Main only | Per download |
| 9 | **Worker preview window** | `new BrowserWindow` 1080×740 (`main/browser/workerPreview.ts:89`) | loopback tunnel to a run on a worker | `worker-preview:<uuid>` partition, secret header injected (`webRequest.onBeforeSendHeaders`) | Main only | Until closed |
| 10 | **Runtime** (Node in an Electron utility process) | `utilityProcess.fork(dist/runtime/runtime.js, [], { serviceName: 'Althar runtime', stdio: 'pipe', env })` (`main/runtimeProcess/runtimeProcess.ts:144`) | `runtime/boot.ts` → `runtime/runtime.ts` → `startHost` (`@althar/runtime/host`) | env, see §1.2 | `process.parentPort` (JSON messages + transferred MessagePorts); stdout/stderr piped into `runtime.log` | Restarted after a crash (at most 3 a minute, `runtimeProcess/restarts.ts`); `{type:'shutdown'}` at quit, killed after 20 s |
| 11 | **Speech** (dictation, ADR-017) | `utilityProcess.fork(speech/speech.js, { serviceName: 'Althar speech', stdio: 'inherit' })` (`main/system/dictation.ts:110`) on first dictation | `speech/speech.ts`, sherpa-onnx native addon (`sherpa-onnx-node`) | `ALTHAR_SPEECH` (model folder), `ALTHAR_FAKE_SPEECH` | parentPort request/answer by id, plus download progress events | Killed after 10 min idle (`IDLE`, `dictation.ts:52`) |
| 12 | **Computer use helper** | `utilityProcess.fork(computer/worker.js, { serviceName: 'Althar Computer Use' })` (`main/computer/worker.ts:45`) for each computer-use session | `computer/worker.ts` → `computer/native.ts` → `@trycua/cua-driver` (Rust-backed N-API) + `sharp` | only desktop env vars (`DESKTOP_ENV` regexp) plus `CUA_DRIVER_RS_ENABLE_WAYLAND=1`, `DO_NOT_TRACK=1` | parentPort `{id, call}` / `{id, value|error}`; stdout/stderr drained and not logged | A call over 20 s stops it; stopped on lock, sleep, display change, quit, last window closed, Cmd/Ctrl+Shift+Esc |
| 13 | **Workspace connection**, one per window on a remote/SSH/WSL workspace, plus pairing, inspecting, attention, pictures and server-adding connections | `utilityProcess.fork(connection/connection.js, { serviceName: 'Althar workspace connection' })` (`main/workspaces/main.ts:123`), at most 24 at once | `connection/connection.ts` + `connection/bridge.ts` (`@althar/transport-node`) | stripped SSH env (`sshEnvironment`), `ALTHAR_LOCALE_IN_USE`, `FLATPAK_ID`, `ALTHAR_SSH_TOOLS` (dev) | parentPort `{type:'connect'|'inspect'|'pair'|'disconnect'}`; the window's MessagePort is piped straight to SSH stdio / `wsl.exe` stdio / pinned HTTPS-WSS | Per window (ends with navigation or close); never stops the remote workspace |
| 14 | Chromium's own: GPU process, network service, audio service (while the window records), storage and other utility processes | Electron | — | — | — | The spike measured main 105 MB, window 185, GPU 36, network 26, helpers 28 (`/home/user/gpui-spike/RESULTS.md`) |
| 15 | Short-lived programs main runs | `execFile`/`spawn` | `osascript -l JavaScript` (notch, `edge/edge.ts:153`), `gdbus` (tray watcher, portal reads, `gdbus monitor` for scheme), `xprop`, `gsettings` (`windows/desktopChrome.ts:520`), `reg query` (Windows taskbar theme, `colorScheme.ts:299`), `afplay` (sounds), `sips` (HEIC → JPEG), `ssh` (workspace/worker setup, `workspaces/setup.ts:911`, `workerMain.ts:77`), `wsl.exe` and `reg.exe` (`workspaces/wsl/`), `taskkill.exe` (WSL keeper), `scutil` (computer name, in the runtime) | — | — | — | One-off, except the `gdbus monitor` child (follows the colour scheme, restarted with backoff) and the WSL keeper (`wsl.exe … sleep`, one per distro with a saved workspace) |

The runtime's own children are outside main's scope but belong in the picture. They include agent adapters
(`claude-agent-acp`, `codex-acp`) running on the **Node 24.21.0 that the packaged app ships** in `resources/node/bin/node`,
named to the runtime as `ALTHAR_NODE`. The runtime also starts Claude Code's `claude` (Bun) and `codex` binaries, git,
gh/glab, MCP servers, terminal shells through `node-pty`, the Windows Job-Object keeper (C#), a
bubblewrap probe for Claude's sandbox on Linux, and `flatpak-spawn --host` inside a Flatpak.

The runtime also listens on several sockets:
- a loopback tool server (`host.toolPort`);
- the worker port (mTLS), opened on demand;
- the phone HTTPS listener on `0.0.0.0:6769`, while phones are let in (`runtime/phones.ts:23,127`);
- the private CLI socket (a Unix socket or named pipe), whose descriptor is `<profile>/api/endpoint.json` (`runtime/localSocket.ts`);
- the outbound relay link to Althar Cloud (`runtime/relay.ts`).

### 1.2 How the runtime is started and spoken to

**Start** (`runtimeProcess.ts:141-280`): `utilityProcess.fork` with `env = {...process.env, …}` plus:

| Variable | Value |
|---|---|
| `ALTHAR_PROFILE` | profile folder (`places/locations.ts`: `~/Library/Application Support/Althar` on macOS, `$XDG_DATA_HOME/althar` or `~/.local/share/althar` elsewhere, Windows included; `packages/runtime/src/kit/files/locations.ts:23`) |
| `ALTHAR_WORKTREES`, `ALTHAR_CHOSEN_WORKTREES` | default task-folder root, and the folder chosen in Settings (checked by the runtime each time it makes a task folder) |
| `ALTHAR_APP_VERSION` | `app.getVersion()` |
| `ALTHAR_LOCALE_IN_USE` | locale main chose |
| `ALTHAR_LOGS` | log folder (`app.getPath('logs')` or `<profile>/logs`) |
| `ALTHAR_COMPILE_CACHE` | `<userData>/compile-cache` (Node's module compile cache) |
| `ALTHAR_LAG_LOG=1` | event-loop lag logging |
| `ALTHAR_ACCOUNTS` | `1`/`0`, from the `accounts` feature flag |
| `ALTHAR_NODE` (packaged only) | `resources/node/bin/node(.exe)`, the Node the agent adapters run on |

Then main:
1. makes a `MessageChannelMain` and posts `{type:'connect', role:'internal'}` with one end, used by main's own RPC client.
   That client runs `WatchAttention` (`runtimeProcess/runtimeAttention.ts`) for notifications, the badge count and keep-awake.
2. polls `net.isOnline()` every 2 s and posts `{type:'online'}` on each change (`runtimeProcess/online.ts`).
3. once preferences are read, posts `{type:'load'}` (meter) and `{type:'command-line'}` (opens or closes the CLI socket).
4. posts `{type:'first-screen'}` once the first window has drawn. The runtime defers background work (`AfterOpen`) and network
   fetches until then.

**Parent-port protocol** (JSON-ish structured-clone messages). This is everything main and the runtime say to each other
outside the API:

| Runtime → main | Purpose | Main side |
|---|---|---|
| `startup-stage`, `runtime-ready`, `listening {ports}` | launch stages shown in every window; Althar's own ports, which canvases may not reach | `runtimeProcess.ts:186-200` |
| `seal` / `open` `{requestId, value}` | the runtime's secrets are sealed by main with the OS keychain (safeStorage) | `system/sealing.ts`, answered `{type:'sealed'}` |
| `screenshot {requestId, shot}` | agent screenshot drawn offscreen with Chromium | `browser/main.ts` → `screenshot-taken` |
| `page`, `page-cancel` | lead or coordinator driving the page beside a conversation | `browser/bridge.ts` → `page-done` |
| `computer`, `computer-cancel`, `computer-turn-ended` | computer use | `computer/main.ts:69` → `computer-done` |
| `settled {owners}`; `settled-among` (answer) | tasks done and projects removed, so page cookies, canvases and computer sessions go | browser, computer |
| `facts`, `names`, `work`, `own-servers`, `own-skills` (answers to main's asks) | Report a problem, crash-report masking, Quit's question, offering this computer's MCP servers and skills to a remote workspace | `report/reports.ts` `factsAsker` |
| `folder-allowed {requestId, grant}` | grant for a folder main picked | `runtimeProcess.ts:230` |
| `usage {usage, usageAt}`, `crash {crash}` | usage data and crash reports, sent from main | `diagnostics/usage.ts`, `diagnostics/crashes.ts` |
| `store-failed {stopped, backup, reason}`, `profile-in-use {reason}` | store can't be served: every window shows `UpdateStoppedView` or `ProfileInUseView` (`renderer/main.tsx:112-113`) instead of a port | `runtimeProcess/storeFailure.ts` |

| Main → runtime | Purpose |
|---|---|
| `connect` (+ port; `role:'internal'` or default `window`) | each client connection |
| `shutdown` | interrupt the program's scope: every session stopped and recorded |
| `first-screen`, `language {locale}`, `online`, `load`, `accounts`, `command-line`, `task-root {chosen}` | state |
| `allow-folder {requestId, path}`, `facts`, `names`, `work`, `own-servers`, `own-skills`, `settled-among` | asks |
| `sealed`, `screenshot-taken`, `page-done`, `computer-done` | answers |

**How the window reaches the API.** On every `dom-ready` (`windows.ts:283`), `runtime.connect(window)` creates a
`MessageChannelMain`, posts `{type:'connect'}` with `port1` to the runtime, and hands `port2` to the page through
`webContents.postMessage('althar:port', null, [port])` (`ipc/ipc.ts:63`). The preload forwards it with
`window.postMessage('althar:port', '*', ports)` (`preload/preload.ts:61`). The runtime runs `host.serve(emitterPort(port),
'window')` on a fiber of its own for each port (`runtime/runtime.ts:420-427`).

The protocol on the port is Effect RPC's worker protocol with structured-clone values. The client sends `[0, request]` or
`[1]` to close; the server answers `[0]` when listening, then `[1, response]` with `Request | Ack | Interrupt | Ping | Eof`
and `Chunk | Exit | Defect | Pong | ClientProtocolError` (`packages/contracts/src/protocol/transport.ts`). The contract has
**352 RPCs, `apiVersion` 2, 428 schema `$defs`**, all snapshotted in `packages/contracts/api.schema.json` (1.05 MB). Main
never sees or relays API traffic for this computer's windows. For a remote workspace the port goes to the window's connection
process instead, which pipes it byte for byte to SSH, WSL or HTTPS.

**The private socket is not an alternative for the window.** `listenLocal(profile, {admin:false})` publishes
`<profile>/api/endpoint.json` with a per-opening secret, but grants the restricted **`socket`** role. That role cannot answer
permissions or questions, push, merge, post a review, widen what agents may do, or make `admin` calls
(`docs/architecture/02`, "Local transport"). The window needs the `window` role, which only `host.serve(port, 'window')`
gives. So a native client must get its connection from whatever hosts the runtime, not from the socket.

### 1.3 Other hosts of the same runtime

The runtime package imports nothing from Electron. `startHost(options)` in `packages/runtime/src/host.ts` is the one port
every host uses: it returns `serve(port, role)`, `listenLocal`, `listenNetwork`, `serveRelay`, `allowFolder`, `online`,
`meter`, `accounts`, the `usage`/`failures`/`settling` streams, `work`, `facts`, `names`, `ownServers` and `ownSkills`.

| | Desktop (`src/runtime/runtime.ts`, 575 lines + 20 helper files) | Linux host `althar-host serve` (`apps/host/src/workspace/workspace.ts:84`) | CLI `althar <folder> --task` (`apps/cli/src/local/local.ts` `startLocal`) |
|---|---|---|---|
| Process | Electron utility process | Node under a systemd user unit | in-process with the CLI |
| Client connection | MessagePort per window, role `window`; one `internal` | `listenLocal` with `admin` (for its operator, `connect-stdio` over SSH), `listenNetwork` (HTTPS/WSS, device challenge), relay | in-process `MessageChannel`, role `command_line` |
| Secrets | `Secrets.sealed(profile/secrets)`; main seals with safeStorage (OS keychain) | own vault: AES-256-GCM, master key delivered by systemd (`service/vault.ts`); **refuses desktop ciphertext** | none |
| Network fetch | Electron `net` (Chromium: Mac keychain certificates, system proxy; `runtime/appFetch.ts`) | Node fetch | Node fetch |
| GUI callbacks (`HostConfig`) | `openTerminal` (Terminal.app, mac only), `openUrl`, `editors` list/open, `screenshot`, `page`, `computer`/`computerEnded`, `canvasTokens`, `ownComputer` | none (`loopbackSignIn:false`) | none |
| Flatpak device bridge | `onDevice`/`probeRoot` (`runtime/onDevice.ts`) | — | — |
| First-screen gate | `AfterOpen` = first-screen deferred | none | none |
| Phones / relay | `phonesIn` (Bonjour name, port 6769, self-made TLS), `relayIn` (Althar Cloud pass) | configured network listener and relay | — |
| Workers | `workersForProfile`, transport loaded lazily | `listenWorkers` always | — |
| Fakes for e2e | `fakeAgents.ts`, `fakeConnectors.ts` (demo or GitHub), memory secrets, fake plan, pressure, machine, failing migration | none | none |
| Reports to its host | usage, handled failures, settled owners, store failure, profile in use, facts, names, work, own servers and skills | journal | stdout |
| Other | load meter of the app's process tree (`load:{app: process.ppid}`), lag log, compile cache, live language, live task-root, model facts from OpenRouter, storage sizes, `agents.log` | journal stderr, login-shell environment, signed releases, `enrollOwner` | — |

### 1.4 Could a non-Electron app start the same runtime?

**Yes, with a new Node entry and no change to `packages/runtime`.** The desktop host file depends on Electron in exactly two
places:
- `import { net } from 'electron'` (`runtime/runtime.ts:14`, `appFetch.ts`);
- `process.parentPort`, for the control messages and the transferred MessagePorts (`runtime.ts:76-80`). `speech/speech.ts`,
  `computer/worker.ts` and `connection/connection.ts` also use `process.parentPort`.

The packaged app already ships Node 24.21.0 (`scripts/node.ts:17`). That version has `node:sqlite`, which the store uses
(`persistence-sqlite` uses `DatabaseSync`). The runtime's native addons (`node-pty` 1.1.0, `sharp`; also `sherpa-onnx-node`
for speech and `@trycua/cua-driver` for computer use) are N-API, so they should load on plain Node. I did not verify this
against the packaged binaries.

A GPUI app would therefore:
1. spawn `node runtime-host.js` with the same env, on the bundled Node;
2. replace `parentPort` with a framed control channel on stdio or an extra fd;
3. replace "transfer a MessagePort" with one framed byte stream per client. `packages/transport-node` already has `streamPort`
   (4-byte big-endian length plus `encodeWire` JSON envelope, `packages/contracts/src/protocol/wire.ts`). It is what
   `connect-stdio` uses over SSH. The new entry would call `host.serve(streamPort(...), 'window')`;
4. replace Electron `net` with Node fetch plus `--use-system-ca` and proxy settings handed in, or with a fetch bridged back to
   Rust (reqwest with `rustls-platform-verifier`);
5. answer `seal`/`open`, `screenshot`, `page` and `computer` itself, or keep helpers for them;
6. speak Effect RPC in Rust over that stream. The schemas are in `api.schema.json`, which suits code generation.

What the native client loses against an Electron window: nothing on the runtime side. Everything in §1.3's "Desktop" column
that is a GUI callback has to be re-provided by the Rust side or by a helper.

---

## 2. Channels (`channels/channels.ts`, 333 lines)

**170 entries, 163 distinct names**, in four interfaces:

| Kind | Count | Electron mechanism |
|---|---|---|
| `Asks` (window asks, main answers) | 117 | `ipcRenderer.invoke` / `ipcMain.handle` |
| `Reads` (synchronous, before first frame) | 3 | `sendSync` / `event.returnValue` |
| `Says` (window tells main, no answer) | 20 | `send` / `on` |
| `Tells` (main tells window) | 30 | `webContents.send` / `ipcRenderer.on` |

Seven names appear in two interfaces: `maximized`, `full-screen`, `update`, `awake-refused`, `workspaces-open` and
`workspaces-overview` (Asks + Tells), and `canvas-ground` (Says + Tells). Only `ipc/ipc.ts` (63 lines: `answer`,
`answerLocal`, `answerNow`, `hear`, `hearOnce`, `stopHearing`, `tell`, `handPort`) and `preload/ipc.ts` (24 lines) touch IPC.
`answerLocal` refuses windows that are on another computer's workspace (`ipc/policy.ts`). The preload exposes about **190
members** as `window.althar` (the window's `Host`, `renderer/data/Services.tsx`). The edge pages share the same preload.

In a GPUI app these become in-process calls. Main, window and edge collapse into one process. What a channel enforces today
(remote-workspace windows can't reach local files, credentials or the clipboard) becomes a check in Rust.

Handler line numbers are in `main/`. "L" marks `answerLocal`, which works only for this computer's windows.

### 2.1 Workers over SSH: 9 Asks, 2 Tells (`workspaces/workerMain.ts`)
| Channel | Kind | Payload → answer | Handler | What main does |
|---|---|---|---|---|
| `althar:workers-release` | Ask | `(fresh)` → `WorkerReleaseState` | `workerMain.ts:111` | finds the worker release built beside this app (GitHub, signed), cached unless `fresh` |
| `althar:workers-setup` | Ask | `()` → `WorkerSetup\|null` | `:120` | current add-a-worker setup |
| `althar:workers-set-up` | Ask | `(target, here)` | `:124` | starts setup over `ssh` (spawned) |
| `althar:workers-setup-act` | Ask | `(action)` | `:129` | continue, retry or cancel a step |
| `althar:workers-agents` | Ask | `(ssh)` → agents | `:153` | asks the worker which agents it has |
| `althar:workers-check` | Ask | `(ssh)` → sandbox check | `:157` | worker's sandbox check |
| `althar:workers-reach` | Ask | `(ssh, workerId, addresses?)` → `WorkerReachFound` | `:161` | how the worker reaches its home |
| `althar:workers-sign-in` | Ask | `(ssh, agent, 'browser'\|'device')` | `:166` | agent sign-in on the worker |
| `althar:workers-sign-in-act` | Ask | `({paste}\|{cancel})` | `:171` | pastes a code or cancels |
| `althar:worker-setup` | Tell | `WorkerSetup\|null` | `:84` | setup progress to every window |
| `althar:worker-sign-in` | Tell | `WorkerSignInEvent` | `:85-88` | sign-in events; `open` events also `shell.openExternal` |

### 2.2 Workspaces (remote, SSH, WSL, pairing): 30 Asks, 1 Say, 6 Tells (`workspaces/main.ts`)
| Channel | Kind | Payload → answer | Handler | What main does |
|---|---|---|---|---|
| `workspaces-state` | Ask | → `WorkspaceState` | `main.ts:256` | the asking window's workspace and connection |
| `workspaces-list` | Ask | → `RemoteWorkspace[]` | `:257` | saved workspaces (`homes.json`) |
| `workspaces-pairing-info` | Ask | `(code)` → `PairingInfo` | `:261` | decodes a pairing code (home, HTTPS origin, cert pin) |
| `workspaces-pair` | Ask | `(code, name)` | `:268` | pairs: pending device key sealed in the keyring first, then exchange in a connection process |
| `workspaces-answer-permission` | Ask | `(PermissionApproval)` | `:298` | signs an approval with the device key, then opens an approval page in the browser (`shell.openExternal :292`) |
| `workspaces-enroll-approval-key` | Ask | `()` | `:308` | enrolls an approval key the same way |
| `workspaces-overview` | Ask + Tell | → `WorkspacesOverview` | `:333` / tell `:180` | Manage workspaces data, pushed as it changes |
| `workspaces-inspect` | Ask | `(SetupTarget)` → `CheckedWorkspace` | `:316` | probes an SSH host or WSL distro in a connection process (`inspect`) |
| `workspaces-connect` | Ask | `(checkId, name, folder?)` | `:317` | saves and opens a checked workspace |
| `workspaces-wsl` | Ask | `(fresh)` → `WslLook` | `:322` | WSL distros from the registry (`reg.exe`) and `wsl.exe`; Windows only |
| `workspaces-save` | Ask | `(checkId, name)` | `:337` | saves without opening |
| `workspaces-open` | Ask + Tell | `(id, projectId?, fresh?, apart?, folder?)` | `:338` / tell `windows.ts:504` | opens the workspace in place of the asking window, or apart; the Tell asks a window to open Manage workspaces (menu Cmd/Ctrl+Shift+H) |
| `workspaces-rename` | Ask | `(id, name)` | `:341` | |
| `workspaces-relays` | Ask | `(names[])` | `:343` | keeps the workspace's relay names |
| `workspaces-change` | Ask | `(id, checkId)` | `:349` | changes the target |
| `workspaces-forget` | Ask | `(id)` | `:350` | removes credentials; holds the sealed record 30 s for Undo; releases the WSL keeper |
| `workspaces-restore` | Ask | `(id)` | `:377` | Undo of forget |
| `workspaces-cancel` | Ask | `()` | `:461` | cancels an inspect or pair in progress |
| `workspaces-setup` / `-set-up` / `-setup-act` | Ask | setup of a new workspace over SSH or WSL | `:402` / `:406` / `:414` | runs the host bootstrap through `ssh` or `wsl.exe` (`workspaces/setup.ts`, 1,029 lines) |
| `workspaces-reconnect` | Ask | `()` | `:701` | redials the window's workspace |
| `workspaces-update` / `-update-check` | Ask | `(accept?)` / `()` | `:437` / `:440` | updates the remote host release over SSH (`workspaces/update.ts`) |
| `workspaces-release` | Ask | `(fresh)` → `HostReleaseNews` | `:444` | newest host release from GitHub |
| `workspaces-this-computer-servers` / `-skills` | Ask | → `ServerHere[]` / `OwnSkill[]` | `:639` / `:640` | asks the local runtime (`own-servers`, `own-skills`) |
| `workspaces-add-this-computer-servers` | Ask | `(names, agents)` → `{cancelled?, failed}` | `:674` | confirms in a system `dialog.showMessageBox`, then adds over its own connection (`workspaces/servers.ts`) |
| `workspaces-editors` / `-open-in-editor` | Ask | → editors / `(editor, folder, file, line)` → bool | `:654` / `:655` | local editors that open SSH folders (VS Code remote and others), launched through `shell.openExternal` links |
| `workspaces-report` | Say | `(WorkspaceProject[])` | `:394` | the window's projects, kept for menus and notifications |
| `workspace-state` | Tell | `WorkspaceState` | `:152` | per window, as its connection changes |
| `workspace-setup` | Tell | `WorkspaceSetup\|null` | `:235` | setup progress |
| `workspaces-project` / `workspaces-new-project` | Tell | `(projectId)` / `(folder?)` | `windows.ts:425` / `:426` | opens a project, or New project, in a workspace's window |

### 2.3 The window itself: 2 Asks, 2 Says, 9 Tells
| Channel | Kind | Handler | What main does |
|---|---|---|---|
| `maximized` | Ask + Tell | `windows.ts:363`; tells `:269-270` | `isMaximized`; maximize/unmaximize events |
| `full-screen` | Ask + Tell | `:364`; tells `:272-273` | full-screen state (mac traffic lights) |
| `window` | Say `(close\|back\|minimize\|toggle-maximize)` | `:371` | window buttons drawn by the page; `back` swaps a parked window in again |
| `paste` | Say | `:366` | `webContents.paste()` (a terminal's Ctrl+V or Ctrl+Shift+V) |
| `port` | Tell (+ transferred MessagePort) | `ipc.ts:63` | runtime or workspace port, once per page load |
| `startup-stage` | Tell | `runtimeProcess.ts:131,285` | launch stage |
| `store-failed` | Tell `StoreFailure` | `runtimeProcess.ts:286` | sent instead of a port |
| `open` | Tell `(threadId, asked)` | `windows.ts:475,496` | from a notification, the edge, or computer use asking |
| `draft-link` | Tell `DraftLink` | `windows.ts:477` | `althar://new?project=…&text=…` |
| `chrome` | Tell `DesktopChrome\|undefined` | `windows.ts:134` | Linux desktop button layout, accent, theme |
| `report` | Tell | `main.ts:449` | Help › Report a problem from the menu |

### 2.4 Folders and files (grants, never paths): 13 Asks
| Channel | Payload → answer | Handler | What main does |
|---|---|---|---|
| `pick-folder` (L) | `('project'\|'account')` → grant | `places/folders.ts:49` | `dialog.showOpenDialog`, then `runtime.allowFolder` |
| `pick-folders` (L) | → grants | `:66` | multi-select for New project |
| `pick-place` (L) | `(name)` → grant | `:76` | folder to create a new repo in (`createDirectory`) |
| `grant-dropped` (L) | `(path)` → grant | `:91` | dropped folder; the preload reads the path with `webUtils.getPathForFile` |
| `wsl-folder` (L) | `(grant)` → `WslFolder\|null` | `:45` | `\\wsl.localhost\…` folders (Windows) |
| `attach` (L) | `(path)` → `Attached` | `:100` | file or folder attached to a message |
| `attach-pasted` (L) | → `Attached[]` | `:106` | file lists on the clipboard: `text/uri-list`, `NSFilenamesPboardType`, `public.file-url`, `FileNameW` (`places/attachments.ts`) |
| `find-repositories` (L) | → `FoundRepositories` | `:123` | scans the usual code places (`@althar/runtime/repositories`), ids only |
| `grant-found` (L) | `(id)` → grant | `:166` | |
| `clone-place` / `pick-clone-place` | → `{grant, where}` | `:138` / `:149` | where a clone goes |
| `open-folder-access` | → bool | `:131` | opens macOS Privacy › Files and Folders |
| `save-picture` | `(address, name)` → `PictureSaved` | `places/savePicture.ts:94` | `dialog.showSaveDialog`, writes the original from the artifact store |

### 2.5 Store, data places, task folders: 8 Asks
`try-again` (L, `runtimeProcess.ts:295`: stops the runtime and starts a fresh one when the profile is held), `show-backup`
(L, `:302`, `shell.showItemInFolder`), `storage-places` / `storage-show` (`places/places.ts:70-71`, `shell.openPath`),
`task-folders` (`:116`), `choose-task-folders` (L, `:119`, dialog, checked writable, posted to the runtime as `task-root`),
`default-task-folders` (`:142`), `show-task-folders` (`:145`).

### 2.6 Preferences, icon, sounds, clipboard: 12 Asks + 3 Reads + 1 Tell
| Channel | Handler | What main does |
|---|---|---|
| `preferences` / `set-preference` | `preferences/heldPreferences.ts:50,54` | 24 keys in `<profile>/desktop.json` (`preferences/appPreferences.ts`); each change is acted on in `main.ts:227-236` (login item, keep working on close, attention, appearance, language, meter, command line) |
| `claim-homes-experimental` | `heldPreferences.ts:48` | "workspaces are experimental" note, said once |
| `awake-refused` (Ask + Tell) | `attention/attention.ts:94`; tell `:91` | the system refused keep-awake |
| `set-feature-flag` / `feature-flags` (Tell) / `features-now` (Read) | `heldFeatureFlags.ts:48,46`; tell `main.ts:252` | developer feature flags, build from source only |
| `language-now` / `languages-now` (Reads) | `main.ts:213,215` | locale, synchronous |
| `app-icon` / `set-app-icon` | `system/system.ts:77,78` | Dock icon (`app.dock.setIcon`), seasonal icons that expire |
| `editor-picture` (L) | `:85` | an editor's icon (`createThumbnailFromPath`, `getFileIcon`) as a data URL |
| `sounds` / `play-sound` | `:95,96` | `/System/Library/Sounds/*.aiff`, played with `afplay`; `shell.beep()` elsewhere |
| `clipboard-token` (L) | `:100` | reads the clipboard text and returns it only if it looks like a token (`ghp_`, `glpat-` …) |
| `save-worker-snapshot` | `workspaces/workerWorkspace.ts:33` | copies a worker run's files to a folder chosen in a dialog |

### 2.7 Updates and the edge: 5 Asks, 3 Says, 2 Tells
`update` (Ask + Tell, `updates/updater.ts:170`; Tell from `main.ts:438`), `update-restart` (`:171`, only while no work runs),
`update-check` (`:172`). `edge` (`edge/edgeWindows.ts:504`, → `{place, notch, platform, tray}`), `set-edge` (`:505`).
Says from the edge pages: `edge-drawn` (`:510`, the island's drawn rectangle), `edge-size` (`:517`, sheet height),
`edge-open` (`:521`, open a thread in the window). Tell `edge-pointed` (`:229,242`, pointer over the island).

### 2.8 Notifications: 3 Asks + 2 Tells
`notifications-state` (`attention.ts:134`), `notifications-test` (`:137`), `notifications-settings` (`:147`: opens
`x-apple.systempreferences:com.apple.preference.notifications` or `ms-settings:notifications`). Tells: `notifications`
(`:66`) and `awake-refused`.

### 2.9 Dictation: 8 Asks + 1 Tell (`system/dictation.ts`)
`dictation-state` (`:198`), `-allow` (`:210`, `systemPreferences.askForMediaAccess('microphone')` on mac), `-download`
(`:215`), `-cancel` (`:222`), `-remove` (`:229`), `-prepare` (`:265`, warms the speech process), `-transcribe` (`:269`,
`(Float32Array samples, sampleRate)` → text; audio recorded by the renderer with `getUserMedia`), `-settings` (`:276`,
Privacy › Microphone or Sound input settings). Tell `dictation` (`:96`, download progress).

### 2.10 Report a problem: 3 Asks + 1 Say (`report/reports.ts`)
`report-open` (`:191`, `capturePage` of the window, starts gathering facts and logs), `report-preview` (`:230`), `report-send`
(`:236`, POST to the reports Worker with `net.fetch`, or a zip in Downloads plus a `mailto:`), `report-close` (Say, `:261`).

### 2.11 Diagnostics and launch: 4 Says
`startup` (`diagnostics/launch.ts:41`), `welcome-usage` (`diagnostics/usage.ts:69`, onboarding milestones as usage events),
`window-error` (`diagnostics/logs.ts:96` to `main.log`, and `crashes.ts:109` to crash reports), `window-frames`
(`logs.ts:79`, slow frames and presses).

### 2.12 Quit: 1 Say + 1 Tell (`quit/quit.ts`)
`quit-ask` (Tell `QuitQuestion|null`, `:125,138`), `quit-answer` (Say, `hearOnce :131`).

### 2.13 Computer use: 3 Asks + 1 Tell (`computer/ipc.ts`, main frame of Althar's own window only)
`computer-states` (`:19`), `computer-allow` (`:20`, the person's decision for a task's turn), `computer-control`
(`:24`, pause, resume or stop). Tell `computer-state` (`computer/main.ts:64`); in the `asking` phase it also opens the thread.

### 2.14 Pages beside the conversation: 15 Asks + 1 Say + 4 Tells (`browser/ipc.ts`)
`page-open` (`:59`), `pages-states` (`:65`), `page-show` (Say, every frame while the workbench is dragged: `(owner, rect,
'beside'|'tab')`, `:70`), `page-move` (`:77`, back, forward, reload or navigate), `page-viewport` (`:82`, device emulation),
`page-point` / `page-stop-pointing` (`:87,91`, point and comment overlay), `page-pins` (`:95`), `page-find` (`:101`),
`page-still` (`:108`, a picture of the page used while kit menus cover it), `page-cover` (`:112`), `page-outside` (`:116`,
open in the browser, or a download), `page-dismiss` (`:120`), `page-close` (`:124`), `page-clear` / `pages-clear` (`:128,132`,
cookies). Tells: `page` (state), `page-key` (keys pressed in the page that belong to the app), `page-opened`, `page-closed`
(`browser/main.ts:107-113`).

### 2.15 Canvases: 6 Asks + 8 Says + 1 Tell (`canvases/ipc.ts`)
Says: `canvas-show` (`:71`, `(threadId, target, rect)` every frame), `canvas-close` (`:78`), `canvas-reload` (`:93`),
`canvas-forget` (`:98`), `canvas-ground` (`:104`, ground commands), `canvas-chip` (`:110`), `canvas-clear` (`:137`). Asks:
`canvas-still` (`:83`), `canvas-cover` (`:88`), `canvas-pins` (`:120`), `canvas-find` (`:126`), `canvas-picture` (`:133`),
`canvas-download` (`:142`, save or open dialog; PNG, JPG, PDF (`printToPDF`) or SVG). Tell `canvas-ground`
(`canvases/main.ts:45`, what the person did on the ground).

---

## 3. Windows, menus, shortcuts, links

### 3.1 Windows and views
| Surface | Options | Lifecycle |
|---|---|---|
| **Main window** (`windows.ts:237`) | 1280×840, min 880×600, `show:false` until `ready-to-show`. Background `#f4f2ec` light or `#1c1a17` dark (`windowOptions.ts:20`), repainted on `nativeTheme` `updated`. **macOS**: `titleBarStyle:'hiddenInset'`, traffic lights at {16,14}. **Windows**: `frame:false`, buttons drawn by the page. **Linux**: frameless with page-drawn buttons in the desktop's style and order, or framed (WM title bar) only where an X11 WM can't move or resize a frameless window, decided once per run (`desktop.ts`, ADR-098); icon `cobalt.png` resized to 128 px. `sandbox`, `contextIsolation`, no Node; `backgroundThrottling` off only in quiet tests. | Opened at launch unless started at login; `activate` (Dock click) opens one if none. **Parking**: opening a workspace swaps windows in place, the old one hidden behind it; leaving full screen first (`windowPlaces.ts`, `takePlace`). An "apart" window opens offset by +28,+28. `setWindowOpenHandler` and `will-navigate` send links to the system browser (https, or local http; remote workspaces narrowed by `remoteExternalUrl`). Closing the last window hides its pages and computer use, then quits or keeps running (§3.6). |
| **Menu bar off mac** | `setMenuBarVisibility(false)` on every window (`main.ts:114`); the menu is kept for accelerators | |
| **Edge island** (mac with notch) | 600×640, `transparent`, `#00000000`, `frame:false`, `focusable:false`, `acceptFirstMouse`, `type:'panel'`, `alwaysOnTop` at `'pop-up-menu'` level, `hiddenInMissionControl`, `skipTaskbar`, `enableLargerThanScreen`, not movable or resizable. `setIgnoreMouseEvents(true,{forward:true})` until the pointer is over the drawn area, **polled every 80 ms** (`POINTER`, `edgeWindows.ts:85`). Shown with `showInactive`, over every Space and full-screen apps. | Hidden while an Althar window has focus. Notch found with `osascript -l JavaScript` and AppKit `NSScreen.safeAreaInsets` / `auxiliaryTopLeftArea` (`edge.ts:84-160`); looked for again 400 ms after display changes. |
| **Tray mark + sheet** | `Tray` with `mark[Yours]{Template\|Light\|Dark}.png` (template on mac; light or dark by panel scheme elsewhere; "Yours" adds a dot while something waits). Tooltip "Althar". Off mac a context menu: Open, "N waiting", Quit. Sheet 360×≤420 (height from its page), `frame:false`, shadow, rounded corners, raised paper colour; hides on `blur`. | Mac: the mark leaves the menu bar while an Althar window is in front. Linux: only where `org.kde.StatusNotifierWatcher` exists and `IsStatusNotifierHostRegistered` (asked with `gdbus`; stock GNOME has none, so no edge). Windows: mark colour follows `SystemUsesLightTheme` from the registry, read again on `nativeTheme` `updated`. |
| **Page views** | `WebContentsView`, white, `sandbox`, `contextIsolation`, `safeDialogs`, `spellcheck:false`, no `webviewTag`, `navigateOnDragDrop:false`, autoplay only after user activation. | Laid over the window at the rectangle the page sends each frame (`page-show`). Covered with a still image while the kit's menus overlap (`page-cover`/`page-still`). |
| **Canvas views** | same webPreferences; project canvas partition; `althar-canvas` scheme handled only in that partition; requests to Althar's own ports cancelled (`webRequest.onBeforeRequest`) | per thread |
| **Offscreen** screenshot and canvas-drawing windows, **worker preview** window | see §1.1 rows 7-9 | |
| **Dialogs** | `dialog.showOpenDialog` (7 call sites), `showSaveDialog` (2), `showMessageBox` (4: updates, worker snapshot, adding servers), `showErrorBox` (1: runtime keeps crashing) | |

### 3.2 Menus
- **macOS application menu** (`windows/menu.ts:70`):
  - Althar: About, **Check for Updates…**, Services, Hide, Hide Others, Show All, Quit;
  - File: **Computers… (Cmd+Shift+H)**, Close;
  - Edit role; View role; Window role;
  - Help: **Report a Problem…**.
  - The `viewMenu` role brings Electron's default Reload, Force Reload, Toggle Developer Tools and zoom items even in packaged
    builds. That is Electron's role default; I could not tell whether parity needs it.
- **Windows and Linux** (`windowOptions.ts:38`): a hidden menu, kept only for its accelerators:
  - File: Computers… (Ctrl+Shift+H), Quit;
  - Edit: undo, redo, cut, copy, paste, select all;
  - View: reset zoom, zoom in, zoom out, full screen; reload and devtools in dev only.
- The menu is rebuilt when the language changes (`main.ts:200-207`).
- **No context menus** are built by main (no `context-menu` handler anywhere). The kit draws its own. **No dock menu**, jump
  list or thumbnail toolbar.

### 3.3 Global shortcuts
One: **`CommandOrControl+Shift+Escape`**, which stops every computer-use session (`computer/main.ts:93`). It is registered once
the app is ready and stays registered for as long as Althar runs. On Windows it shadows the system's Task Manager chord while
Althar is open. I could not confirm whether that is intended.

### 3.4 Deep links and protocols
- **`althar://`** (`windows/appLinks.ts`). macOS sends `open-url`, also before ready. Windows and Linux pass it in argv, or in
  `second-instance` argv. Links wait until the first window is open. `althar://new?project=…&text=…` drafts a task through
  `draftLinkIn`; any other link only brings the window forward.
- Registered by `protocols` in electron-builder (Info.plist, the Linux desktop file), by `resources/installer.nsh` (NSIS) and
  the Flatpak desktop file. A packaged Windows app also calls `setAsDefaultProtocolClient` at start.
- **Privileged schemes** (`main.ts:184`), handled with `protocol.handle`:

| Scheme | Serves |
|---|---|
| `althar-picture://shot/<digest>[?w=1120]` | pictures from the artifact store; resized copies made with `nativeImage` and cached (`places/pictures.ts`) |
| `althar-file://thread/<id>/<path>` | streamed file pieces with ranges, for the viewer (video too); HEIC converted to JPEG with `sips` on macOS (`files/serveFile.ts`, `files/heic.ts`) |
| `althar-viewer://app/<file>` | the viewer's own code (wasm, fonts, character maps, apparently pdf.js) from the bundle, so its worker keeps the page's CSP (`files/viewerCode.ts`) |
| canvas scheme | per project partition |
| worker-preview scheme | worker run previews |

  Remote workspaces get these schemes in their own session, fed through a workspace connection
  (`workspaces/pictures.ts`, `<profile>/home-pictures/<id>`).

### 3.5 Single instance
`app.requestSingleInstanceLock()` (`main.ts:151`). The lock is keyed on the user-data folder, which is set from
`ALTHAR_PROFILE` (`<profile>/window`) or `<appData>/@althar/desktop`. A second launch hands over its argv and quits without
starting a runtime. Separate profiles run side by side, which the e2e tests rely on. The store's own exclusive SQLite lock
backs this up: the runtime reports `profile-in-use`.

### 3.6 Close, quit, background
- macOS: closing the last window keeps the app and runtime running.
- Windows and Linux: closing the last window keeps Althar in the tray where there is one, with a one-time notification
  (`inTraySaid`); otherwise it quits.
- **Quit** (`main.ts:517-548`, `quit/quit.ts`):
  1. asks the runtime `work` (4 s timeout);
  2. if anything runs, asks in the window (`QuitWork`: quit, keep working in the background, or cancel; a pending update is
     mentioned);
  3. posts `shutdown`, waits up to 20 s for the runtime to exit, then kills it;
  4. clears pages whose cookies last until quit (4 s cap) and stops workspace connections, usage data and crash reports
     (4 s cap);
  5. calls `app.exit(0)`.
- **Opened at login** (macOS `wasOpenedAtLogin`, Windows `--hidden`): no window; the runtime and its automations run.

### 3.7 Window state persistence
- **No window bounds are saved.** Every window opens at 1280×840 where the OS puts it.
- The window's own state (tabs, drafts, pinned models) lives in Chromium storage under the user-data folder (`<profile>/window`
  or `<appData>/@althar/desktop`, `places/windowFolder.ts`). A native app would lose it unless it is migrated.
- Main also keeps, in the profile:
  - `desktop.json`: preferences, edge choice, icon, report email, install id;
  - `window-scheme.json` and `window-chrome.json`: Linux first-frame scheme and buttons;
  - `homes.json`, `connection-keys/`: workspaces;
  - `speech/`, `compile-cache/`, `home-pictures/`, Crashpad's `crashDumps`.

---

## 4. System integration

| Area | Today | Where |
|---|---|---|
| **Notifications** | Electron `Notification` for calls, ready and stopped, each behind a preference; title prefixed with the workspace name for remote ones; mac sound by name; click opens the thread. Skipped while a window on that workspace has focus. At most 20 kept for clicking. State is inferred from `failed`/`show` events (no API to ask). Test notification; system settings link. Tray notice once. | `attention/attention.ts`, `notify.ts`, `quit/quit.ts:109` |
| **Badge** | `app.setBadgeCount` (this computer plus each workspace), behind the `badge` preference | `attention.ts:166-192` |
| **Keep awake** | `powerSaveBlocker.start('prevent-app-suspension')` while work runs, if `keepAwake` (and `awakeOnBattery`, read with `powerMonitor.isOnBatteryPower` and `on-battery`/`on-ac`). In a Flatpak: the Inhibit portal over a **hand-written D-Bus client** (`system/sessionBus.ts`, 350 lines) with one bus connection per hold. Refusal is shown beside the setting. | `attention/awake.ts`, `inhibit.ts` |
| **Auto-update** | `electron-updater` 6.8.11 from GitHub Releases: `latest-mac.yml` zip installed by Squirrel.Mac (checks same signature), `latest.yml` NSIS silent installer, `latest-linux.yml` AppImage. Checks 10 s after first screen, then every 4 h, and from the menu. Restart only while no work runs, else it installs at quit. `ALTHAR_UPDATE_FEED` points at a loopback feed for tests. Not available in deb, rpm or Flatpak. | `updates/updater.ts`, `updates.ts` |
| **Crash reporting** | `crashReporter.start({uploadToServer:false})`: Crashpad minidumps stay local. The next launch reports only that a native crash happened, and in which process (`ptype`). JS errors from main, window and runtime, plus `render-process-gone`/`child-process-gone`, go to **PostHog error tracking** through `posthog-node` 5.73.1 as `$exception`. Masked (`logs/mask.ts`), at most 20 a launch plus 10 handled. Needs the switch on, no `DO_NOT_TRACK`, and a packaged key. | `diagnostics/crashReports.ts`, `crashes.ts` |
| **Telemetry** | PostHog usage data, **31 allow-listed events** (`USAGE_EVENTS`, `diagnostics/usageData.ts:73`), install id in `desktop.json`, sent with `net.fetch`. The window sends nothing; its CSP forbids connections. | `diagnostics/usage.ts`, `usageData.ts` |
| **Secure storage** | `safeStorage` (Chromium OSCrypt) seals runtime secrets (`<profile>/secrets`) and workspace device keys (`connection-keys/`). On Linux main asks for `--password-store=gnome-libsecret` on unrecognised desktops and KDE, and refuses `basic_text`. In a Flatpak it uses the **Secret portal app key** (`SecretPortalKeyProviderUseForEncryption`, `v12` prefix), with sync `v11` as fallback; `v10` is refused. | `system/keyring.ts`, `sealing.ts`, `workspaces/credentials.ts` |
| **File dialogs** | `dialog.show{Open,Save}Dialog`: §3.1 | |
| **Clipboard** | read text (tokens only), read file lists (raw OS formats), `webContents.paste()`; the window may write (clipboard-sanitized-write permission) | `system/clipboard.ts`, `places/attachments.ts` |
| **Drag and drop** | **in only**: the preload's `webUtils.getPathForFile` turns dropped files or folders into paths, and main grants them. No drag **out** (`startDrag` unused). | `preload.ts:422-433` |
| **External opens** | `shell.openExternal` (10 call sites), `showItemInFolder` (3), `openPath` (3), `beep` | |
| **Power and session events** | `powerMonitor` `lock-screen`, `suspend`, `user-did-resign-active` (stop computer use), `on-battery`/`on-ac`; `screen` `display-added/removed/metrics-changed` (edge, computer use) | `computer/main.ts:87-92` |
| **Network state** | `net.isOnline()` polled every 2 s and posted to the runtime (ADR-060). The runtime's code-host calls go through Electron `net.fetch` / `net.request` (Chromium certificates and proxy). | `runtimeProcess/online.ts`, `runtime/appFetch.ts` |
| **Login item** | `app.setLoginItemSettings({openAtLogin, args:['--hidden']})`, packaged mac and Windows only; nothing on Linux | `preferences/loginItem.ts`, `diagnostics/launch.ts:72` |
| **Dock icon** | user-chosen and seasonal icons from `resources/icons` with `app.dock.setIcon` | `system/system.ts` |
| **Appearance** | `nativeTheme.themeSource` from preference light, dark or system. On Linux the system scheme comes from the **XDG Settings portal through `gdbus monitor`** (`windows/colorScheme.ts`) and is cached in `window-scheme.json`. Accent: `systemPreferences.getAccentColor()` plus `AppleColorPreferencesChangedNotification` (mac) or `accent-color-changed` (win); the portal `accent-color` on Linux. Desktop chrome facts: env, portal, gsettings, kwinrc, kdeglobals, xprop (`desktop.ts` 697 lines, `desktopChrome.ts` 539). | |
| **Accessibility settings** | Main reads **none**. Reduced motion is read in the renderer and kit through CSS and media queries (158 files). Screen-reader access is Chromium's DOM accessibility tree. | |
| **Spellcheck** | Main windows don't set `spellcheck`, so Electron's default (on) applies. With no context menu there is no suggestions UI. Views and offscreen windows turn it off. | |
| **Language** | `app.getPreferredSystemLanguages()`; `ALTHAR_LOCALE`; changing it reloads windows, rebuilds the menu and tells the runtime | `preferences/language.ts` |
| **Dictation** | Renderer `getUserMedia`, in memory. Main handles the permission (`askForMediaAccess`, `setPermissionRequestHandler` for media audio only). Model: Parakeet TDT 0.6B v3 int8 (about 670 MB, four files, SHA-256 pinned, resumable HTTP ranges, from Hugging Face). sherpa-onnx in its own process. Offered on darwin-arm64/x64, linux-x64/arm64, win32-x64/ia32. | `system/dictation.ts`, `speech/` |
| **Computer use** | `@trycua/cua-driver` 0.56.8 (MIT; Linux binary "MIT AND MPL-2.0", Rust-backed) in a helper process. macOS TCC: `getMediaAccessStatus('screen')`, `isTrustedAccessibilityClient`. Keeps input off Althar's windows and the menu bar (`computer/display.ts`). 12 sessions at most, 5-minute idle; each task's turn asks the person first. | `computer/`, `main/computer/` |
| **Embedded browser** | §3.1 page views: per-owner persistent partitions, cookie lifetimes (`browser/cookies.ts`), guards (http/https only, sign-ins to Claude, GitHub, GitLab and Linear sent to the system browser, downloads refused, permissions refused but clipboard write), CDP device emulation (desktop 1440×900, laptop 1280×800, tablet 820×1180, phone 390×844), point and comment overlay. **16 agent page ops** (`open, click, hover, type, press, select, scroll, move, wait, evaluate, snapshot, screenshot, viewport, state, logs, dialog`), done with `Input.dispatch*`, `Page.captureScreenshot`, `Page.handleJavaScriptDialog` and isolated-world scripts (`overlay/driver.ts` 1,187 lines). Worker preview tunnels (`browser/workerTunnels.ts`). | `browser/` 4,802 lines + `overlay/` 3,283 |
| **Terminals** | PTY in the **runtime** (`node-pty`, `packages/runtime/src/workspace/launches/terminals.ts`); emulator in the renderer (`@xterm/xterm` 6 and its addons, in `packages/ui`). Main only does `paste`. | |
| **File watching** | Main watches no files (no `fs.watch`/chokidar). The runtime handles that. | |
| **Logs** | `main.log` and `runtime.log` (runtime stdout and stderr through pipes, stamped), rotated by size with 4 kept and a week's age; batched off-thread. Event-loop lag over 100 ms is logged. | `diagnostics/logs.ts`, `lag.ts` |
| **Report a problem** | window screenshot, runtime facts (or a read-only `node:sqlite` read of the store, and agent CLI versions), log tails (96 KB), masked, posted or zipped by a hand-written zip (`report/zip.ts`) | `report/` |
| **Compile cache** | `node:module.enableCompileCache` for main and runtime | `startup/compileCache.ts` |

---

## 5. Platform specifics

Platform branches outside the renderer: `'darwin'` 50 references in 28 files, `'win32'` 48 in 25, `'linux'` 30 in 16 (48 files
branch on the platform).

**macOS only**
- inset title bar and traffic lights;
- app menu with Check for Updates;
- notch island; tray mark as a template image, ready on `mouse-enter`;
- Dock icon and badge; alert sounds through `afplay`;
- HEIC through `sips`;
- Terminal.app sign-in (`runtime/terminal.ts`);
- computer name through `scutil` (also Bonjour `LocalHostName` for phones);
- editors by app bundle;
- Privacy settings links (microphone, files and folders, notifications);
- TCC checks for screen and accessibility;
- `askForMediaAccess`;
- Squirrel zip updates;
- hardened runtime and notarisation;
- `ElectronSquirrelPreventDowngrades`;
- `NSMicrophoneUsageDescription`;
- per-binary entitlements (`scripts/entitlements.ts`): JIT and audio-input for the app and Helper; JIT for Renderer and GPU;
  JIT for bundled Node (plus unsigned memory on Intel); Claude's Bun and Codex get their own sets.

**Windows only**
- frameless window;
- `--hidden` login argument;
- `setAsDefaultProtocolClient`;
- taskbar theme from the registry, tray ready on `mouse-move`;
- `ms-settings:` links;
- WSL workspaces: registry `Lxss`, `wsl.exe`, keeper, `taskkill`, `\\wsl.localhost` grants;
- OpenSSH from `System32\OpenSSH`;
- clipboard `FileNameW`;
- NSIS one-click per-user installer with no elevation (x64 only, **unsigned for now**);
- quitAndInstall silent;
- Job-Object keeper for process trees (runtime side).

**Linux only**
- frameless with page-drawn buttons per desktop family (GNOME, KDE, Cinnamon, MATE, Xfce, Budgie, Pantheon, COSMIC, LXQt,
  LXDE, Unity, Deepin, tiling), or an X11 WM frame (`desktop.ts`);
- colour scheme and accent through the portal;
- tray only with an SNI watcher;
- `--password-store` choice;
- AppImage, deb and rpm (deb recommends `libappindicator3-1`, `libglib2.0-bin` and a keyring);
- no login item;
- `xdg-open`.

**Flatpak** (`apps/desktop/flatpak/`, 343 lines)
- `org.electronjs.Electron2.BaseApp` 24.08, with zypak;
- finish-args: network, wayland, fallback-x11, ipc, dri, `org.freedesktop.secrets`, `org.kde.StatusNotifierWatcher`,
  `org.freedesktop.Flatpak` (agents and editors run on the host through `flatpak-spawn --host`, `runtime/onDevice.ts`), and
  read-only skills folders;
- git bundled from the SDK; ssh and codex host wrappers;
- worktrees beside the profile;
- the Secret portal for seals; the Inhibit portal for keep-awake;
- no workspace setup (`canSetUp`).

**Packaging** (`scripts/package.ts`, 441 lines)
- electron-builder 26 with `asar:false` (the adapters run their own binaries);
- fuses: `runAsNode`, `enableNodeOptionsEnvironmentVariable` and `enableNodeCliInspectArguments` all **off**;
- `extraResources`: Node 24.21.0;
- one build per processor on mac, checked with lipo; dmg and zip;
- release, notarisation and smoke scripts: `release.ts`, `notarize.ts`, `macSmoke.ts`, `x11-smoke.sh`, `windows-smoke.sh`,
  `flatpak-smoke.sh`;
- app id `dev.althar.app`.

---

## 6. Test hooks main and its processes read

Compiled in only when `__ALTHAR_TEST_HOOKS__` is true, which is every build but `--mode package`. Other build-time defines:
`__ALTHAR_USAGE__` (PostHog key and host), `__ALTHAR_REPORT_URL__`, `__ALTHAR_REPORT_EMAIL__`, `__ALTHAR_SIGN_IN__`.

| Variable | Read in | Effect |
|---|---|---|
| `ALTHAR_PROFILE` | `boot.ts`, `main.ts:130`, runtime | profile; user data at `<profile>/window`; logs at `<profile>/logs`; separate instance lock |
| `ALTHAR_WORKTREES` | `places/places.ts:33`, runtime | task-folder root |
| `ALTHAR_QUIET=1` | `main.ts:98` | no Dock icon (`accessory`), windows at opacity 0 and click-through, `showInactive`, notifications unsupported, island clear |
| `ALTHAR_NO_RUNTIME=1` | `main.ts:83` | runtime never started (failure screen) |
| `ALTHAR_FAKE_SPEECH=1`, `ALTHAR_FAKE_SPEECH_SLOW` | `main.ts:84`, `speech.ts:42-44` | fake model and fake microphone (`use-fake-device-for-media-stream`, `use-fake-ui-for-media-stream`) |
| `ALTHAR_FAKE_MICROPHONE=1` | `main.ts:85` | Chromium fake mic only |
| `ALTHAR_FAKE_POSTHOG=<url>` | `main.ts:101` | usage and crashes go to a local PostHog under `phc_fake` |
| `ALTHAR_NATIVE_KEYRING=1` | `main.ts:118` | removes Playwright's `password-store`/`use-mock-keychain` switches |
| `ALTHAR_AS_PACKAGED=1` | `main.ts:244` | feature flags behave as in a release |
| `ALTHAR_FAKE_TRAY=0\|1` | `edgeWindows.ts:70` | tray present or not, without asking D-Bus |
| `ALTHAR_QUIT_WITHOUT_ASKING=1`, `ALTHAR_QUIT_UNANSWERED=1` | `quit/quit.ts:43-48` | skip Quit's question; runtime gives no `work` answer |
| `ALTHAR_OFFER_PSEUDO=1`, `ALTHAR_LOCALE` | `preferences/language.ts:30,37` | pseudo-locale offered or forced |
| `ALTHAR_CODE_HOME` | `places/folders.ts:125+`, `diagnostics/crashes.ts:70` | home scanned for repositories and masked |
| `ALTHAR_TEST_COMPUTER=1` | `computer/main.ts:33-44` | fake computer worker (`main/computer/testNative.ts`), no TCC |
| `ALTHAR_UPDATE_FEED` | `updater.ts:49` | loopback update feed |
| `ALTHAR_REPORT_URL`, `ALTHAR_REPORT_EMAIL` | `main.ts:476-477` | reports destination |
| `ALTHAR_SSH_TOOLS`, `ALTHAR_HOST_RELEASE_KEY`, `ALTHAR_HOST_RELEASE_MANIFEST` | `workspaces/main.ts:57-67`, `connection/bridge.ts:19` | dev only (`!app.isPackaged`): own OpenSSH, own host release |
| `ALTHAR_FAIL_MIGRATION=1` | `runtime.ts:165` | an always-failing migration (`store-failed`) |
| `ALTHAR_FAKE_AGENTS=1` | `runtime.ts:312` | scripted agents (`runtime/fakeAgents.ts`), memory secrets, no Terminal or URL opens, fake agent home, machine and pressure |
| `ALTHAR_FAKE_CONNECTORS=github\|demo` | `runtime.ts:304,318` | fake GitHub or every service (`fakeConnectors.ts`); `github` without fake agents runs a real agent against fake GitHub |
| `ALTHAR_FAKE_{UNCHECKED, SIGNED_OUT, CONNECTION, SERVICE, HOME, OUT, SLOW_START, FAIL_START, AGENT_HELD, EVERY_AGENT}` | `fakeAgents.ts` | fake agent behaviours |
| `ALTHAR_FAKE_{CHECKS, CHECKS_PASS, RULES, HELD, REFUSED, REMOTE, REMOTE_<NAME>, REMOTE_WEB, QUEUE, LIMITED, PULLS}`, `ALTHAR_TRELLO_CLIENT_ID` | `fakeConnectors.ts` | fake code host behaviours |
| `ALTHAR_FAKE_PLAN`, `ALTHAR_FAKE_PRESSURE`, `ALTHAR_MACHINE`, `ALTHAR_FAKE_COMPACTION_IDLE_MS`, `ALTHAR_COMPUTER_NAME`, `ALTHAR_AGENT_HOME`, `ALTHAR_CLOUD_ORIGIN` | `runtime.ts` | usage windows, load, machine size, compaction, name, agent home, cloud |
| `ALTHAR_PHONE_HOST`, `ALTHAR_PHONE_PORT` | `runtime/phones.ts:25-26` | phone listener address |
| `ALTHAR_REFUSE_FORBIDDEN_MOVES`, `ALTHAR_REFUSED_MOVES` | set by `e2e/support.ts:208`, read in `packages/runtime` | lifecycle refusals fail tests |

Globals main defines for Playwright (test builds only):
- `globalThis.altharClickMark()` (`edgeWindows.ts:377`), a click on the tray mark;
- `globalThis.drivePage(owner, call)` (`browser/main.ts:79`), the page bridge as an agent uses it;
- `globalThis.takeScreenshot(shot)` and `globalThis.listenAs(port)` (`browser/main.ts:83`).

**The e2e suite is Electron-shaped.** It has **151 specs** in `apps/desktop/e2e`, launched with Playwright's
`_electron.launch` (`e2e/support.ts:18`). **63 e2e files (61 of them specs) call `electronApp.evaluate`** on the main
process. Counting the Electron names they take in:
- `BrowserWindow` 65, `app` 31, `webContents` 10, `shell` 6;
- `dialog` 5, `clipboard` 5, `Menu` 5, `powerMonitor` 4, `nativeTheme` 3, `nativeImage` 3, `Notification` 2;
- `safeStorage`, `net`, `powerSaveBlocker` and `ClipboardItem` once each.

Unit tests for these folders: `tests/main` has 76 files and 16,862 lines. `tests/runtime` has 1,999 lines,
`tests/workspaces` 2,526, `tests/overlay` 1,127, and `tests/channels`, `speech`, `connection` and `startup` together 466.

---

## 7. Size (non-test source; "code" leaves out blank and comment-only lines)

| Folder | Files | Lines | Code |
|---|---|---|---|
| `main/workspaces` | 22 | 5,828 | 4,914 |
| `main/browser` | 19 | 4,802 | 3,737 |
| `main/windows` | 11 | 2,620 | 1,866 |
| `main/canvases` | 8 | 1,647 | 1,304 |
| `main/diagnostics` | 7 | 1,350 | 917 |
| `main/system` | 9 | 1,113 | 803 |
| `main/report` | 6 | 999 | 746 |
| `main/places` | 10 | 980 | 639 |
| `main/computer` | 6 | 845 | 758 |
| `main/edge` | 2 | 765 | 534 |
| `main/preferences` | 9 | 619 | 348 |
| `main/attention` | 4 | 482 | 301 |
| `main/runtimeProcess` | 5 | 479 | 339 |
| `main/updates` | 2 | 371 | 261 |
| `main/files` | 4 | 328 | 233 |
| `main/quit` | 2 | 266 | 176 |
| `main/ipc` | 2 | 121 | 81 |
| `main/main.ts` + `boot.ts` | 2 | 571 | — |
| **`main/` total** | **130** | **24,186** | **18,331** |
| `overlay/` (injected page scripts) | 10 | 3,283 | 2,670 |
| `runtime/` (desktop's runtime host) | 21 | 2,849 | 2,050 |
| `preload/` | 2 | 666 | 555 |
| `workspaces/` (shared types) | 2 | 589 | 324 |
| `computer/` | 3 | 490 | 428 |
| `speech/` | 2 | 376 | 287 |
| `channels/` | 1 | 333 | 231 |
| `connection/` | 2 | 206 | 187 |
| `logs/` | 1 | 170 | 126 |
| `startup/` | 3 | 60 | 26 |
| **All non-renderer** | **177** | **33,208** | **25,215** |

Packaging adds `scripts/` (2,521 lines) and `flatpak/` (343).

---

## 8. Hard to do natively, ranked (hardest first)

Licences below were checked on crates.io on 2026-12-20; GPL-only crates are marked as unusable. The crates.io build of
`gpui` 0.3.0 (Apache-2.0) already has:
- `on_open_urls`, `on_reopen`, `set_menus`, `set_dock_menu`;
- `prompt_for_paths`, `prompt_for_new_path`, `reveal_path`, `open_url`;
- `read_credentials`/`write_credentials`;
- `prevent_idle_sleep`, `on_system_sleep`/`on_system_wake`;
- `show_system_notification` with response callbacks (files seen for macOS through UNUserNotificationCenter, and Linux; I did
  not confirm Windows);
- `window_appearance`;
- window kinds `PopUp`, `AnchoredPopup`, `Floating`, `LayerShell` and `Dialog`;
- transparent, blurred and Mica backgrounds; client-side decorations; AccessKit.

It has **no tray, webview, global hotkey or dock badge**. `gpui-component` 1.0 (Apache-2.0) adds `title_bar`,
`window_border`, `native_menu` (mac and Windows), and a **`speech` module** with a cpal `Microphone` and a pluggable
`SpeechRecognizer`.

1. **Pages beside the conversation (embedded Chromium driven by agents).** About 8k lines (browser and overlay) depend on
   Chromium specifics:
   - CDP through `webContents.debugger` (`Input.dispatch*`, `Emulation.*`, `Page.captureScreenshot`, dialogs);
   - isolated worlds 7301 and 7302;
   - per-owner persistent partitions with cookie policy, `webRequest` hooks, permission and download guards;
   - a native view laid over the window each frame, with a still image swapped in under the kit's menus.

   Options:
   - **CEF** through `cef` (Apache-2.0 OR MIT): full CDP, offscreen rendering into a GPUI texture possible, about +200 MB.
   - **wry** (Apache-2.0 OR MIT) and system webviews (`objc2-web-kit`, `webview2-com` MIT, `webkit2gtk` MIT): no CDP on
     WKWebView or WebKitGTK, and three engines, which is the reason `02-desktop-runtime.md` rejected Tauri.
   - Keep a small **Electron or CEF "web helper" process**, started only while a page or canvas is open. This keeps resident
     memory low the rest of the time.
2. **Canvases** (1.6k lines, plus `ground.ts` 1,171 and `chip.ts`): need the same webview, a custom scheme per partition,
   exact-pixel capture, and `printToPDF` (CEF has `PrintToPDF`).
3. **Offscreen screenshots for agents** (`screenshot` HostConfig): headless Chromium. CEF offscreen rendering, or let the
   runtime drive a headless Chrome (`chromiumoxide`, MIT OR Apache-2.0) where one is installed.
4. **Terminal emulator** (renderer side; the PTY stays in the runtime). xterm.js needs replacing with **`alacritty_terminal`**
   (Apache-2.0) plus `vte` (Apache-2.0 OR MIT), drawn in GPUI. **Zed's `terminal`, `terminal_view`, `ui` and `markdown`
   crates are GPL-3.0-or-later**: they can't be copied, only `gpui` itself. Selection, search, links, unicode11, WebGL-level
   speed and the paste chords all have to be rebuilt.
5. **Updates and packaging handover.**
   - Today: electron-updater, Squirrel.Mac (signature-matched zip), NSIS and AppImage feeds.
   - Candidates: `velopack` (MIT), `cargo-packager-updater` (Apache-2.0 OR MIT), or Sparkle and WinSparkle.
   - The bundle must still ship Node 24, the agent adapters and their binaries, each signed with its own entitlements.
   - The hard part is the **last Electron update installing the native app**: the Squirrel.Mac zip must carry a same-identity
     `.app`, NSIS must replace the install, and AppImage the AppImage. deb and rpm have no updater today.
6. **Secrets compatibility (Chromium OSCrypt).** Existing `<profile>/secrets` and `connection-keys/` are safeStorage blobs. To
   keep users signed in, the native app must decrypt:
   - **macOS** `v10`: the keychain item "Althar Safe Storage", PBKDF2-SHA1 with salt `saltysalt` and 1003 iterations,
     AES-128-CBC;
   - **Windows** `v10`: AES-256-GCM, with the key DPAPI-wrapped in `Local State`;
   - **Linux** `v11`: libsecret, and `v12` from the **Flatpak Secret portal**.

   Crates: `security-framework` (MIT OR Apache-2.0), `keyring` (MIT OR Apache-2.0), `windows-dpapi` (MIT OR Apache-2.0),
   `oo7` (MIT), `ashpd` (MIT). The fallback is to re-seal on first read, or require signing in again.
7. **Edge island and tray sheet.** The island needs a non-activating NSPanel above the menu bar, on all Spaces and over full
   screen, click-through outside its drawn area with pointer polling, and notch geometry from NSScreen. That means `objc2-app-kit`
   (Zlib OR Apache-2.0 OR MIT) on a GPUI window. The tray needs `tray-icon` (MIT OR Apache-2.0); on Linux it uses
   libappindicator/GTK, which conflicts with GPUI's loop, so `ksni` (Unlicense) is the alternative. The tray menu needs `muda`
   (Apache-2.0 OR MIT), and the sheet a GPUI `PopUp` placed by the tray's bounds.
8. **Linux window chrome per desktop** (ADR-098, about 1.5k lines across `desktop.ts`, `desktopChrome.ts` and
   `colorScheme.ts`). The logic is pure TypeScript and ports directly. Needed: GPUI client-side decorations, window
   move and resize requests, the portal through `zbus` or `ashpd` (MIT) instead of `gdbus monitor`, and `x11rb`
   (MIT OR Apache-2.0) instead of `xprop`.
9. **Dictation.** Microphone capture moves from the renderer to `cpal` (Apache-2.0), with a resample. Recognition either stays
   the existing Node speech process (it is already separate) or moves to `sherpa-rs` (MIT, sherpa-onnx is Apache-2.0) behind
   gpui-component's `SpeechRecognizer`. The macOS mic permission needs `objc2-av-foundation`.
10. **Computer use.** The easiest route is to keep `computer/worker.ts` as a child on bundled Node; it is already
    process-isolated and Rust-backed. Moving to cua-driver's Rust core directly is possible, but I could not confirm it is
    published as a crate. Also needed: TCC preflight through `core-graphics` and `objc2`, `global-hotkey`
    (Apache-2.0 OR MIT) for Cmd/Ctrl+Shift+Esc, and lock, suspend and session-resign observers.
11. **Remote workspace connections, pairing, SSH and WSL setup** (`main/workspaces/` 5.8k lines, `connection/`). The transport
    is Node (`@althar/transport-node`: pinned TLS, relay, Ed25519 device challenges). Keep spawning `connection.js` on bundled
    Node and pipe bytes; port only the orchestration, with `ed25519-dalek` (BSD-3-Clause) if signing moves into Rust.
12. **Runtime supervision.** Spawn bundled Node, framed stdio or socketpair, restart policy, 20 s shutdown,
    `store-failed`/`profile-in-use`, and logs piped to `runtime.log`. Medium, and well-specified by §1.2. `interprocess`
    (0BSD OR Apache-2.0) gives named pipes on Windows.
13. **Embedded-content features Chromium gives the renderer for free** (they show up through main's schemes):
    - PDF viewer: pdf.js, or `pdfium-render` (MIT OR Apache-2.0);
    - video playback over `althar-file`: GStreamer bindings are MIT OR Apache-2.0, but GStreamer itself is LGPL;
    - spellcheck: `spellbook` (MPL-2.0) or the OS checkers;
    - screen-reader access: AccessKit (MIT OR Apache-2.0);
    - page zoom.
14. **Crash reports.** `crash-handler` and `minidumper` (MIT OR Apache-2.0) instead of Crashpad. PostHog `$exception` through
    `posthog-rs` (MIT) or plain `reqwest` (MIT OR Apache-2.0); port `logs/mask.ts`.
15. **Easy, but must be done:**

    | Feature | Crate or API |
    |---|---|
    | notifications | GPUI's, or `notify-rust` (MIT OR Apache-2.0), `mac-notification-sys`, `tauri-winrt-notification` (MIT OR Apache-2.0) |
    | badge and Dock icon | `NSDockTile` through `objc2-app-kit`; Unity LauncherEntry over `zbus` |
    | keep-awake | GPUI `prevent_idle_sleep`, or `keepawake` (MIT); the Inhibit portal through `ashpd` in a Flatpak |
    | login item | `smappservice-rs` (MIT), `auto-launch` (MIT) |
    | single instance | `single-instance` (MIT), or a profile-scoped socket that forwards argv |
    | deep links | GPUI `on_open_urls` plus argv |
    | dialogs | GPUI or `rfd` (MIT) |
    | open and reveal | GPUI or `opener` (MIT OR Apache-2.0) |
    | clipboard text and images | GPUI or `arboard` (MIT OR Apache-2.0); clipboard **file lists** need per-platform code |
    | online state | NWPathMonitor, INetworkListManager or NetworkManager through `zbus` |
    | battery | `starship-battery` (ISC) |
    | resizing pictures | `image` (MIT OR Apache-2.0) |
    | zip | `zip` (MIT) |
    | read-only store for reports | `rusqlite` (MIT) |
    | locale | `sys-locale` (MIT OR Apache-2.0) |
    | system proxy for fetch | `sysproxy` (MIT) |
    | everything else | logs, preferences JSON, sounds (`afplay`, `rodio` MIT OR Apache-2.0) |

    HEIC stays on `sips`. `libheif` is LGPL, which the current code avoids on purpose.

---

## 9. What I couldn't confirm
- Whether `node-pty`, `sharp`, `sherpa-onnx-node` and `@trycua/cua-driver` as packaged load on plain Node 24. They are N-API,
  but untested.
- Whether gpui 0.3.0's system notifications work on Windows; no Windows file was found. The crates.io gpui 0.3.0 may differ
  from Zed's in-repo gpui.
- Whether `app.setBadgeCount` shows anything on Windows today (Electron documents it for macOS and Linux).
- The exact Chromium OSCrypt formats Electron 44 writes on each OS: the code checks `v10`, `v11` and `v12` prefixes, but I did
  not check the key derivation on disk.
- Whether the Cmd/Ctrl+Shift+Esc global shortcut being registered for the whole session is intended, and whether the mac View
  menu's default Reload and DevTools items are.
- Whether cua-driver's Rust core is on crates.io.
- Memory of the runtime utility process; the spike measured only main, window, GPU, network and helpers.
