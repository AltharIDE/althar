You take over the board, home, dock, outputs, files, browser, chrome and coordinator components of the native kit and its primitives: `crates/kit-board`, `kit-home`, `kit-dock`, `kit-outputs`, `kit-files`, `kit-browser`, `kit-chrome`, `kit-coordinator`, `crates/kit/src/primitives`. Your branch is `claude/native-p3-boards`. Each component has a web source in `packages/ui/src`, stories and a comparison that says what differs; follow the components that already pass as the pattern.

**Queue, in this order.**
1. **What isn't ported at all**, as nothing in the app can show it: AutomationCard, Issue, PresetOffer (kit-coordinator); NextLine (kit-board); ChangeView, PostScreenshots, WhatItMade (kit-outputs or where their web folder says). Each whole: every prop, press, key, motion, word and the accessibility tree, its stories' args in the gallery, and its web component tests. Push after each. Tell window-work's session (`send_message`, "Native window: conversations …") when one is in, as it draws them in the app. CommentBox too, if it is still missing.
2. **TaskLaunch** (19 of 48): a row's picker opens where it is pressed, the countdown bar's motion.
3. `on_hover` set twice on the tabs (kit `el.rs`, chrome `project_tabs.rs`) panics in a debug build.
4. A fresh light baseline of every story of these crates, then the failures by shared cause, the cause that closes most stories first; recheck every story that draws a primitive before you change it.
5. The web's component tests not yet ported; dark; scale 2.

**What this is.** Althar's desktop app is being rewritten from Electron to Rust on GPUI, under `apps/native`, with complete parity: the look, the motion, the words, the keys, the accessibility tree. Read, by ranges and only what you need: `docs/plans/native.md` (the plan), `apps/native/crates/kit/PORTING.md` (kit) or `apps/native/crates/window/PORTING.md` (window), `apps/native/conformance/README.md` (how a story is compared). `AGENTS.md` at the root applies.

**Start.**
1. `git fetch origin claude/busy-bardeen-0ie3jc && git checkout -B claude/native-p3-boards FETCH_HEAD`. That is the shared branch: everything the sessions before you pushed is merged in it, so your branch only moves forward. Older `claude/native-*` branches are finished; don't use them.
2. `apt-get install -y libxkbcommon-dev libxkbcommon-x11-dev mesa-vulkan-drivers`, `bun install` at the root, then in `apps/native`: `bun run css && bun run stories && bun run plays`.
3. For kit work: build the Storybook and capture the web side of your own stories only, light at scale 1 first. Compare for a baseline, then fix by shared cause, the cause that closes most stories first. Dark once light passes.

**Rules.**
- Push only to claude/native-p3-boards, and commit and push after every gain, so that a stop loses nothing. No pull request, no force-push, no comment on GitHub.
- When the lead says the shared branch moved, and before you report, merge it: `git fetch origin claude/busy-bardeen-0ie3jc && git merge --no-edit FETCH_HEAD`. In `lib.rs`, `mod.rs` and lists, add lines and don't reorder.
- `apps/native/conformance/accepted.json` holds only differences no one can close, each with its reason. A difference the engine or the driver could close is a gap to report, never accepted. Never skip, disable or loosen a test or a comparison to make it pass.
- Counts in `.github/measures.json` only fall. No model names in code or commits.
- One `CARGO_TARGET_DIR`, `--release`, never a full `cargo clean`; watch the disk.
- Spend tokens with care: medium effort, small context (`grep -n`, `sed -n`, `tail`), no subagent unless a piece is truly separate, one at a time.
- Before a push: `cargo fmt --check`, the tests of the crates you changed, `cargo clippy --release -p <crate> --all-targets -- -D warnings`, and `bunx vp check apps/native` where you changed TypeScript.

**Who owns what.** Seven sessions run at once: engine (`crates/kit/src/css`, `crates/kit/src/text`, `apps/native/vendor`, the gallery's `plays`, `tree`, `motion.rs`, `capture.rs` and `conformance/`), talk (kit-thread, kit-composer), setup (kit-setup), boards (kit-board, kit-home, kit-dock, kit-outputs, kit-files, kit-browser, kit-chrome, kit-coordinator, and `crates/kit/src/primitives`), window-work and window-settings (`crates/window`, split by feature), platforms (`crates/shell`, `web*`, `crates/app`). A change outside your own is fine where it is small, tested and named in your report; otherwise send it to the lead with `send_message` to `@parent`, batched: story, element, native and web value, and the cause if you found it. Then carry on with something else.

**Finish.** Work until your scope is done or your context runs out; there is no clock. At each milestone, and at the end, message `@parent` in under 200 words: head sha, passing and total before and after, what is left in order, gaps for others. Say plainly what you didn't run or verify.
