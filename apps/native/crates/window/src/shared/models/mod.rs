//! The renderer's `shared/models`: who runs a conversation, and the models the pickers offer.

pub mod choice;

pub use choice::{Choice, key_of, running_on, upcoming_on};
