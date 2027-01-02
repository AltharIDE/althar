//! The renderer's `shared/models`: who runs a conversation, and the models the pickers offer.

pub mod agents;
#[cfg(feature = "views")]
pub mod browser;
pub mod catalog;
pub mod choice;
pub mod context_meter;
pub mod model_names;
pub mod named;
pub mod usage;
#[cfg(feature = "views")]
pub mod view;

pub use choice::{Choice, key_of, running_on, upcoming_on};
