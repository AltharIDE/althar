//! `packages/ui/src/setup`' stories, whose components are `crates/kit-setup`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

pub mod repository_files;
pub mod repository_map;
pub mod upstream_offer;

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    upstream_offer::register(registry);
    repository_files::register(registry);
    repository_map::register(registry);
}
