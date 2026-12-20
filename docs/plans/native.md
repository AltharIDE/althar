# Native

> **Temporary.** The plan to replace Electron's window and main process with a
> native app built on GPUI, keeping the experience the person has today and
> making it lighter. Delete this file when the last wave ships. Keep the rules
> that lasted in DESIGN.md, the decisions it amends and the native app's own
> ARCHITECTURE.md.

Proposed on 20 December 2026, from a read of main at `ecd9541`: six surveys of
the kit, the window's screens, the main process, the tests, GPUI and the sync
plan, and two spikes that measured GPUI against the real window on the same
thread.

## In short

1. **The window and the main process become one native process**, written in
   Rust on GPUI 0.3 and gpui-base 1.0. The runtime stays TypeScript on Node,
   unchanged, and the native app is a client of the same contract.
2. **Nothing is ported until we can tell that it matches.** The first wave
   builds the checks: the words, the tokens and the contract generated from
   their TypeScript sources and held to golden cases; every one of the kit's
   3,012 stories rendered by both kits and compared by its accessibility tree,
   its boxes and its pixels, in light and dark; the screens compared on one
   live runtime; the end-to-end specs run against both apps through one
   driver; and memory and latency budgets measured on every scenario.
3. **The client is built for where Althar is going.** Every screen reads a
   local store kept current by the workspace's feed, as [the sync
   plan](sync.md) lays out for every client: objects by kind and id, lists
   that know what they hold, pending edits over them, positions per log,
   presence, several workspaces at once. The native app is that plan's
   first client written for it from the start, not a window that reads screens
   one call at a time.
4. **The kit is our own, on gpui-base.** gpui-component's look is fixed to its
   own theme, and its styling reaches only a component's outer box, so it
   can't match Althar. We build the kit on gpui-base (behaviour, accessibility,
   motion, the text engine), and borrow or fork gpui-component's heavy widgets:
   the editor, the diff, markdown, the data table.
5. **GPUI gets what it lacks, upstream where it can.** Transforms on elements
   (the kit grows overlays from 0.96 and presses buttons to 0.97), group
   opacity, rounded clipping of children, multi-stop and radial gradients,
   per-side border colours, backdrop blur; on the platform, a tray, global
   shortcuts, a single instance, deep links off macOS. Each is a patch to our
   pinned GPUI, offered upstream.
6. **The goal is the experience as it is, or better, at a third of the
   memory.** On the same 282-item thread, the real window holds 371 to 416 MB
   across six processes; GPUI with gpui-component holds 132 to 134 MB in one.

## Why

Measured on Linux in software rendering, the runtime left out of both
([the spike](../research/native-spike.md)):

| | Electron window today | GPUI + gpui-component |
|---|---|---|
| A 282-item thread open | 371 MB (renderer 143, main 119, GPU 57, network 25, zygotes 26) | 132 MB |
| After scrolling all of it | 416 MB | 134 MB |
| The read through the API | | the runtime's own time: 50–100 ms a page |

The spike held one conversation; a whole app weighs more. The estimate for
the whole window is 170 to 200 MB, against about 380 today. About 55 MB of the
GPUI figure is the software Vulkan driver, which a real GPU's replaces. None
of it is measured on a Mac yet: that is the first budget run on real hardware.

## What there is to port

| Part | Files | Lines | What it holds |
|---|---:|---:|---|
| The kit, `packages/ui` | 906 components | 135,174 (75,724 TSX, 47,827 CSS) | 16 areas; 3,012 stories, 1,480 of them with a play; 459 transitions, 257 animations, 152 keyframes, 44 Web Animations calls, 32 frame loops; 121 reduced-motion blocks |
| The window, `apps/desktop/src/renderer` | 439 | 80,801 | every screen; 318 API calls; 770 kit names |
| Main, the preload and the other processes | 177 | 33,208 | 163 channels; 7 kinds of window; the runtime's host; speech, computer use and workspace connections |
| Tests that describe the experience | | | 151 e2e specs (243 tests); 351 desktop test files (~4,470 tests); 208 kit test files (~1,705); client-store's 92 |

The surveys are kept beside this plan while it runs (`docs/plans/native/`).

## What stays, what changes, what goes

