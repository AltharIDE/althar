//! `packages/ui/src/outputs`' stories, whose components are `crates/kit-outputs`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

#[cfg(feature = "outputs-wip-change-set")]
pub mod change_set;
#[cfg(feature = "outputs-wip-change-set")]
pub mod change_track;
#[cfg(feature = "outputs-wip-change-set")]
pub mod merge_needs;
#[cfg(feature = "outputs-wip-ship")]
pub mod checks_wait;
#[cfg(feature = "outputs-wip-ship")]
pub mod no_outputs;
#[cfg(feature = "outputs-wip-ship")]
pub mod post_screenshots;
#[cfg(feature = "outputs-wip-ship")]
pub mod ship_button;
#[cfg(feature = "outputs-wip-ship")]
pub mod usage;
#[cfg(feature = "outputs-wip-view")]
pub mod change_view;
#[cfg(feature = "outputs-wip-view")]
pub mod line_comments;
#[cfg(feature = "outputs-wip-view")]
pub mod what_it_made;

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    #[cfg(feature = "outputs-wip-change-set")]
    {
        change_set::register(registry);
        change_track::register(registry);
        merge_needs::register(registry);
    }
    #[cfg(feature = "outputs-wip-ship")]
    {
        checks_wait::register(registry);
        no_outputs::register(registry);
        post_screenshots::register(registry);
        ship_button::register(registry);
        usage::register(registry);
    }
    #[cfg(feature = "outputs-wip-view")]
    {
        change_view::register(registry);
        line_comments::register(registry);
        what_it_made::register(registry);
    }
    let _ = registry;
}
