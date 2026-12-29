//! Agent Skills for every agent (packages/skills; docs/plans/skills-across-harnesses.md): what a `SKILL.md` says and
//! whether a skill may be installed (`skill`), the store of the versions a person has (`store`), adding one from GitHub as
//! they review it (`github`), and one run's own copy of what it is given (`runs`). Nothing in a skill is ever run.
//!
//! The store works on the disk: never on a thread that answers.

mod errors;
pub mod github;
pub mod runs;
pub mod skill;
pub mod store;

pub use errors::{SkillError, StoreFailed};