- **Stays:** the runtime and everything under it; the contract and its wire;
  the fakes and fixtures the tests use (the fake agent, the fake GitHub, the
  fake cloud, seeded stores), which all live in the runtime or on disk; the
  words and the tokens as their sources of truth; the phone.
- **Changes:** the window (React to GPUI); main (Electron to a Rust shell in
  the same process as the window); the window's data layer (TanStack's cache
  and per-feature holds to one store); the kit (React and CSS modules to our
  own kit on gpui-base).
- **Goes:** Electron and a Chromium per window; the preload and its 163
  channels, which become calls inside one process; the one-byte bundle rule
  and the other rules that only served V8 and Chromium.

## Rules: kept, rewritten, dropped

The rules that protect what the person sees all stay. Those that served
Electron, or a shape the app has outgrown, go.

| Rule | Here |
|---|---|
| [The UI is instant](../decisions/foundations.md#the-ui-is-instant), all ten rules | **Kept.** A press changes the window in its frame; held changes stay until a read confirms them; failures come back with a line. In Rust there is one way to press (below), and the frame budget is checked by the native app's own frame log |
| DESIGN.md, Motion: only transform and opacity, enter/exit/move/fast, reduced motion | **Kept**, and checked by the motion samples in the conformance suite |
| Words only from `@althar/words` | **Kept**: the Rust words are generated from it; a literal word in a native view fails its lint |
| Tokens only from `tokens.css` | **Kept**: generated; a colour or a duration written by hand fails review |
| Rule 4: the window predicts with the runtime's own function, in one language ([shape.md](shape.md#where-rust-goes-and-when-it-goes-further)) | **Rewritten.** The window's predictions come from one source, generated into both languages where they are declarative (lifecycles, field edits), and otherwise held to golden cases the TypeScript produces, run against both |
| A window reaches the runtime over a `MessagePort` main hands it | **Rewritten.** The native app starts the runtime itself and gets one `window` connection per window over a pipe it owns, with the same framing as the local socket |
| One-byte bundles, separate builds per process, a preload with no words | **Dropped**: there is no V8 in the window |
| The tray's sheet made when wanted, destroyed after three minutes | **Dropped**: a GPUI window costs little; it is kept |
| Per-feature optimistic holds (`useAsideMoves`, `useGoneAtOnce`, …) | **Rewritten** as one mechanism: pending edits over the store, let go when the change naming their command arrives |
| Lint rules on React (`press-at-once`, `off-the-thread` for the renderer) | **Rewritten** for Rust: a press is a type that can only be made with what it shows (below), and heavy work has its own executor |

## The architecture

```mermaid
flowchart LR
  subgraph App["Althar (one native process)"]
    Shell["Shell<br/>windows, tray, menus, shortcuts,<br/>updates, keychain, notifications"]
    Store["Store<br/>objects, collections, pending edits,<br/>positions, presence; on disk"]
    Screens["Screens<br/>selectors over the store"]
    Kit["Kit on gpui-base<br/>generated tokens and words"]
    Screens --> Kit
    Screens --> Store
    Shell --> Screens
  end
  subgraph Node["Node, started by the shell"]
    Runtime["Runtime<br/>the store's one writer"]
  end
  Shell <-->|"control: seal, folders, pages, computer, state"| Runtime
  Store <-->|"window connection: WatchFrom, commands"| Runtime
  Store <-.->|"later: other workspaces, the cloud's sync service"| Cloud["Workspaces elsewhere"]
  Shell -.->|"on demand"| Helpers["Helpers: web pages and canvases,<br/>speech, computer use"]
```

### Processes

- **One native process** holds the window, the tray, every other window and
  the shell. No GPU, network or zygote processes beside it.
- **The runtime** runs on the Node the app already ships, started by the
  shell. A new host entry (TypeScript, beside `apps/desktop/src/runtime`)
  replaces `process.parentPort` with a framed control channel on a pipe, and
  serves each window's connection with `host.serve(streamPort(…), 'window')`.
  The control messages are the ones main and the runtime say today (sealing,
  folder grants, screenshots, pages, computer use, state, shutdown), typed
  once in the contract so both ends are generated.
- **Helpers start on demand and stop when idle:** speech and computer use stay
  Node helpers as now; remote workspace connections become Rust (the
  transport is the same framing over SSH, WSL or HTTPS); web pages and
  canvases run in a web content helper (below).

### Crates (`apps/native`, a Cargo workspace of its own)

| Crate | What it holds |
|---|---|
| `althar-tokens` | The kit's tokens, generated from `tokens.css` and `dark.css`; easings, springs |
| `althar-words` | Every word, generated from `@althar/words`, functions and plurals included |
| `althar-contract` | Every call's types, generated from `api.schema.json`; the wire; transports (pipe, local socket, SSH, HTTPS) |
| `althar-store` | The client store: a port of `@althar/client-store`, held to its oracle; SQLite per workspace |
| `althar-kit` | The kit, area by area as `packages/ui`'s, on gpui-base |
| `althar-screens` | The screens and their view models, as the renderer's features |
| `althar-shell` | Windows, the tray, menus, shortcuts, the runtime's host, updates, the keychain, notifications, deep links |
| `althar-gallery` | Every kit story, rendered headless for the conformance suite |
| `althar-native` | The app: puts them together |

### The data layer, for many people and many places

The store is the sync plan's client store, in Rust:

- **Objects by kind and id; collections by parent** with their order, range,
  version and whether they are followed; **positions per log**; **pending
  edits** held over the objects by command id; **presence** as its own
  slice, never in the log.
- **Fed by `WatchFrom`** with positions and objects, and `WatchLive` for what
  streams; `SnapshotRequired` per log starts that log over; collections catch
  up `since` a point through `GetCollections`.
- **Kept on disk** in SQLite, per workspace and device, objects and positions
  in one transaction, so a window opens on what it last showed with no
  skeleton, on this computer's workspace or one across the world.
- **Several workspaces at once**, each with its own connection and scopes; a
  screen like Home is a selector across them.
- **What isn't on the feed yet** (some screens still read whole views) is a
  small cache of plain reads, refreshed by the contract's `touches()` rule,
  behind the same interface, so screens don't change when the sync plan's
  later phases make them objects.
- **A press is a value.** `Press { command, edits }` changes the store's
  pending layer in the frame, sends the command with its id, and is let go
  when a change names the command, or taken back with a line when it's
  refused. A screen can't send a command any other way, which is what the
  `press-at-once` lint checks today.

This is the part the phone could share later, as a library, if althar-mobile
chooses to; it is written with no GPUI in it so it can be.

### The kit

- **Our own components on gpui-base.** gpui-base gives unstyled behaviour,
  focus, accessibility, the text engine and CSS-exact motion (cubic-bezier,
  `linear()`, springs, transitions, enter and exit). Each component matches
  its React counterpart's structure closely enough that its stories port one
  to one.
- **Heavy widgets borrowed:** gpui-component's editor (the composer, code),
  diff view, markdown view with selection and data table, restyled through
  their render code where the theme can't reach, forked where it must.
- **A terminal** on `alacritty_terminal` (Apache-2.0), with our own grid
  element. Zed's terminal view is GPL and isn't used.
- **The fonts** are Inter and JetBrains Mono, loaded from the same files, with
  the same OpenType features.
- **Motion** uses gpui-base's transitions and springs, with the springs from
  `lib/motion` ported and held to the sampled `linear()` tokens. ListMotion,
  SizeMotion, the after-image and the edge morph are ported as elements that
  measure layout before and after, as their React versions do.

### What the window does that is easy to miss

- **Switching is instant because screens are kept and read ahead:** Home, the
  last four projects and the last three threads stay drawn; a hover reads
  ahead after 80 ms; a pending outline shows only after 150 ms and then for
  at least 300 ms. The native screens keep the same numbers.
- **The window's own state lives in Chromium's storage** (about 30
  `localStorage` keys, an IndexedDB store, a `sessionStorage` key: tabs,
  drafts, folds, widths). The first native launch reads it from the profile's
  `window` folder and moves it, or the person loses their drafts.
- **Code is coloured by Shiki** (33 grammars, in a worker). syntect reads the
  same TextMate grammars and themes, so colours can match; tree-sitter can't
  promise that.
- **Markdown draws mermaid diagrams.** There is no Rust mermaid; diagrams go
  to the web content helper and come back as pictures, until a native
  renderer is worth writing.
- **Documents** (PDF through pdf.js, Office files through 38 MB of
  WebAssembly) stay in the web content helper at first; PDF can move to
  `pdfium-render` later.
- **Three scripts are injected into web pages and canvases** (`overlay.js`,
  `ground.js`, `chip.js`, 3,283 lines): they run inside the web content helper
  as they run inside Chromium now.

### What GPUI lacks, and how each is met

| Gap | Used by the kit | How |
|---|---|---|
| Scale and rotate on elements | overlays from `--scale-pop`, presses at `--scale-press`, a few spinners | Patch GPUI: a transform on a layer, applied to its quads, text and images |
| Group opacity | fading anything with overlapping children | Patch: draw the group to a layer and fade it |
| Rounded clipping of children | cards, images, sheets | Patch: a rounded clip in the content mask |
| Multi-stop, radial gradients; per-side border colours; masks | 26 masks, a handful of gradients | Patch, or redraw with paths where they are few |
| Backdrop blur | 3 uses | Window blur where the platform has it; a solid fallback elsewhere |
| CSS grid, container queries, `:has()`, `color-mix` | 666, 65, 83, 134 | Not needed in Rust: layouts are written with flex and measured widths; `color-mix` becomes colour maths on tokens |
| Tray, global shortcut, single instance | the tray, Cmd/Ctrl+Shift+Esc, one app per profile | `tray-icon`, `global-hotkey`, a profile socket |
| Deep links off macOS | `althar://` | argv and the profile socket |
| Webviews | pages beside a conversation (CDP), canvases, offscreen screenshots, PDF export | A web content helper started on demand: CEF (`cef`, Apache-2.0 or MIT) drawn into the window; the memory is paid only while a page is open. Decided in wave 5, after a spike |

## Verification: the conformance suite

The Electron app is the oracle. Every check runs the same thing on both apps
and compares; nothing is called done because it looks right. Where two
engines can't agree exactly (anti-aliased text), the check compares structure
and boxes exactly and pixels within a threshold, and keeps the side-by-side
for a reviewer.

### C0. One source, generated, held to golden cases

| Source | Generated into | Held by |
|---|---|---|
| `tokens.css`, `dark.css`, `lib/motion` springs | `althar-tokens` | every token typed or listed; springs reproduce each `linear()` to 1e-4; `--check` fails when stale |
| `@althar/words` (~3,500 sentences, functions and plurals) | `althar-words` | the same key paths; every function called with the same sample inputs gives the same string |
| `api.schema.json` (352 calls, 428 types) | `althar-contract` | wire round trips against `encodeWire`; real answers decode |
| `@althar/client-store` | `althar-store` (ported) | its oracle test's seeded runs replayed as vectors, and its 92 tests ported |
| The renderer's pure logic (62 test files) | the screens' view models | their cases exported as vectors |

### C1. The kit, story by story

Every story is a case: the same id, the same arguments, the same viewport,
light and dark, at scale 1 and 2. Storybook renders the React side in
Chromium; `althar-gallery` renders the native side in GPUI's headless context
(real text, real pixels through wgpu, a clock the test steps). Each side
writes:

- **`tree.json`**: the accessibility tree's meaningful nodes (role, name,
  value, checked, expanded, selected, disabled, focused) in order, each with
  its box. Chromium's comes from the DevTools protocol's accessibility tree
  with each node's box; GPUI's from the element snapshots and painted text
  that gpui-base records.
