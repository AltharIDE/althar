# The native app: hand-off

Written on 27 December 2026, for whoever takes the native app from here: the owner, a maintainer or an agent. It says what there is, how sure
we are of it, how to work on it, and what is left, in the order it matters. Where another document has the detail, this links to it.

## In short

- **What it is.** Althar's window, kit and everything Electron's main process did, rewritten in Rust on [GPUI](https://gpui.rs). Every section
  of the app is ported.
- **What it isn't.** The runtime is still TypeScript on Node, the same program the Electron app runs. Its own rewrite in
  Rust goes on beside this one ([where it stands](runtime.md)) and nothing here waits for it. The agents' adapters stay on Node too.
- **Where it is.** On one branch, `claude/busy-bardeen-0ie3jc`, as the draft [#1617](https://github.com/AltharIDE/althar/pull/1617). Main has
  none of it, and no release carries it.
- **How sure we are.** Its tests pass on macOS, Windows and Linux. No one has yet confirmed the last version on a real Mac, on a real Windows
  computer, or with real accounts from start to end. That is the next thing to do.
- **What's next.** Try it by hand, land it in three pull requests, release one last Electron version (0.14.0), then the first native one (0.15.0).

## Where it stands

### What passed

The specs last ran whole on `807f4b45c`, the packages on `65615618c`, and web content and memory on `a00e092ae`. Between the three the app
changed only in rare faults of its updater, and in how it hears the runtime start and end.

| Suite | Result | Run |
| --- | --- | --- |
| End-to-end, macOS | 379 passed, 34 skipped | [native](https://github.com/AltharIDE/althar/actions/runs/52159198204) |
| End-to-end, Windows | 371 passed, 42 skipped | the same |
| End-to-end, Linux | 421 passed, 37 skipped | the same |
| Packages: installed, opened, updated, moved to from Electron, taken away | passed on all three | [native-package](https://github.com/AltharIDE/althar/actions/runs/52145366214), on `65615618c` |
| Web pages and canvases | passed on all three | [native-web](https://github.com/AltharIDE/althar/actions/runs/52094361512) |
| Memory beside Electron's | passed on all three | [native-budget](https://github.com/AltharIDE/althar/actions/runs/52094356898) |

- **None needed a second try.**
- **What is skipped** is mostly what a system hasn't got (the menu bar off a Mac, a Linux desktop's settings portal), or what a runner can't do.
- **Rust's own tests** passed on Linux that morning: 1,959 of the kit's, 1,811 of the window's, the client's and the store's.
- **The kit beside the web's** (26 December): 3,117 stories compared at 1x. In light 3,044 pass, 45 are accepted with a reason and 28 differ; in dark
  3,043, 48 and 26. They differ mostly by a frame early or late, the gallery's own drawing, or a spot barely seen. [Each is listed](engine-left.md).

### Memory

On GitHub's runners, 1 January, in MiB, the median of three samples, with the functions' order recorded anew ([run 53146702595](https://github.com/AltharIDE/althar/actions/runs/53146702595),
macOS and Windows by its second try). Native is on the runtime in Rust as it ships, Electron on the TypeScript's. The limit, 45% of Electron's, is on what was rewritten: the app without its runtime.

| | Electron | Native | | With the runtime: Electron | Native |
| --- | --- | --- | --- | --- | --- |
| Ten tasks open, macOS | 203 | 68 | 33% | 316 | 89 |
| Ten tasks open, Windows | 160 | 61 | 38% | 262 | 82 |
| Ten tasks open, Linux | 356 | 125 | 35% | 470 | 269 |
| A conversation of 282 items, Linux | 343 | 120 | 35% | 456 | 263 |
| The same, scrolled through, Linux | 378 | 142 | 38% | 501 | 288 |

- **The runtime is now the smaller part.** With ten tasks it holds 21 on a Mac, 20 on Windows and 73 on Linux, against Electron's 113, 102 and 140. On the TypeScript's, on
  27 December, native with its runtime held 200, 200 and 415.
- **The functions' order is worth its while on Linux:** with one 67 changes old, hours before, native without its runtime held 146 with ten tasks and 138 with the conversation.
- **Each system counts its own way,** so compare across a row, never down a column. Linux leaves out the software graphics driver, which only a
  computer with no graphics card needs; the figures with the runtime have it in.
- **With a web page open native is the heavier,** by a Chromium of its own, which goes 30 seconds after the page is closed.
- **Over a day** (`longDay.spec.ts`), two hours of it on Linux, without its web pages, at rest: native without its runtime holds 187 as the day begins, 244 after an hour and 253 after two,
  Electron 385, 471 and 486. Not played for longer.

### How it feels

The owner found it choppy on a Mac, and that was real. What was mended, as measured on GitHub's Mac runner, in ms of the app's own work a frame:

| | Before | After |
| --- | --- | --- |
| Moving around a task's graph | 100 to 130 | about 4 |
| Sizing the window over a full board | 27 to 37 | 8 to 11 |
| Dragging the edge between the conversation and the board | about 6 | about 7 |

- **Gone too:** the automations page redrawing 60 times a second with nothing moving, and the window standing still for up to a second after a scroll.
- **Electron still shows more frames** while the window is sized over a very full board.
- **Less smooth than Electron on a Mac**, the owner found on 30 December, in scrolling and in what moves. Being mended on `claude/native-p3-smooth`, which has a
  measure of how evenly things move, at 60 Hz and on a runner's virtual display of 120:
  - Mended there: what moves was drawn for when its frame was begun rather than when it is seen, a trackpad's steps were added as they came, two in one frame and none in the next, and a
    display of 120 Hz was never asked for all of its frames. A flick's uneven steps on a Mac at 60 Hz went from 14.9 to 4.7 px in a long thread and from 11.2 to 1.7 px on a full board; at
    120 Hz from 14.3 to 10.3 and from 8.7 to 2.1.
  - Still to mend: a menu, dialog or the finder draws the page around it again for each frame it opens in, 29 to 38 ms where 120 Hz leaves 8; and some 7% of a long thread's frames end late.
  - Measured on 2 January in CI, both apps on one Mac at 120 Hz while agents work (run 53282862750): fewer late frames than Electron in
    every scroll, the finder and a card's flight; more in the changes as they open (72% against 34%), and in sizing over a diff (a frame
    every 26.9 ms against 16.4, run 53282860523). What is left of the two:
    - **The changes as they open.** Every file's row is drawn anew twice though it looks the same: as the entrance ends, for what carried it
      (`Place::carried`), and as the list starts to draw past what shows of it (`cut`, `content_mask`), which `Window::travel_to` refuses a part
      drawn with no cut. `Scene::replay_moved` moves only what was kept as `Cut`. The second and third frames build the bar, the header and the
      screen again for what the first read and then changed.
    - **Sizing over a diff.** No row is drawn for nothing any more (patch 276); what is left is building, layout and text, spread thin.
      The screens built for speed rather than size draw 7% faster, for some 13 MB: not taken.
- **Not known:** how it feels on a real Mac at 120 Hz, under a real trackpad.
- **On Linux with no graphics card,** two presses were slower than Electron's when last timed, on 25 December: a change of text size (152 ms to
  102) and starting a chat (115 to 49).

## What no machine has checked

This is the largest risk left. None of it can be done from CI.

1. **A Mac:** the graph, sizing the board and the automations page feel smooth; the island sits in the real notch; the keychain's question no
   longer cuts into the opening animation; the built-in browser starts; the microphone; a screen reader.
2. **Windows:** a few minutes of ordinary use; notifications; SmartScreen on the unsigned installer; the microphone.
3. **Real accounts:** sign in, send a message, and take one task from its first message to its merged pull request. The specs' agents are stand-ins.
4. **The update from Electron with Althar's real signature,** which only a signed release has.
5. **A long real day:** a laptop asleep and awake, a second monitor plugged in and out, the Wi-Fi gone and back.

The whole lists are [what only a person can try](../native.md#what-only-a-person-can-try) and [the ten minutes on the draft](switch.md#4-what-each-person-gets).

## Try it

It needs Node 24, Bun, Rust, CMake and Ninja, and says which is missing. The first line drops commits of your own on that branch.

```bash
git fetch origin && git checkout -B claude/busy-bardeen-0ie3jc origin/claude/busy-bardeen-0ie3jc
```

```bash
bun install && cd apps/native && bun run app
```

**It opens on your own Althar's data,** as the Electron app does. `ALTHAR_PROFILE=<folder> bun run app` gives it a folder of its own to try in.

The first build takes long, as it builds GPUI and the helper that draws web pages. The engine for pages, Chromium's, is fetched the first time a page opens.

## How it is made

[The architecture](../../../apps/native/ARCHITECTURE.md) is the one to read before changing anything. What to hold in mind:

- **One process, and the runtime beside it.** The native process has the window, the tray and the system's services. It starts the runtime on
  Node and speaks to it over the contract, as any client does. Web pages and canvases are drawn by a helper with Chromium in it, only while one is open.
- **The TypeScript stays the source.** Words, tokens, styles, the contract and the stories are generated from `packages/`, never written twice.
  A part's look is still its CSS file, read by a small CSS engine of ours; its structure and behaviour are Rust.
- **A screen is two files:** a model, which knows nothing of GPUI and is tested without a window, and a view that draws it.
- **What changed is what is drawn.** A part made with `css::kept(id, key, draw)` is drawn again only when its key, its place or what is round it
  changes. What the key leaves out goes stale on the screen: the first thing to suspect where something doesn't update.
- **GPUI is ours to carry.** 14 crates are vendored with 229 patches. That is the largest standing cost of this app.

| | Lines |
| --- | --- |
| Rust in `apps/native/crates` | 831,000 |
| of which generated | 83,000 |
| of which files of tests alone, and the gallery | about 150,000 |
| Vendored Rust, most of it theirs | 612,000 |

### What was decided, and why

| Decision | Why | By |
| --- | --- | --- |
| The runtime ships on Node, and so do the adapters | The window was where the memory was, and one rewrite at a time. The runtime's own rewrite goes on beside it since 28 December, and nothing here waits for it | the owner, 21 and 28 December |
| All three systems switch at once | One app to keep, not two | the owner |
| Our own kit on gpui-base, not gpui-component's | Its look can't be changed enough to be Althar's | [the plan](../native.md#the-kit) |
| Chromium for pages, the same on every system, fetched on first use | Three systems' own web views would each have faults only a person at that machine finds | the owner, 21 December |
| The web engine stays on its makers' server | It still serves its builds of 2016; an update can move the app to a copy of ours | the owner, 27 December |
| The memory check leaves out Linux's software graphics driver | A computer with a graphics card never loads it | the owner, 22 December |
| Styles read while the app runs, for now | It let the port keep the kit's CSS; the build-time way is kept as a stretch | the owner, 21 December |

## Work on it

Everything runs from `apps/native`, in release builds.

| To | Run |
| --- | --- |
| Build and open it | `bun run app` |
| Test a crate | `cargo test --release -p althar-window` (or `althar-kit`, `althar-store`, …) |
| Check what is generated | `bun run generated:check`; mend one with its generator, such as `bun run words` |
| Lint | `cargo fmt --check`, `cargo clippy --release -p <crate> --all-targets -- -D warnings` |
| Check the vendored crates | `python3 vendor/vendor.py --check` |
| Compare a part with the web's | [the suite's guide](../../../apps/native/conformance/README.md#running-it) |
| Memory, and feel | `bun run budget ten-tasks`, `bun run budget:feel` ([guide](../../../apps/native/conformance/budget/README.md)) |

The end-to-end specs are the desktop's own, `apps/desktop/e2e`, and run on either app. Build the app for them, then from `apps/desktop`:

```bash
ALTHAR_E2E_APP=native ALTHAR_NATIVE_APP=<target>/release/althar-native bunx playwright test e2e/that.spec.ts --workers=1 --trace off
```

The same on the runtime in Rust, built and started in the TypeScript's place, with nothing named for those held to pass there
(`apps/runtime/specs.json`), or by name:

```bash
bun run specs:rust home goals
```

On GitHub, by hand. The first takes about 80 minutes, the packages 95, memory 55, web content 25:

```bash
gh workflow run native.yml --ref <branch>
```

```bash
gh workflow run native.yml --ref <branch> -f specs="browser thisComputer" -f systems='["macos-15"]'
```

`-f rust=true` runs the specs named, or all of them, on the runtime in Rust. `specs` takes the names of specs and nothing else: an option such as `--repeat-each` stops the run. `built=<run id>` reuses that run's build of the
app where only specs changed since.

**Learnt the hard way:**

- **What Electron gains, native owes.** While both exist, `native-generated` and `parity.test.ts` name what main changed that native hasn't.
- **Use one target folder a checkout.** Cargo takes another checkout's build for its own. A full one is tens of gigabytes, and the window's tests
  take 10 to 30 minutes to build on four cores.
- **Never change an end-to-end spec to suit the native app.** It says what Electron does. Mend a spec only where the fault is its own.
- **Three specs fail in a bare container** (`computers:29`, `pairing:76` and `:79`) and pass on GitHub's Linux.
- **Record the functions' order again** (`bun run order`, on Linux, or the copy a `native-package` run leaves) when a budget says over 3% of it is gone. Old, it costs memory.
- **CodeQL is red on the pull request, with 58 alerts.** Each was read and is a false one, [explained there](https://github.com/AltharIDE/althar/pull/1617#issuecomment-7916543399).
  Only another count needs work.

### The branches

| Branch | What to do with it |
| --- | --- |
| `claude/busy-bardeen-0ie3jc` | The one that counts |
| `claude/native-*` | **Never merge one.** All that mattered is in the branch above, checked commit by commit today. Its commits were made again under the owner's name, so a merge brings back some 4,500 old ones. They can be deleted |
| `claude/runtime-r0-*` | The start of the runtime's rewrite, carried onto this branch on 28 December: safe to delete |
| `claude/fixes-0.13.1` | One mend of the Electron app that main lacks: a graph's markers take the room their words do (`aca69080a`) |

`land/shared`, `land/native` and `land/runtime` aren't on GitHub. `node apps/native/scripts/landing.ts HEAD` makes them here
in a minute.

## From here to everyone's computer

[The switch](switch.md) has every step, tried, and how to take it back. In short:

1. **Try it by hand,** as above. Nothing after this is worth doing on an app its owner hasn't used for a day.
2. **Cut a branch for Electron's patches first,** so a fix to 0.13 can still go out without the native app's code:
   `gh workflow run cascade.yml -f cut=release/0.13 -f at=v0.13.1`. It isn't cut yet.
3. **Land it in three pull requests,** `land/shared` (some 1,100 files, what both apps share), then `land/native` (some 3,900), then `land/runtime` (some 1,900, the runtime in Rust). Releases stay Electron's after them.
4. **Release 0.14.0, the last Electron version.** It is the bridge: it alone knows how to try the native app unseen, and stay where it can't open. From
   there to 0.15.0, main takes no database migration.
5. **Release 0.15.0,** the first native one: a pull request that sets `firstNative` in `apps/native/release.json`, the four suites whole on that
   commit, the tag, the draft tried by hand, a pre-release, then the latest. It reaches every open Althar within four hours.
6. **To stop it,** make 0.14.0 the latest release again: a minute. Whoever has the native app already is reached by any newer version.

## The owner's to decide

**Before it lands**
- When to land it.
- Who dismisses the 58 alerts, and whether CodeQL should skip `apps/native/vendor`, which needs its advanced setup.
- Whether commits should go unsigned. They are under the owner's name, but signed by the machine that made them, so GitHub marks new ones "Unverified".

**Before 0.14.0**
- How long 0.14.x is patched for computers the native app can't open on: macOS before 13.5, or a Linux older than glibc 2.34.
- Whether Electron goes on shipping the grammar that colours GLSL, whose project states no licence. The native app leaves it out.

**Before 0.15.0**
- Whether a pre-release is enough of a gate. No share of people can be tried first without more work.
- What is bad enough to stop the release: worth writing down before it is out.
- Whether a web page beside a conversation may go on reaching this computer and its network without asking, as in Electron.
- Two of the repository's variables, the public ids of Althar's apps, for either runtime. `ALTHAR_TRELLO_CLIENT_ID` isn't set, so Trello has no
  sign-in in the browser, only a key and a token: it takes an app registered with Trello. `ALTHAR_GITLAB_CLIENT_ID` was pasted with curly quotes
  round it, which go to GitLab as a part of the id: set it again without them. The other three are set, and Copilot's is in the code.

**What the app does, whenever**
- Videos and sound in H.264 and AAC, so most `.mp4` and `.m4a` files, don't play: it takes a licence.
- A word at a time in Chinese and Japanese takes a list of 2 MB.
- Dictation hears what other apps play through the speakers.
- On Linux with no desktop portal there is no file picker, and the app says what to install.
- A link with a name in it (`https://me@host`) isn't opened, on purpose.

## What is known and left

- **Small gaps beside Electron** are in [what the native app doesn't do yet](left.md), a line each.
- **Faults the runtime has, in both apps:** no worker can be added where IPv6 is off, "Copy to this computer" leaves out what a worker hasn't
  committed, Home waits for git after a launch ([both told here](../native.md#where-it-stands)), and a merge on hold doesn't hear that it was merged by hand.
- **One fault of the updater's,** unlikely: with two profiles open, one's newer update takes away the one the other held ready
  ([the review's last list](review.md#left)).
- **Home redraws with every change of the store.** What it draws is kept, so it costs little, but it could be asked for less.
- **Some 20 files of over 2,000 lines** wait to be split, by what each part does, once nobody else is on them. `left.md` names them.
- **The pull request is too large for GitHub** to run every workflow on, which is why it lands as two.

## After it ships

1. **Offer patches upstream,** to carry fewer. About 30 mend the libraries' own faults and apply alone: Taffy's first.
   [Which, and what each project asks](../../../apps/native/ARCHITECTURE.md#the-vendored-patches). GPUI wants its agreement signed and its
   author to answer reviewers in their own words. Look first whether they have mended them since.
2. **Take Electron out:** `apps/desktop`'s renderer and main, once 0.14.x is over. The kit in `packages/ui` stays as long as its CSS, its stories
   and the web are read from it.
3. **Resolve styles as the app is built,** the owner's stretch, kept on 21 December with [the notes for it](../native.md#where-it-stands). A misspelt class
   would then fail to compile, and less would run in the app. Measure what the engine costs first.
4. **The runtime in Rust,** under way: [its plan, and where it stands](runtime.md). It is now where most of the app's memory is.
5. **Many people, many places.** The store already reads every screen from a synced feed, for [the sync plan](sync.md). Still open:
   the store encrypted on disk, how many workspaces stay connected, and whether the phone takes the Rust store.

## Read in this order

1. This.
2. [`apps/native/ARCHITECTURE.md`](../../../apps/native/ARCHITECTURE.md): where a change goes.
3. [The switch](switch.md): the release, and the way back.
4. [What is left](left.md), and [the stories that differ](engine-left.md).
5. [The plan](../native.md): the reasons, the budgets, and what was found on the way. Its early parts are from 20 December, before any of it was built.
6. When you need them: [the conformance suite](../../../apps/native/conformance/README.md), [the vendored crates](../../../apps/native/vendor/README.md),
   [the shell, line by line beside Electron's](shell.md), [the reviews and what each found](review.md).
