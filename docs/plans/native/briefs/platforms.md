You own what the native app does with the computer it runs on, on macOS, Windows and Linux: `crates/shell`, `crates/app`, `crates/web`, `web-view`, `web-helper`, and the edge window. Your branch is `claude/native-p3-platforms`. The owner can hardly test by hand, so everything you claim has to be checked by CI on macOS and Windows, and all three platforms switch together.

**Queue:**
1. Check that the native CI passes on all three for your branch, and what it really covers. macOS and Windows runs cost far more than Linux's: batch your pushes, and verify locally first.
2. Web content (CEF, downloaded on first use by a pinned checksum): canvases, links, accessibility, drag and drop, comment marks, worker tunnels, the Linux sandbox.
3. macOS: the bundle with the helper apps, signing and notarising laid out so that only the secrets are missing (never ask for or write one), the menu bar, the island round the notch, non-activating panels.
4. Windows: the session's end heard, the installer, WSL with a real distribution, the tray.
5. The edge window whole (`docs/plans/native/renderer.md` 1.3 and `features/edge`), notifications, shortcuts, updates put in place, launch at login, dictation's microphone, `althar` on the command line.
6. Memory: a check in CI that the native app stays under its budget (`conformance/budget`), with the figures beside the Electron app's.
`docs/plans/native.md` has the shell's inventory; the parts of the web app's main process are in `apps/desktop/src/main`.
The native workflow runs on a push to `claude/native-ci` (`.github/workflows/native.yml`): when a batch is ready to be checked on every platform, push your head there too (`git push origin HEAD:claude/native-ci`; it fast-forwards from the shared branch). It is yours alone.

**What this is.** Althar's desktop app is being rewritten from Electron to Rust on GPUI, under `apps/native`, with complete parity: the look, the motion, the words, the keys, the accessibility tree. Read, by ranges and only what you need: `docs/plans/native.md` (the plan), `apps/native/crates/kit/PORTING.md` (kit) or `apps/native/crates/window/PORTING.md` (window), `apps/native/conformance/README.md` (how a story is compared). `AGENTS.md` at the root applies.

**Start.**
1. `git fetch origin claude/busy-bardeen-0ie3jc && git checkout -B claude/native-p3-platforms FETCH_HEAD`. That is the shared branch, at 6c559a5af or later: everything so far is merged in it. Older `claude/native-*` branches are finished; don't use them.
2. `apt-get install -y libxkbcommon-dev libxkbcommon-x11-dev mesa-vulkan-drivers`, `bun install` at the root, then in `apps/native`: `bun run css && bun run stories && bun run plays`.
3. For kit work: build the Storybook and capture the web side of your own stories only, light at scale 1 first. Compare for a baseline, then fix by shared cause, the cause that closes most stories first. Dark once light passes.

**Rules.**
- Push only to claude/native-p3-platforms, and commit and push after every gain, so that a stop loses nothing. No pull request, no force-push, no comment on GitHub.
- When the lead says the shared branch moved, and before you report, merge it: `git fetch origin claude/busy-bardeen-0ie3jc && git merge --no-edit FETCH_HEAD`. In `lib.rs`, `mod.rs` and lists, add lines and don't reorder.
- `apps/native/conformance/accepted.json` holds only differences no one can close, each with its reason. A difference the engine or the driver could close is a gap to report, never accepted. Never skip, disable or loosen a test or a comparison to make it pass.
- Counts in `.github/measures.json` only fall. No model names in code or commits.
- One `CARGO_TARGET_DIR`, `--release`, never a full `cargo clean`; watch the disk.
- Spend tokens with care: medium effort, small context (`grep -n`, `sed -n`, `tail`), no subagent unless a piece is truly separate, one at a time.
- Before a push: `cargo fmt --check`, the tests of the crates you changed, `cargo clippy --release -p <crate> --all-targets -- -D warnings`, and `bunx vp check apps/native` where you changed TypeScript.

**Who owns what.** Seven sessions run at once: engine (`crates/kit/src/css`, `crates/kit/src/text`, `apps/native/vendor`, the gallery's `plays`, `tree`, `motion.rs`, `capture.rs` and `conformance/`), talk (kit-thread, kit-composer), setup (kit-setup), boards (kit-board, kit-home, kit-dock, kit-outputs, kit-files, kit-browser, kit-chrome, and `crates/kit/src/primitives`), window-work and window-settings (`crates/window`, split by feature), platforms (`crates/shell`, `web*`, `crates/app`). A change outside your own is fine where it is small, tested and named in your report; otherwise send it to the lead with `send_message` to `@parent`, batched: story, element, native and web value, and the cause if you found it. Then carry on with something else.

**Finish.** Work until your scope is done or your context runs out; there is no clock. At each milestone, and at the end, message `@parent` in under 200 words: head sha, passing and total before and after, what is left in order, gaps for others. Say plainly what you didn't run or verify.
