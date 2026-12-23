//! `setup/SettingParts`: the settings system's parts, which a settings page (`SettingsLayout`) draws its sections,
//! rows and kept things with. One file per web file; their look is one module, `SettingParts.module.css`.

use althar_kit::css::Module;

mod in_settings_page;
mod setting_drill;
mod setting_figures;
mod setting_info;
mod setting_item;
mod setting_more;
mod setting_note;

pub(crate) use in_settings_page::{InSection, in_section};
pub use in_settings_page::{InSettingsPage, in_settings_page, page_scroll};
pub use setting_drill::SettingDrill;
pub use setting_figures::{SettingFigure, SettingFigures, SettingFiguresProps};
pub use setting_info::{CutNote, SettingInfo, cut_note};
pub use setting_item::{SettingItem, SettingItemProps, SettingItems};
pub use setting_more::SettingMore;
pub use setting_note::{SettingNote, SettingNoteTone};

/// `SettingParts.module.css`, which `Preferences` and the settings pages' own parts read too.
pub static PARTS: Module = Module::new("setup/SettingParts/SettingParts.module.css");
