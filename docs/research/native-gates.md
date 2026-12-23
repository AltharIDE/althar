# Native: the wave-0 gates

> **Temporary**, beside [the plan](../plans/native.md). Each gate is a spike that could change the plan; this file
> says what each found, how it was run, and what the plan does about it. Delete it with the plan.

| Gate | Verdict | Changes to the plan |
|---|---|---|
| The tray and the global shortcut on Linux | **Passes** | None |
| Text metrics, letter-spacing, variable weights | **Passes on Linux**, with a patch to GPUI; macOS and Windows designed, not run | Ship the fonts as the desktop's subsets, not whole TTFs; letter-spacing inherits in px |
| A uniform scale at paint time | **Passes on Linux**, with a patch to GPUI | None |
| Web content: CEF drawn into a GPUI window | **Passes on Linux, in a helper process** | CEF runs in a helper started on demand and stopped with the last page; frames come over shared memory first; agents reach pages through CEF's DevTools API, never a port; CEF is downloaded on first use or ships with the app (open question) |
| Memory on a real Mac and Windows | Needs GitHub's macOS and Windows runners | |
| Input methods and screen readers through AccessKit | Needs a person at each platform | |
| The runtime's native addons on the shipped Node | Running, with the runtime's native host | |
| The runtime's memory on Node, and the budget measured alike on both apps | **Found; on Linux fixed in part**: 268 MB was a cold launch on Node 24 counted unlike Electron's. The native app now tells glibc to give back what V8 frees; on Node 26 with pointer compression, which it doesn't ship yet, the runtime holds 142–148 MB (official Node 26: 160–168) | The runtime ships on Node 26 LTS built with pointer compression, not Node 24; C4 holds each app's window side to its pages counted once among its own processes, and reports the window and the runtime together; the native window side is 46–48% of Electron's at rest, over the 45% |

## The tray and the global shortcut on Linux

Electron shows Althar's tray on Linux only where a StatusNotifierWatcher is registered (KDE, or GNOME with an
extension), and registers one global shortcut, Ctrl+Shift+Escape, which stops computer use. The worry was that
`tray-icon` needs GTK's loop on Linux, which GPUI doesn't run.

Neither needs GTK. `ksni` 0.3 (Unlicense) serves the tray as a StatusNotifierItem with its menu over D-Bus on a
thread of its own, through `zbus`, with no C library; `global-hotkey` 0.11 (Apache-2.0 or MIT) grabs the key on X11 on
a thread of its own. Both only send events, which the app's loop takes.

Run on a private session bus and an Xvfb display, with a minimal watcher standing in for the desktop's
(`/home/user/tray-spike` at the time: `run.sh`):

- the item registered with the watcher 4–7 ms after it was asked;
- its title read back as "Althar", and its menu as Open, "2 waiting" (after the count changed while it ran), Quit;
- `Activate`, a click on Open, Ctrl+Shift+Escape pressed with `xdotool`, and a click on Quit each reached the app's
  loop, in order, and Quit ended it.

What remains for wave 4, not for the gate: whether the watcher exists is asked as Electron asks it
(`IsStatusNotifierHostRegistered`); the mark's light or dark variant follows the panel; on Wayland the shortcut goes
through the GlobalShortcuts portal (`ashpd`), which Electron's doesn't do either today; macOS and Windows use
`tray-icon` and `global-hotkey`, which need no GTK there.

## Text metrics, letter-spacing and variable weights

The kit sets every line in Inter or JetBrains Mono at one of 212 (family, size, weight, letter-spacing, features)
combinations, read from its 1,874 rules. A sheet of 858 lines (four per combination: Latin with figures and
punctuation, figures alone, a line mixing accents and emoji, and one cut with "…") was laid out by Chromium 158
headless, by Electron 44 under Xvfb (the same to the hundredth), and by GPUI 0.3.0 headless, each line's width and
baseline compared.

As published, GPUI is far off:

