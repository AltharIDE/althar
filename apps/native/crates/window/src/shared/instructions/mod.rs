//! The person's instructions (the renderer's `shared/instructions`): the model Settings and a project's settings hold
//! ([`InstructionsModel`]), and what draws it (`crate::views::instructions`).

mod model;

pub use model::{INSTRUCTIONS_LENGTH, InstructionsModel, said};
