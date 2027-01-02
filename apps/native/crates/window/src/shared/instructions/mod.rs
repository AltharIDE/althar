//! The person's instructions (the renderer's `shared/instructions`): the model Settings and a project's settings hold
//! ([`InstructionsModel`]), and what draws it ([`view::InstructionsSection`], with the views).

mod model;
#[cfg(feature = "views")]
pub mod view;

pub use model::{INSTRUCTIONS_LENGTH, InstructionsModel, said};