- **No letter-spacing.** The kit's `−0.005em` on `.ch-root` is −0.065 px inherited by everything at every size
  (CSS resolves an em where it is declared), so a 62-character body line is 4 px too wide; display headings at
  −0.02 to −0.045em are up to 118 px too wide, mono labels at +0.06 to +0.1em up to 161 px too narrow.
- **No variable weights on Linux.** Every weight drew at the font's default, 400: heavier text too light and too
  narrow.
- **Baselines** up to 1.41 px off: GPUI rounds a line's height and centres with unrounded metrics; Chromium keeps
  the line box in 1/64 px and places the baseline at `round(ascent) + floor((LH − round(ascent) − round(descent)) / 2)`
  (checked on all 858 lines).
- **Kerning across spaces is lost**: cosmic-text shapes word by word.

A patch of 10 files (+345 −43; `gpui`, `gpui_renderer_wgpu`, and 28 lines of `cosmic-text`) adds a letter-spacing to
the text style (an em resolved where declared and inherited as px), shapes and rasterises each weight at its exact
axis value, lays out lines and baselines as Chromium does, cuts with "…" as Chromium does, and shapes a span whole.
After it:

| Readable lines (8 px and up), 822 | Published | Patched |
|---|---|---|
| Widest width difference | 187.21 px | **0.15 px** |
| Mean width difference | 10.92 px | 0.019 px |
| Lines more than 0.5 px off | 769 | **0** |
| Widest baseline difference | 1.41 px | **0.00 px** |
| "…" cut after the same character | 80 of 203 | 199 of 203 |

Every weight of both families is within 0.000 px per character. What's left: where the "…" sits once cut (GPUI
shapes it with the last letter, Chromium apart; up to 2.8 px on 78 lines, about 20 lines of code), and four cuts
within 0.05 px of the boundary.

Two findings change the plan:

- **The kit's `cv05`, `cv11` and `ss03` do nothing today.** The fontsource subsets the desktop ships don't carry
  them, and turning them off in Chromium changes no width. The native app ships the same subsets (decompressed to
  TTF, renamed to the @font-face names, with both OFL texts); whole Inter TTFs would change letterforms the person
  sees now.
- **macOS and Windows need their own text patches**, designed from GPUI's source and not yet run: CoreText needs
  spacing added per glyph after shaping and a `CTFont` per weight with `kCTFontVariationAttribute`; DirectWrite
  needs `SetCharacterSpacing` per run and `SetFontAxisValues` for weights between named instances (it snaps 450 to
  400 today). The sheet harness reruns on each.

## A uniform scale at paint time

Overlays grow from 0.96 and buttons press to 0.97, with CSS transforms; GPUI has none. A patch of 4 files (+283 −21)
adds `scaled(child, scale).origin(…)`: the child lays out unscaled, as under a CSS transform, and is painted through a
map that scales quads, radii, borders, shadows, underlines, images and masks about the origin; glyphs keep the
unscaled layout and are rasterised at the scaled size, quantised to a quarter pixel, so text stays crisp and never
reflows mid-motion. Hit-testing unmaps the pointer, and a cached view is keyed by its scale.

A rounded, bordered, shadowed card with a picture and text, against Chromium's `transform: scale(s)` about its
centre, at 0.96, 0.97, 0.98, 0.99 and 0.995: the card's edges found from the pixels equal Chromium's in every frame,
at 1x and 2x, and the mean difference (1.07–1.42 of 255) is the two engines' difference at rest (1.11–1.25), so
the scale adds none.

Left for the kit: canvas paths and underline exclusions aren't scaled; handlers that read raw bounds or turn the
pointer into a text index must unmap it; no rotation (the spinners draw paths); no group opacity.

The patches are kept as commits on a vendored GPUI (`[patch.crates-io]` for `gpui`, `gpui_renderer_wgpu` and
`cosmic-text`), each to be offered upstream. `Font` and `Hitbox` gain public fields, which breaks struct literals in
gpui-base (6) and gpui-component (2): they are patched with them.

## Web content: CEF drawn into a GPUI window

