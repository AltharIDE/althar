//! Report a problem, wherever the window is (the renderer's `features/report`): round the whole window, so it opens over
//! the launch, a screen, or the page a stopped update shows, with no runtime needed.

pub mod model;
#[cfg(feature = "views")]
pub mod view;
pub mod words;
