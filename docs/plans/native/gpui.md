# GPUI 0.3.0 and gpui-component 1.0.0 (through gpui-kit 1.0.0): what they give a port of Althar's window, and where they stop

Read from the crates' source on 2026-12-20. No GPUI code was compiled or run for this survey; where a claim rests on
reading code rather than on running it, it says so. The spike in `/home/user/gpui-spike` (RESULTS.md) is the only
place any of this was run.

Paths: `$R` is `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f`. The macOS and Windows platform crates
(`gpui_platform_macos`, `gpui_platform_apple`, `gpui_platform_windows`, `gpui_renderer_d3d11`, `accesskit_macos`,
`accesskit_windows`) were not in the registry; I downloaded them with `cargo fetch --locked --target …` in the spike
(a download, no build, Cargo.lock untouched).

Versions in the spike's lock: gpui 0.3.0 (git 531fd5d), gpui_platform 0.3.0, gpui-base / gpui-component / gpui-kit
1.0.0 (git 9c586e3), gpui-pre-macros 0.3.16, accesskit 0.24.

## Bottom line

- **Tests**: there are three layers, and they differ in what they can see. Rust tests in-process with a deterministic
  clock (`TestAppContext`) fake text metrics and draw no pixels. `HeadlessAppContext` uses real text, real GPU pixels
  through wgpu on Linux (lavapipe works) and the same deterministic clock. The **driver** is a line protocol over
  stdin or a Unix socket that drives the app's real windows: find, click, type, drag, scroll, resize, screenshot.
  It runs only in debug builds, finds only elements marked `.test_support()`, and **cannot screenshot a real X11 or
  Wayland window**. Its `Session` can be hosted in a `HeadlessAppContext`, and that's the strongest parity rig on
  Linux.
- **Animation is the strongest part.** GPUI has `Animation` with steps, sync and max-fps settings, plus analytic
  springs. gpui-base adds CSS-exact `cubic-bezier`, `steps()` and `linear()` easings, CSS-like transitions,
  keyframes, presence (enter/exit), stagger and springs with SwiftUI's response and damping. All of these run on
  the executor clock, so a test can step them. A handful of effects run on the wall clock instead: gpui-base's text stream
  fade, scrollbar fade, scroll bounce and toasts, and GPUI's GIF frames.
- **Rendering gaps a web kit relies on**: element transforms (rotate and scale; only SVG icons can rotate or scale),
  radial or multi-stop gradients, backdrop-filter blur, rounded clipping of children, group opacity, per-side border
  colours. Translation and every scalar style property can be animated.
- **Platform gaps**: tray or menu-bar status items, global shortcuts, single instance, and deep links outside macOS
  (`register_url_scheme` is unimplemented on Linux and Windows, and `on_open_urls` is never called there). Native
  anchored popups exist only on Wayland. File drag-out works only on macOS and Wayland. A webview can be embedded
  only on macOS (`NativeView`, with a WKWebView example).
- **gpui-component** is about 144k lines across 75+ components and has strong heavy widgets: an editor with LSP-like
  features, a diff view, markdown and HTML TextView with selection, a data table, a dock and a chat scroller. Its
  look is shadcn's, though. The theme is a fixed struct of 137 colours plus radii and fonts, and per-instance
  `Styled` only reaches the outer box. Matching Althar's design exactly means our own kit on **gpui-base** (unstyled
  behaviour, a11y, motion, text engine), borrowing gpui-component's heavy widgets or forking their render code.
- **Licences**: nothing is GPL, AGPL or LGPL-only. The MPL-2.0 crates are `spellbook` (in the Linux app, unmodified, its source on crates.io), `dwrote` (in the lock, but in practice
  never compiled), `option-ext` (only inside a proc-macro) and `cbindgen` (a build tool). The crates offered under GPL or LGPL are also offered
  under MIT or Apache: `self_cell` (Apache-2.0 OR GPL-2.0) and `r-efi` (MIT/Apache OR LGPL).

---

## 1. Testing and automation

### 1.1 Three ways to run the UI under test

| | `TestAppContext` / `VisualTestContext` (`#[gpui_kit::test]`) | `HeadlessAppContext` | Driver (`driver` feature) on the real app |
|---|---|---|---|
| Clock | deterministic `TestDispatcher`; `cx.executor().advance_clock(d)` | deterministic; `advance_clock` (`$R/gpui-0.3.0/src/app/headless_app_context.rs:143`) | wall clock (`wait <ms>`) |
| Text metrics | **fake**: `NoopTextSystem` gives every char one em (`gpui-0.3.0/src/platform.rs:1709`, `layout_line` in its impl) unless `TestAppContext::build_with_text_system` (`app/test_context.rs:161`) | real: platform text system (`headless_app_context.rs:1-9, 65-100`) | real |
| Pixels | none | real GPU offscreen render: `capture_screenshot` (`headless_app_context.rs:177`) with `gpui_platform::current_headless_renderer` (`gpui_platform-0.3.0/src/gpui_platform.rs:107-128`): Metal on macOS, wgpu on Linux (Vulkan or GL, `gpui_renderer_wgpu-0.3.0/src/wgpu_context.rs:494,537`), **none on Windows** | `screenshot`; see 1.3 for the platform limits |
| Windows | test windows | test windows | real OS windows |
| Release build | n/a | n/a | refused |

`gpui_kit::test` (`$R/gpui-kit-1.0.0/src/test.rs`, `src/test/query.rs`, `src/test/events.rs`) adds `find`, `try_find`,
`within`, `find_by_label`, `find_all_by_role`, `elements`, `click`, `click_at`, `double_click`, `right_click`,
`hover`, `drag_to`, `scroll`, `input`, `press`, `key_down`/`key_up`, `pointer_down`/`move`/`up`, `change_modifiers`,
`render_frame` and `wait_for`. `TestInput` drives IME composition through an `InputHandler`
(TESTING.md:122-142). Resizing, display scale and clipboard use GPUI's `simulate_*` and the shared test clipboard
(TESTING.md:144-162). `VisualTestAppContext` (`gpui-0.3.0/src/app/visual_test_context.rs:1-40`) renders real
macOS windows off-screen. It's macOS only.

gpui-kit's own pixel tests (`tests/rendering.rs`, 1,576 lines; `tests/driver_rendering.rs`) use `HeadlessAppContext`
with `harness = false` and a main-thread harness, and they are opt-in. TESTING.md:203-219 says CI runs them on macOS
and on Linux with Mesa lavapipe, and skips them on Windows. They check particular defects (a missing check mark,
invisible input text, focus rings, contrast). They are "not a complete golden-image suite". gpui-kit has no image
diff helper, so we'd write our own with the `image` crate.

### 1.2 The driver: a wire protocol another process can speak

Source: `$R/gpui-kit-1.0.0/src/driver.rs` and `src/driver/*.rs` (2,944 lines).

- **When it runs**: all three conditions must hold: the `driver` feature, `debug_assertions`, and `GPUI_KIT_DRIVER`
  set to `stdin` or `socket:<path>` (`driver/launch.rs:26-47`, `driver/runtime.rs:63-84`). In a release build it
  prints "ignored outside debug builds". The check is `cfg!(debug_assertions)` compiled into gpui-kit, so
  `[profile.release.package.gpui-kit] debug-assertions = true` ought to turn it on in an optimised build. I haven't
  tried that. The `driver` feature also turns on `test-support` in gpui, gpui_platform and gpui-component
  (gpui-kit `Cargo.toml` `[features] driver`), so a driver build is a test build, not one to ship.
