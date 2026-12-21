//! `packages/ui/src/composer`' stories, whose components are `crates/kit-composer`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

pub mod behind;
pub mod commands;
pub mod comments;
#[allow(
    clippy::module_inception,
    reason = "the area's component named as its folder is, `composer/Composer`"
)]
pub mod composer;
pub mod context_ring;
pub mod dictation_pill;
pub mod dictation_tray;
pub mod goal;
pub mod merging_pill;
pub mod model_browser;
pub mod model_pick;
pub mod place_pick;
pub mod running;

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    behind::register(registry);
    commands::register(registry);
    comments::register(registry);
    composer::register(registry);
    context_ring::register(registry);
    dictation_pill::register(registry);
    dictation_tray::register(registry);
    goal::register(registry);
    merging_pill::register(registry);
    model_browser::register(registry);
    model_pick::register(registry);
    place_pick::register(registry);
    running::register(registry);
}
