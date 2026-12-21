//! `packages/ui/src/setup`' stories, whose components are `crates/kit-setup`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

use althar_kit_setup::Said;

use crate::tree::{Props, Registry};

mod preferences;
mod setting_parts;
mod settings_layout;
mod settings_nav;

#[cfg(feature = "wip-b")]
pub mod add_worker;
pub mod charter;
pub mod cloud;
pub mod control_center;
pub mod edge_mini;
pub mod new_project_defaults;
pub mod phones;
pub mod project_notes;
pub mod project_pulse;
pub mod relay;
pub mod repository_clone;
pub mod repository_files;
pub mod repository_map;
pub mod repository_pick;
#[cfg(feature = "wip-a")]
pub mod runnables;
pub mod setup_timeline;
pub mod setup_walk;
pub mod task_folder_place;
pub mod task_folders;
pub mod task_previews;
pub mod upstream_offer;

pub fn register(registry: &mut Registry) {
    settings_nav::register(registry);
    setting_parts::register(registry);
    upstream_offer::register(registry);
    repository_files::register(registry);
    repository_map::register(registry);
    repository_clone::register(registry);
    relay::register(registry);
    project_notes::register(registry);
    control_center::register(registry);
    edge_mini::register(registry);
    cloud::register(registry);
    charter::register(registry);
    setup_timeline::register(registry);
    task_previews::register(registry);
    setup_walk::register(registry);
    repository_pick::register(registry);
    settings_layout::register(registry);
    task_folder_place::register(registry);
    new_project_defaults::register(registry);
    preferences::register(registry);
    task_folders::register(registry);
    project_pulse::register(registry);
    phones::register(registry);
    #[cfg(feature = "wip-b")]
    add_worker::register(registry);
    #[cfg(feature = "wip-a")]
    runnables::register(registry);
}

/// A `ReactNode` prop as a part takes one that is most often words: its words where it is only words (a string, a
/// number, or several joined), else what it draws; `None` where it draws nothing.
pub(super) fn said(props: &Props, key: &str) -> Option<Said> {
    let nodes = props.nodes(key);
    if nodes.is_empty() {
        return None;
    }
    if nodes.iter().all(|node| node.text().is_some()) {
        return Some(Said::Words(props.text(key)));
    }
    props.node(key).map(Said::Element)
}
