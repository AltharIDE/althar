//! `packages/ui/src/outputs`' stories, whose components are `crates/kit-outputs`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

pub mod change_set;
pub mod change_track;
pub mod change_view;
pub mod checks_wait;
pub mod line_comments;
pub mod merge_needs;
pub mod no_outputs;
pub mod post_screenshots;
pub mod ship_button;
pub mod usage;
pub mod what_it_made;

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    change_set::register(registry);
    checks_wait::register(registry);
    change_track::register(registry);
    change_view::register(registry);
    line_comments::register(registry);
    merge_needs::register(registry);
    no_outputs::register(registry);
    post_screenshots::register(registry);
    ship_button::register(registry);
    usage::register(registry);
    what_it_made::register(registry);
}
