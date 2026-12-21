//! `packages/ui/src/setup`' stories, whose components are `crates/kit-setup`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

use std::rc::Rc;

use althar_kit_setup::Said;
use gpui_kit::{App, SharedString, Window};

use crate::tree::{Props, Registry};

mod agent_install;
mod agent_tabs;
mod agents_away;
mod app_version;
mod connections;
mod conventions;
mod empty_state;
mod instructions;
#[cfg(feature = "wip-setup-b")]
mod model_switches;
#[cfg(feature = "wip-setup-b")]
mod plans_and_reviews;
mod preferences;
mod runtimes;
mod setting_parts;
mod settings_layout;
mod settings_nav;
mod skills;
#[cfg(feature = "wip-setup-b")]
mod storage;
#[cfg(feature = "wip-setup-b")]
mod tracker_binding;

pub fn register(registry: &mut Registry) {
    settings_nav::register(registry);
    setting_parts::register(registry);
    settings_layout::register(registry);
    preferences::register(registry);
    runtimes::register(registry);
    agent_install::register(registry);
    agents_away::register(registry);
    connections::register(registry);
    empty_state::register(registry);
    #[cfg(feature = "wip-setup-b")]
    model_switches::register(registry);
    #[cfg(feature = "wip-setup-b")]
    storage::register(registry);
    #[cfg(feature = "wip-setup-b")]
    plans_and_reviews::register(registry);
    #[cfg(feature = "wip-setup-b")]
    tracker_binding::register(registry);
    app_version::register(registry);
    agent_tabs::register(registry);
    skills::register(registry);
    conventions::register(registry);
    instructions::register(registry);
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
) -> (T, Rc<dyn Fn(T, &mut App)>) {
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
