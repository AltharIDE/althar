//! The kit's setup area, `packages/ui/src/setup`: settings, projects, tools and setup. It stands on `althar-kit`
//! alone and the reading parts (`althar-kit-reads`): areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.

mod agent_install;
mod agent_tabs;
mod agents_away;
mod app_version;
mod connections;
mod conventions;
mod empty_state;
#[cfg(test)]
mod harness;
mod instructions;
#[cfg(feature = "wip-setup-b")]
mod model_switches;
#[cfg(feature = "wip-setup-b")]
mod plans_and_reviews;
mod preferences;
mod runtimes;
mod said;
mod setting_parts;
mod settings_layout;
mod settings_nav;
mod skills;
#[cfg(feature = "wip-setup-b")]
mod storage;
#[cfg(feature = "wip-setup-b")]
mod tracker_binding;

pub use agent_install::{AgentInstall, AgentInstallProps, AgentInstallState};
pub use agent_tabs::{AgentTab, AgentTabList, AgentTabPanel, AgentTabs};
pub use agents_away::AgentsAway;
pub use app_version::{AppVersion, AppVersionProps};
pub use connections::{Connections, ServiceConnection, ServiceOption};
pub use conventions::{
    Found, NamingRule, NamingRuleText, RepositoryNaming, RepositoryTemplate, TemplateSources,
};
pub use empty_state::{EmptyState, EmptyStateVariant};
pub use instructions::{Instructions, InstructionsShown};
#[cfg(feature = "wip-setup-b")]
pub use model_switches::{ModelSwitches, SwitchedModel};
#[cfg(feature = "wip-setup-b")]
pub use plans_and_reviews::{
    PlansAndReviews, PlansAndReviewsChange, PlansAndReviewsValue, RoundsOut,
};
pub use preferences::{AgentsAtOnce, AgentsAtOnceProps, AtOnceMachine, FewerForNow};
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
pub use skills::{SkillInstall, SkillReview, SkillReviewModel, SkillsFound};
#[cfg(feature = "wip-setup-b")]
pub use storage::{Storage, StorageFigure, StoragePlaceRow, storage_size};
#[cfg(feature = "wip-setup-b")]
pub use tracker_binding::{ContainerChoice, TrackerBinding, TrackerChoice};