- **What it controls**: every window opened through `gpui_kit::open_window` (`src/lib.rs:195-221`,
  `driver.rs:65-87`). A window opened with plain `cx.open_window` isn't tracked. `GPUI_KIT_DRIVER_SIZE=1200x800` fixes
  new windows' size (`launch.rs:49-56`). `driver::deny_input(window)` refuses input to a window, such as a
  credentials screen (`driver.rs:48-63`).
- **Transport**: stdin replays a script and quits at EOF. Otherwise a Unix socket, created 0600 inside a private
  0700 directory, takes clients one after another (`runtime.rs:135-221`). **On Windows there's no socket; only stdin
  works** (`runtime.rs:223-226`).
- **Framing**: one command per line, and `#` starts a comment. Each reply is one line of JSON:
  `{"ok":true,…}` or `{"ok":false,"error":"…"}` (`command.rs:1`, `reply.rs:1-41`).
- **Commands** (`command.rs:78-132` and the parser at `command.rs:285-433`):
  `windows`, `target <id|title>`, `find <selector>`, `move <target>`,
  `click <target> [left|right|middle] [count] [mods]`, `down`/`up <target>`,
  `drag <from> [to] <to> [steps=N] [duration=ms]`, `scroll <target> dx dy [line|pixel]`, `key <keystroke>…`
  (e.g. `secondary-a`, `enter`), `type [delay=ms] <text>`, `wait <ms>`, `frame [n]`, `screenshot <file.png>`,
  `record start <file.mp4|gif> [fps=N]` and `record stop` (these need `ffmpeg` on PATH, `runtime.rs:378-382`),
  `resize w h`, `appearance light|dark` (calls gpui-component's `Theme::change`, `session.rs:588-602`),
  `foreground on|off` and `quit`.
- **Selectors**: `id:`, `label:`, `role:` (the AccessKit role, lower-cased with separators removed, so `checkbox`
  means `Role::CheckBox`), `within=<ancestor id>` and `nth=<n>`. A target is either a selector or `x y` in
  window-local logical pixels (`command.rs:12-58, 478-533`). Matches are ordered by y, then x.
- **What `find` returns per element** (`reply.rs:69-91`): `role`, `label`, `value`, `bounds` {x, y, width, height},
  `visible`, `focused`, `disabled`, `path` (GPUI element ids), and `checked`/`selected`/`expanded` where they're
  reported.
- **How input reaches the app**: it's synthesised in-process and hit-tested the way real input is. `click` moves the
  pointer, then sends mouse down and up through `window.dispatch_event` (`session.rs:366-390`,
  `test.rs:174-210`). `type` sends one keystroke per character with `key_char` set (`test.rs:568-579`). The system
  pointer never moves, no OS IME is involved, and on macOS the app is kept from coming to the front
  (`driver/activation.rs`). After each command the runtime waits for two presented frames, or 100 ms
  (`runtime.rs:318-345`).

**A TypeScript Playwright-style shim could speak this protocol directly.** Start the debug app with
`GPUI_KIT_DRIVER=socket:/tmp/x.sock`, then write lines and read lines. Gaps the shim would hit:

- It can't read text that isn't an accessibility label or value. TESTING.md:85-95 says "Kit therefore has no general
  rendered-text `HasText` assertion".
- There's no tree dump, no subscription to changes (poll `find`), no clock control, and no clipboard command.
- Rows a virtual list hasn't drawn can't be found (TESTING.md:91-92).
- It's debug builds only, and stdin only on Windows.

### 1.3 Screenshots of a real window: where they work

`screenshot` and `record` call `window.render_to_image()` (`session.rs:527-541`, `runtime.rs:416-421`). That method
exists only under `test-support` (`gpui-0.3.0/src/window.rs:3552-3557`). It is forwarded to the platform window,
whose default implementation fails with "render_to_image not implemented for this platform"
(`gpui-0.3.0/src/platform.rs:1549-1554`).

| Window | `render_to_image` |
|---|---|
| Test window with a headless renderer (`HeadlessAppContext`) | yes (`gpui-0.3.0/src/platform/test/window.rs:727-737`) |
| macOS real window | yes, through Metal (`$R/gpui_platform_macos-0.3.0/src/window.rs:2601-2605`) |
| Windows real window | the code exists: `gpui_platform_windows-0.3.0/src/window.rs:1072-1078` calls `gpui_renderer_d3d11-0.3.0/src/directx_renderer.rs:518`. But Kit's docs say "Windows has none" (`driver.rs:29-31`, TESTING.md:209-212), so I couldn't confirm it works |
| **Linux X11 or Wayland real window** | **no**. `impl PlatformWindow for X11Window` (`gpui_platform_linux-0.3.0/src/linux/x11/window.rs:1420`) and `WaylandWindow` (`wayland/window.rs:1756`) don't override it, so the default error is returned |

So on Linux the driver can find, click and type in the real app but can't take screenshots or recordings of it. Two
ways round that:

- **Recommended**: host the app's views in a `HeadlessAppContext` and feed the same protocol to
  `gpui_kit::driver::Session`. `Session` is `pub` but `#[doc(hidden)]` (`driver.rs:43-46`), and
  `tests/driver_rendering.rs:84-118` does exactly this. That gives real wgpu pixels, real text and a deterministic
  clock. We'd write the socket bridge, about 100 lines, and add an "advance the clock" command. The protocol has none:
  `frame` only calls `simulate_next_frame` and `render_frame` (`session.rs:567-579`).
- Grab the X screen (Xvfb plus `xwd` or ImageMagick). That's outside Kit.

TESTING.md:211 calls the pinned platform crate "GPUI 0.3.8", while the Cargo.toml pins `gpui = "=0.3.0"`. The docs
are a little out of step with the code.

### 1.4 How element snapshots are made

They aren't read from the AccessKit tree. `.test_support()` (`gpui-base-1.0.0/src/test_support.rs:435`,
`observe.rs:20`) wraps an element that has an id. When it paints, the wrapper makes a fresh
`accesskit::Node::new(role)` and calls the element's own `write_a11y_info` on it (`test_support.rs:505-535`). The
result goes into a thread-local registry keyed by window (`test_support.rs:183-255`). So:

- Snapshots work with no screen reader connected.
- They see only elements registered with `.test_support()`. That's our equivalent of `data-testid`, and it does
  nothing in builds without `test-support` (`gpui-kit/src/lib.rs:239-240`).
- 25 gpui-component files register their own parts, for example menus, select, list, data_table, dialog, sheet,
  title_bar, the completion and code-action menus, and context_menu.
- Painted text is recorded separately: `gpui_kit::base::test_support::texts(window)` (`test_support.rs:258-315`) returns
  `TextSnapshot {path, text, bounds, visible}` for text that gpui-base's text components paint
  (`text/inline.rs:1414`). Text in a cached view is missed. Rust tests can use it, but the driver doesn't expose it.

GPUI also offers `Window::debug_a11y_tree_json()` (`window.rs:8046`): the last AccessKit `TreeUpdate` as JSON. It's
filled only while accessibility is active (`window.rs:4560-4583`). Tests can force that with
`simulate_accessibility_activation` (`app/test_context.rs:1068`).

### 1.5 Automating a release build through the platform's accessibility API

