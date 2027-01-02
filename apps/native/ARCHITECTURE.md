# The native app — Architecture

Althar's desktop app in Rust, on GPUI. Why it is so, and what was decided on the way, is [the plan](../../docs/plans/native.md); this says how it is, and where a change goes. [AGENTS.md](../../AGENTS.md)'s rules for the desktop's window hold here too, and so does [The UI is instant](../../docs/decisions/foundations.md#the-ui-is-instant).

- **Owner:** Repository maintainers
- **Consumers:** people using Althar.
- **What it stands on:** Althar's runtime, the same program the Electron app runs, started by the shell and spoken to over the contract. The TypeScript packages stay the source of the tokens, the styles, the words, the contract and the kit's stories: what the crates take from them is generated, and checked against them.

## The crates

Each depends only on those above it in its group, and on the groups before.

| Crate | What it is |
|---|---|
| **Generated from the TypeScript** | |
| `tokens`, `words`, `contract` | the kit's tokens, every word a person reads, and the wire's types with the transport its calls go over. Their `generated` files are never edited |
| **What the app knows, with no GPUI** | |
| `store` | the objects a workspace sends, the collections screens hold, and the presses shown until what they caused arrives |
| `client` | the workspaces the app is connected to: each one's store, its calls, the reads beside the store (`reads`), and a press (`Press`, `Presses`) |
| **What it is drawn with** | |
| `kit` | the theme, text, motion, the engine that reads the CSS modules (`css`), the foundations and the primitives |
| `kit-reads`, `kit-thread`, `kit-composer`, `kit-board`, … | the kit's parts by area, each on `kit`, and on `kit-reads` where it draws a thread's text. `kit-coordinator` also stands on `kit-thread`, and `kit-screens` on the areas its screens are put together from |
| `terminal`, `web`, `web-view`, `web-helper` | a terminal, and Chromium for what is a web page: the browser, an artifact's page, a diagram |
| **The app** | |
| `window` | every screen: what it shows, and how it is drawn |
| `shell` | what the system gives: the runtime's process, files, notifications, the tray, updates, speech, other computers |
| `app` | the program: it opens the windows and gives `window` its port to `shell` |
| **For checking** | |
| `gallery`, `case` | the kit's stories drawn headless, and a frame read as the conformance suite reads it |

`window` never names `shell`, nor `shell` `window`: what a screen needs of the system is a method of `Host` (`crates/window/src/host.rs`), which `app` answers and a test fakes. GPUI is vendored with patches ([its README](vendor/README.md)).

## The window

| Folder of `crates/window/src` | What goes there |
|---|---|
| `features/<area>/` | a screen, and what only it uses |
| `shared/<area>/` | what two features use |
| `data/` | what a screen holds of the store, and a setting (`Setting`) |
| `navigation/` | where the window is, its tabs, and what it keeps drawn |
| `state/` | what the window keeps on disk (`Saved`), under the keys Electron's window used, so what a person had moves across |
| `views/` | the window itself, and what every view stands on: its scope, where it goes (`Goes`), the brands' marks |
| `model.rs` | what a view model stands on: `Scope`, `State`, `Task` |

**A model and its view are two files.** A model (`model.rs`, or what it is of) works out what a screen shows and does what is pressed. It never names GPUI, and is tested without a window. Its view (`view.rs`, `*_view.rs`) is behind the `views` feature and draws what the model gives on the kit's parts. CI builds the crate without its views, so a model that reaches for GPUI fails there.

So a model can't name the kit's types either. Where a part takes a value of the kit's own, the model gives one of its own and the view hands it over, in a `match` or a `kit.rs`: the compiler then says what a new variant needs. A list of names alone may go by `shared::thread::kit::same`, which gives none for a name the kit doesn't have.

**Data goes one way.** The runtime's feed moves the store and the reads; they tell the scope of each screen that watches them; the screen draws. A press goes back through the store or the reads, which show it at once.

**Nothing waits on the window's thread.** A file, a program, a picture's decoding or a long search runs on a thread or executor of its own and is awaited. A lock held across such work is the same mistake.

**What another program sends never ends the app.** A value the runtime, a file or a person gives is read with a fallback. `expect` is for what this code itself made, a pattern above all, and says what it relies on. A pattern is compiled once (`LazyLock`).

### A screen

1. Its model is a struct made with a `Scope`, which its work runs on and which tells the view it changed. It holds what it reads: a `Watch` of `workspace.reads()`, or a selector of the store with its `data::Holds`. It never reads the clock or spawns but through its scope.
2. Its view is an entity that owns the model (`views::live::scope`), drawn with `Module`s of the same CSS the Electron window reads.
3. `views/window.rs` makes it for its place (`navigation::Place`), and keeps it drawn while hidden. It is told so (`set_shown`): hidden, it lets its collections go and reads nothing.

[`shared/instructions`](crates/window/src/shared/instructions/model.rs) is a small one from end to end: a read, a press that is taken back where it is refused, its view, and [its tests](crates/window/tests/instructions.rs).

**A screen with a conversation** stands on `shared/conversation`, and never copies it: `Conversation` for the thread and what the person does in it, `Lead` for who leads it, `composer` for what its composer sends, `earlier` for scrolling back. `shared/thread` makes its items into blocks and draws them; an artifact opens beside it through `features/canvases/beside.rs`.

### A call

The call is the contract's ([Adding a call](../../packages/contracts/ARCHITECTURE.md#adding-a-call)). `bun run contract` here then gives its types. A read is a function in `crates/client/src/reads/keys.rs`, by the key the feed's rules know it by. A change is one of three presses, each made with what it shows, so none is sent before it shows:

- on the store's objects, `workspace.press(Press::<calls::X>::new(payload, edits))`;
- on what is read or held beside them, `Presses`, with `Pressed::new(show, send, back)`;
- on one of Althar's settings, `data::Setting::change`.