Pages beside a conversation, canvases, offscreen screenshots and PDFs need a browser engine. CEF 158 (Chromium
158.0.8127.108, through `cef` 158.1.1, Apache-2.0 or MIT) was drawn into a GPUI 0.3 window both in the window's own
process and from a helper process, windowless: CEF paints a BGRA buffer (`OnPaint`) that the window draws as an image.
Both worked on Linux under Xvfb: clicking, typing, the wheel and links, crisp at scale 2, Playwright driving the page
over CDP, and an offscreen PNG and an 8-page PDF with no window shown, waiting for the same "settled" signal Electron's
screenshots wait for.

| PSS of the whole tree, MB | CEF in the window's process | CEF in a helper |
|---|---|---|
| The window, CEF not started | 160 | 113–119 |
| One page | 470–474 | 472–474 |
| Three pages | 515–516 | 518 |
| CEF stopped after the last page | 334–357 (CEF can't start again) | 127–134 (starts again in 0.4–0.9 s) |

**The helper wins on every count that matters.** In the window's process, linking CEF costs 44 MB before any page
opens, CEF can never be started again once stopped and gives back nothing, CEF's message loop contends with GPUI's
on the main thread (15–18 paints a second against the helper's 44–66 at scale 2 under load), a crash in CEF takes the
window with it, and on macOS CEF needs its own `NSApplication` subclass where GPUI has its own, and on Windows a
sandboxed CEF wants the program built as a DLL. In a helper, none of that reaches the window. It costs 5–8 ms more
from CEF's paint to the screen (p50 28 ms against 20), one copy of each frame (2.2 ms at 1x), and a protocol to own:
input, resize, title, cursor, popups, input methods, accessibility.

What the plan takes from it:

- **The first page costs about 355 MB**, all of it given back when the helper stops. "Paid only while a page is
  open" holds with a helper that stops a little after the last page closes, started early (on hover, as a page is
  about to open) to hide its 0.4–1.2 s start.
- **Frames go over shared memory first**, on every platform. A GPU texture comes later, per platform, each a patch to
  GPUI (an IOSurface on macOS, a shared D3D11 texture on Windows, a dmabuf on Linux); the one patch worth making early
  is an image GPUI can update in place, so a frame isn't a new atlas entry.
- **Agents reach a page through CEF's DevTools API** (`SendDevToolsMessage`, as Electron's `webContents.debugger`),
  never a remote-debugging port, which any local process could open.
- **Codecs**: CEF's standard build plays AV1, VP9, Opus, MP3 and FLAC, not H.264, HEVC or AAC. The app's own outputs
  play through each platform's player; pages an agent opens lose only what serves H.264 alone.
- **Size**: CEF on Linux is 341 MB unpacked (285 MB of it `libcef.so`), 116 MB compressed with one locale: with it in
  the install, the app is about Electron's size. Downloading it on first use keeps the size win; on macOS that
  download must be signed and notarised. This is the owner's call.
- **GPUI slows a window that isn't focused** to 30 frames a second (`inactive_frame_interval`); a page beside a
  conversation in a window behind another would show it.

Not built here: input methods, `<select>` popups, the cursor, dialogs, file choosers, drag and drop, context menus,
accessibility through the helper, the Linux sandbox (it ran as root with `no_sandbox`), and macOS and Windows.

## The runtime on Node

The native app runs the same runtime as Electron, on a Node of its own where Electron runs it as a utility process of
its own executable. On the budget's thread-282 seed the runtime held 127 MB (PSS) under Electron and 268 MB under the
native app on Node 24, so the window and the runtime together were 455 MB against 421: the person barely gained. And
the budget itself didn't measure both apps alike. Both are answered here, on Linux.