AccessKit publishes the real tree to AT-SPI on Linux, UIA on Windows and AX on macOS (section 2). GPUI turns an
AccessKit `Click` into a synthesised click at the node's centre, and handles `Focus` and `Blur` (`window.rs:8089-8121`).
An external runner such as pyatspi, a UIA client or AXUIElement could therefore find elements by role and name and
click them in a release build, though it couldn't type except through OS input. I haven't tried this.

---

## 2. Accessibility (gpui 0.3)

- **Architecture**: `gpui-0.3.0/src/window/a11y.rs:1-100`. Each frame builds an AccessKit `TreeUpdate`, and the
  platform adapter diffs it against the last one. An element gets a node only if it has a `GlobalElementId` and a role
  (`a11y.rs:58-62`). The tree is built only while an assistive technology is connected
  (`window.rs:8030-8041` `is_a11y_active`, `4560-4583`).
- **Platforms**: on all three desktops.
  - macOS: `accesskit_macos` 0.26 (`gpui_platform_macos-0.3.0/src/window.rs:2607`).
  - Windows: `accesskit_windows` 0.34 (`gpui_platform_windows-0.3.0/src/window.rs:1109-1129`).
  - Linux: `accesskit_unix` 0.22 (AT-SPI over D-Bus), for both X11 (`x11/window.rs:2018-2033`) and Wayland
    (`wayland/window.rs:2300-2315`).
- **Element API** on `StatefulInteractiveElement` (`gpui-0.3.0/src/elements/div.rs:1352-1560`):
  - Naming and role: `role(accesskit::Role)` (the full AccessKit role set), `accessibility_id` (becomes AXIdentifier,
    UIA AutomationId or AT-SPI AccessibleId), `aria_label`, `aria_description`, `aria_keyshortcuts`.
  - State: `aria_selected`, `aria_expanded`, `aria_toggled`, `aria_value`, `aria_placeholder`,
    `aria_numeric_value` with min, max and step, `aria_orientation`, `aria_level`.
  - Structure: `aria_position_in_set`, `aria_size_of_set`, row and column index and count.
  - Behaviour: `aria_active_descendant` (the active-descendant pattern), `a11y_synthetic_children` (extra nodes, such
    as an editor's text runs), and `on_a11y_action`.
- **Focus**: focus handles report focus to the tree. `Action::Focus`, `Click` and `Blur` have default handlers
  (`window.rs:8089-8121`). There's `focus_visible` styling and tab stops (`tab_stop.rs`).
- **Live regions**: a div can't set them; `AriaProperties` has no `live` field (`div.rs:2195-2217`).
  gpui-component's `LiveRegion` (`gpui-component-1.0.0/src/live_region.rs:1-130`) is a custom `Element` that writes
  `node.set_live(Polite|Assertive)` with role `Status` in `write_a11y_info`. Any custom element can do the same.
- **gpui-base**:
  - `a11y_disabled.rs`, `macos_accessibility.rs`, and `focus_trap.rs` for modals.
  - `reduce_motion.rs:1-30` reads the OS reduced-motion setting on macOS (NSWorkspace), Windows
    (`SPI_GETCLIENTAREAANIMATION`) and Linux (XDG portal `org.freedesktop.appearance reduced-motion`), and writes it
    into `App::reduce_motion`. Plain GPUI never reads it.
- The README says gpui-component's controls ship with roles, names and states "covered by tests". That's consistent
  with the `.test_support()` registrations above. I didn't audit each component.

---

## 3. Animation

### 3.1 GPUI core (`gpui-0.3.0/src/elements/animation.rs`, `spring.rs`)

- **Animation**:
  - `Animation { duration, oneshot, synced, easing: Rc<dyn Fn(f32)->f32>, max_fps, steps }` (`animation.rs:13-87`).
  - Applied with `.with_animation(id, anim, |el, t| …)`, chained with `.with_animations(id, vec, |el, ix, t| …)`
    (`animation.rs:96-131`).
  - `repeat()` loops it. `repeat_synced()` phase-locks it to an app-wide epoch. `with_steps(n)` behaves like CSS
    `steps()`. `with_max_fps` caps how often it renders.
- **What can animate**: the animator returns the element restyled, so **any style property animates**: opacity, size,
  inset, margin and padding, background, text and border colour, border widths, corner radii, shadows. That's a
  closure doing the interpolation, not a declarative CSS transition.
- **Easings**: `linear`, `quadratic`, `ease_in_out`, `ease_out_quint`, `heartbeat`, `bounce(f)`, `pulsating_between`
  (`animation.rs:541-605`). There's no cubic-bezier in core; gpui-base provides it (3.2).
- **Springs**:
  - `SpringConfig {stiffness, damping, mass}` steps analytically, independent of frame rate, and keeps velocity when
    the target changes (`spring.rs:8-80`).
  - `.with_spring(id, SpringAnimation::new(cfg).to(target).from(..).playback(Running|Paused|Stopped|Completed|Cancelled), …)`
    (`animation.rs:133-170`, `spring.rs:456-530`).
  - `sampled_easing(cfg, eps)` turns a spring into a duration easing (`spring.rs:538`). Springs interpolate `f32`,
    `Hsla`, `Pixels`, `Rems` and `Rgba` (`spring.rs:408-454`).
- **Clock**: `cx.background_executor().now()` (`animation.rs:296, 427`). That's the scheduler's clock, and
  `TestClock::advance` moves it in tests (`gpui_scheduler-0.3.0/src/clock.rs:11-46`). So **core animations are
  deterministic under `advance_clock`**.
- **Reduced motion**: with `App::set_reduce_motion(true)` (`app.rs:1518-1529`), a one-shot animation renders its end
  state and a repeating one its start, with no frames scheduled (`animation.rs:89-95, 433-440`).
- **Transforms**: only on SVG icons. `svg().with_transformation(Transformation::scale|translate|rotate|alpha)`, and
  `with_timed_transformation(TimedTransformation…)` moves the sprite inside the existing scene without re-rendering,
  for spinners (`elements/svg.rs:69-90, 264-330, 375-471`; `scene.rs:90-130`). The scene applies transforms to
  monochrome sprites only (`scene.rs:535-541`). **No div can rotate or scale.** Translation is possible: a custom
  element can paint its children under `window.with_element_offset` (`window.rs:4991`), which is how
  gpui-component's dialog entrance slides (`dialog/entrance.rs:29-40`).
- **Layout transitions** (FLIP, height to auto): there are none. You animate explicit numbers. gpui-base's
  `MotionReveal` measures content and reveals it by height.

### 3.2 gpui-base motion (`gpui-base-1.0.0/src/motion.rs`, 2,459 lines, and `motion/*.rs`)

- **`Easing`** (`motion/easing.rs:66-235`):
  - `Linear`, and `Ease`/`EaseIn`/`EaseOut`/`EaseInOut` with CSS's own control points.
  - `CubicBezier {x1,y1,x2,y2}`, solved properly for x and unclamped so it can overshoot.
  - `Steps {count, JumpStart|JumpEnd|JumpNone|JumpBoth}`, `LinearStops` (CSS `linear()`), and `Custom`.
  - `animation::cubic_bezier(..)` (`animation.rs:14`) gives a clamped closure for core `Animation::with_easing`.
- **`transition(id, target, Transition::new(d).delay(..).easing(..).reduced_motion(Finish|Continue), window, cx)`**
  (`motion.rs:118-200, 368-460`; `Transition` at 122, `transition_with_status` at 381):
  - It follows CSS transition rules. The first value is taken as is. A new target starts from the value sampled at
    that moment, and a reversal is shortened.
  - `TransitionState` keeps the state with the caller, which suits virtualised rows (`motion.rs:288-360`, struct at 304).
  - `MotionStatus` reports Idle, Delayed, Running or Finished.
- **`spring(id, target, Spring::new(response).with_damping(ζ).with_epsilon(e), …)`** (`motion.rs:563-760`): a
  SwiftUI-style response time with a damping ratio. It keeps velocity when the target changes, and costs nothing
  once at rest.
- **CSS `@keyframes`**: `animate_keyframes(id, Keyframes, Timing, …)` (`motion.rs:504-560`), with an easing per keyframe
  (`motion/keyframes.rs`) and `Timing` for delay (negative too), iteration count and direction (`motion/timing.rs`).
  `Discrete` switches a value at a set point.
- **Choreography**:
  - `Presence` (Entering, Present, Exiting, Absent) keeps an element mounted until its exit has played
    (`motion/presence.rs`).
  - `Sequence` chains transitions. `Stagger` (with an origin) gives list cascades.
  - `MotionReveal`. `NavStack` gives push and pop transitions (`nav_stack.rs`).
- **`MotionTransform`** carries translation, scale, rotation and opacity (`motion.rs:63-105`), but it's only data.
  Nothing paints scale or rotation for a subtree.
- **Clock**: `cx.background_executor().now()` (`motion.rs:330, 392, 528, 732`), so it's deterministic in tests.

### 3.3 Effects that run on the wall clock, which a test can't step

All of these call `std::time::Instant::now()`:

- gpui-base: TextView's stream fade (`text/state.rs:1399`), scrollbar fade (`scrollbar.rs`, 27 calls), scroll bounce
  and overscroll (`scroll_bounce.rs:693, 929`; `overscroll.rs`, 15 calls), toasts (`toast.rs`).
- gpui core: GIF and animated-WebP frame stepping (`gpui-0.3.0/src/elements/img.rs:334`).
- gpui-component: highlighter timing (`highlighter/highlighter.rs`).

TESTING.md:183-186 warns: "a test-clock wait is not an animation clock. Use reduced motion … or wait the actual legacy
entrance". For pixel tests, set reduced motion, or settle these effects, before taking a shot.

### 3.4 Motion in gpui-component

- **Tokens**: `Theme.motion: MotionTokens` (`theme/motion.rs`) sets durations of 0, 120, 180 and 280 ms, an enter
  curve `cubic-bezier(0.16,1,0.3,1)`, an exit curve `(0.4,0,1,1)`, a move curve `(0.2,0,0,1)`, two springs and two
  travel distances. These are all `pub` fields, so we can set Althar's own values.
- **Components that use motion**:
  - Chat: `MessageScroller`'s jump-to-latest fade and its bottom fade, 200 ms each (`message_scroller.rs:14-16, 412`).
    TextView's streamed-text fade, word by word or per character for CJK (`gpui-base/src/text/stream_fade.rs:1-60`,
    zero by default).
  - Overlays: dialog entrances `SlideDown`, `Fade`, `FadeSlide` and `None` (`dialog/entrance.rs:14-27`); sheet slide;
    popover settle; tooltip.
  - Controls and loading: switch, checkbox, progress, spinner, skeleton, shimmer (a 2 s sweep, `shimmer.rs:47-51`).
  - Navigation and disclosure: tabs, accordion and collapsible, notifications, dock tab panels.

