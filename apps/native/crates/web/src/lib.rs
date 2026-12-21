//! Web content for the native app (docs/plans/native.md, "What GPUI lacks", Webviews): pages beside a conversation,
//! canvases, offscreen screenshots and PDF export, drawn by CEF in a helper process the window starts on demand
//! (`althar-web-helper`) and stops a little after the last page closes.
//!
//! This crate is what neither GPUI nor CEF needs to say: the protocol between the window and the helper, a page's
//! frames over shared memory, CEF's download the first time a page opens, the helper's lifetime, and the rules
//! Electron's main process kept for pages and canvases (`apps/desktop/src/main/browser`, `canvases`), each module
//! naming the file it ports.
//!
//! # What Electron did that isn't here yet
//!
//! - From pages.ts: the comment overlay's marks and pins, what an action set going (`aftermath`), network logs
//!   beyond failed loads, refusals and downloads, and the worker previews and tunnels (`workerPreview*.ts`,
//!   `workerTunnels.ts`, which go through the workspace's connection). Here: the agents' calls, yielding to the
//!   person, dialogs, the viewport's emulation (a device's size, drawn smaller to fit its place in the window),
//!   console logs, sleep and wake, downloads refused and offered to the person's browser, permissions refused, each
//!   owner's profile on disk, and what the person does from the page's bar ([`beside::Beside::state`] and the calls
//!   beside it: an address typed, back, forward, again, stop, the viewport, the line under the bar, clearing what the
//!   page kept, closing it).
//! - From the window (`features/browser/PageView.tsx`): the bar is the kit's `PagePanel` (`althar-web-view`'s
//!   `PagePane`); comments on the page, the run a page shows (stopped, run again, ask the lead), a tab of its own, and
//!   the setting for how long cookies are kept aren't there yet, and a link in the conversation doesn't open a page
//!   yet (the window doesn't hear links).
//! - From the helper: the cursor's custom images, drag and drop, accessibility through the helper,
//!   and the Linux sandbox (the helper runs CEF with `no_sandbox`). A page has no context menu, as Electron's had
//!   none. File pickers are here, asked over DevTools ([`web::Web::open`]): CEF 158 never calls the helper's own
//!   dialog handler for a windowless page, since Chromium's `FileSelectHelper` ends a request whose page has no
//!   window before the dialog CEF would ask it at is made (the handler stays, for a CEF that does). `<select>` lists,
//!   input methods, JavaScript dialogs, the system's clipboard (on Linux, on the session's
//!   own platform; headless where there is no display) and the guards on a page's navigations and pop-ups are here.
//! - Canvases: the window has no canvas viewer yet (it comes with its canvas screens); [`canvases::shown`] draws one
//!   in the helper, served from the artifact store, steered as `canvasNavigation` steers it.
//! - CEF's H.264, HEVC and AAC: its standard build plays none (the gate's note).
//! - A dialog an agent answers goes through the window's protocol, not DevTools: CEF doesn't hand DevTools'
//!   `Page.handleJavaScriptDialog` to the dialog the helper holds. CEF's Alloy runtime denies notifications and the
//!   location itself, so those requests aren't said in the page's line.
//!
//! # macOS and Windows
//!
//! Written for them, built and run only on Linux here: the helper finds CEF through `PATH` on Windows
//! ([`process`]) and loads the framework by path on macOS (`althar-web-helper`'s `main`); frames are a mapped file in
//! the temporary folder on both ([`frames`]). On macOS CEF's subprocesses must be app bundles of their own (helper,
//! renderer, GPU, plugin) inside Althar's signed bundle, and the downloaded framework is signed by Chromium's
//! builders, not Althar: whether a hardened runtime loads it needs a Mac. On Windows the helper is built without
//! CEF's sandbox (it wants the program built as a DLL).

pub mod addresses;
pub mod agent;
pub mod beside;
pub mod bridge;
pub mod canvases;
pub mod cookies;
pub mod devices;
pub mod drive;
pub mod driving;
pub mod element_words;
pub mod frames;
pub mod guards;
pub mod install;
pub mod lifetime;
pub mod picked;
pub mod process;
pub mod protocol;
pub mod rules;
pub mod shots;
pub mod web;
