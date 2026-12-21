//! The kit's setup area, `packages/ui/src/setup`: settings, projects, tools and setup. It stands on `althar-kit`
//! alone and the reading parts (`althar-kit-reads`): areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.

mod agent_install;
#[cfg(feature = "wip-setup-a")]
mod agent_tabs;
mod agents_away;
#[cfg(feature = "wip-setup-a")]
mod app_version;
mod connections;
#[cfg(feature = "wip-setup-a")]
mod conventions;
mod empty_state;
#[cfg(test)]
mod harness;
#[cfg(feature = "wip-setup-a")]
mod instructions;
mod preferences;
mod runtimes;
mod said;
mod setting_parts;
mod settings_layout;
mod settings_nav;

pub use agent_install::{AgentInstall, AgentInstallProps, AgentInstallState};
#[cfg(feature = "wip-setup-a")]
pub use agent_tabs::{AgentTab, AgentTabList, AgentTabPanel, AgentTabs};
pub use agents_away::AgentsAway;
#[cfg(feature = "wip-setup-a")]
pub use app_version::{AppVersion, AppVersionProps};
pub use connections::{Connections, ServiceConnection, ServiceOption};
#[cfg(feature = "wip-setup-a")]
pub use conventions::{
    Found, NamingRule, NamingRuleText, RepositoryNaming, RepositoryTemplate, TemplateSources,
};
pub use empty_state::{EmptyState, EmptyStateVariant};
#[cfg(feature = "wip-setup-a")]
pub use instructions::{Instructions, InstructionsShown};
pub use preferences::{
    BrowserPreferences, CookieKeep, DictationModel, DictationPermission, DictationSettings,
    DictationSettingsProps, EditorOption, LinksOpen, Microphone, ModelState, OpenFilesIn,
};
pub use preferences::{
    CrashReports, CrashReportsLine, KeepAwake, NotificationPermission, NotificationSettings,
    NotificationSound, NotifyChoices, NotifyPermission, Toggle, UsageData,
};
pub use preferences::{RowIds, SettingGroup, SettingList, SettingRow, SettingRows, SettingSwitch};
pub use runtimes::{PinnedDownload, RuntimeEntry, Runtimes};
pub use said::{Bit, Said};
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
