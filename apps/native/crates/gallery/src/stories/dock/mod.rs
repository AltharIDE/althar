//! `packages/ui/src/dock`' stories, whose components are `crates/kit-dock`': how each component is made from a story's
//! props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-module
//! classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws a
//! story").

pub mod accept_peek;
pub mod call_peek;
#[allow(
    clippy::module_inception,
    reason = "each component's stories are a module named after it, Dock's too"
)]
pub mod dock;
pub mod list_peek;
pub mod work_peek;

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    accept_peek::register(registry);
    call_peek::register(registry);
    dock::register(registry);
    list_peek::register(registry);
    work_peek::register(registry);
}
