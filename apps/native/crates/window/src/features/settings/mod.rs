//! Althar's settings (the renderer's `features/settings`, `/settings/$section`), as a tab beside the projects': down the
//! side, the quick settings' cards and every section by what it is about; beside them the section open. Each change goes
//! out at once; one that can't be kept is said where it was made, and what was kept comes back.
//!
//! Not ported yet: of the agents' section, the catalog and what of the person's own setup wasn't loaded; the computers, the
//! person's Althar account; of Appearance, where Althar shows in other apps and the app's icon; of this computer, the task
//! folders and dictation; of Tasks, the projects that differ; `ChangedBy`; and what a window on an older
//! workspace elsewhere offers in a section's place (`WorkspaceBehind`).

pub mod agent_tools;
#[cfg(feature = "views")]
pub mod agents_view;
pub mod cards;
pub mod choices;
#[cfg(feature = "views")]
pub mod code_hosts_view;
pub mod computers;
#[cfg(feature = "views")]
pub mod computers_view;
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
#[cfg(feature = "views")]
pub mod tools_view;
