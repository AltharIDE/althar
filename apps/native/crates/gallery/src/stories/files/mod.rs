//! `packages/ui/src/files`' stories, whose components are `crates/kit-files`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

mod file_viewer;
mod viewed;

use crate::tree::Registry;

pub fn register(_registry: &mut Registry) {
    file_viewer::register(_registry);
}
