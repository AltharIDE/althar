//! `packages/ui/src/files`' stories, whose components are `crates/kit-files`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

// Behind the porter's switch while it is written (Cargo.toml's `files-wip`).
#[cfg(feature = "files-wip")]
pub mod file_panel;

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    #[cfg(feature = "files-wip")]
    file_panel::register(registry);
    let _ = registry;
}
