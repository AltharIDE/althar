You own the project's board, the home and the project's own screen in the native window: `apps/native/crates/window`, `features/{board,home,project,chats}`. Your branch is `claude/native-p3-window-home`.

`docs/plans/native/renderer.md` is the inventory of the web window (section 2 says every screen, key, menu and overlay); `crates/window/PORTING.md` says how a screen is ported. The web source is the truth for behaviour, words and keys: read it before each item. `views/window.rs`, `navigation` and `views/window/bar.rs` are shared: keep changes there small and push them early. Check each item against the code before you start it: a review read the branch at 20c9ad755, and some of what it found has landed since (`git log -- <path>`).

**Queue, in this order** (`BV` is `apps/desktop/src/renderer/features/board/BoardView.tsx`, `HV` is `.../home/HomeView.tsx`).
1. **Up next's order.** Moved from its menu, by Alt+arrow or by a drop under reduced motion, a row is never sent: the press runs inside `window.update`, and `board/view.rs`'s `in_window` updates the same window again, which fails and is hidden by `.ok()` (`board/view.rs` 188, 971-988; `kit-board/src/next_line.rs` 680, 724, 951). And a refused move never goes back, as `Some(MoveAnswer::new())` keeps no handle; the web awaits each `line.move` and puts the row back at the first that fails (BV 1468). Test both. Then look for the same nested update everywhere in `crates/window` (`rg "\.update\(.*\)\.ok\(\)|let _ = .*update"`) and fix each.
2. A plan's row: Start, Hold, its team, Abandon asked first (BV 1313-1350); an artifact on the board; why work is held back, on hover (BV 1438); `board/view.rs`'s own list of gaps (its end).
3. Sign in on the board and the home for an agent signed out (BV 729, 1823; `home/needs.tsx` 437): `can_sign_in` is false and the press goes nowhere.
4. The home's permissions with every answer (`PermissionAnswers`: always, by scope, with a note, "More answers"; HV 269), and `needs.tsx`'s region named "Needs you", with the command as its own text.
5. Chats on no project: `features/home/chats.rs` has no user; HV 374, `useChats.ts`, `ChatOpen.tsx`, and the window shows a home for them (`views/window.rs`, `useChatsKept`).
6. The home's projects: New project, Settings, Remove, folders dropped (HV 317, 418-436). The rest of `home/view.rs`'s stand-ins for kit parts.
7. The project's screen: what `project/talk_view.rs` 366-371 drops, checked against the web; the terminal's bar along the foot is window-edges'. The board redraws each second for its whole life: only while something counts, else each minute (`ProjectView.tsx` 1138, 1291).
8. Specs that fail today: abandonMerged, abandonUpNext, allowAlways, lanes ("Expand Needs you, 0"), looseDictation, clearChat's first test with window-task, bringIn on the board, and after it any spec of the board or the home not yet on the shared driver.

**Verify** with the shared end-to-end driver: `apps/desktop/e2e/*.spec.ts` run against the native app (see `docs/plans/native.md` and `apps/desktop/e2e/driver`). Take the specs of your screens one at a time and make them pass; keep a list of which pass in your reports. Don't change a spec to suit the native app without telling the lead why.

**What this is.** Althar's desktop app is being rewritten from Electron to Rust on GPUI, under `apps/native`, with complete parity: the look, the motion, the words, the keys, the accessibility tree. Read, by ranges and only what you need: `docs/plans/native.md` (the plan), `apps/native/crates/kit/PORTING.md` (kit) or `apps/native/crates/window/PORTING.md` (window), `apps/native/conformance/README.md` (how a story is compared). `AGENTS.md` at the root applies.

**Start.**
1. `git fetch origin claude/busy-bardeen-0ie3jc && git checkout -B claude/native-p3-window-home FETCH_HEAD`. That is the shared branch: everything so far is merged in it. Older `claude/native-*` branches are finished; don't use them.
2. `apt-get install -y libxkbcommon-dev libxkbcommon-x11-dev mesa-vulkan-drivers`, `bun install` at the root, then in `apps/native`: `bun run css && bun run stories && bun run plays`.
3. For kit work: build the Storybook and capture the web side of your own stories only, light at scale 1 first. Compare for a baseline, then fix by shared cause, the cause that closes most stories first. Dark once light passes.

**Rules.**
- Push only to claude/native-p3-window-home, and commit and push after every gain, so that a stop loses nothing. No pull request, no force-push, no comment on GitHub.
- When the lead says the shared branch moved, and before you report, merge it: `git fetch origin claude/busy-bardeen-0ie3jc && git merge --no-edit FETCH_HEAD`. In `lib.rs`, `mod.rs` and lists, add lines and don't reorder.
- `apps/native/conformance/accepted.json` holds only differences no one can close, each with its reason. A difference the engine or the driver could close is a gap to report, never accepted. Never skip, disable or loosen a test or a comparison to make it pass.
- Counts in `.github/measures.json` only fall. No model names in code or commits.
- One `CARGO_TARGET_DIR`, `--release`, never a full `cargo clean`; watch the disk.
- Spend tokens with care: medium effort, small context (`grep -n`, `sed -n`, `tail`), no subagent unless a piece is truly separate, one at a time.
- Before a push: `cargo fmt --check`, the tests of the crates you changed, `cargo clippy --release -p <crate> --all-targets -- -D warnings`, and `bunx vp check apps/native` where you changed TypeScript.

**Who owns what.** Ten sessions run at once: engine (`crates/kit/src/css`, `crates/kit/src/text`, `apps/native/vendor`, the gallery's `plays`, `tree`, `motion.rs`, `capture.rs` and `conformance/`), talk (kit-thread, kit-composer), setup (kit-setup), boards (kit-board, kit-home, kit-dock, kit-outputs, kit-files, kit-browser, kit-chrome, and `crates/kit/src/primitives`), window-task, window-home, window-settings, window-rooms and window-edges (`crates/window`, split by feature: each one's brief says which), platforms (`crates/shell`, `web*`, `crates/app`). A change outside your own is fine where it is small, tested and named in your report; otherwise send it to the lead with `send_message` to `@parent`, batched: story, element, native and web value, and the cause if you found it. Then carry on with something else.

**Finish.** Work until your scope is done or your context runs out; there is no clock. At each milestone, and at the end, message `@parent` in under 200 words: head sha, passing and total before and after, what is left in order, gaps for others. Say plainly what you didn't run or verify.
