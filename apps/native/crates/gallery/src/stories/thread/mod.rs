//! `packages/ui/src/thread`' stories, whose components are `crates/kit-thread`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

use crate::tree::Registry;

pub mod flow;
mod thread;
mod tool;
mod turn;

pub fn register(registry: &mut Registry) {
    thread::register(registry);
    tool::register(registry);
    turn::register(registry);
}
