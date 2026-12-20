//! `packages/ui/src/home`' stories, whose components are `crates/kit-home`': how each component is made from a story's
//! props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-module
//! classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws a
//! story").

#[cfg(feature = "wip-need")]
pub mod project_word;
#[cfg(feature = "wip-need")]
pub mod need_line;
#[cfg(feature = "wip-need")]
pub mod island;
#[cfg(feature = "wip-need")]
pub mod edge_sheet;
#[cfg(feature = "wip-need")]
pub mod since_row;
#[cfg(feature = "wip-lists")]
pub mod work_ticks;
#[cfg(feature = "wip-lists")]
pub mod chat_list;
#[cfg(feature = "wip-lists")]
pub mod ideas;
#[cfg(feature = "wip-lists")]
pub mod project_list;
#[cfg(feature = "wip-lists")]
pub mod other_workspaces;

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    #[cfg(feature = "wip-need")]
    project_word::register(registry);
    #[cfg(feature = "wip-need")]
    need_line::register(registry);
    #[cfg(feature = "wip-need")]
    island::register(registry);
    #[cfg(feature = "wip-need")]
    edge_sheet::register(registry);
    #[cfg(feature = "wip-need")]
    since_row::register(registry);
    #[cfg(feature = "wip-lists")]
    work_ticks::register(registry);
    #[cfg(feature = "wip-lists")]
    chat_list::register(registry);
    #[cfg(feature = "wip-lists")]
    ideas::register(registry);
    #[cfg(feature = "wip-lists")]
    project_list::register(registry);
    #[cfg(feature = "wip-lists")]
    other_workspaces::register(registry);
    let _ = registry;
}