**How it was measured.** Every figure is the C4 runner's ([budget/README.md](../../apps/native/conformance/budget/README.md))
or, for the runtime's candidates, the same seed and steps on the native app's test-hooks build with the runtime's Node
swapped through `ALTHAR_NODE`, a warm compile cache, 45 s to settle and three samples. V8's own statistics came from a
preload in the runtime (`process.memoryUsage()`, `v8.getHeapStatistics()` and its spaces, each worker thread's
`getHeapStatistics()`), Electron's runtime's through its inspector, and glibc's heap from `malloc_info` through gdb.
The runtime is one process with three worker threads of its own (the store's two readers and the command runner).

### Why it was twice Electron's

Four things, the first two about the same size:

1. **The two weren't counted alike (about 60 MB).** Electron's runtime maps the Electron executable, as its six
   window-side processes do, so PSS gives it only a share of those pages: 28 MB of file pages, beside 102 MB of its
   own. Run alone (Electron as Node, `ELECTRON_RUN_AS_NODE`), the same engine holds 88 MB of file pages and 95 MB of
   anonymous memory: 183 MB, not 127. Node's executable is the runtime's alone, so its 57 MB count in full.
2. **Node 24's V8 (13.6) keeps its young generation at its largest (45–52 MB).** Settled, its new space held 44–52 MB
   with 1 MB in use. Node 26's V8 (14.6), a V8 with pointer compression and Electron's V8 (15.2) keep 1–4 MB.
   `--max-semi-space-size=4` on Node 24 keeps it small too.
3. **Official Node builds don't compress pointers (about 25 MB).** Electron's V8 does. The main thread's old space is
   35 MB against 20–22, and the three worker threads' heaps 23 MB against 14–15.
4. **glibc keeps what V8 frees after compiling (35–45 MB, after a launch without a compile cache).** Compiling the
   runtime's bundles peaks at 43 MB of V8's malloc'd zones. Freed, they stay in glibc's heap under pages still in
   use: `malloc_info` found 44 MB of its main arena's 55 MB free, and `malloc_trim(0)` gave 48 MB back at once.
   Electron's allocator, PartitionAlloc, gives it back. The budget's seeds held only Electron's compile cache, so the
   native app's runtime always launched cold: the 268 MB was Node 24 cold (265–266 measured again; 240–242 warm).

What isn't the cause: the V8 heap of the main thread is 31–101 MB of the runtime's 145–270, the native addons aren't
loaded on these screens, and the store's readers hold 4–10 MB each.

### The candidates

The runtime alone, MiB, thread-282, settled and after the scroll (its pages counted once; Node's executable is its
alone, so this is also its PSS):

| The runtime on | Warm compile cache | Cold | Of which anonymous, warm |
|---|---|---|---|
| Node 24.22.3, official (as the native app ran) | 240 / 242 | 265 / 266 | 183 |
| Node 24 with `--max-semi-space-size=4` | 182 / 185 | | |
| Node 24.22.3, pointers compressed (unofficial-builds) | 183 / 184 | | |
| the same, with `--max-semi-space-size=4` | 164 / 167 | | |
| Node 26.15.1 LTS, official | 171 / 175 | 215 / 219 | 115 |
| Node 26.15.1, pointers compressed (unofficial-builds) | 155 / 156 | 190 / 192 | 90 |
| Electron 44 as Node (`ELECTRON_RUN_AS_NODE`) | 180 / 181 | | 95 |
| Node 24, glibc mapping from 32 KiB | 217 / 218 | 170 / 171 | 160 |
| Node 26, glibc mapping from 32 KiB | 162 / 165 | 216 / 163 | 103 |
| **Node 26, pointers compressed, glibc mapping from 32 KiB** | **142 / 144** | **144 / 146** | **78** |
| Node 26, pointers compressed, jemalloc (`LD_PRELOAD`) | | 153 / 153 | |
| Electron's runtime in Electron, for comparison (its PSS) | 128 / 132 | | 102 |

"glibc mapping from 32 KiB" is `GLIBC_TUNABLES=glibc.malloc.mmap_threshold=32768`: an allocation of 32 KiB or more is
a mapping of its own, unmapped as it is freed, so V8's compile zones go back to the system. It helps a warm launch too
(9–23 MB), and is as good as jemalloc without shipping one. It isn't steady on official Node 26 cold (216 settled,
163 after the scroll), where glibc still trims only when the top of its heap is free.

