//! `packages/ui/src/coordinator`' stories, whose components are `crates/kit-coordinator`': how each component is made
//! from a story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the
//! CSS-module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery
//! draws a story").

pub mod aside_card;
pub mod automation_card;
pub mod issue;
pub mod issue_changes;
pub mod issue_draft;
pub mod preset_offer;
pub mod setting_change;
pub mod task_ask;
pub mod task_card;
pub mod task_launch;
pub mod team_dialog;

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    aside_card::register(registry);
    automation_card::register(registry);
    task_launch::register(registry);
    team_dialog::register(registry);
    issue_draft::register(registry);
    preset_offer::register(registry);
    issue::register(registry);
    issue_changes::register(registry);
    task_card::register(registry);
    setting_change::register(registry);
    task_ask::register(registry);
}
