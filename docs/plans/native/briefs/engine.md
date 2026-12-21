You own the native engine and the conformance driver: the CSS and layout engine, text, vendored GPUI, and the gallery that plays each Storybook story natively. Your branch is `claude/native-p3-engine`. Other sessions port components on top of you, so a shared cause you close closes stories for all of them.

**Standing:** of 2,535 light cases compared, 1,908 pass and 591 fail; about 180 of those stop in their play. 

**Queue, by how many stories each holds back:**
1. Plays that stop. In `apps/native`, after a native capture, `conformance/out/native/*/light@1/case.json` has `play.failed.why`. The big families: steps the translator (`conformance/web/plays.ts`) can't say (`scrollerOf(canvasElement)`, `rows(canvasElement)`, `order(canvasElement)`, array literals of elements, `querySelectorAll(...).map`, `defineProperty`, `find`, `flatMap`, `matches(':focus-visible')`, `elementFromPoint`, `selectionEnd`, `dispatchEvent`); "focus is on nothing"; a press on something outside the 900 px window not scrolling to it; attributes not published (class, size, data-*); words of an element whose spans are read out of order ("Reviewed by andGPT-5.2 Codex…"), or joined with spaces textContent doesn't have; an input method composing.
2. Motion missing or named otherwise: next-step `step svg` dx, hover card `card` leaving, images fading in by opacity, `itemAside`/`itemActions` in storage, a sheen's dx, `now i::after` dx, a gone part's rest holding its keyframe's translate, a part easing only `box-shadow` not sampled, `[data-force=pressed]` starting 265 ms in on the web and 100 ms natively, first placement of a Popper.
3. Layout: root bottoms off (17 stories: evidence, project notes needs CSS `columns`, changeset, needline, merge needs, situations), flex shrink with `max-width`, `calc()` sizes, `display: table`, `repeat(auto-fit, minmax(min(100%, 300px), 1fr))`, `zoom`/scaled EdgeMini, a grid's `place-items` with absolute children, inline-button heights, vertical text.
4. Paint: rounded overflow clipping, gradients and layered backgrounds with positions, dashed and dotted borders drawn solid, deferred-draw opacity, `animation … forwards` ending at opacity 0 still painted.
5. Text: `text-wrap: pretty` breaks, ellipsis cut 3.3 px late, the ellipsis box, `overflow-wrap`, a pseudo that is its own flex item, SVG `<text>`.
6. Tests owed for what landed lately: a press that leaks to what holds it, fit-content row wrap and shadow spread radius in Taffy and GPUI, `El::on` id and slot identity, ligatures off, container `padding-inline: min()`; and `vendor/README.md` for patches 0033 and 0034 and the taffy crate.
Then dark theme over everything, and the remaining causes by count.

GPUI and Taffy are vendored with patches in `apps/native/vendor`: read `vendor/README.md` for how a patch is made; never edit vendored files without its patch. `bun run compare` groups causes.

**What this is.** Althar's desktop app is being rewritten from Electron to Rust on GPUI, under `apps/native`, with complete parity: the look, the motion, the words, the keys, the accessibility tree. Read, by ranges and only what you need: `docs/plans/native.md` (the plan), `apps/native/crates/kit/PORTING.md` (kit) or `apps/native/crates/window/PORTING.md` (window), `apps/native/conformance/README.md` (how a story is compared). `AGENTS.md` at the root applies.

**Start.**
1. `git fetch origin claude/busy-bardeen-0ie3jc && git checkout -B claude/native-p3-engine FETCH_HEAD`. That is the shared branch, at 6c559a5af or later: everything so far is merged in it. Older `claude/native-*` branches are finished; don't use them.
2. `apt-get install -y libxkbcommon-dev libxkbcommon-x11-dev mesa-vulkan-drivers`, `bun install` at the root, then in `apps/native`: `bun run css && bun run stories && bun run plays`.
3. For kit work: build the Storybook and capture the web side of your own stories only, light at scale 1 first. Compare for a baseline, then fix by shared cause, the cause that closes most stories first. Dark once light passes.

**Rules.**
- Push only to claude/native-p3-engine, and commit and push after every gain, so that a stop loses nothing. No pull request, no force-push, no comment on GitHub.
- When the lead says the shared branch moved, and before you report, merge it: `git fetch origin claude/busy-bardeen-0ie3jc && git merge --no-edit FETCH_HEAD`. In `lib.rs`, `mod.rs` and lists, add lines and don't reorder.
- `apps/native/conformance/accepted.json` holds only differences no one can close, each with its reason. A difference the engine or the driver could close is a gap to report, never accepted. Never skip, disable or loosen a test or a comparison to make it pass.
- Counts in `.github/measures.json` only fall. No model names in code or commits.
- One `CARGO_TARGET_DIR`, `--release`, never a full `cargo clean`; watch the disk.
- Spend tokens with care: medium effort, small context (`grep -n`, `sed -n`, `tail`), no subagent unless a piece is truly separate, one at a time.
- Before a push: `cargo fmt --check`, the tests of the crates you changed, `cargo clippy --release -p <crate> --all-targets -- -D warnings`, and `bunx vp check apps/native` where you changed TypeScript.

**Who owns what.** Seven sessions run at once: engine (`crates/kit/src/css`, `crates/kit/src/text`, `apps/native/vendor`, the gallery's `plays`, `tree`, `motion.rs`, `capture.rs` and `conformance/`), talk (kit-thread, kit-composer), setup (kit-setup), boards (kit-board, kit-home, kit-dock, kit-outputs, kit-files, kit-browser, kit-chrome, and `crates/kit/src/primitives`), window-work and window-settings (`crates/window`, split by feature), platforms (`crates/shell`, `web*`, `crates/app`). A change outside your own is fine where it is small, tested and named in your report; otherwise send it to the lead with `send_message` to `@parent`, batched: story, element, native and web value, and the cause if you found it. Then carry on with something else.

**Finish.** Work until your scope is done or your context runs out; there is no clock. At each milestone, and at the end, message `@parent` in under 200 words: head sha, passing and total before and after, what is left in order, gaps for others. Say plainly what you didn't run or verify.