- **`shot.png`**: the story's frame.
- **`motion.json`**, for stories with motion: the animated values (opacity,
  translation, scale, size) sampled at fixed times after the trigger, with
  Chromium's animations paused and stepped and GPUI's clock advanced.

The comparison passes a case when the trees match exactly (roles, names,
states, order), every matched box is within 1 px (2 px where its size comes
from text), the pixels differ by less than the area's threshold, and each
motion sample is within 2% of its range. `AllStates` grids force hover,
focus and pressed on both sides. A case fails, or is listed as an accepted
difference with its reason in `apps/native/conformance/accepted.json`; that
list may only shrink.

### C2. The screens, on one live runtime

Both apps connect to the same running runtime at once, on the same seeded
profile (the e2e fixtures: fake agents, fake GitHub, seeded stores such as
`earlierTurns`' 400 turns and `startupProfile`'s 1,200 tasks). At each of the
~500 checkpoints where the specs take their evidence screenshots, both apps
are brought to the same screen, size and appearance, and compared as in C1.

### C3. The flows, through one driver

The specs move from raw Playwright to a driver interface with two
implementations: Playwright on Electron, and the native app's test socket
(gpui-kit's driver protocol, extended with reading text, the tree, the
clipboard, the appearance and the clock). The specs migrate in tiers:

