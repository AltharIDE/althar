You own the native window's screens where things are set up: `apps/native/crates/window`, features start (the welcome), newProject, settings and quick settings, accounts, connections, projectSettings, repositories, rules, automations, phones, computers, workspaces, account (the cloud), elsewhere, updates, update, news, report, quit, featureFlags. Your branch is `claude/native-p3-window-settings`. The other window session, `claude/native-p3-window-work`, has the task, project, board and home screens; agree on `navigation`, `state` and `data` by keeping changes there small and pushed early.

`docs/plans/native/renderer.md` is the inventory of the web window (section 2 says every screen, key, menu and overlay); `crates/window/PORTING.md` says how a screen is ported. The kit's components are being finished by others: use them as they are, and report what is missing.

**Queue:**
1. The welcome (`/`): every end-to-end spec starts there, so nothing can be verified before it works. Do it first, push it at once and tell the lead.
2. New project, from opening a folder to its first chat.
3. Agents' accounts and sign-in, connections to code hosts and trackers.
4. Settings, section by section, then project settings, repositories, rules, automations.
5. Computers, workspaces, phones, the cloud account, updates, report, quit, news, feature flags.
6. Every press shows its result at once (the plan and AGENTS.md say how).
**Verify** with the shared end-to-end driver: `apps/desktop/e2e/*.spec.ts` run against the native app (see `docs/plans/native.md` and `apps/desktop/e2e/driver`). Take the specs of your screens one at a time and make them pass; keep a list of which pass in your reports. Don't change a spec to suit the native app without telling the lead why.

**What this is.** Althar's desktop app is being rewritten from Electron to Rust on GPUI, under `apps/native`, with complete parity: the look, the motion, the words, the keys, the accessibility tree. Read, by ranges and only what you need: `docs/plans/native.md` (the plan), `apps/native/crates/kit/PORTING.md` (kit) or `apps/native/crates/window/PORTING.md` (window), `apps/native/conformance/README.md` (how a story is compared). `AGENTS.md` at the root applies.

**Start.**
1. `git fetch origin claude/busy-bardeen-0ie3jc && git checkout -B claude/native-p3-window-settings FETCH_HEAD`. That is the shared branch, at 6c559a5af or later: everything so far is merged in it. Older `claude/native-*` branches are finished; don't use them.
2. `apt-get install -y libxkbcommon-dev libxkbcommon-x11-dev mesa-vulkan-drivers`, `bun install` at the root, then in `apps/native`: `bun run css && bun run stories && bun run plays`.
3. For kit work: build the Storybook and capture the web side of your own stories only, light at scale 1 first. Compare for a baseline, then fix by shared cause, the cause that closes most stories first. Dark once light passes.

**Rules.**
- Push only to claude/native-p3-window-settings, and commit and push after every gain, so that a stop loses nothing. No pull request, no force-push, no comment on GitHub.
- When the lead says the shared branch moved, and before you report, merge it: `git fetch origin claude/busy-bardeen-0ie3jc && git merge --no-edit FETCH_HEAD`. In `lib.rs`, `mod.rs` and lists, add lines and don't reorder.
- `apps/native/conformance/accepted.json` holds only differences no one can close, each with its reason. A difference the engine or the driver could close is a gap to report, never accepted. Never skip, disable or loosen a test or a comparison to make it pass.
- Counts in `.github/measures.json` only fall. No model names in code or commits.
- One `CARGO_TARGET_DIR`, `--release`, never a full `cargo clean`; watch the disk.
- Spend tokens with care: medium effort, small context (`grep -n`, `sed -n`, `tail`), no subagent unless a piece is truly separate, one at a time.
- Before a push: `cargo fmt --check`, the tests of the crates you changed, `cargo clippy --release -p <crate> --all-targets -- -D warnings`, and `bunx vp check apps/native` where you changed TypeScript.

**Who owns what.** Seven sessions run at once: engine (`crates/kit/src/css`, `crates/kit/src/text`, `apps/native/vendor`, the gallery's `plays`, `tree`, `motion.rs`, `capture.rs` and `conformance/`), talk (kit-thread, kit-composer), setup (kit-setup), boards (kit-board, kit-home, kit-dock, kit-outputs, kit-files, kit-browser, kit-chrome, and `crates/kit/src/primitives`), window-work and window-settings (`crates/window`, split by feature), platforms (`crates/shell`, `web*`, `crates/app`). A change outside your own is fine where it is small, tested and named in your report; otherwise send it to the lead with `send_message` to `@parent`, batched: story, element, native and web value, and the cause if you found it. Then carry on with something else.

**Finish.** Work until your scope is done or your context runs out; there is no clock. At each milestone, and at the end, message `@parent` in under 200 words: head sha, passing and total before and after, what is left in order, gaps for others. Say plainly what you didn't run or verify.
