//! Home (the renderer's `features/home`): every project, and across them what waits on the person, what runs, and what
//! the loop did since they last left.
pub mod ask;
pub mod asked;
#[cfg(feature = "views")]
pub mod chat_view;
pub mod chats;
pub mod glance;
pub mod hand_off;
pub mod ideas;
#[cfg(feature = "views")]
pub mod kept_chats;
pub mod model;
pub mod needs;
pub mod screen;
#[cfg(feature = "views")]
pub mod view;
