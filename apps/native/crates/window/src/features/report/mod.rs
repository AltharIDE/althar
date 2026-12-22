//! Report a problem, wherever the window is (the renderer's `features/report`, DEV-61): what goes with a report and how
//! it reads ([`report_words`]), the report under way ([`model`]), and its dialog, over the whole window ([`view`]).

pub mod model;
pub mod report_words;
#[cfg(feature = "views")]
pub mod view;
