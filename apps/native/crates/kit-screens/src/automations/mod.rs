//! `screens/Automations`: a project's Automations tab ([`Automations`]) and an automation's own page
//! ([`AutomationPage`]), with the small pieces they share (`marks`): an automation's mark in a round chip, and its runs
//! as marks, each in the colour of what came of it.

mod marks;
mod page;
mod tab;

pub use marks::{AutomationRunMark, AutomationTone, AutomationTrigger};
pub use page::{
    AutomationLimit, AutomationPage, AutomationPageProps, AutomationRunRow, LimitKind, StatusTone,
};
pub use tab::{AutomationStarter, AutomationTile, Automations, AutomationsProps};
