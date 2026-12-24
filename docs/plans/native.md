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
2. **Nothing is ported until we can tell that it matches, and nothing is
   built on a guess.** The first wave settles what could sink the plan with
   spikes that gate it (text metrics, transforms, web content, memory on real
   Macs and Windows, screen readers and input methods), and builds the checks: the words, the tokens and the contract generated from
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
| A window reaches the runtime over a `MessagePort` main hands it | **Rewritten, with the same authority.** The native app starts the runtime itself and passes it one channel at spawn; each window's connection is multiplexed on it by id, with the local socket's framing. Nothing is named or listened on, so an agent the runtime starts, which runs as the same user, can't find, squat or join a `window` connection; the channel is closed on exec in the runtime, and a test holds that a spawned agent can't see it |
| One-byte bundles, separate builds per process, a preload with no words | **Dropped**: there is no V8 in the window |
| The tray's sheet made when wanted, destroyed after three minutes | **Dropped**: a GPUI window costs little; it is kept |
| Per-feature optimistic holds (`useAsideMoves`, `useGoneAtOnce`, …) | **Rewritten** as one mechanism: pending edits over the store, let go when the change naming their command arrives |
| Lint rules on React (`press-at-once`, `off-the-thread` for the renderer) | **Rewritten** for Rust: a press is a type that can only be made with what it shows (below), and heavy work has its own executor |
| Files in camelCase, folders of at most twenty files, one structure table per package | **Rewritten** as Rust's own conventions (snake_case modules, a crate per layer), checked by `cargo` and a short structure test |
| The React kit is the kit | **Kept where it is used**: the site and `ground.js` (canvases in web content) still draw with it, so `packages/ui` stays, and stays the oracle while the native kit catches up |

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
  replaces `process.parentPort` with one framed channel the shell passes at
  spawn (fd 3 on Unix, an inherited handle on Windows). Control messages and
  every window's connection share it, each frame naming its connection, and
  the runtime serves each window with `host.serve(port, 'window')`. The
  control messages are the ones main and the runtime say today (sealing,
  folder grants, screenshots, pages, computer use, state, shutdown), typed
  once in the contract so both ends are generated.
- **The runtime's calls to code hosts and trackers leave through the
  shell's client**, as they left through Electron's `net`: over the control
  channel, so with no port and no secret, by the proxies the system says for
  each address, a script's among them, signed in to as the system's account
  (`runtime/fetching.rs`, `pipeFetch.ts`). What else it asks leaves through
  Node, which trusts the system's certificates (`--use-system-ca`) and
  follows the proxy found as it starts.
- **Secrets stay sealed with the device.** Today Electron's `safeStorage`
  seals them; the shell seals with the platform keychain (Keychain, DPAPI,
  libsecret) and the last Electron release hands them over (wave 6).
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
| `althar-client` | The workspaces the app is connected to, with no GPUI: each one's connection as it stands, its store kept current through it, and where its commands go (pressed, tried again only on this computer's runtime, refusals said and decided by their code) |
| `althar-window` | The window: where it goes and what it keeps drawn, the screens and their view models, as the renderer's features, each place on a workspace |
| `althar-shell` | The system's services with no window of its own: the runtime's host, preferences, quitting, updates, the keychain, notifications, deep links |
| `althar-gallery` | Every kit story, rendered headless for the conformance suite |
| `althar-native` | The app: puts them together, with its windows, the tray, menus and shortcuts |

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
- **Three kinds of write, three types**, as the sync plan has them: a field
  edit (last writer wins, per field, with its base), shared text (Yjs, through
  `yrs`, which reads and writes the same updates as the TypeScript `yjs`),
  and a command the runtime decides. Each has its own pending rule, so a
  screen can't mix them up.
- **Scoped, and who did it.** Every object carries the scope it came in on
  (a workspace, a project's log, later a team's), so a person who loses a
  scope loses its objects on disk too; every write carries its actor and
  device.
- **Encrypted at rest** with a key the keychain keeps, since the store will
  hold other people's work once it is shared.
- **Held to the TypeScript store**: its oracle's seeded runs become vectors
  both ports replay, and a fuzzer drives the Rust store and the TypeScript one
  (in a Node sidecar) with the same random feeds and presses and compares
  what each shows.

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
- **The fonts** are Inter and JetBrains Mono at the same versions, with the
  same OpenType features, shipped as whole TTFs (GPUI's text systems don't
  read the kit's `woff2` subsets). The kit's letter-spacing (−0.005em on all
  text, more on headings) and its fourteen weights on Inter's variable axis
  are gaps in GPUI's text style today; wave 0 measures what they cost in
  width and patches them in.
- **Layout is flex and grid.** GPUI lays out with Taffy, which has CSS grid;
  the patch exposes it, so the kit's 666 grids port as grids rather than
  being rewritten.
- **Stories are data first.** Each story's arguments and fixtures are
  exported from Storybook as JSON, so the gallery renders the same case from
  the same values rather than a hand copy.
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
- **What Chromium gives for free, and the native app must give itself:**
  spellcheck in the composer and its suggestions; zoom (Cmd/Ctrl +, −, 0);
  playing audio and video in outputs; notebooks' HTML outputs; the report
  screenshot; copying rich text (HTML on the clipboard) and pasting it;
  dropping text and links, not only files; input methods, dead keys and the
  emoji picker; screen readers' text navigation; find in page.
- **How the person set their system up for their eyes** reaches a page by
  itself. Althar's zoom is a page zoom on GPUI's window, so layouts, popovers
  and the pointer all go by the zoomed page (`e2e/zoom.spec.ts`). Less motion
  is read where Chromium reads it: a Mac's Reduce motion, Windows' Animation
  effects, a Linux desktop's animations through its Settings portal
  (`e2e/lessMotion.spec.ts`). Windows'
  contrast themes: Chromium puts a page in the theme's colours by itself (forced
  colours); the native app gives each of the kit's tokens the system's colour its
  role stands for (`crates/kit/src/theme/contrast.rs`), so what is chosen or
  floats still shows, which forced colours lose (`e2e/contrast.spec.ts`). The others are in [what is left](native/left.md).
