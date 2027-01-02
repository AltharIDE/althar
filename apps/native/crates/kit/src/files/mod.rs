//! Files as the kit shows them (`packages/ui/src/lib/files`).
//!
//! - [`formats`]: what a file is shown as, by its name: the one place that says which files Althar shows, wherever one
//!   opens.

pub mod formats;
pub mod picker;

pub use formats::{FileFormat, format_of, is_shown_format, is_written_format, name_of};
