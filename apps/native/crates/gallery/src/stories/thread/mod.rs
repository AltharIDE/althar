//! `packages/ui/src/thread`' stories, whose components are `crates/kit-thread`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

use crate::tree::Registry;

pub mod flow;
mod step;
mod inline;
mod snippet;
mod terminal;
mod thread;
mod tool;
mod turn;
mod althar_line;
mod arrived;
mod you;
mod not_brought_in;
mod thread_skeleton;

pub fn register(registry: &mut Registry) {
    inline::register(registry);
    snippet::register(registry);
    terminal::register(registry);
    step::register(registry);
    thread::register(registry);
    tool::register(registry);
    turn::register(registry);
    you::register(registry);
    thread_skeleton::register(registry);
    not_brought_in::register(registry);
    arrived::register(registry);
    althar_line::register(registry);
}