- **Two known differences in a conversation.** After Stop, Electron slides the
  person's last message down into its place while the replies around it jump
  there; natively all of it is in its place at once. It is an accident of the
  page, not a motion we chose: the line saying the agent works goes, the thread
  is that much shorter (30 px, measured frame by frame), and Chromium clamps its
  scroll by as much, which `ListMotion` takes for a move of the only items it
  knows there, the person's messages. And with nothing focused, Ctrl/Cmd+Z in
  Electron undoes the last change in the last field typed in, as Chromium's
  menu does; natively it does nothing until a field has the focus. The case
  that met it most, a queued message's Edit, now gives the field the focus.
- **And what main does that no screen shows:** telemetry and crash reports;
  the lag and frame logs; Linux's window chrome per desktop; file pickers
  through portals; the login item; the seasonal icons and the dock badge;
  sounds; keeping the computer awake while agents work; polling for being
  online; the macOS panel the edge uses; the test hooks the specs call; and
  `desktop.json`. Each is on wave 4's list.

### What GPUI lacks, and how each is met

| Gap | Used by the kit | How |
|---|---|---|
| Scale and rotate on elements | overlays from `--scale-pop`, presses at `--scale-press`, a few spinners | Patch GPUI: a uniform scale about an origin applied at paint time to bounds, radii, borders and shadows, with text shaped at the scaled size; rotation only for the spinners, on paths |
| Group opacity | fading anything with overlapping children | Patch: draw the group to a layer and fade it, only where children overlap; elsewhere each child's own opacity is the same picture |
| Letter-spacing; variable weights on macOS and Windows; `woff2` | all text; 14 weights | Patch the text style and each platform's font loading (wave 0 measures the width it costs) |
| `position: sticky`, `outline-offset`, `filter: blur`, `clip-path` | headers in lists, the focus ring, a few effects | Sticky and the ring's offset in the kit's elements; blur and clip-path by patch where few |
| HTML on the clipboard; dropping text and links | rich copy, drops from browsers | Patch the platform layer |
| What each window costs (glyph atlas, swap chain) | a window per tray sheet, edge, preview | Measured in wave 0; windows that cost too much are made when wanted, as today |
| Rounded clipping of children | cards, images, sheets | Patch: a rounded clip in the content mask |
| Multi-stop, radial gradients; per-side border colours; masks | 26 masks, a handful of gradients | Patch, or redraw with paths where they are few |
| Backdrop blur | 3 uses | Window blur where the platform has it; a solid fallback elsewhere |
| CSS grid, container queries, `:has()`, `color-mix` | 666, 65, 83, 134 | Grid is Taffy's, exposed by patch; container queries become measured widths; `:has()` becomes state the parent holds; `color-mix` is worked out by the token generator |
| Tray, global shortcut, single instance | the tray, Cmd/Ctrl+Shift+Esc, one app per profile | `tray-icon`, `global-hotkey`, a profile socket |
| Deep links off macOS | `althar://` | argv and the profile socket |
| Webviews | pages beside a conversation (CDP), canvases, offscreen screenshots, PDF export, a worker's preview window | CEF (`cef`, Apache-2.0 or MIT) in a helper process the window starts on demand and stops a little after the last page closes, drawing windowless; its frames come to the window over shared memory, and agents drive pages through CEF's DevTools API. Settled by [the gate](../research/native-gates.md#web-content-cef-drawn-into-a-gpui-window): in the window's own process CEF can't restart, never gives memory back and contends with GPUI's loop |
| Mermaid, media, PDF | diagrams in markdown, audio and video outputs, documents | Mermaid drawn to SVG once (in the helper, or a small Node script) and painted with `resvg`; media through each platform's player; PDF with `pdfium-render` from the start |

GPUI is vendored at a pinned version with our patches as a `[patch]` of the
workspace, each patch with its own test and an owner who offers it upstream
and moves the pin.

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
| Text as Chromium sets it | the kit's text | a gate before any component: a sheet of the kit's type (every size, weight, family, letter-spacing, feature, and the ellipsis) laid out on both sides, each line's width within half a pixel and its baseline within one |

### C1. The kit, story by story

Every story is a case: the same id, the same arguments, the same viewport,
light and dark, at scale 1 and 2, and where it matters narrow, with reduced
motion, without hover, in an inactive window. Storybook renders the React
side in Chromium; `althar-gallery` renders the native side in GPUI's headless
context (real text, real pixels through wgpu, a clock the test steps). The
format both write is [the suite's README](../../apps/native/conformance/README.md):

- **The tree a screen reader gets**, in order and by layer (the page, then
  each overlay): role, name, description, value, states, the few properties
  that change what is said (current, has popup, live, a range's values), each
  node's box. Chromium's from the DevTools protocol's accessibility tree;
  GPUI's from the AccessKit tree the platform's reader gets, not from what
  the kit recorded about itself.
- **The text**: every line, its box and its colour.
- **The frame**, cut to the story's root.
- **The focus walk**: Tab pressed until focus comes back, which node has it
  each time and whether a ring shows.
- **The motion**, for stories with motion: the animated values sampled at
  fixed times after the trigger, with Chromium on virtual time (animations,
  timers and frame loops stepped together) and GPUI's clock advanced.

A case passes when its trees match layer by layer, every matched box is
within 1 px (2 px where text sizes it), the texts match (an ellipsis may cut
one character apart) in their colours, the pixels inside the root with the
text masked out differ in under 0.5%, the focus walks match, and each motion
sample is within 1% of its range. `AllStates` grids force hover, focus and
pressed on both sides. A difference that can't be closed is accepted in
`apps/native/conformance/accepted.json` with its reason and its component;
a component's list is frozen once it is done, and the whole list may only
shrink.

Where the native app does better than Electron, it keeps what it does, and it
is said here:

- **Tab in a long thread** reaches every row, forward and back. The web's list
  draws the rows around the view a moment after the focus asks for them, so
  Tab leaves its thread after a few.

**Plays become portable.** The kit's 1,480 plays are written against Testing
Library in the browser; each moves to a small interaction script (press,
type, hover, keys, wait for a role) that compiles both to Testing Library and
to the native driver, so a play is one case run on both. Beside them:

- **Key maps**: every component's keys (arrows in menus and lists, Home and
  End, type-ahead, Escape, Enter and Space) as cases of their own.
- **Timelines**: an enter, an exit and an interrupted one, sampled.
- **A manual matrix** for what a script can't press: input methods (Japanese,
  Chinese, Korean), dead keys, the emoji picker, dictation, VoiceOver,
  Narrator and Orca reading the composer and a thread, run on each platform
  before a wave closes.

### C2. The screens, on one live runtime

Both apps read the same running runtime at once. The runtime gives a
`window` connection only to the process that started it, so the native app
runs attached: a test build of Electron's main starts the native window and
hands it a window connection it bridges to the runtime, on the same seeded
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

Every spec runs on macOS and Windows too (`.github/workflows/native-specs.yml`), in batches as each passes there, but
these, whose every test needs what that system or a runner hasn't. A spec that skips only some of its tests on a system
says why beside each, and runs.

| Spec | macOS | Windows | Why not |
|---|---|---|---|
| `real`, `realArtifact`, `realTimings`, `realTools` | no | no | A real agent, signed in to a person's account (`ALTHAR_REAL_AGENT`) |
| `realDictation` | no | no | The real speech model and a recorded voice (`ALTHAR_REAL_SPEECH`, `ALTHAR_REAL_VOICE`) |
| `workerLab` | no | no | A Linux machine over SSH (`ALTHAR_WORKER_LAB`) |
| `canvasProxy` | no | no | The proxy's script is said by the environment, which only Linux reads; elsewhere it is the person's own setting |
| `workspaces` | no | no | An OpenSSH daemon of its own, set up as Linux has it |
| `workspaceTerminal`, `workspaceTools` | yes | no | An OpenSSH daemon to stand in for the other computer, at Unix's own paths |
| `suspended` | yes | no | The app stopped and gone on by signals (`SIGSTOP`, `SIGCONT`) |
| `fullScreen` | yes | no | The room a Mac keeps for its traffic lights |
| `macMenus` | yes | no | The menu bar |
| `christmasIcons` | yes | no | The Dock's icon |
| `inTray` | no | yes | Closing the last window, which never quits on a Mac |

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
| Eight hours with agents working | memory flat after the first hour; no frame over 50 ms |
| A press while the runtime is busy (an agent streaming, a big diff, a sync) | still one frame |

Memory is measured as each platform counts it: on Linux each page once
without the software graphics driver's files (its full figure printed
beside), `phys_footprint` on macOS, the private working set on Windows. The first
real Mac and Windows numbers are a wave-0 gate, since Linux's software
renderer stands in for a GPU here. Builds measured are the release profile;
the specs drive a `test-hooks` build at the same optimisation, with the driver
behind a Cargo feature a release never has.

