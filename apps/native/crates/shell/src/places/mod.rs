//! The folders the window hands the runtime (apps/desktop/src/main/places): the repositories found where people keep code
//! ([`repositories`]), and what the person adds to a message ([`attachments`], and as images, [`pictures`]). Each goes to the runtime as a grant (`Services::allow_folder`), and the window never has its path. A phone's photo is
//! drawn as a JPEG where the system makes one ([`heic`]). And where new
//! tasks' folders go ([`task_folders`]).

pub mod attachments;
pub mod heic;
pub mod pictures;
pub mod repositories;
pub mod task_folders;
