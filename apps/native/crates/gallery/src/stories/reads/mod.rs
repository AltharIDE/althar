//! The stories' reading parts the thread lends other areas (`crates/kit-reads`: `Markdown`, `Code`, `Table`, `Diff`,
//! `FindingNote`, `Lightbox`, `Checked`, the shell's host), which the thread's, files', outputs' and setup's stories
//! draw: how each component is made from a story's props, in a module of its own beside this one (`<component>.rs`, its
//! `register` called here), and the CSS-module classes, local components and stories drawn by hand they need
//! (crates/kit/PORTING.md, "How the gallery draws a story").

use crate::tree::Registry;

pub mod checked;
pub mod code;
pub mod diff;
pub mod finding_note;
pub mod lightbox;
pub mod markdown;
pub mod shell;
pub mod table;

pub fn register(registry: &mut Registry) {
    checked::register(registry);
    code::register(registry);
    diff::register(registry);
    finding_note::register(registry);
    lightbox::register(registry);
    markdown::register(registry);
    shell::register(registry);
    table::register(registry);
}
