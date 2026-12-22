//! The renderer's `shared/composer`: what the person has written and not sent yet (drafts), what waits beside it
//! (images, files, comments), the commands a slash offers, and the asks that open a coordinator's composer. The
//! conversation's own composer, which sends them, is `shared::conversation::composer`.
//!
//! Not ported, as only Chromium needs them: `DraftComposer.tsx` (the field's DOM focus and caret: [`drafts::Drafts`]
//! keeps the ask for the focus, the kit's field takes it), reading a `File` into an image, a crop's data address, and
//! IndexedDB for the crops ([`crops::Crops`] is the host's).

pub mod attachments;
#[cfg(feature = "views")]
pub mod chips_view;
pub mod comments;
pub mod composer_commands;
pub mod crops;
pub mod drafts;
pub mod help_me_fix;
pub mod history;
#[cfg(feature = "views")]
pub mod kit;
pub mod open_coordinator;
pub mod picked;
pub mod plan_it;
pub mod steers;
pub mod unstarted_send;