The runtime's native addons all load and work on every one of these: sharp 0.35.5 (libvips 8.18.7) made a PNG,
node-pty 1.1.0 ran a command in a pty, sherpa-onnx-node 1.13.8 loaded and @trycua/cua-driver 0.56.8 imported, on Node
24 and 26, compressed or not. They are all Node-API, which doesn't depend on how V8 lays out its objects; an addon
built on V8's own API would need building for a compressed Node. The runtime's tests that touch the engine pass on
Node 26 with pointers compressed (`--maxWorkers=1`): `tests/kit/machine` (the command runner's worker), terminals
(node-pty), images (sharp), the host, four of the screens' reads (the store's reader workers) and persistence-sqlite's
database suite, 220 tests; one, `stopping.test.ts`, fails the same way on official Node 24 on this busy machine (it
gives a process 500 ms).

### What was done

- **The native app tells the runtime's glibc to map from 32 KiB** (`crates/shell/src/runtime/launch.rs`): on Linux,
  `GLIBC_TUNABLES` gains `glibc.malloc.mmap_threshold=32768` beside the person's own tunables, unless they set that
  one, and names it in `ALTHAR_GIVE_BACK` as they had it. The runtime gives back only the names its `GIVEN_BACK`
  lists (apps/desktop's `pipeParent.ts`): until `GLIBC_TUNABLES` is added there, what the runtime starts (git, agents,
  terminals) inherits the threshold, which changes only how glibc maps large blocks.
- **The native app keeps the runtime's young generation at 4 MB** (`YOUNG`, `launch.rs`), as long as it runs on Node 24:
  with twenty tasks changing for ten minutes the runtime took at most 390 MB, where it took 497, for 2% more of the
  processor (23 December). Official Node 26 without it took 367, once settled, for 12% less.
- **The budget measures both apps alike** (below), and says which Node the runtime ran on and whether V8 compressed
  pointers there (`--node` picks it for the native app).

### The recommendation

**Ship the runtime on Node 26 LTS built with pointer compression, with glibc's threshold on Linux.** On every scenario
the runtime then holds 142–148 MB warm (144–146 cold on thread-282), against 192–301 MB on Node 24 with the threshold
and 126–132 MB of PSS for Electron's (183 MB counted alone). Without builds of our own, **official Node 26** is the next
best: with the threshold its runtime holds 160–168 MB on every scenario, 17–22 MB more than compressed.

What shipping it takes:

- **Size.** The native app ships a Node either way, as the packaged Electron app already does for the agents' adapters
  (`apps/desktop/scripts/node.ts`, Node 24.21.0 today). Node 26.15.1 for linux-x64 is a 35 MB archive and a 154 MB
  binary; the unofficial compressed build a 42 MB archive and a 168 MB binary. Neither is stripped of its symbols, as
  Node's builds never are: stripped, ours would be smaller than either.
- **Platforms.** Official Node 26 has every platform the app ships on, signed by the Node project. Builds with
  pointers compressed exist only for Linux (x64, arm64), from unofficial-builds.nodejs.org, whose checksums aren't
  signed: for macOS and Windows, and to trust it on Linux, we build Node ourselves (`./configure
  --experimental-enable-pointer-compression`) on each platform's CI, at each Node security release. Each isolate's
  heap is then at most 4 GB, as it is in Electron's V8 today.
- **Signing.** The Node we ship is signed with the app's identity, as every executable in the app is: on macOS within
  its bundle, with the hardened runtime and the entitlement V8's JIT needs, and notarised with it; on Windows with the
  app's Authenticode certificate. A Node we build is signed the same way as one we download.
- **The runtime's Node in development.** The repository's `engines` takes Node 26 already. `.node-version` and CI stay
  on 24 while Electron's Node is 24, so the runtime would be tested on 26 beside it.