| Tier | Needs | Specs (tests) |
|---|---|---|
| T1 | roles, text, actions, resize, dialogs, appearance | 52 (69) |
| T2 | the 25 `data-*` seams and 112 selectors, replaced by test ids both apps give | 63 (102) |
| T3 | hooks into the shell: tray, notifications, power, second windows | 36 (72) |

The in-page probes that prove "nothing flashed or moved" (`switching`,
`stillThread`, `firstWord`, …) become driver commands both apps answer: the
frames between two times, and what moved in them.

### C4. Budgets

Measured on every scenario the specs seed, window side only (the runtime is
shared):

| Measure | Budget |
|---|---|
| Memory, PSS of the app's processes | at most 45% of Electron's on the same scenario; never above 220 MB with ten tasks open |
| A press to the frame that shows it | one frame (16 ms) at p95, logged by the app's frame log |
| First frame, cold and warm | below Electron's |
| Scrolling a 400-turn thread | no frame over 16 ms at p95 |
| The app's size on disk | reported |

Memory is a gate; times are reported nightly, as the repository keeps
durations out of tests.

### C5. Review

Each wave ends with a reviewer who didn't write it: it reads the diff, runs
C0 to C4 for what the wave covers, looks at the side-by-sides, and its
findings are fixed before the next wave starts.

