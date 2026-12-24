//! `packages/ui/src/screens`' stories, whose components are `crates/kit-screens`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

mod account_door;
mod artifacts;
mod automations;
mod coming_next;
mod home;
mod launch;
mod new_project;
mod not_open;
mod project_home;
mod project_repositories;
mod project_rules;
mod project_task_rules;
mod welcome;
mod whats_new;
mod windows;
mod workspace_welcome;
mod your_account;

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    account_door::register(registry);
    artifacts::register(registry);
    automations::register(registry);
    coming_next::register(registry);
    home::register(registry);
    launch::register(registry);
    new_project::register(registry);
    not_open::register(registry);
    project_home::register(registry);
    project_repositories::register(registry);
    project_rules::register(registry);
    project_task_rules::register(registry);
    welcome::register(registry);
    whats_new::register(registry);
    windows::register(registry);
    workspace_welcome::register(registry);
    your_account::register(registry);
}
