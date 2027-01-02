# Althar desktop renderer: inventory for the GPUI port

Surveyed on 2026-12-20 from `/home/user/althar` (read-only). Covers `apps/desktop/src/renderer` (the window and the edge), the
scripts main injects into pages and canvases (`apps/desktop/src/overlay`), the preload bridge (`apps/desktop/src/preload`), and the
channels between them (`apps/desktop/src/channels/channels.ts`). The kit (`packages/ui`), the documents package, the runtime and
main are surveyed by other agents. They come up here only where the window depends on them.

**Method.** Line counts are newline counts (`wc -l`). Kit names, API calls and Host members were found by grepping imports,
`client.<call>` (chained calls included) and `host.<member>` / `window.althar.<member>`, then checked against the contract's
`api.schema.json` (352 RPCs) and the `Host` interface (`data/Services.tsx`). Descriptions come from reading each folder's head
comments and main files. Section 9 lists what could not be confirmed.

## 0. The shape in one paragraph

The window is a React 19 single-page app, written MVVM. Each screen has a `route.tsx`, a view model (`use*.ts`) and a
`*View.tsx`, built almost entirely from the kit (`@althar/ui/<area>`, 273 files import it).

The window talks to the Node runtime over a `MessagePort`. Main hands it the port, and the window speaks Effect RPC over it,
with every one of the contract's 352 calls as a method of `client`. Its state has two layers:

- **The store.** `@althar/client-store` keeps cards, items and projects current. It reads collections, then watches the
  workspace's logs from where it stands, and holds each press until what the press caused arrives.
- **The cache.** TanStack Query keeps every other read. A change feed invalidates those reads through the contract's
  `touches(event)`.

Everything that needs the OS goes through `window.althar`, the `Host` the preload builds. It has 68 top-level members over
170 typed IPC channels. Web pages, HTML canvases and canvases of boards are main-process `WebContentsView`s laid over rects the
window measures. Main injects three scripts into them (`overlay.js`, `ground.js`, `chip.js`). The edge of the screen (the island
around the notch, or the tray sheet) is a second renderer entry with its own store.

**Size.** 80,801 lines of TS/TSX in 439 files, plus 4,012 lines of CSS modules. 242 test files (80,405 lines) cover it.

## 1. Entries and windows

### 1.1 The renderer entries

| Entry | Built by | Root file(s) and lines | What it shows | Where it runs |
|---|---|---|---|---|
| **Window** | `vite.config.ts` → `index.html` | `index.html` 18, `public/scheme.js` 4, `main.tsx` 168, `root.tsx` 60, `router.tsx` 55, `app.css` 14, `global.d.ts` 8; then everything under `renderer/` except the edge's files | The whole app: tabs bar, Home, start/welcome, project rooms, task faces, settings, pages, Althar's tab, every dialog | Main `BrowserWindow`, one per workspace (section 1.2) |
| **Edge** | `vite.edge.config.ts` → `edge.html` | `edge.html` 18, `edge.tsx` 68, `edge.css` 13, `features/edge/` 318 (2 files) | What waits on the person across projects (answered in place where one press does it), plus one line of work under way | A transparent island around the notch, or a sheet under the tray / menu-bar mark (section 1.3) |
| **overlay.js** | `vite.overlay.config.ts` (IIFE) | `src/overlay/overlay.ts` 236, `driver.ts` 1,187, `describe.ts` 88, `marks.ts` 40, `selector.ts` 139 = **1,690** | Point & comment over a web page (closed shadow root: pointer layer, outline, numbered pins) and the lead's driver (accessibility snapshot with refs, focus, selection, scroll) | Injected by main into an **isolated world** of each page `WebContentsView` |
| **ground.js** | `vite.ground.config.ts` (React, minified) | `src/overlay/ground.ts` 1,171, `controls.tsx` 88, `boardDownload.ts` 39, `groundLocale.ts` 13 = **1,311** | A "canvas of boards" (ADR-104): every board of the canvas framed at its size on pages, with pan/zoom, point-at-part, pins, and kit controls (`BoardsControls`, `BoardDownload`, imported from kit source) | Injected into the canvas's `WebContentsView` (Althar's empty `.althar/boards.html`) |
| **chip.js** | `vite.chip.config.ts` | `src/overlay/chip.ts` **282** | A page canvas's floating chip: its name (opens the artifact), Comment, × | Injected into a page canvas's view, in the page's top layer |
| *(preload)* | `vite.preload.config.ts` (cjs) | `src/preload/preload.ts` 642, `src/preload/ipc.ts` 24 | Not UI. Builds `window.althar: Host` (section 4) | Every window and the edge |

The overlay sources come to **3,283 lines** in all. They are not counted in the renderer's 80,801.

### 1.2 The main window

From `src/main/windows/windows.ts`, 513 lines:

- **Size and frame.** 1280×840, minimum 880×600. A new window cascades 28 px from the last one.
- **macOS.** `titleBarStyle: 'hiddenInset'`, with the traffic lights at {16, 14}.
- **Windows and Linux.** Frameless; the kit's `WindowControls` draws close, minimize and maximize. X11 gets a framed window
  where it needs one. `Host.chrome()` says which.
- **Background.** `#f4f2ec` light, `#1c1a17` dark, so nothing flashes before the first paint. Before any style,
  `public/scheme.js` sets `data-theme` from `prefers-color-scheme`.
- **Isolation.** Sandboxed with context isolation. Each workspace has its own session partition, and a workspace window
  opens on its own workspace.
- **CSP** (`index.html`): `script-src 'self' 'wasm-unsafe-eval' althar-viewer:`, `worker-src 'self' blob: althar-viewer:`,
  `img-src 'self' data: blob: althar-picture: althar-file:`, `media-src althar-file:`,
  `connect-src althar-picture: althar-file: althar-viewer:`. `edge.html`'s policy is stricter: `script-src 'self'` only (no
  wasm, no workers) and only `althar-picture:` for images.
