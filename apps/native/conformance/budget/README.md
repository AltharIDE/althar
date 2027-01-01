# The memory budget

C4 in [the plan](../../../../docs/plans/native.md#c4-budgets): the native app's window side at most 45% of
Electron's on the same scenario, and never above 220 MB with ten tasks open. This folder measures it: each
scenario's profile seeded as the desktop's end-to-end specs seed theirs, each app launched on it and brought to
the scenario's screen the same way, and its memory sampled once the screen has settled, and again after the
scenario's interaction where it has one.

| File | What it does |
|---|---|
| `budget.ts` | The runner: its options, the warm launch, the phases, the results |
| `scenarios.ts` | The scenarios, and the steps a person takes in each |
| `seed.ts`, `conversation.ts` | Each scenario's profile, seeded through the desktop's fixtures and kept |
| `electron.ts` | Electron's build, launched and driven as the end-to-end specs drive it, through Playwright |
| `native.ts` | The native app, launched by its command and driven through its driver (`crates/app/src/hooks.rs`) |
| `memory.ts` | What a process holds, as each platform counts it, and on Linux each page counted once |
| `kinds.ts` | What the app holds by kind, from the list `--maps` keeps: its code, its heap, its threads', its graphics |
| `result.ts` | A run's result, its table, and the two apps held to the budget |
| `answers.ts`, `answersOf.ts` | How long every kind of press takes to show (Every press, below) |
| `launch.ts`, `opening.ts` | How long each app takes to open, and to take a press |

## Running it

```bash
cd apps/native
bun run budget --list

# Electron, the desktop's build (--build builds it first), on every scenario
bun run budget all --shots

# The native app: its test-hooks build as what ships is built, `althar-native` in Cargo's `dist` folder unless
# given after --
bun scripts/package/program.ts --features test-hooks
bun run budget all --app native --shots

# With its runtime on another Node: without --node it runs on the first `node` on PATH, as the app finds it
bun run budget thread-282 --app native --node /path/to/node

# The native app held to the budget beside Electron; non-zero when one fails
bun run budget --compare

# What a press and a frame cost in the native app where a person is at work: the model picker over Settings, idle and
# loaded, Home, a long thread, a board, and a busy board beside its conversation. Beside a build from before a change, not held to a limit
bun conformance/budget/presses.ts [--only picker,pointer,home,thread,board,busy] [--app /path/to/althar-native]

# How both feel to use, side by side (How it feels, below); the native app is its release build with test hooks
bun run budget:feel [--app native,electron] [--only evenness,typing,flick,opening,finder,dragging,resizing,streaming,working] [--inside]
```

Results go to `out/budget/<scenario>/<app>.json`, with the seeded profiles in `out/budget/seeds/`. Run one app
at a time: each runs on an Xvfb display of its own, and Chromium wants a lot of memory beside the native app.

## What is the same on both apps

- **The profile.** Each run starts from the scenario's kept profile, put back as it was seeded.
- **V8's compile cache.** The seed's own cache is Electron's from when it was seeded, which the native app's Node
  can't read and Electron's may not match its build: it is removed. Each app is then launched once and closed
  after its runtime has written what it compiled (5 s after it opens), the profile put back, and that cache
  kept, so the run measured is a launch after the first of a version, as most of a person's are. `--cold`
  measures the first: no cache at all. A cold runtime holds 35 to 45 MB more for the rest of its life on Linux
  (see [the gate](../../../../docs/research/native-gates.md#the-runtime-on-node)), so the two are never compared.
- **Mesa's shaders**, on Linux. Mesa keeps what it compiles in the home, which is put back between the two launches:
  both are given a folder of the run's own instead, and a native run whose first launch left it empty fails.
- **The first launch** is brought to the scenario's screen too, and what it holds there, with every cache cold, is
  printed beside the budget and held to nothing.
- **The launch.** `window` is when the window first shows (Playwright's first window; the native app's first
  frame), and `ready` when the first screen shows as itself and the window is still: Electron's launch veil
  gone, and the native driver's `ready` (the first screen drawn as itself, not the Starting placeholder).
- **The steps.** A project and a task's conversation opened by their ids, each waited for until the window is
  still. Scrolling through a thread goes back to its first item, each earlier page read as the top nears, and
  then down to its end 40 px a frame: Electron's in `requestAnimationFrame`, the native app's in its frame
  callbacks (`thread through 40`), each step drawn in the frame it is taken in.
- **The deadlines.** Reaching a thread's first item, its end, or the first screen gives up after two minutes on
  both, and the native driver's every answer after two and a half.
- **The shots** (`--shots`): what the window shows after each phase. Electron's is the page's; the native app's
  is its driver's where GPUI can render to an image (macOS, Windows), and on Linux the X window's, read from the
  run's display with `xdotool` and ImageMagick's `import`.

## What is counted, and what the budget holds to

A sample is the app's process tree, from its first process down, less the runtime and all it started; the
runtime and the window are also counted together. On Linux each sample says:

| Measure | What it is | Why it isn't the budget's |
|---|---|---|
| PSS | Each process's proportional set size, summed | Divides a page among every process that maps it, outside the window side too |
| PSS's parts | Its anonymous, file and shared-memory pages | |
| PSS of anon and shmem | Without the files' pages | Counts none of the code the window runs |
| USS | What each process maps alone, summed | Leaves out what the window's own processes share with each other: most of Electron's executable |
| **Alone** | **Every page the window side's processes map, counted once among them, divided with no process outside them** | **The budget's**, less the software graphics driver |
| Window + runtime | PSS summed, and each page counted once among all the app's processes | What the person's computer pays for the app, reported beside |

PSS isn't fair between the two apps. Electron's runtime is a utility process of the same executable as its
window side: a page of that executable both map is divided between them, so leaving the runtime out leaves out
a share of the window's own code, by as much as the runtime happens to touch. The native app's runtime is a
Node of its own, which shares nothing with the window. Another program running the same executable (another
agent's Electron from the same build) lowers Electron's PSS the same way, and Xvfb takes half of each shared
buffer the native app draws into.

Alone (`memory.ts`, from each process's `/proc/<pid>/pagemap`, read as root) counts what the window side holds
whatever runs beside it: a page its processes share is counted once, and a page shared with the runtime, Xvfb
or anyone else is counted in full. It is what PSS would be if the window side ran alone, so it is fair to both
apps, and it still counts each one's code, which a measure of anonymous memory alone would leave out: the native
app's smaller executable is part of what it saves. The verdict uses it where both results have it, and falls
back to the platform's measure otherwise; results measured another way, or with another compile cache, aren't
compared.

On the first runs with it (docs/research/native-gates.md, "The runtime on Node"), Electron's window side alone was
about 59 MB above its PSS, nearly all of it file pages PSS had given its runtime, and the native app's 28 MB above
its own; alone moved by less than a tenth of a MB between samples where another program's work moved the native app's
PSS by 22 MB. The share came out the same under alone, PSS and PSS of anon and shmem (47–48% at rest), so the verdict
doesn't turn on the choice; the choice makes it hold up when what runs beside the app changes. macOS (`phys_footprint`) and Windows (the private working set) count memory their own way, named in
`memory.ts`. macOS' table splits the footprint by the system's own kinds, the heap's (`MALLOC_…`), the surfaces' and the
rest, those of a MiB or more, and beside them the clean pages of files, code among them, which a footprint never counts.

On a computer with no graphics card, as Linux's runners are, the native app draws with Mesa's software Vulkan, whose
files are its window's own to hold; a computer with a card maps none of them. So the verdict leaves them out, for both
apps alike (Electron's own software driver, SwiftShader, and any of Mesa's it maps): the owner's call on 22 December.
What the driver holds with nothing asked of it is left out too, since 25 December: `idle.c` makes a device and a queue on it,
no more, in a process of its own in the same run, and that is taken once from each process that has the driver loaded.
What it allocates for what an app asks of it (pipelines, textures, buffers) is still counted. The table and the verdict
print all three: in full, without the driver's files, and without either, which is held to.

`readme-pictures` is a README rendered with its ten moving pictures and its stills, the first on show. On 23 December, on
Linux, the native app held 269 MB there (120 of its own, 30 shared) and Electron 469 with its own driver's files counted;
a day before native held 310. It isn't in CI's matrix yet.

A run's file pages move by up to 7 MB between two of one binary, with what of it the system has kept in memory, and a
binary not run for a while reads less by that. Read it once (`cat <binary> > /dev/null`) before each run to compare two;
what is its own and what is shared come out the same to a megabyte or so.

The functions' order (`scripts/order`) ages as the app changes, and a run here is of the list in the repository, where a
package records its own. On 24 December, on Linux, one commit held 162 MB on `thread-282` with a list nine hours old, 2,064
of its 30,479 functions gone, and 141 with one recorded from itself, all of it pages of the program's file. The
native result and the comparison say how much of the list its program no longer has, and warn past 3% (`scripts/order/holds.ts`):
record it again then (`bun run order`), before looking further. The list says what runs first and not how often, so what it
says of the functions that matter most is of the first 5,000.

Drawing a frame's parts from the last one (GPUI patch 107) costs about 2 MB: on 23 December, one build held 260 MB with the
model picker open over Settings, and 258 with nothing kept, one run each, 71 of its own in both. Against a build from before
it, the window held 6 to 7 MB more in pages of the program's own code. That isn't attributed: some 150 other commits lie
between the two.

## Frames while idle

`bun run budget:frames` (`frames.ts`) holds the native app to what it may draw while nothing is asked of it: on Home, a
project, Settings and a task, with work running in view, the same with less motion, the same with the window put away,
and on the first run's first screen; and every room of a project, every section of its settings and of Althar's, a new
project and Althar's tab, for three seconds each, or the ten where the three went past the processor's limit with a frame at most drawn, as one change told of can take them. The rest are counted over ten idle seconds by the driver's `idle`: how many times the
window's views were drawn anew, how many frames it showed, and the processor's time. Where nothing moves nothing is
drawn. What moves for as long as work runs is moved by the scene alone (`crates/kit/src/foundations/looped.rs`): its
views are never drawn for it, and it shows 60 frames a second at most, 9 where the processor draws them. Home has a
limit of its own like it, as its light drifts for as long as its window is the active one, and an idea
turns there every 24 s. A window put away shows none. The processor's time takes in the drawing itself on a runner with no graphics card, so its limit with
work running is wide there. Written to `out/budget/frames.json`.

## How it feels

`bun run budget:feel` (`feel.ts`) times both apps as a person feels them, on one profile as full as a person's after months
(`full` in `scenarios.ts`: 2,000 tasks and chats, 60 plans up next, conversations of some 280 items, a change of 40
files): typing under a long conversation, a wheel's flick through it, opening a task never opened and going between two,
the finder, a card dragged along its lane, a full board scrolled, sized and its edge dragged, a diff scrolled, the window
sized over it, and an answer coming in to a coordinator. Both are timed alike and from outside, by `seen.c`: real keys and a real pointer in, through the display, and
the pixels that change on it, looked at every 3 ms. So a time is good to some 3 ms. It takes the display, so it brings its own (Xvfb):
Linux alone. `--app native` times one of them beside what `out/budget/feel.json` has of the other, `--only finder,typing`
some of it, and `--shots` saves what each row was taken on.

With no graphics card, as there, each app draws with the processor, Electron only what changed and the native app the
whole window through Mesa's software Vulkan, 13 to 17 ms of all four cores at 1440 by 900. So beside each of the native
app's rows is its own work a frame, what its thread spends to ask, lay out and paint: all that is left of it where a
card draws, and what to compare before and after a change. Where it is wheeled, so is how late each notch left: by what held
the window's thread between frames. Nothing is held to a limit yet.

A computer with a graphics card is measured from inside each app (`inside.ts`, `--inside`; always so on macOS and Windows,
where no program may press on a runner's display or look at it). The same acts come to the window as the system's events
would, and each app says when it handed each frame to the system: the native app's window by its own clock (`felt`,
`crates/app/src/hooks/felt.rs`), Electron's by its compositor's `Swap` in Chromium's trace. A frame counts there whether or
not it changed anything, so a time to the whole is to the last of its fades and compares only with the other app's beside
it, not with Linux's from outside; and neither says when the screen showed it. A letter is timed in both to
the frame it is in, which Chromium's trace follows it to, not to the next of something that moves already. It says what drew, and whether the native
window was the active one: one that isn't draws 30 frames a second at most. Written to `out/budget/feel-inside.json`.
The bar's CPU and memory meter is off in both apps: it fades for a third of a second every few, which by chance fell in
what is timed.
`native-budget`, run by hand with `feel` ticked, takes it on a Mac's runner, whose card is a virtual machine's share of one
(Metal through its paravirtual device), and on Windows', which has none.

### How evenly it moves

Frames can all come on time and what they show still shake, where each has it a little before or after the place it should be at
as the frame is seen: an eye that follows it sees that. `evenness` (`judder.ts`) holds each frame to that place, in both apps by
the same measure, from inside:

- **A trackpad's flick**, over a long thread and a full board. The fingers quicken for 240 ms to 2,400 px a second and let go,
  and what runs on slows as a Mac's does. The pad says so every 8 ms, up to 1.5 off its beat, and is heard 1 to 2.5 later, in
  step with no display. That is a pad's timing as it is taken to be, not as measured on one.
  Settings, the automations page and a tree of files end before it does. Both apps are judged to there, by where Electron's frames
  say the page stood; figures from before 1 January 2027 went on counting past it, in the native app.
- **A motion**, as the finder opens and shuts, and words and marks as an agent answers: the time each frame's motion was drawn at,
  against when the frame is seen.

| Figure | What it is |
|---|---|
| behind | How long after the hand, or the motion's own time, it is seen: the same in each frame, so no judder. In Electron the inspector that sends the events is in it |
| off its place | How far it is from where it should be with that, at the 95th percentile |
| uneven steps, worst step | How much more or less it went than it should have since the frame before, at the 95th percentile and at most |
| missed | The display's frames that went by with none new |
| work a frame | How long the window's thread worked on each, without its wait for the display: the native app's alone |

When a frame is seen is what the display says, where it does (`seen, by the word of` says who: Metal's presented handler). A Mac's
runner has a virtual card that says nothing of it, and there it is the display's next beat after the card was done with the frame,
which is how Chromium has its own presentations on a Mac. On Linux it is the next beat after the window handed it over, which leaves
out what drawing it took, so those figures compare only with the native app's own. Electron's frames and what it scrolled by are
Chromium's trace's (`PipelineReporter`, its compositor's deltas): what the page's own thread draws there may be a frame older.

`--before` measures the native app as it moved before its frames were drawn for when they are seen, in the same program, in a column
of its own. `motions` sweeps each overlay, menu, dialog, panel and change of place, and `screens` flicks through each screen that
scrolls: what to read of them is the work of every frame, and how many took longer than one of 120 Hz has.
`pages`, named by itself, is the few of `motions` that a page's first frame is in, for two builds taken by turns (`heads`).
`flights` is the two that what is read lands in the midst of, a card moving lanes and the changes opening, for the same.

A Mac's runner has a display of 60 Hz. For another rate `display.m` makes a virtual one, says what a display link really ticks at
there, and has the menu bar put on it, so both apps open on it (`rates` of `native-budget`). It is no real one: nothing says how a
MacBook's own, whose rate varies, does.

## Every press

`bun conformance/budget/answers.ts` times each kind of press a person makes, some 80 of them, in both apps on the `full`
profile with ten agents talking: from the button or the key to the first frame that shows what it did, and to the last.
DESIGN's promise is that a press shows its result at once, and this is where it is held to figures: native's first frame at
50 ms at its middle and 100 at its worst, and no slower than Electron's by more than a frame. What is over is said beside its
row, and nothing fails for it.

`answersOf.ts` lists the presses and how each is come to, once for both apps, through the end-to-end specs' driver, by the
names a screen reader hears. `seen.c` presses and looks: before each it watches the window with nothing done, and leaves out
what moves by itself, so a word an agent says isn't taken for an answer; and a control's own pressed look isn't one either,
unless what it does shows on it, as a switch's. `nothing` presses nothing, and has to say so. `--only menus,board` takes some
kinds, `--rounds` how often each is pressed (10), `--shots` what each first press showed. Linux alone, on a display of its own,
some 80 minutes an app: run nothing else meanwhile. Written to `out/budget/answers.json`.

## Launch

`bun run budget:launch` (`launch.ts`, `opening.ts`) times both apps from their program's start, on ten-tasks' profile: until
the window shows, until its first screen is read, and until a press on it does something. The launch's veil is over the first
screen in both, so the press is what a person waits for: it is made again and again until what it opens shows, with neither
driver waiting for its part to be pressable. On Home, whose press goes to its project, and on a project with Home closed,
whose press goes to its settings; cold, with neither V8's compiled code nor Mesa's shaders, and warm. It is held to nothing,
as a runner's times move too much; where native's median is the slower, its line says so.

On 24 December, on Linux with 4 cores and no graphics card, in ms, the medians of 7 warm launches and 3 cold:

| | Electron, cold | Native, cold | Electron, warm | Native, warm |
|---|---|---|---|---|
| The window | 515 | 136 | 433 | 127 |
| Home read | 2,484 | 1,550 | 2,171 | 1,288 |
| Home takes a press | 2,749 | 1,841 | 2,430 | 1,669 |
| A project read | 2,487 | 1,781 | 2,045 | 1,592 |
| A project takes a press | 2,514 | 2,033 | 2,102 | 1,806 |

Native was built as `release` there, not as it ships, and Electron starts through Playwright, whose loader and inspector are
in its times. The agents are the specs' fakes, which say at once who is signed in.

## Reading a result

`out/budget/<scenario>/<app>.json` has every sample: each process's PSS and its parts, its RSS and USS, the
window side alone and its parts, the runtime's PSS, the window and runtime together, the timings, what the
runtime ran on (its Node, its V8, whether V8 compresses pointers there), and whether the compile cache was warm.
The table the run prints has the same, by phase, as the median and the largest of its samples.

## A conversation in use

`LONG_USE_MINUTES=10 ALTHAR_E2E_APP=native bun run test:e2e e2e/longUse.spec.ts` (from `apps/desktop`; `electron` for the
other) uses a conversation of 200 turns for that long: messages sent and queued while long answers stream, reading back,
copying, stopping, looking away. What went wrong is in `test-results/long-use-<app>.txt`. Beside it,
`python3 conformance/budget/use.py <out> <app> 60` writes the CPU and memory of the app's processes each minute.

It was done for half an hour in each on 24 December, at once, on Linux with 4 cores and no graphics card, the runtime
counted with the app (PSS): the native app went from 455 to 477 MB, and Electron from 669 to 857, moving between 672 and
857 on the way as its page collects what it dropped. Nothing went wrong in either.

## A day

`bun run budget:day` (`day.ts`) plays a day in each app, fast, and says what each hour leaves: the end-to-end spec
`longDay.spec.ts`, with three projects and twenty tasks made as it goes, some 25 turns an hour, every task read back over,
changes, settings, the finder, two web pages opened beside a conversation and closed, and a second window. Each hour ends
on Home with all of it closed. `--hours` is how many (2 unless given, two to three minutes each), and `--only` names the
parts to play, to find which of them keeps something. A page takes the native app's engine (`ALTHAR_NATIVE_WEB`). At rest,
at each hour's end, the native app is held to 70% of Electron's; a step that went wrong fails it too, as what wasn't opened
holds nothing. CI plays two hours, without web pages. Written to `out/budget/day.json`.

Eight hours on 24 December, on Linux with no graphics card, in MB, the window side alone, and of it what is its own (`anon`):

| | Electron | Native |
|---|---|---|
| The day begins | 399 (196) | 231 (78) |
| At rest, after 1 hour | 503 (285) | 295 (115) |
| At rest, after 4 | 522 (304) | 314 (131) |
| At rest, after 8 | 541 (323) | 341 (158) |
| A page open, hour 8 | 541 (315) | 667 (274) |
| 5 s after the last page closes | 528 (298) | 593 (255) |
| Two windows, just after | 569 (336) | 616 (262) |

Both grow by 5 to 6 MB an hour there: natively the window's one process, in Electron its renderer. A profile of the native
heap at each hour's end found two causes in it that weren't the day's work. A composer kept itself, through what Enter does
in its field, and with it its words as laid out and all its handlers hold: every one drawn, some 80 after three hours. And
the styles worked out were kept up to 8,192, some 19 MB, then dropped all at once. Both are mended, and the same day leaves
145 MB of its own after 8 hours where it left 158, from the same 115 after the first.

The 4 MB an hour left is the work: some 1 MB for the 15 turns of the three projects' conversations, about 70 KB each for its
words, its parts and how it is laid out, for as long as its screen is kept; the rest the tasks, on Home and the boards, and
the allocator's pages that something small still stands in. Without it, the same screens, finder, pages and second windows
for eight hours (`--only screens,finder,pages,window`) leave the window flat: 111 MB of its own after the first hour, 110
after the eighth.

The runtime, the same program in both apps, is counted apart. Its V8 heap, collected, went from 71 MB after the first hour
to 84 after the seventh, some 2 an hour and nearly half of it code compiled as it is first used. In the day without work it
held 141 MB after the first hour, 149 by the sixth, and 164 at the eighth, which isn't explained.

One arena for every thread rather than glibc's one for each would take 6 to 8 MB off, at the price of the threads waiting on
each other, so it isn't set.

A page is where native is the heavier, by a Chromium of its own, and only by that Chromium's program, which is mapped from
its file and dropped first where memory is short: of what is written, native holds less with a page open too. A plain page
costs the helper 97 MB written: 35 in the browser, 17 in the page's own process, 17 in the network's, 13 in the two that
start others, 9 in the one that draws. About 48 of the 97 is the program's own tables, written again by each process as it is
placed in memory. No switch tried moved the total by more than 2 MB: Chromium's own services and features off, one raster
thread, no partial raster, one process per site, the drawing in the browser's process, V8 at its smallest. The graphics
process, the spare page's and Chrome's own extensions were off already. Closing the last page gives its process back within
5 s, some 60 MB, and the rest 30 s after.