The functions the app runs from its start are laid side by side in the
program, by a list recorded from its own runs
(`apps/native/scripts/order/functions.txt`): what is written after it was
recorded is strewn through the program, and 171 changes to the app's crates
held 23 MB more on Linux with ten tasks open. So `native-package.yml` records
it anew from the very commit it packages (`bun run order`), for Linux's package
and the Mac's, and a release takes the list its commit's packages were tried
with. The one in the repository is what other builds take, the memory budget's
among them, and what a package falls back to where none was recorded: it says so
where that one is more than 50 changes old, and `bun run order`, on Linux,
brings it up to date.

Memory is a gate, weekly until the native app ships; times are reported
beside it, as the repository keeps durations out of tests.

### C5. Review

Each wave ends with a reviewer who didn't write it: it reads the diff, runs
C0 to C4 for what the wave covers, looks at the side-by-sides, and its
findings are fixed before the next wave starts.

### In CI

The oracle moves while the port runs: the React kit keeps changing on main.
A pull request that touches a kit component runs C1 for that component's
stories on both sides, so a change lands on both kits or is listed as owed;
the whole of C1 runs by hand (`bun run compare`): no workflow runs it yet. C0's
`--check` runs on a pull request that touches `apps/native`, and on main after
a merge that changes what the two share (`native-generated.yml`), so a word, a
token or a call that changed on one side only is named within minutes, and no
one at work on the Electron app is stopped by it.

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
| 0 | **Gates**, each a spike that could change the plan: text metrics with letter-spacing and variable weights; a uniform scale at paint time; CEF drawn into a GPUI window on each platform; memory on a real Mac and Windows; input methods and screen readers through AccessKit, and what AccessKit costs on a long thread; the runtime's native addons on the shipped Node; a tray and global shortcuts on Linux. **Foundations**: the workspace; tokens, words and contract generated (C0); the store ported and held to its oracle; the gallery and the harness (C1 for a first story); the memory runner (C4); the runtime's native host entry | every gate answered, and the plan changed where one says so; C0 green; one story passes C1 end to end |
| 1 | **One slice, top to bottom**: open the app, Home, a task, its conversation, send from the composer and watch the agent answer, on the real runtime through the store, with only the kit pieces that path needs | that path's stories pass C1, its checkpoints pass C2, its T1 specs pass on both apps, and its budgets hold |
| 2 | The kit's foundations, primitives and chrome: icons, marks, buttons, fields, menus, popovers, tooltips, dialogs, tabs, the window's bars | Their stories pass C1 |
| 3 | The kit's content: thread, composer, board, coordinator, home, dock, outputs, files, setup, screens | Their stories pass C1 |
| 4 | The screens and the shell: every screen; tray and edge, menus, notifications, updates, keychain, dictation, computer use, terminals, workspaces elsewhere, and the list of what main does that no screen shows | C2 everywhere; T1, T2 and T3 specs pass on both apps |
| 5 | Web content: pages, canvases, screenshots, PDF, media | Their specs pass; memory paid only while open |
| 6 | Parity sweep; budgets on real Macs, Windows and Linux; packaging; **a bridge Electron release** that, on its last run, writes the window's state (tabs, drafts, folds, widths) and its sealed secrets where the native app reads them, sealed again with the keychain; the update from it to the native app | Every spec on both; every budget; a profile moved from the bridge release with nothing lost |

