//! `screens/Automations`: a project's automations, as their tab shows them, and one, as its own page.

mod marks;
mod page;
mod tab;

pub use marks::{AutomationRunMark, AutomationTone, AutomationTrigger};
pub use page::{
    AutomationLimit, AutomationPage, AutomationPageProps, LimitKind, RunRow, StatusTone,
};
pub use tab::{AutomationStarter, AutomationTile, Automations, AutomationsProps};
