//! Althar's settings (the renderer's `features/settings`, `/settings/$section`), as a tab beside the projects': down the
//! side, the quick settings' cards and every section by what it is about; beside them the section open. Each change goes
//! out at once; one that can't be kept is said where it was made, and what was kept comes back.
//!
//! Not ported yet: the person's Althar account.

#[cfg(feature = "views")]
pub mod add_worker;
pub mod agent_catalog;
pub mod agent_tools;
#[cfg(feature = "views")]
pub mod agents_view;
pub mod app_icon;
#[cfg(feature = "views")]
pub mod appearance_view;
pub mod cards;
pub mod changed_by;
#[cfg(feature = "views")]
pub mod changed_by_view;
pub mod choices;
#[cfg(feature = "views")]
pub mod code_hosts_view;
#[cfg(feature = "views")]
pub mod computers_view;
#[cfg(feature = "views")]
pub mod dictation_settings;
#[cfg(feature = "views")]
pub mod dictation_view;
pub mod differing;
pub mod edge_place;
pub mod from_this_computer;
#[cfg(feature = "views")]
pub mod from_this_computer_view;
#[cfg(feature = "views")]
pub mod page;
pub mod presets;
#[cfg(feature = "views")]
pub mod presets_view;
#[cfg(feature = "views")]
pub mod quick_view;
pub mod sections;
#[cfg(feature = "views")]
pub mod sections_view;
pub mod skills;
pub mod storage;
pub mod task_folder_place;
pub mod task_folders;
#[cfg(feature = "views")]
pub mod task_folders_view;
#[cfg(feature = "views")]
pub mod tools_view;
