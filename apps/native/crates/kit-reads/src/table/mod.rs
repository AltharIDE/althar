//! `thread/Table`: a small table the agent wrote ([`Table`]), and how a table of data's columns are laid out
//! ([`columns`]).

pub mod columns;
#[allow(
    clippy::module_inception,
    reason = "the web's folder and its file, `Table/Table.tsx`"
)]
mod table;

pub use table::{Cell, ColumnAlign, Table, TableProps, shared};