### What done means

- **A component:** every one of its stories passes C1 in both appearances,
  or its differences are accepted with a reason; its motion samples match.
- **A screen:** C2 at every checkpoint on it, and its T1/T2 specs pass on both
  apps.
- **The app:** every spec passes on both, every budget holds on macOS,
  Windows and Linux, and the accepted differences are ones a person wouldn't
  call worse.

## Waves

| Wave | What | Accepted when |
|---|---|---|
| 0 | The workspace; tokens, words and contract generated (C0); the gallery and the harness (C1 for a first story); the memory runner (C4); the runtime's native host entry | C0 green; one story passes C1 end to end |
| 1 | The kit's foundations, primitives and chrome: icons, marks, buttons, fields, menus, popovers, tooltips, dialogs, tabs, the window's bars | Their stories pass C1 |
| 2 | The kit's content: thread, composer, board, coordinator, home, dock, outputs, files, setup, screens | Their stories pass C1 |
| 3 | The store, the shell and the main screens: home, a project's board, a task's conversation, the coordinator, settings | C2 on them; T1 specs pass on both apps |
| 4 | The rest of the shell: tray and edge, menus, notifications, updates, keychain and the move of today's sealed secrets, dictation, computer use, terminals, workspaces elsewhere | T2 and T3 specs pass |
| 5 | Web content: pages, canvases, screenshots, PDF | Their specs pass; memory paid only while open |
| 6 | Parity sweep, budgets on real Macs, Windows and Linux, packaging and the update from the last Electron release | Every spec on both; every budget |

Waves 1 and 2 run many components at once, each area with its own agent and
a reviewer per area; wave 3 starts when the primitives it needs pass.

## Open questions for the owner

1. **A Rust copy of the contract and the client's rules**, against shape.md's
   "Rule 4 stays in one language": this plan generates and holds both to
   golden cases. Agreed?
2. **The phone sharing the Rust store** as a native library, reversing its
   ADR 0001: now is the cheapest moment, before it adopts the TypeScript store.
3. **Web content**: CEF drawn into the window (heavier, but every platform
   the same and CDP for agents), or each platform's webview (lighter, three
   engines, no CDP on macOS)?
4. **The store at rest**: encrypted?
5. **Several workspaces**: all connected, or only those on screen?
6. **The cloud's session**: held by the runtime as now, or by the app?
7. **Build to API 2 as it is, or with the sync plan's phases 3 and 4**, which
   change what objects the feed carries?

## Where it stands

Proposed on 20 December 2026. Wave 0 has started: the native workspace
(`apps/native`) and the generators for tokens, words and the contract.
