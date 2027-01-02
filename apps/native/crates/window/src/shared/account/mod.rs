//! The renderer's `shared/account`: this computer's Althar account, as the door before the welcome and Settings › Your
//! account show it, signed out and signed in; and the bar's line once signed out without choosing to.

pub mod cloud_account;
pub mod cloud_sign_in;
pub mod signed_out;
#[cfg(feature = "views")]
pub mod view;