Waves 2 and 3 run many components at once, each area with its own agent and
a reviewer per area; wave 4 starts when the primitives it needs pass.

**What it weighs.** The kit and the window are about 216,000 lines of
TypeScript and CSS; in Rust, with the gallery's cases and the view models'
tests, expect 300,000 or more. That is many agents for many weeks, and
the gates and the slice come first so the rest isn't built on a guess.

## Open questions for the owner

1. **A Rust copy of the contract and the client's rules**, against shape.md's
   "Rule 4 stays in one language": this plan generates and holds both to
   golden cases. Agreed?
2. **The phone sharing the Rust store** as a native library, reversing its
   ADR 0001: now is the cheapest moment, before it adopts the TypeScript store.
3. **Web content**: CEF, in a helper, as the gate found. It is 341 MB on disk
   on Linux (116 MB compressed): shipped with the app, which then weighs about
   what Electron's does, or downloaded the first time a page opens?
   *Answered 21 December:* downloaded the first time a page opens, on all
   three platforms, checked against a checksum the app pins and kept after;
   no installer carries Chromium. The system's webviews (WebKitGTK, WKWebView,
   WebView2) were weighed and set aside: three engines would each bring their
   own bugs at the seams (focus, keys, input methods, menus over the page)
   that only a person at each machine finds, while one engine drawn by GPUI
   behaves the same everywhere and runs headless in CI.
4. **The store at rest**: encrypted?
5. **Several workspaces**: all connected, or only those on screen?
6. **The cloud's session and the device key**: held by the runtime as now,
   or by the app? The plan leans to the app, so a window can follow a
   workspace elsewhere with no local runtime.
7. **Build to API 2 as it is, or with the sync plan's phases 3 and 4**, which
   change what objects the feed carries?
8. **Real Macs and Windows for the gates**: GitHub's macOS and Windows runners
   are enough for memory and the CEF spike; screen readers and input methods
   need a person at each.
   *Answered 21 December:* every wave's checks run on GitHub's macOS and
   Windows runners as well as Linux, so a wave is accepted on all three
   without a person at each. What machines can't judge is a short list kept
   for the owner: screen readers, input methods and emoji entry, and how the
   tray and notifications feel.
9. **Our own GPUI**: patches kept as a fork with an owner, offered upstream,
   and a pin that moves only when they still apply.

## Before the first release

The whole of it in order, from main to a person's computer and back, is [The switch](native/switch.md).

What must be true before a native release is cut, apart from its specs and budgets:

