//! General parts (`packages/ui/src/primitives`): one module per component folder, exported here as its area's
//! `index.ts` exports them.

mod heading;
mod kbd;

pub use heading::{Heading, HeadingLevel};
pub use kbd::Kbd;
