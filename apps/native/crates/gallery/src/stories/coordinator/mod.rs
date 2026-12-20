//! `packages/ui/src/coordinator`' stories, whose components are `crates/kit-coordinator`': how each component is made
//! from a story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the
//! CSS-module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery
//! draws a story").

use crate::tree::Registry;

#[cfg(feature = "wip-coordinator-cards")]
mod aside_card;
#[cfg(feature = "wip-coordinator-automation-card")]
mod automation_card;
#[cfg(feature = "wip-coordinator-issue")]
mod issue;
#[cfg(feature = "wip-coordinator-issue")]
mod issue_changes;
#[cfg(feature = "wip-coordinator-issue-draft")]
mod issue_draft;
#[cfg(feature = "wip-coordinator-offers")]
mod preset_offer;
#[cfg(feature = "wip-coordinator-offers")]
mod setting_change;
#[cfg(feature = "wip-coordinator-cards")]
mod task_ask;
#[cfg(feature = "wip-coordinator-cards")]
mod task_card;
#[cfg(feature = "wip-coordinator-task-launch")]
mod task_launch;
#[cfg(feature = "wip-coordinator-offers")]
mod team_dialog;

pub fn register(registry: &mut Registry) {
    let _ = &registry;
    #[cfg(feature = "wip-coordinator-cards")]
    aside_card::register(registry);
    #[cfg(feature = "wip-coordinator-automation-card")]
    automation_card::register(registry);
    #[cfg(feature = "wip-coordinator-issue")]
    issue::register(registry);
    #[cfg(feature = "wip-coordinator-issue")]
    issue_changes::register(registry);
    #[cfg(feature = "wip-coordinator-issue-draft")]
    issue_draft::register(registry);
    #[cfg(feature = "wip-coordinator-offers")]
    preset_offer::register(registry);
    #[cfg(feature = "wip-coordinator-offers")]
    setting_change::register(registry);
    #[cfg(feature = "wip-coordinator-cards")]
    task_ask::register(registry);
    #[cfg(feature = "wip-coordinator-cards")]
    task_card::register(registry);
    #[cfg(feature = "wip-coordinator-task-launch")]
    task_launch::register(registry);
    #[cfg(feature = "wip-coordinator-offers")]
    team_dialog::register(registry);
}