- **macOS and Windows** have their own allocators, which give memory back differently, and Node 26's young generation
  and pointer compression are V8's, the same everywhere: the wave-0 memory gate on real Macs and Windows measures it.

### The budget, measured alike on both apps

The runner was changed so the two apps are measured the same way ([budget/README.md](../../apps/native/conformance/budget/README.md)):
both scroll a thread through 40 px a frame (the native app jumped to the end: 480 ms against 15 s); both launch once
first to warm V8's compile cache and are measured on their second launch; `ready` is the same moment on both (the first
screen drawn as itself, where the native app said its Starting placeholder); `thread first` and every driver answer have
deadlines; and the native app's shots work on Linux, from its X window. On Linux each sample counts every page the
window side's processes map once, divided with no process outside them ("alone"): PSS, the measure before, gives
Electron's window side only a share of the pages of its executable that its runtime maps too, and lowers either app's
while another program maps the same files (on board-1200 the native app's PSS fell 22 MB between samples; alone didn't
move).

MiB, medians of five samples, the window side, then the window and the runtime together: the native app's runtime on
Node 24, as it ran before, on official Node 26 and on Node 26 with pointers compressed, each with the glibc threshold.
Each Node is a run of its own; the window side's columns are the Node 24 run's, and the two Node 26 runs' window
sides were 2–5 MB smaller (177.7–180.3 MB at rest, 46–47% of Electron's).

| Scenario, phase | Electron alone | Native alone | Share | Electron PSS | Native PSS | Anon + shmem, E / N | Window + runtime alone: Electron | Native, Node 24 | Native, Node 26 | Native, Node 26 compressed |
|---|---|---|---|---|---|---|---|---|---|---|
| thread-282, settled | 387.0 | 182.4 | 47% | 327.7 | 153.8 | 159.3 / 76.2 | 492.1 | 373.9 | 340.6 | 322.5 |
| thread-282, scrolled | 430.6 | 184.4 | 43% | 371.0 | 155.8 | 201.9 / 78.0 | 537.9 | 377.8 | 348.5 | 328.7 |
| board-1200, settled | 384.4 | 184.6 | 48% | 325.0 | 133.6 | 157.3 / 78.2 | 490.4 | 485.1 | 346.0 | 327.8 |
| earlier-400, settled | 385.5 | 182.7 | 47% | 329.1 | 154.1 | 160.5 / 76.4 | 486.5 | 385.0 | 337.9 | 321.4 |
| earlier-400, scrolled | 446.9 | 184.1 | 41% | 390.5 | 155.5 | 221.1 / 77.5 | 551.3 | 388.6 | 345.2 | 324.9 |
| ten-tasks, settled | 386.1 | 182.6 | 47% | 329.8 | 160.4 | 162.9 / 76.5 | 493.4 | 402.5 | 340.6 | 319.3 |

What it says:

- **The native window side is 47–48% of Electron's at rest and 41–43% after a scroll, under every fair measure**: alone,
  PSS (47%) and anonymous and shared memory (48%) agree. It is over the 45% by 8–12 MB at rest (4–7 MB in the Node 26 runs), and under the 220 MB
  ceiling with ten tasks open (182.6). Its 182 MB is 58 MB anonymous, 106 MB of files (lavapipe's LLVM and the other
  Vulkan drivers Xvfb makes it load among them) and 18 MB shared with the display. Electron's alone is 59 MB above its
  PSS: the share of its executable that PSS gave to its runtime and to others.
- **The window and the runtime together**: with the runtime on Node 24 the native app is 70–99% of Electron (99% on
  board-1200, where the runtime holds 301 MB); on official Node 26 63–71%, 144–206 MB less than Electron; on Node 26
  with pointers compressed 59–67%, 163–226 MB less.
- **Timings** (ms, this shared 4-core machine under load): to the first screen as itself, Electron 3,097–4,855, native
  917–4,839; a scroll through thread-282, Electron 15.8 s, native 51.3 s (GPUI's frames under Xvfb and lavapipe come
  slower than Chromium's, so its 40 px a frame takes longer; the steps are the same).
