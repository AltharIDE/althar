//! The kit's setup area, `packages/ui/src/setup`: settings, projects, tools and setup. It stands on `althar-kit`
//! alone and the reading parts (`althar-kit-reads`): areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.

pub mod charter;
pub mod cloud;
#[cfg(feature = "wip-b")]
pub mod computers;
pub mod control_center;
pub mod edge_mini;
#[cfg(test)]
mod harness;
pub mod new_project_defaults;
pub mod phones;
mod preferences;
pub mod project_notes;
pub mod project_pulse;
pub mod project_setup;
pub mod relay;
pub mod repository_clone;
pub mod repository_files;
pub mod repository_map;
pub mod repository_pick;
#[cfg(feature = "wip-a")]
pub mod runnables;
mod said;
mod setting_parts;
mod settings_layout;
mod settings_nav;
pub mod setup_timeline;
pub mod setup_walk;
pub mod task_folder_place;
pub mod task_folders;
pub mod task_previews;
pub mod upstream_offer;

pub use preferences::{RowIds, SettingGroup, SettingList, SettingRow, SettingSwitch};
pub use said::Said;
pub use setting_parts::{
    CutNote, InSettingsPage, PARTS, SettingDrill, SettingFigure, SettingFigures,
    SettingFiguresProps, SettingInfo, SettingItem, SettingItemProps, SettingItems, SettingMore,
    SettingNote, SettingNoteTone, cut_note, in_settings_page,
};
pub use settings_layout::SettingsLayout;
pub use settings_nav::{
    SettingsGroup, SettingsNav, SettingsNavAction, SettingsNavProps, SettingsNavText,
    SettingsSection,
};
