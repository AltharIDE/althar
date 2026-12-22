//! Plan usage in the window (the renderer's `features/usage`): the gauge in the bar and its peek, a row per agent
//! ([`plan`], [`model`]), and a sign-in that is ending ([`sign_in_ending`]).

pub mod model;
pub mod plan;
pub mod sign_in_ending;
#[cfg(feature = "views")]
pub mod view;
