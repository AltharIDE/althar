//! The kit's setup area, `packages/ui/src/setup`: settings, projects, tools and setup. It stands on `althar-kit`
//! alone and the reading parts (`althar-kit-reads`): areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how it is made from it and shown to match.

mod about_althar;
mod account_sign_in;
mod accounts;
mod agent_catalog;
mod agent_install;
mod agent_tabs;
mod agents_away;
mod app_version;
pub mod charter;
pub mod cloud;
mod co_author;
pub mod computers;
mod connect_card;
mod connections;
pub mod control_center;
mod conventions;
pub mod edge_mini;
mod empty_state;
mod first_connections;
#[cfg(test)]
mod harness;
mod instructions;
mod model_switches;
pub mod new_project_defaults;
mod oklab;
mod other_tools;
mod own_setup;
pub mod phones;
mod plans_and_reviews;
mod preferences;
pub mod project_notes;
pub mod project_pulse;
pub mod project_setup;
pub mod relay;
pub mod repository_clone;
pub mod repository_files;
pub mod repository_map;
pub mod repository_pick;
mod review_seal;
pub mod runnables;
mod runtimes;
mod said;
mod setting_parts;
mod settings_layout;
mod settings_nav;
pub mod setup_timeline;
pub mod setup_walk;
mod skills;
mod step_focus;
mod storage;
pub mod task_folder_place;
pub mod task_folders;
pub mod task_previews;
pub mod tool_tiles;
mod tracker_binding;
pub mod upstream_offer;

pub use about_althar::{AboutHeader, HelpImprove};
pub use account_sign_in::{
    AccountSignIn, AccountSignInProps, AccountSignInStep, AccountSignInWays, SigningAccount,
};
pub use accounts::FoundFolder;
pub use accounts::{
    AccountEnds, AccountEntry, AccountPlace, AccountProvider, AccountState, Accounts,
    AccountsSignIn, Paid, Removed,
};
pub use agent_catalog::{
    AcpCheckState, AcpConnectionDraft, AgentCatalog, AgentCatalogProps, CatalogAgent, Saved,
    SavedAcpConnection,
};
pub use agent_install::{AgentInstall, AgentInstallProps, AgentInstallState};
pub use agent_tabs::{AgentTab, AgentTabList, AgentTabPanel, AgentTabs};
pub use agents_away::AgentsAway;
pub use app_version::{AppVersion, AppVersionProps};
pub use co_author::{CoAuthor, CoAuthorCommit, CoAuthorFace, identicon};
pub use connect_card::{
    ConnectActions, ConnectAlign, ConnectCan, ConnectCard, ConnectCardAlign, ConnectChecks,
    ConnectClip, ConnectCode, ConnectCodeText, ConnectFacts, ConnectFactsRow, ConnectField,
    ConnectFieldType, ConnectFound, ConnectFoundTone, ConnectPager, ConnectPermission,
    ConnectPerms, ConnectPermsText, ConnectRun, ConnectSteps, ConnectStepsText, ConnectText,
    ConnectTone, ConnectWaiting, ConnectWayOption, ConnectWays,
};
pub use connections::{Connections, ServiceConnection, ServiceOption};
pub use conventions::{
    Found, NamingRule, NamingRuleText, RepositoryNaming, RepositoryTemplate, TemplateSources,
};
pub use empty_state::{EmptyState, EmptyStateVariant};
pub use first_connections::{
    FirstConnections, FirstConnectionsCantPush, FirstConnectionsHost, FirstConnectionsRow,
    FirstConnectionsService,
};
pub use instructions::{Instructions, InstructionsShown};
pub use model_switches::{ModelSwitches, SwitchedModel};
pub use other_tools::{OtherToolGroup, OtherToolItem, OtherToolTile, OtherTools};
pub use own_setup::{OwnSetup, OwnSetupPart};
pub use plans_and_reviews::plans_and_reviews_text;
pub use plans_and_reviews::{
    PlansAndReviews, PlansAndReviewsChange, PlansAndReviewsValue, RoundsOut,
};
pub use preferences::{AgentsAtOnce, AgentsAtOnceProps, AtOnceMachine, FewerForNow};
pub use preferences::{
    BrowserPreferences, CookieKeep, DictationModel, DictationPermission, DictationSettings,
    DictationSettingsProps, DictationSettingsText, EditorOption, LinksOpen, Microphone, ModelState,
    OpenFilesIn, editor_letter,
};
pub use preferences::{
    CrashReports, CrashReportsLine, KeepAwake, NotificationPermission, NotificationSettings,
    NotificationSound, NotificationWords, NotifyChoices, NotifyPermission, Toggle, UsageData,
};
pub use preferences::{EdgeHere, EdgePlaceOption, EdgePlaces, EdgeScene};
pub use preferences::{RowIds, SettingGroup, SettingList, SettingRow, SettingRows, SettingSwitch};
pub use review_seal::{ReviewSeal, ReviewSealSample, review_seal_glyph};
pub use runtimes::{PinnedDownload, RuntimeEntry, Runtimes};
pub use said::{Bit, Said};
pub use setting_parts::{
    CutNote, InSettingsPage, PARTS, SettingDrill, SettingFigure, SettingFigures,
    SettingFiguresProps, SettingInfo, SettingItem, SettingItemProps, SettingItems, SettingMore,
    SettingNote, SettingNoteTone, cut_note, in_settings_page,
};
pub use settings_layout::SettingsLayout;
pub use settings_nav::{
    NavFocuses, SettingsGroup, SettingsNav, SettingsNavAction, SettingsNavProps, SettingsNavText,
    SettingsSection,
};
pub use skills::{SkillInstall, SkillReview, SkillReviewModel, SkillsFound};
pub use storage::{Storage, StorageFigure, StoragePlaceRow, storage_size};
pub use tracker_binding::{ContainerChoice, TrackerBinding, TrackerChoice};
