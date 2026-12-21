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
//! - From pages.ts: yielding to the person mid-action (`personUsed`), the comment overlay's marks and pins, network
//!   logs beyond failed loads and refusals, downloads, permission prompts (all refused, as Electron refused all but
//!   writing to the clipboard), the page's sleep and wake, and the worker previews and tunnels (`workerPreview*.ts`,
//!   `workerTunnels.ts`).
//! - From the helper: the cursor's custom images, file choosers, drag and drop, context menus, accessibility through
//!   the helper, and the Linux sandbox (the helper runs CEF with `no_sandbox`). `<select>` lists, input methods,
//!   JavaScript dialogs and the guards on a page's navigations and pop-ups are here.
//! - Canvases: the window has no canvas viewer yet (it comes with its canvas screens); [`canvases::shown`] draws one
//!   in the helper, served from the artifact store, steered as `canvasNavigation` steers it.
//! - CEF's H.264, HEVC and AAC: its standard build plays none (the gate's note).
//! - A dialog an agent answers goes through the window's protocol, not DevTools: CEF doesn't hand DevTools'
//!   `Page.handleJavaScriptDialog` to the dialog the helper holds.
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
