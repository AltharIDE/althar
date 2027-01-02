//! Adding a skill from GitHub (docs/plans/skills-across-harnesses.md, section 3): a branch or tag is resolved once to a
//! full commit, only the chosen skill's files at that commit are fetched, and a person reviews them on a card before
//! anything is installed.

mod diff;
mod fetch;
mod review;
mod service;

pub use diff::{Change, DiffLine, FileChange, Kind, changes_between, diff_lines};
pub use fetch::{RefAt, Source, parse_source};
pub use review::{
    Approval, CardSource, Installed, ReviewCard, ReviewFile, SkillSource, UpdateCheck,
};
pub use service::GitHub;
