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
//! - The runtime's page calls reach a page through main's private line today; in the native app they come over the
//!   shell's control channel once its page messages are typed in the contract. Until then [`agent::Agent`] carries
//!   out the calls on an open page, and the test hooks open one (`page open`, `page eval`).
//! - From pages.ts: yielding to the person mid-action, the comment overlay's marks and pins, console and network logs
//!   kept from a page's start, downloads, permission prompts, sign-in pages sent to the person's browser, the page's
//!   sleep and wake, and the worker previews and tunnels (`workerPreview*.ts`, `workerTunnels.ts`).
//! - From the helper (docs/research/native-gates.md): `<select>` popups (Chromium paints them as a widget of their
//!   own), input methods' composition (committed text goes through), the cursor's custom images, JavaScript dialogs
//!   drawn by the window (an agent answers them over DevTools), file choosers, drag and drop, context menus,
//!   accessibility, and the Linux sandbox (the helper runs CEF with `no_sandbox`).
//! - Canvases: the window doesn't yet open a canvas view or answer its requests with [`canvases`]' `serve_canvas`;
//!   the helper's side (the `althar-canvas` scheme, answered by the window) is built and tested live.
//! - CEF's H.264, HEVC and AAC: its standard build plays none (the gate's note).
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
