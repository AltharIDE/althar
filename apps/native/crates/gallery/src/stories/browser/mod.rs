//! `packages/ui/src/browser`' stories, whose components are `crates/kit-browser`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

#[cfg(feature = "wip-browser")]
pub mod page_frame;
#[cfg(feature = "wip-browser")]
pub mod page_panel;

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    #[cfg(feature = "wip-browser")]
    page_frame::register(registry);
    #[cfg(feature = "wip-browser")]
    page_panel::register(registry);
    let _ = registry;
}