- **A person can go back.** The last Electron release has every migration the native release's store has. An older app refuses
  a newer store and opens no window: tried on 23 December with 0.12.1, which lacks nine of today's
  ([Going back](native/shell.md#moving-from-the-electron-app)). So native ships only after an Electron release with the same
  newest migration. Main has them to 0129 and native adds none, so Electron 0.13, cut from main, will do. `scripts/package/storeKnown.ts` asks GitHub and refuses, naming what is missing;
  packaging a release runs it first (CI without `--unsigned`). Once native has shipped,
  `FIRST_NATIVE` there names its first version, so that Electron's last stays the one asked, and a migration after that is
  the end of going back: the owner's to decide then.
- **Nobody is moved to an app their computer can't open.** The native app needs macOS 13.5 or glibc 2.34, and its feed says so. An
  Electron app reads Linux' where it has `updates/runsHere.ts`. What can't be told beforehand is found by trying: with
  `updates/trial.ts` it runs what came down once, unseen, and puts in place only one that opened
  ([If the native app doesn't start](native/shell.md#moving-from-the-electron-app)).
- **Everyone goes through the last Electron version**, the newest one out before the first native. It reads a feed of its own,
  `althar*.yml` (`apps/desktop/src/main/updates/channel.ts`); any older one, 0.12.1 or a 0.13.0 cut without that, reads only
  `latest*.yml`. A native release carries both: its own version in the first, and in the second the last Electron release's feed,
  its files still fetched from there (`scripts/package/olderFeeds.ts`). So what an update to the native app needs of Electron has
  to be in the last Electron version, not in every one: `channel.ts`, `runsHere.ts` and `trial.ts`. `storeKnown.ts` refuses a
  native release while that version lacks any of them. `releaseFeeds.test.ts` asks electron-updater's own code which version each
  is told of.
- **The licences of what it is made with go with it.** `THIRD-PARTY-NOTICES.txt`, beside the runtime in every package, is gathered
  as it is staged (`scripts/package/notices.ts`): each crate linked in for that system, each npm package beside it and in its
  bundles, the fonts, the icons, the grammars and what is fetched later; About Althar's Licences opens it. Staging fails on a
  licence not on its short list, and on none; `bun run notices:check`, among the conformance suite's tests, says so of the locks
  without building, from `notices/crates.json`, which `bun run notices` writes again when the lock changes. CEF's own licence and
  Chromium's credits are kept as CEF is unpacked. The GLSL grammar, which C++ alone loads for a shader in a string of its own, is
  left out (`scripts/syntax.ts`): its project states no licence, and the one published under MIT was made from it. Electron's
  package has a file of the same name, gathered the same way (`apps/desktop/scripts/notices.ts`, which holds what both share),
  and says there that this grammar, which it carries, has no licence.
- **A crash can be named.** The app ships with no symbols, so a panic says each place by how far into the program it is.
  Packaging keeps that build's own symbols in `out/symbols`, in no package, and the release carries them as
  `Althar-<version>-<system>-<processor>-symbols.tar.gz` beside its installers. Unpacked,
  `node scripts/package/symbols.ts <symbols> < report.txt` names a report's stack from them.
- **A Mac's update from Electron to it is tried once with the real signature**, which Squirrel wants and no check's package has.

### How the release is turned on

`release.yml` packages either app, by one switch: `firstNative` in [`apps/native/release.json`](../../apps/native/release.json).
It is `null`, so every release is Electron's, as before. Named a version, such as `"0.14.0"`, that version and every later one
go out as the native app on all three systems at once. An older line's patch, such as 0.13.1, stays Electron's. The change is an
ordinary pull request, and taking it back is another.

A native release then, on a tag or by hand as any release is:

1. **Is refused before anyone is asked to approve it** unless the last Electron release has every migration of its store
   (`storeKnown.ts`; today it names nine that 0.12.1 lacks, so an Electron 0.13 comes first), the web engine's archives it pins
   are on CEF's CDN with the pinned length and SHA-256 (`webEngine.ts`: they are fetched on first use, and are in no package),
   and `native.yml`, `native-package.yml`, `native-web.yml` and `native-budget.yml` passed on the commit, whole, beside `post-merge`
   ([what starts them](#what-starts-the-native-suites-before-a-tag)).
2. **Is built in the jobs Electron's is built in**, in the same `release` environment, with the same secrets and variables and
   no other. A Mac's two builds are signed by the Developer ID in the job's keychain, notarized, stapled and held to Gatekeeper
   by the script that holds Electron's (`apps/desktop/scripts/release.ts --native`). Windows' is unsigned, as Electron's is. The
   Mac job runs on macOS 15, where the native package is checked, and Electron's on macOS 26.
3. **Is tried in each job**: installed, opened, updated from a feed there, and moved to from the last Electron release; a Mac's
   Intel build opens under Rosetta.
4. **Carries the files an Electron release does, by the same names**, the last Electron version's feeds for any older one, and the symbols: `releaseFiles.ts` gathers them, wants
   each and no other, compares each feed's digests with what is beside it, and has electron-updater's own code pick its package
   out of the feed. The draft is made only once every system's are together.

`native-package.yml` runs all of that without secrets, a Mac's two builds and their one feed included, less the signing.

#### What starts the native suites before a tag

`release.yml` wants each on the very commit that is tagged, and no pull request pays for any:

- **`native-package.yml` runs every week on main**, three jobs of up to an hour or so, and so do `native-web.yml` and
  `native-budget.yml`, so that what breaks them is heard of. For the commit to be tagged, each runs by hand (`gh workflow run <workflow> --ref main`).
- **`native.yml`'s specs run by hand** (`gh workflow run native.yml --ref main`, or the release branch for a patch): dozens of
  jobs over some hours, most of them on Macs, which every night until there is a release to make would spend for nothing. Once
  `firstNative` names a version, all of them belong in the night: a daily `schedule` in each, and `schedule` beside
  `workflow_dispatch` in the `if` of `native.yml`'s jobs that want one.
- **A run in part counts for nothing.** Each can be run for a few specs, an older build, the move or a hang alone, and pass; `release.yml`
  asks for the job that only a whole run has (`The native suites, whole`, `The native packages, whole`, `The web content, whole`).
- **A patch on a release branch** has no schedule of its own: each is run by hand on the branch, once its fix has landed.

What only the owner can settle, none of it needing a new secret:

- **The version** `firstNative` names.
- **Where the web engine comes from in years to come.** An installed app fetches it from CEF's CDN, which Althar doesn't run: a
  build taken down there leaves whoever hasn't opened a page yet without pages, until an update pins another. A copy of Althar's
  own would end that, and is some 800 MB a version to host.
- **Approving the first draft only after an Electron app updated itself to it** on a Mac, by the item above.

#### What only a person can try

No runner presses what these need pressed, nor signs in to a desktop. Each is tried once on the draft, by someone at that machine:

- **Moving over**, on a Mac and Windows: Electron pinned to the Dock or taskbar, used, then updated into the native app: the pin
  opens it, and on a Mac dictating, a notification and a project in Documents ask for nothing again.
- **Windows**: a notification left until its banner goes, then pressed in the notification centre, opens its thread; a picture
  kept in a folder with a space in its name is shown selected in Explorer.
- **A Mac**: with the island round the notch open and every window closed, a press on the Dock's icon opens the window; the
  Wi-Fi turned off and on again is noticed by a running task, which waits and goes on; opened by the system at login, Althar
  opens with no window.
- **Linux on Wayland** (GNOME and KDE): a notification pressed, and Althar opened again from its launcher, bring the window in
  front rather than only marking it.

## What comes after

Found while porting, and a change to the product apart from the port: each is proposed on its own.

- **Home waits for git after a launch, in both apps.** Its cards are read in one `GetCollections`, and none is kept from the
  launch before, so the runtime asks git of every open task again: about 190 commands for ten finished tasks, 19 a task. On
  Linux that is 0.3 s; on Windows, where a process starts slowly, CI's Home has its cards 3 to 4 s after the window. With
  each command made 50 ms slower on Linux, the read takes 4.5 s in Electron and 4.8 s natively, and both show their bars
  and an empty Home meanwhile. Asked twice for each task: `diff --name-only HEAD` (four times), `ls-files --others` in two
  forms, `diff --raw --numstat`, `rev-parse HEAD^{commit}` and `merge-base --is-ancestor`. They are asked in
  `packages/runtime/src/read/queries/worktrees.ts` (`gitOf`, `changedIn`, `forkOf`, `landedIn`) and
  `packages/runtime/src/workspace/worktrees/diffs.ts` (`trackedFiles`); who asks the second time isn't traced. To see it: a
  `git` first on the PATH that sleeps and writes down what it is asked, and `bun run budget ten-tasks`.
- **The web finder's box never grows, glides or fades**, though `morph.ts` says it does: its refs are empty when the
  effect runs. The native finder does as the web one shows. Decide whether it should, once there is one app.
- **Dictation hears the microphone as it is, natively.** Chromium's `getUserMedia` takes the speakers' echo and the room's noise
  out and evens the voice (`echoCancellation`, `noiseSuppression`, `autoGainControl`, which Electron's recorder asks for), by
  its own WebRTC audio processing on every system. Natively the samples go to the model unchanged. On a Mac the system does all
  three through its voice processing unit (`kAudioUnitSubType_VoiceProcessingIO`), which `cpal` doesn't open; on Windows a stream
  said to be for communications (`AudioCategory_Communications`) gets what the driver has, often nothing on a desktop computer;
  Linux has only what PipeWire is set up with. The same everywhere is WebRTC's own module (`webrtc-audio-processing`, C++, built
  with each app, or `sonora`, in Rust), given what the speakers play too, for the echo.
  **Measured on 24 December:** only the echo matters. 666 English words read by 31 people (LibriSpeech), mixed with a made-up
  fan and with other voices as a loudspeaker in a room gives them back, through Althar's model (Parakeet v3, int8). Words
  wrong, of a hundred, by what the microphone gives, by Chromium's `getUserMedia` as Electron's recorder asks for it (headless
  Chromium, told what is played), and by `sonora` 0.3.0, WebRTC's module in Rust, with its echo canceller alone:

  | Heard with the words | As it is | Chromium | `sonora` |
  |---|---|---|---|
  | Nothing | 1.5 | 2.3 | 2.3 |
  | A voice 28 dB quieter | 2.7 | 1.8 | – |
  | A fan, 10, 5 and 0 dB under the voice | 3.5, 5.6, 14.7 | 3.0, 5.0, 18.3 | – |
  | A loudspeaker talking, 20 and 15 dB under | 15.2, 17.4 | 6.3, 7.5 | 4.1, 6.6 |
  | The same, 10, 5 and 0 dB under | 26.4, 39.2, 59.2 | 13.2, 36.9, 61.4 | 17.4, 46.7, 67.7 |

  With a loudspeaker talking and nobody else, the model writes its words down as they are (516 in 250 seconds) and none after
  either canceller; of a fan alone, none on any path. A few words' difference is chance: each was run once. `sonora` is
  BSD-3-Clause, adds 0.64 MB and takes about 1% of a core; its noise suppression and gain made it hear worse beside a
  loudspeaker. A canceller takes out only what it is told is played. Natively that is the pages of the web helper alone (the
  browser, audio and video outputs), so these make no sound while the person dictates (`Web::hush`), at no weight, and
  sound again as it ends, however it does. Another app's sound is still heard: taking it out would need the system's own
  output recorded, and a canceller. Whether Electron's takes another app's sound out isn't checked.
- **A wrong word's corrections in a right-click menu**, which neither app has: the line alone is drawn. gpui-base's inputs
  have the hooks (`SpellChecker::guesses` and `learn`, `CorrectSpelling`, `LearnSpelling`, `context_menu_misspelling`).
- **Thai, Lao, Khmer and Burmese break only at spaces, natively.** They put no space between words, and Chromium finds
  where one ends in ICU's data; the native app has none, so a long run of Thai goes to the next line whole, and between
  letters where it is wider than a line. `icu_segmenter` could find them: its models for the four are 0.3 MB in the
  app, its dictionaries for them 1.8 MB, and the one for Chinese and Japanese, by which Ctrl+Backspace would take a
  word as Chrome's does, 2 MB (`icu_segmenter_data` 2.1.1). None is in the app; the owner decides whether one is worth it.
- **Only what changed is painted, where the processor paints.** With no graphics card (Linux in a virtual machine, CI) each
  frame shown paints the whole window, whatever moved in it: about 23 ms of the software driver's time at 1440x900, on our
  Linux machine. With a dot that breathes beside a 282-item thread and nothing else moving, at 15 frames a second, the window's
  own thread took 18 ms of each second and the driver 338 to 364; with words coming in 20 times a second, 230 and 435 to 460.
  It is 9 and 13 frames a second there since (`loops::pace`, `loops::words_wait`), at 206 and about 270 to 320 for the driver.
  Painting cut to a fixed box, at the old pace, to see what a frame costs and not what it shows: 50 for the dot in 40x40 px, 63
  in 720x40, 132 in 720x450; 69 to 83 for words. A copy of the whole window each frame, which the design needs, isn't in these.
  How it could be built, in GPUI's `wgpu` renderer (`vendor/gpui_renderer_wgpu/src/wgpu_renderer.rs`, `record_frame`):
  - The scene about to be shown, posed for its moment, is compared with the last one shown, kind by kind: what both start with
    and end with is the same, and the boxes of the rest, as they were and as they are, are what to paint, in a few boxes and
    not the one round them all, as a dot and a clock can be far apart.
  - It is painted into a texture that keeps the last frame, cut to those boxes, and that is copied to the window's, as nothing
    says which frame the window's own next texture holds. The texture is 5 MB at 1440x900: so only where the adapter is the
    processor (`is_software_emulated`), and a graphics card goes on as it does. What it would save there, in battery, isn't
    measured.
  - Whole, wherever it isn't sure: a blur or another backdrop that a box touches, another size or scale, a page's own surface,
    the first frame after the device was lost. A tile of the atlas drawn over with something else at the same place would look
    the same to the comparison: check that none is.
  - A box missed leaves old pixels on the screen, the worst fault to find. So the specs' build, under `ALTHAR_STALE`, paints
    each such frame whole beside it and compares the two, pixel by pixel, before this is on for anyone.
  - Windows and macOS paint by renderers of their own, which this leaves as they are.

## Where it stands

Proposed on 20 December 2026. Wave 0 has started: the native workspace
(`apps/native`) and the generators for tokens, words and the contract.

21 December: the runtime's rewrite is paused for this week, and the native
window ships on the Node runtime as it is; its branches (`claude/runtime-r0-*`)
are kept. The kit's styles are being compiled from its CSS modules, so each
area's components are ported onto one engine, not hand-written boxes.

21 December, the shell's windows: the app opens its window as Electron's does
(1280×840, centred, never under 880×600), decides itself what closing the last
one does (GPUI's own quitting off a Mac is off), keeps one app per profile on
Windows too, holds `althar://` links until a window is open, puts its mark in
the tray (ksni on Linux, since `tray-icon` needs GTK there; `tray-icon` on a
Mac and Windows) with its sheet and menu, sets the app menu and its shortcuts,
holds Cmd/Ctrl+Shift+Esc, opens a notification's thread when it is clicked,
quits through the shell's quitting (Quit's question in GPUI's prompt with the
kit's words until the kit's dialog is ported, the in-tray notice once), draws
the mark for the panel's shade, and starts in the background when opened at
login. `desktop.ts` and `desktopChrome.ts` are ported, but the window keeps
the system's frame until the kit's `WindowButtons` and `TitleBar` are. A draft
link's task goes into its project's composer, text zoom steps as the View menu's in Electron,
and a Mac's Dock shows the chosen icon and the waiting count. Not yet: the
edge's screen in the sheet (it comes in through `Edge::draw_with`) and the
sheet beside the mark, the island round a Mac's notch (the GPUI patch it needs
is in [gpui.md](native/gpui.md), 5.1), the link dialog for a project Althar
hasn't, the window's light and dark following Appearance, and what
Cmd/Ctrl+Shift+Esc stops (computer use, still a Node helper main starts).

22 December, the platforms: the window draws its own bar and frame, the
tray's sheet and the edge show their screen, and the island stands round the
notch. Pages and canvases show beside conversations through CEF, fetched the
first time one opens: links, dragging, assistive technology, runs on workers
through a tunnel, a canvas of boards on its ground with each board's download.
Pages run in Chromium's sandbox on all three; on Windows that takes CEF's
starter with the helper as its DLL, and leave for the sandbox to read both and
CEF's folder. A thread's mermaid diagrams are drawn in the helper too, in a
page that reaches nothing, and a canvas that is a file (PDF, Office, a
notebook, a table) in the desktop's own viewer, which the package carries. The shell hears the microphone and writes speech
down with the desktop's own speech process, over pipes, and the window writes
it down as the person speaks (`shared/dictation`): in a task's and the
coordinator's composers, and from anywhere, placed after.
The person's terminals are drawn (`crates/terminal`, on `alacritty_terminal`)
and tied to the foot's store; the bar and its drawer are still to port. A task
uses this computer through the desktop's own driver process, over pipes, asked
for and stopped in its conversation. Packages for the three systems are made,
installed, updated and removed in CI, as is WSL with a real distribution.
Nobody has yet seen a real notch, heard a screen reader, spoken into a real
microphone on macOS or Windows, or let a task use a real screen. With ten
tasks open the window side holds 27% of Electron's memory on macOS and on
Windows; on Linux
it is over the budget, where about two thirds is the software graphics driver
a machine without a graphics card needs. The budget leaves out only that
driver's files: in an hour's use of both apps it also held about 60 MB of
the window's heap and 78 MB it keeps as a graphics card's memory, which a
real card's driver keeps off the window's figure. The budget stays as it is.
What a person
can still meet that Electron does and the native app doesn't is
[listed](native/left.md), line by line, each taken out as it is closed.

A day played fast (24 December, Linux: eight hours, some 200 turns over
twenty tasks, with screens, pages and a second window opened and closed)
leaves native at 341 MB at rest and Electron at 541, each growing by 5 to 6 MB
an hour; `bun run budget:day` plays it, and
[its guide](../../apps/native/conformance/budget/README.md#a-day) has the
rest. With a page open native holds 667 and Electron 541, but of what they
write themselves, 274 and 315.

An hour of web pages opened, scrolled and closed (23 December, Linux) is flat
in both apps. With a page open, native holds about 335 MB and its helper
420, Electron 555 in all; closed, the helper goes 30 seconds after and native
holds 340, Electron 450.

A known cost: while a page shows, native is the heavier, by a Chromium of its
own. Of a plain page's 323 MB, 239 was Chromium's program, mapped from its
file, which nothing here makes smaller and the system drops first where it is
short; 87 was memory the helper wrote. Two processes for Chrome's own
extensions and one kept ready for a page to come took part of it: without them
it writes 65 MB, and in the app the helper takes 354 MB where it took 403, 378
for a page that moves where it took 425. Going to another site takes no
longer. The network's process stays apart: in the browser's own it would take
16 MB less, and what a page kept was no longer cleared as it closed. The
window itself takes 26 MB more with a page open and gives 7 back; the rest is
taken once, however many pages follow.

An hour on the board with twenty tasks changing (sixteen at work at once, 19,000
items) is flat too: native's window 277 MB, Electron's 380. At rest each takes
about 2% of a core; as the tasks change, the window's thread takes 4%, and
Electron's page 9 to 13. The software driver takes 60 to 70% more in native, to
draw the window whole fifteen times a second for a running task's dot. The
runtime went from 433 to 490 MB on Node 24, where Electron's kept to 300: V8's
young generation, now kept small ([the gates](../research/native-gates.md)),
and pointers Node doesn't compress.

A page that moves is shown by putting its next frame in
the last one's place: the window's thread takes 7% of a core for a canvas
drawn twenty times a second, where it took 69% as each frame had the whole
window drawn. The software driver still draws each frame whole, so on Linux
without a graphics card about 22 of a page's 60 frames a second are shown.

**Wants a look on a clean computer:** a first run on an empty home says Claude
Code is signed in, in both apps, where it was tried only on a computer that
already runs an agent. Whether one that never signed in is asked to is to be
seen on a computer with nothing of an agent's on it.

**Left for after the port: two faults of the runtime,** the same in both apps,
found with a worker on a real machine over SSH (22 December). The runtime
stays as it is until then.

- *No worker can be added where IPv6 is off.* The workspace listens for its
  workers, and for their join codes, on `::` alone: `network.ts` (the address
  of any config but version 1) and `codes.ts` (both the port beside the worker
  port and the one the system picks), in `packages/runtime/src/api/workerWorkspace`.
  With no IPv6 on the computer that listen is refused, and `0.0.0.0` is never
  tried.
- *Copy to this computer leaves out what a worker hasn't committed,* new files
  and changed ones, and says nothing of it. The copy is made of the
  workspace's folder after `fromWorker` (`workspace/workers/workerPush.ts`)
  brings the worker's work back, and that brings commits alone. `sendScript`
  (`workerWorkspace/execution.ts`) does say the folder was `dirty`, but
  `workerSnapshots.ts` never hears it: it should bring those changes too, or
  say they stayed there.

**Stretch, kept by the owner on 21 December:** resolve the kit's styles when
the app is built rather than while it runs. The generator would write Rust in
place of `compiled.txt`: a constant per class of each module, so a misspelt
class fails to compile; each declaration parsed once; the tokens worked out
per theme; selectors compiled into checks filed by class. Only what changes
on screen stays at runtime: states such as hover, focus and pressed, `:has()`
and `:first-child`, `@container` and `@media`, the custom properties a
component sets, and inheritance. Components keep calling `el(&STYLES,
"class")`, and the runtime engine stays as the reference: a test holds the
generated styles to it on every story. Measure the engine's cost first, to
know what it buys.

Noted for when it is taken up (22 December), on whether the kit should keep
CSS or move to GPUI's own styles in Rust, given that agents write much of it:

- GPUI's styling reads much like Tailwind, chained in Rust. For ordinary
  layout agents do fine with it, and the compiler catches an invented name,
  where CSS fails silently.
- The kit's CSS isn't quite CSS: the engine supports a subset, with gaps such
  as blur, so an agent can write valid CSS that does nothing in the app. Some
  of the fluency agents have in CSS misleads them here.
- Examples close much of the gap: with a few hundred components in the
  repository, agents copy the patterns around them. Custom drawing, text and
  animation need knowledge of GPUI either way.
- What styles are written in and what runs in the app are separate choices.
  Resolved when the app is built, styles stay CSS for agents and designers
  while much of the work leaves the running app, and the generator can refuse
  CSS the engine doesn't support, with a clear error, which ends the silent
  failures.

So the lean is towards the build-time generator over rewriting the kit in
Rust styles. A cheap test would settle much of it first: agents build the same
few components both ways, compared by the time taken, the mistakes made and
how closely each matches the design.

22 December, left unported because the app doesn't use it: the kit's
`ProjectRules` (`packages/ui/src/screens/ProjectRules/ProjectRules.tsx`) and
its 25 stories. No screen in the desktop's renderer draws it; `RulesSection`
does what it did, and is native. Its stories show as not ported in the ledger.