**Can we express CSS transitions with cubic-bezier, and springs?** Yes. `transition` with `Easing::cubic_bezier`
matches CSS timing, and we get two kinds of spring. What's missing is what can be animated: transforms other than
translation, backdrop blur, and layout-driven sizes.

---

## 4. Rendering features against what a web kit uses

The scene can hold only these primitives: Shadow, Quad, Path, Underline, monochrome, subpixel and polychrome sprites,
Surface and NativeView (`gpui-0.3.0/src/scene.rs:493-503`).

| Feature | gpui 0.3 | Where |
|---|---|---|
| Rounded corners, per corner | yes | `Style.corner_radii: Corners<AbsoluteLength>` (`style.rs:289`) |
| Borders per side | per-side **widths**, one **colour**, solid or dashed | `style.rs:251, 282-285`; `Quad` (`scene.rs:866-874`). Different colours per side need separate quads |
| Box shadows | several, with offset, blur, spread and **inset** | `style.rs:292, 349-375`; `scene.rs:905-915` |
| Linear gradient | **two stops only**, at an angle, interpolated in sRGB or Oklab | `color.rs:775-930` (`colors: [LinearColorStop; 2]`) |
| Radial, conic or multi-stop gradient | no | `Fill` has a single variant `Color(Background)` (`style.rs:853-856`). Also has `pattern_slash` and `checkerboard` |
| Backdrop blur (backdrop-filter) | **no** | no blur primitive |
| Opacity | per element, but **multiplied into each primitive** (`window.rs:5021-5037`) | not group opacity: when an element fades, its overlapping children show through each other. `paint_layer` only batches and orders (`window.rs:5338-5352`) |
| Clipping | rectangles only | `ContentMask { bounds }` (`window.rs:2839-2850, 4972-4990`). `overflow_hidden` doesn't clip children to rounded corners, and there's no mask-image. Images do take `corner_radii` and `grayscale` (`scene.rs:1150-1158`) |
| Transforms | SVG sprites only (section 3.1) | |
| SVG | `svg()` from an asset path, a file path or bytes (`.data(&[u8])`), drawn as a **monochrome mask tinted by the text colour**, for icons (`elements/svg.rs:30-66`). Full-colour SVG goes through `img()` (resvg 0.49 with text and system fonts, gpui `Cargo.toml:459-466`) | |
| Raster images | PNG, JPEG, WebP (animated too), GIF (animated), BMP, TIFF, ICO, QOI, … (`Cargo.toml:369-388`; `platform.rs:3653-3662`; `img.rs:650-660`). Sources: asset, file path, URI over an HTTP client, bytes, or a custom loader (`img.rs:53-62`) | |
| Custom drawing | `canvas()` (`elements/canvas.rs:10`). `PathBuilder` can fill and stroke, takes a `dash_array`, and has move, line, curve, cubic-bezier and arc commands plus transform, translate, scale and rotate (`path_builder.rs`). `window.paint_path(path, Background)` can fill with a gradient (`window.rs:5605`). Also `paint_quad`, `paint_drop_shadows`, `paint_underline`, `paint_strikethrough`, `paint_svg`, `paint_image` | |
| Fonts from files at runtime | `cx.text_system().add_fonts(Vec<Cow<[u8]>>)` | `text_system.rs:304` |
| OpenType features (tnum, liga, …) | `font_features(FontFeatures(Arc<Vec<(String,u32)>>))` | `styled.rs:714`, `text_system/font_features.rs:8` |
| Variable fonts | **unconfirmed**. `FontWeight` is an f32, but I found no variation-axis handling in the Linux cosmic-text system | |
| Text decoration | underline (solid or wavy, thickness, colour) and strikethrough | `styled.rs:608-660` |
| Ellipsis and line clamping | `text_ellipsis`, `text_ellipsis_start`, `text_ellipsis_middle`, `line_clamp(n)` | `styled.rs:89-150` |
| Text selection | **not in GPUI**. gpui-base's window-wide `TextSelection`, `SelectableText` and `TextView` provide it (`text_selection.rs`, 7.4k lines). The spike confirmed drag-select and copy | |
| Bidi | right-to-left runs are shaped and ordered (`text_system/line.rs:267, 1756`). Wrapping says it works around "the lack of complete UAX #9 support" (`line_layout.rs:430-433`). gpui-base has `layout_direction.rs` for right-to-left layout | |
| Emoji | colour emoji through `paint_emoji` (`window.rs:5774`). The spike showed it | |
| Text engine | CoreText on macOS, DirectWrite on Windows, cosmic-text 0.19 on Linux. Metrics differ, so golden images must be per platform | |
| Grid and container queries | CSS grid through taffy (`Style.grid_*`), and `container_query.rs` | |

