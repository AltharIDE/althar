//! The window (docs/plans/native.md, "Crates"), as the renderer is: its features and the parts they share. Read
//! PORTING.md before porting a feature into it.
//!
//! - [`model`]: what a view model stands on, with no GPUI: the runtime its work runs on, its state, and how it says it
//!   changed (the renderer's hooks: `useState`, `useEffect`, `useCallback`).
//! - [`data`]: the renderer's `data/`, its window side: what a screen holds of the store, a press, a setting, read
//!   ahead. Its client side (the reads, the feed, the live lane, the calls) is althar-client's.
//! - [`features`]: the renderer's `features/`, a screen each, ported after this foundation.
//! - [`host`]: the window's port to the shell (the renderer's `window.althar`).
//! - [`shared`]: the renderer's `shared/`: the view models and rules several screens stand on, the one conversation
//!   model among them.
//! - [`navigation`]: where the window is, and what it keeps drawn; the tabs.
//! - [`state`]: what the window keeps on disk of its own (tabs, drafts, folds, widths), moved from Electron's profile.
//! - [`models`]: the first slice's screens (Home, a board, a conversation), worked out of the store's selectors.
//! - [`views`]: the views that draw it, on GPUI (the `views` feature, on by default).
//!
//! It draws the workspaces althar-client keeps: each place is on one of them, and a screen reads that workspace's store
//! and changes it only through a press (`althar_client::Workspace::press`, `althar_client::Presses`).
//!
//! Data flows one way: the runtime's feed moves the store (althar-store's driver) and the reads (althar-client's
//! `Reads`), they say they moved, each screen shown reads its selectors and draws; a press goes back through the store
//! or the reads, which show it at once and hold it until what it caused arrives.

pub mod data;
pub mod features;
pub mod host;
pub mod model;
pub mod models;
pub mod navigation;
pub mod shared;
pub mod state;
#[cfg(feature = "views")]
pub mod styles;
#[cfg(feature = "views")]
pub mod views;
