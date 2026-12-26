//! `packages/ui/src/setup`' stories, whose components are `crates/kit-setup`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

use std::rc::Rc;

use althar_kit_setup::Said;
use gpui_kit::{App, SharedString, Window};

use crate::tree::{Props, Registry};

mod about_althar;
mod accounts;
mod add_server_dialog;
mod agent_catalog;
mod agent_install;
mod agent_tabs;
mod agents_away;
mod app_version;
mod co_author;
mod connect_card;
mod connect_parts;
mod connections;
mod conventions;
mod empty_state;
mod first_connections;
mod instructions;
mod model_switches;
mod other_tools;
mod own_setup;
mod plans_and_reviews;
mod preferences;
mod review_seal;
pub(crate) mod runtimes;
mod server_sheet;
mod server_tiles;
mod setting_parts;
mod settings_layout;
mod settings_nav;
mod skill_sheet;
mod skill_tiles;
mod skills;
mod storage;
mod tracker_binding;

pub mod add_worker;
pub mod charter;
pub mod cloud;
pub mod computers;
pub mod control_center;
pub mod control_center_settings;
pub mod edge_mini;
pub mod new_project_defaults;
pub mod phones;
pub mod project_notes;
pub mod project_pulse;
mod project_setup;
pub mod relay;
pub mod repository_clone;
pub mod repository_files;
pub mod repository_map;
pub mod repository_pick;
pub mod runnables;
pub mod setup_timeline;
pub mod setup_walk;
pub mod task_folder_place;
pub mod task_folders;
pub mod task_previews;
pub mod upstream_offer;

pub fn register(registry: &mut Registry) {
    accounts::register(registry);
    settings_nav::register(registry);
    setting_parts::register(registry);
    upstream_offer::register(registry);
    repository_files::register(registry);
    repository_map::register(registry);
    repository_clone::register(registry);
    relay::register(registry);
    project_notes::register(registry);
    control_center::register(registry);
    control_center_settings::register(registry);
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
    review_seal::register(registry);
    runtimes::register(registry);
    agent_install::register(registry);
    agents_away::register(registry);
    connections::register(registry);
    connect_parts::register(registry);
    connect_card::register(registry);
    co_author::register(registry);
    first_connections::register(registry);
    empty_state::register(registry);
    model_switches::register(registry);
    own_setup::register(registry);
    about_althar::register(registry);
    storage::register(registry);
    plans_and_reviews::register(registry);
    tracker_binding::register(registry);
    app_version::register(registry);
    agent_tabs::register(registry);
    skills::register(registry);
    conventions::register(registry);
    instructions::register(registry);
    task_folders::register(registry);
    project_pulse::register(registry);
    project_setup::register(registry);
    skill_tiles::register(registry);
    skill_sheet::register(registry);
    server_tiles::register(registry);
    server_sheet::register(registry);
    add_server_dialog::register(registry);
    agent_catalog::register(registry);
    other_tools::register(registry);
    phones::register(registry);
    add_worker::register(registry);
    computers::register(registry);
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

/// What sets a value a story keeps ([`kept`]).
pub(super) type Set<T> = Rc<dyn Fn(T, &mut App)>;

/// What a story's own component keeps of a controlled prop, as its `useState` does: a story gives a part its value
/// and a handler of its own that keeps what the part tells it (`onChange={(on) => { setOn(on); heard(on) }}`), and
/// the export has only the first render. Where the handler is the story's own (not a bare mock, which keeps
/// nothing), the value is kept here from the one given, and the setter the part's handler calls changes it; with a
/// mock, or no handler, the value stays as given and the setter does nothing.
pub(super) fn kept<T: Clone + 'static>(
    props: &Props,
    key: &str,
    handler: &str,
    given: T,
    window: &mut Window,
    cx: &mut App,
) -> (T, Set<T>) {
    let follows = props
        .function(handler)
        .is_some_and(|function| !function.mock);
    let first = given.clone();
    let state = window.use_keyed_state(
        (props.id(), SharedString::from(format!("kept-{key}"))),
        cx,
        |_, _| first,
    );
    let value = match follows {
        true => state.read(cx).clone(),
        false => given,
    };
    let set = Rc::new(move |next: T, cx: &mut App| {
        if follows {
            state.update(cx, |kept, cx| {
                *kept = next;
                cx.notify();
            });
        }
    });
    (value, set)
}
