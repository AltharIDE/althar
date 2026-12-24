//! The kit's reading parts: Markdown, code with its colours, a table, a diff, a finding's note, a picture full
//! size, a check's result, and the host the thread asks to open things (`thread/Markdown`, `thread/Code`,
//! `thread/Table`, `thread/Diff`, `thread/Reviewer/FindingNote`, `thread/Lightbox`, `thread/Checked`,
//! `thread/Shell`), with the small parts they share with the thread (`thread/CodeBlock`, `thread/Inline`,
//! `thread/Snippet`). The web keeps them in `thread` and lets `files`, `outputs` and `setup` import them as listed
//! exceptions (`packages/ui/layers.js`, READS); here they sit under every area that reads them.
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how it is made from it and shown to match.

pub mod checked;
pub mod code;
pub mod diff;
pub mod finding_note;
#[cfg(test)]
use althar_kit::harness;
pub mod inked;
pub mod lightbox;
pub mod markdown;
pub mod save_picture;
pub mod shell;
pub mod table;
