//! `setup/Preferences`: the app's own preferences, as sections that sit in any frame Settings gives them: a module
//! opened out in the Control Center, or a page of its own. Each section is a short list of rows, a name and a line
//! under it on the left and the control at the end, ruled between; a row that only matters while another is on sits
//! in a well under it. Each change goes out at once; the consumer keeps it.

use althar_kit::css::Module;

mod agents_at_once;
mod edges;
mod rows;
mod sections;
mod settings;

pub use agents_at_once::{AgentsAtOnce, AgentsAtOnceProps, AtOnceMachine, FewerForNow};
pub use edges::{EdgeHere, EdgePlaceOption, EdgePlaces, EdgeScene};
pub use rows::{RowIds, SettingGroup, SettingList, SettingRow, SettingRows, SettingSwitch};
pub use sections::{
    BrowserPreferences, CookieKeep, DictationModel, DictationPermission, DictationSettings,
    DictationSettingsProps, DictationSettingsText, EditorOption, LinksOpen, Microphone, ModelState,
    OpenFilesIn, editor_letter,
};
pub use settings::{
    CrashReports, CrashReportsLine, KeepAwake, NotificationPermission, NotificationSettings,
    NotificationSound, NotificationWords, NotifyChoices, NotifyPermission, Toggle, UsageData,
};

/// `Preferences.module.css`.
pub(crate) static STYLES: Module = Module::new("setup/Preferences/Preferences.module.css");
