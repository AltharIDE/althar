//! A project's automations: work that starts by itself, at a time or as something happens (the renderer's
//! `features/automations`).

#[cfg(feature = "views")]
pub mod card_of;
pub mod changing;
pub mod model;
pub mod schedule;
pub mod thread;
#[cfg(feature = "views")]
pub mod thread_view;
#[cfg(feature = "views")]
pub mod view;
pub mod words;
