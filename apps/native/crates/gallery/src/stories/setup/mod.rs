//! `packages/ui/src/setup`' stories, whose components are `crates/kit-setup`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

use crate::tree::Registry;

#[cfg(feature = "setup-wip-frame")]
mod about_althar;
#[cfg(feature = "setup-wip-agents")]
mod agent_install;
#[cfg(feature = "setup-wip-agents")]
mod agent_tabs;
#[cfg(feature = "setup-wip-agents")]
mod agents_away;
#[cfg(feature = "setup-wip-frame")]
mod app_version;
#[cfg(feature = "setup-wip-project")]
mod charter;
#[cfg(feature = "setup-wip-walk")]
mod co_author;
#[cfg(feature = "setup-wip-connect")]
mod connections;
#[cfg(feature = "setup-wip-project")]
mod conventions;
#[cfg(feature = "setup-wip-walk")]
mod edge_mini;
#[cfg(feature = "setup-wip-project")]
mod empty_state;
#[cfg(feature = "setup-wip-connect")]
mod first_connections;
#[cfg(feature = "setup-wip-frame")]
mod instructions;
#[cfg(feature = "setup-wip-agents")]
mod model_switches;
#[cfg(feature = "setup-wip-agents")]
mod new_project_defaults;
#[cfg(feature = "setup-wip-agents")]
mod own_setup;
#[cfg(feature = "setup-wip-previews")]
mod plans_and_reviews;
#[cfg(feature = "setup-wip-project")]
mod project_notes;
#[cfg(feature = "setup-wip-project")]
mod project_pulse;
#[cfg(feature = "setup-wip-repos")]
mod repository_clone;
#[cfg(feature = "setup-wip-repos")]
mod repository_files;
#[cfg(feature = "setup-wip-repos")]
mod repository_map;
#[cfg(feature = "setup-wip-repos")]
mod repository_pick;
#[cfg(feature = "setup-wip-previews")]
mod review_seal;
#[cfg(feature = "setup-wip-agents")]
mod runtimes;
#[cfg(feature = "setup-wip-frame")]
mod setting_parts;
#[cfg(feature = "setup-wip-frame")]
mod settings_layout;
#[cfg(feature = "setup-wip-frame")]
mod settings_nav;
#[cfg(feature = "setup-wip-walk")]
mod setup_timeline;
#[cfg(feature = "setup-wip-walk")]
mod setup_walk;
#[cfg(feature = "setup-wip-connect")]
mod skills;
#[cfg(feature = "setup-wip-frame")]
mod storage;
#[cfg(feature = "setup-wip-repos")]
mod task_folder_place;
#[cfg(feature = "setup-wip-repos")]
mod task_folders;
#[cfg(feature = "setup-wip-previews")]
mod task_previews;
#[cfg(feature = "setup-wip-previews")]
mod tracker_binding;
#[cfg(feature = "setup-wip-connect")]
mod upstream_offer;

pub fn register(registry: &mut Registry) {
    let _ = &registry;
    #[cfg(feature = "setup-wip-frame")]
    about_althar::register(registry);
    #[cfg(feature = "setup-wip-agents")]
    agent_install::register(registry);
    #[cfg(feature = "setup-wip-agents")]
    agent_tabs::register(registry);
    #[cfg(feature = "setup-wip-agents")]
    agents_away::register(registry);
    #[cfg(feature = "setup-wip-frame")]
    app_version::register(registry);
    #[cfg(feature = "setup-wip-project")]
    charter::register(registry);
    #[cfg(feature = "setup-wip-walk")]
    co_author::register(registry);
    #[cfg(feature = "setup-wip-connect")]
    connections::register(registry);
    #[cfg(feature = "setup-wip-project")]
    conventions::register(registry);
    #[cfg(feature = "setup-wip-walk")]
    edge_mini::register(registry);
    #[cfg(feature = "setup-wip-project")]
    empty_state::register(registry);
    #[cfg(feature = "setup-wip-connect")]
    first_connections::register(registry);
    #[cfg(feature = "setup-wip-frame")]
    instructions::register(registry);
    #[cfg(feature = "setup-wip-agents")]
    model_switches::register(registry);
    #[cfg(feature = "setup-wip-agents")]
    new_project_defaults::register(registry);
    #[cfg(feature = "setup-wip-agents")]
    own_setup::register(registry);
    #[cfg(feature = "setup-wip-previews")]
    plans_and_reviews::register(registry);
    #[cfg(feature = "setup-wip-project")]
    project_notes::register(registry);
    #[cfg(feature = "setup-wip-project")]
    project_pulse::register(registry);
    #[cfg(feature = "setup-wip-repos")]
    repository_clone::register(registry);
    #[cfg(feature = "setup-wip-repos")]
    repository_files::register(registry);
    #[cfg(feature = "setup-wip-repos")]
    repository_map::register(registry);
    #[cfg(feature = "setup-wip-repos")]
    repository_pick::register(registry);
    #[cfg(feature = "setup-wip-previews")]
    review_seal::register(registry);
    #[cfg(feature = "setup-wip-agents")]
    runtimes::register(registry);
    #[cfg(feature = "setup-wip-frame")]
    setting_parts::register(registry);
    #[cfg(feature = "setup-wip-frame")]
    settings_layout::register(registry);
    #[cfg(feature = "setup-wip-frame")]
    settings_nav::register(registry);
    #[cfg(feature = "setup-wip-walk")]
    setup_timeline::register(registry);
    #[cfg(feature = "setup-wip-walk")]
    setup_walk::register(registry);
    #[cfg(feature = "setup-wip-connect")]
    skills::register(registry);
    #[cfg(feature = "setup-wip-frame")]
    storage::register(registry);
    #[cfg(feature = "setup-wip-repos")]
    task_folder_place::register(registry);
    #[cfg(feature = "setup-wip-repos")]
    task_folders::register(registry);
    #[cfg(feature = "setup-wip-previews")]
    task_previews::register(registry);
    #[cfg(feature = "setup-wip-previews")]
    tracker_binding::register(registry);
    #[cfg(feature = "setup-wip-connect")]
    upstream_offer::register(registry);
}
