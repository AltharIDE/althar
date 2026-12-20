//! What each screen shows, worked out of the store's selectors with no GPUI, so each is tested without a window: Home,
//! a project's board, a task's conversation and its composer, and a thread's items as rows.

pub mod board;
pub mod home;
pub mod items;
pub mod thread;

pub use board::{BoardView, board_view, board_wants};
pub use home::{HomeView, ProjectRow, TaskRow, home_view, home_wants};
pub use items::{ItemRow, Who, row_of};
pub use thread::{
    Composer, Earlier, Row, Rows, ThreadView, message_on_its_way, task_of_thread, thread_view,
    title_of,
};