- **Other builds** (not renderer): `vite.main.config.ts`, `vite.connection.config.ts` (the connection process that carries
  a remote workspace's port) and `vite.node.config.ts`.

**Custom schemes the window reads** (all served by main):

| Scheme | Form | What it serves |
|---|---|---|
| `althar-picture://` | `shot/<digest>?w=1120` | Screenshots and pictures. Main calls the runtime's `ReadPicture`. |
| `althar-file://` | `thread/<threadId>/<path>?side&v&as=jpeg&name` and `canvas/<id>/<n>/<entry>` | Files piece by piece. Main calls `ReadFilePiece` and `ReadCanvasPiece`. |
| `althar-viewer://` | `app/<file>` | The document viewer's worker code (`serveWorkersAt(viewerCodeUrl)` in `main.tsx`). Workers started from a file would escape the page's policy. |

**What `main.tsx` does, in order:**

1. Sets the language (`shared/window/language.ts` reads `host.language()`) before any module that reads `words` loads.
2. Starts following the scheme (`followScheme`) and serves the viewer workers.
3. Sends uncaught errors to main's log (`keepWindowErrors`) and starts the slow-frame watch (`watchFrames`).
4. Plays the kit's **`Launch`** animation at once, while it waits for the port (`receiveWorkspaceConnection`).
5. Opens the window (`data/open.ts`): connect → start the store → list projects → read what the opening place shows →
   draw the app whole under the launch → open onto it.

**Fallback pages.** Where the window can't open, it shows one of these in place of the app:

- `FailedOpen` (with Try again);
- `UpdateStoppedView` (the store couldn't be moved by an update; `host.onStoreFailed`);
- `ProfileInUseView`;
- `ApiVersionMismatchView`;
- `WorkspaceOpening` (a workspace window still connecting).

**Mounted around the router**, so they work even with no runtime: `WorkspaceConnections`, `ReportDialog` and `QuitDialog`.

### 1.3 The edge window

From `src/main/edge/edgeWindows.ts`, 552 lines. The edge has two shapes, chosen in Settings › Appearance (`host.edge()` /
`host.setEdge(place)`):

- **Island.** A transparent, non-focusable panel 600×640, `alwaysOnTop('pop-up-menu')`, centred on the notch. It ignores the
  mouse and forwards it. Main polls the pointer every 80 ms and tells the page whether it is over the island
  (`althar:edge-pointed`). The page reports where it drew (`edgeDrawn`). Drawn with the kit's `Island` on ink.
- **Sheet.** 360 px wide and as tall as its content (420 by default, set through `edgeSize`), 6 px under the tray or
  menu-bar mark. Drawn with the kit's `EdgeSheet` on paper. It hides on blur and is kept hidden for 3 minutes before it is
  destroyed. Its process costs about 65 MB on Linux, by the comment in that file.

`edge.tsx` (68 lines) has its own port, client, query cache, store and feed. It renders `features/edge/Edge.tsx`.
`openInWindow(threadId?)` brings the main window up on a thread.

### 1.4 Main-process views the window lays out (not renderer code, but UI the port must keep)

- **Pages beside a conversation** (ADR-100, `features/browser`). Each owner (a thread or a page tab) has a
  `WebContentsView` that main positions at the rect the window measures (`pages.show(owner, rect)`), sent every frame
  while a divider is dragged.
  - Viewports (`main/browser/devices.ts`): fit, desktop 1440×900, laptop 1280×800, tablet 820×1180, phone 390×844.
  - When a window menu, popover or dialog would be drawn over the view, the window asks for a still picture (`pages.still`,
    `pages.cover`) and shows that instead, because nothing in the window can be drawn over a native view.
  - The same cover trick applies to canvases.
- **HTML canvases** (ADR-104, `features/canvases`) are views in the project's canvas partition (`canvases.show`), with
  `chip.js` injected. A **canvas of boards** is a view running `ground.js`, whose news comes back through `canvases.onGround`.

### 1.5 Built bundle (the `dist/` on disk, built 2026-12-20)

| What | Size |
|---|---|
| Window JS, all chunks (lazy ones included) | 18.2 MB |
| ↳ window entry chunk (`index`) | 4.2 MB |
| Edge JS | 1.2 MB |
| CSS | 708 KB window, 42 KB edge |
| WebAssembly | 38 MB: docx 23 MB, pptx 6.9 MB, xlsx 6.7 MB (`@betteroffice/*`) |
| overlay.js | 50 KB |
| ground.js | 944 KB (it bundles React and the kit's controls) |
| chip.js | 10 KB |

Fonts are bundled from @fontsource: Inter Variable and JetBrains Mono Variable.

## 2. Screens and features

### 2.1 How the window is organised

**Layout.** Each screen lives in `features/<area>/`. A screen with a route has a `route.tsx` that reads the route and hands
it on, a view model `use*.ts` that holds state and intents, and a `*View.tsx` that draws kit components from the view model's
output. What several screens share lives in `shared/<area>/`. The data layer lives in `data/`. Cross-feature imports are a
counted measure that may only fall (212 at the time of the survey; `apps/desktop/ARCHITECTURE.md`).

**Kept screens.** `features/tabs/kept.ts` keeps screens under React `Activity`, so a tab you return to shows at once with its
scroll and state: home 1, projects 4, threads 3, the rest unmounted. A screen that is kept but hidden is "not shown"
(`useShown`), and its reads run in the background lane (section 3.4).

**Read-ahead.** `data/intent.ts`: an element with `data-opens` that is hovered or focused for `REST = 80` ms reads what it
opens before the press.

**Pending outline.** A route that waits shows its outline only after 150 ms, then keeps it for at least 300 ms
(`router.tsx` `PENDING`, `shared/window/pending`).

**Motion in the renderer itself.** Most motion is the kit's (`lib/motion`: `ListMotion`, `SizeMotion`, `MOTION` timings).
The renderer adds:

- `features/finder/morph.ts`: the Web Animations API morphs the chosen row's name into a chip and glides the box's height.
- `features/project/Asides.tsx`: `useFlights`, which flies an aside's pill into or out of the conversation.
- `data-move` attributes that `ListMotion` animates in Board, Home, the thread and Workspaces.
- `features/workspaces/ConnectWorkspace.tsx`: `document.startViewTransition` between its steps.
- CSS keyframes in Connect, Asides and `SandboxList`.
- `features/board/arrived.ts`: a card's arrival into Settled animates once.
- `shared/window/scheme.ts`: theme changes.

Every animation has a reduced-motion still in the kit, which a GPUI port must keep too.


### 2.2 Every folder, in one table

Lines are newline counts of `.ts`/`.tsx` (tests excluded; tests live under `apps/desktop/tests/renderer`). "Kit areas" are the `@althar/ui/<area>` entries the folder imports. "API reads" counts the contract RPCs the folder calls through `client.<call>` that are not commands (queries and streams); "API commands" the commands. A call made in several folders counts in each. "Host" is how many distinct `Host` members (section 4) the folder reaches.

| Folder | What it is | TS/TSX files | Lines | CSS files | CSS lines | Kit areas | API reads | API cmds | Host | Test files | Test lines | Test cases |
|---|---|---:|---:|---:|---:|---|---:|---:|---:|---:|---:|---:|
| [`(root)`](#root) | Entries and router | 5 | 359 | 2 | 27 | primitives, screens | 0 | 0 | 4 | 5 | 1,080 | 36 |
| [`data`](#data) | Data layer | 16 | 3,573 | 0 | 0 | primitives | 46 | 7 | 7 | 13 | 3,440 | 136 |
| [`features/accounts`](#features-accounts) | Agent accounts | 3 | 695 | 0 | 0 | foundations, setup | 2 | 7 | 1 | 2 | 674 | 35 |
| [`features/automations`](#features-automations) | Automations | 6 | 1,657 | 1 | 22 | coordinator, foundations, primitives, screens | 0 | 9 | 0 | 2 | 1,370 | 59 |
| [`features/board`](#features-board) | Board | 11 | 3,319 | 1 | 37 | board, chrome, dock, foundations, primitives, thread | 2 | 22 | 0 | 8 | 4,893 | 177 |
| [`features/browser`](#features-browser) | Pages beside conversations (ADR-100) | 5 | 1,171 | 1 | 24 | browser, composer, foundations | 1 | 1 | 1 | 1 | 1,158 | 52 |
| [`features/canvases`](#features-canvases) | Canvases and artifacts (ADR-104) | 12 | 2,199 | 3 | 125 | board, browser, composer, files, foundations, primitives, screens, thread | 0 | 8 | 1 | 5 | 2,781 | 101 |
| [`features/connections`](#features-connections) | Code hosts and trackers | 8 | 2,602 | 1 | 103 | foundations, lib, primitives, setup | 4 | 5 | 1 | 2 | 2,194 | 59 |
| [`features/edge`](#features-edge) | Edge of the screen (separate page) | 2 | 318 | 1 | 6 | home | 1 | 1 | 4 | 2 | 493 | 18 |
| [`features/elsewhere`](#features-elsewhere) | Bringing in other tools' work | 5 | 461 | 0 | 0 | foundations, setup, thread | 1 | 1 | 0 | 1 | 394 | 12 |
| [`features/featureFlags`](#features-featureflags) | Feature flags menu | 1 | 78 | 0 | 0 | foundations, primitives | 0 | 0 | 1 | 1 | 84 | 5 |
| [`features/finder`](#features-finder) | Search palette (⌘K) | 13 | 2,690 | 3 | 396 | chrome, foundations, lib, primitives | 2 | 4 | 2 | 6 | 1,223 | 45 |
| [`features/foot`](#features-foot) | Status line and terminals | 3 | 758 | 1 | 41 | chrome, foundations, primitives, terminal, thread | 6 | 5 | 2 | 2 | 456 | 23 |
| [`features/home`](#features-home) | Home | 12 | 1,873 | 1 | 25 | board, chrome, composer, foundations, home, primitives, screens, thread | 1 | 7 | 1 | 5 | 2,063 | 65 |
| [`features/newProject`](#features-newproject) | New project tab (`/new`) | 6 | 2,265 | 1 | 97 | foundations, primitives, screens, setup | 5 | 5 | 9 | 4 | 1,869 | 68 |
| [`features/news`](#features-news) | Althar's own tab (`/althar`) | 5 | 472 | 1 | 34 | chrome, foundations, primitives, screens | 0 | 0 | 0 | 1 | 242 | 17 |
| [`features/phones`](#features-phones) | Pair a phone | 2 | 300 | 1 | 24 | primitives, setup | 4 | 2 | 0 | 1 | 301 | 14 |
| [`features/project`](#features-project) | Project screen | 16 | 4,496 | 4 | 218 | chrome, composer, coordinator, device, foundations, lib, primitives, screens, setup, thread | 3 | 30 | 2 | 19 | 7,487 | 296 |
| [`features/projectSettings`](#features-projectsettings) | Project settings room | 12 | 2,231 | 4 | 113 | chrome, foundations, primitives, screens, setup | 0 | 10 | 0 | 2 | 1,978 | 95 |
| [`features/quit`](#features-quit) | Quit with work under way | 1 | 35 | 0 | 0 | chrome | 0 | 0 | 1 | 1 | 80 | 6 |
| [`features/report`](#features-report) | Report a problem | 3 | 243 | 0 | 0 | chrome, foundations | 0 | 0 | 1 | 1 | 337 | 15 |
| [`features/repositories`](#features-repositories) | Project repositories | 5 | 836 | 2 | 35 | foundations, primitives, screens, setup | 1 | 6 | 2 | 1 | 568 | 31 |
| [`features/rules`](#features-rules) | Project rules (ADR-013/018) | 6 | 1,481 | 3 | 467 | foundations, lib, primitives, screens, setup | 0 | 1 | 0 | 4 | 1,108 | 52 |
| [`features/runs`](#features-runs) | Run button and runnables | 2 | 924 | 0 | 0 | chrome, foundations, setup | 2 | 3 | 0 | 3 | 941 | 35 |
| [`features/settings`](#features-settings) | Althar's settings (`/settings/$section`) and quick settings | 54 | 7,238 | 6 | 409 | chrome, foundations, home, primitives, screens, setup | 8 | 38 | 15 | 22 | 6,962 | 273 |
| [`features/start`](#features-start) | Start / welcome (`/`) | 6 | 1,442 | 1 | 43 | foundations, primitives, screens, setup | 1 | 7 | 6 | 5 | 1,710 | 68 |
| [`features/tabs`](#features-tabs) | Window tabs and bar | 11 | 1,625 | 1 | 10 | chrome, foundations | 3 | 0 | 3 | 5 | 1,323 | 57 |
| [`features/task`](#features-task) | Task screen (`/threads/$threadId`) | 36 | 9,752 | 6 | 285 | board, chrome, composer, coordinator, device, files, foundations, lib, outputs, primitives, thread | 5 | 72 | 5 | 29 | 12,014 | 500 |
| [`features/team`](#features-team) | Team (who does a plan) | 2 | 414 | 0 | 0 | coordinator, primitives, thread | 0 | 5 | 0 | 2 | 957 | 53 |
| [`features/update`](#features-update) | Store / version failure pages | 3 | 77 | 0 | 0 | screens | 0 | 0 | 4 | 1 | 96 | 5 |
| [`features/updates`](#features-updates) | Updates in the bar | 3 | 371 | 0 | 0 | chrome, screens, setup | 1 | 0 | 1 | 1 | 255 | 10 |
| [`features/usage`](#features-usage) | Plan usage | 4 | 448 | 0 | 0 | chrome, composer, primitives | 1 | 1 | 0 | 2 | 984 | 38 |
| [`features/workspaces`](#features-workspaces) | Workspaces on other computers | 17 | 4,087 | 5 | 1,234 | chrome, foundations, lib, primitives, screens, setup, thread | 0 | 0 | 3 | 6 | 1,922 | 53 |
| [`shared/account`](#shared-account) | Althar cloud account | 3 | 683 | 0 | 0 | chrome, screens | 1 | 12 | 0 | 1 | 348 | 19 |
| [`shared/calls`](#shared-calls) | Calls on the person | 5 | 367 | 0 | 0 | foundations, lib, thread | 0 | 0 | 0 | 5 | 453 | 26 |
| [`shared/cards`](#shared-cards) | Thread cards | 6 | 529 | 2 | 30 | composer, coordinator, foundations, primitives, setup, thread | 1 | 1 | 0 | 4 | 416 | 15 |
| [`shared/code`](#shared-code) | Code in a thread | 5 | 893 | 0 | 0 | files, foundations, primitives, thread | 6 | 2 | 2 | 4 | 642 | 21 |
| [`shared/composer`](#shared-composer) | Composer support | 10 | 1,976 | 0 | 0 | composer, outputs | 0 | 0 | 2 | 8 | 2,258 | 102 |
| [`shared/computers`](#shared-computers) | Computers and workers | 7 | 1,741 | 0 | 0 | board, chrome, foundations, home, setup | 3 | 5 | 1 | 4 | 956 | 41 |
| [`shared/conversation`](#shared-conversation) | The conversation view model | 5 | 1,300 | 0 | 0 | composer, thread | 0 | 15 | 0 | 2 | 825 | 28 |
| [`shared/dictation`](#shared-dictation) | Dictation (ADR-017) | 9 | 1,826 | 1 | 28 | composer, foundations, setup | 0 | 1 | 1 | 5 | 987 | 50 |
| [`shared/files`](#shared-files) | File viewer wiring | 3 | 132 | 0 | 0 | files, thread | 0 | 1 | 0 | 1 | 289 | 15 |
| [`shared/instructions`](#shared-instructions) | Person's instructions | 2 | 154 | 0 | 0 | primitives, setup | 0 | 1 | 0 | 0 | 0 | 0 |
| [`shared/items`](#shared-items) | Thread items | 7 | 1,075 | 0 | 0 | foundations, thread | 1 | 0 | 0 | 5 | 1,554 | 62 |
| [`shared/merges`](#shared-merges) | Merging pills | 3 | 216 | 0 | 0 | composer, lib | 0 | 0 | 0 | 1 | 166 | 7 |
| [`shared/models`](#shared-models) | Models and picker | 6 | 1,369 | 0 | 0 | chrome, composer, coordinator, foundations, outputs, primitives, setup | 0 | 4 | 0 | 3 | 1,011 | 37 |
| [`shared/relay`](#shared-relay) | Reach from anywhere (relay) | 2 | 250 | 0 | 0 | device, primitives, screens, setup | 1 | 2 | 0 | 2 | 236 | 14 |
| [`shared/repositories`](#shared-repositories) | Repositories helpers | 5 | 602 | 0 | 0 | setup | 1 | 2 | 3 | 0 | 0 | 0 |
| [`shared/tasks`](#shared-tasks) | Task words and rules | 16 | 863 | 2 | 47 | composer, foundations, lib, outputs, primitives, thread | 0 | 0 | 0 | 5 | 691 | 46 |
| [`shared/thread`](#shared-thread) | Thread rendering | 21 | 4,791 | 3 | 89 | coordinator, files, foundations, lib, outputs, primitives, thread | 1 | 2 | 2 | 15 | 4,280 | 220 |
| [`shared/window`](#shared-window) | The window itself | 20 | 1,141 | 1 | 43 | chrome, foundations, primitives, thread | 0 | 0 | 18 | 6 | 778 | 41 |
| [`shared/words`](#shared-words) | Formatting | 8 | 403 | 0 | 0 | device, foundations | 0 | 0 | 1 | 2 | 110 | 9 |
| tests only: `features (top level)` | tests not under one folder | | | | | | | | | 2 | 184 | 7 |
| tests only: `shared (top level)` | tests not under one folder | | | | | | | | | 2 | 784 | 51 |
| **Total** | | **439** | **80,801** | **59** | **4,012** | | | | | **242** | **80,405** | **3,320** |

Distinct API calls reached by the renderer through `client`: **318 of 352** RPCs in `packages/contracts/api.schema.json` (93 queries, 223 commands, 2 streams). The 34 it does not reach are in appendix C.

### 2.3 Navigation

#### Routes

TanStack Router 1.170 with **hash history**, because the window loads from a file. Router defaults:

- `defaultStaleTime: 0` with `defaultStaleReloadMode: 'blocking'`: every visit runs the loader again, and the loader waits
  only on what the window doesn't hold.
- `defaultPendingMs: 150`, `defaultPendingMinMs: 300`.

A route that loads keeps the old screen up until its reads arrive, so a screen opens whole. The tree is in `router.tsx`;
each feature owns its `route.tsx`.

| Path | Search params | Screen | Route file | Notes |
|---|---|---|---|---|
| `/` | `chat` (a chat thread opened in the middle of Home) | Start / welcome before any project; `HomeScreen` once there are projects | `features/start/route.tsx` | A remote workspace shows its own welcome |
| `/new` | — | New project tab | `features/newProject/route.tsx` | The project's id is made by the window (`proj_` + UUIDv7) |
| `/projects/$projectId` | `room` = `talk`·`board`·`both`·`automations`·`artifacts`·`settings`; `section` (project settings section); `automation` (an automation's page) | Project screen | `features/project/route.tsx` | `features/project/search.ts` |
| `/threads/$threadId` | — | Task screen | `features/task/route.tsx` | See the redirects below |
| `/settings/$section` | `signIn`, `account`, `agent`, `focus=task-folders`, `worker` | Althar's settings tab | `features/settings/route.tsx` | |
| `/pages/$owner` | — | A web page in a tab of its own | `features/browser/route.tsx` | |
| `/althar` | `view=coming` | Althar's own tab: What's new and Coming next | `features/news/route.tsx` | |

**How `/threads/$threadId` resolves.**

- `beforeLoad` redirects a person's chat to `/?chat=…`, and a coordinator's thread to its project with `room=talk`.
- The loader waits on `readFirst(threadReads…, synced.opening({of:'items', threadId}), machine)`.
- The task's face (Talk / Outputs / Graph) is screen state, not in the URL.

#### Tabs (`features/tabs`, `TabsFrame.tsx`)

The bar along the top, left to right:

1. **Home** tab (⌘1).
2. **Project tabs.** Reorderable, each with a count of what waits on the person.
3. **Page tabs** (`/pages/$owner`).
4. **Settings** tab, while open.
5. **Althar** tab, while open, with a dot after an update.
6. **+** for a new project.

Then, on the right:

- the workspace chip (⌘⇧H menu);
- Updates;
- the load meter (CPU/MEM, polled every 3 s while visible, with a peek);
- the plan gauge (⌘U peek);
- the offline mark;
- "sign-in ending" and "signed out" lines;
- the quick-settings gear (⌘,);
- off a Mac, the window's own buttons.

Tabs persist in `localStorage['althar.tabs']`. `althar://new` draft links arrive through `host.onDraftLink` and open the
new-project tab filled in.

#### What each screen holds

- **Project rooms** (`features/project/rooms.ts`): Talk (the coordinator's conversation), Board, Both (side by side, with a
  draggable width and a swappable side), Automations, Artifacts, Settings.
- **Task faces**: Talk, Outputs ("out"), Graph.
- **Board lanes**: Up next, Running, Needs you, Settled. Each folds to a rail, and the folds persist.
- **Althar settings sections** (14): `account`, `agents`, `mcp-servers`, `skills`, `instructions`, `code-hosts`, `tasks`,
  `pull-requests`, `computers`, `this-mac` (named for the platform), `notifications`, `appearance`, `editor-and-browser`,
  `about`. There are quick cards on top, and the same settings in the **quick settings** popover from the bar.
- **Project settings sections** (7): `general`, `code`, `tasks`, `rules`, `running`, `instructions`, `notes`.
- **Welcome steps**: projects, coordinator, makers, review (the tour, once); then agents, project, bring, code, issues.

#### Overlays and dialogs (not routes)

- **Finder** / one box (⌘K).
- Quick settings (⌘,).
- Plan peek (⌘U).
- Report a problem (Help menu, or wherever `reportProblem` is called).
- Quit with work under way, asked by main.
- Connect a workspace, Manage workspaces, Set up, and Add a worker (from the workspace chip menu, ⌘⇧H).
- Pair a phone.
- Feature flags (dev builds only).
- Team (who leads and reviews).
- Connect a service (a dialog or a side panel).
- The changes viewer over the whole window (⌘D, file by file, with line comments).
- The lightbox for pictures (`ThreadHost`).
- The code panel or workbench beside a thread.
- Loose dictation's "Place it in…" chooser.
- The asides search (⌘J).
- Confirm dialogs (kit).
- Hover cards (`HoverCardProvider` at the root).

#### Keyboard shortcuts in the renderer

"⌘" is Ctrl off a Mac (`primaryDown` / `modKey`). The kit's components have keys of their own, which the kit survey lists.
Some seen from here: the composer's ⌘↵ send now and ⌘. stop, ⌘P pin in the model browser, ⌘F find in the file viewer,
terminal and Artifacts, j/↓ step in `ChangeView`, terminal copy and paste.

| Keys | What | Where |
|---|---|---|
| ⌘1…⌘9 | Go to the n-th tab (⌘1 = Home) | `features/tabs/TabsFrame.tsx` |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab | `TabsFrame.tsx` |
| ⌘K | Finder (one box) | `TabsFrame.tsx`; inside the box, ⌘K or → at the end lists a row's actions (`OneBox.tsx`) |
| ⌘U | Plan usage peek | `TabsFrame.tsx` |
| ⌘N | New project (on Start: choose a folder) | `TabsFrame.tsx`, `features/start/StartView.tsx` |
| ⌘, | Quick settings | `TabsFrame.tsx` (by `code === 'Comma'`) |
| ⌘⇧, | Settings tab | `TabsFrame.tsx` (found in an earlier pass) |
| ⌘⇧H | Workspaces / Computers menu | Main's menu, File › Computers…; the workspace chip |
| ⌘⌥⇧F | Feature flags (dev builds) | `features/featureFlags/FeatureFlagsMenu.tsx` |
| c / b / t | Project: toggle Talk / Board panes, toggle the foot (status line) | `features/project/ProjectView.tsx` |
| c / o / g | Task: Talk / Outputs / Graph faces | `features/task` (found in an earlier pass; handler file not confirmed again) |
| p | Task: a page beside the thread | `features/task` (earlier pass, not confirmed again) |
| Escape | Task: back; closes panels | `features/task/TaskView.tsx` and dialogs |
| ⌘D | Task: changes over the whole window | `features/task/TaskView.tsx` (`diffKey: modKey('D')`) |
| ⌘J | Project: search across asides and conversations | `features/project` (earlier pass) |
| ⌘⇧C | Comment on a page (point & comment) | `features/browser/PageView.tsx` |
| ⌘⇧D | Dictation anywhere: press to toggle, hold to talk; Escape discards | `shared/dictation/useDictation.ts`, `Carried.tsx`, `text.ts` |
| Ctrl+backtick | Open a terminal (the task's worktree on a task screen) | `features/foot/Foot.tsx` |
| m | Code panel: cycle markdown and source modes | `shared/code/codeHost.tsx` |
| ↑ / ↓ / Enter (with Alt) | Code panel: step through names, open | `shared/code/codeHost.tsx` |
| ⌘↵ | Code panel: open in editor. Start: make the project. New project: create. Report: send. Composer: send now. | various |
| [ / ] | Canvas: older / newer version | `features/canvases/CanvasHost.tsx` |
| v / h / u | Canvas of boards: point / hand / … tools | `CanvasHost.tsx` |
| Shift+1 / Shift+0 / = / - | Canvas: fit / 100% / zoom in / zoom out | `CanvasHost.tsx` |
| ↑ ↓ PageUp PageDown Home End Enter | Finder list | `features/finder/Parts.tsx` |
| Tab / → / Escape / Backspace | Finder: ask the coordinator / a row's actions / close / leave a scope | `features/finder/OneBox.tsx` |
| `#` `/` `"` `!` `>` typed first | Finder scopes: numbers, files, said words, notes, actions | `features/finder/match.ts`, `entries.ts` |
| Enter / Escape | Inline edits (rename a workspace, etc.) | `features/workspaces/EditConnection.tsx`, `ManageWorkspaces.tsx` |
| Q | Quote the selected agent words into the composer | `shared/conversation/QuoteSelected.tsx` |
| `/` in the composer | Slash commands: `/goal`, `/compact`, `/interrupt`, `/rename`, `/run`, `/aside`, `/model`, `/clear`, plus the agent's own skills and commands (`usePicks`) | `shared/composer`, `shared/conversation/usePicks.ts` |

#### Command palette

The **Finder** (`features/finder`, 2,690 lines) is the palette.

- **What it finds:** tasks, pull requests, issues, conversations, said words, notes, files, places and actions.
- **Ranking** runs in a Web Worker (`rank.worker.ts`; only changed entries are posted, `held.ts`), with a forgiving matcher
  (`match.ts`).
- **Empty state:** this task's actions, what needs you, recent places, and actions with their keys.
- **Rows** show their shortcut (`Kbd`).
- **Data:** it reads the runtime's search catalog through `client.getSearchDocuments` (a written method). While the catalog
  is still indexing, it polls every 1 s.

#### Menus

- **macOS app menu** (main): Help › Report a problem (`althar:report` → `report.onAsked`), and File › Computers… (⌘⇧H).
- **Off Mac:** a trimmed, hidden menu with File, Edit and View.
- **The tray / menu-bar mark** (made in `main/edge/edgeWindows.ts` when the edge is a sheet). A click toggles the sheet,
  and on macOS and Windows hovering readies it. Off a Mac it also has a context menu (open Althar, quit) that carries what
  the sheet would, since an AppIndicator may never deliver the click. Its picture shows whether something waits.
- **In-window menus** are the kit's, built on radix-ui (25 kit files): the project ⋯, the task ⋯, the tab context menu, the
  workspace chip menu, and the project hover menu on Home.

#### Window state kept on disk by the renderer

There are about 30 `localStorage` keys.

- **Tabs and layout:** `althar.tabs` (open tabs), `althar.lanes` (board lane folds), `althar.running` (running order),
  `althar.arrived` (settled arrivals already animated), `althar.foot`, `althar.both` and `althar.swapped` (the Both
  layout), `althar.bench` and `althar.bench.page` (workbench widths).
- **Drafts:** `althar.drafts` (composer drafts per thread), `althar.drafts.dictated`, `althar.drafts.comments:*`
  (comments waiting in a draft).
- **Pickers and pages:** `althar.models` (pinned models), `althar.pages` (page state per owner), `althar.search.uses`
  (finder recency), `althar.artifactChat`.
- **Seen and dismissed:** `althar.usage`, `althar.home.ask`, `althar.news`, `althar.updates.hidden`, `althar.firstConnections`,
  `althar.unsentBringIns`, `althar.homeToured`, `althar.toured`, `althar.door`.
- **Other:** `althar.projectWorkers.*`, `althar.dictation.microphone`, and the run place keys.

**Elsewhere:**

- **IndexedDB:** one store, `althar.draft-crops`, holding the picture crops of comments waiting in a draft.
- **sessionStorage:** `althar.opened`.

The store itself is in memory only. `keptFor(workspaceId)` keeps it per workspace for the page's life; the comment calls
IndexedDB persistence "for later".


### 2.4 Each folder in detail

For each folder: what the person sees and does, every file with its line count, the kit names it imports by area, the API calls it makes and the Host members it reaches. Kit names and calls are by grep of imports and `client.<call>` (chained `client\n.call` included); a call reached through a helper that takes the client under another name is missed, so the per-folder call lists are a floor (the renderer-wide total, 318, also counts the store's and the connection's own calls).

#### `(root)` — Entries and router
<a id="root"></a>

The window's entry (`main.tsx`), the root route (`root.tsx`: tabs frame, kept screens, hover-card provider, notification-click navigation via `host.onOpen`, read-on-intent, Feature flags menu), the route tree (`router.tsx`: hash history, `PENDING = {after:150, atLeast:300}` ms), the edge's entry (`edge.tsx`) and `global.d.ts` (`window.althar: Host`).

- **Files** (5 TS/TSX, 359 lines; 2 CSS, 27 lines): `app.css` 14, `edge.css` 13, `edge.html` 18, `edge.tsx` 68, `global.d.ts` 8, `index.html` 18, `main.tsx` 168, `root.tsx` 60, `router.tsx` 55
- **Kit** — **primitives** (1): HoverCardProvider; **screens** (2): Launch, OpenFailed
- **Client, not an RPC by name** (written methods or fields): `behind`, `workspace`
- **Host** — `onOpen`, `onStoreFailed`, `startup`, `workspaces`
- **Tests**: 5 files, 1,080 lines, 36 cases

#### `data` — Data layer
<a id="data"></a>

The client made from the contract (`client.ts`), the window's store wrapper (`synced.ts`), the TanStack Query cache and its keys (`reads.ts`), the change feed (`feed.ts`), opening the window (`open.ts`), instant presses (`press.ts`, `goneAtOnce.ts`), window-wide merge / merge-when-green state (`merges.ts`, `whenGreen.ts`), models shared by every picker (`models.ts`), board/home projections of the store (`boards.ts`), read-ahead on hover/focus (`intent.ts`), agent renames (`agentRenames.ts`), log-position checks (`checkedWatch.ts`), a workspace window's host wrapper (`workspaceConnection.ts`) and the services context with the `Host` interface (`Services.tsx`). See section 3.

- **Files** (16 TS/TSX, 3,573 lines; 0 CSS, 0 lines): `data/Services.tsx` 537, `data/agentRenames.ts` 47, `data/boards.ts` 102, `data/checkedWatch.ts` 24, `data/client.ts` 558, `data/feed.ts` 429, `data/goneAtOnce.ts` 27, `data/intent.ts` 130, `data/merges.ts` 343, `data/models.ts` 266, `data/open.ts` 103, `data/press.ts` 55, `data/reads.ts` 364, `data/synced.ts` 308, `data/whenGreen.ts` 160, `data/workspaceConnection.ts` 120
- **Kit** — **primitives** (1): MergeStanding
- **API reads** (46): `countTableRows`, `findWorkspaceFolders`, `getAgentTools`, `getArtifactsPlace`, `getAutomation`, `getAutomations`, `getCanvas`, `getCloudAccount`, `getCloudPlaces`, `getCloudSignInWays`, `getCoordinator`, `getHome`, `getInstructions`, `getMachine`, `getModels`, `getPins`, `getPlanUsage`, `getProjectNotes`, `getProjectPulse`, `getProjectRules`, `getProjectTracker`, `getRepositories`, `getServerDetail`, `getSettingChanges`, `getSettings`, `getTaskFolders`, `getThread`, `getVocabulary`, `listAgentCommands`, `listArtifactsDrawing`, `listCanvases`, `listConnections`, `listContainers`, `listHostRepositories`, `listProjects`, `listRepositoryFolders`, `listRepositoryOwners`, `listSkills`, `readCanvasText`, `readDocument`, `readHostReach`, `readOutput`, `readTable`, `searchTasks`, `status`, `watchLive`
- **API commands** (7): `leaveMergeLine`, `leftHome`, `merge`, `mergeWhenGreen`, `setAgentOff`, `setDefaultEffort`, `setModelBlocked`
- **Client, not an RPC by name** (written methods or fields): `behind`, `connection`, `workspace`
- **Host** — `canvases`, `pages`, `report`, `reportProblem`, `startup`, `workspaces`, `wslFolder`
- **Tests**: 13 files, 3,440 lines, 136 cases

#### `features/accounts` — Agent accounts
<a id="features-accounts"></a>

An agent's accounts as quiet lines (order tried, sign in again, rename, move, remove with an Undo moment, sign out). Signing in runs the agent's own login: browser round-trip, pasted code, or device code (`useAccountSignIn`). Hosted by Settings › Agents and the welcome.

- **Files** (3 TS/TSX, 695 lines; 0 CSS, 0 lines): `features/accounts/AgentAccounts.tsx` 188, `features/accounts/useAccountRemoval.ts` 64, `features/accounts/useAccountSignIn.ts` 443
- **Kit** — **foundations** (1): SignInWay; **setup** (5): AccountEntry, AccountSignIn, AccountSignInStep, Accounts, accountsText
- **API reads** (2): `findAccounts`, `getAccountSignIn`
- **API commands** (7): `addAccount`, `cancelAccountSignIn`, `pasteAccountSignInCode`, `removeAccount`, `renameAccount`, `signInAccount`, `startAccountSignIn`
- **Client, not an RPC by name** (written methods or fields): `connection`
- **Host** — `pickFolder`
- **Tests**: 2 files, 674 lines, 35 cases

#### `features/automations` — Automations
<a id="features-automations"></a>

A project's Automations room: cards (the one that paused itself first), one automation's own page (`?room=automations&automation=`), a new one (blank or from starters), its card in the coordinator's thread (proposed, changed, folded once on, resume / run now, deleted). `words.ts` (486 lines) words schedules, next run, run outcomes and limits.

- **Files** (6 TS/TSX, 1,657 lines; 1 CSS, 22 lines): `features/automations/AutomationCardOf.tsx` 175, `features/automations/AutomationInThread.tsx` 183, `features/automations/Automations.module.css` 22, `features/automations/AutomationsView.tsx` 456, `features/automations/lead.ts` 19, `features/automations/useAutomations.ts` 338, `features/automations/words.ts` 486
- **Kit** — **coordinator** (6): AutomationAsk, AutomationCard, AutomationCardProps, AutomationChoice, AutomationNote, AutomationPick; **foundations** (1): AutomationRunState; **primitives** (1): Problem; **screens** (6): AutomationLimit, AutomationPage, AutomationTile, AutomationTone, AutomationTrigger, Automations
- **API commands** (9): `changeAutomation`, `deleteAutomation`, `makeAutomation`, `pauseAutomation`, `runAutomationNow`, `setAutomationPostsReviews`, `setAutomationsPaused`, `turnOnAutomation`, `undoAutomationChange`
- **Tests**: 2 files, 1,370 lines, 59 cases

#### `features/board` — Board
<a id="features-board"></a>

A project's board, lanes Up next / Running / Needs you / Settled (each collapsible to a rail, kept per window), cards that open their task; Push and Accept-and-merge in place; calls answered; settled rows with closing an abandoned PR; running order and folds kept in localStorage; arrivals into Settled animated once (`arrived.ts`). `DockView.tsx` is the former dock beside the board, "now unused" per ARCHITECTURE.md. `useWorkActions` is shared by the dock, board and home.

- **Files** (11 TS/TSX, 3,319 lines; 1 CSS, 37 lines): `features/board/Board.module.css` 37, `features/board/BoardView.tsx` 1846, `features/board/DockView.tsx` 283, `features/board/arrived.ts` 63, `features/board/folds.ts` 90, `features/board/lanes.ts` 229, `features/board/needs.ts` 88, `features/board/runningOrder.ts` 46, `features/board/started.ts` 93, `features/board/useBoard.ts` 143, `features/board/useClosePullRequests.ts` 29, `features/board/useWorkActions.ts` 409
- **Kit** — **board** (27): Board, BoardCard, BoardCardProps, BoardColumn, BoardDivider, BoardEmpty, BoardFolds, BoardList, BranchChip, CallCard, ChangeMarkTone, Fact, FactLine, FileChips, Findings, FoldedRow, KeptRow, NO_FOLDS, NextLine, NextRow, PullChip, ScratchShelf, SettleWays, SettledRow, StartedBy, Thumbs, boardCardText; **chrome** (3): AbandonTask, WorkNeed, heldBackWords; **dock** (4): AcceptPeek, Dock, PeekStep, WorkPeek; **foundations** (8): BoardLane, Outcome, TaskKind, TaskStatus, TrackStep, Wait, taskStatusText, unreachable; **primitives** (8): ActionButton, Button, LinkButton, MenuItem, MergeButton, NextStep, Problem, trackOf; **thread** (1): StartedTone
- **API reads** (2): `getCoordinator`, `getThread`
- **API commands** (22): `abandonTask`, `answer`, `answerStuck`, `closePullRequest`, `fixAfterMerge`, `fixWithCoordinator`, `interrupt`, `keepTaskForLater`, `leaveAfterMerge`, `lineOldestFirst`, `markTaskDone`, `mergeHere`, `moveInLine`, `openChange`, `push`, `resolveConflictsNow`, `resumeTask`, `send`, `settledWithOnePress`, `ship`, `startAnyway`, `startSession`
- **Tests**: 8 files, 4,893 lines, 177 cases

#### `features/browser` — Pages beside conversations (ADR-100)
<a id="features-browser"></a>

A web page beside a conversation or in a tab of its own (`/pages/$owner`): the kit's PagePanel over the page that main lays as a `WebContentsView` at the measured rect (sent every frame of a drag), a picture of the page while a window menu or dialog covers it (`cover.ts`), point & comment (⌘⇧C) written over a screenshot, viewport presets (fit, desktop 1440×900, laptop 1280×800, tablet 820×1180, phone 390×844), where links open (`opener.ts`), per-owner page state (`pages.ts`, kept in localStorage `althar.pages`).

- **Files** (5 TS/TSX, 1,171 lines; 1 CSS, 24 lines): `features/browser/PageTab.module.css` 24, `features/browser/PageView.tsx` 528, `features/browser/cover.ts` 64, `features/browser/opener.ts` 215, `features/browser/pages.ts` 287, `features/browser/route.tsx` 77
- **Kit** — **browser** (6): CommentBox, PageEmpty, PageFrame, PageLine, PagePanel, PageViewportOption; **composer** (1): CommentChip; **foundations** (4): Room, chord, keys, primaryDown
- **API reads** (1): `listLaunches`
- **API commands** (1): `runProject`
- **Host** — `pages`
- **Tests**: 1 files, 1,158 lines, 52 cases

#### `features/canvases` — Canvases and artifacts (ADR-104)
<a id="features-canvases"></a>

A project's Artifacts view (cards or table), an artifact's room (artifact plus its own chat), an artifact in the thread that started it and on the board, and `CanvasHost` (720 lines): a canvas beside a conversation by kind — document = Althar's Markdown with mermaid diagrams, diagram, SVG/picture as image, PDF/workbook/film in the file viewer, an HTML page as a main-process `WebContentsView` in the project's canvas partition, and a "canvas of boards" on Althar's ground (pan/zoom/point tools, pins). Version stepping ([ / ]), Save to repo, Download (PNG/PDF made in main), comments waiting in the draft, "seen" tracking.

- **Files** (12 TS/TSX, 2,199 lines; 3 CSS, 125 lines): `features/canvases/ArtifactInThread.tsx` 103, `features/canvases/ArtifactOnBoard.tsx` 178, `features/canvases/ArtifactRoom.module.css` 107, `features/canvases/ArtifactRoom.tsx` 443, `features/canvases/ArtifactsView.tsx` 209, `features/canvases/CanvasHost.tsx` 720, `features/canvases/DownloadCanvas.module.css` 14, `features/canvases/DownloadCanvas.tsx` 118, `features/canvases/SaveCanvas.module.css` 4, `features/canvases/SaveCanvas.tsx` 147, `features/canvases/arrivals.ts` 37, `features/canvases/boards.ts` 141, `features/canvases/draftVersions.ts` 31, `features/canvases/opening.ts` 29, `features/canvases/seen.ts` 43
- **Kit** — **board** (3): ArtifactTile, BoardCard, BoardCardProps; **browser** (1): CommentBox; **composer** (1): DictationTray; **files** (1): FileViewer; **foundations** (2): Room, TaskStatus; **primitives** (8): Button, IconButton, Menu, MenuItem, Popover, Problem, ResizeHandle, Skeleton; **screens** (4): ArtifactRow, Artifacts, ArtifactsFilter, ArtifactsLayout; **thread** (11): ArtifactDrawing, ArtifactHead, ArtifactHeadArtifact, ArtifactPicture, CanvasPagePlace, CanvasPanel, CanvasPanelComment, CanvasPicture, Markdown, SaveToRepo, useThreadShell
- **API commands** (8): `abandonTask`, `answerQuestion`, `deleteCanvas`, `saveCanvas`, `seeCanvas`, `send`, `startTask`, `stopSavingCanvas`
- **Host** — `canvases`
- **Tests**: 5 files, 2,781 lines, 101 cases

#### `features/connections` — Code hosts and trackers
<a id="features-connections"></a>

Settings › Code hosts and trackers (connected first, then the rest), and the walk in to a service (`ConnectFlow`, 1,084 lines; `useConnect`, 690): ways that work here (browser OAuth where Althar's app is set up, gh/glab sign-in, token on a pre-filled page, a company server by address), one step at a time, clipboard token detection while a step waits, then what the connection can do. Hosted in Settings, a side panel beside a task's outputs (`ConnectPanel`) or a dialog (`ConnectDialog`).

- **Files** (8 TS/TSX, 2,602 lines; 1 CSS, 103 lines): `features/connections/CodeHostsSection.tsx` 251, `features/connections/ConnectDialog.tsx` 130, `features/connections/ConnectFlow.tsx` 1084, `features/connections/ConnectPanel.tsx` 44, `features/connections/Connections.module.css` 103, `features/connections/ConnectionsView.tsx` 168, `features/connections/useConnect.ts` 690, `features/connections/useConnections.ts` 54, `features/connections/ways.ts` 181
- **Kit** — **foundations** (3): Brand, BrandMark, CanState; **lib** (1): inOrder; **primitives** (13): Button, CopyButton, Dialog, Heading, LinkButton, Menu, MenuItem, Problem, SidePanel, SidePanelBody, SidePanelTitle, Skeleton, dialogText; **setup** (23): ConnectActions, ConnectCan, ConnectCard, ConnectChecks, ConnectClip, ConnectCode, ConnectFacts, ConnectField, ConnectFound, ConnectPerms, ConnectSteps, ConnectText, ConnectWaiting, ConnectWayOption, ConnectWays, Connections, ControlLine, ServiceConnection, ServiceOption, SettingDrill, SettingGroup, SettingItem, SettingItems
- **API reads** (4): `checkConnection`, `findServer`, `getConnectGuide`, `getSignIn`
- **API commands** (5): `cancelSignIn`, `connectCli`, `connectToken`, `disconnect`, `startSignIn`
- **Host** — `clipboardToken`
- **Tests**: 2 files, 2,194 lines, 59 cases

#### `features/edge` — Edge of the screen (separate page)
<a id="features-edge"></a>

The island round the notch (kit `Island`, ink sheet) or the menu bar / tray sheet (kit `EdgeSheet`, paper): what waits on the person across projects (answered in place where one click will do, otherwise opened in the window) and one line of work in progress; a call arriving is said for a moment (`SAY_FOR`). Rendered by `edge.tsx`, its own port, cache, store and feed.

- **Files** (2 TS/TSX, 318 lines; 1 CSS, 6 lines): `features/edge/Edge.module.css` 6, `features/edge/EdgeView.tsx` 175, `features/edge/useEdge.ts` 143
- **Kit** — **home** (5): EdgeSheet, ISLAND_HOVER, Island, IslandSaying, NotchSize
- **API reads** (1): `getHome`
- **API commands** (1): `answer`
- **Host** — `edgeDrawn`, `edgeSize`, `onEdgePointed`, `openInWindow`
- **Tests**: 2 files, 493 lines, 18 cases

#### `features/elsewhere` — Bringing in other tools' work
<a id="features-elsewhere"></a>

The kit's OtherTools tiles from what the runtime found (other agents' worktrees, setups, conversations), picks, and bringing them in once the project is made; failed bring-ins said in the conversation with Try again (kept in localStorage `althar.unsentBringIns`).

- **Files** (5 TS/TSX, 461 lines; 0 CSS, 0 lines): `features/elsewhere/NotBroughtInOf.tsx` 48, `features/elsewhere/UnsentBringIn.tsx` 45, `features/elsewhere/tiles.tsx` 149, `features/elsewhere/unsent.ts` 110, `features/elsewhere/useElsewhere.ts` 109
- **Kit** — **foundations** (2): Brand, Icon; **setup** (2): OtherToolItem, OtherToolTile; **thread** (1): NotBroughtIn
- **API reads** (1): `lookElsewhere`
- **API commands** (1): `bringIn`
- **Tests**: 1 files, 394 lines, 12 cases

#### `features/featureFlags` — Feature flags menu
<a id="features-featureflags"></a>

Dev builds only: ⌘⌥⇧F / Ctrl+Alt+Shift+F opens a dialog of switches (currently one flag, `accounts`).

- **Files** (1 TS/TSX, 78 lines; 0 CSS, 0 lines): `features/featureFlags/FeatureFlagsMenu.tsx` 78
- **Kit** — **foundations** (1): primaryDown; **primitives** (4): Dialog, FormRow, Problem, Switch
- **Host** — `features`
- **Tests**: 1 files, 84 lines, 5 cases

#### `features/finder` — Search palette (⌘K)
<a id="features-finder"></a>

One box over the window (`OneBox`, 659 lines): finds tasks, pull requests, issues, conversations, said words, notes, files, places and actions; typed scopes `#` (numbers), `/` (files), `"` (said), `!` (notes), `>` (actions); Tab asks the coordinator; → lists a row's other actions; empty state lists this task's actions, needs-you, recent, actions with keys. Ranking runs in a Web Worker (`rank.worker.ts`, only changed entries posted, `held.ts`); forgiving matcher (`match.ts`); morph animations (`morph.ts`: chosen row's name lifts into a chip, box height glides). Also used as the chooser for "Place it in…" of loose dictation.

- **Files** (13 TS/TSX, 2,690 lines; 3 CSS, 396 lines): `features/finder/FinderView.tsx` 301, `features/finder/OneBox.tsx` 659, `features/finder/Parts.tsx` 359, `features/finder/SearchNotice.tsx` 37, `features/finder/catalog.ts` 54, `features/finder/entries.ts` 262, `features/finder/held.ts` 80, `features/finder/match.ts` 190, `features/finder/model.ts` 268, `features/finder/morph.css` 3, `features/finder/morph.ts` 345, `features/finder/one.module.css` 161, `features/finder/rank.worker.ts` 19, `features/finder/revealSearch.ts` 31, `features/finder/search.module.css` 232, `features/finder/useRanked.ts` 85
- **Kit** — **chrome** (1): SearchDialog; **foundations** (4): Icon, IconName, Room, modKey; **lib** (4): MOTION, SCALE, inOrder, reducedMotion; **primitives** (2): Button, Kbd
- **API reads** (2): `getSearchDocuments`, `getSearchFiles`
- **API commands** (4): `answer`, `merge`, `resumeTask`, `stopTask`
- **Client, not an RPC by name** (written methods or fields): `connection`
- **Host** — `dictation`, `workspaces`
- **Tests**: 6 files, 1,223 lines, 45 cases

#### `features/foot` — Status line and terminals
<a id="features-foot"></a>

The status line along a project's/task's foot (toggle with `t`, kept per window): the project's runs and terminals; a press raises a drawer with a run's output (open, stop, run again, help me fix it, a terminal where it ran) or a terminal (xterm via the kit's `TerminalView`). Ctrl+backtick opens a terminal (task worktree on a task screen). Optimistic terminal open/close (`store.ts`).

- **Files** (3 TS/TSX, 758 lines; 1 CSS, 41 lines): `features/foot/Foot.module.css` 41, `features/foot/Foot.tsx` 365, `features/foot/shown.ts` 44, `features/foot/store.ts` 349
- **Kit** — **chrome** (6): RunMark, RunPhase, RunWords, StatusDrawer, StatusItem, StatusLine; **foundations** (1): Icon; **primitives** (3): Button, IconButton, Path; **terminal** (2): TerminalSession, TerminalView; **thread** (1): RunConsole
- **API reads** (6): `attachTerminal`, `listLaunches`, `listTerminals`, `readLaunchOutput`, `resizeTerminal`, `writeTerminal`
- **API commands** (5): `clearLaunch`, `closeTerminal`, `openTerminal`, `runProject`, `stopLaunch`
- **Host** — `paste`, `pathOfFile`
- **Tests**: 2 files, 456 lines, 23 cases

#### `features/home` — Home
<a id="features-home"></a>

The workspace home once there are projects (kit `Home`): the ask box with rotating ideas (to a project's coordinator or a chat on no project), Needs you across projects (answered in place: permissions, push, accept & merge), what the loop did since you left, projects with marks and a hover menu (conversation, settings, remove), the person's chats (pinned, archived, open in the middle via `?chat=`). Kept as a screen while elsewhere.

- **Files** (12 TS/TSX, 1,873 lines; 1 CSS, 25 lines): `features/home/ChatOpen.tsx` 62, `features/home/Home.module.css` 25, `features/home/HomeAsk.tsx` 67, `features/home/HomeScreen.tsx` 33, `features/home/HomeView.tsx` 451, `features/home/asked.ts` 48, `features/home/glance.ts` 118, `features/home/handOff.ts` 32, `features/home/ideas.ts` 17, `features/home/needs.tsx` 471, `features/home/useAsk.ts` 98, `features/home/useChats.ts` 387, `features/home/useHome.ts` 89
- **Kit** — **board** (1): Fact; **chrome** (1): RemoveProject; **composer** (3): Pickers, PlacePick, asQuote; **foundations** (4): IconName, ProjectInk, Room, modKey; **home** (7): ChatList, ChatListItem, EdgeWork, Ideas, NeedLine, OtherWorkspaces, ProjectRef; **primitives** (4): Button, LinkButton, MergeButton, Problem; **screens** (7): ChatBarProject, Home, HomeEvent, HomeNeed, HomeOpenChat, HomeRun, WorkspaceProject; **thread** (3): PermissionAnswers, TaskFace, Thread
- **API reads** (1): `getThread`
- **API commands** (7): `leftHome`, `markTaskDone`, `pinTask`, `removeProject`, `renameTask`, `send`, `startTask`
- **Host** — `workspaces`
- **Tests**: 5 files, 2,063 lines, 65 cases

#### `features/newProject` — New project tab (`/new`)
<a id="features-newproject"></a>

A project before it exists, in a tab of its own, under an id the window made (`proj_` + UUIDv7): name, ink, where code comes from (clone from a host, folders on this computer, new repository), where it lives, where issues go, hosts/trackers connected in place, drop folders, WSL folder offer. Draft kept for the launch (`draft.ts`, 780 lines).

- **Files** (6 TS/TSX, 2,265 lines; 1 CSS, 97 lines): `features/newProject/NewProject.module.css` 97, `features/newProject/NewProjectView.tsx` 270, `features/newProject/SetupSide.tsx` 448, `features/newProject/draft.ts` 780, `features/newProject/route.tsx` 31, `features/newProject/useNewProject.ts` 293, `features/newProject/useSetup.ts` 443
- **Kit** — **foundations** (6): Brand, BrandMark, Icon, ProjectInk, keys, modKey; **primitives** (5): Button, LinkButton, Menu, MenuItem, Select; **screens** (9): NewProject, NewProjectFinding, NewProjectFolder, NewProjectFound, NewProjectSuggestion, UpdateWorkspace, olderLine, repositoryFolder, workspaceWelcomeText; **setup** (18): HostedRepository, NewRepositoryFields, OtherTools, RepositoryPick, SetupConnectRow, SetupDrop, SetupFixed, SetupHost, SetupLimited, SetupPick, SetupPicks, SetupRepositories, SetupSection, SetupSource, SetupStatus, SetupWay, SetupWays, SetupZone
- **API reads** (5): `findWorkspaceFolders`, `grantWorkspaceFolder`, `makeRepository`, `placeRepository`, `readFolder`
- **API commands** (5): `cloneRepository`, `openProject`, `prepareFolder`, `publishRepository`, `setProjectTracker`
- **Client, not an RPC by name** (written methods or fields): `connection`
- **Host** — `clonePlace`, `grantDropped`, `grantFound`, `openFolderAccess`, `pickClonePlace`, `pickFolders`, `pickPlace`, `workspaces`, `wslFolder`
- **Tests**: 4 files, 1,869 lines, 68 cases

#### `features/news` — Althar's own tab (`/althar`)
<a id="features-news"></a>

What's new (this release's notes, from the site's bundled content) and Coming next (roadmap); a quiet dot after an update until looked at; closable (state in localStorage `althar.news`).

- **Files** (5 TS/TSX, 472 lines; 1 CSS, 34 lines): `features/news/AltharPage.module.css` 34, `features/news/AltharPage.tsx` 116, `features/news/notes.ts` 159, `features/news/route.tsx` 31, `features/news/store.ts` 88, `features/news/useNews.ts` 78
- **Kit** — **chrome** (2): TaskHeader, TitleBar; **foundations** (3): IconName, Logo, TaskStatus; **primitives** (1): Heading; **screens** (11): ComingNext, FeatureArtKey, FollowLink, RoadmapItem, RoadmapPictureKey, WhatsNew, WhatsNewFeature, YourWorkers, compareVersions, firstSentence, named
- **Tests**: 1 files, 242 lines, 17 cases

#### `features/phones` — Pair a phone
<a id="features-phones"></a>

Dialog from the workspaces menu / Settings › Computers: phone access switch, a pairing code (QR) polled until used, and the paired devices with Remove.

- **Files** (2 TS/TSX, 300 lines; 1 CSS, 24 lines): `features/phones/Phones.module.css` 24, `features/phones/PhonesDialog.tsx` 64, `features/phones/usePairing.ts` 236
- **Kit** — **primitives** (2): Dialog, Notice; **setup** (4): PairPhone, PairPhoneState, PairedPhone, PhoneList
- **API reads** (4): `createPairingCode`, `getPairingStatus`, `getPhoneAccess`, `listClientDevices`
- **API commands** (2): `revokeConnectionDevice`, `setPhoneAccess`
- **Tests**: 1 files, 301 lines, 14 cases

#### `features/project` — Project screen
<a id="features-project"></a>

A project's header (mark, name, standing chip, views, Run, ⋯ with Layout) and its rooms: Talk (coordinator conversation), Board, Both side by side (draggable width, swappable side; `c`/`b` toggle, `t` the foot), Automations, Artifacts, Settings. The coordinator's thread shows task cards (plan with countdown before start, then standing), drafting cards, task-ask cards, first-connections card, and Asides (chats on Scratch as pills over the conversation, ⌘J search across conversations, Make it a task, Clear). Where a plan runs (workspace or a worker, `runsOn.ts`).

- **Files** (16 TS/TSX, 4,496 lines; 4 CSS, 218 lines): `features/project/Asides.module.css` 51, `features/project/Asides.tsx` 694, `features/project/Card.module.css` 5, `features/project/Card.tsx` 682, `features/project/DraftingCard.tsx` 234, `features/project/FirstConnectionsView.tsx` 238, `features/project/Project.module.css` 159, `features/project/ProjectScreen.tsx` 85, `features/project/ProjectView.tsx` 1359, `features/project/TaskAskOf.module.css` 3, `features/project/TaskAskOf.tsx` 66, `features/project/asked.ts` 15, `features/project/clearChat.tsx` 70, `features/project/front.ts` 298, `features/project/hiddenCards.ts` 50, `features/project/rooms.ts` 39, `features/project/route.tsx` 34, `features/project/runsOn.ts` 160, `features/project/search.ts` 26, `features/project/useProject.ts` 446
- **Kit** — **chrome** (3): Pane, ProjectHeader, ProjectPart; **composer** (3): Behind, DictationTray, asQuote; **coordinator** (10): AsideCard, AsideState, IssueRefProps, LaunchPhase, LaunchPlace, LaunchStep, PresetOffer, TaskAsk, TaskCard, TaskLaunch; **device** (1): device; **foundations** (11): Icon, PermissionPolicy, Room, RuleKind, TaskEnd, TaskStatus, WorksIn, keys, modKey, permissionPolicyText, taskStatusText; **lib** (1): MOTION; **primitives** (4): IconButton, LinkButton, Problem, ResizeHandle; **screens** (1): projectRulesText; **setup** (3): FirstConnections, FirstConnectionsService, MarkGlance; **thread** (11): Aside, AsideMoves, AsidePill, ClearChatDialog, ClearKind, ClearedLine, TaskFace, Thread, ThreadMeasure, ThreadShellProvider, ThreadSkeleton
- **API reads** (3): `checkConnection`, `getCoordinator`, `listPresets`
- **API commands** (30): `abandonTask`, `answerTaskAsk`, `applyPreset`, `changePlan`, `clearView`, `createBranch`, `declinePresetOffer`, `forgetConversation`, `holdDraft`, `holdPlan`, `interrupt`, `markTaskDone`, `placePlan`, `removePreset`, `renameTask`, `reopenTask`, `runProject`, `savePreset`, `send`, `setEffort`, `setModel`, `shelveTask`, `showEarlier`, `startPlan`, `startSession`, `startTask`, `stopBackground`, `stopWaiting`, `switchAgent`, `undoClearView`
- **Host** — `pages`, `workspaces`
- **Tests**: 19 files, 7,487 lines, 296 cases

#### `features/projectSettings` — Project settings room
<a id="features-projectsettings"></a>

Laid out as Althar's Settings with a side nav: General (name in place, ink strip, half a year of merged work), Code and issues (repositories map and trackers, artifacts' place in git), Tasks (how tasks start/work/finish), Rules (features/rules), Running (what the project runs, in order, per-repository setup), Instructions, Notes; Remove project at the foot.

- **Files** (12 TS/TSX, 2,231 lines; 4 CSS, 113 lines): `features/projectSettings/ArtifactsGroup.tsx` 114, `features/projectSettings/CodeSection.tsx` 261, `features/projectSettings/GeneralSection.module.css` 16, `features/projectSettings/GeneralSection.tsx` 94, `features/projectSettings/NotesSection.tsx` 36, `features/projectSettings/ProjectSettings.module.css` 20, `features/projectSettings/ProjectSettingsPage.tsx` 246, `features/projectSettings/RunningSection.module.css` 37, `features/projectSettings/RunningSection.tsx` 243, `features/projectSettings/TasksSection.module.css` 40, `features/projectSettings/TasksSection.tsx` 525, `features/projectSettings/sections.ts` 47, `features/projectSettings/standing.ts` 58, `features/projectSettings/useProjectSettings.ts` 376, `features/projectSettings/useProjectTracker.ts` 126, `features/projectSettings/useSetups.ts` 105
- **Kit** — **chrome** (1): RemoveProject; **foundations** (6): BrandMark, Icon, IconName, LimitPolicy, ProjectInk, TaskEnd; **primitives** (12): BranchSelect, Button, Code, IconButton, LinkButton, Menu, MenuCheckboxItem, MenuGroup, Problem, Segmented, Select, Switch; **screens** (1): projectRulesText; **setup** (25): ContainerChoice, ControlLine, KeptNote, PULL_REQUEST_PREVIEW_SAMPLE, ProjectNotes, ProjectPulse, PullRequestPreview, SettingDrill, SettingGroup, SettingInfo, SettingItem, SettingItems, SettingList, SettingMore, SettingNote, SettingRow, SettingSwitch, SettingsLayout, SettingsNav, SetupTimeline, TrackerBinding, TrackerChoice, newProjectDefaultsText, repositoryFilesWords, upstreamOfferText
- **API commands** (10): `dropProjectNote`, `editProjectNote`, `lookForConflicts`, `removeProject`, `renameProject`, `setArtifactsHome`, `setProjectInk`, `setProjectRules`, `setProjectTracker`, `setRepository`
- **Tests**: 2 files, 1,978 lines, 95 cases

#### `features/quit` — Quit with work under way
<a id="features-quit"></a>

Mounted once around the whole window: main asks what quitting would stop; answers quit / keep working in background / cancel.

- **Files** (1 TS/TSX, 35 lines; 0 CSS, 0 lines): `features/quit/QuitDialog.tsx` 35
- **Kit** — **chrome** (1): QuitWork
- **Host** — `quit`
- **Tests**: 1 files, 80 lines, 6 cases

#### `features/report` — Report a problem
<a id="features-report"></a>

Dialog mounted around the whole window (works with no runtime): what the report is about, one box, screenshot and logs switches, See what's sent; main gathers, masks, sends or saves.

- **Files** (3 TS/TSX, 243 lines; 0 CSS, 0 lines): `features/report/ReportDialog.tsx` 46, `features/report/reportWords.ts` 90, `features/report/useReport.ts` 107
- **Kit** — **chrome** (3): ReportDraft, ReportItem, ReportProblem; **foundations** (2): keys, modKey
- **Host** — `report`
- **Tests**: 1 files, 337 lines, 15 cases

#### `features/repositories` — Project repositories
<a id="features-repositories"></a>

In project settings: map of repositories fanning into their hosts, a repository's own page (role, fork target, branch new tasks work toward), add a folder (picked or dropped), clone into the project, fork offer (push to upstream).

- **Files** (5 TS/TSX, 836 lines; 2 CSS, 35 lines): `features/repositories/CloneInto.tsx` 139, `features/repositories/ForkOffer.tsx` 66, `features/repositories/Repositories.module.css` 4, `features/repositories/Repositories.tsx` 164, `features/repositories/RepositoryPage.module.css` 31, `features/repositories/RepositoryPage.tsx` 238, `features/repositories/useRepositories.ts` 229
- **Kit** — **foundations** (3): BrandMark, ChangeTarget, HostReach; **primitives** (7): BranchSelect, Button, HeadingLevel, Menu, MenuItem, Problem, Select; **screens** (1): ProjectRepositories; **setup** (8): HostedRepository, MapHost, MapRepository, RepositoryClone, SettingDrill, SettingList, SettingRow, UpstreamOffer
- **API reads** (1): `readFolder`
- **API commands** (6): `addParentRemote`, `addRepositories`, `cloneRepository`, `leaveOutRepository`, `prepareFolder`, `setRepository`
- **Host** — `grantDropped`, `pickFolder`
- **Tests**: 1 files, 568 lines, 31 cases

#### `features/rules` — Project rules (ADR-013/018)
<a id="features-rules"></a>

Rules as rows with Ask me / Go ahead / Never, in request order; commands with their own rule (`CommandComposer`); sandbox lists of commands and hosts grouped by program (`sandboxGroups.ts`); each change saved at once with an expected revision.

- **Files** (6 TS/TSX, 1,481 lines; 3 CSS, 467 lines): `features/rules/CommandComposer.module.css` 213, `features/rules/CommandComposer.tsx` 200, `features/rules/Rules.module.css` 36, `features/rules/RulesSection.tsx` 549, `features/rules/SandboxList.module.css` 218, `features/rules/SandboxList.tsx` 156, `features/rules/ruleLists.ts` 142, `features/rules/sandboxGroups.ts` 267, `features/rules/useRules.ts` 167
- **Kit** — **foundations** (9): CommandMatch, Icon, IconName, LimitPolicy, PermissionPolicy, RuleKind, RulePlace, TaskEnd, unreachable; **lib** (1): inOrder; **primitives** (8): Button, Field, IconButton, Kbd, Problem, Segmented, Select, SelectOption; **screens** (5): AskKind, AskPlace, CommandPlace, ProjectTaskRules, projectRulesText; **setup** (8): SettingDrill, SettingFigures, SettingGroup, SettingItem, SettingItems, SettingList, SettingRow, SettingSwitch
- **API commands** (1): `setProjectRules`
- **Tests**: 4 files, 1,108 lines, 52 cases

#### `features/runs` — Run button and runnables
<a id="features-runs"></a>

What a project runs (ADR-090): the Run button's list, each started and stopped there; where it runs (default branch, a task's worktree, a remote branch or PR fetched); add / edit / order runnables, repository scripts to pick from, ask the coordinator to work out what is worth running.

- **Files** (2 TS/TSX, 924 lines; 0 CSS, 0 lines): `features/runs/Runs.tsx` 783, `features/runs/useRuns.ts` 141
- **Kit** — **chrome** (10): AddWay, BranchChoice, RunButton, RunPlace, RunPlacePicker, RunRepository, RunTarget, RunTargetRun, choiceKey, runButtonText; **foundations** (1): Room; **setup** (4): AddRunnable, EditRunnable, ListedRunnable, Runnables
- **API reads** (2): `getRepositoryScripts`, `getRunnableRefs`
- **API commands** (3): `dropRunnable`, `keepRunnable`, `orderRunnables`
- **Tests**: 3 files, 941 lines, 35 cases

#### `features/settings` — Althar's settings (`/settings/$section`) and quick settings
<a id="features-settings"></a>

A tab of its own with a side nav (quick cards on top) and 14 sections: Your account (feature-flagged), Agents (accounts, models switches, agent catalog / install), MCP servers, Skills (store, GitHub install review, sync "same everywhere", from this computer), Instructions, Code hosts, Tasks (presets, plans & reviews, co-author, review seal, send mid-turn, ship route, new-project defaults, run outside), Pull requests, Computers (workspace load, workers, add a worker over SSH), This Mac/PC (keep awake, agents at once, dictation, task folders, storage, command line access), Notifications, Appearance (theme, accent, edge place with live pictures, app icon, language), Editor and browser, About (version, update, storage, usage data, crash reports). Quick settings popover from the bar's gear (⌘,). One hook per setting on `useSetting`.

- **Files** (54 TS/TSX, 7,238 lines; 6 CSS, 409 lines): `features/settings/QuickCards.tsx` 129, `features/settings/QuickSettings.tsx` 123, `features/settings/SettingsPage.tsx` 770, `features/settings/about/AboutSection.tsx` 95, `features/settings/account/AccountDeletionBanner.tsx` 54, `features/settings/account/AccountSection.module.css` 23, `features/settings/account/AccountSection.tsx` 226, `features/settings/account/YourAccountCard.tsx` 29, `features/settings/agents/AgentCatalogSection.tsx` 138, `features/settings/agents/AgentsSection.module.css` 46, `features/settings/agents/AgentsSection.tsx` 255, `features/settings/agents/AgentsToInstall.tsx` 125, `features/settings/agents/FromThisComputer.tsx` 238, `features/settings/agents/ModelsView.tsx` 27, `features/settings/agents/SameEverywhere.tsx` 217, `features/settings/agents/ToolItem.tsx` 152, `features/settings/agents/ToolSections.module.css` 145, `features/settings/agents/ToolSections.tsx` 566, `features/settings/agents/tools.ts` 124, `features/settings/agents/useAgentTools.ts` 158, `features/settings/agents/useSkills.ts` 196, `features/settings/appearance/AppearanceSection.module.css` 39, `features/settings/appearance/AppearanceSection.tsx` 189, `features/settings/appearance/EdgePicture.tsx` 93, `features/settings/appearance/useAppIcon.ts` 75, `features/settings/appearance/useEdgeGlance.ts` 29, `features/settings/appearance/useEdgePlace.ts` 86, `features/settings/computer/ComputersSection.tsx` 371, `features/settings/computer/WorkspaceSettings.tsx` 22, `features/settings/computer/useAddWorker.ts` 613, `features/settings/computer/useAgentsAtOnce.ts` 88, `features/settings/computer/useAwakeRefused.ts` 38, `features/settings/computer/useDictationSettings.ts` 132, `features/settings/computer/useStorage.ts` 147, `features/settings/computer/useTaskFolderPlace.ts` 111, `features/settings/computer/useTaskFolders.ts` 156, `features/settings/editor/BrowserSection.tsx` 41, `features/settings/editor/EditorSection.tsx` 48, `features/settings/notifications/useNotificationPermission.ts` 82, `features/settings/route.tsx` 86, `features/settings/setting/ChangedBy.module.css` 21, `features/settings/setting/ChangedBy.tsx` 72, `features/settings/setting/Settings.module.css` 135, `features/settings/setting/open.ts` 31, `features/settings/setting/sections.ts` 94, `features/settings/setting/text.ts` 42, `features/settings/setting/useSetting.ts` 52, `features/settings/setting/workspace.ts` 28, `features/settings/tasks/PresetsSection.tsx` 339, `features/settings/tasks/TasksSection.tsx` 97, `features/settings/tasks/useAutomationsPaused.ts` 37, `features/settings/tasks/useCoAuthor.ts` 36, `features/settings/tasks/useDifferingProjects.ts` 106, `features/settings/tasks/useNewProjectDefaults.ts` 40, `features/settings/tasks/usePlansAndReviews.ts` 41, `features/settings/tasks/usePostTeamReviews.ts` 39, `features/settings/tasks/useReviewSeal.ts` 47, `features/settings/tasks/useRunOutside.ts` 38, `features/settings/tasks/useSendMidTurn.ts` 33, `features/settings/tasks/useShipRoute.ts` 37
- **Kit** — **chrome** (2): UpdateReady, fewerOf; **foundations** (10): Brand, BrandMark, EdgeSpot, Icon, IconName, Logo, ProjectInk, chord, keys, modKey; **home** (5): EdgeSheet, EdgeWork, Island, NeedLine, ProjectRef; **primitives** (12): Button, Choices, Dialog, Field, FieldArea, FormRow, IconButton, LinkButton, Problem, Segmented, Switch, VisuallyHidden; **screens** (11): AccountCard, DeleteAccount, DeleteAccountDialog, DeletionBanner, ProfileHead, SignInCode, SignInHero, SignInWays, SignedInPlaces, accountDoorText, yourAccountText; **setup** (94): AboutHeader, AcpConnectionDraft, AddServerDialog, AddSkillDialog, AddWorkerByHandDialog, AddWorkerDialog, AgentCatalog, AgentInstall, AgentsAtOnce, AppVersion, BrowserPreferences, CoAuthor, CoAuthorCommit, CoAuthorFace, Computers, ControlCenter, ControlFoot, ControlFootStart, ControlGrid, ControlPlace, ControlSheet, ControlToggle, DictationPermission, DictationSettings, DictationSettingsText, DiffersLine, DockPreview, EdgeHere, EdgeMini, EdgePlaces, EdgeScene, FinishedFolder, HeldFolder, HelpImprove, KeepAwake, ModelSwitches, NewProjectDefaults, NewProjectDefaultsValue, NewServerView, NotificationPermission, NotificationPermissionText, NotificationSettings, NotificationSound, NotifyChoices, NotifyPermission, OpenFilesIn, OwnSetup, OwnSetupPartView, PairPhoneTile, PhoneList, PlansAndReviews, ReviewSeal, ReviewSealSample, SERVER_STARTERS, ServerSheet, ServerStarter, ServerTileModel, SettingDrill, SettingGroup, SettingInfo, SettingItem, SettingItems, SettingList, SettingNote, SettingRow, SettingSwitch, SettingsLayout, SettingsNav, SkillReviewModel, SkillSheet, SkillTileModel, Storage, StorageFigure, TOOL_ROLES, TaskFolderPlace, TaskFolders, ToolAgentView, ToolFileView, ToolHereState, ToolProjectView, ToolRoleId, ToolSyncChange, ToolSyncModel, WorkerCodeView, WorkerSetupView, newProjectDefaultsText, reachOf, serverSheetText, serverTilesText, serverWaits, skillSheetText, skillTilesText, taskFoldersText, toolWordsText
- **API reads** (8): `checkSkillUpdates`, `createWorkerCode`, `findSkills`, `getAgentCatalog`, `getLoad`, `getStorageSize`, `listPresets`, `stageSkill`
- **API commands** (38): `addServer`, `addWorker`, `approveSkill`, `cancelCloudDeletion`, `checkAcpConnection`, `checkServers`, `checkSetup`, `cleanUpFolders`, `editPreset`, `pickToolWay`, `removeAcpConnection`, `removePreset`, `removeServer`, `removeTaskFolder`, `resetPreset`, `rollBackSkill`, `saveAcpConnection`, `setAgentsAtOnce`, `setAutomationsPaused`, `setCoAuthor`, `setFolderWait`, `setNewProjectDefaults`, `setPlansAndReviews`, `setPostTeamReviews`, `setProjectRules`, `setReviewSeal`, `setReviewSealStyle`, `setRunOutside`, `setSendMidTurn`, `setShipRoute`, `setToolInProject`, `setToolKeptOut`, `setToolRoles`, `setToolSync`, `signInToolServer`, `tunePreset`, `undoToolSync`, `uninstallSkill`
- **Client, not an RPC by name** (written methods or fields): `connection`
- **Host** — `appIcon`, `awake`, `dictation`, `doNotTrack`, `edge`, `languages`, `notifications`, `pages`, `reportProblem`, `setAppIcon`, `setEdge`, `storage`, `taskFolders`, `workers`, `workspaces`
- **Tests**: 22 files, 6,962 lines, 273 cases

#### `features/start` — Start / welcome (`/`)
<a id="features-start"></a>

Before any project: the welcome (tour once: projects, coordinator, makers, review; then agents with accounts and install, the first project from found/added/dropped repositories, bring-in, code host, tracker; crash-reports line), the cloud-account door (feature-flagged), a remote workspace's own welcome; and once there are projects, the home (`/` renders `HomeScreen`). ⌘N chooses a folder, ⌘↵ makes the project.

- **Files** (6 TS/TSX, 1,442 lines; 1 CSS, 43 lines): `features/start/Start.module.css` 43, `features/start/StartView.tsx` 591, `features/start/route.tsx` 96, `features/start/useFirstProject.ts` 238, `features/start/useStart.ts` 237, `features/start/useWorkspaceWelcome.ts` 203, `features/start/welcome.ts` 77
- **Kit** — **foundations** (6): BrandMark, Icon, RuntimeState, keys, modKey, primaryDown; **primitives** (5): Button, Dialog, Menu, MenuItem, Problem; **screens** (8): AccountDoor, Welcome, WelcomeNeed, WelcomeStep, WorkspaceDoor, WorkspaceWelcome, WorkspaceWelcomeProps, welcomeText; **setup** (4): CrashReportsLine, OtherTools, RepositoryPick, RuntimeEntry
- **API reads** (1): `readFolder`
- **API commands** (7): `installAgent`, `openProject`, `orderAccounts`, `prepareFolder`, `removeAccount`, `renameAccount`, `signOutAccount`
- **Client, not an RPC by name** (written methods or fields): `connection`
- **Host** — `doNotTrack`, `grantDropped`, `grantFound`, `pickFolder`, `welcomeUsage`, `workspaces`
- **Tests**: 5 files, 1,710 lines, 68 cases

#### `features/tabs` — Window tabs and bar
<a id="features-tabs"></a>

The window's strip: Home tab, Settings tab, Althar tab, project tabs (reorderable, with a count of what waits), page tabs, + new project; then the workspace chip, Updates, load meter (CPU/MEM with peek, polled every 3 s while visible), plan gauge, offline mark, sign-in-ending, signed-out line, quick-settings gear, and the window's own buttons off a Mac. Global keys (⌘1–9, Ctrl+Tab, ⌘N, ⌘K, ⌘U, ⌘,). Kept screens (React `Activity`: home 1, projects 4, threads 3), tabs kept in localStorage `althar.tabs`, warm reads, presence (`SayPresence`), althar://new draft links.

- **Files** (11 TS/TSX, 1,625 lines; 1 CSS, 10 lines): `features/tabs/KeptScreens.tsx` 51, `features/tabs/LinkDrafts.tsx` 18, `features/tabs/Tabs.module.css` 10, `features/tabs/TabsFrame.tsx` 374, `features/tabs/kept.ts` 146, `features/tabs/presence.ts` 54, `features/tabs/store.ts` 160, `features/tabs/tabs.ts` 143, `features/tabs/useLinkDrafts.ts` 135, `features/tabs/useLoad.ts` 189, `features/tabs/useTabs.ts` 267, `features/tabs/warm.ts` 88
- **Kit** — **chrome** (13): LinkProject, LinkRefusal, LinkRefused, LoadAgents, LoadGlance, LoadMeter, LoadMeterText, LoadRow, LoadWorker, Offline, ProjectTab, ProjectTabs, TitleBar; **foundations** (5): MemoryPressure, Room, commandDown, modKey, primaryDown
- **API reads** (3): `findProjects`, `getLoad`, `sayPresence`
- **Client, not an RPC by name** (written methods or fields): `connection`
- **Host** — `onDraftLink`, `pages`, `window`
- **Tests**: 5 files, 1,323 lines, 57 cases

#### `features/task` — Task screen (`/threads/$threadId`)
<a id="features-task"></a>

A task's header (title, standing, faces switch, back crumb, ⋯ menu: start plan now, mark drafts ready, stop, resume, abandon, reopen) and three faces: Talk (the thread via shared/thread, calls at the end — permissions stack with Allow all, stuck step, usage limit, questions —, the composer with floating Behind/Running/Merging pills, computer-use panel), Outputs (what it made / what it changed, pull requests, checks, Ship with route, screenshots on the PR, no-outputs state), Graph (rounds/steps lanes, ADR-054). Changes open over the whole window file by file (⌘D) with line comments. Parts bar (worktree, PRs, review draft, issue, runs, made). `useTask` (1,178) and `TaskView` (2,522) are the two largest files. Also rendered embedded as an aside / artifact chat / home chat (`TaskAside`).

- **Files** (36 TS/TSX, 9,752 lines; 6 CSS, 285 lines): `features/task/Failure.tsx` 56, `features/task/Outputs.tsx` 985, `features/task/Task.module.css` 190, `features/task/TaskAside.tsx` 52, `features/task/TaskScreen.tsx` 77, `features/task/TaskView.tsx` 2522, `features/task/calls/LimitCall.tsx` 207, `features/task/calls/MovePick.tsx` 53, `features/task/calls/PermissionCall.tsx` 141, `features/task/calls/StuckCall.tsx` 384, `features/task/chosenFaces.ts` 18, `features/task/graph/GraphFace.module.css` 44, `features/task/graph/GraphFace.tsx` 165, `features/task/graph/graph.ts` 330, `features/task/origin.ts` 117, `features/task/outputs/NoOutputsView.tsx` 148, `features/task/outputs/ScreenshotsOnPullRequest.tsx` 72, `features/task/outputs/ShipControl.tsx` 101, `features/task/outputs/actions.ts` 26, `features/task/outputs/mergeWait.ts` 79, `features/task/outputs/useChanges.ts` 182, `features/task/outputs/useLineComments.ts` 130, `features/task/parts.module.css` 11, `features/task/parts.tsx` 612, `features/task/route.tsx` 94, `features/task/thread/BackgroundOutput.tsx` 51, `features/task/thread/ComputerUse.tsx` 147, `features/task/thread/FastLaneOf.module.css` 3, `features/task/thread/HelperWork.module.css` 30, `features/task/thread/HelperWork.tsx` 60, `features/task/thread/ModelMoveOf.tsx` 56, `features/task/thread/Reports.tsx` 106, `features/task/thread/ReviewCard.tsx` 156, `features/task/thread/SmallChangeOf.tsx` 316, `features/task/thread/Started.tsx` 143, `features/task/thread/TaskThread.module.css` 7, `features/task/thread/TaskThread.tsx` 661, `features/task/thread/behind.ts` 88, `features/task/thread/reveal.ts` 55, `features/task/thread/reviewOutcomes.ts` 64, `features/task/thread/useTurnUndo.tsx` 120, `features/task/useTask.ts` 1178
- **Kit** — **board** (1): SettleWays; **chrome** (19): AbandonTask, AttachPullRequest, BackCrumb, MoveTaskDialog, PartKind, PartLines, PartShots, ReachLine, ReachPhrase, TaskConflicts, TaskHeader, TaskHeaderStep, TaskMenu, TaskPartModel, TaskParts, TaskWaitedBy, TitleBar, WorktreeBody, freesUpWords; **composer** (7): Behind, BehindText, BehindWait, DictationTray, Goal, Heard, ListenSource; **coordinator** (2): Issue, IssuePart; **device** (1): device; **files** (1): FileViewer; **foundations** (20): Brand, BrandMark, ChangeState, CheckState, ComputerPhase, Delivery, DiffLineKind, GraphNodeState, Outside, ReviewDraftState, ReviewVerdict, Room, TaskStatus, Verdict, chord, commandDown, keys, modKey, taskStatusText, unreachable; **lib** (2): bringItemIntoView, inOrder; **outputs** (19): ChangeReview, ChangeSet, ChangeTrack, ChangeView, ChecksWait, ChecksWaitCheck, FileView, NewComment, NoOutputs, PostScreenshots, PullRequest, ShipButton, TrackStanding, TrackStop, UsageCard, ViewedComment, ViewedFinding, WhatItMade, worstFirst; **primitives** (15): ActionButton, Button, Code, Dialog, Field, LinkButton, Menu, MenuItem, MergeButton, Model, ModelInfo, Problem, Segmented, SplitButton, mergeButtonText; **thread** (53): AltharLine, Checked, CheckoutAsk, ComputerAnswer, ComputerAsk, ComputerLatest, ComputerUse, DiffLine, Gallery, GalleryShot, Markdown, ModelMove, Permission, PermissionFocus, Permissions, RateLimit, RateLimitOption, Relayed, ReviewDraft, ReviewLine, Reviewer, Round, SmallChange, SmallChangeChecks, SmallChangeReview, SmallChangeReviewWhen, StartedTask, StepGraph, StepGraphLane, StepGraphRound, StepGraphStep, Stuck, StuckAttempt, StuckWay, Terminal, Thinking, Thread, ThreadDivider, ThreadMeasure, ThreadShellProvider, ThreadSkeleton, UndoTurnDialog, VirtualBlocks, WorkLine, WorkNote, WorkNow, WorkSaid, WorkShots, WorkStep, WorkedFor, computerUseText, glyphOf, shotName
- **API reads** (5): `getFileDiff`, `getLineComments`, `getTaskFindings`, `getThread`, `readBackgroundOutput`
- **API commands** (72): `abandonTask`, `answer`, `answerCheckout`, `answerStuck`, `attachPullRequest`, `changeReviewDraft`, `clearBackground`, `closePullRequest`, `discardReviewDraft`, `dropChange`, `dropMove`, `fileIssueDraft`, `fixAfterMerge`, `fixWithCoordinator`, `handOverHeld`, `holdPlan`, `interrupt`, `joinChanges`, `keepTaskForLater`, `keepTheModel`, `leaveAfterMerge`, `leaveOutCommits`, `makeItAFullTask`, `markReady`, `markTaskDone`, `mergeHere`, `mergeNote`, `moveInLine`, `moveTask`, `moveTaskTo`, `openChange`, `postReviewDraft`, `postScreenshots`, `push`, `pushBranch`, `pushFromWorker`, `pushHere`, `refreshTask`, `removeTaskFolder`, `renameTask`, `reopenTask`, `resolveConflictsNow`, `resumeTask`, `routeShip`, `runIt`, `runProject`, `savePreset`, `seeTask`, `send`, `setAutomationPostsReviews`, `setReviewAfterMerge`, `setTaskAllowEverything`, `setTaskIssuePart`, `setTaskResolveConflicts`, `setThreadGoal`, `shapeTask`, `shelveTask`, `ship`, `skipReview`, `startAnyway`, `startPlan`, `startSession`, `stopBackground`, `stopHelper`, `stopListening`, `stopRunning`, `stopTask`, `stopWaiting`, `trustBot`, `undoTheModelMove`, `undoTurn`, `workToward`
- **Client, not an RPC by name** (written methods or fields): `behind`
- **Host** — `computer`, `platform`, `reportProblem`, `saveWorkerSnapshot`, `workspaces`
- **Tests**: 29 files, 12,014 lines, 500 cases

#### `features/team` — Team (who does a plan)
<a id="features-team"></a>

Changing who leads / reviews a task whose plan hasn't begun, from its row, its ⋯ or its composer's picker (kit `TeamDialog`), and a review offered in the thread (`ReviewOfferOf`).

- **Files** (2 TS/TSX, 414 lines; 0 CSS, 0 lines): `features/team/ReviewOfferOf.tsx` 62, `features/team/Team.tsx` 352
- **Kit** — **coordinator** (1): TeamDialog; **primitives** (4): IconButton, Menu, MenuItem, MenuSeparator; **thread** (1): ReviewOffer
- **API commands** (5): `changePlan`, `changeTeam`, `declineReview`, `holdPlan`, `startPlan`
- **Tests**: 2 files, 957 lines, 53 cases

#### `features/update` — Store / version failure pages
<a id="features-update"></a>

Shown instead of the app: an update couldn't move the store (`DataNotMoved`, show backup, Report this), another Althar holds the profile (`ProfileInUse`, Try again), runtime API version mismatch (`ApiVersionMismatch`).

- **Files** (3 TS/TSX, 77 lines; 0 CSS, 0 lines): `features/update/ApiVersionMismatchView.tsx` 29, `features/update/ProfileInUseView.tsx` 14, `features/update/UpdateStoppedView.tsx` 34
- **Kit** — **screens** (3): ApiVersionMismatch, DataNotMoved, ProfileInUse
- **Host** — `platform`, `reportProblem`, `showBackup`, `tryAgain`
- **Tests**: 1 files, 96 lines, 5 cases

#### `features/updates` — Updates in the bar
<a id="features-updates"></a>

Every update under one glyph in the bar (Althar's own, the window's workspace's, its workers'), each can be put aside until its next release (localStorage `althar.updates.hidden`).

- **Files** (3 TS/TSX, 371 lines; 0 CSS, 0 lines): `features/updates/BarUpdates.tsx` 116, `features/updates/hidden.ts` 63, `features/updates/rows.ts` 192
- **Kit** — **chrome** (4): UpdateKind, UpdateRow, Updates, updateReadyText; **screens** (2): WorkspaceUpdateOffer, workspaceWelcomeText; **setup** (4): FleetUpdate, WORKER_UPDATE_COMMAND, fleetUpdate, workerUpdateText
- **API reads** (1): `getWorkers`
- **Host** — `workspaces`
- **Tests**: 1 files, 255 lines, 10 cases

#### `features/usage` — Plan usage
<a id="features-usage"></a>

The plan gauge in the bar and its peek (⌘U), one row per agent (tightest window of the account with most room); a sign-in that is ending (`SignInEnding`). Plan usage arrives whole on the live lane and is put in the cache.

- **Files** (4 TS/TSX, 448 lines; 0 CSS, 0 lines): `features/usage/PlanBar.tsx` 49, `features/usage/SignInEnding.tsx` 57, `features/usage/plan.ts` 309, `features/usage/usePlan.ts` 33
- **Kit** — **chrome** (5): PlanAccount, PlanAgent, PlanGauge, PlanWindow, SignInEnds; **composer** (1): ModelRoom; **primitives** (1): ModelInfo
- **API reads** (1): `getPlanUsage`
- **API commands** (1): `dismissSignInEnding`
- **Tests**: 2 files, 984 lines, 38 cases

#### `features/workspaces` — Workspaces on other computers
<a id="features-workspaces"></a>

The workspace chip leading the bar (⌘⇧H menu: Connect a workspace…, Manage workspaces…, Add a worker, Pair a phone…), Connect a workspace (SSH form checked first, pairing code, WSL distro; drawn as two machines joined by a line), Set up (steps run over SSH / in WSL, continues with the dialog closed), Manage workspaces (by their projects' marks, rename, change, forget/restore), a workspace window's opening page, what a workspace won't let this window have (`WorkspaceHolds`, `WorkspaceBehind`). Heaviest CSS of the renderer (1,234 lines).

- **Files** (17 TS/TSX, 4,087 lines; 5 CSS, 1,234 lines): `features/workspaces/Connect.module.css` 389, `features/workspaces/ConnectWorkspace.tsx` 517, `features/workspaces/Distros.tsx` 121, `features/workspaces/Drawing.tsx` 399, `features/workspaces/EditConnection.tsx` 187, `features/workspaces/ManageWorkspaces.module.css` 303, `features/workspaces/ManageWorkspaces.tsx` 593, `features/workspaces/SetUp.module.css` 101, `features/workspaces/SetUp.tsx` 651, `features/workspaces/WorkspaceBehind.tsx` 56, `features/workspaces/WorkspaceConnections.tsx` 414, `features/workspaces/WorkspaceHolds.tsx` 118, `features/workspaces/WorkspaceOpening.tsx` 69, `features/workspaces/WorkspaceReport.tsx` 58, `features/workspaces/Workspaces.module.css` 404, `features/workspaces/WslFolderOffer.module.css` 37, `features/workspaces/WslFolderOffer.tsx` 182, `features/workspaces/experimental.tsx` 40, `features/workspaces/useFlow.tsx` 215, `features/workspaces/useWorkspaces.ts` 252, `features/workspaces/useWsl.ts` 166, `features/workspaces/windowWorkspace.ts` 49
- **Kit** — **chrome** (2): ChromeButton, TitleBar; **foundations** (6): Icon, IconName, ProjectInk, ProjectMark, chord, keys; **lib** (2): ListMotion, inOrder; **primitives** (21): AskCard, Button, Caret, Code, CopyButton, Dialog, Disclosure, DisclosureTrigger, Field, Fold, IconButton, LinkButton, LiveDot, Menu, MenuGroup, MenuItem, MenuSeparator, Notice, Problem, Spinner, VisuallyHidden; **screens** (4): UpdateWorkspace, WorkspaceUpdateOffer, WorkspaceUpdateRun, workspaceWelcomeText; **setup** (11): EmptyState, SetupBoard, SetupFailed, SetupField, SetupHostKey, SetupMethod, SetupSource, SetupStage, SetupStepState, SetupSteps, SetupZone; **thread** (1): Snippet
- **Client, not an RPC by name** (written methods or fields): `connection`
- **Host** — `claimHomesExperimental`, `window`, `workspaces`
- **Tests**: 6 files, 1,922 lines, 53 cases

#### `shared/account` — Althar cloud account
<a id="shared-account"></a>

Settings › Your account signed in (profile, picture, passkeys, linked providers, signed-in places, deletion) and the sign-in by a browser-confirmed code; the bar's signed-out line. Behind the `accounts` feature flag.

- **Files** (3 TS/TSX, 683 lines; 0 CSS, 0 lines): `shared/account/SignedOutLine.tsx` 44, `shared/account/useCloudAccount.ts` 460, `shared/account/useCloudSignIn.ts` 179
- **Kit** — **chrome** (1): SignInEnds; **screens** (7): AccountDoorStep, DeletingStage, PICTURE_TYPES, ProfileProblems, SignInWay, SignedInPlace, yourAccountText
- **API reads** (1): `getCloudSignIn`
- **API commands** (12): `cancelCloudSignIn`, `changeCloudProfile`, `confirmCloudIdentity`, `endCloudPlace`, `putCloudEndingAside`, `removeCloudPasskey`, `removeCloudPicture`, `scheduleCloudDeletion`, `setCloudPicture`, `signOutOfCloud`, `startCloudSignIn`, `unlinkCloudProvider`
- **Tests**: 1 files, 348 lines, 19 cases

#### `shared/calls` — Calls on the person
<a id="shared-calls"></a>

Words and shapes for what waits on the person: permission calls and their "always" scopes, questions (fields ↔ answers), MCP server marks, a permission's command in one line.

- **Files** (5 TS/TSX, 367 lines; 0 CSS, 0 lines): `shared/calls/callCommand.ts` 36, `shared/calls/calls.ts` 110, `shared/calls/mcpServers.ts` 20, `shared/calls/permissions.ts` 133, `shared/calls/questions.ts` 68
- **Kit** — **foundations** (3): Brand, Decision, PermissionScope; **lib** (1): commandGlance; **thread** (4): PermissionAnswer, PermissionRequest, QuestionAnswer, QuestionPart
- **Tests**: 5 files, 453 lines, 26 cases

#### `shared/cards` — Thread cards
<a id="shared-cards"></a>

Cards a thread shows: issue drafts and issue changes, a push request, a run of the project (`RunOf`: open beside, stop, run again, console polled while open), places held by servers left running, putting a local repository on a host.

- **Files** (6 TS/TSX, 529 lines; 2 CSS, 30 lines): `shared/cards/ChangesCard.tsx` 69, `shared/cards/DraftCard.tsx` 94, `shared/cards/Holders.module.css` 13, `shared/cards/Holders.tsx` 64, `shared/cards/PushRequestOf.tsx` 57, `shared/cards/PutOnHost.module.css` 17, `shared/cards/PutOnHost.tsx` 153, `shared/cards/RunOf.tsx` 92
- **Kit** — **composer** (1): Running; **coordinator** (2): IssueChanges, IssueDraft; **foundations** (5): BrandMark, IssueChangesState, IssueDraftState, PushBlocked, PushState; **primitives** (3): Button, LinkButton, Problem; **setup** (3): ConnectActions, ConnectCard, NewRepositoryFields; **thread** (4): Markdown, PushRequest, RunCard, RunOutput
- **API reads** (1): `readLaunchOutput`
- **API commands** (1): `publishRepository`
- **Tests**: 4 files, 416 lines, 15 cases

#### `shared/code` — Code in a thread
<a id="shared-code"></a>

What a thread's agent names, offered to the kit's code shell: find the names (`FindCode`), peek on hover, open beside the thread in the code panel (`m` cycles markdown/source modes, ⌘↵ opens in editor, Alt+↑/↓ steps through names), open in an editor at file:line (`OpenIn`), workbench width (`bench.ts`), pictures named by markdown files.

- **Files** (5 TS/TSX, 893 lines; 0 CSS, 0 lines): `shared/code/FilePicture.tsx` 64, `shared/code/OpenIn.tsx` 157, `shared/code/bench.ts` 67, `shared/code/codeHost.tsx` 488, `shared/code/finds.ts` 117
- **Kit** — **files** (3): FileViewer, filePanelText, isShownFormat; **foundations** (1): DiffLineKind; **primitives** (4): Button, Menu, MenuItem, SplitButton; **thread** (16): CodeMode, CodePanel, CodePeek, CodeShell, CodeWhere, DiffLine, FoundCode, codeKey, firstMode, isMarkdown, isWritten, lineToOpen, markOf, modesOf, nextWay, panelMode
- **API reads** (6): `findCode`, `getFileDiff`, `listEditors`, `placeInTask`, `placeOfCode`, `readCode`
- **API commands** (2): `openCode`, `openInEditor`
- **Client, not an RPC by name** (written methods or fields): `connection`
- **Host** — `editorPicture`, `workspaces`
- **Tests**: 4 files, 642 lines, 21 cases

#### `shared/composer` — Composer support
<a id="shared-composer"></a>

Drafts kept per thread across screens and restarts (`drafts.ts`, localStorage `althar.drafts`), comments waiting in a composer (diff lines, page/canvas comments; crops in IndexedDB `althar.draft-crops`), attachments (images and files, `useAttachments`), slash commands by screen (`/goal`, `/compact`, `/interrupt`, `/rename`, `/run`, `/aside`, `/model`, `/clear`), "Help me fix it", plan-it, opening the coordinator with words.

- **Files** (10 TS/TSX, 1,976 lines; 0 CSS, 0 lines): `shared/composer/DraftComposer.tsx` 41, `shared/composer/comments.ts` 621, `shared/composer/composerCommands.ts` 214, `shared/composer/draftCrops.ts` 39, `shared/composer/drafts.ts` 310, `shared/composer/helpMeFix.ts` 70, `shared/composer/openCoordinator.ts` 119, `shared/composer/planIt.ts` 111, `shared/composer/useAttachments.ts` 424, `shared/composer/useUnstartedSend.ts` 27
- **Kit** — **composer** (12): AddedBy, CommandOption, CommentFact, Composer, ComposerCommand, ComposerComment, ComposerFile, ComposerHistory, ComposerImage, ComposerProps, createComposerHistory, putBack; **outputs** (1): lineCommentsText
- **Host** — `attach`, `attachPasted`
- **Tests**: 8 files, 2,258 lines, 102 cases

#### `shared/computers` — Computers and workers
<a id="shared-computers"></a>

This computer's agents at once (`GetPlaces`, polled), the workspace's workers (`GetWorkers`, 794-line hook), a worker's reach in words, worker updates, the window's other workspaces, where chats with no project go.

- **Files** (7 TS/TSX, 1,741 lines; 0 CSS, 0 lines): `shared/computers/chatPlace.ts` 51, `shared/computers/otherWorkspaces.ts` 102, `shared/computers/usePlaces.ts` 45, `shared/computers/useProjectWorkers.ts` 71, `shared/computers/useWorkers.ts` 794, `shared/computers/workerReach.ts` 388, `shared/computers/workerUpdates.ts` 290
- **Kit** — **board** (1): BoardRunsOn; **chrome** (2): LoadWorker, WorkerState; **foundations** (1): ProjectInk; **home** (1): ProjectRef; **setup** (7): ComputerWorker, UpdatingWorker, WorkerReachTried, WorkerReachView, WorkerReachWay, WorkerSignInView, WorkerUpdateView
- **API reads** (3): `getPlaces`, `getWorkers`, `listProjectWorkers`
- **API commands** (5): `cancelWorkerUpdate`, `removeWorker`, `setWorkerAgentsAtOnce`, `setWorkerProjects`, `updateWorker`
- **Host** — `workers`
- **Tests**: 4 files, 956 lines, 41 cases

#### `shared/conversation` — The conversation view model
<a id="shared-conversation"></a>

`useConversation` (826), `useLead` (145), `useComposer` (225), `usePicks` (agent `/` skills and commands), `QuoteSelected` (Q quotes selected agent words into the composer). Every thread with a composer stands on it. See 3.6.

- **Files** (5 TS/TSX, 1,300 lines; 0 CSS, 0 lines): `shared/conversation/QuoteSelected.tsx` 30, `shared/conversation/useComposer.ts` 225, `shared/conversation/useConversation.ts` 826, `shared/conversation/useLead.ts` 145, `shared/conversation/usePicks.ts` 74
- **Kit** — **composer** (4): ComposerPick, Dictation, PickSource, quoteInto; **thread** (1): SelectedWords
- **API commands** (15): `answerQuestion`, `applyIssueChanges`, `changeIssueDraft`, `clearLaunch`, `compactContext`, `discardIssueChanges`, `discardIssueDraft`, `fileIssueDraft`, `preferIssueCards`, `send`, `startSession`, `stopLaunch`, `switchAgent`, `takeBack`, `tryAgain`
- **Tests**: 2 files, 825 lines, 28 cases

#### `shared/dictation` — Dictation (ADR-017)
<a id="shared-dictation"></a>

In-composer dictation (`useDictation`, 701), microphone recorder (getUserMedia + `ScriptProcessor`, 16 kHz mono), live re-transcription about once a second until a pause (`live.ts`), the project's vocabulary respelling, per-thread sessions carried when the person leaves (`Carried.tsx` pill), dictation from anywhere (`Loose.tsx`, "Place it in…"), ⌘⇧D, Escape discards, microphone choice kept.

- **Files** (9 TS/TSX, 1,826 lines; 1 CSS, 28 lines): `shared/dictation/Carried.module.css` 28, `shared/dictation/Carried.tsx` 173, `shared/dictation/Loose.tsx` 66, `shared/dictation/live.ts` 197, `shared/dictation/microphones.ts` 115, `shared/dictation/recorder.ts` 169, `shared/dictation/sessions.ts` 237, `shared/dictation/text.ts` 59, `shared/dictation/useDictation.ts` 701, `shared/dictation/vocabulary.ts` 109
- **Kit** — **composer** (7): Dictation, DictationPill, DictationPillPhase, DictationState, DictationTray, DictationTrayProps, DictationTrayText; **foundations** (4): DictationSetup, chord, commandDown, keys; **setup** (1): DictationSettingsText
- **API commands** (1): `send`
- **Host** — `dictation`
- **Tests**: 5 files, 987 lines, 50 cases

#### `shared/files` — File viewer wiring
<a id="shared-files"></a>

Which files show as what they are and their `althar-file://` addresses for the kit's viewer; a file beside a thread; asking the runtime for the app a file kind opens in.

- **Files** (3 TS/TSX, 132 lines; 0 CSS, 0 lines): `shared/files/FileBeside.tsx` 40, `shared/files/ownApp.ts` 42, `shared/files/shown.ts` 50
- **Kit** — **files** (5): FileFormat, FilePanel, ViewedFile, formatOf, nameOf; **thread** (2): CanvasKind, ShownFile
- **API commands** (1): `openCode`
- **Client, not an RPC by name** (written methods or fields): `connection`
- **Tests**: 1 files, 289 lines, 15 cases

#### `shared/instructions` — Person's instructions
<a id="shared-instructions"></a>

The person's instructions for every project (Settings) or one project (its settings).

- **Files** (2 TS/TSX, 154 lines; 0 CSS, 0 lines): `shared/instructions/InstructionsSection.tsx` 63, `shared/instructions/useInstructions.ts` 91
- **Kit** — **primitives** (2): HeadingLevel, LinkButton; **setup** (3): Instructions, InstructionsShown, SettingGroup
- **API commands** (1): `setInstructions`

#### `shared/items` — Thread items
<a id="shared-items"></a>

Items as the window holds them (paged, merged with optimistic sends, queue), what streams (`useStreamed`: Streaming events) and command output so far (`useOutputs`: Output events + `ReadOutput`), what a turn hands back (pictures, documents, tables), images read from drops/pastes, files sent with a message.

- **Files** (7 TS/TSX, 1,075 lines; 0 CSS, 0 lines): `shared/items/files.ts` 71, `shared/items/handed.ts` 249, `shared/items/heard.ts` 49, `shared/items/images.ts` 193, `shared/items/items.ts` 351, `shared/items/useOutputs.ts` 85, `shared/items/useStreamed.ts` 77
- **Kit** — **foundations** (3): AttachmentKind, ToolKind, ToolState; **thread** (3): ImageRef, MessageAttachment, ShownFile
- **API reads** (1): `readOutput`
- **Tests**: 5 files, 1,554 lines, 62 cases

#### `shared/merges` — Merging pills
<a id="shared-merges"></a>

What is on its way into a branch, pinned on the composer's edge as a pill per branch; merge here without a PR.

- **Files** (3 TS/TSX, 216 lines; 0 CSS, 0 lines): `shared/merges/mergeHere.ts` 22, `shared/merges/merging.ts` 108, `shared/merges/pinnedMerges.tsx` 86
- **Kit** — **composer** (3): MergingBack, MergingPill, MergingRow; **lib** (1): MOTION
- **Tests**: 1 files, 166 lines, 7 cases

#### `shared/models` — Models and picker
<a id="shared-models"></a>

All agents' models as one list (`models.ts`, 604), the picker (`ModelChoice`: pinned models, every model a step away, effort; another agent's model = hand over), context ring (`contextMeter`), how models/agents are named, per-account usage lines.

- **Files** (6 TS/TSX, 1,369 lines; 0 CSS, 0 lines): `shared/models/ModelChoice.tsx` 252, `shared/models/agents.ts` 199, `shared/models/contextMeter.tsx` 97, `shared/models/modelNames.ts` 99, `shared/models/models.ts` 604, `shared/models/usage.ts` 118
- **Kit** — **chrome** (2): freesUpWords, heldBackWords; **composer** (6): ContextRing, ModelBrowser, ModelPick, ModelPickText, RuntimeInfo, modelBrowserText; **coordinator** (1): LaunchStep; **foundations** (4): Brand, Lab, labBrand, modKey; **outputs** (1): UsageLine; **primitives** (1): ModelInfo; **setup** (1): PinnedDownload
- **API commands** (4): `setAgent`, `setEffort`, `setModel`, `switchAgent`
- **Tests**: 3 files, 1,011 lines, 37 cases

#### `shared/relay` — Reach from anywhere (relay)
<a id="shared-relay"></a>

The relay's setting and state (Settings › Your account, head of Computers, Pair a phone), polled while shown.

- **Files** (2 TS/TSX, 250 lines; 0 CSS, 0 lines): `shared/relay/RelayPlaces.tsx` 133, `shared/relay/useRelay.ts` 117
- **Kit** — **device** (1): device; **primitives** (1): Problem; **screens** (1): SignInCode; **setup** (5): RelayBand, RelayCard, RelayMissedView, RelayOffer, RelayStage
- **API reads** (1): `getRelayReach`
- **API commands** (2): `newRelayKey`, `setRelayReach`
- **Tests**: 2 files, 236 lines, 14 cases

#### `shared/repositories` — Repositories helpers
<a id="shared-repositories"></a>

Repositories found by main, host repositories to clone (all connected hosts + pasted URL), remotes parsed without asking, this computer's projects on hosts (for a remote workspace), the branch new tasks work toward.

- **Files** (5 TS/TSX, 602 lines; 0 CSS, 0 lines): `shared/repositories/found.ts` 23, `shared/repositories/hostRepositories.ts` 309, `shared/repositories/projectsHere.ts` 113, `shared/repositories/remotes.ts` 98, `shared/repositories/useWorkToward.ts` 59
- **Kit** — **setup** (3): HostedRepository, SetupHost, SetupLimited
- **API reads** (1): `readFolder`
- **API commands** (2): `createBranch`, `setRepository`
- **Client, not an RPC by name** (written methods or fields): `connection`
- **Host** — `findRepositories`, `grantFound`, `workspaces`

#### `shared/tasks` — Task words and rules
<a id="shared-tasks"></a>

How a task stands everywhere (`taskStatus`, `standing`, `steps`, `outcome`, `blockers`, `checks`, `generated`, ship route, running behind), and two tiny composer-side labels (Local, stand-in lead).

- **Files** (16 TS/TSX, 863 lines; 2 CSS, 47 lines): `shared/tasks/LocalPlace.module.css` 11, `shared/tasks/LocalPlace.tsx` 22, `shared/tasks/StandInPlace.module.css` 36, `shared/tasks/StandInPlace.tsx` 33, `shared/tasks/asideTitle.ts` 13, `shared/tasks/blockers.ts` 54, `shared/tasks/checks.ts` 23, `shared/tasks/generated.ts` 26, `shared/tasks/local.ts` 8, `shared/tasks/outcome.ts` 124, `shared/tasks/running.ts` 98, `shared/tasks/shipRoute.ts` 46, `shared/tasks/shipping.ts` 8, `shared/tasks/standing.ts` 211, `shared/tasks/steps.ts` 89, `shared/tasks/taskStatus.ts` 66, `shared/tasks/taskTitle.ts` 6, `shared/tasks/useDrafts.ts` 36
- **Kit** — **composer** (1): RunningProcess; **foundations** (8): BlockerStands, CheckState, Icon, IconName, ShipFar, ShipStop, TaskStatus, taskStatusText; **lib** (1): useTypedTitle; **outputs** (1): ShipRoute; **primitives** (4): ChangeCheck, Tooltip, TrackItem, trackOf; **thread** (3): EvidencePiece, GalleryShot, RunCardProps
- **Tests**: 5 files, 691 lines, 46 cases

#### `shared/thread` — Thread rendering
<a id="shared-thread"></a>

Items → the kit's blocks (`thread.ts`, 1,258; `rounds.ts`, 631: rounds of ask/answer; `lines/foldLines.ts`: quiet lines), `ThreadBlocks` (957) drawing turns, tools, plans, cards, step results; `ThreadHost` (lightbox, workbench with document/file/code beside, picture saving), earlier turns paging, command output terminal, a failed turn's way out, table documents (CSV/TSV paged), turn time, evidence, rule receipts, setting-change lines.

- **Files** (21 TS/TSX, 4,791 lines; 3 CSS, 89 lines): `shared/thread/CommandOutput.tsx` 81, `shared/thread/EarlierTurns.module.css` 7, `shared/thread/EarlierTurns.tsx` 120, `shared/thread/HandedBack.tsx` 166, `shared/thread/LiveBlocks.tsx` 42, `shared/thread/MessageMotion.tsx` 26, `shared/thread/RuleReceipt.tsx` 24, `shared/thread/SettingChangeOf.tsx` 53, `shared/thread/TableDocument.tsx` 140, `shared/thread/ThreadBlocks.module.css` 62, `shared/thread/ThreadBlocks.tsx` 957, `shared/thread/ThreadHost.tsx` 429, `shared/thread/WayOut.tsx` 70, `shared/thread/evidence.ts` 88, `shared/thread/lines/Lines.module.css` 20, `shared/thread/lines/Lines.tsx` 82, `shared/thread/lines/foldLines.ts` 385, `shared/thread/noteLinks.tsx` 30, `shared/thread/pasted.ts` 33, `shared/thread/rounds.ts` 631, `shared/thread/signed.tsx` 8, `shared/thread/thread.ts` 1258, `shared/thread/turnTime.ts` 110, `shared/thread/virtual.ts` 58
- **Kit** — **coordinator** (3): Issue, IssueRef, SettingChange; **files** (2): filePanelText, isShownFormat; **foundations** (8): AllowedBy, Delivery, EvidenceKind, HalftoneMark, PlanState, ToolKind, ToolState, unreachable; **lib** (1): ListMotion; **outputs** (1): CommentExcerpt; **primitives** (2): LinkButton, Problem; **thread** (58): Allowed, AltharLine, Arrived, CanvasLine, CanvasRef, CodeBlock, DocPanel, DocRef, EvidencePiece, FailedLogs, FileArtifact, FoundCode, Gallery, GalleryShot, ImageRef, Interrupted, Lightbox, Markdown, McpAct, McpServer, MergeLine, NoteDetails, PictureSaved, Plan, Question, QuestionAnswer, Reasoning, Shots, ShownFile, SubAgents, SystemLine, SystemLineDetail, SystemLineRow, SystemLineRows, TablePanel, TableRef, TableWay, TaskFace, Terminal, Thinking, ThreadDivider, ThreadShell, ThreadShellProvider, Tool, Turn, VirtualBlocks, WebFetch, WebSearch, WorkNow, Workbench, WorkedFor, You, glyphOf, headingOf, isMarkdownPath, logLines, oneLine, useThreadShell
- **API reads** (1): `readCode`
- **API commands** (2): `answerSettingChange`, `undoSettingChange`
- **Client, not an RPC by name** (written methods or fields): `connection`
- **Host** — `pages`, `savePicture`
- **Tests**: 15 files, 4,280 lines, 220 cases

#### `shared/window` — The window itself
<a id="shared-window"></a>

Scheme (light/dark) and system accent, window chrome (traffic-light room or own buttons), pending outline (after 150 ms, at least 300 ms), read-failed, slow-frame logging (`frames.ts`, ≥100 ms frames and presses), window errors to main's log, app preferences (`usePreferences`), update ready, sounds, online state, kept column widths, language, links, edge place, app icons, feature flags.

- **Files** (20 TS/TSX, 1,141 lines; 1 CSS, 43 lines): `shared/window/Pending.module.css` 43, `shared/window/Pending.tsx` 75, `shared/window/ReadFailed.tsx` 32, `shared/window/SystemAccent.tsx` 21, `shared/window/accent.ts` 199, `shared/window/appIcons.ts` 51, `shared/window/appVersion.ts` 15, `shared/window/edge.ts` 70, `shared/window/features.ts` 27, `shared/window/frames.ts` 191, `shared/window/language.ts` 9, `shared/window/links.ts` 25, `shared/window/loadPeek.ts` 27, `shared/window/scheme.ts` 21, `shared/window/useKeptWidth.ts` 60, `shared/window/useOnline.ts` 18, `shared/window/usePreferences.ts` 58, `shared/window/useSounds.ts` 13, `shared/window/useUpdate.ts` 82, `shared/window/useWindowChrome.ts` 117, `shared/window/windowErrors.ts` 30
- **Kit** — **chrome** (3): TitleBarWindow, UpdateReadyProps, WindowControls; **foundations** (2): EdgeSpot, unreachable; **primitives** (3): Button, Problem, Skeleton; **thread** (2): ThreadMeasure, ThreadSkeleton
- **Client, not an RPC by name** (written methods or fields): `connection`
- **Host** — `appVersion`, `chrome`, `features`, `fullScreen`, `language`, `logError`, `logFrames`, `maximized`, `onChrome`, `onFullScreen`, `onMaximized`, `platform`, `playSound`, `preferences`, `setPreference`, `sounds`, `update`, `window`
- **Tests**: 6 files, 778 lines, 41 cases

#### `shared/words` — Formatting
<a id="shared-words"></a>

Times ("just now", "4m ago", ticking `Now`), device name (This Mac/PC), folders under ~, project inks, presets, product names/marks, the workspace's name.

- **Files** (8 TS/TSX, 403 lines; 0 CSS, 0 lines): `shared/words/Now.tsx` 11, `shared/words/device.ts` 7, `shared/words/folders.ts` 2, `shared/words/inks.ts` 13, `shared/words/presets.ts` 51, `shared/words/products.ts` 56, `shared/words/time.ts` 201, `shared/words/workspaceName.ts` 62
- **Kit** — **device** (0): ; **foundations** (4): Brand, IssuePriority, IssueStatus, ProjectInk
- **Client, not an RPC by name** (written methods or fields): `connection`
- **Host** — `workspaces`
- **Tests**: 2 files, 110 lines, 9 cases

## 3. The data layer

The data layer is `renderer/data/`: 16 files, 3,573 lines. With it go `packages/client-store` (3,045 lines of source,
written for every client alike, standing on the contract and Effect alone) and `shared/conversation` (1,300 lines).

Effect 4.1.7 runs only in `data/` (`client.ts`, `synced.ts`, `feed.ts`, `checkedWatch.ts`). Screens get promises and
subscriptions. Three other files import only Effect's `Schema` (and `Option`): `shared/composer/comments.ts`,
`shared/repositories/projectsHere.ts` and `features/task/thread/useTurnUndo.tsx`. Everything below is behaviour a Rust client must reproduce.
`/home/user/native-survey/sync.md` is another agent's survey of the sync design, so this section stays at what the window
does with it.

| File | Lines | What it is |
|---|---:|---|
| `Services.tsx` | 537 | The `Host` interface (68 members, section 4) and the React context: `client`, `cache`, `synced`, `host`, the workspace. |
| `client.ts` | 558 | The client made from the contract (3.1). |
| `feed.ts` | 429 | Keeps TanStack Query reads current from the watch (3.4). |
| `reads.ts` | 364 | Query keys and query options (3.5). |
| `merges.ts` | 343 | Window-wide merge and merge-when-green state per task (pills, standing). |
| `synced.ts` | 308 | The store as the window has it (3.2). |
| `models.ts` | 266 | Agents' models read once and shared by every picker; read ahead when the workspace has projects. |
| `whenGreen.ts` | 160 | Merge when checks are green: a deferred merge's state. |
| `intent.ts` | 130 | Read-ahead on hover and focus (`data-opens`, `REST = 80` ms). |
| `workspaceConnection.ts` | 120 | Receives the port and workspace state for a workspace window; `foldersOnWorkspace`. |
| `open.ts` | 103 | Opening the window: timed stages reported to `host.startup`. |
| `boards.ts` | 102 | Board and Home projections of the store's screens. |
| `press.ts` | 55 | `usePress` (3.6). |
| `agentRenames.ts` | 47 | Agents renamed, said once. |
| `goneAtOnce.ts` | 27 | `useGoneAtOnce`: what a press removed stays gone until the read agrees. |
| `checkedWatch.ts` | 24 | Checks the log positions a connection reports (never numeric cursors). |

### 3.1 Transport and client (`data/client.ts`)

**Transport.**

- Main makes a `MessagePort` pair. The preload hears `althar:port` and re-posts it to the page:
  `window.postMessage('althar:port', '*', ports)`.
- `receivePort()` takes it. `connect(port, expected?)` builds Effect's `RpcClient.make(Api)` over
  `clientProtocol(domPort(port))` from `@althar/contracts`. The wire format is the contract's RPC serialization; see the
  contracts and sync surveys.
- For a workspace on another computer, main's connection process carries the port. The window still sees a `MessagePort`.

**Identity check.** For a workspace window, `connect` first calls `GetConnectionInfo` (10 s timeout). It then checks:

- `apiVersion === API_VERSION`, else a version refusal that names which side to update;
- the identity (role `socket` or `paired_device`, workspaceId, actorId, deviceId), else `AuthenticationFailed`;
- the log positions (`checkedPositions`).

**Calls.** Every RPC in the contract becomes a method named `uncapitalize(tag)` (type `Calls`), for example
`client.stopSession({ threadId })`.

- **A query** runs and settles with its own failure. A call that takes nothing is given `{}` whatever it is called with, so
  `onClick={client.leftHome}` is fine.
- **A command** gets a `commandId` of `cmd_` + a random UUID with its dashes removed (`newCommandId`), and the payload
  is given without it.
  - **On this computer's runtime**, a command whose answer doesn't come back is tried **once more after 300 ms
    (`RETRY_AFTER`) under the same id**, and the runtime answers the retry from the first one's receipt. "Doesn't come
    back" means any failure that is not an `ApiError` refusal and not an interruption.
  - **A workspace window** (a remote workspace) sends a command once and never replays it.
- **Failures** are `ApiError`s with an `ErrorCode`. Screens say them through `messageOf`, and decide by `refusedAs(code)`.

**Methods written by hand** (`Written`):

| Method | What it does |
|---|---|
| `connection` | The `ConnectionInfo` |
| `getSearchDocuments` | The finder's catalog |
| `behind(start)` | Runs `start` with a counter raised, so every call it makes goes in the background lane (`LANE_HEADER = BACKGROUND`), for reads nobody waits on |
| `getStorageSize` | Storage size |
| `makeAutomation` | Makes an automation |
| `answer` | Answers a permission. Goes through main for an https workspace, where the answer must be signed by the device's approval key (`workspaces.answerPermission`). |
| `findAccounts` | Finds agent accounts |
| `mergeNote` | Merge note |
| `attachTerminal` | A stream |
| `workspace` | The store's view: `getCollections`, `watchFrom`, projections |
| `watchLive` | The live lane |
| `close` | Closes the client |

**A workspace on another computer** may refuse calls this window can't make there:

- `refusingCalls`, `canCall(tag)` and `read.allows('GetMachine')` gate UI before a call is made;
- `workspaceLacksCall` is a calm refusal with its own code;
- `ownClientsOnly` covers calls only the person's own clients make, such as pairing.

**Ids made by the window.** `newProjectId()` = `proj_` + UUIDv7; `newTaskId()` = `task_` + UUIDv7; command ids as above.
The window names what it makes (rule 7 in 3.8).

### 3.2 The window's store (`@althar/client-store` via `data/synced.ts`)

**What it keeps.** Objects by kind and id: `card`, `item` and `project`. They live in **collections** keyed:

- `{of:'items', threadId}` — a thread's items, paged; the window's `PAGE` matches the old thread read;
- `{of:'open', projectId}` — a project's open cards;
- `{of:'settled', projectId}` — its settled cards, paged with `older`;
- `{of:'projects'}`.

Each collection part has `HeldPart` flags: `read`, `whole`, `stale`, `failed`, `missing`.

**The `Synced` API** (`data/synced.ts`):

| Member | What it does |
|---|---|
| `screens` | Memoised selectors: `board`, `home`, `thread`, `cardsById`, `pressesHeld`; `VIEWS_KEPT = 256` |
| `hold(key)` / `release(key)` | Ref-counted: a screen holds what it shows while it shows it |
| `older(key)` | Read the next older page |
| `readAhead(key)` | Read what the window will show soon (a tab pointed at): held until read, then let go and kept |
| `opening(key)` | What a route's loader waits on; settles at once if the store already has it |
| `press(press, send)` | 3.6 |
| `why(key)` | Why a failed collection failed |
| `cursor()` | Where the store stands in the workspace's order |
| `onHeard`, `heard(listener)` | The store has taken in a change / each change of the logs as heard |
| `refused(listener)` | The workspace refused the watch whole, and the store starts again from a fresh read |
| `stop` | Stops the store |

**React hooks.**

- `useHeld(synced, ...keys)` holds collections while the screen shows.
- `useView(view, same?)` reads a selector and redraws only when the result changes as the screen draws it (`sameBoard`,
  `sameHome`, same objects in the same order).
- `caughtUp(synced, cursor, signal)` lets a read beside the store, such as a thread's head, wait until the store has heard
  as far as that read, so the two show as of one moment.

**Driver constants** (`sync/driver.ts`, `sync/loader.ts`):

| Constant | Value | Meaning |
|---|---|---|
| `LET_GO` | 5000 ms | A released collection is kept this long |
| `KEPT_UNHELD` | 16 | Collections kept while unheld |
| `AGAIN` | 1000 ms | Retry |
| `KEEP_AFTER` | 2000 ms | |
| `FOLLOWED_AT_ONCE` | 200 | |
| loader `GATHER` | 20 ms | Asks within it go as one read; an ask already under way is joined, never asked twice |

**Watching.** `WatchFrom` with `live:false` follows the workspace's own log and one log per project from where the store
stands. Positions are opaque and checked, never compared as numbers. A `Changed` event carries the objects it moved and,
for the person's own command, the `command` id. `SnapshotRequired` makes the store read that log's collections again.

**Holding presses** (`store/presses.ts`, modelled on TanStack DB's optimistic state). A press is
`{ commandId, edits: Edit[] }`, where an `Edit` is `{ kind, id, to(synced) → shown | null, made?, until? }`.

- **How it shows.** What a press shows is recomputed from the object as last synced, each time that object changes. A card
  renamed while its agent moves it shows both changes.
- **How it ends.** By cause, not by time:
  1. the workspace names the command in a `Changed`, and every object it shows has been said as new as that change; or
  2. the workspace refuses it with a code, and it is taken back at once; or
  3. its wait runs out. `WAITS = { sent: 15000, answered: 5000, lost: 5000, named: 5000, checking: 10000 }` ms. When the
     wait ends, its collections are read again, and the press goes in the update that brings that read.
- **Objects a press makes itself** (`made`), such as a message on its way, go once the workspace's own object is there.

### 3.3 The live lane (`client.watchLive({deltas:true})`)

A second watch carries what happens now and is not kept in the logs. `HeardEvent` is an open union: an `Unknown` tag
tolerates newer workspaces. The live watch restarts 1 s after it ends or breaks (`REWATCH_AFTER`); nothing of it was
logged, so it goes on from what happens then.

| Event `_tag` | Used for |
|---|---|
| `Streaming` | An agent's text as it streams. Deltas by offset, reassembled per item; `STREAMED_KEPT = 256` (`shared/items/useStreamed`). |
| `Output` | A command's output so far (`shared/items/useOutputs`, with `ReadOutput` for the start) |
| `Context` | The context ring (how full an agent's context is) |
| `Commands` | Commands running (the "Running" pill) |
| `Background` | Background work under way |
| `Launches` | Launches of sessions |
| `Terminals` | Terminals open (foot) |
| `PlanUsage` | Plan usage, sent whole and put straight into the cache (`keys.planUsage`) |
| `CloudAccount` | Invalidates `cloudAccount`, `cloudSignInWays` and `cloudPlaces` |
| `Drafting` | Drafting cards on the coordinator's thread |
| `Presence` | Who is looking (the window says its presence with `SayPresence`, re-said periodically) |

The log watch's own tags are `Changed` and `SnapshotRequired`.

### 3.4 The feed (`data/feed.ts`) and the background lane

The feed listens to `synced.heard` and `watchLive`. For each `Changed` it computes the query keys the change touches through
the contract's single rule, `touches(event)` / `touchesAny(event, area)`, and then:

| Kind of read | What the feed does |
|---|---|
| A whole read (projects, Home's "since you left", repositories, rules, notes, automations, canvases) | Read again while it shows. Changes are gathered for `GATHER = 60` ms so a burst reads once. Off screen it is only marked and read when next shown, behind what the window holds. Connections and skills are read again on screen or not. |
| Plan usage | Put in the cache as it comes |
| A thread's head | Only marked out of date. The screen showing it reads it again; its items are the store's. |
| A log the workspace can't continue (`SnapshotRequired` for a log) | `restartReads`: everything that log's changes move is read again as if it had changed |
| A read under way when a change touched it | Read once more when it ends, never cancelled (`cancelRefetch: false`), so a slow read can land |
| Store's `refused` | The whole cache is reset |
| `SAID_KEPT = 10000` | Bounds the remembered "last said" entries |

**The background lane.** A read for something not on screen goes through `client.behind`, which sets the RPC header
`LANE_HEADER = BACKGROUND`. The runtime then answers a press first. A screen kept but hidden reads behind too.

### 3.5 The query cache (`data/reads.ts`)

TanStack Query 5.107. Defaults: `staleTime: Infinity`, `retry: false`, `refetchOnMount: true`, no refetch on focus or
reconnect. Freshness comes only from the feed. Exceptions:

- `machine`: `staleTime` 60 s, `gcTime` ∞;
- thread and head: `gcTime` 10 min and 1 min;
- `containers` and host reads: `staleTime` 60 s.

**Central keys** (47 in `keys`): projects, status, home, places, workers, machine, pins, coordinator, thread, agentCommands,
head, rules, notes, pulse, instructions, vocabulary, repositories, connections, projectTracker, containers, hostRepositories,
hostReach, repositoryOwners, settings, agentCatalog, settingChanges, planUsage, cloudAccount, cloudSignInWays, cloudPlaces,
automations, automation, skills, agentTools, serverDetail, folders, search, output, document, table, tableRows, canvases,
artifactsDrawing, canvas, canvasText, artifactsPlace, repositoryFolders.

Features keep about 25 more keys locally: relay, pairing, worker updates, project workers, first connections and others.

**Polling**, the only time-driven reads:

| Read | Interval |
|---|---|
| `getLoad` (bar meter), `getPlaces`, `getWorkers` | 3 s while visible |
| `listProjectWorkers` | 5 s |
| Folders | 1.5 s while their size is measured |
| Finder catalog | 1 s while indexing |
| Relay state, helper work, background output, a run's console | While open |
| Worker updates | Every 30 min |
| Pairing status | While the pairing code shows |
| Cloud sign-in | While waiting |
| Presence | Re-said |

### 3.6 Presses

The pattern is "the UI is instant". There are three tools, chosen by what the press changes.

**1. `usePress` (`data/press.ts`, 55 lines)**, for a press on what the cache holds:

```ts
export const usePress = ({ latest = false, order }: { readonly latest?: boolean; readonly order?: PressOrder } = {}) => {
  const made = useRef(0)
  return useCallback(async <A>({ show, send, kept, back }: Press<A>): Promise<boolean> => {
      const at = order === undefined ? made.current + 1 : order()
      made.current = at
      show(at)                                   // change the window first
      let answer: A
      try { answer = await send() } catch (failure) { if (!latest || at === made.current) back(failure, at); return false }
      kept?.(answer, at); return true            // the read confirms it later
    }, [latest, order])
}
```

- `latest: true` means only the newest press's failure takes back; settings use it.
- `order` shares one ordering across hooks (`PressOrder`).

**2. `synced.press({ commandId, edits }, send)`**, for a press on the store's objects (a card, an item). The edits show at
once and are held until a `Changed` names the command (3.2). The lint `althar/press-at-once` checks that a handler shows its
edits.

**3. `useGoneAtOnce` and `useAsideMoves`**, for removals and moves. What a press removed or moved stays so, keyed per id,
until a read agrees.

**Settings** (`features/settings/setting/useSetting.ts`, 52 lines). Each of Althar's settings is a hook of a few lines
on `useSetting` (`useCoAuthor`, `useReviewSeal`, …). It returns `{ settings, failed, change(next, send, kept?) }`:

- `change` runs through `usePress({ latest: true })`;
- `show` puts `next(was)` into `keys.settings` at once;
- `send` is the setting's own command;
- `back` (only for the latest failing press) refetches what the runtime kept and sets `failed`. It does not apply the
  opposite of what was asked.

**Ordering, failure and confirmation in a conversation** are in `useConversation`'s `ConversationTools`: `order`,
`setShows`, `confirm`, `shown`, `asSeen`, `fail`.

### 3.7 The conversation view model (`shared/conversation`)

Every screen with a thread and a composer stands on these: the task's Talk face, the project's Talk room, an aside, an
artifact's chat, a Home chat (`TaskAside`) and the coordinator. Per `AGENTS.md`, a screen never writes its own copy of the
thread's reads, the send, the queue or the picker.

**`useConversation.ts` (826 lines)**

- **Input.** It takes a `Talk` (what differs per screen) and gives `ConversationOf<S>`: key, thread, threadId, head, page,
  version, view, over, whole, headOf, hear, pickStarts, noted.
- **Tools.** Through `ConversationTools`: setSnapshot, readHead, newest, mark, setError, fail, order, setShows, confirm,
  shown, asSeen.
- **The `Conversation` API.**
  - Sending: `sendNow`, `takeBack`, `sendQueuedNow`, `handOver`, `tryAgain`, `compact`.
  - Answering: `choose`, `answerQuestion`.
  - Issue drafts: their operations.
  - Launches: `stopLaunch`, `clearLaunch`.
- **Merging.** Items are merged from the store with sends on their way (`withStored`). Reads are gathered for `GATHER = 25` ms.

**`useLead.ts` (145 lines).** Who leads the thread as its picker says it: `leading`, `picked`, `waiting`, `taking`, `moving`,
`choose`, `keep`, `giveBack`, `say`. Choosing another agent's model is a hand-over.

**`useComposer.ts` (225 lines).** What the composer sends and gives back: `takeMessage`, `submit`, `edit`,
`sendQueuedNow`, `quote`, `picks`, `saidAs`.

- Drafts persist per thread in `shared/composer/drafts.ts` (`localStorage['althar.drafts']`).
- Attachments are in `useAttachments`.
- Comments waiting in a draft (diff lines, page and canvas comments) keep their crops in IndexedDB.

**The rest.**

- `usePicks.ts` (74 lines): the agent's skills and commands offered after `/`.
- `QuoteSelected.tsx` (30 lines): Q quotes selected agent words into the composer.

### 3.8 "The UI is instant": the rules a port must keep

From `docs/decisions/foundations.md` § The UI is instant, and lint:

1. **A press changes the window first.** The call is sent after and not awaited for the change. `usePress` and
   `synced.press` do this; lint `althar/press-at-once` checks it.
2. **What was shown holds** until a read confirms it, held per id. Stale reads arriving meanwhile don't undo it
   (`useGoneAtOnce`, `useAsideMoves`, store holdings).
3. **A failure is taken back** with a line saying why (`messageOf`).
4. **One rule decides on both sides.** The window predicts with the same functions the runtime uses (`@althar/domain`,
   `@althar/contracts`, for example `touches`, lifecycles and standing).
5. **The runtime records and answers within 100 ms.** Over 250 ms is logged.
6. **Nothing heavy on a thread that answers the person.** Lint `althar/off-the-thread`. Parsing happens in idle time or a
   worker: finder ranking, syntax highlighting and documents are in workers.
7. **The window names what it makes**: project, task and command ids, so a press can be matched to its change.
8. **Still while it changes.** No jumps; lists move with `ListMotion`, and screens never show empty before their read.
9. **Fast on every platform.**
10. **Measured, and guarded once fixed.** `shared/window/frames.ts` logs frames and presses of 100 ms or more to main
    (`logFrames`). The responsiveness run is an e2e measure.

The doc also lists the places that are known not to be instant yet ("Not instant yet").

### 3.9 What a Rust client needs, in short

- **A transport.** The `MessagePort` is Electron-only. A native client needs a socket transport speaking the same RPC
  (another survey covers the runtime's transports). It also needs the identity, version and position checks above.
- **A client generated from the contract.** 352 RPCs, `cmd_` ids, one retry under the same id (local only), error
  codes, the background-lane header and the open unions.
- **The store.** Collections with held parts, ref-counted holding, paging, read-ahead and opening; the two watches; press
  holding with the five waits; memoised screen selectors.
- **A cache of the other reads**, kept current only by `touches(event)`, with the gathering and the on-screen/off-screen
  split above.
- **The conversation view model**, `useSetting`, `usePress`-style ordering, and the persisted window state (2.3).


## 4. The Host bridge (`window.althar`)

### 4.1 How it works

**The pieces.**

- `src/channels/channels.ts` (333 lines) names every channel between the window and main. There are **170**: 117 `Asks`
  (invoke/handle, answered), 3 `Reads` (synchronous, `sendSync`, used at load), 20 `Says` (window → main, fire and forget)
  and 30 `Tells` (main → window).
- The preload (`src/preload/preload.ts`, 642 lines) reaches them through its end (`src/preload/ipc.ts`, 24 lines: `ask`,
  `askNow`, `say`, `hear`). Main answers through `src/main/ipc/ipc.ts` (63 lines: `answer`, `hear`, `tell`).
- `tests/channels/channels.test.ts` refuses a channel that either side uses and `channels.ts` doesn't name.

**The interface.** The page sees one object, `window.althar`, typed `Host` in `renderer/data/Services.tsx`. It has **68
top-level members**, 36 of them optional. One preload builds the Host for every window, the edge's too. An optional
member may be absent:

- on a platform that lacks them (`wslFolder` and `workspaces.wsl` only on win32; `dictation` only where the speech model
  ships for that platform and architecture);
- in tests, which give a screen only what it uses;
- where a flag removes them (`features.set` only in dev builds; `workspaces.setUp` absent with `NO_SETUP_ARG`).

**What it carries.** The page never sees or sends a path: folders and files go as grants. It gets no Node, no file system
and no shell.

Besides the Host, `althar:port` (a Tell) hands over the runtime's `MessagePort` (section 3.1).

**For a native port** most of this is no longer IPC: the GPUI app is one process with main's work in it. The list below is
still the inventory of OS-level abilities the UI needs, and of events it must handle.

### 4.2 Every member, by area

Kinds: **A** = Ask (promise), **S** = Say (fire and forget), **T** = Tell (main → window listener), **R** = sync Read,
**—** = no channel (a value or function built in the preload).

#### Workspaces and workers

`workspaces.*`, 39 members, used by `data`, `main.tsx`, `features/workspaces`, `finder`, `home`, `newProject`, `project`,
`settings`, `start`, `task`, `updates`, `shared/code`, `shared/repositories` and `shared/words`.

| Member | Channel | What it does |
|---|---|---|
| `state()` | A `workspaces-state` | This window's workspace and its connection state |
| `list()` | A `workspaces-list` | Workspaces this app knows |
| `pairingInfo(code)` | A `workspaces-pairing-info` | What a pairing code names |
| `pair(code, name)` | A `workspaces-pair` | Pairs with a workspace |
| `answerPermission(answer)` | A `workspaces-answer-permission` | Answers a permission, signed with the device's approval key (an https workspace) |
| `enrollApprovalKey()` | A `workspaces-enroll-approval-key` | Makes the device's approval key |
| `overview()` | A `workspaces-overview` | Workspaces with their projects' marks (Manage workspaces) |
| `inspect(target)` | A `workspaces-inspect` | Checks an SSH or WSL target before connecting |
| `connect(checkId, name, folder?)` | A `workspaces-connect` | Connects a checked target |
| `wsl(fresh?)` | A `workspaces-wsl` | WSL distros (win32 only) |
| `save(checkId, name)` | A `workspaces-save` | Saves a connection |
| `open(id, projectId?)` / `openApart(id)` / `openNew(id, folder?)` | A `workspaces-open` | Opens a workspace window: on a project, apart, or onto a new project |
| `rename` | A `workspaces-rename` | Renames a workspace |
| `change` | A `workspaces-change` | Changes a connection |
| `forget` / `restore` | A `workspaces-forget` / `workspaces-restore` | Forgets a workspace, or restores one |
| `relays(names)` | A `workspaces-relays` | Relay reach for workspaces |
| `report(projects)` | S `workspaces-report` | Tells main this window's projects (for menus) |
| `thisComputerServers()` / `addThisComputerServers(names, agents)` / `thisComputerSkills()` | A | This computer's MCP servers and skills, to sync to a workspace |
| `editors()` / `openInEditor(editor, folder, file, line)` | A | Installed editors; open file:line |
| `cancelCheck()` | A `workspaces-cancel` | Cancels a check |
| `setup()` / `setUp(target)` / `setupAct(action)` | A | Set up a workspace over SSH or in WSL (runs on with the dialog closed) |
| `onSetup` | T `workspace-setup` | Setup progress |
| `reconnect()` | A | Reconnects |
| `update(accept?)` / `updateCheck()` | A | Updates the workspace's runtime |
| `release(fresh?)` | A `workspaces-release` | The release available for a workspace |
| `onState` | T `workspace-state` | Connection state changes |
| `onOpen` | T `workspaces-open` | Main asks the window to open the workspaces dialog |
| `onOverview` | T `workspaces-overview` | The overview changed |
| `onProject` | T `workspaces-project` | Open a project (from the menu) |
| `onNewProject` | T `workspaces-new-project` | Open a new project on a folder |

`workers.*`, 11 members, used by `features/settings` and `shared/computers`:

| Member | Channel | What it does |
|---|---|---|
| `release`, `setup`, `setUp(target, here)`, `act(action)` | A `workers-*` | Add and set up a worker over SSH |
| `onSetup` | T `worker-setup` | Setup progress |
| `agents(ssh)`, `check(ssh)`, `reach(ssh, workerId, addresses?)` | A | What the worker has, and whether it can be reached |
| `signIn(ssh, agent, way)`, `signInAct(paste or cancel)` | A | An agent's sign-in on the worker: browser or device code |
| `onSignIn` | T `worker-sign-in` | Sign-in events |

| Member | Channel | What it does | Used by |
|---|---|---|---|
| `saveWorkerSnapshot({projectId, taskId})` | A `save-worker-snapshot` | Saves a worker's snapshot of a task | `features/task` |
| `computer.states()`, `allow(task, decision)`, `control(task, pause/resume/stop)`, `subscribe(listener)` | A `computer-*`, T `computer-state` | The lead's **computer use**: what it controls, the person's allow, and pause/stop | `features/task` |

#### Startup, platform and flags

| Member | Channel | What it does | Used by |
|---|---|---|---|
| `startup(stage, duration?)` | S `startup` | Timed launch stages, for the log | `main.tsx`, `data/open.ts` |
| `onStartupStage` | T `startup-stage` | Main's own startup stages | **unused by the renderer** |
| `welcomeUsage(...milestone)` | S `welcome-usage` | Welcome milestones, for usage data | `features/start` |
| `platform` | — (`process.platform`) | | `features/task`, `update`, `shared/window` |
| `appVersion` | — (argv) | | `shared/window` |
| `language()` | R `language-now` | The UI language, read first of all | `shared/window/language.ts` |
| `languages()` | R `languages-now` | Languages offered | `features/settings` |
| `doNotTrack` | — (env) | `DO_NOT_TRACK` keeps usage data off | `features/settings`, `start` |
| `features.now()`, `onChange`, `set(flag, on)` | R `features-now` (at load), T `feature-flags`, A `set-feature-flag` (dev only) | Feature flags (today: `accounts`) | `featureFlags`, `shared/window` |

#### The window

| Member | Channel | What it does | Used by |
|---|---|---|---|
| `chrome()` / `onChrome` | — (argv) / T `chrome` | Which window chrome to draw (traffic-light room or own buttons) | `shared/window` |
| `window(action)` | S `window` | Close, minimize, maximize, … | `tabs`, `workspaces`, `shared/window` |
| `maximized()` / `onMaximized` | A / T `maximized` | | `shared/window` |
| `fullScreen()` / `onFullScreen` | A / T `full-screen` | | `shared/window` |
| `onOpen(threadId, asked)` | T `open` | A notification clicked: open the thread | `root.tsx` |
| `onDraftLink(link)` | T `draft-link` | `althar://new` links | `features/tabs` |
| `logError(error)` | S `window-error` | Uncaught errors and rejections, to main's log | `shared/window` |
| `logFrames(frames)` | S `window-frames` | Slow frames and presses (≥ 100 ms) | `shared/window/frames.ts` |

#### Folders and files

| Member | Channel | What it does | Used by |
|---|---|---|---|
| `pickFolder(purpose)` | A `pick-folder` | Native folder picker; returns a grant | `accounts`, `repositories`, `start` |
| `pickFolders()` | A `pick-folders` | Several folders | `newProject` |
| `pickPlace(name)` | A `pick-place` | Where a new project lives | `newProject` |
| `grantDropped(file)` | A `grant-dropped` (with `webUtils.getPathForFile`) | A dropped folder, as a grant | `newProject`, `repositories`, `start` |
| `wslFolder(grant)` | A `wsl-folder` (win32) | A folder in WSL | `data`, `newProject` |
| `attach(file)` | A `attach` | A dropped or picked file added to a message | `shared/composer` |
| `attachPasted()` | A `attach-pasted` | A pasted file | `shared/composer` |
| `pathOfFile(file)` | — (`webUtils`) | | `features/foot` |
| `paste()` | S `paste` | Paste into the terminal | `features/foot` |
| `findRepositories()` | A `find-repositories` | Repositories found on this computer | `shared/repositories` |
| `grantFound(id)` | A `grant-found` | A found repository, as a grant | `newProject`, `start`, `shared/repositories` |
| `clonePlace()` / `pickClonePlace()` | A | Where clones go | `newProject` |
| `openFolderAccess()` | A `open-folder-access` | The OS's folder-access settings (macOS) | `newProject` |
| `editorPicture(id)` | A `editor-picture` | An editor's icon | `shared/code` |
| `savePicture(address, name)` | A `save-picture` | Save a picture (Save dialog) | `shared/thread` |

#### Preferences, look and sounds

| Member | Channel | What it does | Used by |
|---|---|---|---|
| `preferences()` / `setPreference(key, value)` | A | App preferences kept by main (theme, accent, …) | `shared/window` |
| `appIcon()` / `setAppIcon(icon)` | A | The app's icon | `features/settings` |
| `sounds()` / `playSound(name)` | A | Notification sounds | `shared/window` |
| `claimHomesExperimental()` | A | An experiment for homes | `features/workspaces` |
| `clipboardToken()` | A `clipboard-token` | A token on the clipboard, while connecting a service waits for one | `features/connections` |
| `edge()` / `setEdge(place)` | A | Where the edge shows (island, tray, off) and what this computer has (notch, tray) | `features/settings` |

#### The store, storage and updates

| Member | Channel | What it does | Used by |
|---|---|---|---|
| `onStoreFailed` | T `store-failed` | An update couldn't move the store: show `UpdateStoppedView` | `main.tsx` |
| `showBackup()` / `tryAgain()` | A | Show the store's copy; try again | `features/update` |
| `storage.places()` / `storage.show(place)` | A | Where Althar keeps data; show it in the file manager | `features/settings` |
| `taskFolders.read/choose/useDefault/show` | A | Where task worktrees go | `features/settings` |
| `update.glance/restart/check`, `onChange` | A `update*`, T `update` | Althar's own update | `shared/window` |
| `awake.refused()`, `onRefused` | A / T `awake-refused` | The OS refused to keep the computer awake | `features/settings` |
| `notifications.state/test/openSettings`, `onChange` | A `notifications-*`, T `notifications` | Whether the OS shows notifications; send a test; open the OS settings | `features/settings` |

#### The edge's own

All used by `features/edge`.

| Member | Channel | What it does |
|---|---|---|
| `edgeDrawn(rect)` | S `edge-drawn` | Where the island drew, so main passes the pointer through elsewhere |
| `onEdgePointed` | T `edge-pointed` | The pointer is on the island |
| `edgeSize(height)` | S `edge-size` | The sheet's height |
| `openInWindow(threadId?)` | S `edge-open` | Open the main window on a thread |

#### Dictation

Present only where the speech model ships. Used by `shared/dictation`, `features/finder` and `features/settings`.

| Member | Channel | What it does |
|---|---|---|
| `dictation.state()` | A `dictation-state` | Where the speech model and the microphone stand |
| `allow()` | A `dictation-allow` | Asks for the microphone |
| `download()` / `cancel()` / `remove()` | A | The model's download |
| `prepare()` | A `dictation-prepare` | Warms the model |
| `transcribe(samples: Float32Array, sampleRate)` | A `dictation-transcribe` | Writes down what was said (main runs the model) |
| `openSettings(pane)` | A `dictation-settings` | The OS privacy or sound settings |
| `onEvent` | T `dictation` | Download progress and state |

#### Problems and quitting

| Member | Channel | What it does | Used by |
|---|---|---|---|
| `reportProblem(about)` | — (raises the report dialog in the page) | | `data`, `settings`, `task`, `update` |
| `report.open/preview/send` | A `report-open`, `report-preview`, `report-send` | Main gathers, masks, sends or saves a report | `features/report` |
| `report.close` | S `report-close` | | `features/report` |
| `report.onAsked` | T `report` (Help menu) | | `features/report` |
| `quit.onAsk` / `quit.answer` | T `quit-ask` / S `quit-answer` | Quitting with work under way: quit, keep working in the background, or cancel | `features/quit` |

#### Pages beside conversations (ADR-100)

`pages.*`, 20 members, used by `data`, `features/browser`, `project`, `settings`, `tabs` and `shared/thread`.

| Member | Channel | What it does |
|---|---|---|
| `open(owner, address, run?)` | A `page-open` | Opens a page for an owner (a thread, or a tab); `run` ties it to a project's run |
| `states()` | A `pages-states` | Every page's state |
| `show(owner, rect or null, where?)` | S `page-show` | Lays the view at the rect (every frame of a drag), or hides it |
| `move(owner, move)` | A `page-move` | Back, forward, reload, go to an address |
| `viewport(owner, viewport)` | A | fit, desktop, laptop, tablet or phone |
| `point(owner)` / `stopPointing(owner)` | A | Start or stop point & comment (`overlay.js`) |
| `pins(owner, pins)` | A | Draw the comments' numbered pins; returns those found |
| `find(owner, selector, address)` | A | Find an element pointed at |
| `still(owner)` | A | A still picture of the page |
| `cover(owner, covered)` | A | Swap the view for its still while a menu covers it |
| `outside(owner, page or download)` | A | Open in the system browser |
| `dismiss`, `close`, `clear`, `clearAll` | A | |
| `onState` | T `page` | Address, title, loading, can go back, … |
| `onKey` | T `page-key` | Keys pressed in the page that belong to the window (address, comment, dictate) |
| `onClosed` | T `page-closed` | |
| `onOpened` | T `page-opened` | |

#### Canvases (ADR-104)

`canvases.*`, 14 members, used by `data` and `features/canvases`.

| Member | Channel | What it does |
|---|---|---|
| `show(threadId, target, rect)` | S `canvas-show` | Lays a canvas's view: an HTML page, or a canvas of boards when `boards` is set |
| `close`, `reload`, `clear`, `forget(projectId, canvasId)` | S | |
| `still(threadId)` / `cover(threadId, covered)` | A | As for pages |
| `ground(threadId, change)` | S `canvas-ground` | A change to the ground: tool, zoom, fit, board |
| `onGround` | T `canvas-ground` | The ground's news: pointed part, zoom, … |
| `chip(threadId, chip or null)` | S `canvas-chip` | The floating chip (`chip.js`) |
| `pins(threadId, pins)` / `find(threadId, part)` | A | Comments' pins; find a pointed part |
| `picture(manifest)` | A `canvas-picture` | A canvas's picture, for a card |
| `download(request)` | A `canvas-download` | PNG or PDF made in main |


### 4.3 Who uses each Host member

By grep of `host.<member>` and `window.althar.<member>` in the renderer (section 9 says what this misses).

| Host member | Used by |
|---|---|
| `computer` | features/task |
| `workspaces` | data, features/finder, features/home, features/newProject, features/project, features/settings, features/start, features/task, features/updates, features/workspaces, main.tsx, shared/code, shared/repositories, shared/words |
| `workers` | features/settings, shared/computers |
| `saveWorkerSnapshot` | features/task |
| `onStartupStage` | **unused by the renderer** |
| `startup` | data, main.tsx |
| `welcomeUsage` | features/start |
| `platform` | features/task, features/update, shared/window |
| `appVersion` | shared/window |
| `language` | shared/window |
| `languages` | features/settings |
| `doNotTrack` | features/settings, features/start |
| `features` | features/featureFlags, shared/window |
| `chrome` | shared/window |
| `onChrome` | shared/window |
| `window` | features/tabs, features/workspaces, shared/window |
| `maximized` | shared/window |
| `onMaximized` | shared/window |
| `fullScreen` | shared/window |
| `onFullScreen` | shared/window |
| `pickFolder` | features/accounts, features/repositories, features/start |
| `pickFolders` | features/newProject |
| `pickPlace` | features/newProject |
| `grantDropped` | features/newProject, features/repositories, features/start |
| `wslFolder` | data, features/newProject |
| `pathOfFile` | features/foot |
| `paste` | features/foot |
| `attach` | shared/composer |
| `attachPasted` | shared/composer |
| `findRepositories` | shared/repositories |
| `grantFound` | features/newProject, features/start, shared/repositories |
| `clonePlace` | features/newProject |
| `openFolderAccess` | features/newProject |
| `pickClonePlace` | features/newProject |
| `appIcon` | features/settings |
| `setAppIcon` | features/settings |
| `preferences` | shared/window |
| `setPreference` | shared/window |
| `claimHomesExperimental` | features/workspaces |
| `editorPicture` | shared/code |
| `savePicture` | shared/thread |
| `sounds` | shared/window |
| `playSound` | shared/window |
| `onStoreFailed` | main.tsx |
| `showBackup` | features/update |
| `storage` | features/settings |
| `taskFolders` | features/settings |
| `tryAgain` | features/update |
| `onOpen` | root.tsx |
| `onDraftLink` | features/tabs |
| `edge` | features/settings |
| `setEdge` | features/settings |
| `edgeDrawn` | features/edge |
| `onEdgePointed` | features/edge |
| `edgeSize` | features/edge |
| `openInWindow` | features/edge |
| `dictation` | features/finder, features/settings, shared/dictation |
| `notifications` | features/settings |
| `clipboardToken` | features/connections |
| `update` | shared/window |
| `awake` | features/settings |
| `reportProblem` | data, features/settings, features/task, features/update |
| `report` | data, features/report |
| `quit` | features/quit |
| `logError` | shared/window |
| `logFrames` | shared/window |
| `pages` | data, features/browser, features/project, features/settings, features/tabs, shared/thread |
| `canvases` | data, features/canvases |

## 5. Heavy or special UI

What the window draws beyond plain kit layout, the library behind each, the renderer files involved and how deeply each is
used. Most of the rendering lives in the kit (`packages/ui`) and `packages/documents`, which other surveys cover. The
renderer supplies data, addresses and keys.

| Surface | Library | Renderer files (lines) | Depth |
|---|---|---|---|
| **Terminals** | xterm 6, with the fit, search, unicode11, web-links and webgl addons, in the kit's `chrome/TerminalView` (`session.ts` maps ⌘C / ⌘V / select all / find per platform) | `features/foot/Foot.tsx` 365, `features/foot/store.ts` 349 (terminals opened and closed optimistically); `client.attachTerminal` stream | Full interactive terminals in the foot's drawer: open, close, paste (`host.paste`), find (⌘F), Ctrl+backtick opens one. **A port needs a real terminal emulator.** Zed's `terminal` crate (alacritty_terminal) is the obvious source. |
| **Command output** | The kit's `thread/Terminal`, a read-only output view | `shared/thread/CommandOutput.tsx` 81, `shared/items/useOutputs.ts` (live `Output` events plus `ReadOutput`) | The last lines as they stream, earlier lines a click away; lines Althar didn't keep are counted |
| **Code viewer** | shiki 4 (core, JS regex engine), 33 languages loaded lazily, in a Web Worker (`packages/ui/src/lib/code/syntax.worker.ts`) | `shared/code/codeHost.tsx` 488 (the code panel beside a thread: modes, name stepping), `finds.ts` 117, `OpenIn.tsx` 157, `bench.ts` 67, `FilePicture.tsx` 64; `client.readCode`, `findCode`, `openCode` | A read-only, highlighted code view with peek-on-hover of names the agent mentioned, markdown/source modes and line anchors. **There is no editor.** CodeMirror and Monaco are absent, and "open in editor" hands file:line to an external editor (`workspaces.openInEditor`, `client.openInEditor`). |
| **Diffs** | The kit's `outputs/ChangeView` (j / ↓ to step), diff lines, review findings | `features/task/outputs/useChanges.ts` 182, `useLineComments.ts`, `features/task/Outputs.tsx` 985; `client.getFileDiff` | Changes open over the whole window, file by file (⌘D), with comments on lines that go into the composer's draft. Highlighting goes through the same syntax worker. |
| **Markdown** | marked → the kit's own React renderer (`thread/Markdown`); mermaid for `mermaid` code blocks; dompurify where HTML is allowed | Used everywhere through the kit: agent messages, plans, notes, automation and graph reports, canvas documents | Heavy. Every agent message is markdown, and streaming text is re-rendered as it grows. A port needs a markdown renderer with code blocks, tables, task lists, links and mermaid (or a stand-in). |
| **Document viewers** | `@althar/documents`: pdfjs-dist 6.5 (PDF); `@betteroffice/docx`, `pptx` and `xlsx` 0.6.1 (WebAssembly, 38 MB); notebook (ipynb), sheet, slides and table viewers; all in workers served from `althar-viewer://` | `shared/files/shown.ts` 50 (which files show as what they are), `FileBeside.tsx` 40, `ownApp.ts` 42; the kit's `files/FileViewer` | Kinds (`FileFormat`): pdf, word, sheet, slides, notebook, table, picture, photo (HEIC, mac only), video, audio. Files are read piecewise through `althar-file://`. |
| **Tables** | The kit's `thread/TablePanel` | `shared/thread/TableDocument.tsx` 140; `client.countTableRows`, table pages (`keys.table`, `tableRows`) | CSV and TSV paged as the person scrolls, never read whole; the row count is taken apart |
| **Embedded browser** | Electron `WebContentsView`, laid out by main over a rect the window measures; `overlay.js` injected into an isolated world | `features/browser/PageView.tsx` 528, `pages.ts` 287, `opener.ts` 215, `cover.ts` 64, `route.tsx` 77 | Real web pages beside a conversation or in a tab: address bar, back and forward, viewports, point & comment (⌘⇧C) over a still screenshot, pins, the lead driving the page (`driver.ts`: accessibility snapshot, real input from main). **Hardest part of a GPUI port: it needs an embedded web view** (wry/WebView2/WKWebView/WebKitGTK) with isolated-world script injection. |
| **Canvases and artifacts** | `WebContentsView` (HTML canvases, in the project's canvas partition; `chip.js`), `ground.js` (a canvas of boards: React plus kit controls inside the view), the kit's Markdown and mermaid for documents, the file viewer for PDF, workbooks and film | `features/canvases/CanvasHost.tsx` 720, `ArtifactRoom.tsx` 443, `ArtifactsView.tsx` 209, `ArtifactOnBoard.tsx` 178, `SaveCanvas.tsx` 147, `boards.ts` 141, `DownloadCanvas.tsx` 118, `ArtifactInThread.tsx` 103 (and more; 2,199 lines in all) | Pan and zoom, tools (v / h / u), versions ([ / ]), comments with pins, Save to the repository, Download as PNG or PDF (made in main), "seen" tracking. **A port needs the same web view**, plus a native canvas-of-boards ground or the injected one. |
| **Pictures** | `althar-picture://` (resized by main; `w=1120`), the kit's lightbox | `shared/thread/ThreadHost.tsx` 429 (lightbox, workbench, picture saving via `host.savePicture`), `shared/items/images.ts` | Screenshots on PRs, pictures an agent hands back, pastes and drops; no gallery beyond the lightbox |
| **Charts** | **None.** No chart library. | — | The plan gauge, load meter, context ring, steps graph (`StepGraph` in the Graph face) and project "pulse" (half a year of merged work) are drawn by kit components (CSS and SVG). |
| **Drag and drop** | HTML5 drag and drop only; no DnD library. Reordering uses the kit's `lib/motion/useReorder.ts`. | Drops in `features/start/StartView.tsx`, `newProject/NewProjectView.tsx`, `repositories/Repositories.tsx`, `home/HomeView.tsx`, `project/ProjectView.tsx`, `project/Asides.tsx`; files and folders become grants (`host.grantDropped`, `host.attach`) | Folders dropped to make or extend a project; files and images dropped into composers; tabs, runnables and Run-button order reordered by drag (kit) |
| **Dictation** | `getUserMedia` plus `ScriptProcessor` (mono, 16 kHz), with speech-to-text in main (`dictation.transcribe`) | `shared/dictation/useDictation.ts` 701, `sessions.ts` 237, `live.ts` 197, `Carried.tsx` 173, `recorder.ts` 169, `microphones.ts` 115, `vocabulary.ts` 109, `Loose.tsx` 66, `text.ts` 59 | Live re-transcription about once a second until a pause; level bars; push to talk (hold ⌘⇧D) or toggle; the project's vocabulary respelling; a session carried across screens (a pill); dictation from anywhere with "Place it in…"; microphone choice |
| **Computer use** | Main's computer bridge (`@althar/runtime/computerBridge` types) | `features/task/thread/ComputerUse.tsx` 147 (the kit's `thread/ComputerUse` card), `features/task/TaskView.tsx` | The lead using this computer: its one ask answered in place, its last picture, Take over / Resume / Stop (`host.computer.*`) |
| **Finder ranking** | A Web Worker (`features/finder/rank.worker.ts`) | `features/finder/*` (2,690 lines) | Ranking is off the UI thread, and only changed entries are posted |
| **Launch animation** | The kit's `screens/Launch` | `main.tsx` | Plays at once while the port and the first reads arrive; the app is drawn whole under it, and it opens onto it |
| **List and size motion** | The kit's `lib/motion` (`ListMotion`, `SizeMotion`, `useReorder`); `shared/thread/MessageMotion.tsx` 26 scopes one motion across the conversation and composer (a corrected send travels between them) | Board, Home, thread, workspaces, asides | FLIP-style moves of rows and cards, keyed by `data-move` |

**Web Workers in the window:** the finder's ranker, the kit's syntax highlighter, and the document viewers (`packages/documents/src/worker/start.ts`).


## 6. Words (`@althar/words`)

**How the renderer reads them.**

- Every word shown comes from `@althar/words`. The window reads `words.app.*`; the kit reads `words.kit.*` internally.
- The lint `althar/worded` refuses words written in code.
- `words` is a live binding to the locale in use. All of it loads with the app, so reading a word never waits.
- **The language is set first.** `shared/window/language.ts` runs `setLocale(window.althar.language?.() ?? 'en')` and sets
  `<html lang>`. Every entry imports it before anything else, because modules read words at their top level, for example
  text records like `const text = { ...words.app.task.outputs, diffKey: modKey('D') }`.
- **Locales.** Only `en` exists (`LOCALES = { en }`). There is a **pseudo-locale** (`pseudoOf`) for testing. `chooseLocale`
  and `localeFor` pick from the setting and the system. `gapsIn` lists keys a locale lacks.
- **Dates.** `datesIn` sets the locale dates are written in. Relative times ("just now", "4m ago", a ticking `Now`) are the
  renderer's (`shared/words`).

**Parameters and plurals.** A word that varies is a function in the locale file. It builds its sentence whole from
`formats(tag)`:

- `number(n)`: `toLocaleString`.
- `plural(n, { zero?, one?, two?, few?, many?, other })`: `Intl.PluralRules`. Without Intl it falls back to English rules
  (for Hermes).
- `list(items, 'conjunction' | 'disjunction' | 'unit')`: `Intl.ListFormat`.

For example, in `packages/words/src/en/app/projects/project.ts`:

```ts
queue: (n: number) => plural(n, { one: 'Queued', other: `${number(n)} queued` })
```

Platform-dependent words take a parameter: `device.this` ("This Mac" / "This PC") and `modKey('N')` ("⌘N" / "Ctrl+N").

**Counts.**

| Tree | Leaves | Notes |
|---|---:|---|
| `words.app` (the window's) | **2,939** | 1,878 strings, 1,036 functions, 25 arrays; 47 files, 6,095 lines under `packages/words/src/en/app`. Largest areas: task, conversation, settings, connections, projects, shared. |
| `words.kit` | 3,528 | The kit's |
| `words.errors` | 688 | By `ErrorCode` (`codeWords`, `messageOf`) |
| `words.main` | 319 | Main process: menus, notifications, dialogs |

In the renderer, **210 files** import `words`. They reference **364 distinct `words.app.*` paths**, mostly whole subtrees
spread into a view's text record. The renderer reaches `words.kit` once and `words.main` twice.

**For a port.** Keep the key tree and the function signatures: generate Rust from the TS locale files, or move them to a
format that both clients read (Fluent/ICU), keeping CLDR plural categories and list formatting. Error words are picked by
code.


## 7. Renderer tests

**Size.** `apps/desktop/tests/renderer` holds **242 test files, 80,405 lines and about 3,320 test cases**. Cases are
`it(`/`test(` call sites; `.each` counts once. Per-folder counts are in the table in 2.2.

**Framework.**

- Vitest 5.1, environment `jsdom` 30. Setup files: `@althar/testing/setup` and `tests/setup.ts` (75 lines).
- `@testing-library/react` 16 and `@testing-library/user-event` 14.
- Hooks are tested with `renderHook` (41 files). Screens are rendered with `render(` (62 files) or the window helpers
  (95 files render something).
- There are **no snapshot tests**.

**Fixtures.**

- `tests/fixtures.ts` (1,780 lines): a fake client and workspace answering every call the screens make.
- `tests/storeWorkspace.ts` (322 lines): a store workspace that answers at once (`startSyncNow`).
- `tests/render.tsx` (74 lines): renders with services, router and cache.
- `tests/mockKeys.ts`, `tests/welcome.ts` and `tests/repository.ts`.
- Coverage is gated at 90% lines and branches for `src/renderer`. It excludes `main.tsx`, `edge.tsx`, `data/open.ts`,
  `router.tsx`, `root.ts` and every `features/*/route.tsx` (`vite.config.ts`).

**What the tests check.** Mostly behaviour at the view-model and screen level:

- a press shows at once, holds through stale reads, and is taken back with a line on failure;
- which calls a press sends and with what payload;
- what a screen shows for each state of the data, including loading, failed, remote-workspace refusals and empty states;
- keyboard paths;
- the feed's invalidation;
- the store's holding (`data/synced.test.ts`, `press.test.ts`, `feed.test.ts`, `intent.test.tsx`, `checkedWatch.test.ts`,
  `clientCalls.test.ts`, `workspaceClient.test.ts`, `workspaceConnection.test.ts`, `mergeQueuing.test.tsx`,
  `whenGreen.test.tsx`, `modelsBrowser.test.tsx`, `agentRenames.test.tsx`).

**Top-level tests.** Five sit at the top level:

- `routes.test.tsx`: every route opens whole;
- `routesHeld.test.ts`;
- `homeReturn.test.tsx`;
- `smallCopy.test.tsx`;
- `workspaceWindow.test.tsx`.

**Tests against a real runtime.** Three run against an in-process runtime (`@althar/runtime`):

- `data/client.test.ts`;
- `features/task/windowActions.test.ts`;
- `features/task/thread/computerUse.test.tsx`.

**The largest suites.**

| Suite | Files | Lines | Cases |
|---|---:|---:|---:|
| task | 29 | 12,014 | 500 |
| project | 19 | 7,487 | 296 |
| settings | 22 | 6,962 | 273 |
| shared/thread | 15 | 4,280 | 220 |
| board | 8 | 4,893 | 177 |

**Tests beside the renderer, relevant to it.**

- `tests/overlay/driver.test.ts` (924 lines): the lead's page driver.
- `tests/channels/channels.test.ts` (191 lines): every channel either side uses is named in `channels.ts`.

**End to end.** `apps/desktop/e2e` holds **151 Playwright spec files (22,067 lines)** that drive the packaged window. This
is the natural basis for a **conformance suite** for the port: the specs describe user-visible flows. They are written
against DOM selectors, though, so they would need a driver layer (an accessibility tree or a test API) to run against a
GPUI window. The renderer's unit tests are tied to React and jsdom and won't carry over, but their cases (about 3,320) are
a list of behaviours to re-check.


## 8. Size

Non-test source under `apps/desktop/src/renderer`:

| Part | Files | Lines |
|---|---:|---:|
| `features/*` (31 folders) | 275 | 56,558 |
| `shared/*` (19 folders) | 143 | 20,311 |
| `data/` | 16 | 3,573 |
| Root (`main.tsx`, `root.tsx`, `router.tsx`, `edge.tsx`, `global.d.ts`) | 5 | 359 |
| **TS/TSX total** | **439** (189 `.tsx` = 41,971 lines; 250 `.ts` = 38,830 lines) | **80,801** |
| CSS (56 CSS modules, plus `app.css`, `edge.css` and `features/finder/morph.css`) | 59 | 4,012 |
| HTML (`index.html`, `edge.html`) and `public/scheme.js` | 3 | 40 |
| **Renderer, everything** | **501** | **84,853** |
| Injected scripts (`src/overlay`, not in the renderer) | 10 | 3,283 |
| Preload and channels (`preload.ts`, `ipc.ts`, `channels.ts`) | 3 | 999 |

The per-folder line counts are in the table in 2.2, and every file is in appendix D.

**The largest files.**

| File | Lines | File | Lines |
|---|---:|---|---:|
| `features/task/TaskView.tsx` | 2,522 | `features/canvases/CanvasHost.tsx` | 720 |
| `features/board/BoardView.tsx` | 1,846 | `shared/dictation/useDictation.ts` | 701 |
| `features/project/ProjectView.tsx` | 1,359 | `features/project/Asides.tsx` | 694 |
| `shared/thread/thread.ts` | 1,258 | `features/connections/useConnect.ts` | 690 |
| `features/task/useTask.ts` | 1,178 | `features/project/Card.tsx` | 682 |
| `features/connections/ConnectFlow.tsx` | 1,084 | `features/task/thread/TaskThread.tsx` | 661 |
| `features/task/Outputs.tsx` | 985 | `features/finder/OneBox.tsx` | 659 |
| `shared/thread/ThreadBlocks.tsx` | 957 | `features/workspaces/SetUp.tsx` | 651 |
| `shared/conversation/useConversation.ts` | 826 | `shared/thread/rounds.ts` | 631 |
| `shared/computers/useWorkers.ts` | 794 | `shared/composer/comments.ts` | 621 |
| `features/runs/Runs.tsx` | 783 | `features/settings/computer/useAddWorker.ts` | 613 |
| `features/newProject/draft.ts` | 780 | `features/task/parts.tsx` | 612 |
| `features/settings/SettingsPage.tsx` | 770 | `shared/models/models.ts` | 604 |

**Where the weight sits.** The five biggest areas hold 47% of the renderer:

| Area | Lines |
|---|---:|
| task | 9,752 |
| settings | 7,238 |
| shared/thread | 4,791 |
| project | 4,496 |
| workspaces | 4,087 |

The renderer is mostly view-model logic over the kit. The pixels are the kit's: `packages/ui` is a separate and larger body
of code, which the kit survey covers. A GPUI port has to redo both: the kit as GPUI components, and this layer as Rust view
models.


## 9. What could not be confirmed, and notes for the port

### 9.1 Caveats on the counts above

- **Kit names, API calls and Host members per folder come from grep**, not from type information.
  - A call made through a variable other than `client` is missed in the per-folder lists, for example a hook given
    `services.client` under another name. The renderer-wide figure (318 of 352) was checked against the contract's list.
  - The Host member → folder table catches `host.<member>` and `window.althar.<member>` only. A member passed on as a
    function value, such as `reportProblem` handed down as a prop, is attributed to the folder that reads it off the Host.
- **Some shortcut handlers were not confirmed again.** The task's face keys (c / o / g), `p` (a page beside), ⌘J (asides
  search) and ⌘⇧, (the Settings tab) were found in an earlier pass. Their handler files were not re-confirmed for the table
  in 2.3. The kit's own keys are the kit survey's.
- **Bundle sizes** come from the `apps/desktop/dist` on disk (built 2026-12-20), not from a fresh build.
- **The edge's process memory** (about 65 MB on Linux) is the figure in a comment in `src/main/edge/edgeWindows.ts`, not a
  measurement taken here. No memory was measured for this survey.
- **Two places say a thing is unused:**
  - `features/board/DockView.tsx` is called "now unused" by `apps/desktop/ARCHITECTURE.md`, but it is still in the tree and
    counted here.
  - `Host.onStartupStage` has no caller in the renderer.
- **Test folders don't always match source folders.** For example, the tests for `features/connections` sit partly under
  `tests/renderer/features/settings/codeHosts`. The per-folder test counts in 2.2 follow the test tree's folders, and two
  files at `tests/renderer/features/` and two at `tests/renderer/shared/` belong to no folder.
- **localStorage keys** were gathered by grepping `althar.` string literals. A key built at run time from parts is listed
  by its prefix (`althar.projectWorkers.*`, `althar.drafts.comments:*`, the run place keys).
- **The kit, `packages/documents`, main and the runtime are other surveys' subjects.** This one describes them only as
  the renderer uses them.

### 9.2 Notes for a GPUI port, from what the renderer does

1. **The client.** It speaks the contract's RPC over a `MessagePort` today. The Rust client needs its own transport to the
   runtime, a generated client for 352 calls (318 used by the window), the store (3.2) with press holding, the feed's
   `touches` rule (3.4) and the background lane header. `packages/client-store` is the reference, and it is pure
   TypeScript over the contract.
2. **Optimism.** Every press is optimistic, and the semantics are precise: ordering, latest-wins rollback, held until named
   by a change, and five timed waits. This is the behaviour users feel. Port it faithfully and test it against the same
   cases.
3. **Kept screens and read-ahead.** These give the instant tab switches: React `Activity` keeps home 1, projects 4 and
   threads 3; hover read-ahead after 80 ms; a pending outline only after 150 ms. In GPUI that means keeping view entities
   alive, not rebuilding them.
4. **Native views over the window.** Pages, HTML canvases and the canvas of boards need an embedded web view with injected
   isolated-world scripts. Today they need a "still picture while covered" trick, because nothing can be drawn over the
   view. GPUI can't host a web view inside its own render tree either, so the same rect-and-cover approach will be needed.
5. **Workers.** Ranking, syntax highlighting and documents run off the UI thread today. In Rust they become background
   tasks: tree-sitter or syntect instead of shiki, and pdfium or a web view for PDFs. Office documents are WebAssembly
   today (38 MB) and could stay in a web view.
6. **Terminal.** xterm 6 with webgl. Zed's terminal (alacritty_terminal) is a ready reference in GPUI.
7. **Markdown and mermaid.** Markdown is on every message. GPUI has markdown rendering in Zed's `markdown` crate. Mermaid
   has no Rust renderer of the same fidelity: it could render in a web view or be pre-rendered.
8. **Words.** There are 2,939 app keys and 3,528 kit keys, with plural and list functions. Generate them, keeping the CLDR
   categories.
9. **Persisted window state.** About 30 localStorage keys, one IndexedDB store and one sessionStorage key (2.3) must move to
   a native store with the same meaning, or tabs, drafts, folds and widths are lost on upgrade.
10. **Two windows.** The main window, and the edge as an island or a tray sheet. The edge has its own store today; a single
    process could share one.


## Appendix A. Every kit name the renderer imports, by area

What the renderer takes from `@althar/ui/<area>` (components, hooks, helpers, types and text records alike). The kit itself is another survey's; this is the surface the window stands on.

- **setup** (195): AboutHeader, AccountEntry, AccountSignIn, AccountSignInStep, Accounts, AcpConnectionDraft, AddRunnable, AddServerDialog, AddSkillDialog, AddWorkerByHandDialog, AddWorkerDialog, AgentCatalog, AgentInstall, AgentsAtOnce, AppVersion, BrowserPreferences, CoAuthor, CoAuthorCommit, CoAuthorFace, ComputerWorker, Computers, ConnectActions, ConnectCan, ConnectCard, ConnectChecks, ConnectClip, ConnectCode, ConnectFacts, ConnectField, ConnectFound, ConnectPerms, ConnectSteps, ConnectText, ConnectWaiting, ConnectWayOption, ConnectWays, Connections, ContainerChoice, ControlCenter, ControlFoot, ControlFootStart, ControlGrid, ControlLine, ControlPlace, ControlSheet, ControlToggle, CrashReportsLine, DictationPermission, DictationSettings, DictationSettingsText, DiffersLine, DockPreview, EdgeHere, EdgeMini, EdgePlaces, EdgeScene, EditRunnable, EmptyState, FinishedFolder, FirstConnections, FirstConnectionsService, FleetUpdate, HeldFolder, HelpImprove, HostedRepository, Instructions, InstructionsShown, KeepAwake, KeptNote, ListedRunnable, MapHost, MapRepository, MarkGlance, ModelSwitches, NewProjectDefaults, NewProjectDefaultsValue, NewRepositoryFields, NewServerView, NotificationPermission, NotificationPermissionText, NotificationSettings, NotificationSound, NotifyChoices, NotifyPermission, OpenFilesIn, OtherToolItem, OtherToolTile, OtherTools, OwnSetup, OwnSetupPartView, PULL_REQUEST_PREVIEW_SAMPLE, PairPhone, PairPhoneState, PairPhoneTile, PairedPhone, PhoneList, PinnedDownload, PlansAndReviews, ProjectNotes, ProjectPulse, PullRequestPreview, RelayBand, RelayCard, RelayMissedView, RelayOffer, RelayStage, RepositoryClone, RepositoryPick, ReviewSeal, ReviewSealSample, Runnables, RuntimeEntry, SERVER_STARTERS, ServerSheet, ServerStarter, ServerTileModel, ServiceConnection, ServiceOption, SettingDrill, SettingFigures, SettingGroup, SettingInfo, SettingItem, SettingItems, SettingList, SettingMore, SettingNote, SettingRow, SettingSwitch, SettingsLayout, SettingsNav, SetupBoard, SetupConnectRow, SetupDrop, SetupFailed, SetupField, SetupFixed, SetupHost, SetupHostKey, SetupLimited, SetupMethod, SetupPick, SetupPicks, SetupRepositories, SetupSection, SetupSource, SetupStage, SetupStatus, SetupStepState, SetupSteps, SetupTimeline, SetupWay, SetupWays, SetupZone, SkillReviewModel, SkillSheet, SkillTileModel, Storage, StorageFigure, TOOL_ROLES, TaskFolderPlace, TaskFolders, ToolAgentView, ToolFileView, ToolHereState, ToolProjectView, ToolRoleId, ToolSyncChange, ToolSyncModel, TrackerBinding, TrackerChoice, UpdatingWorker, UpstreamOffer, WORKER_UPDATE_COMMAND, WorkerCodeView, WorkerReachTried, WorkerReachView, WorkerReachWay, WorkerSetupView, WorkerSignInView, WorkerUpdateView, accountsText, fleetUpdate, newProjectDefaultsText, reachOf, repositoryFilesWords, serverSheetText, serverTilesText, serverWaits, skillSheetText, skillTilesText, taskFoldersText, toolWordsText, upstreamOfferText, workerUpdateText
- **thread** (144): Allowed, AltharLine, Arrived, ArtifactDrawing, ArtifactHead, ArtifactHeadArtifact, ArtifactPicture, Aside, AsideMoves, AsidePill, CanvasKind, CanvasLine, CanvasPagePlace, CanvasPanel, CanvasPanelComment, CanvasPicture, CanvasRef, Checked, CheckoutAsk, ClearChatDialog, ClearKind, ClearedLine, CodeBlock, CodeMode, CodePanel, CodePeek, CodeShell, CodeWhere, ComputerAnswer, ComputerAsk, ComputerLatest, ComputerUse, DiffLine, DocPanel, DocRef, EvidencePiece, FailedLogs, FileArtifact, FoundCode, Gallery, GalleryShot, ImageRef, Interrupted, Lightbox, Markdown, McpAct, McpServer, MergeLine, MessageAttachment, ModelMove, NotBroughtIn, NoteDetails, Permission, PermissionAnswer, PermissionAnswers, PermissionFocus, PermissionRequest, Permissions, PictureSaved, Plan, PushRequest, Question, QuestionAnswer, QuestionPart, RateLimit, RateLimitOption, Reasoning, Relayed, ReviewDraft, ReviewLine, ReviewOffer, Reviewer, Round, RunCard, RunCardProps, RunConsole, RunOutput, SaveToRepo, SelectedWords, Shots, ShownFile, SmallChange, SmallChangeChecks, SmallChangeReview, SmallChangeReviewWhen, Snippet, StartedTask, StartedTone, StepGraph, StepGraphLane, StepGraphRound, StepGraphStep, Stuck, StuckAttempt, StuckWay, SubAgents, SystemLine, SystemLineDetail, SystemLineRow, SystemLineRows, TablePanel, TableRef, TableWay, TaskFace, Terminal, Thinking, Thread, ThreadDivider, ThreadMeasure, ThreadShell, ThreadShellProvider, ThreadSkeleton, Tool, Turn, UndoTurnDialog, VirtualBlocks, WebFetch, WebSearch, WorkLine, WorkNote, WorkNow, WorkSaid, WorkShots, WorkStep, Workbench, WorkedFor, You, codeKey, computerUseText, firstMode, glyphOf, headingOf, isMarkdown, isMarkdownPath, isWritten, lineToOpen, logLines, markOf, modesOf, nextWay, oneLine, panelMode, shotName, useThreadShell
- **screens** (75): AccountCard, AccountDoor, AccountDoorStep, ApiVersionMismatch, ArtifactRow, Artifacts, ArtifactsFilter, ArtifactsLayout, AskKind, AskPlace, AutomationLimit, AutomationPage, AutomationTile, AutomationTone, AutomationTrigger, Automations, ChatBarProject, ComingNext, CommandPlace, DataNotMoved, DeleteAccount, DeleteAccountDialog, DeletingStage, DeletionBanner, FeatureArtKey, FollowLink, Home, HomeEvent, HomeNeed, HomeOpenChat, HomeRun, Launch, NewProject, NewProjectFinding, NewProjectFolder, NewProjectFound, NewProjectSuggestion, OpenFailed, PICTURE_TYPES, ProfileHead, ProfileInUse, ProfileProblems, ProjectRepositories, ProjectTaskRules, RoadmapItem, RoadmapPictureKey, SignInCode, SignInHero, SignInWay, SignInWays, SignedInPlace, SignedInPlaces, UpdateWorkspace, Welcome, WelcomeNeed, WelcomeStep, WhatsNew, WhatsNewFeature, WorkspaceDoor, WorkspaceProject, WorkspaceUpdateOffer, WorkspaceUpdateRun, WorkspaceWelcome, WorkspaceWelcomeProps, YourWorkers, accountDoorText, compareVersions, firstSentence, named, olderLine, projectRulesText, repositoryFolder, welcomeText, workspaceWelcomeText, yourAccountText
- **chrome** (74): AbandonTask, AddWay, AttachPullRequest, BackCrumb, BranchChoice, ChromeButton, LinkProject, LinkRefusal, LinkRefused, LoadAgents, LoadGlance, LoadMeter, LoadMeterText, LoadRow, LoadWorker, MoveTaskDialog, Offline, Pane, PartKind, PartLines, PartShots, PlanAccount, PlanAgent, PlanGauge, PlanWindow, ProjectHeader, ProjectPart, ProjectTab, ProjectTabs, QuitWork, ReachLine, ReachPhrase, RemoveProject, ReportDraft, ReportItem, ReportProblem, RunButton, RunMark, RunPhase, RunPlace, RunPlacePicker, RunRepository, RunTarget, RunTargetRun, RunWords, SearchDialog, SignInEnds, StatusDrawer, StatusItem, StatusLine, TaskConflicts, TaskHeader, TaskHeaderStep, TaskMenu, TaskPartModel, TaskParts, TaskWaitedBy, TitleBar, TitleBarWindow, UpdateKind, UpdateReady, UpdateReadyProps, UpdateRow, Updates, WindowControls, WorkNeed, WorkerState, WorktreeBody, choiceKey, fewerOf, freesUpWords, heldBackWords, runButtonText, updateReadyText
- **foundations** (68): AllowedBy, AttachmentKind, AutomationRunState, BlockerStands, BoardLane, Brand, BrandMark, CanState, ChangeState, ChangeTarget, CheckState, CommandMatch, ComputerPhase, Decision, Delivery, DictationSetup, DiffLineKind, EdgeSpot, EvidenceKind, GraphNodeState, HalftoneMark, HostReach, Icon, IconName, IssueChangesState, IssueDraftState, IssuePriority, IssueStatus, Lab, LimitPolicy, Logo, MemoryPressure, Outcome, Outside, PermissionPolicy, PermissionScope, PlanState, ProjectInk, ProjectMark, PushBlocked, PushState, ReviewDraftState, ReviewVerdict, Room, RuleKind, RulePlace, RuntimeState, ShipFar, ShipStop, SignInWay, TaskEnd, TaskKind, TaskStatus, ToolKind, ToolState, TrackStep, Verdict, Wait, WorksIn, chord, commandDown, keys, labBrand, modKey, permissionPolicyText, primaryDown, taskStatusText, unreachable
- **primitives** (54): ActionButton, AskCard, BranchSelect, Button, Caret, ChangeCheck, Choices, Code, CopyButton, Dialog, Disclosure, DisclosureTrigger, Field, FieldArea, Fold, FormRow, Heading, HeadingLevel, HoverCardProvider, IconButton, Kbd, LinkButton, LiveDot, Menu, MenuCheckboxItem, MenuGroup, MenuItem, MenuSeparator, MergeButton, MergeStanding, Model, ModelInfo, NextStep, Notice, Path, Popover, Problem, ResizeHandle, Segmented, Select, SelectOption, SidePanel, SidePanelBody, SidePanelTitle, Skeleton, Spinner, SplitButton, Switch, Tooltip, TrackItem, VisuallyHidden, dialogText, mergeButtonText, trackOf
- **composer** (44): AddedBy, Behind, BehindText, BehindWait, CommandOption, CommentChip, CommentFact, Composer, ComposerCommand, ComposerComment, ComposerFile, ComposerHistory, ComposerImage, ComposerPick, ComposerProps, ContextRing, Dictation, DictationPill, DictationPillPhase, DictationState, DictationTray, DictationTrayProps, DictationTrayText, Goal, Heard, ListenSource, MergingBack, MergingPill, MergingRow, ModelBrowser, ModelPick, ModelPickText, ModelRoom, PickSource, Pickers, PlacePick, Running, RunningProcess, RuntimeInfo, asQuote, createComposerHistory, modelBrowserText, putBack, quoteInto
- **board** (29): ArtifactTile, Board, BoardCard, BoardCardProps, BoardColumn, BoardDivider, BoardEmpty, BoardFolds, BoardList, BoardRunsOn, BranchChip, CallCard, ChangeMarkTone, Fact, FactLine, FileChips, Findings, FoldedRow, KeptRow, NO_FOLDS, NextLine, NextRow, PullChip, ScratchShelf, SettleWays, SettledRow, StartedBy, Thumbs, boardCardText
- **coordinator** (23): AsideCard, AsideState, AutomationAsk, AutomationCard, AutomationCardProps, AutomationChoice, AutomationNote, AutomationPick, Issue, IssueChanges, IssueDraft, IssuePart, IssueRef, IssueRefProps, LaunchPhase, LaunchPlace, LaunchStep, PresetOffer, SettingChange, TaskAsk, TaskCard, TaskLaunch, TeamDialog
- **outputs** (23): ChangeReview, ChangeSet, ChangeTrack, ChangeView, ChecksWait, ChecksWaitCheck, CommentExcerpt, FileView, NewComment, NoOutputs, PostScreenshots, PullRequest, ShipButton, ShipRoute, TrackStanding, TrackStop, UsageCard, UsageLine, ViewedComment, ViewedFinding, WhatItMade, lineCommentsText, worstFirst
- **home** (12): ChatList, ChatListItem, EdgeSheet, EdgeWork, ISLAND_HOVER, Ideas, Island, IslandSaying, NeedLine, NotchSize, OtherWorkspaces, ProjectRef
- **files** (8): FileFormat, FilePanel, FileViewer, ViewedFile, filePanelText, formatOf, isShownFormat, nameOf
- **lib** (8): ListMotion, MOTION, SCALE, bringItemIntoView, commandGlance, inOrder, reducedMotion, useTypedTitle
- **browser** (6): CommentBox, PageEmpty, PageFrame, PageLine, PagePanel, PageViewportOption
- **dock** (4): AcceptPeek, Dock, PeekStep, WorkPeek
- **terminal** (2): TerminalSession, TerminalView
- **device** (1): device

Total distinct names: **770**. `@althar/ui/styles.css` (the kit's tokens and type) is imported by `main.tsx` and `edge.tsx`.

## Appendix B. Every API call the renderer makes, by folder that makes it

| Call | Kind | Folders |
|---|---|---|
| `abandonTask` | command | features/board, features/canvases, features/project, features/task |
| `addAccount` | command | features/accounts |
| `addParentRemote` | command | features/repositories |
| `addRepositories` | command | features/repositories |
| `addServer` | command | features/settings |
| `addWorker` | command | features/settings |
| `answer` | command | features/board, features/edge, features/finder, features/task |
| `answerCheckout` | command | features/task |
| `answerQuestion` | command | features/canvases, shared/conversation |
| `answerSettingChange` | command | shared/thread |
| `answerStuck` | command | features/board, features/task |
| `answerTaskAsk` | command | features/project |
| `applyIssueChanges` | command | shared/conversation |
| `applyPreset` | command | features/project |
| `approveSkill` | command | features/settings |
| `attachPullRequest` | command | features/task |
| `attachTerminal` | stream | features/foot |
| `bringIn` | command | features/elsewhere |
| `cancelAccountSignIn` | command | features/accounts |
| `cancelCloudDeletion` | command | features/settings |
| `cancelCloudSignIn` | command | shared/account |
| `cancelSignIn` | command | features/connections |
| `cancelWorkerUpdate` | command | shared/computers |
| `changeAutomation` | command | features/automations |
| `changeCloudProfile` | command | shared/account |
| `changeIssueDraft` | command | shared/conversation |
| `changePlan` | command | features/project, features/team |
| `changeReviewDraft` | command | features/task |
| `changeTeam` | command | features/team |
| `checkAcpConnection` | command | features/settings |
| `checkConnection` | call | features/connections, features/project |
| `checkServers` | command | features/settings |
| `checkSetup` | command | features/settings |
| `checkSkillUpdates` | call | features/settings |
| `cleanUpFolders` | command | features/settings |
| `clearBackground` | command | features/task |
| `clearLaunch` | command | features/foot, shared/conversation |
| `clearView` | command | features/project |
| `cloneRepository` | command | features/newProject, features/repositories |
| `closePullRequest` | command | features/board, features/task |
| `closeTerminal` | command | features/foot |
| `compactContext` | command | shared/conversation |
| `confirmCloudIdentity` | command | shared/account |
| `connectCli` | command | features/connections |
| `connectToken` | command | features/connections |
| `countTableRows` | call | data |
| `createBranch` | command | features/project, shared/repositories |
| `createPairingCode` | call | features/phones |
| `createWorkerCode` | call | features/settings |
| `declinePresetOffer` | command | features/project |
| `declineReview` | command | features/team |
| `deleteAutomation` | command | features/automations |
| `deleteCanvas` | command | features/canvases |
| `discardIssueChanges` | command | shared/conversation |
| `discardIssueDraft` | command | shared/conversation |
| `discardReviewDraft` | command | features/task |
| `disconnect` | command | features/connections |
| `dismissSignInEnding` | command | features/usage |
| `dropChange` | command | features/task |
| `dropMove` | command | features/task |
| `dropProjectNote` | command | features/projectSettings |
| `dropRunnable` | command | features/runs |
| `editPreset` | command | features/settings |
| `editProjectNote` | command | features/projectSettings |
| `endCloudPlace` | command | shared/account |
| `fileIssueDraft` | command | features/task, shared/conversation |
| `findAccounts` | call | features/accounts |
| `findCode` | call | shared/code |
| `findProjects` | call | features/tabs |
| `findServer` | call | features/connections |
| `findSkills` | call | features/settings |
| `findWorkspaceFolders` | call | data, features/newProject |
| `fixAfterMerge` | command | features/board, features/task |
| `fixWithCoordinator` | command | features/board, features/task |
| `forgetConversation` | command | features/project |
| `getAccountSignIn` | call | features/accounts |
| `getAgentCatalog` | call | features/settings |
| `getAgentTools` | call | data |
| `getArtifactsPlace` | call | data |
| `getAutomation` | call | data |
| `getAutomations` | call | data |
| `getCanvas` | call | data |
| `getCloudAccount` | call | data |
| `getCloudPlaces` | call | data |
| `getCloudSignIn` | call | shared/account |
| `getCloudSignInWays` | call | data |
| `getConnectGuide` | call | features/connections |
| `getCoordinator` | call | data, features/board, features/project |
| `getFileDiff` | call | features/task, shared/code |
| `getHome` | call | data, features/edge |
| `getInstructions` | call | data |
| `getLineComments` | call | features/task |
| `getLoad` | call | features/settings, features/tabs |
| `getMachine` | call | data |
| `getModels` | call | data |
| `getPairingStatus` | call | features/phones |
| `getPhoneAccess` | call | features/phones |
| `getPins` | call | data |
| `getPlaces` | call | shared/computers |
| `getPlanUsage` | call | data, features/usage |
| `getProjectNotes` | call | data |
| `getProjectPulse` | call | data |
| `getProjectRules` | call | data |
| `getProjectTracker` | call | data |
| `getRelayReach` | call | shared/relay |
| `getRepositories` | call | data |
| `getRepositoryScripts` | call | features/runs |
| `getRunnableRefs` | call | features/runs |
| `getSearchDocuments` | call | features/finder |
| `getSearchFiles` | call | features/finder |
| `getServerDetail` | call | data |
| `getSettingChanges` | call | data |
| `getSettings` | call | data |
| `getSignIn` | call | features/connections |
| `getStorageSize` | call | features/settings |
| `getTaskFindings` | call | features/task |
| `getTaskFolders` | call | data |
| `getThread` | call | data, features/board, features/home, features/task |
| `getVocabulary` | call | data |
| `getWorkers` | call | features/updates, shared/computers |
| `grantWorkspaceFolder` | call | features/newProject |
| `handOverHeld` | command | features/task |
| `holdDraft` | command | features/project |
| `holdPlan` | command | features/project, features/task, features/team |
| `installAgent` | command | features/start |
| `interrupt` | command | features/board, features/project, features/task |
| `joinChanges` | command | features/task |
| `keepRunnable` | command | features/runs |
| `keepTaskForLater` | command | features/board, features/task |
| `keepTheModel` | command | features/task |
| `leaveAfterMerge` | command | features/board, features/task |
| `leaveMergeLine` | command | data |
| `leaveOutCommits` | command | features/task |
| `leaveOutRepository` | command | features/repositories |
| `leftHome` | command | data, features/home |
| `lineOldestFirst` | command | features/board |
| `listAgentCommands` | call | data |
| `listArtifactsDrawing` | call | data |
| `listCanvases` | call | data |
| `listClientDevices` | call | features/phones |
| `listConnections` | call | data |
| `listContainers` | call | data |
| `listEditors` | call | shared/code |
| `listHostRepositories` | call | data |
| `listLaunches` | call | features/browser, features/foot |
| `listPresets` | call | features/project, features/settings |
| `listProjectWorkers` | call | shared/computers |
| `listProjects` | call | data |
| `listRepositoryFolders` | call | data |
| `listRepositoryOwners` | call | data |
| `listSkills` | call | data |
| `listTerminals` | call | features/foot |
| `lookElsewhere` | call | features/elsewhere |
| `lookForConflicts` | command | features/projectSettings |
| `makeAutomation` | command | features/automations |
| `makeItAFullTask` | command | features/task |
| `makeRepository` | call | features/newProject |
| `markReady` | command | features/task |
| `markTaskDone` | command | features/board, features/home, features/project, features/task |
| `merge` | command | data, features/finder |
| `mergeHere` | command | features/board, features/task |
| `mergeNote` | command | features/task |
| `mergeWhenGreen` | command | data |
| `moveInLine` | command | features/board, features/task |
| `moveTask` | command | features/task |
| `moveTaskTo` | command | features/task |
| `newRelayKey` | command | shared/relay |
| `openChange` | command | features/board, features/task |
| `openCode` | command | shared/code, shared/files |
| `openInEditor` | command | shared/code |
| `openProject` | command | features/newProject, features/start |
| `openTerminal` | command | features/foot |
| `orderAccounts` | command | features/start |
| `orderRunnables` | command | features/runs |
| `pasteAccountSignInCode` | command | features/accounts |
| `pauseAutomation` | command | features/automations |
| `pickToolWay` | command | features/settings |
| `pinTask` | command | features/home |
| `placeInTask` | call | shared/code |
| `placeOfCode` | call | shared/code |
| `placePlan` | command | features/project |
| `placeRepository` | call | features/newProject |
| `postReviewDraft` | command | features/task |
| `postScreenshots` | command | features/task |
| `preferIssueCards` | command | shared/conversation |
| `prepareFolder` | command | features/newProject, features/repositories, features/start |
| `publishRepository` | command | features/newProject, shared/cards |
| `push` | command | features/board, features/task |
| `pushBranch` | command | features/task |
| `pushFromWorker` | command | features/task |
| `pushHere` | command | features/task |
| `putCloudEndingAside` | command | shared/account |
| `readBackgroundOutput` | call | features/task |
| `readCanvasText` | call | data |
| `readCode` | call | shared/code, shared/thread |
| `readDocument` | call | data |
| `readFolder` | call | features/newProject, features/repositories, features/start, shared/repositories |
| `readHostReach` | call | data |
| `readLaunchOutput` | call | features/foot, shared/cards |
| `readOutput` | call | data, shared/items |
| `readTable` | call | data |
| `refreshTask` | command | features/task |
| `removeAccount` | command | features/accounts, features/start |
| `removeAcpConnection` | command | features/settings |
| `removeCloudPasskey` | command | shared/account |
| `removeCloudPicture` | command | shared/account |
| `removePreset` | command | features/project, features/settings |
| `removeProject` | command | features/home, features/projectSettings |
| `removeServer` | command | features/settings |
| `removeTaskFolder` | command | features/settings, features/task |
| `removeWorker` | command | shared/computers |
| `renameAccount` | command | features/accounts, features/start |
| `renameProject` | command | features/projectSettings |
| `renameTask` | command | features/home, features/project, features/task |
| `reopenTask` | command | features/project, features/task |
| `resetPreset` | command | features/settings |
| `resizeTerminal` | call | features/foot |
| `resolveConflictsNow` | command | features/board, features/task |
| `resumeTask` | command | features/board, features/finder, features/task |
| `revokeConnectionDevice` | command | features/phones |
| `rollBackSkill` | command | features/settings |
| `routeShip` | command | features/task |
| `runAutomationNow` | command | features/automations |
| `runIt` | command | features/task |
| `runProject` | command | features/browser, features/foot, features/project, features/task |
| `saveAcpConnection` | command | features/settings |
| `saveCanvas` | command | features/canvases |
| `savePreset` | command | features/project, features/task |
| `sayPresence` | call | features/tabs |
| `scheduleCloudDeletion` | command | shared/account |
| `searchTasks` | call | data |
| `seeCanvas` | command | features/canvases |
| `seeTask` | command | features/task |
| `send` | command | features/board, features/canvases, features/home, features/project, features/task, shared/conversation, shared/dictation |
| `setAgent` | command | shared/models |
| `setAgentOff` | command | data |
| `setAgentsAtOnce` | command | features/settings |
| `setArtifactsHome` | command | features/projectSettings |
| `setAutomationPostsReviews` | command | features/automations, features/task |
| `setAutomationsPaused` | command | features/automations, features/settings |
| `setCloudPicture` | command | shared/account |
| `setCoAuthor` | command | features/settings |
| `setDefaultEffort` | command | data |
| `setEffort` | command | features/project, shared/models |
| `setFolderWait` | command | features/settings |
| `setInstructions` | command | shared/instructions |
| `setModel` | command | features/project, shared/models |
| `setModelBlocked` | command | data |
| `setNewProjectDefaults` | command | features/settings |
| `setPhoneAccess` | command | features/phones |
| `setPlansAndReviews` | command | features/settings |
| `setPostTeamReviews` | command | features/settings |
| `setProjectInk` | command | features/projectSettings |
| `setProjectRules` | command | features/projectSettings, features/rules, features/settings |
| `setProjectTracker` | command | features/newProject, features/projectSettings |
| `setRelayReach` | command | shared/relay |
| `setRepository` | command | features/projectSettings, features/repositories, shared/repositories |
| `setReviewAfterMerge` | command | features/task |
| `setReviewSeal` | command | features/settings |
| `setReviewSealStyle` | command | features/settings |
| `setRunOutside` | command | features/settings |
| `setSendMidTurn` | command | features/settings |
| `setShipRoute` | command | features/settings |
| `setTaskAllowEverything` | command | features/task |
| `setTaskIssuePart` | command | features/task |
| `setTaskResolveConflicts` | command | features/task |
| `setThreadGoal` | command | features/task |
| `setToolInProject` | command | features/settings |
| `setToolKeptOut` | command | features/settings |
| `setToolRoles` | command | features/settings |
| `setToolSync` | command | features/settings |
| `setWorkerAgentsAtOnce` | command | shared/computers |
| `setWorkerProjects` | command | shared/computers |
| `settledWithOnePress` | command | features/board |
| `shapeTask` | command | features/task |
| `shelveTask` | command | features/project, features/task |
| `ship` | command | features/board, features/task |
| `showEarlier` | command | features/project |
| `signInAccount` | command | features/accounts |
| `signInToolServer` | command | features/settings |
| `signOutAccount` | command | features/start |
| `signOutOfCloud` | command | shared/account |
| `skipReview` | command | features/task |
| `stageSkill` | call | features/settings |
| `startAccountSignIn` | command | features/accounts |
| `startAnyway` | command | features/board, features/task |
| `startCloudSignIn` | command | shared/account |
| `startPlan` | command | features/project, features/task, features/team |
| `startSession` | command | features/board, features/project, features/task, shared/conversation |
| `startSignIn` | command | features/connections |
| `startTask` | command | features/canvases, features/home, features/project |
| `status` | call | data |
| `stopBackground` | command | features/project, features/task |
| `stopHelper` | command | features/task |
| `stopLaunch` | command | features/foot, shared/conversation |
| `stopListening` | command | features/task |
| `stopRunning` | command | features/task |
| `stopSavingCanvas` | command | features/canvases |
| `stopTask` | command | features/finder, features/task |
| `stopWaiting` | command | features/project, features/task |
| `switchAgent` | command | features/project, shared/conversation, shared/models |
| `takeBack` | command | shared/conversation |
| `trustBot` | command | features/task |
| `tryAgain` | command | shared/conversation |
| `tunePreset` | command | features/settings |
| `turnOnAutomation` | command | features/automations |
| `undoAutomationChange` | command | features/automations |
| `undoClearView` | command | features/project |
| `undoSettingChange` | command | shared/thread |
| `undoTheModelMove` | command | features/task |
| `undoToolSync` | command | features/settings |
| `undoTurn` | command | features/task |
| `uninstallSkill` | command | features/settings |
| `unlinkCloudProvider` | command | shared/account |
| `updateWorker` | command | shared/computers |
| `watchLive` | stream | data |
| `workToward` | command | features/task |
| `writeTerminal` | call | features/foot |

## Appendix C. The 34 RPCs the renderer does not call by name

`CloseLaunchPreviewSocket`, `CreateTask`, `GetBoard`, `GetCollections`, `GetConnectionInfo`, `GetMissedReports`, `GetModelRooms`, `GetOlderSettled`, `GetThreadItem`, `GetThreadItems`, `IssueDevicePairing`, `ListIssues`, `ListTasks`, `OpenLaunchPreviewSocket`, `PrepareWorkerSnapshot`, `ReadCanvasPiece`, `ReadFilePiece`, `ReadLaunchPreview`, `ReadLaunchPreviewSocket`, `ReadPicture`, `ReadWorkerFile`, `ReadWorkerSnapshotChunk`, `RegisterClientDevice`, `ReleaseWorkerSnapshot`, `ReplacePullRequest`, `ReportUnreached`, `RevokeClientDevice`, `SetProjectAccounts`, `SetUsageLimit`, `StopSession`, `Watch`, `WatchAttention`, `WatchFrom`, `WriteLaunchPreviewSocket`

Of these, `GetCollections` and `WatchFrom` are not in the list because they are reached: the store calls them through `client.workspace` (written method), and `GetConnectionInfo` is called raw in `connect`. The rest are made by other clients (CLI, phone, main process, workers) or by main for the window (`ReadFilePiece`, `ReadCanvasPiece`, `ReadPicture` serve the `althar-file://` and `althar-picture://` schemes; launch previews go through main).

## Appendix D. Every renderer file with its line count

`wc -l`-style counts (newlines). Grouped by folder.

```
(root)/  (5 ts/tsx, 359 lines; 2 css, 27 lines)
     14  app.css
     13  edge.css
     18  edge.html
     68  edge.tsx
      8  global.d.ts
     18  index.html
    168  main.tsx
     60  root.tsx
     55  router.tsx
data/  (16 ts/tsx, 3573 lines; 0 css, 0 lines)
    537  data/Services.tsx
     47  data/agentRenames.ts
    102  data/boards.ts
     24  data/checkedWatch.ts
    558  data/client.ts
    429  data/feed.ts
     27  data/goneAtOnce.ts
    130  data/intent.ts
    343  data/merges.ts
    266  data/models.ts
    103  data/open.ts
     55  data/press.ts
    364  data/reads.ts
    308  data/synced.ts
    160  data/whenGreen.ts
    120  data/workspaceConnection.ts
features/accounts/  (3 ts/tsx, 695 lines; 0 css, 0 lines)
    188  features/accounts/AgentAccounts.tsx
     64  features/accounts/useAccountRemoval.ts
    443  features/accounts/useAccountSignIn.ts
features/automations/  (6 ts/tsx, 1657 lines; 1 css, 22 lines)
    175  features/automations/AutomationCardOf.tsx
    183  features/automations/AutomationInThread.tsx
     22  features/automations/Automations.module.css
    456  features/automations/AutomationsView.tsx
     19  features/automations/lead.ts
    338  features/automations/useAutomations.ts
    486  features/automations/words.ts
features/board/  (11 ts/tsx, 3319 lines; 1 css, 37 lines)
     37  features/board/Board.module.css
   1846  features/board/BoardView.tsx
    283  features/board/DockView.tsx
     63  features/board/arrived.ts
     90  features/board/folds.ts
    229  features/board/lanes.ts
     88  features/board/needs.ts
     46  features/board/runningOrder.ts
     93  features/board/started.ts
    143  features/board/useBoard.ts
     29  features/board/useClosePullRequests.ts
    409  features/board/useWorkActions.ts
features/browser/  (5 ts/tsx, 1171 lines; 1 css, 24 lines)
     24  features/browser/PageTab.module.css
    528  features/browser/PageView.tsx
     64  features/browser/cover.ts
    215  features/browser/opener.ts
    287  features/browser/pages.ts
     77  features/browser/route.tsx
features/canvases/  (12 ts/tsx, 2199 lines; 3 css, 125 lines)
    103  features/canvases/ArtifactInThread.tsx
    178  features/canvases/ArtifactOnBoard.tsx
    107  features/canvases/ArtifactRoom.module.css
    443  features/canvases/ArtifactRoom.tsx
    209  features/canvases/ArtifactsView.tsx
    720  features/canvases/CanvasHost.tsx
     14  features/canvases/DownloadCanvas.module.css
    118  features/canvases/DownloadCanvas.tsx
      4  features/canvases/SaveCanvas.module.css
    147  features/canvases/SaveCanvas.tsx
     37  features/canvases/arrivals.ts
    141  features/canvases/boards.ts
     31  features/canvases/draftVersions.ts
     29  features/canvases/opening.ts
     43  features/canvases/seen.ts
features/connections/  (8 ts/tsx, 2602 lines; 1 css, 103 lines)
    251  features/connections/CodeHostsSection.tsx
    130  features/connections/ConnectDialog.tsx
   1084  features/connections/ConnectFlow.tsx
     44  features/connections/ConnectPanel.tsx
    103  features/connections/Connections.module.css
    168  features/connections/ConnectionsView.tsx
    690  features/connections/useConnect.ts
     54  features/connections/useConnections.ts
    181  features/connections/ways.ts
features/edge/  (2 ts/tsx, 318 lines; 1 css, 6 lines)
      6  features/edge/Edge.module.css
    175  features/edge/EdgeView.tsx
    143  features/edge/useEdge.ts
features/elsewhere/  (5 ts/tsx, 461 lines; 0 css, 0 lines)
     48  features/elsewhere/NotBroughtInOf.tsx
     45  features/elsewhere/UnsentBringIn.tsx
    149  features/elsewhere/tiles.tsx
    110  features/elsewhere/unsent.ts
    109  features/elsewhere/useElsewhere.ts
features/featureFlags/  (1 ts/tsx, 78 lines; 0 css, 0 lines)
     78  features/featureFlags/FeatureFlagsMenu.tsx
features/finder/  (13 ts/tsx, 2690 lines; 3 css, 396 lines)
    301  features/finder/FinderView.tsx
    659  features/finder/OneBox.tsx
    359  features/finder/Parts.tsx
     37  features/finder/SearchNotice.tsx
     54  features/finder/catalog.ts
    262  features/finder/entries.ts
     80  features/finder/held.ts
    190  features/finder/match.ts
    268  features/finder/model.ts
      3  features/finder/morph.css
    345  features/finder/morph.ts
    161  features/finder/one.module.css
     19  features/finder/rank.worker.ts
     31  features/finder/revealSearch.ts
    232  features/finder/search.module.css
     85  features/finder/useRanked.ts
features/foot/  (3 ts/tsx, 758 lines; 1 css, 41 lines)
     41  features/foot/Foot.module.css
    365  features/foot/Foot.tsx
     44  features/foot/shown.ts
    349  features/foot/store.ts
features/home/  (12 ts/tsx, 1873 lines; 1 css, 25 lines)
     62  features/home/ChatOpen.tsx
     25  features/home/Home.module.css
     67  features/home/HomeAsk.tsx
     33  features/home/HomeScreen.tsx
    451  features/home/HomeView.tsx
     48  features/home/asked.ts
    118  features/home/glance.ts
     32  features/home/handOff.ts
     17  features/home/ideas.ts
    471  features/home/needs.tsx
     98  features/home/useAsk.ts
    387  features/home/useChats.ts
     89  features/home/useHome.ts
features/newProject/  (6 ts/tsx, 2265 lines; 1 css, 97 lines)
     97  features/newProject/NewProject.module.css
    270  features/newProject/NewProjectView.tsx
    448  features/newProject/SetupSide.tsx
    780  features/newProject/draft.ts
     31  features/newProject/route.tsx
    293  features/newProject/useNewProject.ts
    443  features/newProject/useSetup.ts
features/news/  (5 ts/tsx, 472 lines; 1 css, 34 lines)
     34  features/news/AltharPage.module.css
    116  features/news/AltharPage.tsx
    159  features/news/notes.ts
     31  features/news/route.tsx
     88  features/news/store.ts
     78  features/news/useNews.ts
features/phones/  (2 ts/tsx, 300 lines; 1 css, 24 lines)
     24  features/phones/Phones.module.css
     64  features/phones/PhonesDialog.tsx
    236  features/phones/usePairing.ts
features/project/  (16 ts/tsx, 4496 lines; 4 css, 218 lines)
     51  features/project/Asides.module.css
    694  features/project/Asides.tsx
      5  features/project/Card.module.css
    682  features/project/Card.tsx
    234  features/project/DraftingCard.tsx
    238  features/project/FirstConnectionsView.tsx
    159  features/project/Project.module.css
     85  features/project/ProjectScreen.tsx
   1359  features/project/ProjectView.tsx
      3  features/project/TaskAskOf.module.css
     66  features/project/TaskAskOf.tsx
     15  features/project/asked.ts
     70  features/project/clearChat.tsx
    298  features/project/front.ts
     50  features/project/hiddenCards.ts
     39  features/project/rooms.ts
     34  features/project/route.tsx
    160  features/project/runsOn.ts
     26  features/project/search.ts
    446  features/project/useProject.ts
features/projectSettings/  (12 ts/tsx, 2231 lines; 4 css, 113 lines)
    114  features/projectSettings/ArtifactsGroup.tsx
    261  features/projectSettings/CodeSection.tsx
     16  features/projectSettings/GeneralSection.module.css
     94  features/projectSettings/GeneralSection.tsx
     36  features/projectSettings/NotesSection.tsx
     20  features/projectSettings/ProjectSettings.module.css
    246  features/projectSettings/ProjectSettingsPage.tsx
     37  features/projectSettings/RunningSection.module.css
    243  features/projectSettings/RunningSection.tsx
     40  features/projectSettings/TasksSection.module.css
    525  features/projectSettings/TasksSection.tsx
     47  features/projectSettings/sections.ts
     58  features/projectSettings/standing.ts
    376  features/projectSettings/useProjectSettings.ts
    126  features/projectSettings/useProjectTracker.ts
    105  features/projectSettings/useSetups.ts
features/quit/  (1 ts/tsx, 35 lines; 0 css, 0 lines)
     35  features/quit/QuitDialog.tsx
features/report/  (3 ts/tsx, 243 lines; 0 css, 0 lines)
     46  features/report/ReportDialog.tsx
     90  features/report/reportWords.ts
    107  features/report/useReport.ts
features/repositories/  (5 ts/tsx, 836 lines; 2 css, 35 lines)
    139  features/repositories/CloneInto.tsx
     66  features/repositories/ForkOffer.tsx
      4  features/repositories/Repositories.module.css
    164  features/repositories/Repositories.tsx
     31  features/repositories/RepositoryPage.module.css
    238  features/repositories/RepositoryPage.tsx
    229  features/repositories/useRepositories.ts
features/rules/  (6 ts/tsx, 1481 lines; 3 css, 467 lines)
    213  features/rules/CommandComposer.module.css
    200  features/rules/CommandComposer.tsx
     36  features/rules/Rules.module.css
    549  features/rules/RulesSection.tsx
    218  features/rules/SandboxList.module.css
    156  features/rules/SandboxList.tsx
    142  features/rules/ruleLists.ts
    267  features/rules/sandboxGroups.ts
    167  features/rules/useRules.ts
features/runs/  (2 ts/tsx, 924 lines; 0 css, 0 lines)
    783  features/runs/Runs.tsx
    141  features/runs/useRuns.ts
features/settings/  (54 ts/tsx, 7238 lines; 6 css, 409 lines)
    129  features/settings/QuickCards.tsx
    123  features/settings/QuickSettings.tsx
    770  features/settings/SettingsPage.tsx
     95  features/settings/about/AboutSection.tsx
     54  features/settings/account/AccountDeletionBanner.tsx
     23  features/settings/account/AccountSection.module.css
    226  features/settings/account/AccountSection.tsx
     29  features/settings/account/YourAccountCard.tsx
    138  features/settings/agents/AgentCatalogSection.tsx
     46  features/settings/agents/AgentsSection.module.css
    255  features/settings/agents/AgentsSection.tsx
    125  features/settings/agents/AgentsToInstall.tsx
    238  features/settings/agents/FromThisComputer.tsx
     27  features/settings/agents/ModelsView.tsx
    217  features/settings/agents/SameEverywhere.tsx
    152  features/settings/agents/ToolItem.tsx
    145  features/settings/agents/ToolSections.module.css
    566  features/settings/agents/ToolSections.tsx
    124  features/settings/agents/tools.ts
    158  features/settings/agents/useAgentTools.ts
    196  features/settings/agents/useSkills.ts
     39  features/settings/appearance/AppearanceSection.module.css
    189  features/settings/appearance/AppearanceSection.tsx
     93  features/settings/appearance/EdgePicture.tsx
     75  features/settings/appearance/useAppIcon.ts
     29  features/settings/appearance/useEdgeGlance.ts
     86  features/settings/appearance/useEdgePlace.ts
    371  features/settings/computer/ComputersSection.tsx
     22  features/settings/computer/WorkspaceSettings.tsx
    613  features/settings/computer/useAddWorker.ts
     88  features/settings/computer/useAgentsAtOnce.ts
     38  features/settings/computer/useAwakeRefused.ts
    132  features/settings/computer/useDictationSettings.ts
    147  features/settings/computer/useStorage.ts
    111  features/settings/computer/useTaskFolderPlace.ts
    156  features/settings/computer/useTaskFolders.ts
     41  features/settings/editor/BrowserSection.tsx
     48  features/settings/editor/EditorSection.tsx
     82  features/settings/notifications/useNotificationPermission.ts
     86  features/settings/route.tsx
     21  features/settings/setting/ChangedBy.module.css
     72  features/settings/setting/ChangedBy.tsx
    135  features/settings/setting/Settings.module.css
     31  features/settings/setting/open.ts
     94  features/settings/setting/sections.ts
     42  features/settings/setting/text.ts
     52  features/settings/setting/useSetting.ts
     28  features/settings/setting/workspace.ts
    339  features/settings/tasks/PresetsSection.tsx
     97  features/settings/tasks/TasksSection.tsx
     37  features/settings/tasks/useAutomationsPaused.ts
     36  features/settings/tasks/useCoAuthor.ts
    106  features/settings/tasks/useDifferingProjects.ts
     40  features/settings/tasks/useNewProjectDefaults.ts
     41  features/settings/tasks/usePlansAndReviews.ts
     39  features/settings/tasks/usePostTeamReviews.ts
     47  features/settings/tasks/useReviewSeal.ts
     38  features/settings/tasks/useRunOutside.ts
     33  features/settings/tasks/useSendMidTurn.ts
     37  features/settings/tasks/useShipRoute.ts
features/start/  (6 ts/tsx, 1442 lines; 1 css, 43 lines)
     43  features/start/Start.module.css
    591  features/start/StartView.tsx
     96  features/start/route.tsx
    238  features/start/useFirstProject.ts
    237  features/start/useStart.ts
    203  features/start/useWorkspaceWelcome.ts
     77  features/start/welcome.ts
features/tabs/  (11 ts/tsx, 1625 lines; 1 css, 10 lines)
     51  features/tabs/KeptScreens.tsx
     18  features/tabs/LinkDrafts.tsx
     10  features/tabs/Tabs.module.css
    374  features/tabs/TabsFrame.tsx
    146  features/tabs/kept.ts
     54  features/tabs/presence.ts
    160  features/tabs/store.ts
    143  features/tabs/tabs.ts
    135  features/tabs/useLinkDrafts.ts
    189  features/tabs/useLoad.ts
    267  features/tabs/useTabs.ts
     88  features/tabs/warm.ts
features/task/  (36 ts/tsx, 9752 lines; 6 css, 285 lines)
     56  features/task/Failure.tsx
    985  features/task/Outputs.tsx
    190  features/task/Task.module.css
     52  features/task/TaskAside.tsx
     77  features/task/TaskScreen.tsx
   2522  features/task/TaskView.tsx
    207  features/task/calls/LimitCall.tsx
     53  features/task/calls/MovePick.tsx
    141  features/task/calls/PermissionCall.tsx
    384  features/task/calls/StuckCall.tsx
     18  features/task/chosenFaces.ts
     44  features/task/graph/GraphFace.module.css
    165  features/task/graph/GraphFace.tsx
    330  features/task/graph/graph.ts
    117  features/task/origin.ts
    148  features/task/outputs/NoOutputsView.tsx
     72  features/task/outputs/ScreenshotsOnPullRequest.tsx
    101  features/task/outputs/ShipControl.tsx
     26  features/task/outputs/actions.ts
     79  features/task/outputs/mergeWait.ts
    182  features/task/outputs/useChanges.ts
    130  features/task/outputs/useLineComments.ts
     11  features/task/parts.module.css
    612  features/task/parts.tsx
     94  features/task/route.tsx
     51  features/task/thread/BackgroundOutput.tsx
    147  features/task/thread/ComputerUse.tsx
      3  features/task/thread/FastLaneOf.module.css
     30  features/task/thread/HelperWork.module.css
     60  features/task/thread/HelperWork.tsx
     56  features/task/thread/ModelMoveOf.tsx
    106  features/task/thread/Reports.tsx
    156  features/task/thread/ReviewCard.tsx
    316  features/task/thread/SmallChangeOf.tsx
    143  features/task/thread/Started.tsx
      7  features/task/thread/TaskThread.module.css
    661  features/task/thread/TaskThread.tsx
     88  features/task/thread/behind.ts
     55  features/task/thread/reveal.ts
     64  features/task/thread/reviewOutcomes.ts
    120  features/task/thread/useTurnUndo.tsx
   1178  features/task/useTask.ts
features/team/  (2 ts/tsx, 414 lines; 0 css, 0 lines)
     62  features/team/ReviewOfferOf.tsx
    352  features/team/Team.tsx
features/update/  (3 ts/tsx, 77 lines; 0 css, 0 lines)
     29  features/update/ApiVersionMismatchView.tsx
     14  features/update/ProfileInUseView.tsx
     34  features/update/UpdateStoppedView.tsx
features/updates/  (3 ts/tsx, 371 lines; 0 css, 0 lines)
    116  features/updates/BarUpdates.tsx
     63  features/updates/hidden.ts
    192  features/updates/rows.ts
features/usage/  (4 ts/tsx, 448 lines; 0 css, 0 lines)
     49  features/usage/PlanBar.tsx
     57  features/usage/SignInEnding.tsx
    309  features/usage/plan.ts
     33  features/usage/usePlan.ts
features/workspaces/  (17 ts/tsx, 4087 lines; 5 css, 1234 lines)
    389  features/workspaces/Connect.module.css
    517  features/workspaces/ConnectWorkspace.tsx
    121  features/workspaces/Distros.tsx
    399  features/workspaces/Drawing.tsx
    187  features/workspaces/EditConnection.tsx
    303  features/workspaces/ManageWorkspaces.module.css
    593  features/workspaces/ManageWorkspaces.tsx
    101  features/workspaces/SetUp.module.css
    651  features/workspaces/SetUp.tsx
     56  features/workspaces/WorkspaceBehind.tsx
    414  features/workspaces/WorkspaceConnections.tsx
    118  features/workspaces/WorkspaceHolds.tsx
     69  features/workspaces/WorkspaceOpening.tsx
     58  features/workspaces/WorkspaceReport.tsx
    404  features/workspaces/Workspaces.module.css
     37  features/workspaces/WslFolderOffer.module.css
    182  features/workspaces/WslFolderOffer.tsx
     40  features/workspaces/experimental.tsx
    215  features/workspaces/useFlow.tsx
    252  features/workspaces/useWorkspaces.ts
    166  features/workspaces/useWsl.ts
     49  features/workspaces/windowWorkspace.ts
shared/account/  (3 ts/tsx, 683 lines; 0 css, 0 lines)
     44  shared/account/SignedOutLine.tsx
    460  shared/account/useCloudAccount.ts
    179  shared/account/useCloudSignIn.ts
shared/calls/  (5 ts/tsx, 367 lines; 0 css, 0 lines)
     36  shared/calls/callCommand.ts
    110  shared/calls/calls.ts
     20  shared/calls/mcpServers.ts
    133  shared/calls/permissions.ts
     68  shared/calls/questions.ts
shared/cards/  (6 ts/tsx, 529 lines; 2 css, 30 lines)
     69  shared/cards/ChangesCard.tsx
     94  shared/cards/DraftCard.tsx
     13  shared/cards/Holders.module.css
     64  shared/cards/Holders.tsx
     57  shared/cards/PushRequestOf.tsx
     17  shared/cards/PutOnHost.module.css
    153  shared/cards/PutOnHost.tsx
     92  shared/cards/RunOf.tsx
shared/code/  (5 ts/tsx, 893 lines; 0 css, 0 lines)
     64  shared/code/FilePicture.tsx
    157  shared/code/OpenIn.tsx
     67  shared/code/bench.ts
    488  shared/code/codeHost.tsx
    117  shared/code/finds.ts
shared/composer/  (10 ts/tsx, 1976 lines; 0 css, 0 lines)
     41  shared/composer/DraftComposer.tsx
    621  shared/composer/comments.ts
    214  shared/composer/composerCommands.ts
     39  shared/composer/draftCrops.ts
    310  shared/composer/drafts.ts
     70  shared/composer/helpMeFix.ts
    119  shared/composer/openCoordinator.ts
    111  shared/composer/planIt.ts
    424  shared/composer/useAttachments.ts
     27  shared/composer/useUnstartedSend.ts
shared/computers/  (7 ts/tsx, 1741 lines; 0 css, 0 lines)
     51  shared/computers/chatPlace.ts
    102  shared/computers/otherWorkspaces.ts
     45  shared/computers/usePlaces.ts
     71  shared/computers/useProjectWorkers.ts
    794  shared/computers/useWorkers.ts
    388  shared/computers/workerReach.ts
    290  shared/computers/workerUpdates.ts
shared/conversation/  (5 ts/tsx, 1300 lines; 0 css, 0 lines)
     30  shared/conversation/QuoteSelected.tsx
    225  shared/conversation/useComposer.ts
    826  shared/conversation/useConversation.ts
    145  shared/conversation/useLead.ts
     74  shared/conversation/usePicks.ts
shared/dictation/  (9 ts/tsx, 1826 lines; 1 css, 28 lines)
     28  shared/dictation/Carried.module.css
    173  shared/dictation/Carried.tsx
     66  shared/dictation/Loose.tsx
    197  shared/dictation/live.ts
    115  shared/dictation/microphones.ts
    169  shared/dictation/recorder.ts
    237  shared/dictation/sessions.ts
     59  shared/dictation/text.ts
    701  shared/dictation/useDictation.ts
    109  shared/dictation/vocabulary.ts
shared/files/  (3 ts/tsx, 132 lines; 0 css, 0 lines)
     40  shared/files/FileBeside.tsx
     42  shared/files/ownApp.ts
     50  shared/files/shown.ts
shared/instructions/  (2 ts/tsx, 154 lines; 0 css, 0 lines)
     63  shared/instructions/InstructionsSection.tsx
     91  shared/instructions/useInstructions.ts
shared/items/  (7 ts/tsx, 1075 lines; 0 css, 0 lines)
     71  shared/items/files.ts
    249  shared/items/handed.ts
     49  shared/items/heard.ts
    193  shared/items/images.ts
    351  shared/items/items.ts
     85  shared/items/useOutputs.ts
     77  shared/items/useStreamed.ts
shared/merges/  (3 ts/tsx, 216 lines; 0 css, 0 lines)
     22  shared/merges/mergeHere.ts
    108  shared/merges/merging.ts
     86  shared/merges/pinnedMerges.tsx
shared/models/  (6 ts/tsx, 1369 lines; 0 css, 0 lines)
    252  shared/models/ModelChoice.tsx
    199  shared/models/agents.ts
     97  shared/models/contextMeter.tsx
     99  shared/models/modelNames.ts
    604  shared/models/models.ts
    118  shared/models/usage.ts
shared/relay/  (2 ts/tsx, 250 lines; 0 css, 0 lines)
    133  shared/relay/RelayPlaces.tsx
    117  shared/relay/useRelay.ts
shared/repositories/  (5 ts/tsx, 602 lines; 0 css, 0 lines)
     23  shared/repositories/found.ts
    309  shared/repositories/hostRepositories.ts
    113  shared/repositories/projectsHere.ts
     98  shared/repositories/remotes.ts
     59  shared/repositories/useWorkToward.ts
shared/tasks/  (16 ts/tsx, 863 lines; 2 css, 47 lines)
     11  shared/tasks/LocalPlace.module.css
     22  shared/tasks/LocalPlace.tsx
     36  shared/tasks/StandInPlace.module.css
     33  shared/tasks/StandInPlace.tsx
     13  shared/tasks/asideTitle.ts
     54  shared/tasks/blockers.ts
     23  shared/tasks/checks.ts
     26  shared/tasks/generated.ts
      8  shared/tasks/local.ts
    124  shared/tasks/outcome.ts
     98  shared/tasks/running.ts
     46  shared/tasks/shipRoute.ts
      8  shared/tasks/shipping.ts
    211  shared/tasks/standing.ts
     89  shared/tasks/steps.ts
     66  shared/tasks/taskStatus.ts
      6  shared/tasks/taskTitle.ts
     36  shared/tasks/useDrafts.ts
shared/thread/  (21 ts/tsx, 4791 lines; 3 css, 89 lines)
     81  shared/thread/CommandOutput.tsx
      7  shared/thread/EarlierTurns.module.css
    120  shared/thread/EarlierTurns.tsx
    166  shared/thread/HandedBack.tsx
     42  shared/thread/LiveBlocks.tsx
     26  shared/thread/MessageMotion.tsx
     24  shared/thread/RuleReceipt.tsx
     53  shared/thread/SettingChangeOf.tsx
    140  shared/thread/TableDocument.tsx
     62  shared/thread/ThreadBlocks.module.css
    957  shared/thread/ThreadBlocks.tsx
    429  shared/thread/ThreadHost.tsx
     70  shared/thread/WayOut.tsx
     88  shared/thread/evidence.ts
     20  shared/thread/lines/Lines.module.css
     82  shared/thread/lines/Lines.tsx
    385  shared/thread/lines/foldLines.ts
     30  shared/thread/noteLinks.tsx
     33  shared/thread/pasted.ts
    631  shared/thread/rounds.ts
      8  shared/thread/signed.tsx
   1258  shared/thread/thread.ts
    110  shared/thread/turnTime.ts
     58  shared/thread/virtual.ts
shared/window/  (20 ts/tsx, 1141 lines; 1 css, 43 lines)
     43  shared/window/Pending.module.css
     75  shared/window/Pending.tsx
     32  shared/window/ReadFailed.tsx
     21  shared/window/SystemAccent.tsx
    199  shared/window/accent.ts
     51  shared/window/appIcons.ts
     15  shared/window/appVersion.ts
     70  shared/window/edge.ts
     27  shared/window/features.ts
    191  shared/window/frames.ts
      9  shared/window/language.ts
     25  shared/window/links.ts
     27  shared/window/loadPeek.ts
     21  shared/window/scheme.ts
     60  shared/window/useKeptWidth.ts
     18  shared/window/useOnline.ts
     58  shared/window/usePreferences.ts
     13  shared/window/useSounds.ts
     82  shared/window/useUpdate.ts
    117  shared/window/useWindowChrome.ts
     30  shared/window/windowErrors.ts
shared/words/  (8 ts/tsx, 403 lines; 0 css, 0 lines)
     11  shared/words/Now.tsx
      7  shared/words/device.ts
      2  shared/words/folders.ts
     13  shared/words/inks.ts
     51  shared/words/presets.ts
     56  shared/words/products.ts
    201  shared/words/time.ts
     62  shared/words/workspaceName.ts
      4  public/scheme.js
```
