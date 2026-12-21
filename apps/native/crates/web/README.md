# Web content

Pages beside a conversation, canvases, offscreen screenshots and PDF export, for the native app
([the plan](../../../../docs/plans/native.md), "What GPUI lacks", Webviews; [the gate](../../../../docs/research/native-gates.md#web-content-cef-drawn-into-a-gpui-window)).

| Crate | What it holds |
|---|---|
| `althar-web` (here) | No GPUI, no CEF: the protocol between the window and the helper, frames over shared memory, CEF's download on first use, when the helper runs, the app's end of it (`Web`, `Devtools`), the agents' pages (`Beside`, `Agent`), screenshots (`shots`), canvases (`canvases`), and the rules Electron's main process kept, each module naming the TypeScript it ports |
| `althar-web-helper` | CEF, windowless, in a process of its own: each page painted into its mapping, the window's input, DevTools passed through, the guards, dialogs, `<select>` lists, input methods, the canvas scheme |
| `althar-web-view` | GPUI: a page's newest frame painted as an image, the person's mouse, wheel, keys, focus and input method passed back, its dialog drawn over it (`PageView`); and the page with its bar, the kit's `PagePanel` and `PageFrame` round it (`PagePane`) |

The app (`crates/app/src/pages.rs`) holds one `Web` for every window, answers the runtime's `page` and `screenshot`
messages on the control channel, and shows an owner's page, with its bar, beside its conversation
(`ThreadScreen::set_beside`): one an agent opened, or one the person opens (`open_beside`).

## Processes

```
window process ──stdin/stdout, one JSON line a message (protocol.rs)──▶ althar-web-helper ──▶ CEF's subprocesses
      ▲                                                                       │
      └──────────── frames: a mapped file per page, two slots (frames.rs) ◀───┘
```

The helper starts as the first page opens and stops 30 seconds after the last closes (`lifetime.rs`); one page costs
its eight processes about 274 MB (PSS, Linux), all given back when it stops. Agents drive a page through CEF's
DevTools API (`SendDevToolsMessage`), never a port.

## Working on it

CEF isn't in the repository or any installer: the app fetches it the first time a page opens. For development, fetch
it as the app does, then point the live tests at it:

```bash
cd apps/native
export CARGO_TARGET_DIR=…   # one for every build
cargo run --release -p althar-web --example install_cef -- /tmp/althar-data
export ALTHAR_CEF_DIR=/tmp/althar-data/web/cef-158.0.7-linux64
cargo test --release -p althar-web                      # the rules, the download against a local server, …
cargo test --release -p althar-web-helper --test live    # CEF itself: skipped, saying so, without ALTHAR_CEF_DIR
```

The agents' tests need Electron's in-page driver, built from `apps/desktop`
(`npx vp build --config vite.overlay.config.ts`, giving `dist/overlay/overlay.js`); the app finds it there in
development, beside its binary in a package (`resources/overlay/overlay.js`), or at `ALTHAR_OVERLAY`. A packaged app
also needs `althar-web-helper` beside its own binary; on macOS, in app bundles among Althar's frameworks (below).

To see a page with its bar without a runtime, under Xvfb or on a desktop (press its buttons with the mouse, or
`xdotool`):

```bash
cargo build --release -p althar-web-helper
cargo run --release -p althar-web-view --example pane -- http://127.0.0.1:8000/ 1000x700
```

To see a page in the app under Xvfb: build `althar-native` with `--features test-hooks`, run it with
`ALTHAR_DRIVER=socket:<path>`, and drive it (`open thread <id>`, `page open <url>`, `page eval <script>`,
`agent <owner> <call as JSON>`, `click x y`, `type …`). Linux needs Mesa's software Vulkan (`mesa-vulkan-drivers`)
for the window to draw where there is no GPU. The driver's `screenshot` isn't implemented on X11: take the screen
(`import -window root`).

## macOS and Windows

`.github/workflows/native-web.yml` builds, lints and runs all of the above on Linux, macOS and Windows, fetching CEF
with the same example and building the in-page driver, so no live test is skipped. The live tests take the helper to
start from `ALTHAR_WEB_HELPER` where it is set, which is how the workflow starts it as a package would:

- Windows: a copy in a folder that holds no CEF (cargo's build leaves CEF beside the binary it built), so `libcef.dll`
  is found through `PATH`, where the download unpacked it.
- macOS: `crates/web-helper/macos/bundles.sh <helper> <folder>` lays out `Althar Web Helper.app` and a bundle beside
  it for each kind of subprocess (`(Renderer)`, `(GPU)`, `(Plugin)`, `(Alerts)`), each a copy of the helper, signed
  ad hoc; with `hardened`, signed with the hardened runtime and `helper.entitlements`, as a notarized app's are.
  Althar's package puts them in `Althar.app/Contents/Frameworks` and signs them with its own identity. Without
  `ALTHAR_WEB_HELPER` the tests run the plain program cargo built, which starts itself for every subprocess. With
  `strict`, the hardened runtime and no entitlement, no page draws on Apple silicon: V8 needs the JIT's.

With `ALTHAR_WEB_DEBUG` set, the live tests say each line a page's helper said and the helper says what Chromium told
it of a popup, which is how a failure on a platform nobody has at hand is read from its run.

## Not here yet

`althar-web`'s crate documentation (`src/lib.rs`) keeps the list of what Electron did that isn't here yet, and of what
CI did and didn't show on macOS and Windows.
