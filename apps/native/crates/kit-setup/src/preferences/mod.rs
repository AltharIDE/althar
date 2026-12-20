//! `setup/Preferences`: the app's own preferences, as sections that sit in any frame Settings gives them, a module
//! opened out in the Control Center or a page of its own. Each section is a short list of rows ([`SettingList`]), a
//! name and a line under it on the left and the control at the end, ruled between ([`SettingRow`],
//! [`SettingSwitch`]); a row that only matters while another is on sits in a well under it. Where a choice is better
//! seen than read, it is a picture: the editors by their own icons, where Althar shows at the edge of the screen as
//! the screen would look. Each change goes out at once; the consumer keeps it.
//!
//! One web file (`Preferences.tsx`), split here by what each part does: the rows every section stands on
//! ([`setting`]), then each section.

mod keep_awake;
mod setting;

pub use keep_awake::{KeepAwake, keep_awake_text};

pub use setting::{RowIds, SettingGroup, SettingList, SettingNote, SettingRow, SettingSwitch};
