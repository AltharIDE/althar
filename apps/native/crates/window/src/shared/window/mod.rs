//! The renderer's `shared/window` (its `.ts` files that are the window's own logic): the system's accent kept legible,
//! what made a frame slow, the window's language and scheme, and what a place shows while it is read.
//!
//! Not ported here: `SystemAccent.tsx`, `Pending.tsx`'s skeletons (views); `useWindowChrome`,
//! `useKeptWidth`, `useOnline`, `useSounds` and `useUpdate` (hooks on the host port, which the
//! navigation and state modules carry), with `appIcons`, `appVersion`, `edge`, `features`, `links`, `loadPeek` and
//! `windowErrors`, none of which is named for this area; and what only served Chromium: laying the accent as a style sheet
//! (`applyAccent`: the native window reads `accent_tokens` itself), watching `PerformanceObserver` entries and finding a
//! DOM element's test id (`frames`' `targetOf`, `observeHere`).

pub mod accent;
pub mod frames;
pub mod language;
pub mod pending;
#[cfg(feature = "views")]
pub mod pending_view;
pub mod preferences;
#[cfg(feature = "views")]
pub mod read_failed;
pub mod scheme;
pub mod update;
