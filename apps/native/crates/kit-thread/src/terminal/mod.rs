//! `thread/Terminal`: a command's output as a terminal shows it, and [`ExitShown`], what a host that already shows the
//! exit code tells it.

mod exit_shown;

pub use exit_shown::{ExitShown, exit_shown};
