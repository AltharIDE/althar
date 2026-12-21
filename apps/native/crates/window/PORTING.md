# Porting the window

> How a feature of the renderer (`apps/desktop/src/renderer`) becomes a feature of the native window, and how it is shown
> to work. Read [the plan](../../../../docs/plans/native.md), [the renderer's inventory](../../../../docs/plans/native/renderer.md)
> (its section 3, the data layer, at least), [AGENTS.md](../../../../AGENTS.md)'s rules for the renderer and
> [The UI is instant](../../../../docs/decisions/foundations.md#the-ui-is-instant) first, and
> [the kit's porting guide](../kit/PORTING.md) for the parts a view draws. Every porting agent follows this; change it
> here, not in a brief.

The shape stays the renderer's: a screen is a view model (its hook) and a view (its `*View.tsx`) on the kit's parts; it
reads its workspace's store through selectors and what isn't the store's through one cache of reads; it changes anything
only through a press, which shows first. What changes is the language, and what only served React and Chromium.

## Where things go

| The renderer | The native app |
|---|---|
| `features/<area>/` (route, `use*.ts`, `*View.tsx`) | `althar_window::features::<area>` (`crates/window/src/features/<area>/`): one module per TS file, snake_case, the view in a file of its own beside its model behind `#[cfg(feature = "views")]` |
| `shared/<area>/` | `althar_window::shared::<area>`, the same way |
| `data/client.ts`, `data/reads.ts`, `data/feed.ts`, the live lane, `newProjectId`, `canCall` | `althar_client`: `Calls`, `reads::{Reads, keys}`, the feed, `live`, `ids` |
| `data/press.ts` (`usePress`) | `althar_client::Presses` (`pressing.rs`) |
| `data/synced.ts` (`synced.press`, the store's views) | `althar_client::Workspace::press` with `althar_client::Press`; selectors from `althar_store::screens` |
| `data/synced.ts`'s `useHeld` | `althar_window::data::Holds` |
| `data/*` that only the window uses (read ahead, merges, models shared by pickers, `useGoneAtOnce`, …) | `althar_window::data` |
| `features/settings/setting/useSetting.ts` | `althar_window::data::Setting` |
| `features/tabs`' state (`tabs.ts`, `store.ts`), `kept.ts`, `router.tsx`'s pending | `althar_window::navigation` (`tabs::Tabs`, `kept`, `timing`) |
| `localStorage`, `sessionStorage`, IndexedDB | `althar_window::state` (what the window keeps on disk, moved from Electron's profile once) |
| `window.althar` (the `Host`, `data/Services.tsx`) | `althar_window::host::Host`: the window's port to the shell, faked in tests |
| `@althar/ui/<area>` | `althar_kit` (primitives, foundations) and `althar_kit_<area>` ([the kit's guide](../kit/PORTING.md)) |
| `@althar/words` | `althar_words::words()`, the same path in snake_case (`words.app.conversation.instructionsSection.project.title` is `words().app.conversation.instructions_section.project.title`) |
| `@althar/contracts` | `althar_contract`: every call's types (`calls::SetInstructions`, `SetInstructionsPayload`), generated |
| `apps/desktop/tests/renderer/<path>/<file>.test.ts(x)` | `crates/window/tests/<area>_<file>.rs` (or `crates/client/tests/…`), each test named as the TS one in snake_case; a pure helper's cases beside it in `#[cfg(test)] mod tests` |

A hook's file (`useX.ts`) is the module `x`; one that would have its folder's name (`instructions/useInstructions.ts`) is
the folder's `model.rs`, and its view the folder's `view.rs`. A file split for its length goes by what each part does. A module never re-exports another area's parts to pass names on:
its `mod.rs` names its own.

## A view model

A hook becomes a struct made with a [`Scope`](src/model.rs), and what the hook returns becomes its methods. Nothing in a
view model reaches for GPUI: the crate builds without it (`--no-default-features`), and so a view model that does fails to
build.

| The renderer | Here |
|---|---|
| `useState`, `useRef` | a field of the model's `State<T>`, read with `get()`/`read()`, changed with `update()`/`set()`, which tell the view |
| `useQuery(reads(client).x(…))` | `workspace.reads().watch(&keys::x(…), shown, move \|\| scope.changed())`: a `Watch<T>` the model owns; `data()`, `failed()`, `reading()` |
| `useView(synced.screens.board(id))` | `workspace.synced().store().screens().board(id).read(&snapshot)`: the same `Arc` while what it reads is |
| `useHeld(synced, keys…)` | `data::Holds`, set to the keys it shows, released as it hides and as it goes |
| `useMemo` | `model::Memo`, keyed by `model::Same(arc)` for what a selector gave |
| `useEffect` that subscribes or polls | a handle the model owns: a `Watch`, a `Task` from `scope.spawn(…)`, stopped as it is dropped |
| `useCallback` intent | a method taking `&self` |
| `void client.x(…)` after a change | a press (below) |
| `messageOf(failure)` | `failed.words()` (`althar_client::Failed`) |
| `refusedAs(failure, 'Code')` | `failed.error().code` matched against `althar_contract::ErrorCode`, or `refusal_of(failed.error())` |
| `canCall(client, 'GetX')` | `workspace.calls().can_call(tag)` |

The scope is what the model's work runs on (the app's executor and clock, a test's `TestRuntime` in a test) and how it
tells its view it changed: a view makes it with `views::scope(&workspace, cx)`, which notifies its entity once however
many changes came before it next draws. A model never reads the clock or spawns but through its scope.

A screen kept hidden (the renderer's `Activity`, `useShown`) is told so (`set_shown(false)`): its watches go behind, the
store's collections it holds are let go, and it reads nothing as the store moves until it shows again.

What a model gives a view is plain data, made once for each change of what it reads (an `Arc` the view compares by its
pointer). Where the kit's area defines a part's props (`althar_kit_thread::…Props`), the model makes those; until that
area is ported, the model defines the struct in its own module with `// kit: <area>/<Component> once ported` above it.

## A press

Every change a person makes goes through one of three, each made with what it shows, so none can be sent before it shows
(docs/decisions/foundations.md, rules 1 to 3):

1. **On the store's objects** (a card, an item): `workspace.press(Press::<calls::X>::new(|id| payload, |id| edits))`. The
   edits show at once and are held until a change names the command; refused by a code, they are taken back. See the
   composer's send (`models/thread.rs`, `Composer::send`) and its tests (`tests/models.rs`).
2. **On what the reads hold, or the model beside them**: `Presses` (`usePress`): `presses.press(spawn, Pressed::new(show,
   send, back))`. `show` runs before `press` returns; `send` is a call made with `workspace.calls().call::<calls::X>(…)`,
   which goes only once polled, after `show`. `Presses::latest()` where they all change one thing; `PressOrder` where a
   screen's presses come from several.
3. **A setting of Althar's**: a few lines on `data::Setting::change(next, send, kept)`.

What failed is taken back with a line in words (`failed.words()`), where the person pressed; where the runtime answers
but did nothing, the model reads again and says so. A command's id is made by the window (`althar_client::command_id()`),
and so is a new project's or task's (`althar_client::ids`).

## A conversation

A screen with a thread and a composer stands on the one conversation model, never a copy of it (AGENTS.md, "A screen with
a conversation"):

- `shared::conversation::Conversation<S>` (`useConversation`): made with a `ConversationOf` (its head's read,
  `keys::thread` or `keys::coordinator`, its thread's id, whether a pick starts a lead). Its items are the store's (the
  screen holds its `Thread` collection); what the person says is `say`/`send_now`, a press on the store that shows the
  message at once; every other press (`try_again`, `compact`, `choose`, the issue drafts, the launches) goes through
  `act`, under way by its key until a head read after its answer is in, a failure said in words (`error`). The task
  screen's `views::thread` is its first user.
- `shared::conversation::Lead` (`useLead`): who leads it as the picker says it, given the thread's session as it stands
  at each read; its `choose` is the conversation's.
- What is the screen's own (a task's steps, the coordinator's plans) stays around it, made of the conversation's presses.

## What the window keeps

The renderer's `localStorage` keys stay its keys: `state::Saved` holds every one as text, as the renderer wrote it, so
what Electron's profile held moves across on the first native launch (`state::electron`, read from its LevelDB) and a
module reads its key as the renderer did (`saved.get_json::<T>("althar.lanes")`). The app opens it from the window folder
(`state::open`) and gives it to the window; a module takes the `Saved` it is given, never a file of its own. The tabs
(`navigation::Tabs`, `althar.tabs`) are the example. `sessionStorage` is a `Saved::in_memory()`.

## Kept views

A screen is an entity the window keeps (`views::Screen`): Home, the last four projects, the last three threads and the
settings' section stay drawn, hidden, and are told so (`set_shown`). A workspace's window is an entity too
(`views::WindowView`), and the OS window draws the one shown among those it holds (`views::Frame`): GPUI can't hide,
show or move an open OS window, so a window parked behind another stays alive there, every screen in it hidden
(`set_parked`). A view never assumes which OS window draws it.

## Reads

A read beside the store is a function in `althar_client::reads::keys`, named as the renderer's key and with the same
parts, so the feed's rules (`touches`) find it: `keys::instructions(project_id)` is `['instructions', projectId]`. It is
read once and kept; the feed reads it again when a change touches it, at once while a screen shows it and behind
everything else when not. `reads.ensure(&read)` is what a place waits on before it opens; `reads.read_ahead(&read)` is
what a hover reads before the click.

## Words

No word a person reads is written in a view or a model: every one is `althar_words::words()`'s, by the same path as the
TS (a function where it takes parameters, `plural` where it counts). An error is said by its code (`failed.words()`), never
by its reason or message.

## A view

A view is a GPUI entity that owns its model, made with `views::scope`, and draws what the model gives on the kit's parts
with the tokens' colours. It stays in a file of its own beside its model, behind `#[cfg(feature = "views")]`. A part the
kit hasn't ported yet is a placeholder drawn on plain GPUI elements, marked `// kit: <area>/<Component> once ported`, never
a copy of the part. What the test driver finds a part by (its role and label) is observed as the first slice's views do
(`views/mod.rs`, `test-hooks`).

## Tests

Every test of the TS files ported is ported, named as the TS one, with the same cases: what a view model shows for a
given store and reads, what a press shows at once, what an older read can't take back, what a refusal says. They stand on
`tests/support/mod.rs`: a workspace on the store's `FakeWorkspace`, its calls answered as each test says (`FakeCalls`:
`answer`, `accept`, `refuse`, `hold`/`let_go`, `made_of`), a `TestRuntime` the test steps (`run`, `adjust(ms)`), and a scope
that counts how often its view was told. A test never sleeps: it moves the clock.

## Building

```bash
cd apps/native
export CARGO_TARGET_DIR=$HOME/native-target
# a view model, without GPUI, with your switch:
cargo test --release -p althar-window --no-default-features --features wip-<area>
# the views too, once the module is off its switch:
cargo build --release -p althar-window
cargo clippy --release -p althar-window -p althar-client --all-targets -- -D warnings
cargo fmt --check
```

- Release only, one target dir; never `cargo clean`. Builds wait on each other: build when you need to.
- A module still being written goes behind its porter's switch (`#[cfg(feature = "wip-<area>")] pub mod <area>;` in its
  parent, the switch in `Cargo.toml`), so the window everyone else builds keeps compiling. The switch comes off once it
  compiles, passes clippy and its tests, and nothing is ever left behind one. Once off, it never breaks the build again:
  work in steps that compile.
- Other agents work in this tree at the same time. Edit only your modules, your tests, your lines of a `mod.rs`, and
  `althar_client::reads::keys` for the reads you need; a change to the shared core (`model.rs`, `data/`, the client's
  `api`, `pressing`, `reads::cache`) is small, said in your report, and never changes what others stand on without
  saying so.
- Never commit: the lead commits once it has checked your work.

## The example, end to end: the person's instructions

`shared/instructions/useInstructions.ts` and `InstructionsSection.tsx` became:

- **The model**, [`shared/instructions/model.rs`](src/shared/instructions/model.rs): `InstructionsModel::new`
  watches `keys::instructions(project_id)` where the workspace can be asked for it, holds what the person writes in its
  `State`, and `save` is a press through `Presses::latest()`: it shows the new words as kept and empties the field before
  `SetInstructions` goes, and where it is refused puts the words back with `failed.words()` and reads again what is kept.
- **The read**, `althar_client::reads::keys::instructions`: the renderer's `['instructions', projectId]`, which the feed
  reads again as a change touches the person's instructions.
- **The view**, [`shared/instructions/view.rs`](src/shared/instructions/view.rs): `InstructionsSection` draws the model on
  the kit's `Field` and `Button`s, its words from `words().app.conversation.instructions_section`; the kit's
  `SettingGroup` and `PartPending` aren't ported yet, so they are placeholders marked `// kit: … once ported`. The kit's
  field keeps what is typed, so a value the model puts back (a save, a cancel) is a field made anew.
- **Where it shows**, [`views/settings.rs`](src/views/settings.rs): Settings' `instructions` section, a screen the window
  keeps; the app's driver opens it (`open settings instructions`).
- **The tests**, [`tests/instructions.rs`](tests/instructions.rs): what is kept shows once read and nothing before; what is
  written is held; a save shows in the frame it is pressed and is sent behind it; a refused one comes back into the field
  with why, and what is kept is read again.

For a press on the store, read the composer's send (`models/thread.rs`) and its tests (`tests/models.rs`); for a setting,
`data/setting.rs`.
