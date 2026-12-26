//! The window's bar and its tabs: who is at work behind each ([`presence`]), how hard the computer works ([`load`]), and what stands at the bar's end ([`bar_end`]).

#[cfg(feature = "views")]
pub mod bar_end;
pub mod link_drafts;
pub mod load;
#[cfg(feature = "views")]
pub mod load_view;
pub mod looks;
pub mod presence;
pub mod warm;
pub mod yours;