**Transparent and blurred windows**: `WindowBackgroundAppearance` has Opaque, Transparent, Blurred, MicaBackdrop and
MicaAltBackdrop (`platform.rs:3127-3147`).

- **macOS**: Blurred puts in an `NSVisualEffectView` with material `UnderWindowBackground`, blending behind the window
  (`gpui_platform_macos-0.3.0/src/window.rs:280, 4289-4297`). You can't choose the material.
- **Windows**: Blurred uses `SetWindowCompositionAttribute` accent 4. Mica and Mica Alt use DWM, on Windows 11 only
  (`gpui_platform_windows-0.3.0/src/window.rs:940-960`).
- **Linux**: Wayland blurs only under KDE (`org_kde_kwin_blur`, `wayland/window.rs:2528-2560`). On X11, Blurred is
  plain transparency (`x11/window.rs:1655-1659`). GNOME gives no blur.

---

## 5. Windows and the platform

The `Platform` trait is at `gpui-0.3.0/src/platform.rs:394`, `WindowOptions` at `platform.rs:2829` and `WindowKind`
at `platform.rs:3067`.

| Need | gpui 0.3 / gpui_platform | Gap or other crate |
|---|---|---|
| Several windows | yes | |
| Popup or overlay windows | `WindowKind::PopUp` (macOS: a non-activating NSPanel; Windows: `WS_EX_TOPMOST\|WS_EX_TOOLWINDOW`; X11: a notification-type override-redirect window), `Floating`, `Dialog`. **`AnchoredPopup` (a native popup anchored to its parent) exists only on Wayland**; macOS, Windows and X11 refuse it (`macos platform.rs:757`, `windows window.rs:454`, `x11/window.rs:483`). In-window overlays use `anchored()` and `deferred()` | gpui-component's popups stay inside the window (`beyond_window.rs:1-30`); only the gpui-fast backend can draw past the window edge |
| Always on top | only through `PopUp` (topmost) or `Floating` (above its parent; NSFloatingWindowLevel on macOS) | no toggle for an ordinary window |
| Frameless window with a custom title bar | `TitlebarOptions {title, appears_transparent, traffic_light_position}` (`platform.rs:3053`); `window_decorations` Client or Server (X11 and Wayland); `app_owns_titlebar_drag` (macOS); `start_window_move`, `start_window_resize`, `on_hit_test_window_control` (Windows snap layouts) | gpui-component's `TitleBar` draws Linux and Windows window controls (`title_bar.rs`). `WindowBorder` draws a client-side frame, shadow and resize edges (`window_border.rs`) |
| Tray icon or menu-bar status item | **none**: no NSStatusItem, `Shell_NotifyIcon` or StatusNotifierItem in any platform crate | `tray-icon` (MIT/Apache). On Linux it needs GTK or libappindicator and its loop alongside GPUI's calloop. Unproven |
| Application menus | `set_menus` is the native menu bar on macOS (`macos platform.rs:1180`). Windows and Linux only store the menus (`windows platform.rs:971`, `linux platform.rs:1046`); gpui-component's `AppMenuBar` draws them in the window (`menu/app_menu_bar.rs`). Dock menu on macOS; jump list on Windows | |
| Context menus | gpui-component `ContextMenu` and `PopupMenu`, drawn in the window. `native_menu::NativeMenu` is the OS's own popup menu on macOS and Windows, with a drawn fallback on Linux (`native_menu/mod.rs:1-60`) | |
| Global shortcuts | **none** | `global-hotkey` (MIT/Apache; X11 yes, Wayland no), or the XDG GlobalShortcuts portal through `ashpd` (already a dependency) |
| File dialogs | `prompt_for_paths` and `prompt_for_new_path`. Linux goes through the XDG portal (`ashpd`) and fails if no portal is running (`linux platform.rs:818-860`) | |
| Clipboard | text, images and file paths (`ClipboardEntry`, `platform.rs:3373-3380`); the X11 and Wayland primary selection; macOS find pasteboard | |
| Drag and drop in | files on every platform (`FileDropEvent`; `ExternalPaths`, `interactive.rs:715`) | text or URL drops: none found |
| Drag and drop out | files only (`ExternalDragPayload::Files`, `interactive.rs:727`), on **macOS and Wayland** (`macos window.rs:2474-2478`, `wayland/window.rs:2150-2154`). **Not on Windows or X11** | |
| System notifications | `show_system_notification` and responses: macOS, Windows toasts (`windows system_notifications.rs`), Linux XDG through notify-rust. gpui-component `Notification` is either an in-app toast or delivered to the OS | |
| Open a URL, reveal a path | `open_url`, `reveal_path`, `open_with_system` | |
| Deep links | macOS: `register_url_scheme` and `on_open_urls` (`macos platform.rs:816-866`). **Linux and Windows: `register_url_scheme` returns "unimplemented"** (`linux platform.rs:1164-1166`, `windows platform.rs:1158-1160`), and `on_open_urls` is stored but never called | our own: arguments plus forwarding through a single instance, and .desktop or registry entries at install |
| Single instance | **none** | our own lock plus a socket or named pipe (or `single-instance`, MIT) |
| Credentials | Keychain, the Windows Credential Manager, Secret Service (`write_credentials`, `platform.rs:655`) | |
| Other | power, thermal state, idle-sleep prevention, appearance changes, display hot-plug, `restart`, Wayland layer-shell, screen capture (a feature) | |

Some Windows methods are `unimplemented!()`: `hide_other_apps` and `unhide_other_apps`
(`windows platform.rs:730-739`). `path_for_auxiliary_executable` isn't implemented on Windows either.

### 5.1 Wanted for the edge: the island round a Mac's notch, and a sheet kept hidden

What the shell's port (`apps/native/crates/app/src/edge.rs`) needs to draw the island as Electron's main does
(`apps/desktop/src/main/edge/edgeWindows.ts`, `showIsland`, `placeIsland`, the 80 ms `watch`), read against
`gpui_platform_macos-0.3.0/src/window.rs`. Already there, and used as is:

