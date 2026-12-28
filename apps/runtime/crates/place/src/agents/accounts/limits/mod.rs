//! Usage limits (docs/architecture/03 and 05, ADR-012; packages/runtime/src/agents/accounts/limits.ts): which accounts are
//! out, until when, and how much room each has.

mod marks;
pub mod words;

pub use marks::{NEARLY_OUT, Out, Room, out_of, room_of};