What failed is taken back, and said where it was pressed by its code (`failed.words()`), never by its message. An older workspace may not have the call: `workspace.calls().can_call(tag)`.

### A setting

Its field is the contract's, its row is in `features/settings/sections_view.rs` or its section's own view, and its change is a few lines in `features/settings/choices.rs` on `data::Setting`. A choice only this computer keeps is a preference of the shell's (`crates/shell/src/preferences`), read through `Host`: what acts on it asks for it as it acts, and never keeps a copy.

### Words

Every word a person reads is a key of `@althar/words`, read by the same path (`words().app.…`) after `bun run words`. None is written in Rust.

## The kit

A part's look is its CSS module, the web kit's own file: `bun run css` compiles them. What is written in Rust is its element tree, its props, its behaviour and its words. [The kit's guide](crates/kit/PORTING.md) says how, what the engine doesn't draw, and how a part's stories are registered in the gallery. A new part goes in the crate of its area, takes plain data and closures, and knows nothing of the store.

## The vendored patches

As counted on 24 December 2026 (`vendor/patches` has today's): 187 patches on 13 vendored crates, 35,564 lines added and 4,453 taken out. Ten of them (107, 74, 184, 60, 181, 73, 129, 43, 69, 160) are 41% of what is added. The next maintainer carries fewer only as GPUI, Taffy and gpui-base take some. Each was tried alone on the crates as published:

| What it is | Patches | Lines added | Apply alone | Could it be offered |
|---|---|---|---|---|
| **A fault of the crate's own**, which any app on it meets | 62 | 5,243 | 31 | Yes: 30 as they are, the rest once what they stand on is in, or written again without it |
| **Something it lacks**: letter-spacing, round clips, blur, scrollbars, drags to other apps, a part of a frame kept | 91 | 27,141 | 21 | Only once its maintainers agree on the interface, a few at a time |
| **Chromium's way** where the crate has one of its own: boxes in 64ths, where a line breaks | 16 | 2,025 | 5 | Only behind a choice an app makes, as it moves every other app's pixels |
| **For this app's tests**, and for building the patched crates together | 18 | 1,155 | 8 | No |

The 30, some 1,600 lines, by where each would go:

| Crate | Patches |
|---|---|
| `taffy` | 33, 53, 57, 78, 79; then 125 and 158, which apply after them |
| `gpui` | 12, 24, 71, 75, 91, 169 |
| `gpui_platform_linux` | 76, 94, 115, 131, 174, 175, 190 |
| `gpui_platform_macos`, `gpui_platform_windows` | 83, 119; 22, 28, 191 |
| `gpui_renderer_wgpu`, `gpui_renderer_d3d11` | 41, 185, 189; 63 |
| `gpui-base` | 42, 52, 141 |

The 31st, 34, applies too, but its test reads what patch 2 keeps. With the 30 taken and Taffy's two after them, 155 are left. Start with Taffy's: they are CSS's own rules, each has its test, and nothing else has to be in first.

All of them but the last three (189, 190, 191), and Taffy's two, were put on the published crates together, with nothing else of ours, and the crates' own tests run on Linux: `taffy` (176), `gpui` (556), `gpui_renderer_wgpu` and `gpui_platform_linux` pass whole, and `gpui-base` but for one of 2,194: 52's own, which holds a float to its last bit until 138 mends that line, so that line goes with it. The last three, and those for a Mac and Windows (22, 28, 63, 83, 119), apply and weren't built apart.

Whether the projects have mended any of them since the pinned versions wasn't looked at: look before offering one. A patch offered is published under the owner's name, so the owner decides.

Since that count, 232 and 233 mend another fault of GPUI's own: on a Mac, frames kept the main queue from its turn, and a window stood still for up to a second after a scroll. Neither has been tried alone on the crates as published.

What the projects ask, read on 27 December 2026:

- **GPUI** ([its guide](https://github.com/zed-industries/gpui/blob/main/CONTRIBUTING.md)): it has a repository of its own now, and takes no change to its public API without a discussion first. The author signs its Contributor License Agreement. An agent may write the code, open the pull request and mend its checks, but the author has to understand the work, and answers reviewers in their own words: one whose discussion reads as an agent's may be closed.
- **GPUI Kit** ([its guide](https://github.com/longbridge/gpui-kit/blob/main/CONTRIBUTING.md)): welcomes code written with AI, all of it even, where the author has reviewed and tested it. One pull request does one thing.
- **Taffy**, **cosmic-text** and **AccessKit**: not read yet.

## How each is checked

Everything runs from `apps/native`, always `--release`, with one `CARGO_TARGET_DIR`.

| What | How |
|---|---|
| What is generated | `bun run tokens:check`, `css:check`, `words:check`, `contract:check`, `refusals:check`, `store-vectors:check` |
| A model | `cargo test --release -p althar-window`. A test stands on `tests/support`: a workspace in small, its calls answered as the test says, and a clock it steps. It never sleeps |
| A part of the kit | its crate's tests, then its stories against the web's: `althar-gallery capture`, and `bun run compare` ([the suite](conformance/README.md)). `accepted.json` holds only what two engines can't close |
| A screen | the desktop's end-to-end specs, `apps/desktop/e2e`, which run on either app: `ALTHAR_E2E_APP=native`. A spec says what Electron does; it isn't changed to suit this app |
| Memory and frames | `bun run budget` and `budget:frames` |
| Style | `cargo fmt --check`, and `cargo clippy --release -p <crate> --all-targets -- -D warnings` |
| The vendored crates | `python3 vendor/vendor.py --check` |

What only the specs need (a stand-in, a probe) is behind the `test-hooks` feature. A release never has it.