- `WindowKind::PopUp` is a `GPUIPanel` (`NSPanel`, `window.rs:108`) with `NSWindowStyleMask::NonactivatingPanel`
  (`:1077`), at `NSPopUpWindowLevel` (`:1323`, the level Electron's `setAlwaysOnTop(true, 'pop-up-menu')` sets), joining
  all Spaces and full-screen ones (`:1328`).
- `WindowOptions { focus: false, show: true }` orders it front without making it key (`:1383`), Electron's
  `showInactive`; `acceptsFirstMouse:` answers YES (`:4000`), Electron's `acceptFirstMouse`.
- `PlatformWindow::mouse_position` reads `mouseLocationOutsideOfEventStream` (`:1786`), so the island's own window can
  poll where the pointer is every 80 ms while it lets clicks through, as Electron polls `getCursorScreenPoint`.
- `WindowBackgroundAppearance::Transparent` for its clear background.

Patch 0017 (`apps/native/vendor/patches`) gives 1, 2, 3 and 4 as `Window::set_mouse_passthrough`, `set_focusable`,
`set_window_shadow` and `set_window_visible` (runtime switches rather than options, so `WindowOptions` keeps its
fields): all four on macOS; on Windows 2 and 4, with 1 waiting for a layered window's drawing through
DirectComposition to be confirmed; nothing yet on Linux. What the patch had to do, each a member of `PlatformWindow`
(and `Window`), macOS first:

1. **Clicks through where it draws nothing:** `PlatformWindow::set_mouse_passthrough(&self, through: bool)`, on macOS
   `[native_window setIgnoresMouseEvents: through]`. The app sets it from the poll: through while the pointer is off
   what the island draws (`althar_shell::edge::pointer_on`), not while it is on it (Electron's
   `setIgnoreMouseEvents(!on, { forward: true })`; `forward` is Windows' only). Windows: `WS_EX_TRANSPARENT |
   WS_EX_LAYERED` toggled with `SetWindowLongPtrW`; X11: an empty input shape (`XShapeCombineRectangles`, `ShapeInput`).
2. **Never the key window:** `WindowOptions::focusable: bool` (default true). `GPUIPanel`'s `canBecomeKeyWindow` (the
   `yes` at `window.rs:428`, shared with `GPUIWindow`) answers the window state's `focusable` instead, so typing stays in
   the app the person is in (Electron's `focusable: false`). Windows: `WS_EX_NOACTIVATE`.
3. **No shadow:** `WindowOptions::shadow: bool` (default true), `[native_window setHasShadow: NO]` where false
   (Electron's `hasShadow: false`): a transparent panel otherwise draws AppKit's shadow round its whole frame.
4. **Hidden and shown again without closing:** `PlatformWindow::set_visible(&self, visible: bool)`, `orderOut:` and
   `orderFront:` (never `makeKeyAndOrderFront:`), keeping the window, its view and its frame. The island hides while
   Althar's own window is in front and shows when it isn't (`placeIsland`, after `FOCUS_SETTLE`, 120 ms); the menu bar's
   sheet is kept hidden three minutes between clicks so it opens again at once (`SHEET_KEPT`). Windows: `ShowWindow`
   `SW_HIDE` / `SW_SHOWNOACTIVATE`; X11: unmap and map. This is the "GPUI can't hide an open window" limit that
   `crates/window/PORTING.md` works round with `views::Frame`; the edge has no such way round.
5. **Over the menu bar:** the island's frame starts at the notch's top (y 0, in the menu bar). A borderless window isn't
   constrained, so this should need nothing; if AppKit moves it under the menu bar, `GPUIPanel` overrides
   `constrainFrameRect:toScreen:` to return the frame as it is for a `PopUp` (Electron's `enableLargerThanScreen`).
   To be confirmed on a Mac with a notch.

With these, the app makes the island as a `PopUp` of 600×640 points centred on the notch
(`althar_shell::edge::find_notch`, ported), transparent, not focusable, without a shadow, shown inactive, letting clicks
through, and draws the kit's `Island` in it; that and the island's screen are the app's and the kit's work after the
patch.

The app does this now (`apps/native/crates/app/src/island.rs`, on `althar_shell::edge`'s `island_on_primary`, `Front`
and `island_after`, which decide where it goes, when it shows and when clicks go through, and are held by tests). It
has not run on a Mac, and says at its top what it lacks: its sheet (the edge's screen), a call said beside the notch,
a notch on a screen other than the primary one, and screens that change. One more member is wanted of the patch: a
`Window` method that reads `PlatformWindow::mouse_position` and nothing else. `Window::mouse_position` is the last
event's, and a window that lets the pointer through hears none, so the island's look goes through
`Window::bounds_changed`, the one public call that asks the platform, which also asks for a frame: the island is drawn
again every 80 ms while it shows.

---

## 6. gpui-component 1.0.0: its components, theming and how far they can be restyled

gpui-component is 144,277 lines of Rust. gpui-base, its unstyled foundation, is 178,430. The README claims "75+
components and primitives" (README:39). Every `pub mod` in `src/lib.rs:28-100` is listed below, with its size in
lines.

| Module | Lines | What it is |
|---|---:|---|
| accordion | 686 | accordion and accordion items |
| alert | 350 | inline alert with variants |
| attachment | 1,842 | file attachment chips: status, media, title, actions, groups |
| avatar | 593 | avatar and avatar group |
| badge | 166 | count, dot or icon badge |
| breadcrumb | 324 | breadcrumb trail |
| bubble | 479 | chat bubble with variants and reactions |
| button | 4,623 | Button (variants, sizes, custom variant), ButtonGroup, DropdownButton, Toggle, ToggleGroup |
| carousel | 3,891 | carousel with previous, next and pagination |
| chart | 7,321 | Area, Bar, Candlestick, Sankey, Line, Radar and Pie charts (on `plot`) |
| checkbox | 796 | checkbox |
| clipboard | 213 | copy-to-clipboard button |
| collapsible | 145 | expand and collapse region |
| color_picker | 971 | colour picker and select |
| combobox | 2,145 | filterable select with a custom trigger |
| command | 4,005 | command palette: search field over a grouped, filtered command list |
| description_list | 412 | key and value list |
| dialog | 3,477 | Dialog and AlertDialog with header, footer, close and actions; entrance motion; opened through `WindowExt::open_dialog` |
| diff | 11,159 | read-only, virtualised patch view in unified or split mode: syntax highlighting, word-level spans, hunk expansion, sticky headers, annotations, gutter markers, line selection and copy, next and previous change, conflict resolution |
| dock | 5,016 | DockArea: panels, draggable tabs, nested splits, edge docks, zoom; it can be saved and restored |
| empty | 529 | empty state |
| form | 905 | form and field layout |
| grid_layout | 105 | skin for gpui-base's drag and resize grid |
| group_box | 216 | titled group box |
| highlighter | 8,915 | syntax highlighting: tree-sitter (`tree-sitter-*` features) or syntect with two-face (the `syntect` feature); LanguageRegistry, HighlightTheme |
| history | 1 | re-export of gpui-base's history |
| hover_card | 245 | delayed hover popup |
| input | 11,687 | Input, Textarea, Editor (gutter, folding, search, diagnostics, LSP-like completions, hover, code actions, definitions, inlay hints, semantic tokens, document colours), NumberInput, OtpInput, InputGroup and its addons, token input. The editing engine is gpui-base's (53k lines), which adds spell-check hooks, undo, IME and masks |
| kbd | 427 | keyboard shortcut label |
| label | 619 | text label with match highlighting |
| link | 217 | link (`<a>`) |
| list | 2,441 | virtualised `List` with a delegate: sections, search, loading, selection |
| live_region | 171 | announced status text |
| marker | 536 | status marker with loading styles |
| menu | 4,931 | PopupMenu, ContextMenu, DropdownMenu, AppMenuBar (for Windows and Linux) |
| message | 600 | chat message: avatar, header, content, footer, alignment |
| message_scroller | 1,444 | virtualised chat list that follows its newest item, with a jump-to-latest button and a bottom fade |
| native_menu | 1,390 | popup menu drawn by the OS (macOS and Windows; drawn fallback on Linux) |
| notification | 1,894 | toasts in the app or OS notifications, and a notification list |
| pagination | 366 | pager |
| plot | 667 | chart building blocks: axes, cross lines, dots, tooltips |
| popover | 1,088 | anchored popover |
| progress | 520 | progress bar and circle |
| questionnaire | 2,271 | survey and question flows |
| radio | 596 | radio button and radio group |
| rating | 440 | star rating |
| resizable | 162 | resizable panel groups (re-exported) |
| scroll | 1,446 | `Scrollable` and scrollbars (fading overlay, shown on hover, or always) |
| searchable_list | 1,485 | data model for searchable lists |
| select | 1,816 | select dropdown |
| separator | 155 | divider |
| setting | 4,458 | settings pages, groups, items and typed fields |
| sheet | 612 | side drawer that slides in |
| shimmer | 654 | loading highlight that sweeps across text |
| sidebar | 2,535 | sidebar that collapses to icons, with menus, groups, header and footer |
| skeleton | 111 | skeleton placeholder |
| slider | 495 | slider |
| speech | 4,177 | microphone capture, waveform, button and indicator; system recognisers on macOS and Windows; **Linux needs its own recogniser** (`speech/mod.rs:1-11`) |
| spinner | 139 | spinner |
| status_bar | 116 | status bar |
| stepper | 878 | stepper |
| switch | 796 | switch |
| tab | 3,803 | Tab and TabBar with several variants |
| table | 6,917 | DataTable: virtual rows and columns, fixed and resizable columns, sorting, cell and row selection; also a simple Table |
| tag | 321 | tag or chip |
| text | 3,927 | `TextView` for markdown (GFM tables, footnotes, frontmatter, math through plugins) and HTML, with selection and streaming; a facade over gpui-base's 42k-line text engine |
| theme | 5,217 | Theme, ThemeRegistry (JSON, hot reload through `notify`), ThemeColor, semantic tokens, motion tokens |
| toolbar | 379 | toolbar with roving focus |
| tooltip | 1,330 | tooltip |
| tree | 267 | tree view |
| (crate root) | | `TitleBar`, `WindowBorder`, `WindowExt` (`open_dialog`, `open_sheet`, `push_notification`), `VirtualList` (`v_virtual_list` and `h_virtual_list` with rows of different sizes), `Root`, `Icon` and `IconName` (Lucide), `calendar`, `date_picker` and `time_field`, `Size` (xs, sm, md, lg), the inspector (debug builds) |
| touch_selection | 553 | private: touch selection handles and edit menu (mobile) |

**Theming** (`theme/mod.rs:162-232`, `theme/theme_color.rs:61`, `theme/schema.rs:40-108`):

- `Theme` is a global that holds:
  - `colors: ThemeColor`, a **fixed struct of 137 named colours**: background, foreground and primary, the
    `button_*` variants, `list_*`, `table_*`, `tab_*`, `sidebar_*`, `chart_1..5`, `scrollbar_*` and so on.
  - `tokens`, the same colours as `ThemeToken`s that may carry gradients.
  - `font_family` and `font_size`; `mono_font_family` and `mono_font_size`.
  - `radius`, `radius_lg` and `window_radius`.
  - `shadow: bool`, `focus_ring: bool`, `scrollbar_mode`, `motion: MotionTokens` and `cursor_blink`.
- `Theme::update(cx, |t| …)` edits it and keeps both copies in step. Themes load from JSON (`ThemeConfig`, plus a
  semantic token file covering colours, radii, spacing, typography and shadows).
- gpui-base's `SemanticThemeTokens` (`gpui-base/src/theme_tokens.rs`) adds radius steps `none` to `full`, spacing
  `xxs` to `xxl`, typography `xs` to `xl` plus mono, and shadows `sm`, `md` and `lg`.
- **We can't add our own tokens to `Theme`**; they'd go in a global of our own. Components read particular fields
  (`cx.theme()` appears about 990 times in the source).

**How far one instance can be restyled**:

- About 80 component types implement `Styled`. The caller's `StyleRefinement` is applied over the component's outer
  box (e.g. `button/button.rs:809-828`).
- What's inside is fixed in code: item padding, icon sizes, how indicators are drawn, how motion is choreographed, and
  the shadcn proportions in general. Sizes come from the `Size` enum.
- Recolouring and re-radiusing are cheap. Exact pixel parity with a different design is not.

**Recommendation for Althar**:

- Build Althar's kit on **gpui-base**. Its README calls it "unstyled behavior, … presentation belongs to the
  application"; `Button::new` "has no padding, background, radius, or size". Base supplies focus, keyboard, a11y,
  positioner and popups, focus traps, virtual lists, the text and editor engines, motion, and scroll physics. Our kit
  then owns the look and motion, which is also where Althar's tokens and words would live.
- Use gpui-component, or vendor or fork it (Apache-2.0), for the heavy widgets whose look the theme can largely
  reach: Editor or Textarea, Diff, TextView, DataTable, MessageScroller, Dock.

---

## 7. Missing pieces

- **Webviews**:
  - macOS: GPUI has `NativeView` (`gpui-0.3.0/src/window/native_view.rs:30-125`), which composites an `NSView`
    beneath GPUI content so GPUI elements can draw over it. It handles focus and key routing (key equivalents go to
    the page first, except reserved actions). `examples/native_view.rs` embeds a live **WKWebView**.
  - **`NativeView::new` fails on every other platform** (`native_view.rs:32-33, 96-100`).
  - `Window` implements `HasWindowHandle` (`window.rs:8607`). So wry could build a WebView2 as a child HWND on
    Windows, but it would draw above all GPUI content: no overlays on top, and nothing like NativeView's focus routing.
  - Linux: wry needs WebKitGTK with GTK initialised and its GLib loop pumped, next to GPUI's calloop loop. I haven't
    tried it, and I consider it risky. wry and tao are Apache-2.0 OR MIT.
- **Terminal**:
  - Nothing in gpui or gpui-component.
  - `alacritty_terminal` (0.26.0, Apache-2.0) is the usual engine. Zed draws its terminal with it on GPUI, but Zed's
    `terminal` and `terminal_view` crates are GPL-3.0, as far as I know (not checked here), so they can't be copied.
    We'd write the grid element ourselves.
  - `vte` (Apache/MIT) does lower-level parsing.
- **PDF**: nothing.
  - `pdfium-render` (MIT/Apache; ships the PDFium binary, which is BSD/Apache) renders pages to images for `img()`.
  - `hayro` (Apache/MIT, pure Rust) is younger.
  - `mupdf` is **AGPL-3.0, not allowed**.
- **Code highlighting**: the `tree-sitter` feature plus one feature per language. These are the grammar crates
  gpui-component pins, all MIT except elixir (Apache-2.0) and astro and svelte (MIT or Apache): bash, c, cmake, cpp,
  c-sharp, css, diff, elixir, embedded-template (ejs and erb), go, graphql, html, java, javascript, jsdoc, json,
  kotlin, lua, make, markdown and markdown-inline, php, proto, python, ruby, rust, scala, sql, svelte, swift, toml,
  typescript and tsx, yaml, zig, astro. `tree-sitter-languages` enables them all. The alternative is the `syntect`
  feature (syntect is MIT; two-face, which supplies bat's syntax set, is MIT/Apache). **They're off by default**, which
  is why the spike's code blocks had no colour.
- **Spell checking**: `gpui-base/src/input/base/spelling.rs` is only a **`SpellChecker` trait**
  (`misspelled_words`, `guesses`, `learn`). It underlines misspelled words, and a context menu offers corrections and
  "learn". **It comes with no dictionary and no platform checker**; the only implementation is a test's word list
  (`spelling.rs:196`). Ours are the system's (`crates/shell/src/spelling`), of these:
  - macOS `NSSpellChecker` through objc2-app-kit, which is already a dependency.
  - Windows `ISpellChecker` through the `windows` crate.
  - Linux `spellbook` (MPL-2.0, pure Rust, reads Hunspell dictionaries) or Hunspell itself (C, tri-licensed
    MPL/GPL/LGPL) with permissively licensed dictionaries such as SCOWL's en_US.

---

## 8. Licences

I ran `cargo tree --locked --offline -e normal,build --target all --format "{p}|{l}"` in `/home/user/gpui-spike/kit`
after `cargo fetch --locked` (937 distinct packages; default features plus everything platform-specific). Most are
MIT, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0, 0BSD or Unlicense. The rest:

| Crate | Licence | How it's pulled in | Does it matter? |
|---|---|---|---|
| dwrote 0.11.5 | MPL-2.0 | zed-font-kit → gpui_platform_apple (the macOS and iOS platforms). zed-font-kit takes it only for Windows targets (`zed-font-kit-0.3.0/Cargo.toml:134`), and only the Apple platforms use zed-font-kit | in practice it isn't compiled into any build. If it were, MPL-2.0 is a weak, file-level copyleft that can ship with Apache-2.0 code as long as its unmodified source stays available (it's on crates.io) |
| option-ext 0.2.0 | MPL-2.0 | dirs-sys → dirs → shellexpand → `rust-embed-impl` (a proc-macro) → rust-embed → gpui-kit-assets | runs only at build time, inside the macro, and isn't linked into the app |
| cbindgen 0.28.0 | MPL-2.0 | build-dependency of gpui_platform_apple | a build tool, not linked |
| self_cell 1.3.0 | Apache-2.0 OR GPL-2.0-only | cosmic-text → gpui_renderer_wgpu (Linux) | take it as Apache-2.0 |
| r-efi 5.3.0 and 7.2.0 | MIT OR Apache-2.0 OR LGPL-2.1+ | getrandom (UEFI targets only) | take it as MIT or Apache |
| notify 9.0.1 | CC0-1.0 | gpui-component (theme hot reload) | public domain, permissive |
| tiny-keccak 2.0.2 | CC0-1.0 | const-random-macro → ahash → zed-xim | permissive |
| xxhash-rust 0.8.21 | BSL-1.0 | notify | Boost, permissive |
| ryu 1.0.23 | Apache-2.0 OR BSL-1.0 | serde_json | permissive |
| Lucide icons (in gpui-kit-assets) | ISC (`LICENSE-LUCIDE`) | default `assets` feature | permissive; keep the notice |

- **No GPL, AGPL or LGPL-only crate is in the graph.**
- Optional features that aren't in the spike's graph, with licences looked up on crates.io: every tree-sitter grammar
  above (MIT or Apache), tree-sitter (MIT), syntect (MIT), two-face (MIT/Apache), cpal for `speech` (Apache-2.0). The
  `driver` feature's extra dependencies (image, smol, serde_json, anyhow, objc2) are MIT/Apache.
- Candidates outside the graph: alacritty_terminal (Apache-2.0), wry and tao (Apache/MIT), tray-icon, muda and
  global-hotkey (MIT/Apache), notify-rust (MIT/Apache), pdfium-render (MIT/Apache), hayro (Apache/MIT), spellbook
  (MPL-2.0). **mupdf is AGPL-3.0: don't use it.**
- gpui embeds fonts only in tests (IBM Plex and Lilex, `svg_renderer.rs:554`, `cosmic_text_system.rs:1217`), so the app
  ships none of them.

---

## 9. Signs of maturity

- **Releases** (from the crates.io API):
  - gpui-component 1.0.0, gpui-base 1.0.0 and gpui-kit 1.0.0 were published on **2026-12-14**, six days before this
    survey. Before that came 0.13.0 on 12-07, 0.12.0 on 11-30, 0.11.0 on 11-23, 0.10.0 on 11-16, 0.9.x on 11-02 and
    11-09, and 0.8.1 on 10-26: **a release every week**.
  - gpui-component has been on crates.io since 2025-02 and has 1.42M downloads. gpui-base and gpui-kit first appeared
    in 2026-08 and 2026-09.
  - gpui 0.3.0 was published on **2026-12-09**; the version before it was 0.2.2, in 2025-10.
  - GPUI's README says it is pre-1.0 with breaking changes and **has no minimum Rust version: it tracks the latest
    stable**. The spike needed Rust 1.100, and 1.97 failed.
- **Size and tests**:

  | Crate | Lines | Test functions |
  |---|---:|---:|
  | gpui 0.3.0 | 116,156 | 673 |
  | gpui-base | 178,430 | 2,231 |
  | gpui-component | 144,277 | 1,293 |
  | gpui-kit | 30,967 | 528 (mostly UI integration suites: input 2k+ lines, menus, collections, diff, dock, overlays) |
  | gpui_platform_linux | 17,729 | 64 |
  | gpui_platform_macos | 12,392 | 19 |
  | gpui_platform_windows | 11,219 | 27 |
  | gpui_renderer_wgpu | 7,279 | 55 |

  Counts are of `#[test]` and `#[gpui::test]`-style attributes, counted with grep.
- **Platforms claimed**: macOS, Windows, Linux (X11 and Wayland), WebAssembly, and mobile through
  `Application::with_platform`. GPUI adds "experimental iOS". gpui-component says it has been "used to build Longbridge
  Pro from day one".
- **Known gaps stated in the docs**:
  - TESTING.md:31-33, 60-62, 85-95, 183-186 and 203-219: OS IME, a11y actions, the system clipboard and pixels "need
    separate evidence". There's no assertion on rendered text in general. Snapshots can't see an ancestor's opacity or
    inspect pixels. Old animations run on the wall clock. There's no Windows headless renderer, and it isn't a
    golden-image suite.
  - driver.rs: debug only; screenshots need an offscreen renderer.
  - The speech module has no recogniser on Linux.
  - NativeView is macOS only.
  - `beyond_window`: popups can't leave the window on the default engine.
- **Gaps found in the source but not stated**:
  - No `render_to_image` for Linux's real windows.
  - Deep links and URL schemes are unimplemented on Linux and Windows.
  - Linux's `set_dock_menu` is a `todo(linux)`.
  - `hide_other_apps` is `unimplemented!()` on Windows.
  - X11 has no blur.
  - TESTING.md cites "GPUI 0.3.8" while the code pins 0.3.0.
- **From the spike**:
  - A capital Ü came out lowercase under xdotool; the cause wasn't checked.
  - The jump-to-latest button drew without its icon. That's likely because the spike didn't register
    `gpui_kit::assets::Assets`, which `lib.rs:34` says components need; not checked.
  - It measured 130–139 MB PSS against 371–416 MB for Electron.

### What I couldn't confirm

- Whether Windows real-window screenshots work through D3D11. The code exists and Kit's docs say otherwise.
- Whether the driver runs in a release build with a per-package `debug-assertions` override.
- Variable-font axes.
- Automating through AT-SPI or UIA.
- wry on Linux or Windows alongside GPUI.
- tray-icon or global-hotkey alongside GPUI's event loops.
- Whether each gpui-component component's accessibility is complete.
