//! The window's screens and their view models (docs/plans/native.md, "Crates"), as the renderer's features are: where
//! the window goes and what it keeps drawn ([`navigation`]); the one way a screen changes the workspace ([`press`],
//! through [`workspace::Workspace::press`]); what each screen shows, worked out of the store's selectors with no GPUI
//! ([`models`]); and the views that draw it, on plain GPUI elements, the tokens' colours and the words' words, until the
//! kit's components take their place ([`views`]).
//!
//! Data flows one way: the runtime's feed moves the store (althar-store's driver), the store says it moved, each screen
//! shown reads its selector and draws; a press goes back through the store, which shows it at once and holds it until
//! the change that names its command arrives.

pub mod models;
pub mod navigation;
pub mod press;
pub mod views;
pub mod workspace;

pub use press::Press;
pub use workspace::{Failed, HERE, Sender, Synced, Workspace};
