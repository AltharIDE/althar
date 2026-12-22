You own the parts of the native window that stand around its screens, none of them drawn yet: `apps/native/crates/window`, features usage, updates, update, report, news, phones, quit, featureFlags, the foot, and Settings' quick card. Your branch is `claude/native-p3-window-edges`.

`docs/plans/native/renderer.md` is the inventory of the web window (section 2 says every screen, key, menu and overlay); `crates/window/PORTING.md` says how a screen is ported, and the features already there (`features/project`, `features/settings`, `features/new_project`) are the pattern: a view model without GPUI, tested, and a view on the kit. The kit's components are finished by others: use them as they are, and report what is missing. `views/window.rs`, `navigation` and `views/window/bar.rs` are shared by four sessions: keep changes there small and push them early.

**Queue, in this order.**
1. **What stands in the window's bar and foot:** the plan's gauge with its peek and ⌘U (`features/usage`: `PlanBar`, `usePlan`, `SignInEnding`), updates in the bar (`features/updates`), the foot's lines (`features/foot`: its models are ported, its views aren't), and the quick settings behind the gear and ⌘, alone (`features/settings/QuickSettings.tsx`, `QuickCards.tsx`).
2. **What opens over the window:** reporting a problem (`features/report`), pairing a phone (`features/phones`), asking before quitting with work under way (`features/quit`), and Althar's own page of news (`features/news`, `At::Althar`).
3. **What stands in its place:** an update that stopped, a runtime of another version, a profile in use elsewhere (`features/update`), and the feature flags (`features/featureFlags`).
4. The cloud account and its notices (`shared/account`, `features/settings/account`) with signing in again, and what `features/workspaces` still lacks.
5. The window's own keys, menus and right clicks, each in `renderer.md` section 2 compared with `views/window.rs`; list what is missing and add it.
6. Then the specs of these: planUsage, usage, signedOut, account, commandLine, phones, relay, terminalBar, runningSettings, and any other spec in `apps/desktop/e2e` that uses these, moved onto the shared driver where they aren't.
**Verify** with the shared end-to-end driver: `apps/desktop/e2e/*.spec.ts` run against the native app (see `docs/plans/native.md` and `apps/desktop/e2e/driver`). Take the specs of your screens one at a time and make them pass; keep a list of which pass in your reports. Don't change a spec to suit the native app without telling the lead why.

**What this is.** Althar's desktop app is being rewritten from Electron to Rust on GPUI, under `apps/native`, with complete parity: the look, the motion, the words, the keys, the accessibility tree. Read, by ranges and only what you need: `docs/plans/native.md` (the plan), `apps/native/crates/kit/PORTING.md` (kit) or `apps/native/crates/window/PORTING.md` (window), `apps/native/conformance/README.md` (how a story is compared). `AGENTS.md` at the root applies.

**Start.**
1. `git fetch origin claude/busy-bardeen-0ie3jc && git checkout -B claude/native-p3-window-edges FETCH_HEAD`. That is the shared branch, at 6c559a5af or later: everything so far is merged in it. Older `claude/native-*` branches are finished; don't use them.
2. `apt-get install -y libxkbcommon-dev libxkbcommon-x11-dev mesa-vulkan-drivers`, `bun install` at the root, then in `apps/native`: `bun run css && bun run stories && bun run plays`.
3. For kit work: build the Storybook and capture the web side of your own stories only, light at scale 1 first. Compare for a baseline, then fix by shared cause, the cause that closes most stories first. Dark once light passes.

**Rules.**
- Push only to claude/native-p3-window-edges, and commit and push after every gain, so that a stop loses nothing. No pull request, no force-push, no comment on GitHub.
- When the lead says the shared branch moved, and before you report, merge it: `git fetch origin claude/busy-bardeen-0ie3jc && git merge --no-edit FETCH_HEAD`. In `lib.rs`, `mod.rs` and lists, add lines and don't reorder.
- `apps/native/conformance/accepted.json` holds only differences no one can close, each with its reason. A difference the engine or the driver could close is a gap to report, never accepted. Never skip, disable or loosen a test or a comparison to make it pass.
- Counts in `.github/measures.json` only fall. No model names in code or commits.
- One `CARGO_TARGET_DIR`, `--release`, never a full `cargo clean`; watch the disk.
- Spend tokens with care: medium effort, small context (`grep -n`, `sed -n`, `tail`), no subagent unless a piece is truly separate, one at a time.
- Before a push: `cargo fmt --check`, the tests of the crates you changed, `cargo clippy --release -p <crate> --all-targets -- -D warnings`, and `bunx vp check apps/native` where you changed TypeScript.

**Who owns what.** Nine sessions run at once: engine (`crates/kit/src/css`, `crates/kit/src/text`, `apps/native/vendor`, the gallery's `plays`, `tree`, `motion.rs`, `capture.rs` and `conformance/`), talk (kit-thread, kit-composer), setup (kit-setup), boards (kit-board, kit-home, kit-dock, kit-outputs, kit-files, kit-browser, kit-chrome, and `crates/kit/src/primitives`), window-work, window-settings, window-rooms and window-edges (`crates/window`, split by feature: each one's brief says which), platforms (`crates/shell`, `web*`, `crates/app`). A change outside your own is fine where it is small, tested and named in your report; otherwise send it to the lead with `send_message` to `@parent`, batched: story, element, native and web value, and the cause if you found it. Then carry on with something else.

**Finish.** Work until your scope is done or your context runs out; there is no clock. At each milestone, and at the end, message `@parent` in under 200 words: head sha, passing and total before and after, what is left in order, gaps for others. Say plainly what you didn't run or verify.
