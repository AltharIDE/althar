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
//!   beyond failed loads, refusals and downloads, and the run a page on a tunnel shows. Runs on workers are reached
//!   through [`tunnels`]; the window a run opens in for a workspace on another computer (`workerPreview.ts`) is the app's.
//!   Here: the agents' calls, yielding to the
//!   person, dialogs, the viewport's emulation (a device's size, drawn smaller to fit its place in the window),
//!   console logs, sleep and wake, downloads refused and offered to the person's browser, permissions refused, each
//!   owner's profile on disk, and what the person does from the page's bar ([`beside::Beside::state`] and the calls
//!   beside it: an address typed, back, forward, again, stop, the viewport, the line under the bar, clearing what the
//!   page kept, closing it).
//! - From the window (`features/browser/PageView.tsx`): the bar is the kit's `PagePanel` (`althar-web-view`'s
//!   `PagePane`); comments on the page, the run a page shows (stopped, run again, ask the lead), a tab of its own, and
//!   the setting for how long cookies are kept aren't there yet. A link or a run's address in a conversation opens
//!   through the window's `features::browser`, which the app answers.
//! - From the helper: the cursor's custom images, a drag out of the page into another app: none
//!   yet. Pages run in Chromium's sandbox, on Linux wherever the system gives a program its own namespaces (the
//!   helper's `sandbox` says where not). What a page holds for assistive technology is said to the window ([`accessible`]),
//!   which draws it as nodes of its own over the page; a frame of another site isn't joined to its page's there, and no
//!   screen reader has been tried. A page has no context menu, as Electron's had none. File pickers are here, asked
//!   over DevTools ([`web::Web::open`]): CEF 158 never calls the helper's own dialog handler for a windowless page, since Chromium's `FileSelectHelper` ends a request whose page has no
//!   window before the dialog CEF would ask it at is made (the handler stays, for a CEF that does). `<select>` lists,
//!   input methods, JavaScript dialogs, the system's clipboard (on Linux, on the session's
//!   own platform, headless where there is no display; on macOS and Windows as Chromium has it) and the guards on a
//!   page's navigations and pop-ups are here.
//! - Canvases: [`canvases::shown`] draws one in the helper, served from the artifact store, steered as
//!   `canvasNavigation` steers it, a canvas of boards laid out by [`canvases::ground`]; the window shows one beside a
//!   conversation (`althar-window`'s `features::canvases`, `althar-web-view`'s `CanvasPage`), with its versions, its
//!   comments and their pins. Not here yet: a comment on words selected in a document, and
//!   saving to a repository. A board downloads from the button on it; [`canvases::drawn`] downloads a whole version too,
//!   which only the artifact's room asks for, and that isn't here yet.
//! - A file (PDF, Office, a notebook, a table, a sound): the desktop's own viewer, in a page of the helper's
//!   ([`viewer`]).
//! - CEF's H.264, HEVC and AAC: its standard build plays none (the gate's note).
//! - A dialog an agent answers goes through the window's protocol, not DevTools: CEF doesn't hand DevTools'
//!   `Page.handleJavaScriptDialog` to the dialog the helper holds. CEF's Alloy runtime denies notifications and the
//!   location itself, so those requests aren't said in the page's line.
//!
//! # macOS and Windows
//!
//! Built, linted and run live on both by CI (`.github/workflows/native-web.yml`, on macOS 15 on Apple silicon and
//! Windows Server 2025), with CEF fetched as the app fetches it: every live test passes on both, the agents' and the
//! system clipboard's among them. Nobody has looked at a page on either: what the live tests assert of the helper is what is known. The three other platforms a CEF is pinned
//! for (Linux and Windows on ARM, macOS on Intel) passed the same job in one run, and aren't run on each push; on
//! Windows on ARM the in-page driver didn't build, so the agents' tests were skipped there.
//!
//! - Windows: the helper finds `libcef.dll` through `PATH` ([`process`]), started from a folder that holds no CEF,
//!   as a package has it. It carries the manifest that says which Windows it was written for (`althar-web-helper`'s
//!   `build.rs`); as packaged it is a DLL that CEF's starter program loads, for Chromium's sandbox
//!   (`scripts/package/windowsHelper.ts`). Frames are a mapped file
//!   in the temporary folder ([`frames`]), removed as its page closes while both ends still map it, as on the
//!   others. A page's first frame can come blank there, and a page is slower to have its document than on Linux.
//! - macOS: the helper loads the framework by path and makes the application CEF asks (`althar-web-helper`'s `main`
//!   and `application`). As cargo builds it, a plain program in a plain folder, it starts itself for every
//!   subprocess. Inside an app bundle Chromium starts each kind of subprocess from an app bundle of its own, named
//!   after the helper's: `Althar.app/Contents/Frameworks/Althar Web Helper.app`, with its `(Renderer)`, `(GPU)`,
//!   `(Plugin)` and `(Alerts)` beside it, each a copy of the one program (`althar-web-helper/macos/bundles.sh` lays
//!   them out, and [`process::Launch::beside_this`] finds the first). The framework CEF's CDN serves is signed ad hoc
//!   by its linker, with no team. CI ran the live tests three ways: the plain program, the bundles signed ad hoc, and
//!   the bundles signed ad hoc with the hardened runtime and two entitlements (`macos/helper.entitlements`: JIT, and
//!   library validation off, since Althar didn't sign the framework). With the hardened runtime and no entitlement
//!   no page drew on Apple silicon: V8 couldn't reserve the memory its code goes in (on Intel one did). The
//!   framework loaded all the same, both signatures being ad hoc, so whether a helper signed with Althar's Developer
//!   ID loads it without the other entitlement CI can't show; nor notarization, what Gatekeeper makes of a framework
//!   the app downloaded, or a page drawn by the helper of Althar's real bundle (`scripts/package`, whose check opens no page). On macOS CEF
//!   makes a key from the Mac's own key code and AppKit's characters, which the helper fills in, and leaves
//!   Command+C and its kin to the app, which the helper carries out on the frame with the focus ([`mac_keys`]).

pub mod accessible;
mod acting;
pub mod addresses;
pub mod agent;
pub mod beside;
pub mod bridge;
pub mod canvases;
pub mod commenting;
pub mod cookies;
pub mod devices;
pub mod diagrams;
pub mod drive;
mod driven;
pub mod driving;
pub mod element_words;
pub mod frames;
pub mod gate;
pub mod guards;
#[cfg(feature = "test-hooks")]
pub mod held;
pub mod install;
mod lean;
pub mod lifetime;
pub mod mac_keys;
pub mod pac;
pub mod picked;
pub mod process;
pub mod protocol;
pub mod rules;
pub mod shots;
pub mod tunnels;
pub mod viewer;
pub mod web;
