//! The window (docs/plans/native.md, "Crates"), as the renderer is: its features and the parts they share. Where the
//! window goes and what it keeps drawn ([`navigation`]); what each screen shows, worked out of the store's selectors
//! with no GPUI ([`models`]); and the views that draw it, on plain GPUI elements, the tokens' colours and the words'
//! words, until the kit's components take their place ([`views`]).
//!
//! It draws the workspaces althar-client keeps: each place is on one of them, and a screen reads that workspace's store
//! and changes it only through a press (`althar_client::Workspace::press`).
//!
//! Data flows one way: the runtime's feed moves the store (althar-store's driver), the store says it moved, each screen
//! shown reads its selector and draws; a press goes back through the store, which shows it at once and holds it until
//! the change that names its command arrives.

pub mod models;
pub mod navigation;
pub mod views;
